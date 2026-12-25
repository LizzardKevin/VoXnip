use super::{settings, Catalog, Info, Result, Setting};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::{de, Deserialize, Deserializer};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::io::Cursor;
use std::{
    collections::BTreeMap,
    fmt,
    io::{Read, Seek, SeekFrom},
};
use zip::{CompressionMethod, ZipArchive};

pub const LIMIT: usize = 8 * 1024 * 1024;
pub const AGENT_ZIP: usize = 40 * 1024 * 1024;
const AGENT_EXPANDED: u64 = 80 * 1024 * 1024;
const AGENT_FILE: u64 = 20 * 1024 * 1024;
pub const AGENT: &str = "agent-text/3";
pub const AGENT_V2: &str = "agent-text/2";
pub const AGENT_ACCESS: [&str; 2] = ["annotation.text", "selection.image"];
pub const LEGACY_AGENT: &str = "compact-text/1";
const SERVER: &str = "resources/llama/llama-server.exe";
pub const RUNTIMES: [&str; 3] = [
    "resources/llama/msvcp140.dll",
    "resources/llama/vcruntime140.dll",
    "resources/llama/vcruntime140_1.dll",
];
pub const RECEIPT: &str = ".approved.vxplugin";
pub type Contents = BTreeMap<String, Vec<u8>>;
pub type Checks = BTreeMap<String, (u64, String)>;
pub const TEST_KEY: &str = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";

pub fn hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    for byte in bytes {
        write!(s, "{byte:02x}").unwrap();
    }
    s
}

pub fn hash_reader(mut file: impl Read) -> Result<String> {
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|_| "occupied")?;
        if n == 0 {
            return Ok(hex(&digest.finalize()));
        }
        digest.update(&buffer[..n]);
    }
}

pub fn key(encoded: &str) -> Result<VerifyingKey> {
    let bytes = STANDARD.decode(encoded).map_err(|_| "invalidKey")?;
    let key = VerifyingKey::from_bytes(&bytes.try_into().map_err(|_| "invalidKey")?)
        .map_err(|_| "invalidKey")?;
    if key.is_weak() {
        return Err("invalidKey".into());
    }
    Ok(key)
}

pub fn component(s: &str) -> bool {
    if s.is_empty()
        || s.ends_with([' ', '.'])
        || s.encode_utf16().count() > 255
        || s.chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) && !["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    })
}

pub fn identity(id: &str, version: &str) -> Result<Version> {
    if !component(id)
        || !id.contains('.')
        || id.split('.').any(|s| {
            s.is_empty()
                || s.starts_with('-')
                || s.ends_with('-')
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
        || !component(version)
    {
        return Err("invalid".into());
    }
    Version::parse(version).map_err(|_| "invalid".into())
}

fn scan<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<BTreeMap<String, u64>> {
    if zip.len() > 128 {
        return Err("tooLarge".into());
    }
    zip.validate_header_consistency().map_err(|_| "invalid")?;
    let mut files = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut left = AGENT_EXPANDED;
    for index in 0..zip.len() {
        let file = zip.by_index(index).map_err(|_| "invalid")?;
        let name = file.name().map_err(|_| "invalid")?.into_owned();
        let attrs = file.external_attributes();
        if !file.is_file()
            || file.encrypted()
            || file.flags().as_u16() & !0x080e != 0
            || attrs & 0x458 != 0
            || !matches!((attrs >> 16) & 0o170000, 0 | 0o100000)
            || !matches!(
                file.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || file.name_raw() != name.as_bytes()
            || name.split('/').any(|c| !component(c))
            || name.len() > 4096
            || name.split('/').count() > 32
        {
            return Err("invalid".into());
        }
        // Reject file/directory and case aliases before creating anything on disk.
        let mut prefix = String::new();
        for part in name.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let directory = prefix != name;
            if let Some((old, was_dir)) =
                paths.insert(prefix.to_uppercase(), (prefix.clone(), directory))
            {
                if !was_dir || !directory || old != prefix {
                    return Err("invalid".into());
                }
            }
        }
        let size = file.size();
        if size > left
            || size > AGENT_FILE
            || (name == "manifest.json" && size > 65536)
            || (name == "manifest.sig" && size > 256)
        {
            return Err("tooLarge".into());
        }
        left -= size;
        files.insert(name, size);
    }
    Ok(files)
}

fn part<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, size: u64) -> Result<Vec<u8>> {
    let file = zip.by_name(name).map_err(|_| "invalid")?;
    let mut data = Vec::with_capacity(size as usize);
    file.take(size + 1)
        .read_to_end(&mut data)
        .map_err(|_| "invalid")?;
    if data.len() as u64 != size {
        return Err("invalid".into());
    }
    Ok(data)
}

#[cfg(test)]
pub(super) fn unpack(bytes: &[u8]) -> Result<Contents> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| "invalid")?;
    let sizes = scan(&mut zip)?;
    if bytes.len() > LIMIT || sizes.values().sum::<u64>() > LIMIT as u64 {
        return Err("tooLarge".into());
    }
    sizes
        .into_iter()
        .map(|(name, size)| Ok((name.clone(), part(&mut zip, &name, size)?)))
        .collect()
}

// Reject repeated locales in package names, setting labels and option labels.
pub(super) fn names<'de, D: Deserializer<'de>>(
    de: D,
) -> std::result::Result<BTreeMap<String, String>, D::Error> {
    struct Names;
    impl<'de> de::Visitor<'de> for Names {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("localized names")
        }
        fn visit_map<A: de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((locale, name)) = map.next_entry::<String, String>()? {
                if !display(&name) || !display(&locale) || result.insert(locale, name).is_some() {
                    return Err(de::Error::custom("invalid name"));
                }
            }
            Ok(result)
        }
    }
    de.deserialize_map(Names)
}

fn display(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    id: String,
    #[serde(default, deserialize_with = "names")]
    name: BTreeMap<String, String>,
    version: String,
    publisher: Publisher,
    host: Host,
    target: String,
    entry: String,
    capability: String,
    protocol: String,
    #[serde(default)]
    inputs: Vec<String>,
    access: Vec<String>,
    #[serde(default, deserialize_with = "settings::schema")]
    settings: Option<Vec<Setting>>,
    files: Vec<Payload>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publisher {
    name: String,
    #[serde(default, deserialize_with = "present")]
    key_id: Option<String>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Host {
    min: String,
    api: u32,
    #[serde(default, deserialize_with = "present")]
    max_exclusive: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    path: String,
    size: u64,
    sha256: String,
}

fn windows_x64(bytes: &[u8], dll: bool) -> bool {
    if !bytes.starts_with(b"MZ") || bytes.len() < 64 {
        return false;
    }
    let offset = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
    let Some(pe) = bytes.get(offset..) else {
        return false;
    };
    offset >= 64
        && pe.starts_with(b"PE\0\0\x64\x86")
        && pe.len() >= 26
        && pe[22] & 2 != 0
        && (pe[23] & 0x20 != 0) == dll
        && pe[24..26] == [0x0b, 2]
}

pub fn original_protocol(capability: &str, format: u32) -> Result<(&'static str, &'static str)> {
    Ok(match capability {
        "redact" | "selection" | "table" | "palette" | "scan" if format == 2 => {
            ("selection-action/1", "selection.image")
        }
        "stitch" | "compare" if format == 2 => ("images-png/1", "history.images"),
        "handwriting" => ("strokes/1", "ink.strokes"),
        "ocr" if format == 2 => ("selection-png/2", "selection.image"),
        "ocr" | "qr" => ("selection-png/1", "selection.image"),
        "scroll" => ("scroll-png/1", "screen.region"),
        "pinPlus" => ("pin-window/1", "pin.window"),
        "compact" if format == 2 => (LEGACY_AGENT, "annotation.text"),
        _ => return Err("incompatible".into()),
    })
}

// Apply the same rules to incoming manifests and previously saved catalog
// records. Additional inputs can only extend a compatible primary protocol.
pub(super) fn compatible(
    format: u32,
    capability: &str,
    protocol: &str,
    inputs: &[String],
    access: &[String],
) -> bool {
    let access = if inputs.is_empty() {
        access
    } else {
        let Some((permission, base)) = access.split_last() else {
            return false;
        };
        if format != 2
            || protocol != "selection-action/1"
            || !matches!(capability, "translate" | "selection")
            || inputs != ["selection-text/1"]
            || permission != "selection.text"
        {
            return false;
        }
        base
    };
    match (format, capability) {
        (2, "compact") if matches!(protocol, AGENT | AGENT_V2) => access == AGENT_ACCESS,
        (2, "recognition") => {
            protocol == "recognition/1" && access == ["selection.image", "ink.strokes"]
        }
        (2, "translate") => {
            protocol == "selection-action/1" && access == ["selection.image", "agent.translate"]
        }
        _ => original_protocol(capability, format)
            .is_ok_and(|(expected, permission)| protocol == expected && access == [permission]),
    }
}

impl Manifest {
    fn check(&self, host: &Version, sizes: &BTreeMap<String, u64>) -> Result<Checks> {
        identity(&self.id, &self.version)?;
        let parse = |v: &str| {
            if v.len() > 255 {
                return Err("incompatible");
            }
            Version::parse(v).map_err(|_| "incompatible")
        };
        let embedded = matches!(self.protocol.as_str(), AGENT | AGENT_V2);
        if !matches!(self.format, 1 | 2)
            || self.host.api != 1
            || self.target != "windows-x86_64"
            || !cfg!(target_arch = "x86_64")
            || host.cmp_precedence(&parse(&self.host.min)?).is_lt()
            || self
                .host
                .max_exclusive
                .as_deref()
                .map(parse)
                .transpose()?
                .is_some_and(|max| !host.cmp_precedence(&max).is_lt())
            || !compatible(
                self.format,
                &self.capability,
                &self.protocol,
                &self.inputs,
                &self.access,
            )
        {
            return Err("incompatible".into());
        }
        if self.settings.is_some() != (self.format == 2)
            || !display(&self.publisher.name)
            || !self
                .entry
                .strip_prefix("bin/windows-x86_64/")
                .is_some_and(|f| !f.contains('/') && f.to_ascii_lowercase().ends_with(".exe"))
            || !sizes.contains_key(&self.entry)
            || !sizes.contains_key("LICENSE.txt")
            || (embedded && !sizes.contains_key(SERVER))
            || (self.protocol == AGENT && RUNTIMES.iter().any(|&path| !sizes.contains_key(path)))
            || self.files.len() + 1 + usize::from(sizes.contains_key("manifest.sig")) != sizes.len()
        {
            return Err("invalid".into());
        }
        let mut checks = Checks::new();
        for payload in &self.files {
            if (payload.path != self.entry
                && payload.path != "LICENSE.txt"
                && !payload.path.starts_with("resources/"))
                || sizes.get(&payload.path) != Some(&payload.size)
                || payload.sha256.len() != 64
                || !payload.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || checks
                    .insert(
                        payload.path.clone(),
                        (payload.size, payload.sha256.to_ascii_lowercase()),
                    )
                    .is_some()
            {
                return Err("invalid".into());
            }
        }
        Ok(checks)
    }
}

pub struct Package {
    pub files: Contents,
    pub checks: Checks,
    pub entry: String,
    pub info: Info,
    pub digest: String,
    pub public_key: Option<String>,
}

#[derive(PartialEq, Eq)]
pub enum Purpose {
    Preview,
    Install,
    Receipt,
}

impl Catalog {
    fn authenticate<R: Read + Seek>(
        &self,
        zip: &mut ZipArchive<R>,
        compressed: usize,
        digest: String,
        lookup: impl FnOnce(&str) -> Option<String>,
    ) -> Result<Package> {
        let sizes = scan(zip)?;
        let mut files = Contents::new();
        // Only these two small entries can be inflated before authentication.
        for name in ["manifest.json", "manifest.sig"] {
            if let Some(size) = sizes.get(name) {
                files.insert(name.into(), part(zip, name, *size)?);
            }
        }
        let raw = files.get("manifest.json").ok_or("invalid")?;
        let m: Manifest = serde_json::from_slice(raw).map_err(|_| "invalid")?;
        let mut checks = m.check(&self.host, &sizes)?;
        let official = m.id.starts_with("org.voxnip.");
        let signed = m.publisher.key_id.is_some();
        let key_id = m.publisher.key_id.unwrap_or_default();
        let publisher = m.publisher.name;
        let sig = files.get("manifest.sig");
        if signed != sig.is_some() || (signed && !display(&key_id)) {
            return Err("invalidSignature".into());
        }
        let public_key = if official {
            if publisher != "VoXnip" {
                return Err("publisherMismatch".into());
            }
            match &self.official {
                Some((id, k)) if signed && key_id == *id => Some(k.clone()),
                _ => return Err("publisherMismatch".into()),
            }
        } else {
            let normalized = publisher
                .split_whitespace()
                .collect::<String>()
                .to_lowercase();
            if normalized.contains("voxnip")
                || normalized.contains("截语")
                || key_id.to_ascii_lowercase().starts_with("voxnip-")
                || m.id == "org.voxnip"
            {
                return Err("publisherMismatch".into());
            }
            if signed {
                Some(lookup(&m.id).ok_or("unknownPublisher")?)
            } else {
                None
            }
        };
        let development = public_key.as_deref() == Some(TEST_KEY) || key_id == "voxnip-test-1";
        let fingerprint = if let (Some(encoded), Some(data)) = (&public_key, sig) {
            let k = key(encoded)?;
            let signature = STANDARD
                .decode(data.trim_ascii())
                .map_err(|_| "invalidSignature")?;
            let signature = Signature::from_slice(&signature).map_err(|_| "invalidSignature")?;
            k.verify_strict(raw, &signature)
                .map_err(|_| "invalidSignature")?;
            hash(k.as_bytes())
        } else {
            digest.clone()
        };
        let settings = m.settings.unwrap_or_default();
        let info = Info {
            protocol: m.protocol,
            inputs: m.inputs,
            format: m.format,
            settings_values: settings::defaults(&settings)?,
            settings,
            id: m.id,
            name: m.name,
            publisher,
            version: m.version,
            capability: m.capability,
            access: m.access,
            fingerprint,
            key_id,
            signed,
            official,
            development,
            active: false,
            enabled: true,
            can_rollback: false,
        };
        if !info.signed_engine()
            && (compressed > LIMIT || sizes.values().sum::<u64>() > LIMIT as u64)
        {
            return Err("tooLarge".into());
        }
        if matches!(info.protocol.as_str(), AGENT | AGENT_V2) && !info.signed_engine() {
            return Err("publisherMismatch".into());
        }
        for (name, bytes) in &files {
            checks.insert(name.clone(), (bytes.len() as u64, hash(bytes)));
        }
        Ok(Package {
            files,
            checks,
            entry: m.entry,
            info,
            digest,
            public_key,
        })
    }

    #[cfg(test)]
    pub(crate) fn verify(
        &self,
        bytes: Vec<u8>,
        lookup: impl FnOnce(&str) -> Option<String>,
    ) -> Result<Package> {
        self.read_archive(Cursor::new(bytes), Purpose::Install, lookup)
    }

    pub(crate) fn read_archive<R: Read + Seek>(
        &self,
        mut source: R,
        purpose: Purpose,
        lookup: impl FnOnce(&str) -> Option<String>,
    ) -> Result<Package> {
        let len = source.seek(SeekFrom::End(0)).map_err(|_| "occupied")?;
        if len > AGENT_ZIP as u64 || (len > LIMIT as u64 && self.official.is_none()) {
            return Err("tooLarge".into());
        }
        source.rewind().map_err(|_| "occupied")?;
        let mut prefix = [0; 4];
        if source.read_exact(&mut prefix).is_err() || prefix != *b"PK\x03\x04" {
            return Err("invalid".into());
        }
        source.rewind().map_err(|_| "occupied")?;
        let digest = hash_reader(&mut source)?;
        source.rewind().map_err(|_| "occupied")?;
        let mut zip = ZipArchive::new(&mut source).map_err(|_| "invalid")?;
        let mut p = self.authenticate(&mut zip, len as usize, digest, lookup)?;
        // A signed Agent receipt binds every installed file. Verify the ZIP
        // digest above and stream hashes from the held files in Held::check.
        if purpose == Purpose::Receipt && p.info.signed_engine() {
            return Ok(p);
        }
        for (name, (size, digest)) in &p.checks {
            if p.files.contains_key(name) {
                continue;
            }
            let data = part(&mut zip, name, *size)?;
            if &hash(&data) != digest
                || ((name == &p.entry || (p.info.signed_engine() && name == SERVER))
                    && !windows_x64(&data, false))
                || (p.info.official_agent()
                    && RUNTIMES.contains(&name.as_str())
                    && !windows_x64(&data, true))
                || (name == "LICENSE.txt" && data.trim_ascii().is_empty())
            {
                return Err("invalid".into());
            }
            if purpose == Purpose::Install {
                p.files.insert(name.clone(), data);
            }
        }
        if purpose == Purpose::Install {
            drop(zip);
            source.rewind().map_err(|_| "occupied")?;
            let mut bytes = vec![0; len as usize];
            source.read_exact(&mut bytes).map_err(|_| "occupied")?;
            p.files.insert(RECEIPT.to_string(), bytes);
        }
        Ok(p)
    }
}
