//! What a PC knows: its own key, the list of PCs, the code that lets it join.

use std::{collections::BTreeMap, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

use anyhow::{Context, Result, bail};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// No 0/O, 1/I: easy to read aloud and to type.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
pub const CODE_LIFE: u64 = 24 * 3600;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// One PC in the list. Every change raises `rev`; the highest one wins, so all
/// PCs end up with the same list whatever the order they meet in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: EndpointId,
    pub name: String,
    #[serde(default)]
    pub macs: Vec<String>,
    pub rev: u64,
    #[serde(default)]
    pub removed: bool,
    /// Named by the user; otherwise it follows the name in Windows.
    #[serde(default)]
    pub named: bool,
    /// A phone: it goes to the PCs, they don't go to it.
    #[serde(default)]
    pub phone: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Code {
    pub text: String,
    pub until: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct State {
    secret: String,
    pub members: Vec<Member>,
    #[serde(default)]
    pub code: Option<Code>,
    /// Password of the desktop engine on this PC; only listed PCs can ask for it.
    pub password: String,
    /// The engine settings last applied.
    #[serde(default)]
    pub engine: u32,
    /// Stays reachable while plugged in.
    #[serde(default)]
    pub stay: bool,
    /// Others get in only after a yes on this PC.
    #[serde(default)]
    pub asks: bool,
    /// These get in without the yes: said once, on this PC.
    #[serde(default)]
    pub always: Vec<String>,
    /// Whoever types it gets in too. Only a slow hash of it is kept, with its salt.
    #[serde(default)]
    pub pin: Option<(String, String)>,
    /// Lid setting to put back when `stay` is turned off.
    #[serde(default)]
    pub lid: Option<u32>,
    /// Fixed local port for each PC, so the viewer remembers its settings.
    #[serde(default)]
    pub ports: BTreeMap<String, u16>,
    #[serde(skip)]
    pub dir: PathBuf,
    #[serde(skip)]
    pub phone: bool,
    /// The key is kept elsewhere (sealed by the phone), never in the file.
    #[serde(skip)]
    pub outside: bool,
}

fn random_text(n: usize) -> String {
    let mut s = String::new();
    while s.len() < n {
        s.extend(SecretKey::generate().to_bytes().iter().map(|b| ALPHABET[(b & 31) as usize] as char));
    }
    s.truncate(n);
    s
}

impl State {
    pub fn load(dir: PathBuf, name: &str, macs: Vec<String>) -> Result<Self> {
        Self::open(dir, name, macs, false, None)
    }

    pub fn open(dir: PathBuf, name: &str, macs: Vec<String>, phone: bool, key: Option<[u8; 32]>) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("state.json");
        let mut s: State = match std::fs::read(&file) {
            Ok(b) => serde_json::from_slice(&b).context("state.json")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State {
                secret: hex::encode(SecretKey::generate().to_bytes()),
                members: vec![],
                code: None,
                password: random_text(32),
                engine: 0,
                stay: false,
                asks: false,
                always: vec![],
                pin: None,
                lid: None,
                ports: BTreeMap::new(),
                dir: PathBuf::new(),
                phone,
                outside: false,
            },
            Err(e) => return Err(e.into()),
        };
        s.dir = dir;
        s.phone = phone;
        if let Some(k) = key {
            s.outside = true;
            s.secret = hex::encode(k);
        }
        let id = s.key()?.public();
        match s.members.iter_mut().find(|m| m.id == id) {
            Some(m) if (m.name != name && !m.named) || m.macs != macs => {
                if !m.named {
                    m.name = name.into();
                }
                m.macs = macs;
                m.rev += 1;
            }
            Some(_) => {}
            None => s.members.push(Member { id, name: name.into(), macs, rev: 1, removed: false, named: false, phone }),
        }
        s.keep_kind();
        s.refresh_code();
        s.save()?;
        Ok(s)
    }

    /// Written beside and then swapped in: a power cut can't leave half a file.
    pub fn save(&self) -> Result<()> {
        let tmp = self.dir.join("state.new");
        let mut v = serde_json::to_value(self)?;
        if self.outside {
            v["secret"] = "".into();
        }
        std::fs::write(&tmp, serde_json::to_vec_pretty(&v)?)?;
        std::fs::rename(tmp, self.dir.join("state.json"))?;
        Ok(())
    }

    /// Versions before 0.3 pass the list on without saying who is a phone.
    fn keep_kind(&mut self) -> bool {
        let (id, phone) = (self.id(), self.phone);
        match self.members.iter_mut().find(|m| m.id == id && m.phone != phone) {
            Some(m) => {
                m.phone = phone;
                m.rev += 1;
                true
            }
            None => false,
        }
    }

    pub fn key(&self) -> Result<SecretKey> {
        let b: [u8; 32] = hex::decode(&self.secret)?.try_into().ok().context("key")?;
        Ok(SecretKey::from_bytes(&b))
    }

    pub fn id(&self) -> EndpointId {
        self.key().expect("checked at load").public()
    }

    pub fn me(&self) -> &Member {
        let id = self.id();
        self.members.iter().find(|m| m.id == id).expect("always listed")
    }

    pub fn peers(&self) -> Vec<Member> {
        let id = self.id();
        self.members.iter().filter(|m| m.id != id && !m.removed).cloned().collect()
    }

    pub fn find(&self, id: &EndpointId) -> Option<&Member> {
        self.members.iter().find(|m| m.id == *id)
    }

    pub fn is_peer(&self, id: &EndpointId) -> bool {
        *id != self.id() && self.find(id).is_some_and(|m| !m.removed)
    }

    /// Takes over whatever is newer in `list`. True if something changed.
    pub fn merge(&mut self, list: Vec<Member>) -> bool {
        let mut changed = false;
        for n in list {
            match self.members.iter_mut().find(|m| m.id == n.id) {
                Some(m) if n.rev > m.rev || (n.rev == m.rev && n.removed && !m.removed) => {
                    *m = n;
                    changed = true;
                }
                Some(m) if n.rev == m.rev && n.phone && !m.phone => {
                    m.phone = true;
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.members.push(n);
                    changed = true;
                }
            }
        }
        if self.me().removed {
            self.leave();
        } else {
            changed |= self.keep_kind();
            changed |= self.refresh_code();
        }
        changed
    }

    /// Lists a PC (again); returns its entry.
    pub fn add(&mut self, m: Member) {
        let rev = self.find(&m.id).map_or(0, |x| x.rev).max(m.rev) + 1;
        self.members.retain(|x| x.id != m.id);
        self.members.push(Member { rev, removed: false, ..m });
        self.refresh_code();
    }

    /// The new name goes to all PCs with the list. An empty one changes nothing.
    pub fn rename(&mut self, id: &EndpointId, name: &str) {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(40).collect();
        if let Some(m) = self.members.iter_mut().find(|m| m.id == *id && !name.is_empty() && m.name != name) {
            m.name = name;
            m.named = true;
            m.rev += 1;
        }
    }

    pub fn remove(&mut self, id: &EndpointId) {
        if let Some(m) = self.members.iter_mut().find(|m| m.id == *id) {
            m.removed = true;
            m.rev += 1;
        }
        self.refresh_code();
    }

    /// This PC was taken off the list: it forgets the others and waits for a new code.
    pub fn leave(&mut self) {
        let mut me = self.me().clone();
        me.removed = false;
        self.members = vec![me];
        self.code = None;
        self.refresh_code();
    }

    /// Only a PC that isn't in a list yet has a code. True if it changed.
    pub fn refresh_code(&mut self) -> bool {
        let alone = self.peers().is_empty();
        let good = self.code.as_ref().is_some_and(|c| c.until > now() && c.until <= now() + CODE_LIFE);
        match (alone, good) {
            (true, false) => {
                let t = random_text(10);
                self.code = Some(Code { text: format!("{}-{}", &t[..5], &t[5..]), until: now() + CODE_LIFE });
                true
            }
            (false, _) if self.code.is_some() => {
                self.code = None;
                true
            }
            _ => false,
        }
    }

    pub fn port(&mut self, id: &EndpointId) -> u16 {
        let k = id.to_string();
        if let Some(p) = self.ports.get(&k) {
            return *p;
        }
        let p = (21201..).find(|p| !self.ports.values().any(|x| x == p)).unwrap_or(21201);
        self.ports.insert(k, p);
        p
    }
}

/// For keeping and checking a PIN; slow on purpose.
pub fn pin_hash(pin: &str, salt: &str) -> Result<String> {
    let p = argon2::Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut out = [0u8; 32];
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, p)
        .hash_password_into(pin.as_bytes(), salt.as_bytes(), &mut out)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(hex::encode(out))
}

pub fn new_pin(pin: &str) -> Result<(String, String)> {
    if !(6..=20).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        bail!("bad pin");
    }
    let salt = random_text(24);
    Ok((salt.clone(), pin_hash(pin, &salt)?))
}

/// Wrong PINs: five in a row close the door for a while, later ones for longer.
#[derive(Default)]
pub struct Tries {
    wrong: u32,
    until: Option<std::time::Instant>,
}

impl Tries {
    pub fn closed(&self) -> bool {
        self.until.is_some_and(|t| t > std::time::Instant::now())
    }

    pub fn was(&mut self, right: bool) {
        if right {
            return *self = Self::default();
        }
        self.wrong += 1;
        if self.wrong >= 5 {
            let m = if self.wrong == 5 { 15 } else { 60 };
            self.until = Some(std::time::Instant::now() + std::time::Duration::from_secs(m * 60));
        }
    }
}

/// What a code stands for: the address of the PC that shows it, and a proof
/// that the caller knows the code. Slow on purpose, so codes can't be tried in bulk.
pub struct CodeKeys {
    pub key: SecretKey,
    proof: [u8; 32],
}

impl CodeKeys {
    pub fn new(code: &str) -> Result<Self> {
        let c: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
        if c.len() != 10 || !c.bytes().all(|b| ALPHABET.contains(&b)) {
            bail!("bad code");
        }
        let p = argon2::Params::new(64 * 1024, 3, 1, Some(64)).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut out = [0u8; 64];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, p)
            .hash_password_into(c.as_bytes(), b"noraz.ro/nremote/code/1", &mut out)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let (a, b) = out.split_at(32);
        Ok(Self { key: SecretKey::from_bytes(a.try_into()?), proof: b.try_into()? })
    }

    /// Bound to the caller's own key: useless to anyone who overhears it.
    pub fn proof(&self, caller: &EndpointId) -> String {
        let mut h = Sha256::new();
        h.update(self.proof);
        h.update(caller.as_bytes());
        h.update(self.key.public().as_bytes());
        hex::encode(h.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(name: &str) -> State {
        let d = std::env::temp_dir().join(format!("nremote-{}-{name}-{}", std::process::id(), random_text(6)));
        State::load(d, name, vec!["01:02:03:04:05:06".into()]).unwrap()
    }

    fn join(a: &mut State, b: &mut State) {
        let m = b.me().clone();
        a.add(m);
        b.merge(a.members.clone());
    }

    #[test]
    fn pins() {
        assert!(new_pin("12345").is_err() && new_pin("12345a").is_err());
        let (salt, h) = new_pin("123456").unwrap();
        assert_eq!(pin_hash("123456", &salt).unwrap(), h);
        assert_ne!(pin_hash("123457", &salt).unwrap(), h);
        let mut t = Tries::default();
        for _ in 0..4 {
            t.was(false);
        }
        assert!(!t.closed());
        t.was(true);
        for _ in 0..5 {
            assert!(!t.closed());
            t.was(false);
        }
        assert!(t.closed());
    }

    #[test]
    fn list_spreads_and_code_goes_away() {
        let (mut a, mut b, mut c) = (pc("a"), pc("b"), pc("c"));
        assert!(a.code.is_some() && b.code.is_some());
        join(&mut a, &mut b);
        join(&mut b, &mut c);
        assert!(!a.is_peer(&c.id()));
        assert!(a.merge(b.members.clone()));
        assert!(a.is_peer(&c.id()) && c.is_peer(&a.id()));
        assert!(!a.merge(c.members.clone()), "nothing new");
        assert!(a.code.is_none() && c.code.is_none());
    }

    #[test]
    fn removed_stays_removed_until_added_again() {
        let (mut a, mut b, mut c) = (pc("a"), pc("b"), pc("c"));
        join(&mut a, &mut b);
        join(&mut a, &mut c);
        b.merge(a.members.clone());
        let old = b.members.clone();
        a.remove(&c.id());
        assert!(!a.is_peer(&c.id()));
        a.merge(old);
        assert!(!a.is_peer(&c.id()), "an old list doesn't bring it back");
        c.merge(a.members.clone());
        assert!(c.peers().is_empty() && c.code.is_some(), "the removed PC starts over");
        join(&mut a, &mut c);
        assert!(a.is_peer(&c.id()) && c.is_peer(&a.id()));
        b.merge(a.members.clone());
        assert!(b.is_peer(&c.id()));
    }

    #[test]
    fn survives_restart_and_code_expires() {
        let mut a = pc("a");
        let (dir, id, code) = (a.dir.clone(), a.id(), a.code.clone().unwrap());
        a.code.as_mut().unwrap().until = now() - 1;
        a.save().unwrap();
        let b = State::load(dir, "renamed", vec![]).unwrap();
        assert_eq!(b.id(), id);
        assert_ne!(b.code.as_ref().unwrap().text, code.text);
        assert_eq!((b.me().name.as_str(), b.me().rev), ("renamed", 2));
    }

    #[test]
    fn new_name_reaches_everyone_and_stays() {
        let (mut a, mut b) = (pc("a"), pc("b"));
        join(&mut a, &mut b);
        a.rename(&b.id(), "  Laptop   ASUS ");
        b.merge(a.members.clone());
        assert_eq!(b.me().name, "Laptop ASUS");
        b.save().unwrap();
        let b = State::load(b.dir.clone(), "b", vec!["01:02:03:04:05:06".into()]).unwrap();
        assert_eq!(b.me().name, "Laptop ASUS");
        let rev = b.me().rev;
        a.merge(b.members.clone());
        a.rename(&b.id(), " ");
        assert_eq!(a.find(&b.id()).map(|m| (m.name.clone(), m.rev)), Some(("Laptop ASUS".into(), rev)));
    }

    #[test]
    fn phone_keeps_its_kind_and_its_key_stays_out_of_the_file() {
        let d = std::env::temp_dir().join(format!("nremote-{}-phone-{}", std::process::id(), random_text(6)));
        let k = SecretKey::generate().to_bytes();
        let mut p = State::open(d.clone(), "tel", vec![], true, Some(k)).unwrap();
        let (mut a, mut old) = (pc("a"), pc("old"));
        // Added by a version that knows nothing of phones.
        let mut list = vec![a.me().clone(), Member { phone: false, rev: 2, ..p.me().clone() }];
        a.merge(list.clone());
        assert!(p.merge(std::mem::take(&mut list)));
        assert!(p.me().phone && p.me().rev == 3);
        a.merge(p.members.clone());
        assert!(a.find(&p.id()).unwrap().phone);
        // Heard about it from the old one first, at the same revision.
        old.merge(vec![Member { phone: false, ..p.me().clone() }]);
        assert!(old.merge(a.members.clone()) && old.find(&p.id()).unwrap().phone);
        assert!(!p.merge(vec![Member { phone: false, ..p.me().clone() }]), "no endless rounds");
        let text = std::fs::read_to_string(d.join("state.json")).unwrap();
        assert!(!text.contains(&hex::encode(k)));
        p.save().unwrap();
        assert_eq!(State::open(d, "tel", vec![], true, Some(k)).unwrap().peers().len(), 1);
    }

    #[test]
    fn code_keys() {
        let (a, b) = (CodeKeys::new("abcde-23456").unwrap(), CodeKeys::new("ABCDE 23456").unwrap());
        assert_eq!(a.key.public(), b.key.public());
        let (x, y) = (SecretKey::generate().public(), SecretKey::generate().public());
        assert_eq!(a.proof(&x), b.proof(&x));
        assert_ne!(a.proof(&x), a.proof(&y));
        assert!(CodeKeys::new("ABCDE").is_err() && CodeKeys::new("ABCDE-0OI11").is_err());
    }
}
