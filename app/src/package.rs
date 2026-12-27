//! A new version, as announced on noraz.ro: only valid with our signature.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Clone, Debug)]
pub struct Package {
    pub version: String,
    pub build: u64,
    pub size: u64,
    sha256: String,
    sig: String,
}

impl Package {
    /// `kind`: "update" for PCs, "phone" for Android; one never passes for the other.
    pub fn check(&self, kind: &str, public: &str) -> Result<()> {
        let key: iroh::PublicKey = public.parse().context("no key")?;
        let sig: [u8; 64] = hex::decode(&self.sig)?.try_into().ok().context("signature")?;
        let text = format!("nremote-{kind}/1\n{}\n{}\n{}\n{}", self.version, self.build, self.size, self.sha256);
        key.verify(text.as_bytes(), &iroh::Signature::from_bytes(&sig)).context("signature")?;
        Ok(())
    }

    /// Exactly the file that was signed.
    pub fn is(&self, f: &Path) -> bool {
        std::fs::read(f).is_ok_and(|b| b.len() as u64 == self.size && hex::encode(Sha256::digest(&b)) == self.sha256.to_lowercase())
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
        assert!(p.check("update", &public).is_ok());
        assert!(p.check("update", &iroh::SecretKey::generate().public().to_string()).is_err());
        assert!(p.check("update", "").is_err());
        assert!(p.check("phone", &public).is_err());
        p.sha256 = "ac".into();
        assert!(p.check("update", &public).is_err());
    }
}
