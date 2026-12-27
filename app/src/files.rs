//! Files between PCs. Each PC's service answers for its own disks; the window
//! talks to it through the encrypted link, and handles this PC's disks itself,
//! with the user's own rights.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const PART: &str = ".nremote-part";
const BLOCK: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Drive {
    pub root: String,
    pub free: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// Name, or the way from the starting folder.
    pub n: String,
    #[serde(default)]
    pub dir: bool,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub time: i64,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Ask {
    Drives,
    List { path: String },
    Tree { base: String, names: Vec<String> },
    Stat { base: String, names: Vec<String> },
    Mkdir { path: String },
    Rename { from: String, to: String },
    Delete { path: String },
    /// Only an empty folder.
    Rmdir { path: String },
    Get { path: String, from: u64 },
    Put { path: String, size: u64, time: i64 },
    Drop { path: String, size: u64, time: i64 },
}

/// Phones write /a/b, Windows writes C:\a\b; the path itself tells which one it is.
fn slash(base: &str) -> char {
    if base.starts_with('/') { '/' } else { '\\' }
}

pub fn join(base: &str, name: &str) -> String {
    let s = slash(base);
    if base.ends_with(s) { format!("{base}{name}") } else { format!("{base}{s}{name}") }
}

/// A name from under `from`, as it is written under `to`.
fn carry(name: &str, from: &str, to: &str) -> String {
    match (slash(from), slash(to)) {
        ('\\', '/') => name.replace('\\', "/"),
        ('/', '\\') => name
            .split('/')
            .map(|c| {
                // What Windows doesn't allow in a name.
                let c: String = c.chars().map(|x| if x.is_control() || "<>:\"|?*\\".contains(x) { '_' } else { x }).collect();
                let t = c.trim_end_matches(['.', ' ']);
                if t.is_empty() { "_".into() } else { t.to_string() }
            })
            .collect::<Vec<_>>()
            .join("\\"),
        _ => name.into(),
    }
}

/// The folder above; None at the root of a disk.
pub fn parent(p: &str) -> Option<String> {
    Path::new(p).parent().map(|x| x.to_string_lossy().to_string())
}

/// Names that come from another PC may only lead further down.
fn below(name: &str) -> bool {
    !name.is_empty() && name.split(['/', '\\']).all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(':'))
}

fn time_of(m: &fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

fn item(n: String, m: &fs::Metadata) -> Item {
    let dir = m.is_dir();
    Item { n, dir, size: if dir { 0 } else { m.len() }, time: time_of(m) }
}

/// Links to elsewhere aren't followed: they could lead in circles.
fn is_link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        // Junctions too, but not cloud files, which only look similar.
        m.file_type().is_symlink()
    }
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

// ---- on this PC's disks

mod disk {
    use super::*;

    #[cfg(windows)]
    pub fn drives() -> Vec<Drive> {
        use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .filter_map(|i| {
                let root = format!("{}:\\", (b'A' + i) as char);
                let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
                let mut free = 0u64;
                // Empty card readers and the like don't answer.
                let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0;
                ok.then_some(Drive { root, free })
            })
            .collect()
    }

    #[cfg(not(windows))]
    pub fn drives() -> Vec<Drive> {
        vec![Drive { root: "/".into(), free: 0 }]
    }

    pub fn list(path: &str) -> Result<Vec<Item>> {
        let mut v = vec![];
        for e in fs::read_dir(path)? {
            let Ok(e) = e else { continue };
            // What can't even be looked at (locked system files) is left out.
            let Ok(m) = fs::metadata(e.path()).or_else(|_| e.metadata()) else { continue };
            v.push(item(e.file_name().to_string_lossy().to_string(), &m));
        }
        Ok(v)
    }

    pub fn tree(base: &str, names: &[String]) -> Result<Vec<Item>> {
        fn walk(base: &Path, rel: String, out: &mut Vec<Item>) -> Result<()> {
            let p = base.join(&rel);
            let m = fs::symlink_metadata(&p).with_context(|| rel.clone())?;
            if is_link(&m) {
                return Ok(());
            }
            out.push(item(rel.clone(), &m));
            if out.len() > 1_000_000 {
                bail!("too many files");
            }
            if m.is_dir() {
                for e in fs::read_dir(&p).with_context(|| rel.clone())? {
                    walk(base, format!("{rel}{}{}", std::path::MAIN_SEPARATOR, e?.file_name().to_string_lossy()), out)?;
                }
            }
            Ok(())
        }
        let mut out = vec![];
        for n in names {
            walk(Path::new(base), n.clone(), &mut out)?;
        }
        Ok(out)
    }

    pub fn stat(base: &str, names: &[String]) -> Vec<Option<Item>> {
        names.iter().map(|n| fs::metadata(join(base, n)).ok().map(|m| item(n.clone(), &m))).collect()
    }

    pub fn rename(from: &str, to: &str) -> Result<()> {
        // Changing only capitals is fine; landing on another file isn't.
        if Path::new(to).exists() && !from.eq_ignore_ascii_case(to) {
            bail!("exists");
        }
        Ok(fs::rename(from, to)?)
    }

    pub fn delete(path: &str) -> Result<()> {
        let m = fs::symlink_metadata(path)?;
        if is_link(&m) || !m.is_dir() {
            if m.permissions().readonly() {
                let mut p = m.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = fs::set_permissions(path, p);
            }
            return fs::remove_file(path).or_else(|e| if is_link(&m) { fs::remove_dir(path) } else { Err(e) }).map_err(Into::into);
        }
        for e in fs::read_dir(path)? {
            delete(&e?.path().to_string_lossy())?;
        }
        Ok(fs::remove_dir(path)?)
    }

    /// The unfinished copy; its name tells exactly which file it belongs to,
    /// so a broken transfer goes on only with the same content.
    pub fn part(path: &str, size: u64, time: i64) -> PathBuf {
        PathBuf::from(format!("{path}.{size:x}-{time:x}{PART}"))
    }

    pub fn open(path: &str, from: u64) -> Result<(fs::File, u64, i64)> {
        let mut f = fs::File::open(path)?;
        let m = f.metadata()?;
        f.seek(SeekFrom::Start(from))?;
        Ok((f, m.len(), time_of(&m)))
    }

    pub fn begin(path: &str, size: u64, time: i64) -> Result<(fs::File, u64)> {
        let p = part(path, size, time);
        let mut f = fs::OpenOptions::new().create(true).write(true).truncate(false).open(&p)?;
        let have = f.metadata()?.len();
        let from = if have <= size { have } else { 0 };
        f.set_len(from)?;
        f.seek(SeekFrom::Start(from))?;
        Ok((f, from))
    }

    pub fn finish(f: fs::File, path: &str, size: u64, time: i64) -> Result<()> {
        if f.metadata()?.len() != size {
            bail!("incomplete");
        }
        if time > 0 {
            let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(time as u64));
        }
        f.sync_all()?;
        drop(f);
        let p = part(path, size, time);
        if let Ok(m) = fs::metadata(path) {
            if m.permissions().readonly() {
                let mut q = m.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                q.set_readonly(false);
                fs::set_permissions(path, q)?;
            }
        }
        Ok(fs::rename(p, path)?)
    }
}

// ---- answers for another PC (in the service)

pub async fn serve<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(mut r: R, mut w: W) -> Result<()> {
    loop {
        let mut line = Vec::new();
        (&mut r).take(16 << 20).read_until(b'\n', &mut line).await?;
        if line.is_empty() {
            return Ok(());
        }
        let ask: Ask = serde_json::from_slice(&line)?;
        match ask {
            Ask::Get { path, from } => match tokio::task::spawn_blocking(move || disk::open(&path, from)).await? {
                Ok((f, size, time)) => {
                    say(&mut w, Ok(json!([size, time]))).await?;
                    let mut left = tokio::fs::File::from_std(f).take(size.saturating_sub(from));
                    let mut b = vec![0u8; BLOCK];
                    loop {
                        let n = left.read(&mut b).await?;
                        if n == 0 {
                            break;
                        }
                        w.write_all(&b[..n]).await?;
                    }
                    if left.limit() > 0 {
                        bail!("the file got shorter");
                    }
                }
                Err(e) => say(&mut w, Err(e)).await?,
            },
            Ask::Put { path, size, time } => {
                let p = path.clone();
                match tokio::task::spawn_blocking(move || disk::begin(&p, size, time)).await? {
                    Ok((f, from)) => {
                        say(&mut w, Ok(json!(from))).await?;
                        let mut f = tokio::fs::File::from_std(f);
                        let mut left = size - from;
                        let mut b = vec![0u8; BLOCK];
                        while left > 0 {
                            let max = left.min(BLOCK as u64) as usize;
                            let n = r.read(&mut b[..max]).await?;
                            if n == 0 {
                                // What has arrived stays, to go on from there.
                                f.flush().await?;
                                return Ok(());
                            }
                            if let Err(e) = f.write_all(&b[..n]).await {
                                say(&mut w, Err(e.into())).await?;
                                bail!("write");
                            }
                            left -= n as u64;
                        }
                        f.flush().await?;
                        let f = f.into_std().await;
                        let r = tokio::task::spawn_blocking(move || disk::finish(f, &path, size, time)).await?;
                        say(&mut w, r.map(|_| json!(true))).await?;
                    }
                    Err(e) => say(&mut w, Err(e)).await?,
                }
            }
            other => {
                let r = tokio::task::spawn_blocking(move || simple(other)).await?;
                say(&mut w, r).await?;
            }
        }
    }
}

async fn say<W: AsyncWrite + Unpin>(w: &mut W, r: Result<Value>) -> Result<()> {
    let v = match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": format!("{e:#}") }),
    };
    w.write_all(format!("{v}\n").as_bytes()).await?;
    Ok(w.flush().await?)
}

fn simple(a: Ask) -> Result<Value> {
    Ok(match a {
        Ask::Drives => serde_json::to_value(disk::drives())?,
        Ask::List { path } => serde_json::to_value(disk::list(&path)?)?,
        Ask::Tree { base, names } => serde_json::to_value(disk::tree(&base, &names)?)?,
        Ask::Stat { base, names } => serde_json::to_value(disk::stat(&base, &names))?,
        Ask::Mkdir { path } => json!(fs::create_dir_all(path)?),
        Ask::Rename { from, to } => json!(disk::rename(&from, &to)?),
        Ask::Delete { path } => json!(disk::delete(&path)?),
        Ask::Rmdir { path } => json!(fs::remove_dir(path)?),
        Ask::Drop { path, size, time } => json!(fs::remove_file(disk::part(&path, size, time)).is_ok()),
        Ask::Get { .. } | Ask::Put { .. } => bail!("not here"),
    })
}

// ---- used by the window

/// How to reach another PC's files: a fresh connection to its service.
pub type Dial = std::sync::Arc<dyn Fn() -> Result<TcpStream> + Send + Sync>;

#[derive(Clone)]
pub enum Side {
    Here,
    There(Dial),
}

struct Wire(BufReader<TcpStream>);

impl Wire {
    fn new(d: &Dial) -> Result<Self> {
        let s = d()?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(60)))?;
        s.set_write_timeout(Some(Duration::from_secs(60)))?;
        Ok(Self(BufReader::with_capacity(BLOCK, s)))
    }

    fn hear<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut line = String::new();
        if self.0.read_line(&mut line).context(LOST)? == 0 {
            bail!(LOST);
        }
        let mut v: Value = serde_json::from_str(&line)?;
        if let Some(e) = v.get("err").and_then(|e| e.as_str()) {
            bail!("{e}");
        }
        Ok(serde_json::from_value(v["ok"].take())?)
    }

    fn ask<T: DeserializeOwned>(&mut self, a: &Ask) -> Result<T> {
        self.0.get_mut().write_all(format!("{}\n", serde_json::to_string(a)?).as_bytes()).context(LOST)?;
        self.hear()
    }
}

/// Marks a broken link, worth another try, as opposed to a refusal.
const LOST: &str = "link lost";

impl Side {
    fn run<T: DeserializeOwned>(&self, a: Ask) -> Result<T> {
        match self {
            Side::Here => Ok(serde_json::from_value(simple(a)?)?),
            Side::There(d) => Wire::new(d)?.ask(&a),
        }
    }
    pub fn drives(&self) -> Result<Vec<Drive>> {
        self.run(Ask::Drives)
    }
    pub fn list(&self, path: &str) -> Result<Vec<Item>> {
        self.run(Ask::List { path: path.into() })
    }
    pub fn mkdir(&self, path: &str) -> Result<()> {
        self.run(Ask::Mkdir { path: path.into() })
    }
    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        self.run(Ask::Rename { from: from.into(), to: to.into() })
    }
    /// Here into the Recycle Bin; on another PC for good.
    pub fn delete(&self, path: &str) -> Result<()> {
        #[cfg(windows)]
        if matches!(self, Side::Here) {
            return trash::delete(path).map_err(|e| anyhow::anyhow!("{e}"));
        }
        self.run(Ask::Delete { path: path.into() })
    }
    fn stat(&self, base: &str, names: &[String]) -> Result<Vec<Option<Item>>> {
        let mut v = vec![];
        for c in names.chunks(2000) {
            v.extend(self.run::<Vec<Option<Item>>>(Ask::Stat { base: base.into(), names: c.to_vec() })?);
        }
        Ok(v)
    }
}

/// A copy that is ready to start.
#[derive(Clone)]
pub struct Plan {
    from: Side,
    to: Side,
    src: String,
    dst: String,
    items: Vec<Item>,
    /// Their names on the other side.
    names: Vec<String>,
    /// What is already there, for each item.
    there: Vec<Option<Item>>,
    pub moving: bool,
    pub total: u64,
    /// Files that exist there with another content.
    pub clashes: usize,
}

fn same(a: &Item, b: &Item) -> bool {
    // FAT disks keep time in steps of two seconds.
    a.size == b.size && (a.time - b.time).abs() <= 2
}

impl Plan {
    pub fn new(from: Side, src: String, names: Vec<String>, to: Side, dst: String, moving: bool) -> Result<Self> {
        let items: Vec<Item> = from.run(Ask::Tree { base: src.clone(), names })?;
        if matches!(from, Side::There(_)) && items.iter().any(|i| !below(&i.n)) {
            bail!("bad name");
        }
        let names: Vec<String> = items.iter().map(|i| carry(&i.n, &src, &dst)).collect();
        let there = to.stat(&dst, &names)?;
        let mut clashes = 0;
        for (i, t) in items.iter().zip(&there) {
            if let Some(t) = t {
                if t.dir != i.dir {
                    bail!("{}: a folder and a file have the same name", i.n);
                }
                clashes += (!i.dir && !same(i, t)) as usize;
            }
        }
        let total = items.iter().map(|i| i.size).sum();
        Ok(Self { from, to, src, dst, items, names, there, moving, total, clashes })
    }

    /// Where the files end up.
    #[allow(dead_code)] // used by the phone
    pub fn arrive(&self) -> Vec<String> {
        self.items.iter().zip(&self.names).filter(|(i, _)| !i.dir).map(|(_, n)| join(&self.dst, n)).collect()
    }

    /// `tell` gets the file and the bytes just done, and says whether to go on.
    pub fn run(&self, replace: bool, tell: &mut dyn FnMut(&str, u64) -> bool) -> Result<bool> {
        let mut wire = None;
        let mut kept = false;
        for ((i, t), name) in self.items.iter().zip(&self.there).zip(&self.names) {
            let to = join(&self.dst, name);
            if i.dir {
                if t.is_none() {
                    self.to.mkdir(&to)?;
                }
                continue;
            }
            match t {
                Some(t) if same(i, t) => {
                    if !tell(&i.n, i.size) {
                        return Ok(false);
                    }
                }
                Some(_) if !replace => {
                    kept = true;
                    if !tell(&i.n, i.size) {
                        return Ok(false);
                    }
                    continue;
                }
                _ => {
                    if !self.file(i, &to, &mut wire, tell).with_context(|| i.n.clone())? {
                        return Ok(false);
                    }
                }
            }
            if self.moving {
                self.from.run::<()>(Ask::Delete { path: join(&self.src, &i.n) })?;
            }
        }
        if self.moving && !kept {
            // Deepest first; a folder where something new appeared stays.
            for i in self.items.iter().rev().filter(|i| i.dir) {
                let _ = self.from.run::<()>(Ask::Rmdir { path: join(&self.src, &i.n) });
            }
        }
        Ok(true)
    }

    /// One file; if the link breaks, goes on from where it stopped.
    fn file(&self, i: &Item, to: &str, wire: &mut Option<Wire>, tell: &mut dyn FnMut(&str, u64) -> bool) -> Result<bool> {
        let from = join(&self.src, &i.n);
        let mut told = 0u64;
        let mut last = std::time::Instant::now();
        loop {
            let before = told;
            let r = self.attempt(i, &from, to, wire, &mut |done| {
                // After a break the count may start lower; never tell twice.
                let new = done.saturating_sub(told);
                told += new;
                tell(&i.n, new)
            });
            match r {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    *wire = None;
                    let _ = self.to.run::<bool>(Ask::Drop { path: to.into(), size: i.size, time: i.time });
                    return Ok(false);
                }
                Err(e) => {
                    *wire = None;
                    if told > before {
                        last = std::time::Instant::now();
                    }
                    if !format!("{e:#}").contains(LOST) || last.elapsed() > Duration::from_secs(300) {
                        return Err(e);
                    }
                    for _ in 0..6 {
                        std::thread::sleep(Duration::from_millis(500));
                        if !tell(&i.n, 0) {
                            return Ok(false);
                        }
                    }
                }
            }
        }
    }

    fn attempt(&self, i: &Item, from: &str, to: &str, wire: &mut Option<Wire>, done: &mut dyn FnMut(u64) -> bool) -> Result<bool> {
        let mut b = vec![0u8; BLOCK];
        let mut need = |d: &Dial| -> Result<Wire> {
            match wire.take() {
                Some(w) => Ok(w),
                None => Wire::new(d).context(LOST),
            }
        };
        match (&self.from, &self.to) {
            (Side::Here, Side::There(d)) => {
                let mut w = need(d)?;
                let mut at: u64 = w.ask(&Ask::Put { path: to.into(), size: i.size, time: i.time })?;
                let (mut f, size, time) = disk::open(from, at)?;
                if (size, time) != (i.size, i.time) {
                    bail!("the file has changed");
                }
                while at < i.size {
                    let n = f.read(&mut b)?;
                    if n == 0 {
                        bail!("the file has changed");
                    }
                    let n = n.min((i.size - at) as usize);
                    if let Err(e) = w.0.get_mut().write_all(&b[..n]) {
                        // The other side may have said why (a full disk).
                        return Err(match w.hear::<Value>() {
                            Err(why) if !format!("{why:#}").contains(LOST) => why,
                            _ => anyhow::Error::from(e).context(LOST),
                        });
                    }
                    at += n as u64;
                    if !done(at) {
                        return Ok(false);
                    }
                }
                w.hear::<bool>()?;
                *wire = Some(w);
            }
            (Side::There(d), Side::Here) => {
                let mut w = need(d)?;
                let (mut f, mut at) = disk::begin(to, i.size, i.time)?;
                let (size, time): (u64, i64) = w.ask(&Ask::Get { path: from.into(), from: at })?;
                if (size, time) != (i.size, i.time) {
                    bail!("the file has changed");
                }
                while at < size {
                    let max = (size - at).min(BLOCK as u64) as usize;
                    let n = w.0.read(&mut b[..max]).context(LOST)?;
                    if n == 0 {
                        bail!(LOST);
                    }
                    f.write_all(&b[..n])?;
                    at += n as u64;
                    if !done(at) {
                        return Ok(false);
                    }
                }
                disk::finish(f, to, size, time)?;
                *wire = Some(w);
            }
            _ => bail!("one side must be this PC"),
        }
        if i.size == 0 {
            return Ok(done(0));
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicU32, Ordering}};

    /// Another "PC": the real answering code behind a local port. `cut` ends
    /// every connection after that many bytes, like a link that keeps breaking.
    fn there(cut: Option<u64>) -> (Side, Arc<AtomicU32>) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tx.send(l.local_addr().unwrap()).unwrap();
                loop {
                    let (s, _) = l.accept().await.unwrap();
                    tokio::spawn(async move {
                        let (r, w) = s.into_split();
                        let _ = serve(tokio::io::BufReader::new(r.take(cut.unwrap_or(u64::MAX))), w).await;
                    });
                }
            })
        });
        let (at, n) = (rx.recv().unwrap(), Arc::new(AtomicU32::new(0)));
        let c = n.clone();
        (Side::There(Arc::new(move || { c.fetch_add(1, Ordering::SeqCst); Ok(TcpStream::connect(at)?) })), n)
    }

    fn dir(n: &str) -> String {
        let d = std::env::temp_dir().join(format!("nremote-files-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().to_string()
    }

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn copies_a_tree_both_ways_and_skips_identical() {
        let (far, _) = there(None);
        let (a, b, c) = (dir("a"), dir("b"), dir("c"));
        fs::create_dir_all(join(&a, "x/gol")).unwrap();
        fs::write(join(&a, "x/unu.bin"), data(900_000)).unwrap();
        fs::write(join(&a, "x/șțî zero"), b"").unwrap();
        let p = Plan::new(Side::Here, a.clone(), vec!["x".into()], far.clone(), b.clone(), false).unwrap();
        assert_eq!((p.total, p.clashes), (900_000, 0));
        let mut sum = 0;
        assert!(p.run(false, &mut |_, n| { sum += n; true }).unwrap());
        assert_eq!(sum, 900_000);
        assert_eq!(fs::read(join(&b, "x/unu.bin")).unwrap(), data(900_000));
        assert!(Path::new(&join(&b, "x/gol")).is_dir() && Path::new(&join(&b, "x/șțî zero")).exists());
        // And back, as a move.
        let p = Plan::new(far.clone(), b.clone(), vec!["x".into()], Side::Here, c.clone(), true).unwrap();
        assert!(p.run(false, &mut |_, _| true).unwrap());
        assert_eq!(fs::read(join(&c, "x/unu.bin")).unwrap(), data(900_000));
        assert!(far.list(&b).unwrap().is_empty(), "moved away");
        assert_eq!(far.list(&join(&c, "x")).unwrap().len(), 3, "no leftovers");
        // The same again: nothing clashes, the times were kept.
        let p = Plan::new(Side::Here, a, vec!["x".into()], far, c, false).unwrap();
        assert_eq!(p.clashes, 0);
    }

    #[test]
    fn names_between_phone_and_windows() {
        assert_eq!(carry("Poze\\2026\\a.jpg", "D:\\", "/storage/emulated/0"), "Poze/2026/a.jpg");
        assert_eq!(carry("Rec/12:30 a?.m4a", "/storage/emulated/0", "D:\\Poze"), "Rec\\12_30 a_.m4a");
        assert_eq!(carry("x./ ", "/a", "C:\\"), "x\\_");
        assert_eq!((join("D:\\", "x"), join("D:\\x", "y"), join("/a", "b"), join("/", "b")), ("D:\\x".into(), "D:\\x\\y".into(), "/a/b".into(), "/b".into()));
    }

    #[test]
    fn goes_on_after_the_link_breaks() {
        let (far, dials) = there(Some(1_000_000));
        let (a, b) = (dir("ra"), dir("rb"));
        fs::write(join(&a, "mare"), data(2_500_000)).unwrap();
        let p = Plan::new(Side::Here, a, vec!["mare".into()], far, b.clone(), false).unwrap();
        let mut sum = 0;
        assert!(p.run(false, &mut |_, n| { sum += n; true }).unwrap());
        assert_eq!(sum, 2_500_000);
        assert_eq!(fs::read(join(&b, "mare")).unwrap(), data(2_500_000));
        assert!(dials.load(Ordering::SeqCst) >= 4);
        assert_eq!(fs::read_dir(&b).unwrap().count(), 1);
    }

    #[test]
    fn clashes_stop_and_errors() {
        let (far, _) = there(None);
        let (a, b) = (dir("ca"), dir("cb"));
        fs::write(join(&a, "f"), data(700_000)).unwrap();
        fs::write(join(&b, "f"), b"other").unwrap();
        let p = Plan::new(Side::Here, a.clone(), vec!["f".into()], far.clone(), b.clone(), true).unwrap();
        assert_eq!(p.clashes, 1);
        assert!(p.run(false, &mut |_, _| true).unwrap());
        assert_eq!(fs::read(join(&b, "f")).unwrap(), b"other", "kept");
        assert!(Path::new(&join(&a, "f")).exists(), "not moved, so not deleted");
        // Stopped half way: the old file is untouched, nothing is left behind.
        assert!(!p.run(true, &mut |_, _| false).unwrap());
        assert_eq!(fs::read(join(&b, "f")).unwrap(), b"other");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(fs::read_dir(&b).unwrap().count(), 1);
        assert!(p.run(true, &mut |_, _| true).unwrap());
        assert_eq!(fs::read(join(&b, "f")).unwrap(), data(700_000));
        assert!(!Path::new(&join(&a, "f")).exists());
        assert!(far.list("/nu/exista").is_err());
        assert!(far.rename(&join(&b, "f"), &join(&b, "g")).is_ok() && far.delete(&join(&b, "g")).is_ok());
        assert!(!below("../x") && !below("a/../b") && !below("C:\\x") && !below("/etc") && below("a/b c"));
    }
}
