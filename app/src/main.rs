#![cfg_attr(windows, windows_subsystem = "windows")]
//! Nremote by norAz: the desktops of your own PCs, from any of them.
//!
//! One program, two parts: a service that always runs (node.rs) and the window
//! (ui.rs). The desktop itself is shown by RustDesk, unmodified, reachable only
//! through the service's own encrypted link.

mod ipc;
mod node;
mod os;
#[cfg(windows)]
mod service;
mod state;
mod ui;
mod update;

use std::{path::{Path, PathBuf}, sync::{Arc, atomic::Ordering}};

use anyhow::{Context, Result};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let r = match a.as_slice() {
        [] => ui::run(None),
        ["demo", screen] => ui::run(Some(screen.to_string())),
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
    let n = node::Node::start(dir, engine_port).await?;
    let (a, b) = (n.clone(), n.clone());
    tokio::spawn(async move {
        if let Err(e) = ipc::serve(a, port, key).await {
            os::log(&format!("local port: {e:#}"));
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

fn ctl(dir: &str, port: &str, op: &str) -> Result<()> {
    let op: ipc::Op = serde_json::from_str(op).context("command")?;
    let v: serde_json::Value = ipc::call(Path::new(dir), port.parse()?, op)?;
    println!("{v}");
    Ok(())
}
