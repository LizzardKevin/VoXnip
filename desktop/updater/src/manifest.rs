use super::{Result, INVALID, UNWRITABLE};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u8,
    product: String,
    version: String,
    target: String,
    artifacts: Artifacts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifacts {
    portable: Asset,
    desktop: Asset,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Asset {
    pub name: String,
    pub size: u64,
    sha256: String,
}

impl Asset {
    fn validate(&self, version: &str, channel: &str) -> Result<()> {
        if self.name != format!("VoXnip-{version}-windows-x64-{channel}.exe")
            || !(1..=256 * 1024 * 1024).contains(&self.size)
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(INVALID);
        }
        Ok(())
    }

    pub fn check(&self, file: &File) -> Result<()> {
        let mut hash = Sha256::new();
        let mut input = file.take(self.size + 1);
        let mut buf = [0; 65536];
        loop {
            let n = input.read(&mut buf).map_err(|_| UNWRITABLE)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if input.limit() != 1 || hex != self.sha256 {
            return Err(INVALID);
        }
        Ok(())
    }
}

pub(super) fn stable(s: &str) -> Result<Version> {
    let version = Version::parse(s).map_err(|_| INVALID)?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err(INVALID);
    }
    Ok(version)
}

pub(super) fn verify(
    raw: &[u8],
    sig: &[u8],
    key: &str,
    version: &str,
    portable: bool,
) -> Result<Asset> {
    stable(version)?;
    let public = STANDARD.decode(key).map_err(|_| INVALID)?;
    let key = VerifyingKey::from_bytes(public.as_slice().try_into().map_err(|_| INVALID)?)
        .map_err(|_| INVALID)?;
    let sig = STANDARD.decode(sig.trim_ascii_end()).map_err(|_| INVALID)?;
    let sig = Signature::from_slice(&sig).map_err(|_| INVALID)?;
    let message = [b"VoXnip desktop update v1\0".as_slice(), raw].concat();
    key.verify_strict(&message, &sig).map_err(|_| INVALID)?;
    let manifest: Manifest = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    if manifest.format != 1
        || manifest.product != "VoXnip"
        || manifest.version != version
        || manifest.target != "windows-x86_64"
    {
        return Err(INVALID);
    }
    let Artifacts {
        portable: p,
        desktop: d,
    } = manifest.artifacts;
    p.validate(version, "portable")?;
    d.validate(version, "desktop")?;
    // The v1 desktop field is retained only for older portable readers.
    // A retired channel must never reach download or staging.
    if (!portable && d.size == 1) || p.sha256 == d.sha256 {
        return Err(INVALID);
    }
    Ok(if portable { p } else { d })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Independent release packer fixture signed with RFC 8032 §7.1 TEST 1.
    const KEY: &str = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
    const SIG: &[u8] = b"V3xRlUDBc8RzTpiioc/1RsCwfIY75PEkVpGLLAq0c68t3bh8G/KJB6wC7FhkG/DqNLz5q1jsjZsrgcazT3LiBA==\r\n";
    const RAW: &[u8] = br#"{"format":1,"product":"VoXnip","version":"0.1.1","target":"windows-x86_64","artifacts":{"portable":{"name":"VoXnip-0.1.1-windows-x64-portable.exe","size":256,"sha256":"b843ee11f9039edd3739df53e5f2f590b65262727e0b6498306c48e39ff679b2"},"desktop":{"name":"VoXnip-0.1.1-windows-x64-desktop.exe","size":224,"sha256":"a3307e35b6365a6e56e4ea80a65103a234ada96d91d4fc04cd471f443010633a"}}}"#;

    #[test]
    fn signature_binds_exact_bytes_version_and_key() {
        assert!(verify(RAW, SIG, KEY, "0.1.1", true).is_ok());
        let mut bytes = RAW.to_vec();
        bytes.push(b' ');
        assert!(verify(&bytes, SIG, KEY, "0.1.1", true).is_err());
        assert!(verify(RAW, SIG, KEY, "0.1.2", true).is_err());
        assert!(verify(RAW, &SIG[1..], KEY, "0.1.1", true).is_err());
        assert!(verify(RAW, SIG, "", "0.1.1", true).is_err());
    }

    #[test]
    fn verify_both_channels_and_reject_changed_truncated_oversize_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("staged");
        for (portable, content) in [(true, "portable"), (false, "desktop")] {
            let asset = verify(RAW, SIG, KEY, "0.1.1", portable).unwrap();
            let mut bytes = content.repeat(32).into_bytes();
            let check = |bytes: &[u8]| {
                std::fs::write(&path, bytes).unwrap();
                asset.check(&File::open(&path).unwrap())
            };
            check(&bytes).unwrap();
            assert_eq!(check(&bytes[1..]), Err(INVALID));
            bytes[0] ^= 1;
            assert_eq!(check(&bytes), Err(INVALID));
            bytes[0] ^= 1;
            bytes.push(0);
            assert_eq!(check(&bytes), Err(INVALID));
        }
    }

    #[test]
    fn no_cross_channel_filename_or_path_and_no_unbounded_download() {
        let mut asset = verify(RAW, SIG, KEY, "0.1.1", true).unwrap();
        assert_eq!(asset.validate("0.1.1", "desktop"), Err(INVALID));
        asset.size = 256 * 1024 * 1024 + 1;
        assert_eq!(asset.validate("0.1.1", "portable"), Err(INVALID));
        asset.size = 256;
        asset.name = format!("../{}", asset.name);
        assert_eq!(asset.validate("0.1.1", "portable"), Err(INVALID));
    }
}
