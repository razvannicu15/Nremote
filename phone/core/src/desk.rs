//! A PC's desktop on the phone: talks to the engine there, through the link.
//! The pictures go to Kotlin as they come; the phone's own chip unpacks them.
use std::{
    io::Read,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use prost::Message;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, sync::mpsc, time::{sleep, timeout}};

use crate::{engine::*, node::Node, os};

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Act {
    Mouse { mask: i32, x: i32, y: i32 },
    Key { code: u32, down: bool, #[serde(default)] caps: bool, #[serde(default)] num: bool },
    Text { text: String },
    Clip { text: String },
    /// Which screens to show.
    Show { set: Vec<i32> },
    Quality { q: i32 },
    /// Ctrl+Alt+Del, lock, restart.
    Sas,
    Lock,
    Restart,
    Refresh { display: i32 },
}

pub struct Desk {
    ended: AtomicBool,
    /// To the engine; only while connected.
    out: Mutex<Option<mpsc::UnboundedSender<Msg>>>,
    windows: AtomicBool,
    quality: Mutex<i32>,
    shown: Mutex<Vec<i32>>,
    screens: Mutex<Vec<Display>>,
    /// To Kotlin. A full one holds the engine back, which then sends fewer pictures.
    up: mpsc::Sender<Vec<u8>>,
    down: Mutex<mpsc::Receiver<Vec<u8>>>,
}

const MAX: usize = 64 << 20;

impl Desk {
    pub fn new(quality: i32) -> Arc<Self> {
        let (up, down) = mpsc::channel(256);
        Arc::new(Self {
            ended: AtomicBool::new(false),
            out: Mutex::new(None),
            windows: AtomicBool::new(true),
            quality: Mutex::new(quality),
            shown: Mutex::default(),
            screens: Mutex::default(),
            up,
            down: Mutex::new(down),
        })
    }

    /// The next thing for the screen: 'J' and JSON, 'V' and a picture, 'C' and a pointer.
    /// None: nothing for a while.
    pub fn next(&self, h: &tokio::runtime::Handle) -> Option<Vec<u8>> {
        let mut d = self.down.lock().unwrap();
        h.block_on(async { timeout(Duration::from_millis(400), d.recv()).await.ok().flatten() })
    }

    pub fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        *self.out.lock().unwrap() = None;
    }

    fn over(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    async fn tell(&self, v: Value) {
        let mut b = vec![b'J'];
        b.extend_from_slice(v.to_string().as_bytes());
        let _ = self.up.send(b).await;
    }

    /// Until it is closed: a link that breaks comes back by itself.
    pub async fn run(self: Arc<Self>, node: Arc<Node>, id: String, name: String) {
        let (mut was_on, mut tries) = (false, 0);
        while !self.over() {
            let r = self.once(&node, &id, &name, &mut was_on, &mut tries).await;
            *self.out.lock().unwrap() = None;
            if self.over() {
                break;
            }
            let why = r.err().map(|e| format!("{e:#}")).unwrap_or_else(|| "link lost".into());
            os::log(&format!("desktop: {why}"));
            tries += 1;
            if why == "refused" || why.starts_with("engine:") || (!was_on && tries >= 3) {
                self.tell(json!({ "state": "closed", "why": why })).await;
                break;
            }
            self.tell(json!({ "state": if was_on { "again" } else { "opening" } })).await;
            sleep(Duration::from_secs(2)).await;
        }
    }

    async fn once(&self, node: &Arc<Node>, id: &str, name: &str, was_on: &mut bool, tries: &mut i32) -> Result<()> {
        let (password, locked) = node.enter(id).await?;
        let (tx, rx, first) = node.desktop_of(id).await?;
        self.talk(tx, rx, first, &password, locked, name, was_on, tries).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn talk<W: AsyncWrite + Unpin, R: AsyncRead + Unpin>(&self, mut tx: W, mut rx: R, first: Vec<u8>, password: &str, locked: bool, name: &str, was_on: &mut bool, tries: &mut i32) -> Result<()> {
        let (out, mut queue) = mpsc::unbounded_channel::<Msg>();
        *self.out.lock().unwrap() = Some(out.clone());
        drop(out);
        let send = async {
            while let Some(m) = queue.recv().await {
                tx.write_all(&pack(&m)).await?;
            }
            let _ = tx.shutdown().await;
            Ok::<_, anyhow::Error>(())
        };
        let hear = async {
            let mut b = first;
            loop {
                while let Some((head, n)) = length(&b)? {
                    if b.len() < head + n {
                        b.reserve(head + n - b.len());
                        break;
                    }
                    let m = Msg::decode(&b[head..head + n])?;
                    b.drain(..head + n);
                    if let Some(s) = m.say {
                        self.on(s, password, locked, name, was_on, tries).await?;
                    }
                }
                // Silence: the engine asks for a sign of life every second.
                if timeout(Duration::from_secs(20), rx.read_buf(&mut b)).await.context("link lost")?? == 0 {
                    bail!("link lost");
                }
            }
            #[allow(unreachable_code)]
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! { r = send => r, r = hear => r }
    }

    async fn on(&self, s: Say, password: &str, locked: bool, name: &str, was_on: &mut bool, tries: &mut i32) -> Result<()> {
        match s {
            Say::Hash(h) => {
                let a = Sha256::new().chain_update(password).chain_update(&h.salt).finalize();
                let b = Sha256::new().chain_update(a).chain_update(&h.challenge).finalize();
                self.send(Say::Login(Login {
                    username: "127.0.0.1".into(),
                    password: b.to_vec(),
                    my_id: "nremote".into(),
                    my_name: name.into(),
                    options: Some(Options { quality: *self.quality.lock().unwrap(), no_audio: 2, decoding: Some(Decoding { vp9: 1, prefer: 1 }) }),
                    session: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos() as u64,
                    version: "1.5.0".into(),
                    platform: "Android".into(),
                }));
            }
            Say::LoginAnswer(LoginAnswer { how: Some(LoggedIn::Error(e)) }) => bail!("engine: {e}"),
            Say::LoginAnswer(LoginAnswer { how: Some(LoggedIn::Yes(p)) }) => {
                self.windows.store(p.platform != "Linux", Ordering::SeqCst);
                let n = p.displays.len() as i32;
                let old: Vec<i32> = self.shown.lock().unwrap().iter().copied().filter(|i| *i < n).collect();
                // A locked PC may ask for its password on any of its screens.
                let set = if locked { (0..n).collect() } else if old.is_empty() { vec![p.current.clamp(0, (n - 1).max(0))] } else { old };
                *self.screens.lock().unwrap() = p.displays;
                self.show(set).await;
                (*was_on, *tries) = (true, 0);
                self.tell(json!({ "state": "on" })).await;
            }
            // Screens added or taken away.
            Say::PeerInfo(p) if !p.displays.is_empty() => {
                let n = p.displays.len() as i32;
                let mut set: Vec<i32> = self.shown.lock().unwrap().iter().copied().filter(|i| *i < n).collect();
                if set.is_empty() {
                    set.push(0);
                }
                *self.screens.lock().unwrap() = p.displays;
                self.show(set).await;
            }
            Say::TestDelay(t) if !t.from_client => self.send(Say::TestDelay(t)),
            Say::Video(v) => {
                for f in v.vp9.map(|f| f.frames).unwrap_or_default() {
                    let mut b = Vec::with_capacity(f.data.len() + 3);
                    b.extend_from_slice(&[b'V', v.display as u8, f.key as u8]);
                    b.extend_from_slice(&f.data);
                    let _ = self.up.send(b).await;
                }
            }
            Say::Cursor(c) => {
                let colors = unpack(&c.colors)?;
                if c.w > 0 && c.h > 0 && colors.len() == (c.w * c.h * 4) as usize {
                    let mut b = vec![b'C'];
                    b.extend_from_slice(&c.id.to_be_bytes());
                    for n in [c.hot_x, c.hot_y, c.w, c.h] {
                        b.extend_from_slice(&n.to_be_bytes());
                    }
                    b.extend_from_slice(&colors);
                    let _ = self.up.send(b).await;
                }
            }
            Say::CursorId(id) => self.tell(json!({ "shape": id.to_string() })).await,
            Say::Place(p) => self.tell(json!({ "at": [p.x, p.y] })).await,
            Say::Clip(c) => self.clip(vec![c]).await,
            Say::Clips(c) => self.clip(c.clips).await,
            Say::Misc(Misc { other: Some(Other::Switch(s)) }) => {
                {
                    let mut all = self.screens.lock().unwrap();
                    match all.get_mut(s.display as usize) {
                        Some(d) if s.w > 0 && s.h > 0 => *d = Display { x: s.x, y: s.y, w: s.w, h: s.h },
                        _ => return Ok(()),
                    }
                }
                self.layout().await;
            }
            Say::Misc(Misc { other: Some(Other::Closed(why)) }) => bail!("closed there: {why}"),
            _ => {}
        }
        Ok(())
    }

    async fn clip(&self, all: Vec<Clip>) {
        if let Some(c) = all.into_iter().find(|c| c.format == 0) {
            let b = if c.compress { unpack(&c.content).unwrap_or_default() } else { c.content };
            if let Ok(s) = String::from_utf8(b) {
                self.tell(json!({ "clip": s })).await;
            }
        }
    }

    async fn layout(&self) {
        let v = json!({
            "displays": self.screens.lock().unwrap().iter().map(|d| [d.x, d.y, d.w, d.h]).collect::<Vec<_>>(),
            "shown": *self.shown.lock().unwrap(),
        });
        self.tell(v).await;
    }

    async fn show(&self, set: Vec<i32>) {
        self.ask_for(set);
        self.layout().await;
    }

    fn ask_for(&self, set: Vec<i32>) {
        if let [one] = set[..] {
            self.send(Other::Switch(Switch { display: one, ..Default::default() }));
        }
        self.send(Other::Capture(Capture { set: set.clone() }));
        for d in &set {
            self.send(Other::Refresh(*d));
        }
        *self.shown.lock().unwrap() = set;
    }

    fn send(&self, m: impl Into<Msg>) {
        if let Some(o) = self.out.lock().unwrap().as_ref() {
            let _ = o.send(m.into());
        }
    }

    fn control(&self, c: Control) {
        self.send(Say::Key(Key { down: true, what: Some(What::Control(c as i32)), ..Default::default() }));
    }

    pub fn act(&self, a: Act, h: &tokio::runtime::Handle) {
        match a {
            Act::Mouse { mask, x, y } => self.send(Say::Mouse(Mouse { mask, x, y })),
            Act::Key { code, down, caps, num } => {
                let mut modifiers = vec![];
                if caps {
                    modifiers.push(Control::CapsLock as i32);
                }
                if num {
                    modifiers.push(Control::NumLock as i32);
                }
                let what = Some(What::Place(place(code, self.windows.load(Ordering::SeqCst))));
                self.send(Say::Key(Key { down, press: false, what, modifiers, mode: 1 }))
            }
            Act::Text { text } => self.send(Say::Key(Key { down: false, press: true, what: Some(What::Text(text)), ..Default::default() })),
            Act::Clip { text } => self.send(Say::Clip(Clip { compress: false, content: text.into_bytes(), format: 0 })),
            Act::Show { set } => {
                let n = self.screens.lock().unwrap().len() as i32;
                let set: Vec<i32> = set.into_iter().filter(|i| (0..n).contains(i)).collect();
                if !set.is_empty() {
                    h.block_on(self.show(set));
                }
            }
            Act::Quality { q } => {
                *self.quality.lock().unwrap() = q;
                self.send(Other::Options(Options { quality: q, ..Default::default() }));
            }
            Act::Sas => self.control(Control::CtrlAltDel),
            Act::Lock => self.control(Control::LockScreen),
            Act::Restart => self.send(Other::Restart(true)),
            Act::Refresh { display } => self.send(Other::Refresh(display)),
        }
    }
}

/// How long the head of the next message is, and the message itself.
fn length(b: &[u8]) -> Result<Option<(usize, usize)>> {
    let Some(first) = b.first() else { return Ok(None) };
    let head = (first & 3) as usize + 1;
    if b.len() < head {
        return Ok(None);
    }
    let mut n = [0u8; 4];
    n[..head].copy_from_slice(&b[..head]);
    let n = (u32::from_le_bytes(n) >> 2) as usize;
    if n > MAX {
        bail!("too long a message");
    }
    Ok(Some((head, n)))
}

fn unpack(b: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    ruzstd::decoding::StreamingDecoder::new(b).map_err(|e| anyhow::anyhow!("{e}"))?.take(MAX as u64).read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the real engine (tool/engine-here.sh) and an empty terminal on its screen.
    #[test]
    fn with_the_engine() {
        let Ok(password) = std::env::var("ENGINE") else { return };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (h, d) = (rt.handle().clone(), Desk::new(3));
        let e = d.clone();
        rt.spawn(async move {
            let s = tokio::net::TcpStream::connect("127.0.0.1:21118").await.unwrap();
            let (rx, tx) = s.into_split();
            let r = e.talk(tx, rx, vec![], &password, false, "Tableta", &mut false, &mut 0).await;
            eprintln!("ended: {r:?}");
        });
        let mut ivf = vec![];
        let (mut frames, mut shapes, mut said) = (0u64, 0, String::new());
        let t = std::time::Instant::now();
        let mut step = 0;
        while t.elapsed() < Duration::from_secs(16) {
            if let Some(b) = d.next(&h) {
                match b[0] {
                    b'V' => {
                        if frames == 0 {
                            assert_eq!(b[2], 1, "starts with a whole picture");
                            ivf.extend_from_slice(b"DKIF\0\0\x20\0VP90");
                            ivf.extend_from_slice(&[0x80, 7, 0x38, 4, 30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                        }
                        ivf.extend_from_slice(&(b.len() as u32 - 3).to_le_bytes());
                        ivf.extend_from_slice(&frames.to_le_bytes());
                        ivf.extend_from_slice(&b[3..]);
                        frames += 1;
                    }
                    b'C' => shapes += 1,
                    _ => {
                        eprintln!("{:?} {}", t.elapsed(), String::from_utf8_lossy(&b[1..]));
                        said += &String::from_utf8_lossy(&b[1..]);
                    }
                }
            }
            let at = |s: u64| t.elapsed() > Duration::from_secs(s);
            let key = |code, down| d.act(Act::Key { code, down, caps: false, num: false }, &h);
            let click = |x, y| { for mask in [0, 9, 10] { d.act(Act::Mouse { mask, x, y }, &h); } };
            match step {
                0 if at(3) => { click(500, 400); step = 1 }
                1 if at(4) => { d.act(Act::Text { text: "echo salut 42 > /tmp/typed".into() }, &h); step = 2 }
                2 if at(6) => { key(28, true); key(28, false); step = 3 }
                // Ctrl+U and Up, by the place of the keys.
                3 if at(7) => { d.act(Act::Clip { text: "de pe tabletă".into() }, &h); d.act(Act::Show { set: vec![0, 1] }, &h); step = 31 }
                31 if at(8) => { d.act(Act::Text { text: "xclip -sel c -o > /tmp/pasted; printf din-pc | xclip -sel c".into() }, &h); step = 32 }
                32 if at(10) => { key(28, true); key(28, false); step = 4 }
                4 if at(14) => { std::fs::write("/tmp/desk.ivf", &ivf).unwrap(); step = 5 }
                _ => {}
            }
        }
        d.end();
        assert_eq!(std::fs::read_to_string("/tmp/pasted").unwrap(), "de pe tabletă");
        assert!(said.contains(r#"{"clip":"din-pc"}"#), "{said}");
        assert!(frames > 3 && shapes > 0, "{frames} pictures, {shapes} pointers");
        assert!(said.contains(r#""state":"on""#) && said.contains("[0,0,1920,1080],[1920,0,1280,1024]"), "{said}");
        assert_eq!(std::fs::read_to_string("/tmp/typed").unwrap(), "salut 42\n");
        eprintln!("{frames} pictures, {} bytes, {shapes} pointers", ivf.len());
    }
}
