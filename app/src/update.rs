//! Updates from noraz.ro. Only packages signed with our key are installed, only
//! while nobody works through this PC, and a watcher (a copy of the version that
//! worked) puts the old one back if the new one doesn't come up.

use std::{path::Path, sync::{Arc, atomic::Ordering}, time::Duration};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::time::{sleep, timeout};

use crate::{node::Node, os, state::now};

/// Set by the build on GitHub; a build made elsewhere doesn't update itself.
pub const VERSION: &str = match option_env!("NREMOTE_VERSION") { Some(v) => v, None => env!("CARGO_PKG_VERSION") };
const BUILD: &str = match option_env!("NREMOTE_BUILD") { Some(v) => v, None => "0" };
const PUBLIC: &str = match option_env!("NREMOTE_PUBLIC") { Some(v) => v, None => "" };
const ACCESS: &str = match option_env!("NREMOTE_ACCESS") { Some(v) => v, None => "" };
const SITE: &str = "https://noraz.ro/nremote/get.php";

#[derive(Deserialize, Clone, Debug)]
struct Package {
    version: String,
    build: u64,
    size: u64,
    sha256: String,
    sig: String,
}

/// Written before installing, deleted by the new version once it works.
#[derive(Serialize, Deserialize, Default)]
struct Pending {
    build: u64,
    /// When the watcher gives up on the new version.
    until: u64,
}

impl Package {
    fn check(&self, public: &str) -> Result<()> {
        let key: iroh::PublicKey = public.parse().context("no key")?;
        let sig: [u8; 64] = hex::decode(&self.sig)?.try_into().ok().context("signature")?;
        let text = format!("nremote-update/1\n{}\n{}\n{}\n{}", self.version, self.build, self.size, self.sha256);
        key.verify(text.as_bytes(), &iroh::Signature::from_bytes(&sig)).context("signature")?;
        Ok(())
    }
}

fn read<T: serde::de::DeserializeOwned>(f: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(f).ok()?).ok()
}

pub async fn run(node: Arc<Node>) {
    let dir = os::data_dir();
    let pending = dir.join("pending.json");
    if pending.exists() {
        // The restart that ends an update: prove that this version works.
        while !node.online().await {
            sleep(Duration::from_secs(10)).await;
        }
        let _ = std::fs::remove_file(&pending);
        os::log(&format!("version {VERSION} works"));
        let _ = std::fs::remove_dir_all(dir.join("update"));
    }
    if PUBLIC.is_empty() {
        return;
    }
    let site = std::fs::read_to_string(dir.join("update-site.txt")).map(|s| s.trim().to_string()).unwrap_or(SITE.into());
    let test = site != SITE;
    let _ = timeout(Duration::from_secs(if test { 5 } else { 90 }), node.install_now.notified()).await;
    loop {
        match step(&node, &dir, &site).await {
            Ok(_) => node.set_update("latest"),
            Err(e) => {
                os::log(&format!("update: {e:#}"));
                node.set_update("error");
            }
        }
        // Until next time, or until the button.
        let _ = timeout(Duration::from_secs(if test { 10 } else { 3 * 3600 }), node.install_now.notified()).await;
    }
}

fn client() -> Result<reqwest::Client> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    Ok(reqwest::Client::builder().user_agent("Nremote").connect_timeout(Duration::from_secs(15)).build()?)
}

async fn step(node: &Node, dir: &Path, site: &str) -> Result<()> {
    node.set_update("checking");
    let http = client()?;
    let get = |f: &str| http.get(format!("{site}?f={f}")).header("X-Nremote", ACCESS);
    let p: Package = serde_json::from_str(&timeout(Duration::from_secs(40), async { get("version").send().await?.error_for_status()?.text().await }).await??)?;
    p.check(PUBLIC)?;
    if p.build <= BUILD.parse().unwrap_or(0) {
        return Ok(());
    }
    // A version that failed here gets another chance after a day.
    if let Some((b, t)) = read::<(u64, u64)>(&dir.join("failed.json")) {
        if b == p.build && now() < t + 24 * 3600 && !node.asked.load(Ordering::SeqCst) {
            return Ok(());
        }
    }
    let up = dir.join("update");
    std::fs::create_dir_all(&up)?;
    let file = up.join("nremote-update.exe");
    if !same(&file, &p) {
        node.set_update("downloading");
        let mut r = get("setup").send().await?.error_for_status()?;
        let mut b = Vec::with_capacity(p.size.min(200 << 20) as usize);
        while let Some(c) = timeout(Duration::from_secs(60), r.chunk()).await?? {
            b.extend_from_slice(&c);
            if b.len() as u64 > p.size {
                bail!("too long");
            }
        }
        std::fs::write(&file, b)?;
        if !same(&file, &p) {
            let _ = std::fs::remove_file(&file);
            bail!("the package doesn't match");
        }
    }
    *node.update.lock().unwrap() = Some(p.version.clone());
    // The right moment: nobody connected and the window closed, or the button.
    node.set_update("ready");
    loop {
        let asked = node.asked.load(Ordering::SeqCst) || timeout(Duration::from_secs(5), node.install_now.notified()).await.is_ok();
        let window = node.window.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(10));
        if asked || node.idle() && !window {
            break;
        }
    }
    os::log(&format!("installing {}", p.version));
    node.set_update("installing");
    // Time for the window to see it and to arrange its return.
    sleep(Duration::from_secs(3)).await;
    install(dir, &file, p.build)?;
    // The installer stops this service; if it doesn't, the watcher has the last word.
    sleep(Duration::from_secs(1800)).await;
    Ok(())
}

fn same(f: &Path, p: &Package) -> bool {
    std::fs::read(f).is_ok_and(|b| b.len() as u64 == p.size && hex::encode(Sha256::digest(&b)) == p.sha256.to_lowercase())
}

fn detached(exe: &Path, args: &[&str]) -> Result<()> {
    let mut c = std::process::Command::new(exe);
    c.args(args);
    // No window, and not tied to this service's end.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x0000_0200);
    c.spawn()?;
    Ok(())
}

fn install(dir: &Path, setup: &Path, build: u64) -> Result<()> {
    let wait = std::fs::read_to_string(dir.join("update-wait.txt")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(15 * 60);
    let old = dir.join("previous.exe");
    std::fs::copy(std::env::current_exe()?, &old)?;
    std::fs::write(dir.join("pending.json"), serde_json::to_vec(&Pending { build, until: now() + wait })?)?;
    detached(&old, &["watch"])?;
    detached(setup, &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"])
}

/// Runs from the copy of the old version.
#[cfg(windows)]
pub fn watch() -> Result<()> {
    let dir = os::data_dir();
    let pending = dir.join("pending.json");
    loop {
        let Some(p) = read::<Pending>(&pending) else { return Ok(()) };
        if now() >= p.until {
            os::log(&format!("build {} doesn't work, back to the old one", p.build));
            std::fs::write(dir.join("failed.json"), serde_json::to_vec(&(p.build, now()))?)?;
            let _ = crate::service::stop(false);
            let _ = os::quiet("taskkill", &["/F", "/IM", "Nremote.exe"]);
            let _ = os::quiet("taskkill", &["/F", "/IM", "nremote-update.exe"]);
            std::thread::sleep(Duration::from_secs(2));
            let to = std::path::PathBuf::from(std::env::var_os("ProgramFiles").context("ProgramFiles")?).join("Nremote").join("Nremote.exe");
            std::fs::copy(std::env::current_exe()?, to)?;
            std::fs::remove_file(&pending)?;
            return crate::service::start();
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_signature() {
        let k = iroh::SecretKey::generate();
        let mut p = Package { version: "0.1.9".into(), build: 9, size: 5, sha256: "ab".into(), sig: String::new() };
        p.sig = hex::encode(k.sign(b"nremote-update/1\n0.1.9\n9\n5\nab").to_bytes());
        let public = k.public().to_string();
        assert!(p.check(&public).is_ok());
        assert!(p.check(&iroh::SecretKey::generate().public().to_string()).is_err());
        assert!(p.check("").is_err());
        p.sha256 = "ac".into();
        assert!(p.check(&public).is_err());
    }
}
