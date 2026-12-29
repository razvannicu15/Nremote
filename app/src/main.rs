#![cfg_attr(windows, windows_subsystem = "windows")]
//! Nremote by norAz: the desktops of your own PCs, from any of them.
//!
//! One program, two parts: a service that always runs (node.rs) and the window
//! (ui.rs). The desktop itself is shown by RustDesk, unmodified, reachable only
//! through the service's own encrypted link.

mod files;
mod files_ui;
mod ipc;
mod node;
mod os;
mod package;
#[cfg(windows)]
mod service;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod tray;
mod state;
mod ui;
mod update;
mod wol;

use std::{path::{Path, PathBuf}, sync::{Arc, atomic::Ordering}};

use anyhow::{Context, Result};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let r = match a.as_slice() {
        [] => ui::run(None, None, false),
        // At sign-in: only the icon near the clock.
        ["tray"] => ui::run(None, None, true),
        ["demo", screen] => ui::run(Some(screen.to_string()), None, false),
        #[cfg(windows)]
        ["service"] => service::run(),
        #[cfg(windows)]
        ["install", user] => service::install(user),
        #[cfg(windows)]
        ["stop"] => service::stop(false),
        #[cfg(windows)]
        ["uninstall"] => service::stop(true),
        #[cfg(windows)]
        ["watch"] => update::watch(),
        // For checks: a second "PC" on the same computer, and direct commands.
        ["node", dir, port] => run_node(PathBuf::from(dir), port),
        // Beside the desktop window of a PC, and its files.
        #[cfg(windows)]
        ["session", port, id, name] => session::run(port, id, name),
        // The question about a new version, in a small window of its own.
        ["ask", version] => ui::run(None, Some((ui::ASK.into(), version.to_string())), false),
        // Someone wants to get in, and this PC asks first.
        ["knock", id, name] => ui::run(None, Some((format!("{}{id}", ui::KNOCK), name.to_string())), false),
        ["files", id, name] => ui::run(None, Some((id.to_string(), name.to_string())), false),
        ["copy", dir, port, id, way, src, name, dst] => copy(dir, port, id, way, src, name, dst),
        ["ctl", dir, port, op] => ctl(dir, port, op),
        _ => Err(anyhow::anyhow!("unknown command")),
    };
    if let Err(e) = r {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

pub fn ui_key(dir: &Path) -> Result<String> {
    let f = dir.join(ipc::TOKEN);
    if let Ok(k) = std::fs::read_to_string(&f) {
        if k.trim().len() == 64 {
            return Ok(k.trim().into());
        }
    }
    let k = hex::encode(iroh::SecretKey::generate().to_bytes());
    std::fs::write(f, &k)?;
    Ok(k)
}

pub async fn start(dir: PathBuf, port: u16, engine_port: u16) -> Result<Arc<node::Node>> {
    std::fs::create_dir_all(&dir)?;
    let key = ui_key(&dir)?;
    let name = std::env::var("NREMOTE_NAME").unwrap_or_else(|_| os::pc_name());
    let n = node::Node::start(state::State::load(dir, &name, os::macs())?, engine_port).await?;
    let (a, b) = (n.clone(), n.clone());
    tokio::spawn(async move {
        if let Err(e) = ipc::serve(a, port, key).await {
            os::log(&format!("local port: {e:#}"));
        }
    });
    let c = n.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            if c.new_cards(os::macs()) {
                #[cfg(windows)]
                os::log(&format!("wake-on-lan: {}", os::allow_wake()));
            }
        }
    });
    os::stay_awake(move || (b.guests.load(Ordering::SeqCst) > 0, b.st.lock().unwrap().stay, b.just_woke()));
    Ok(n)
}

fn run_node(dir: PathBuf, port: &str) -> Result<()> {
    let port = port.parse()?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let _n = start(dir, port, os::ENGINE_PORT).await?;
        std::future::pending::<()>().await;
        Ok(())
    })
}

/// Copies like the window does (for checks): `to` or `from` the other PC.
fn copy(dir: &str, port: &str, id: &str, way: &str, src: &str, name: &str, dst: &str) -> Result<()> {
    let (dir, port, id): (PathBuf, u16, String) = (dir.into(), port.parse()?, id.into());
    let far = files::Side::There(Arc::new(move || ipc::files(&dir, port, &id)));
    let (a, b) = if way == "to" { (files::Side::Here, far) } else { (far, files::Side::Here) };
    let t = std::time::Instant::now();
    let p = files::Plan::new(a, src.into(), vec![name.into()], b, dst.into(), false)?;
    let done = p.run(false, &mut |_, _| true)?;
    println!("{done} {} clashes, {:.0} MB/s", p.clashes, p.total as f64 / 1e6 / t.elapsed().as_secs_f64());
    Ok(())
}

fn ctl(dir: &str, port: &str, op: &str) -> Result<()> {
    let op: ipc::Op = serde_json::from_str(op).context("command")?;
    let v: serde_json::Value = ipc::call(Path::new(dir), port.parse()?, op)?;
    println!("{v}");
    Ok(())
}
