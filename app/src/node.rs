//! The part that always runs: keeps a direct, encrypted link to every PC in the
//! list, carries the desktop through it, and wakes PCs that sleep.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering}},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use iroh::{
    Endpoint, EndpointId,
    endpoint::{ConnectOptions, Connection, ConnectionError, QuicTransportConfig, RecvStream, SendStream, VarInt, presets},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{io::AsyncWriteExt, net::{TcpListener, TcpStream}, sync::watch, time::{sleep, timeout}};

use crate::{os, state::{CodeKeys, Member, State}};

const ALPN: &[u8] = b"noraz/nremote/2";
/// Before 0.1.3 only the PC that called could ask for something.
const ALPN_OLD: &[u8] = b"noraz/nremote/1";
const ALPN_PAIR: &[u8] = b"noraz/nremote/pair/1";
/// Answers to a PC that isn't in the list: not known here (yet), or taken off.
const UNKNOWN: u32 = 1;
const REMOVED: u32 = 2;
const MAX_MSG: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    On,
    Waking,
    Sleep,
    Off,
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// Goes through a relay, not straight.
    #[serde(default)]
    pub relay: bool,
    #[serde(default)]
    pub phone: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct View {
    pub name: String,
    pub code: Option<String>,
    pub code_left: u64,
    pub peers: Vec<PeerView>,
    pub stay: bool,
    #[serde(default)]
    pub asks: bool,
    #[serde(default)]
    pub has_pin: bool,
    /// Who gets in without a question.
    #[serde(default)]
    pub always: Vec<String>,
    /// Who stands at the door now: (id, name).
    #[serde(default)]
    pub knocks: Vec<(String, String)>,
    pub version: String,
    #[serde(default)]
    pub update: Option<String>,
    /// checking, downloading, ready, installing, latest, error
    #[serde(default)]
    pub update_state: String,
    /// A new version waits for a yes, and it is time to ask.
    #[serde(default)]
    pub update_ask: bool,
    /// Names of the PCs whose user is on this desktop now.
    #[serde(default)]
    pub guests: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Opened {
    pub port: u16,
    pub password: String,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Serialize, Deserialize)]
struct Join {
    proof: String,
    /// Empty: only asks who is there. Otherwise the list to enter.
    list: Vec<Member>,
}

pub struct Node {
    ep: Endpoint,
    pub st: Mutex<State>,
    links: Mutex<HashMap<EndpointId, Connection>>,
    said: Mutex<HashMap<EndpointId, Status>>,
    waking: Mutex<HashMap<EndpointId, Instant>>,
    doors: Mutex<HashMap<EndpointId, u16>>,
    changed: watch::Sender<u64>,
    awake_until: Mutex<Option<Instant>>,
    /// Desktop connections other PCs have open to this one.
    pub guests: AtomicUsize,
    /// Desktop connections this one has open to others.
    visits: AtomicUsize,
    /// Last time the window asked for news.
    pub window: Mutex<Option<Instant>>,
    /// A newer version, downloaded and checked.
    pub update: Mutex<Option<String>>,
    pub install_now: tokio::sync::Notify,
    /// "Later": no question before this moment.
    pub later: AtomicU64,
    /// The user pressed the button: no waiting for a quiet moment.
    pub asked: AtomicBool,
    on_desktop: Mutex<Vec<EndpointId>>,
    /// Who was let in, and until when a new connection needs no new yes.
    /// The second number: how many seconds more after the work ends.
    let_in: Mutex<HashMap<EndpointId, (u64, u64)>>,
    /// Wrong PINs, typed here and elsewhere.
    tries: [tokio::sync::Mutex<crate::state::Tries>; 2],
    /// Who was turned away: no new question for a while.
    turned: Mutex<HashMap<EndpointId, Instant>>,
    knocks: Mutex<Vec<EndpointId>>,
    update_state: Mutex<&'static str>,
    engine_port: u16,
}

fn builder() -> iroh::endpoint::Builder {
    let t = QuicTransportConfig::builder()
        .keep_alive_interval(Duration::from_secs(4))
        .max_idle_timeout(Some(Duration::from_secs(14).try_into().expect("in range")))
        .stream_receive_window(VarInt::from_u32(8 << 20))
        .receive_window(VarInt::from_u32(32 << 20))
        .build();
    Endpoint::builder(presets::N0).transport_config(t)
}

async fn send<T: Serialize>(tx: &mut SendStream, v: &T) -> Result<()> {
    tx.write_all(&serde_json::to_vec(v)?).await?;
    tx.finish()?;
    Ok(())
}

async fn recv<T: DeserializeOwned>(rx: &mut RecvStream) -> Result<T> {
    Ok(serde_json::from_slice(&rx.read_to_end(MAX_MSG).await?)?)
}

/// One question, one answer.
async fn ask<Q: Serialize, A: DeserializeOwned>(c: &Connection, op: u8, q: &Q) -> Result<A> {
    // For the password someone over there may have to say yes first.
    timeout(Duration::from_secs(if op == b'P' { 50 } else { 15 }), async {
        let (mut tx, mut rx) = c.open_bi().await?;
        tx.write_all(&[op]).await?;
        send(&mut tx, q).await?;
        recv(&mut rx).await
    })
    .await
    .context("no answer")?
}

impl Node {
    pub async fn start(st: State, engine_port: u16) -> Result<Arc<Self>> {
        let ep = builder().secret_key(st.key()?).alpns(vec![ALPN.to_vec(), ALPN_OLD.to_vec()]).bind().await?;
        let n = Arc::new(Self {
            ep,
            st: Mutex::new(st),
            links: Default::default(),
            said: Default::default(),
            waking: Default::default(),
            doors: Default::default(),
            changed: watch::channel(0).0,
            awake_until: Default::default(),
            guests: AtomicUsize::new(0),
            visits: AtomicUsize::new(0),
            window: Default::default(),
            update: Default::default(),
            install_now: Default::default(),
            later: AtomicU64::new(0),
            asked: AtomicBool::new(false),
            on_desktop: Default::default(),
            let_in: Default::default(),
            tries: Default::default(),
            turned: Default::default(),
            knocks: Default::default(),
            update_state: Default::default(),
            engine_port,
        });
        tokio::spawn(n.clone().accept());
        tokio::spawn(n.clone().keep_links());
        tokio::spawn(n.clone().offer_code());
        Ok(n)
    }

    /// Changes the state, saves it and tells everyone.
    fn edit<R>(&self, f: impl FnOnce(&mut State) -> R) -> Result<R> {
        let r = {
            let mut s = self.st.lock().unwrap();
            let r = f(&mut s);
            s.save()?;
            r
        };
        self.changed.send_modify(|n| *n += 1);
        Ok(r)
    }

    /// A network card that wasn't there before (some only show up with the cable in):
    /// the others need its address to wake this PC. True if there was one.
    pub fn new_cards(&self, now: Vec<String>) -> bool {
        let id = self.ep.id();
        let new: Vec<String> = {
            let s = self.st.lock().unwrap();
            let Some(m) = s.find(&id) else { return false };
            now.into_iter().filter(|x| !m.macs.contains(x)).collect()
        };
        !new.is_empty()
            && self
                .edit(|s| {
                    if let Some(m) = s.members.iter_mut().find(|m| m.id == id) {
                        m.macs.extend(new);
                        m.rev += 1;
                    }
                })
                .is_ok()
    }

    /// Tries the missing links again now (after waking up, for one).
    pub fn poke(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    fn link(&self, id: &EndpointId) -> Option<Connection> {
        self.links.lock().unwrap().get(id).filter(|c| c.close_reason().is_none()).cloned()
    }

    // ---- links with the listed PCs

    async fn accept(self: Arc<Self>) {
        while let Some(inc) = self.ep.accept().await {
            let n = self.clone();
            tokio::spawn(async move {
                // Stray packets end here as errors; there is nobody to answer.
                let Ok(c) = inc.await else { return };
                let id = c.remote_id();
                let known = n.st.lock().unwrap().find(&id).map(|m| m.removed);
                match known {
                    Some(false) => {
                        // Whoever calls, the link serves both. The newest one counts: a PC
                        // that calls again has lost the old link, even if that still looks
                        // alive from here.
                        if c.alpn() == ALPN {
                            n.links.lock().unwrap().insert(id, c.clone());
                            n.poke();
                        }
                        n.serve(c).await
                    }
                    Some(true) => c.close(REMOVED.into(), b"removed"),
                    None => c.close(UNKNOWN.into(), b"unknown"),
                }
            });
        }
    }

    async fn serve(self: Arc<Self>, c: Connection) {
        let id = c.remote_id();
        // An older version called: our own call may be waiting for a retry.
        if c.alpn() != ALPN && self.link(&id).is_none() {
            self.poke();
        }
        while let Ok((tx, rx)) = c.accept_bi().await {
            // Checked for every request: a removed PC loses access at once.
            let known = self.st.lock().unwrap().find(&id).map(|m| m.removed);
            match known {
                Some(false) => {}
                Some(true) => return c.close(REMOVED.into(), b"removed"),
                // This PC left the list; that says nothing about the other one.
                None => return c.close(UNKNOWN.into(), b"unknown"),
            }
            let n = self.clone();
            tokio::spawn(async move {
                if let Err(e) = n.answer(id, tx, rx).await {
                    os::log(&format!("request from {}: {e:#}", id.fmt_short()));
                }
            });
        }
    }

    async fn answer(&self, id: EndpointId, mut tx: SendStream, mut rx: RecvStream) -> Result<()> {
        let mut op = [0u8; 1];
        rx.read_exact(&mut op).await?;
        // Nobody goes into a phone; it only keeps the list and helps with waking.
        if !matches!(op[0], b'S' | b'W' | b'Z') && self.st.lock().unwrap().phone {
            bail!("not on a phone");
        }
        match op[0] {
            b'S' => {
                let list: Vec<Member> = recv(&mut rx).await?;
                self.take(list)?;
                let list = self.st.lock().unwrap().members.clone();
                send(&mut tx, &list).await
            }
            b'P' => {
                let _: () = recv(&mut rx).await?;
                // Empty: the answer on this PC was no.
                let p = if self.may_enter(id).await { self.st.lock().unwrap().password.clone() } else { String::new() };
                send(&mut tx, &p).await
            }
            // The PIN of this PC, from someone who doesn't want to wait. Without one: is there any?
            b'I' => {
                let pin: String = recv(&mut rx).await?;
                let has = { let s = self.st.lock().unwrap(); s.pin.is_some() && s.asks };
                let a = if !has {
                    "none"
                } else if pin.is_empty() {
                    "has"
                } else {
                    match self.right_pin(&pin, 1).await {
                        Ok(true) => {
                            // It may be somebody else's PC: only for as long as it is used.
                            self.let_in.lock().unwrap().insert(id, (crate::state::now() + 60, 60));
                            self.knocks.lock().unwrap().retain(|k| *k != id);
                            "yes"
                        }
                        Ok(false) => "no",
                        Err(_) => "wait",
                    }
                };
                send(&mut tx, &a).await
            }
            b'W' => {
                let macs: Vec<String> = recv(&mut rx).await?;
                let ok = crate::wol::wake(&macs).is_ok();
                send(&mut tx, &ok).await
            }
            b'Z' => {
                let s: Status = recv(&mut rx).await?;
                self.said.lock().unwrap().insert(id, s);
                send(&mut tx, &true).await
            }
            b'L' => {
                let _: () = recv(&mut rx).await?;
                let l = tokio::task::spawn_blocking(os::locked).await?;
                send(&mut tx, &l).await
            }
            // How the PCs that are silent now said goodbye.
            b'K' => {
                let _: () = recv(&mut rx).await?;
                let v: Vec<(EndpointId, Status)> = self.said.lock().unwrap().iter().map(|(i, s)| (*i, *s)).collect();
                send(&mut tx, &v).await
            }
            // Only ever leads to the desktop engine of this PC.
            b'T' => {
                // Never a question by itself: a window left open over there keeps trying.
                if self.st.lock().unwrap().asks && !self.was_let_in(&id) {
                    bail!("not let in");
                }
                let mut tcp = TcpStream::connect(("127.0.0.1", self.engine_port)).await?;
                tcp.set_nodelay(true)?;
                self.guests.fetch_add(1, Ordering::SeqCst);
                self.on_desktop.lock().unwrap().push(id);
                let r = tokio::io::copy_bidirectional(&mut tcp, &mut tokio::io::join(rx, tx)).await;
                self.guests.fetch_sub(1, Ordering::SeqCst);
                let mut d = self.on_desktop.lock().unwrap();
                if let Some(i) = d.iter().position(|x| *x == id) {
                    d.remove(i);
                }
                drop(d);
                self.still_in(id);
                r.map(|_| ()).map_err(Into::into)
            }
            // Files of this PC. Counts as work: no sleep, no update meanwhile.
            b'F' => {
                if !self.may_enter(id).await {
                    tx.write_all(b"{\"err\":\"refused\"}\n").await?;
                    tx.finish()?;
                    let _ = timeout(Duration::from_secs(5), tx.stopped()).await;
                    return Ok(());
                }
                self.guests.fetch_add(1, Ordering::SeqCst);
                let r = crate::files::serve(tokio::io::BufReader::with_capacity(256 * 1024, rx), &mut tx).await;
                self.guests.fetch_sub(1, Ordering::SeqCst);
                self.still_in(id);
                r
            }
            _ => bail!("unknown request"),
        }
    }

    /// On a PC that asks first: waits for the yes of whoever sits at it. Silence is a no.
    async fn may_enter(&self, id: EndpointId) -> bool {
        const WAIT: Duration = Duration::from_secs(40);
        if !self.st.lock().unwrap().asks {
            return true;
        }
        if self.was_let_in(&id) {
            self.still_in(id);
            return true;
        }
        if self.turned.lock().unwrap().get(&id).is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return false;
        }
        let first = {
            let mut k = self.knocks.lock().unwrap();
            let first = !k.contains(&id);
            if first {
                k.push(id);
            }
            first
        };
        let t = Instant::now();
        while t.elapsed() < WAIT && self.knocks.lock().unwrap().contains(&id) {
            sleep(Duration::from_millis(200)).await;
        }
        if first && self.knocks.lock().unwrap().contains(&id) {
            self.answer_knock(id, false, false);
        }
        self.was_let_in(&id)
    }

    fn was_let_in(&self, id: &EndpointId) -> bool {
        // One lock at a time: `view` takes them the other way round.
        if self.on_desktop.lock().unwrap().contains(id) {
            return true;
        }
        if self.let_in.lock().unwrap().get(id).is_some_and(|t| t.0 > crate::state::now()) {
            return true;
        }
        self.st.lock().unwrap().always.contains(&id.to_string())
    }

    /// Some minutes more after the work ends, for a connection that breaks.
    fn still_in(&self, id: EndpointId) {
        if let Some(t) = self.let_in.lock().unwrap().get_mut(&id) {
            t.0 = crate::state::now() + t.1;
        }
    }

    /// `always` counts only from someone sitting here, and not past a PIN.
    pub fn answer_knock(&self, id: EndpointId, yes: bool, always: bool) {
        if yes {
            if always && self.on_desktop.lock().unwrap().is_empty() && self.st.lock().unwrap().pin.is_none() {
                let _ = self.edit(|s| if !s.always.contains(&id.to_string()) { s.always.push(id.to_string()) });
            }
            self.let_in.lock().unwrap().insert(id, (crate::state::now() + 600, 600));
        } else {
            self.turned.lock().unwrap().insert(id, Instant::now());
        }
        self.knocks.lock().unwrap().retain(|k| *k != id);
    }

    /// `far`: typed on another PC; counted apart, so nobody can lock out who sits here.
    async fn right_pin(&self, pin: &str, far: usize) -> Result<bool> {
        let Some((salt, want)) = self.st.lock().unwrap().pin.clone() else { return Ok(true) };
        // One at a time.
        let mut t = self.tries[far].lock().await;
        if t.closed() {
            bail!("pin: wait");
        }
        let pin = pin.to_string();
        let right = tokio::task::spawn_blocking(move || crate::state::pin_hash(&pin, &salt)).await?? == want;
        t.was(right);
        Ok(right)
    }

    /// Who may get in is decided by who sits here and knows the PIN, if there is one.
    pub async fn may_change(&self, pin: &str) -> Result<()> {
        if !self.on_desktop.lock().unwrap().is_empty() {
            bail!("pin: someone is connected");
        }
        if !self.right_pin(pin, 0).await? {
            bail!("pin: wrong");
        }
        Ok(())
    }

    pub async fn set_asks(&self, on: bool, pin: &str) -> Result<()> {
        self.may_change(pin).await?;
        self.let_in.lock().unwrap().clear();
        self.edit(|s| s.asks = on)
    }

    pub async fn set_always(&self, id: &str, on: bool, pin: &str) -> Result<()> {
        self.may_change(pin).await?;
        let id = id.parse::<EndpointId>()?.to_string();
        self.edit(|s| {
            s.always.retain(|x| *x != id);
            if on {
                s.always.push(id);
            }
        })
    }

    /// An empty new one takes it away.
    pub async fn set_pin(&self, pin: &str, new: &str) -> Result<()> {
        self.may_change(pin).await?;
        let new = new.to_string();
        let p = if new.is_empty() { None } else { Some(tokio::task::spawn_blocking(move || crate::state::new_pin(&new)).await??) };
        self.edit(|s| s.pin = p)
    }

    /// Types the PIN of another PC: "yes", "no", "wait", "has", "none".
    pub async fn far_pin(&self, id: &str, pin: &str) -> Result<String> {
        let c = self.link(&id.parse()?).context("offline")?;
        ask(&c, b'I', &pin).await
    }

    fn take(&self, list: Vec<Member>) -> Result<()> {
        // Compare first: an unchanged list must not start another round.
        let fresh = {
            let mut probe = self.st.lock().unwrap().clone();
            probe.merge(list.clone())
        };
        if fresh {
            self.edit(|s| s.merge(list))?;
        }
        Ok(())
    }

    /// One task for each PC in the list.
    async fn keep_links(self: Arc<Self>) {
        let mut tasks: HashMap<EndpointId, tokio::task::JoinHandle<()>> = HashMap::new();
        let mut rx = self.changed.subscribe();
        loop {
            let ids: Vec<EndpointId> = self.st.lock().unwrap().peers().iter().map(|m| m.id).collect();
            tasks.retain(|id, t| {
                let keep = ids.contains(id);
                if !keep {
                    t.abort();
                    if let Some(c) = self.links.lock().unwrap().remove(id) {
                        // Give the news a moment to reach it.
                        tokio::spawn(async move {
                            sleep(Duration::from_secs(1)).await;
                            c.close(0u32.into(), b"bye");
                        });
                    }
                }
                keep
            });
            for id in ids {
                tasks.entry(id).or_insert_with(|| tokio::spawn(self.clone().keep_link(id)));
            }
            if rx.changed().await.is_err() {
                return;
            }
        }
    }

    async fn call(&self, id: EndpointId) -> Result<Connection> {
        let o = ConnectOptions::new().with_additional_alpns(vec![ALPN_OLD.to_vec()]);
        Ok(timeout(Duration::from_secs(20), async { anyhow::Ok(self.ep.connect_with_opts(id, ALPN, o).await?.await?) }).await??)
    }

    async fn keep_link(self: Arc<Self>, id: EndpointId) {
        let mut rx = self.changed.subscribe();
        loop {
            let mut link = self.link(&id);
            if link.is_none() {
                // Stop calling as soon as the other PC has called us.
                // A phone is only there when its app is open, and then it calls.
                let phone = self.st.lock().unwrap().find(&id).is_some_and(|m| m.phone);
                link = tokio::select! {
                    c = async { if phone { std::future::pending().await } else { self.call(id).await } } => c.ok().inspect(|c| {
                        self.links.lock().unwrap().insert(id, c.clone());
                        if c.alpn() == ALPN {
                            tokio::spawn(self.clone().serve(c.clone()));
                        }
                    }),
                    c = async { loop {
                        if rx.changed().await.is_err() { std::future::pending::<()>().await }
                        if let Some(c) = self.link(&id) { break c; }
                    } } => Some(c),
                };
            }
            if let Some(c) = link {
                rx.mark_unchanged();
                while self.sync(&c).await.is_ok() {
                    self.said.lock().unwrap().remove(&id);
                    self.waking.lock().unwrap().remove(&id);
                    self.ask_around(&c).await;
                    tokio::select! {
                        _ = c.closed() => break,
                        _ = rx.changed() => {}
                        _ = sleep(Duration::from_secs(60)) => {}
                    }
                }
                let mine = c.stable_id();
                let why = c.close_reason();
                c.close(0u32.into(), b"again");
                {
                    let mut l = self.links.lock().unwrap();
                    if l.get(&id).is_some_and(|x| x.stable_id() == mine) {
                        l.remove(&id);
                    }
                }
                if let Some(ConnectionError::ApplicationClosed(a)) = why {
                    if a.error_code == VarInt::from_u32(REMOVED) {
                        os::log("this PC was removed from the list");
                        let _ = self.edit(|s| s.leave());
                        return;
                    }
                }
                if self.link(&id).is_some() {
                    continue;
                }
            }
            let wait = if self.waking.lock().unwrap().contains_key(&id) { 1 } else { 20 };
            tokio::select! {
                _ = sleep(Duration::from_secs(wait)) => {}
                _ = rx.changed() => sleep(Duration::from_millis(300)).await,
            }
        }
    }

    /// A phone has just come: the PCs know which of them sleep.
    async fn ask_around(&self, c: &Connection) {
        if !self.st.lock().unwrap().phone {
            return;
        }
        // PCs before 0.3 don't answer this.
        let r: Result<Vec<(EndpointId, Status)>> = ask(c, b'K', &()).await;
        for (id, s) in r.unwrap_or_default() {
            if self.link(&id).is_none() {
                self.said.lock().unwrap().insert(id, s);
            }
        }
    }

    /// The network under the phone is another one.
    pub async fn network_changed(&self) {
        self.ep.network_change().await;
        self.poke();
    }

    pub async fn close(&self) {
        let _ = timeout(Duration::from_secs(2), self.ep.close()).await;
    }

    async fn sync(&self, c: &Connection) -> Result<()> {
        let list = self.st.lock().unwrap().members.clone();
        let theirs: Vec<Member> = ask(c, b'S', &list).await?;
        self.take(theirs)
    }

    /// Tells the others why this PC goes silent.
    pub async fn farewell(&self, s: Status) {
        let all: Vec<Connection> = self.links.lock().unwrap().values().cloned().collect();
        let jobs: Vec<_> = all.into_iter().map(|c| tokio::spawn(async move { let _: Result<bool> = ask(&c, b'Z', &s).await; })).collect();
        let _ = timeout(Duration::from_millis(1500), async { for j in jobs { let _ = j.await; } }).await;
    }

    // ---- joining the list

    /// While this PC isn't in a list, it answers at the address its code stands for.
    async fn offer_code(self: Arc<Self>) {
        let mut rx = self.changed.subscribe();
        loop {
            let code = {
                let mut s = self.st.lock().unwrap();
                if s.refresh_code() {
                    let _ = s.save();
                }
                s.code.clone()
            };
            let until = async {
                match &code {
                    Some(c) => sleep(Duration::from_secs(c.until.saturating_sub(crate::state::now()).clamp(1, 600))).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = until => {}
                r = async { match &code { Some(c) => self.offer(&c.text).await, None => std::future::pending().await } } => {
                    if let Err(e) = r {
                        os::log(&format!("code: {e:#}"));
                        sleep(Duration::from_secs(10)).await;
                    }
                }
                _ = async {
                    // Another change must not cut a joining short.
                    while rx.changed().await.is_ok() {
                        if self.st.lock().unwrap().code.as_ref().map(|c| &c.text) != code.as_ref().map(|c| &c.text) { break; }
                    }
                } => sleep(Duration::from_secs(1)).await,
            }
        }
    }

    async fn offer(&self, code: &str) -> Result<()> {
        let c = code.to_string();
        let keys = tokio::task::spawn_blocking(move || CodeKeys::new(&c)).await??;
        let ep = builder().secret_key(keys.key.clone()).alpns(vec![ALPN_PAIR.to_vec()]).bind().await?;
        while let Some(inc) = ep.accept().await {
            let r: Result<bool> = timeout(Duration::from_secs(20), async {
                let c = inc.await?;
                let (mut tx, mut rx) = c.accept_bi().await?;
                let j: Join = recv(&mut rx).await?;
                if j.proof != keys.proof(&c.remote_id()) {
                    // One at a time and slowly: guessing leads nowhere.
                    sleep(Duration::from_secs(2)).await;
                    bail!("wrong proof");
                }
                let joined = !j.list.is_empty();
                let me = self.st.lock().unwrap().me().clone();
                if joined && !j.list.iter().any(|m| m.id == me.id && !m.removed) {
                    bail!("not in the list");
                }
                send(&mut tx, &me).await?;
                let _ = timeout(Duration::from_secs(3), c.closed()).await;
                if joined {
                    self.edit(|s| s.merge(j.list))?;
                }
                Ok(joined)
            })
            .await
            .unwrap_or_else(|_| Err(anyhow!("too slow")));
            match r {
                Ok(true) => break,
                Ok(false) => {}
                Err(e) => os::log(&format!("joining: {e:#}")),
            }
        }
        ep.close().await;
        Ok(())
    }

    /// Asks the PC behind a code who it is; with `add`, puts it in the list.
    pub async fn join(&self, code: String, add: bool) -> Result<String> {
        let keys = tokio::task::spawn_blocking(move || CodeKeys::new(&code)).await?.context("code")?;
        let c = timeout(Duration::from_secs(25), self.ep.connect(keys.key.public(), ALPN_PAIR)).await.context("code")?.context("code")?;
        let proof = keys.proof(&self.ep.id());
        let who = Self::join_ask(&c, Join { proof: proof.clone(), list: vec![] }).await?;
        c.close(0u32.into(), b"ok");
        if who.id == self.ep.id() {
            bail!("code");
        }
        if add {
            let mut next = self.st.lock().unwrap().clone();
            next.add(who.clone());
            let c = timeout(Duration::from_secs(25), self.ep.connect(keys.key.public(), ALPN_PAIR)).await.context("code")?.context("code")?;
            let again = Self::join_ask(&c, Join { proof, list: next.members.clone() }).await?;
            if again.id != who.id {
                bail!("code");
            }
            self.edit(|s| s.merge(next.members))?;
            c.close(0u32.into(), b"ok");
        }
        Ok(who.name)
    }

    async fn join_ask(c: &Connection, j: Join) -> Result<Member> {
        timeout(Duration::from_secs(15), async {
            let (mut tx, mut rx) = c.open_bi().await?;
            send(&mut tx, &j).await?;
            recv(&mut rx).await
        })
        .await
        .context("no answer")?
    }

    pub fn set_update(&self, s: &'static str) {
        *self.update_state.lock().unwrap() = s;
        if s == "latest" || s == "error" {
            self.asked.store(false, Ordering::SeqCst);
        }
    }

    pub fn update_now(&self) {
        self.asked.store(true, Ordering::SeqCst);
        self.set_update("checking");
        self.install_now.notify_one();
    }

    pub fn update_state(&self) -> &'static str {
        *self.update_state.lock().unwrap()
    }

    pub fn update_later(&self) {
        self.later.store(crate::state::now() + 24 * 3600, Ordering::SeqCst);
    }

    /// Without an id: this PC.
    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let id = if id.is_empty() { self.ep.id() } else { id.parse()? };
        self.edit(|s| s.rename(&id, name))
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        let id: EndpointId = id.parse()?;
        let link = self.link(&id);
        self.edit(|s| s.remove(&id))?;
        // Tell it, so it can start over with a new code.
        if let Some(c) = link {
            let list = self.st.lock().unwrap().members.clone();
            let _: Result<Vec<Member>> = ask(&c, b'S', &list).await;
        }
        Ok(())
    }

    // ---- desktop and waking

    /// Opens a local door that leads to the other PC's desktop.
    /// Knocks: the password of the desktop there, and whether that PC is locked.
    pub async fn enter(&self, id: &str) -> Result<(String, bool)> {
        let c = self.reach(id.parse()?).await?;
        let password: String = ask(&c, b'P', &()).await?;
        if password.is_empty() {
            bail!("refused");
        }
        // PCs before 0.3.30 don't answer this.
        let locked = ask(&c, b'L', &()).await.unwrap_or(false);
        Ok((password, locked))
    }

    /// The desktop itself, for a phone; it has no engine of its own to show it.
    pub async fn desktop_of(&self, id: &str) -> Result<(SendStream, RecvStream, Vec<u8>)> {
        self.desktop(id.parse()?).await
    }

    pub async fn open(self: &Arc<Self>, id: &str) -> Result<Opened> {
        let id: EndpointId = id.parse()?;
        self.link(&id).context("offline")?;
        let (password, locked) = self.enter(&id.to_string()).await?;
        if let Some(p) = self.doors.lock().unwrap().get(&id) {
            return Ok(Opened { port: *p, password, locked });
        }
        let want = self.edit(|s| s.port(&id))?;
        let l = match TcpListener::bind(("127.0.0.1", want)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
        };
        let port = l.local_addr()?.port();
        self.doors.lock().unwrap().insert(id, port);
        let n = self.clone();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = l.accept().await {
                let n = n.clone();
                tokio::spawn(async move {
                    let r: Result<()> = async {
                        tcp.set_nodelay(true)?;
                        let (tx, rx, first) = n.desktop(id).await?;
                        n.visits.fetch_add(1, Ordering::SeqCst);
                        let r = async {
                            tcp.write_all(&first).await?;
                            tokio::io::copy_bidirectional(&mut tcp, &mut tokio::io::join(rx, tx)).await
                        }
                        .await;
                        n.visits.fetch_sub(1, Ordering::SeqCst);
                        r?;
                        Ok(())
                    }
                    .await;
                    if let Err(e) = r {
                        os::log(&format!("desktop: {e:#}"));
                    }
                });
            }
            n.doors.lock().unwrap().remove(&id);
        });
        Ok(Opened { port, password, locked })
    }

    /// A way to the other PC's desktop. The engine there speaks first, so its first
    /// bytes prove that the link is alive: a PC that has just gone to sleep looks
    /// connected for some seconds more.
    async fn desktop(&self, id: EndpointId) -> Result<(SendStream, RecvStream, Vec<u8>)> {
        for _ in 0..3 {
            let c = self.reach(id).await?;
            let r: Result<_> = timeout(Duration::from_secs(7), async {
                let (mut tx, mut rx) = c.open_bi().await?;
                tx.write_all(b"T").await?;
                let mut b = vec![0u8; 4096];
                let n = rx.read(&mut b).await?.context("closed")?;
                b.truncate(n);
                Ok((tx, rx, b))
            })
            .await
            .unwrap_or_else(|_| Err(anyhow!("silent")));
            match r {
                Ok(x) => return Ok(x),
                // Closed only if really dead: others may be working through it.
                Err(_) => {
                    if !matches!(timeout(Duration::from_secs(4), self.sync(&c)).await, Ok(Ok(()))) {
                        c.close(0u32.into(), b"again");
                    }
                }
            }
        }
        bail!("no answer from the desktop")
    }

    /// Carries the window's questions to another PC's files.
    pub async fn files<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(&self, id: &str, mut window: S) -> Result<()> {
        let c = self.link(&id.parse()?).context("offline")?;
        let (mut tx, rx) = c.open_bi().await?;
        tx.write_all(b"F").await?;
        self.visits.fetch_add(1, Ordering::SeqCst);
        let r = tokio::io::copy_bidirectional_with_sizes(&mut window, &mut tokio::io::join(rx, tx), 256 * 1024, 256 * 1024).await;
        self.visits.fetch_sub(1, Ordering::SeqCst);
        r?;
        Ok(())
    }

    /// Nobody is working through this PC, in either direction.
    pub fn idle(&self) -> bool {
        self.guests.load(Ordering::SeqCst) == 0 && self.visits.load(Ordering::SeqCst) == 0
    }

    /// Reaches the internet (or already talks to another PC).
    pub async fn online(&self) -> bool {
        !self.links.lock().unwrap().is_empty() || timeout(Duration::from_secs(30), self.ep.online()).await.is_ok()
    }

    /// The link to a PC; if it sleeps, wakes it up and waits for it. So a desktop
    /// window that keeps retrying brings the PC back by itself.
    async fn reach(&self, id: EndpointId) -> Result<Connection> {
        for i in 0..60 {
            if let Some(c) = self.link(&id) {
                return Ok(c);
            }
            let recent = self.waking.lock().unwrap().get(&id).is_some_and(|t| t.elapsed() < Duration::from_secs(8));
            if !recent {
                self.wake(&id.to_string()).await?;
            }
            sleep(Duration::from_millis(if i < 10 { 500 } else { 1000 })).await;
        }
        bail!("it doesn't wake up")
    }

    /// Someone woke this PC: time to connect before it falls asleep again.
    pub fn woke_up(&self) {
        *self.awake_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(300));
        self.poke();
    }

    pub fn just_woke(&self) -> bool {
        self.awake_until.lock().unwrap().is_some_and(|t| t > Instant::now())
    }

    /// Wake-on-LAN only works inside a network, so every PC that is on sends it too.
    pub async fn wake(&self, id: &str) -> Result<()> {
        let id: EndpointId = id.parse()?;
        let macs = self.st.lock().unwrap().find(&id).map(|m| m.macs.clone()).unwrap_or_default();
        self.waking.lock().unwrap().insert(id, Instant::now());
        self.poke();
        let _ = crate::wol::wake(&macs);
        let all: Vec<Connection> = self.links.lock().unwrap().values().cloned().collect();
        for c in all {
            let macs = macs.clone();
            tokio::spawn(async move { let _: Result<bool> = ask(&c, b'W', &macs).await; });
        }
        Ok(())
    }

    pub fn set_stay(&self, on: bool) -> Result<()> {
        let old = self.st.lock().unwrap().lid;
        let lid = os::lid(on, old);
        self.edit(|s| {
            s.stay = on;
            s.lid = lid;
        })
    }

    pub fn view(&self) -> View {
        self.waking.lock().unwrap().retain(|_, t| t.elapsed() < Duration::from_secs(60));
        let s = self.st.lock().unwrap();
        let waking = self.waking.lock().unwrap();
        let said = self.said.lock().unwrap();
        let mut peers: Vec<PeerView> = s
            .peers()
            .into_iter()
            .map(|m| {
                let c = self.link(&m.id);
                PeerView {
                    status: match (&c, waking.contains_key(&m.id)) {
                        (Some(_), _) => Status::On,
                        (None, true) => Status::Waking,
                        _ => said.get(&m.id).copied().unwrap_or(Status::Unknown),
                    },
                    relay: c.is_some_and(|c| c.paths().iter().any(|p| p.is_selected() && p.is_relay())),
                    id: m.id.to_string(),
                    phone: m.phone,
                    name: m.name,
                }
            })
            .collect();
        let mut guests: Vec<String> = self.on_desktop.lock().unwrap().iter().filter_map(|i| s.find(i).map(|m| m.name.clone())).collect();
        guests.sort();
        guests.dedup();
        peers.sort_by_key(|p| p.name.to_lowercase());
        View {
            name: s.me().name.clone(),
            code: s.code.as_ref().map(|c| c.text.clone()),
            code_left: s.code.as_ref().map_or(0, |c| c.until.saturating_sub(crate::state::now())),
            peers,
            stay: s.stay,
            asks: s.asks,
            has_pin: s.pin.is_some(),
            always: s.always.clone(),
            knocks: self.knocks.lock().unwrap().iter().filter_map(|i| s.find(i).map(|m| (i.to_string(), m.name.clone()))).collect(),
            version: crate::update::VERSION.into(),
            update: self.update.lock().unwrap().clone(),
            update_state: self.update_state().to_string(),
            update_ask: self.update_state() == "ready" && crate::state::now() >= self.later.load(Ordering::SeqCst),
            guests,
        }
    }
}
