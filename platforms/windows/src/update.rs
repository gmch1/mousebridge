// SPDX-License-Identifier: GPL-3.0-or-later
use crate::language::tr;
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    time::{Duration, SystemTime},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PUBLIC_KEY: &str = "p5C1GSj0p2P2eVmKlMIc4yJrNOIjdf3+dqgrMowLfm0=";
pub const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Update {
    pub version: String,
    sha256: String,
    signature: String,
}
fn version(s: &str) -> Result<[u16; 3]> {
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for v in &mut out {
        let part = parts
            .next()
            .context(tr("Incomplete version", "版本号不完整"))?;
        *v = part.parse()?;
        ensure!(part == v.to_string(), tr("Invalid version", "版本号无效"))
    }
    ensure!(parts.next().is_none(), tr("Invalid version", "版本号无效"));
    Ok(out)
}
pub fn due(now: SystemTime, last: Option<SystemTime>) -> bool {
    last.and_then(|time| now.duration_since(time).ok())
        .is_none_or(|d| d >= Duration::from_secs(86400))
}
impl Update {
    fn message(&self) -> Vec<u8> {
        format!(
            "MouseBridge/win-x64/v1\n{}\n{}\n",
            self.version, self.sha256
        )
        .into_bytes()
    }
    pub fn parse(bytes: &[u8], public: &str) -> Result<Self> {
        ensure!(
            bytes.len() <= 16384,
            tr("Oversized manifest", "更新清单过大")
        );
        let update: Self = serde_json::from_slice(bytes)?;
        version(&update.version)?;
        ensure!(
            update.sha256.len() == 64 && update.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            tr("Invalid SHA-256", "SHA-256 校验值无效")
        );
        let key = VerifyingKey::from_bytes(STANDARD.decode(public)?.as_slice().try_into()?)
            .ok()
            .context(tr("Invalid verification key", "签名验证公钥无效"))?;
        let signature = Signature::from_slice(&STANDARD.decode(&update.signature)?)
            .ok()
            .context(tr("Invalid signature", "签名无效"))?;
        key.verify_strict(&update.message(), &signature)
            .ok()
            .context(tr(
                "Manifest signature verification failed",
                "更新清单签名验证失败",
            ))?;
        Ok(update)
    }
    pub fn newer(&self) -> Result<bool> {
        Ok(version(&self.version)? > version(VERSION)?)
    }
    pub fn name(&self) -> String {
        format!("MouseBridge-v{}-win-x64", self.version)
    }
    pub fn verify(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() <= LIMIT
                && format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&self.sha256),
            tr("ZIP checksum mismatch", "ZIP 文件校验失败")
        );
        Ok(())
    }
    pub fn extract(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        self.verify(bytes)?;
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
        let name = format!("{}/MouseBridge.exe", self.name());
        let mut app = zip.by_name(&name)?;
        let size = app.size();
        ensure!(
            size > 0 && size <= 2 * LIMIT as u64,
            tr("Invalid update size", "更新文件大小无效")
        );
        let mut data = vec![];
        app.by_ref().take(size + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() as u64 == size && data.starts_with(b"MZ"),
            tr("Invalid executable", "可执行文件无效")
        );
        Ok(data)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write;
    #[test]
    fn verify_package() -> Result<()> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "MouseBridge-v99.0.0-win-x64/MouseBridge.exe",
            zip::write::SimpleFileOptions::default(),
        )?;
        zip.write_all(b"MZdemo")?;
        let bytes = zip.finish()?.into_inner();
        let key = SigningKey::from_bytes(&[91; 32]);
        let public = STANDARD.encode(key.verifying_key().to_bytes());
        let mut item = Update {
            version: "99.0.0".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            signature: String::new(),
        };
        item.signature = STANDARD.encode(key.sign(&item.message()).to_bytes());
        let raw = serde_json::to_vec(&item)?;
        let validated = Update::parse(&raw, &public)?;
        assert!(validated.newer()?);
        assert_eq!(validated.extract(&bytes)?, b"MZdemo");
        assert!(validated.extract(b"other").is_err());
        assert!(Update::parse(&raw, PUBLIC_KEY).is_err());
        item.version = "99.1.0".into();
        assert!(Update::parse(&serde_json::to_vec(&item)?, &public).is_err());
        Ok(())
    }
    #[test]
    fn versions_and_time() {
        assert!(version("0.10.0").unwrap() > version("0.2.1").unwrap());
        for v in ["1.0", "0.01.2", "0.2.0.0", "3.4.5/", "-2.0.4"] {
            assert!(version(v).is_err())
        }
        let now = SystemTime::now();
        assert!(due(now, None));
        assert!(!due(now, Some(now)));
        assert!(due(now, Some(now - Duration::from_secs(86400))));
    }
}
