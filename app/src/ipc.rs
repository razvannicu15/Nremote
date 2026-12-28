//! The window and the service talk over a local port, with a key only this
//! PC's user (and administrators) can read.

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

use crate::node::Node;

pub const PORT: u16 = 47823;
pub const TOKEN: &str = "ui.key";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    /// `quiet`: from the icon near the clock, no window is open.
    View {
        #[serde(default)]
        quiet: bool,
    },
    Open { id: String },
    Wake { id: String },
    Peek { code: String },
    Add { code: String },
    Remove { id: String },
    Rename { id: String, name: String },
    Stay { on: bool },
    Update,
    Later,
    /// Others need a yes on this PC, or not.
    Asks { on: bool, #[serde(default)] pin: String },
    Knock { id: String, yes: bool, #[serde(default)] always: bool },
    Always { id: String, on: bool, #[serde(default)] pin: String },
    SetPin { #[serde(default)] pin: String, new: String },
    /// Is this PC's own PIN right?
    MyPin { pin: String },
    /// The PIN of another PC.
    Pin { id: String, pin: String },
    /// The rest of the connection goes to that PC's files (files.rs).
    Files { id: String },
}

#[derive(Serialize, Deserialize)]
struct Ask {
    key: String,
    #[serde(flatten)]
    op: Op,
}

pub async fn serve(node: Arc<Node>, port: u16, key: String) -> Result<()> {
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    loop {
        let Ok((tcp, _)) = l.accept().await else { continue };
        let (node, key) = (node.clone(), key.clone());
        tokio::spawn(async move {
            let (rx, mut tx) = tcp.into_split();
            let mut line = String::new();
            let mut rx = tokio::io::BufReader::new(rx.take(64 * 1024));
            let read = tokio::time::timeout(Duration::from_secs(5), rx.read_line(&mut line));
            if !matches!(read.await, Ok(Ok(n)) if n > 0) {
                return;
            }
            let ask = serde_json::from_str::<Ask>(&line);
            if let Ok(Ask { key: k, op: Op::Files { id } }) = &ask {
                if *k == key {
                    rx.get_mut().set_limit(u64::MAX);
                    let _ = node.files(id, tokio::io::join(rx, tx)).await;
                    return;
                }
            }
            let r = match ask {
                Ok(a) if a.key == key => run(&node, a.op).await,
                _ => Err(anyhow!("refused")),
            };
            let v = match r {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "err": format!("{e:#}") }),
            };
            let _ = tx.write_all(format!("{v}\n").as_bytes()).await;
        });
    }
}

async fn run(n: &Arc<Node>, op: Op) -> Result<Value> {
    Ok(match op {
        Op::View { quiet } => {
            if !quiet {
                *n.window.lock().unwrap() = Some(std::time::Instant::now());
            }
            serde_json::to_value(n.view())?
        }
        Op::Open { id } => serde_json::to_value(n.open(&id).await?)?,
        Op::Wake { id } => json!(n.wake(&id).await?),
        Op::Peek { code } => json!(n.join(code, false).await?),
        Op::Add { code } => json!(n.join(code, true).await?),
        Op::Rename { id, name } => json!(n.rename(&id, &name)?),
        Op::Remove { id } => json!(n.remove(&id).await?),
        Op::Stay { on } => json!(n.set_stay(on)?),
        Op::Update => json!(n.update_now()),
        Op::Later => json!(n.update_later()),
        Op::Asks { on, pin } => json!(n.set_asks(on, &pin).await?),
        Op::Knock { id, yes, always } => json!(n.answer_knock(id.parse()?, yes, always)),
        Op::Always { id, on, pin } => json!(n.set_always(&id, on, &pin).await?),
        Op::SetPin { pin, new } => json!(n.set_pin(&pin, &new).await?),
        Op::MyPin { pin } => json!(n.may_change(&pin).await?),
        Op::Pin { id, pin } => json!(n.far_pin(&id, &pin).await?),
        Op::Files { .. } => bail!("not here"),
    })
}

/// A connection that speaks to another PC's files.
pub fn files(dir: &Path, port: u16, id: &str) -> Result<TcpStream> {
    let key = std::fs::read_to_string(dir.join(TOKEN)).context("key")?.trim().to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port)).context("service")?;
    s.write_all(format!("{}\n", serde_json::to_string(&Ask { key, op: Op::Files { id: id.into() } })?).as_bytes())?;
    Ok(s)
}

pub fn call<T: DeserializeOwned>(dir: &Path, port: u16, op: Op) -> Result<T> {
    let key = std::fs::read_to_string(dir.join(TOKEN)).context("key")?.trim().to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port)).context("service")?;
    s.set_read_timeout(Some(Duration::from_secs(90)))?;
    s.write_all(format!("{}\n", serde_json::to_string(&Ask { key, op })?).as_bytes())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    let mut v: Value = serde_json::from_str(&line)?;
    if let Some(e) = v.get("err").and_then(|e| e.as_str()) {
        bail!("{e}");
    }
    Ok(serde_json::from_value(v["ok"].take())?)
}
