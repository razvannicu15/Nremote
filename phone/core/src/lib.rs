//! The phone's side: the same link, list and file code as on the PCs (app/src),
//! behind one function that takes and gives JSON. The screens are in Kotlin.
#![allow(dead_code)]

mod desk;
mod engine;
#[path = "../../../app/src/files.rs"]
mod files;
#[path = "../../../app/src/node.rs"]
mod node;
#[path = "../../../app/src/package.rs"]
mod package;
#[path = "../../../app/src/state.rs"]
mod state;
#[path = "../../../app/src/wol.rs"]
mod wol;

#[cfg(target_os = "android")]
mod android;

/// What the shared code expects from the system it runs on.
mod os {
    pub fn log(s: &str) {
        #[cfg(target_os = "android")]
        crate::android::log(s);
        #[cfg(not(target_os = "android"))]
        eprintln!("{s}");
    }

    /// Never asked: nobody goes into a phone.
    pub fn locked() -> bool {
        false
    }

    /// Only laptops have one.
    pub fn lid(_: bool, _: Option<u32>) -> Option<u32> {
        None
    }
}

mod update {
    /// Another one only in the check on GitHub.
    pub const SITE: &str = match option_env!("NREMOTE_SITE") { Some(v) => v, None => "https://noraz.ro/nremote/get.php" };
    pub const VERSION: &str = match option_env!("NREMOTE_VERSION") { Some(v) => v, None => env!("CARGO_PKG_VERSION") };
    pub const BUILD: &str = match option_env!("NREMOTE_BUILD") { Some(v) => v, None => "0" };
    pub const PUBLIC: &str = match option_env!("NREMOTE_PUBLIC") { Some(v) => v, None => "" };
    pub const ACCESS: &str = match option_env!("NREMOTE_ACCESS") { Some(v) => v, None => "" };
}

use std::{
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::runtime::{Handle, Runtime};

use files::{Plan, Side};
use node::Node;

/// Lives while the app is unlocked.
struct Session {
    rt: Runtime,
    node: Arc<Node>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static DESK: Mutex<Option<Arc<desk::Desk>>> = Mutex::new(None);
static JOB: Mutex<Option<Arc<Job>>> = Mutex::new(None);

struct Job {
    plan: Plan,
    stop: AtomicBool,
    now: Mutex<Progress>,
}

#[derive(Clone, Default)]
struct Progress {
    /// planned, running, done, stopped, error
    state: &'static str,
    file: String,
    done: u64,
    error: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Op {
    View,
    Wake { id: String },
    Peek { code: String },
    Add { code: String },
    Remove { id: String },
    Rename { id: String, name: String },
    Network,
    // Files; an empty id is the phone itself.
    Drives { id: String },
    List { id: String, path: String },
    Mkdir { id: String, path: String },
    Move { id: String, from: String, to: String },
    Delete { id: String, path: String },
    Plan { from: String, src: String, names: Vec<String>, to: String, dst: String, moving: bool },
    Go { replace: bool },
    Job,
    Stop,
    /// The desktop of a PC: one at a time.
    Desk { id: String, quality: i32 },
    Act { act: desk::Act },
    /// The PIN of a PC that asks before letting anyone in; empty: does it have one?
    Pin { id: String, pin: String },
    EndDesk,
    /// How to ask the site, and whether what it says is really ours and newer.
    Site,
    Newer { text: String },
    Check { text: String, file: String },
}

pub fn start(dir: &str, key: &str, name: &str) -> Result<()> {
    let mut s = SESSION.lock().unwrap();
    if s.is_some() {
        return Ok(());
    }
    let key: [u8; 32] = hex::decode(key)?.try_into().ok().context("key")?;
    let st = state::State::open(PathBuf::from(dir), name, vec![], true, Some(key))?;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
    let node = rt.block_on(Node::start(st, 0))?;
    *s = Some(Session { rt, node });
    Ok(())
}

pub fn stop() {
    let s = SESSION.lock().unwrap().take();
    end_desk();
    *JOB.lock().unwrap() = None;
    if let Some(s) = s {
        s.rt.block_on(s.node.close());
        s.rt.shutdown_background();
    }
}

fn end_desk() {
    if let Some(d) = DESK.lock().unwrap().take() {
        d.end();
    }
}

/// What the desktop has to show next; waits a little for it.
pub fn next() -> Option<Vec<u8>> {
    let d = DESK.lock().unwrap().clone()?;
    let (h, _) = session().ok()?;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.next(&h))).ok().flatten()
}

fn session() -> Result<(Handle, Arc<Node>)> {
    let s = SESSION.lock().unwrap();
    let s = s.as_ref().context("locked")?;
    Ok((s.rt.handle().clone(), s.node.clone()))
}

/// A PC's files, through the link. The two ends of the local connection check
/// that they belong together, so no other app can slip in between.
fn side(id: &str) -> Result<Side> {
    if id.is_empty() {
        return Ok(Side::Here);
    }
    let (h, node) = session()?;
    let id = id.to_string();
    Ok(Side::There(Arc::new(move || {
        let l = TcpListener::bind("127.0.0.1:0")?;
        let near = TcpStream::connect(l.local_addr()?)?;
        let far = loop {
            let (s, who) = l.accept()?;
            if who == near.local_addr()? {
                break s;
            }
        };
        far.set_nonblocking(true)?;
        let (node, id) = (node.clone(), id.clone());
        h.spawn(async move {
            if let Ok(s) = tokio::net::TcpStream::from_std(far) {
                if let Err(e) = node.files(&id, s).await {
                    os::log(&format!("files: {e:#}"));
                }
            }
        });
        Ok(near)
    })))
}

pub fn call(text: &str) -> String {
    let r = std::panic::catch_unwind(|| serde_json::from_str(text).map_err(Into::into).and_then(run)).unwrap_or_else(|_| Err(anyhow::anyhow!("panic")));
    match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": format!("{e:#}") }),
    }
    .to_string()
}

fn run(op: Op) -> Result<Value> {
    Ok(match op {
        Op::View => serde_json::to_value(session()?.1.view())?,
        Op::Wake { id } => {
            let (h, n) = session()?;
            json!(h.block_on(n.wake(&id))?)
        }
        Op::Peek { code } => {
            let (h, n) = session()?;
            json!(h.block_on(n.join(code, false))?)
        }
        Op::Add { code } => {
            let (h, n) = session()?;
            json!(h.block_on(n.join(code, true))?)
        }
        Op::Remove { id } => {
            let (h, n) = session()?;
            json!(h.block_on(n.remove(&id))?)
        }
        Op::Rename { id, name } => {
            let (h, n) = session()?;
            let _g = h.enter();
            json!(n.rename(&id, &name)?)
        }
        Op::Network => {
            let (h, n) = session()?;
            json!(h.block_on(n.network_changed()))
        }
        Op::Drives { id } => serde_json::to_value(side(&id)?.drives()?)?,
        Op::List { id, path } => serde_json::to_value(side(&id)?.list(&path)?)?,
        Op::Mkdir { id, path } => json!(side(&id)?.mkdir(&path)?),
        Op::Move { id, from, to } => json!(side(&id)?.rename(&from, &to)?),
        Op::Delete { id, path } => json!(side(&id)?.delete(&path)?),
        Op::Plan { from, src, names, to, dst, moving } => {
            if JOB.lock().unwrap().as_ref().is_some_and(|j| j.now.lock().unwrap().state == "running") {
                bail!("busy");
            }
            let plan = Plan::new(side(&from)?, src, names, side(&to)?, dst, moving)?;
            let v = json!({ "clashes": plan.clashes, "total": plan.total });
            *JOB.lock().unwrap() = Some(Arc::new(Job { plan, stop: AtomicBool::new(false), now: Mutex::new(Progress { state: "planned", ..Default::default() }) }));
            v
        }
        Op::Go { replace } => {
            let j = JOB.lock().unwrap().clone().context("no plan")?;
            j.now.lock().unwrap().state = "running";
            std::thread::spawn(move || {
                let r = j.plan.run(replace, &mut |file, n| {
                    let mut p = j.now.lock().unwrap();
                    if p.file != file {
                        p.file = file.into();
                    }
                    p.done += n;
                    !j.stop.load(Ordering::SeqCst)
                });
                let mut p = j.now.lock().unwrap();
                match r {
                    Ok(true) => p.state = "done",
                    Ok(false) => p.state = "stopped",
                    Err(e) => {
                        p.state = "error";
                        p.error = format!("{e:#}");
                    }
                }
            });
            json!(true)
        }
        Op::Job => match JOB.lock().unwrap().clone() {
            Some(j) => {
                let p = j.now.lock().unwrap().clone();
                let arrived = if p.state == "done" { j.plan.arrive().into_iter().take(1000).collect() } else { vec![] };
                json!({ "state": p.state, "file": p.file, "done": p.done, "total": j.plan.total, "error": p.error, "arrived": arrived })
            }
            None => json!({ "state": "none" }),
        },
        Op::Stop => {
            if let Some(j) = JOB.lock().unwrap().as_ref() {
                j.stop.store(true, Ordering::SeqCst);
            }
            json!(true)
        }
        Op::Desk { id, quality } => {
            let (h, n) = session()?;
            end_desk();
            let d = desk::Desk::new(quality);
            *DESK.lock().unwrap() = Some(d.clone());
            let name = n.view().name;
            h.spawn(d.run(n, id, name));
            json!(true)
        }
        Op::Act { act } => {
            let (h, _) = session()?;
            let d = DESK.lock().unwrap().clone().context("no desktop")?;
            d.act(act, &h);
            json!(true)
        }
        Op::Pin { id, pin } => {
            let (h, n) = session()?;
            json!(h.block_on(n.far_pin(&id, &pin))?)
        }
        Op::EndDesk => json!(end_desk()),
        Op::Site => json!({ "url": update::SITE, "version": update::VERSION, "access": update::ACCESS, "updates": !update::PUBLIC.is_empty() }),
        Op::Newer { text } => {
            let p: package::Package = serde_json::from_str(&text)?;
            p.check("phone", update::PUBLIC)?;
            let new = p.build > update::BUILD.parse().unwrap_or(0);
            json!({ "newer": new, "version": p.version, "size": p.size })
        }
        Op::Check { text, file } => {
            let p: package::Package = serde_json::from_str(&text)?;
            p.check("phone", update::PUBLIC)?;
            json!(p.is(Path::new(&file)))
        }
    })
}
