//! The two GZip hand-writing binaries that shipped before ZIP v1.
//! Never try this path for a ZIP or for any other plugin identity.
use crate::component_file;
use flate2::bufread::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use voxnip_plugin_host::{Info, Preview};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const ID: &str = "legacy:handwriting";
const MAX_SIZE: u64 = 1024 * 1024;
const HASHES: [&str; 2] = [
    "490354DD3FE9F204DF794D32145E87AD6FA268963D857A505A4CA59200B32FDA",
    "3378834E215F36B92D8D98E4EFA7697BB6686AAE6A1C4598DD9FBBAB98EFBA5A",
];

fn path(enabled: bool) -> Result<PathBuf, String> {
    let file = if enabled {
        "VoXnip.Handwriting.exe"
    } else {
        "VoXnip.Handwriting.disabled"
    };
    Ok(component_file::root()
        .ok_or("unavailable")?
        .join("plugins")
        .join(file))
}

fn info(enabled: bool, hash: String) -> Info {
    Info {
        id: ID.into(),
        version: "0.1.0".into(),
        capability: "handwriting".into(),
        protocol: "strokes/1".into(),
        inputs: Vec::new(),
        name: [
            ("zh".into(), "手写识别（旧版）".into()),
            ("en".into(), "Handwriting (legacy)".into()),
        ]
        .into(),
        publisher: "VoXnip".into(),
        signed: false,
        official: true,
        development: false,
        key_id: String::new(),
        fingerprint: hash,
        access: vec!["ink.strokes".into()],
        enabled,
        active: enabled,
        can_rollback: false,
        format: 1,
        settings: Vec::new(),
        settings_values: Default::default(),
    }
}
fn digest(data: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::new();
    for byte in Sha256::digest(data) {
        write!(result, "{byte:02X}").unwrap();
    }
    result
}
pub fn current() -> Option<Info> {
    for enabled in [true, false] {
        let p = path(enabled).ok()?;
        if let Ok(mut file) = checked(&p, &HASHES, false) {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).ok()?;
            return Some(info(enabled, digest(&bytes)));
        }
    }
    None
}
pub fn preview(source: &Path) -> Result<Preview, String> {
    let mut data = Vec::new();
    File::open(source)
        .and_then(|f| f.take(MAX_SIZE + 1).read_to_end(&mut data))
        .map_err(|_| "invalid")?;
    if data.len() as u64 > MAX_SIZE {
        return Err("tooLarge".into());
    }
    let mut payload = Vec::new();
    let mut decoder = GzDecoder::new(&data[..]).take(MAX_SIZE + 1);
    decoder.read_to_end(&mut payload).map_err(|_| "invalid")?;
    let hash = digest(&payload);
    if !HASHES.contains(&hash.as_str()) || !decoder.into_inner().into_inner().is_empty() {
        return Err("invalid".into());
    }
    Ok(Preview {
        info: info(true, hash),
        digest: digest(&data),
    })
}
pub fn install(source: &Path, expected: &str, enable: bool) -> Result<(), String> {
    let pack = preview(source)?;
    if pack.digest != expected {
        return Err("changed".into());
    }
    if current().is_some() {
        return Err("versionConflict".into());
    }
    let dest = path(enable)?;
    if dest.try_exists().map_err(|_| "occupied")? {
        return Err("occupied".into());
    }
    unpack(source, &dest, &[&pack.info.fingerprint]).map_err(|_| "invalid".into())
}
pub fn enable(on: bool) -> Result<(), String> {
    let Some(old) = current() else {
        return Err("unavailable".into());
    };
    if old.enabled == on {
        return Ok(());
    }
    let dest = path(on)?;
    if dest.try_exists().map_err(|_| "occupied")? {
        return Err("occupied".into());
    }
    fs::rename(path(!on)?, dest).map_err(|_| "occupied".into())
}
pub fn uninstall() -> Result<(), String> {
    let old = current().ok_or("unavailable")?;
    let file = checked(&path(old.enabled)?, &HASHES, true).map_err(|_| "occupied")?;
    component_file::remove(file).map_err(|_| "occupied".into())
}
pub fn launch() -> Result<(Command, File), String> {
    let p = path(true)?;
    let file = checked(&p, &HASHES, false).map_err(|_| "invalid")?;
    let mut command = Command::new(p);
    command.creation_flags(CREATE_NO_WINDOW);
    Ok((command, file))
}

pub(super) fn checked(path: &Path, hashes: &[&str], remove: bool) -> io::Result<File> {
    let meta = path.symlink_metadata()?;
    if meta.len() > MAX_SIZE
        || !path
            .parent()
            .and_then(|p| p.symlink_metadata().ok())
            .is_some_and(|m| m.is_dir() && component_file::plain(&m))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    component_file::open(path, meta.len(), hashes, remove)
}

fn unpack(source: &Path, target: &Path, hashes: &[&str]) -> io::Result<()> {
    let mut bytes = Vec::new();
    File::open(source)?
        .take(MAX_SIZE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dir = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    if !component_file::plain(&dir.symlink_metadata()?) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let stage = target.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = File::create_new(&stage)?;
    let result = (|| {
        let mut payload = GzDecoder::new(&bytes[..]).take(MAX_SIZE + 1);
        let length = io::copy(&mut payload, &mut out)?;
        if length > MAX_SIZE || !payload.into_inner().into_inner().is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        out.sync_all()?;
        drop(out);
        drop(checked(&stage, hashes, false)?);
        fs::rename(&stage, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Write;

    #[test]
    fn only_the_matching_plugin_is_installable_and_removed_by_handle() {
        let dir = std::env::temp_dir().join(format!("voxnip-plugin-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let package = dir.join("手写.vxplugin");
        let dest = dir.join("plugins/VoXnip.Handwriting.exe");
        let data = b"local fixture, never executed";
        use std::fmt::Write as _;
        let mut hash = String::new();
        for byte in Sha256::digest(data) {
            write!(hash, "{byte:02X}").unwrap();
        }
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(data).unwrap();
        let bytes = encoder.finish().unwrap();
        fs::write(&package, &bytes).unwrap();
        assert!(unpack(&package, &dest, &[&"0".repeat(64)]).is_err());
        assert!(!dest.exists());
        unpack(&package, &dest, &[&hash]).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        fs::write(&package, &bytes[..bytes.len() / 2]).unwrap();
        assert!(unpack(&package, &dest, &[&hash]).is_err());
        assert!(checked(&dest, &[&"f".repeat(64)], true).is_err());
        let held = checked(&dest, &[&hash], false).unwrap();
        assert!(fs::write(&dest, "changed").is_err());
        drop(held);
        component_file::remove(checked(&dest, &[&hash], true).unwrap()).unwrap();
        assert!(!dest.exists() && package.exists());
        fs::remove_dir(dir.join("plugins")).unwrap();
        fs::remove_file(package).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
