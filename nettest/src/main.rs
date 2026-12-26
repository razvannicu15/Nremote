//! Nremote, connection test: one PC waits, the other connects with a short code.
//! Shows whether the link is direct, its latency and speed, and can wake the first
//! PC from sleep. It never gives access to the desktop or to files.
//!
//! The code IS the waiting PC's identity for this run, so it is only good for a
//! test: Nremote itself will use a full key kept on each PC.

use std::{
    io::{Write, stdin, stdout},
    net::{IpAddr, Ipv4Addr, UdpSocket},
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use iroh::{
    Endpoint, SecretKey, TransportAddr,
    endpoint::{Connection, presets},
};
use sha2::{Digest, Sha256};
use tokio::time::{sleep, timeout};

const ALPN: &[u8] = b"noraz/nremote-test/1";
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const RUN: Duration = Duration::from_secs(5);

fn main() {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/c", "chcp 65001 >nul"]).status();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    if let [mode, code] = args.as_slice() {
        // Used by the automatic check on GitHub.
        let r = match mode.as_str() {
            "wait" => rt.block_on(wait(code)),
            "connect" => rt.block_on(connect(code)),
            _ => Err(anyhow!("wait <cod> | connect <cod>")),
        };
        if let Err(e) = r {
            eprintln!("Eroare: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    println!("\n  Nremote, test de conexiune\n");
    loop {
        println!("  1  Așteaptă aici (pe PC-ul din garaj)");
        println!("  2  Conectează-te la celălalt PC");
        println!("  3  Trezește celălalt PC din sleep");
        println!("  0  Ieșire\n");
        let r = match ask("  Alege: ").as_deref() {
            Some("1") => rt.block_on(wait(&new_code())),
            Some("2") => match ask("  Codul de pe celălalt PC: ") {
                Some(c) => rt.block_on(connect(&c)),
                None => return,
            },
            Some("3") => wake(),
            Some("0") | None => return,
            _ => continue,
        };
        if let Err(e) = r {
            println!("\n  Nu a mers: {e:#}");
        }
        println!();
    }
}

fn ask(q: &str) -> Option<String> {
    print!("{q}");
    stdout().flush().ok()?;
    let mut s = String::new();
    match stdin().read_line(&mut s) {
        Ok(n) if n > 0 => Some(s.trim().to_string()),
        _ => None,
    }
}

/// Ten characters out of 32: 50 bits, new at every run.
fn new_code() -> String {
    let b = SecretKey::generate().to_bytes();
    let s: String = b[..10].iter().map(|x| ALPHABET[(x & 31) as usize] as char).collect();
    format!("{}-{}", &s[..5], &s[5..])
}

fn key(code: &str) -> Result<SecretKey> {
    let c: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    if c.len() != 10 {
        bail!("codul are 10 caractere");
    }
    let mut h = Sha256::new();
    h.update(b"nremote-test/1:");
    h.update(c.as_bytes());
    let k: [u8; 32] = h.finalize().into();
    Ok(SecretKey::from_bytes(&k))
}

async fn wait(code: &str) -> Result<()> {
    println!("\n  Se pregătește...");
    let ep = Endpoint::builder(presets::N0).secret_key(key(code)?).alpns(vec![ALPN.to_vec()]).bind().await?;
    timeout(Duration::from_secs(20), ep.online()).await.context("nu ajung la internet")?;
    println!("\n  Codul acestui PC:   {code}\n\n  Lasă fereastra deschisă. Se închide cu Ctrl+C.\n");
    while let Some(inc) = ep.accept().await {
        tokio::spawn(async move {
            let r: Result<()> = async {
                let conn = inc.await?;
                println!("  S-a conectat celălalt PC.");
                serve(&conn).await
            }
            .await;
            match r {
                Ok(()) => println!("  Test terminat.\n"),
                Err(e) => println!("  Conexiune întreruptă: {e:#}\n"),
            }
        });
    }
    Ok(())
}

async fn serve(conn: &Connection) -> Result<()> {
    loop {
        // The other side closes the connection when it is done.
        let Ok((mut tx, mut rx)) = conn.accept_bi().await else { return Ok(()) };
        let mut op = [0u8; 1];
        rx.read_exact(&mut op).await?;
        match &op {
            b"I" => {
                let macs: Vec<String> = macs().iter().map(|m| mac_text(m)).collect();
                tx.write_all(macs.join(" ").as_bytes()).await?;
                tx.finish()?;
            }
            b"D" => {
                let buf = vec![0u8; 128 * 1024];
                let t = Instant::now();
                while t.elapsed() < RUN {
                    tx.write_all(&buf).await?;
                }
                tx.finish()?;
            }
            b"U" => {
                let n = drain(&mut rx).await?;
                tx.write_all(&n.to_le_bytes()).await?;
                tx.finish()?;
            }
            _ => bail!("cerere necunoscută"),
        }
    }
}

async fn drain(rx: &mut iroh::endpoint::RecvStream) -> Result<u64> {
    let mut buf = vec![0u8; 128 * 1024];
    let mut n = 0u64;
    while let Some(k) = rx.read(&mut buf).await? {
        n += k as u64;
    }
    Ok(n)
}

async fn connect(code: &str) -> Result<()> {
    let id = key(code)?.public();
    println!("\n  Se conectează...");
    let ep = Endpoint::builder(presets::N0).bind().await?;
    let t = Instant::now();
    let conn = timeout(Duration::from_secs(30), ep.connect(id, ALPN))
        .await
        .context("celălalt PC nu răspunde. E pornit programul acolo și codul e corect?")??;
    println!("  Conectat în {:.1} s", t.elapsed().as_secs_f32());

    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.write_all(b"I").await?;
    tx.finish()?;
    let macs = String::from_utf8_lossy(&rx.read_to_end(4096).await?).to_string();
    let saved = std::fs::write(saved_file(), &macs).is_ok() && !macs.is_empty();

    // The direct path can take a few seconds to be found.
    for _ in 0..20 {
        if link(&conn).is_some_and(|l| l.0) {
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }

    let t = Instant::now();
    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.write_all(b"D").await?;
    tx.finish()?;
    let down = drain(&mut rx).await? as f64 / t.elapsed().as_secs_f64();

    let t = Instant::now();
    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.write_all(b"U").await?;
    let buf = vec![0u8; 128 * 1024];
    while t.elapsed() < RUN {
        tx.write_all(&buf).await?;
    }
    tx.finish()?;
    let got: [u8; 8] = rx.read_to_end(8).await?.try_into().map_err(|_| anyhow!("răspuns incomplet"))?;
    let up = u64::from_le_bytes(got) as f64 / t.elapsed().as_secs_f64();
    sleep(Duration::from_millis(500)).await;

    println!();
    match link(&conn) {
        Some((true, ms, at)) => println!("  Legătură:   DIRECTĂ ({at})\n  Întârziere: {ms:.1} ms"),
        Some((false, ms, _)) => println!("  Legătură:   prin releu\n  Întârziere: {ms:.1} ms"),
        None => println!("  Legătură:   necunoscută"),
    }
    println!("  De acolo:   {:.0} Mbit/s\n  Spre el:    {:.0} Mbit/s", down * 8.0 / 1e6, up * 8.0 / 1e6);
    if saved {
        println!("\n  Am reținut adresa lui. Pune-l în sleep și încearcă opțiunea 3.");
    }
    conn.close(0u32.into(), b"gata");
    ep.close().await;
    Ok(())
}

/// The path in use: direct or not, latency in ms, address.
fn link(conn: &Connection) -> Option<(bool, f64, String)> {
    conn.paths().iter().find(|p| p.is_selected()).map(|p| {
        let at = match p.remote_addr() {
            TransportAddr::Ip(a) => a.ip().to_string(),
            _ => String::new(),
        };
        (p.is_ip(), p.rtt().as_secs_f64() * 1000.0, at)
    })
}

fn saved_file() -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("nremote-test-mac.txt")
}

fn macs() -> Vec<[u8; 6]> {
    let mut v: Vec<[u8; 6]> = mac_address::MacAddressIterator::new()
        .map(|i| i.map(|m| m.bytes()).filter(|b| *b != [0; 6]).collect())
        .unwrap_or_default();
    v.sort();
    v.dedup();
    v
}

fn mac_text(m: &[u8; 6]) -> String {
    m.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

fn mac_parse(s: &str) -> Option<[u8; 6]> {
    let v: Vec<u8> = s.split(':').map(|x| u8::from_str_radix(x, 16)).collect::<Result<_, _>>().ok()?;
    v.try_into().ok()
}

fn magic(mac: &[u8; 6]) -> Vec<u8> {
    let mut p = vec![0xFF; 6];
    for _ in 0..16 {
        p.extend_from_slice(mac);
    }
    p
}

/// Wake-on-LAN: works only inside the same network.
fn wake() -> Result<()> {
    let text = std::fs::read_to_string(saved_file()).unwrap_or_default();
    let macs: Vec<[u8; 6]> = text.split_whitespace().filter_map(mac_parse).collect();
    if macs.is_empty() {
        bail!("conectează-te o dată la el cu opțiunea 2, cât e pornit");
    }
    // The PC's own address, to also reach its network's broadcast address.
    let probe = UdpSocket::bind("0.0.0.0:0")?;
    let own = probe.connect("1.1.1.1:53").and_then(|_| probe.local_addr()).ok().map(|a| a.ip());
    let mut to = vec![Ipv4Addr::BROADCAST];
    if let Some(IpAddr::V4(ip)) = own {
        let o = ip.octets();
        to.push(Ipv4Addr::new(o[0], o[1], o[2], 255));
    }
    let s = UdpSocket::bind((own.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED)), 0))?;
    s.set_broadcast(true)?;
    let mut sent = 0;
    for _ in 0..3 {
        for m in &macs {
            for a in &to {
                sent += s.send_to(&magic(m), (*a, 9)).is_ok() as u32;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if sent == 0 {
        bail!("rețeaua nu a lăsat semnalul să plece");
    }
    println!("\n  Semnal trimis. Așteaptă 10-20 de secunde, apoi încearcă din nou opțiunea 2.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_forgiving() {
        let c = new_code();
        let a = key(&c).unwrap().public();
        assert_eq!(a, key(&c.to_lowercase().replace('-', " ")).unwrap().public());
        assert!(key("ABC").is_err());
    }

    #[test]
    fn magic_packet() {
        let m = mac_parse("01:23:45:67:89:AB").unwrap();
        assert_eq!(mac_text(&m), "01:23:45:67:89:AB");
        let p = magic(&m);
        assert_eq!(p.len(), 102);
        assert_eq!(&p[96..], &m);
        assert!(mac_parse("zz").is_none());
    }
}
