//! Synchronous Windows plugin catalog. Keep the returned Launch alive through spawn.
mod disk;
mod package;
mod settings;

use disk::Held;
use package::{identity, Package, Purpose};
use semver::Version;
use serde::{Deserialize, Serialize};
use settings::Values;
pub use settings::{Choice, Setting};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    ops::{Deref, DerefMut},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

type Result<T> = std::result::Result<T, String>;
static ACCESS: Mutex<()> = Mutex::new(());
const SETTINGS_ENV: &str = "VOXNIP_PLUGIN_SETTINGS";

fn legacy_format() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default = "legacy_format")]
    pub format: u32,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub settings_values: Values,
    pub id: String,
    pub name: BTreeMap<String, String>,
    pub capability: String,
    pub version: String,
    pub publisher: String,
    pub key_id: String,
    pub fingerprint: String,
    pub access: Vec<String>,
    pub signed: bool,
    pub official: bool,
    pub development: bool,
    pub enabled: bool,
    pub active: bool,
    pub can_rollback: bool,
}

impl Info {
    pub fn official_agent(&self) -> bool {
        self.protocol == package::AGENT && self.signed_engine()
    }

    // Keep old signed packages verifiable at their original path for
    // migration and uninstall, without treating them as runnable.
    fn signed_engine(&self) -> bool {
        self.id == "org.voxnip.qwen"
            && matches!(self.protocol.as_str(), package::AGENT | package::AGENT_V2)
            && self.format == 2
            && self.capability == "compact"
            && self.access == package::AGENT_ACCESS
            && self.official
            && self.signed
            && !self.development
            && self.key_id == "voxnip-release-1"
            && self.publisher == "VoXnip"
    }

    // These signed, local previews predate the public image-output plugin.
    // Only their exact receipts are eligible for the version correction.
    fn preview_palette(&self, digest: &str) -> bool {
        self.official
            && self.signed
            && self.id == "org.voxnip.palette"
            && matches!(
                (self.version.as_str(), digest),
                (
                    "0.1.2",
                    "462b8288e099620509e1c0697555cb58ced0eac5448537e6e4c7e3574581a280"
                ) | (
                    "0.1.3",
                    "5192fa0e9f829cc56d6247419a670bf4e8a12cfcddfec76035b266495a103271"
                        | "ec8b7b596a7e753d1bd76826824541616cbb76844a9226dae828579e4a737c60"
                )
            )
    }

    fn retired(&self, digest: &str) -> bool {
        matches!(self.capability.as_str(), "compare" | "scan")
            || self.preview_palette(digest)
            || self.capability == "compact" && !self.official_agent()
    }

    fn supported(&self, digest: &str) -> Result<()> {
        if self.retired(digest) {
            Err("incompatible".into())
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub info: Info,
    pub digest: String,
}

#[derive(Debug)]
pub struct Launch {
    command: Command,
    _held: Held,
}

impl Deref for Launch {
    type Target = Command;
    fn deref(&self) -> &Self::Target {
        &self.command
    }
}

impl DerefMut for Launch {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.command
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct Release {
    info: Info,
    digest: String,
    public_key: Option<String>,
    // Keep mutable choices outside the signed package metadata and snapshot
    // them alongside the previous version for a rollback.
    #[serde(default)]
    values: Values,
}

#[derive(Serialize, Deserialize)]
struct Record {
    current: Release,
    previous: Option<Release>,
    enabled: bool,
    active: bool,
}

impl Record {
    fn info(&self) -> Info {
        let mut info = Info {
            enabled: self.enabled && !self.current.info.retired(&self.current.digest),
            active: self.active && !self.current.info.retired(&self.current.digest),
            can_rollback: self
                .previous
                .as_ref()
                .is_some_and(|r| !r.info.retired(&r.digest)),
            ..self.current.info.clone()
        };
        info.settings_values.extend(self.current.values.clone());
        info
    }
}

type Records = BTreeMap<String, Record>;

#[derive(Clone)]
pub struct Catalog {
    root: PathBuf,
    host: Version,
    official: Option<(String, String)>,
}

impl Catalog {
    pub fn new(root: PathBuf, official: Option<(&str, &str)>, host: &str) -> Result<Self> {
        if !root.is_absolute() || root.parent().is_none() {
            return Err("invalid".into());
        }
        if let Some((id, public_key)) = official {
            package::key(public_key)?;
            if !matches!(id, "voxnip-test-1" | "voxnip-release-1")
                || (id == "voxnip-release-1" && public_key == package::TEST_KEY)
            {
                return Err("invalidKey".into());
            }
        }
        Ok(Self {
            root,
            host: Version::parse(host).map_err(|_| "incompatible")?,
            official: official.map(|(id, k)| (id.to_owned(), k.to_owned())),
        })
    }

    fn state(&self) -> PathBuf {
        self.root.join(".catalog.json")
    }

    fn open(&self, create: bool) -> Result<(Vec<File>, Records)> {
        let parent = self.root.parent().ok_or("invalid")?;
        if !create && !disk::exists(&self.root)? {
            return Ok((vec![], Records::new()));
        }
        if create && !disk::exists(parent)? {
            fs::create_dir_all(parent).map_err(|_| "occupied")?;
        }
        let guards = vec![
            disk::directory(parent, false)?,
            disk::directory(&self.root, create)?,
        ];
        let mut active = BTreeSet::new();
        let mut records = Records::new();
        if disk::exists(&self.state())? {
            let (_, raw) = disk::read(&self.state(), false)?;
            records = serde_json::from_slice(&raw).map_err(|_| "invalid")?;
            for (id, item) in &mut records {
                for r in std::iter::once(&mut item.current).chain(&mut item.previous) {
                    if r.info.protocol.is_empty() {
                        r.info.protocol =
                            package::original_protocol(&r.info.capability, r.info.format)?
                                .0
                                .into();
                    }
                }
                for r in std::iter::once(&item.current).chain(&item.previous) {
                    identity(id, &r.info.version)?;
                    settings::validate(&r.info.settings, &r.values)?;
                    if !matches!(r.info.format, 1 | 2)
                        || !package::compatible(
                            r.info.format,
                            &r.info.capability,
                            &r.info.protocol,
                            &r.info.inputs,
                            &r.info.access,
                        )
                        || (r.info.format == 1 && !r.info.settings.is_empty())
                        || settings::defaults(&r.info.settings)? != r.info.settings_values
                        || id != &r.info.id
                        || r.info.capability != item.current.info.capability
                        || r.info.official != id.starts_with("org.voxnip.")
                        || r.info.signed != r.public_key.is_some()
                        || (r.info.official && !r.info.signed)
                        || r.info.publisher != item.current.info.publisher
                        || r.info.key_id != item.current.info.key_id
                        || r.public_key != item.current.public_key
                    {
                        return Err("invalid".into());
                    }
                }
                if item.active
                    && (!item.enabled || !active.insert(item.current.info.capability.clone()))
                {
                    return Err("invalid".into());
                }
            }
        }
        Ok((guards, records))
    }

    fn save(&self, records: &Records) -> Result<()> {
        disk::publish(
            &self.state(),
            &serde_json::to_vec(records).map_err(|_| "invalid")?,
        )
    }

    fn path(&self, release: &Release) -> PathBuf {
        let base = self.root.join(&release.info.id);
        let version = &release.info.version;
        if release.info.id == "org.voxnip.palette"
            && version == "0.1.2"
            && !release.info.preview_palette(&release.digest)
        {
            return base.join("palette-0.1.2");
        }
        if release.info.signed_engine() {
            let prefix = if release.info.official_agent() {
                "agent3"
            } else {
                "agent2"
            };
            return base.join(if version.len() <= 248 {
                format!("{prefix}-{version}")
            } else {
                format!("{prefix}-{}", package::hash(version.as_bytes()))
            });
        }
        match release.info.format {
            1 => base.join(version),
            _ if version.len() <= 252 => base.join(format!("f2-{version}")),
            _ => base.join(format!("f2-{}", package::hash(version.as_bytes()))),
        }
    }

    // The receipt is the exact user-approved ZIP. Re-verify its origin against
    // this build, then compare every installed byte before returning any handle.
    fn checked(&self, release: &Release, remove: bool) -> Result<(Held, PathBuf)> {
        let path = self.path(release);
        let mut held = Held::open(&path, remove)?;
        let p = self.read_archive(held.receipt(), Purpose::Receipt, |_| {
            release.public_key.clone()
        })?;
        if p.digest != release.digest
            || p.info != release.info
            || p.public_key != release.public_key
        {
            return Err("invalid".into());
        }
        held.check(&path, &p.checks, remove)?;
        Ok((held, path.join(p.entry)))
    }

    pub fn list(&self) -> Result<Vec<Info>> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, records) = self.open(false)?;
        Ok(records
            .values()
            .filter(|r| !r.current.info.preview_palette(&r.current.digest))
            .map(Record::info)
            .collect())
    }

    fn prepare(
        &self,
        records: &Records,
        path: &Path,
        key: Option<&str>,
        purpose: Purpose,
    ) -> Result<Package> {
        let p = self.read_archive(disk::guarded(path, false)?, purpose, |id| {
            key.map(str::to_owned)
                .or_else(|| records.get(id).and_then(|r| r.current.public_key.clone()))
        })?;
        p.info.supported(&p.digest)?;
        if let Some(record) = records.get(&p.info.id) {
            let old = &record.current;
            if p.public_key != old.public_key
                || p.info.publisher != old.info.publisher
                || p.info.key_id != old.info.key_id
                || p.info.capability != old.info.capability
            {
                return Err("publisherMismatch".into());
            }
            let next = identity(&p.info.id, &p.info.version)?;
            let last = identity(&p.info.id, &old.info.version)?;
            let migration = next == last
                && ((old.info.format == 1 && p.info.format == 2)
                    || (matches!(
                        old.info.protocol.as_str(),
                        package::LEGACY_AGENT | package::AGENT_V2
                    ) && p.info.official_agent()));
            let palette_migration = old.info.preview_palette(&old.digest)
                && p.info.official
                && p.info.signed
                && p.info.version == "0.1.2"
                && p.info.settings_values.contains_key("style");
            if !migration
                && !palette_migration
                && !next.cmp_precedence(&last).is_gt()
                && p.digest != old.digest
            {
                return Err("versionConflict".into());
            }
        }
        Ok(p)
    }

    pub fn inspect(&self, path: &Path, key: Option<&str>) -> Result<Preview> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, records) = self.open(false)?;
        let mut p = self.prepare(&records, path, key, Purpose::Preview)?;
        if let Some(record) = records.get(&p.info.id) {
            p.info.settings_values.extend(settings::compatible(
                &p.info.settings,
                &record.current.values,
            ));
        }
        Ok(Preview {
            info: p.info,
            digest: p.digest,
        })
    }

    pub fn install(&self, path: &Path, key: Option<&str>, digest: &str) -> Result<Info> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(true)?;
        let p = self.prepare(&records, path, key, Purpose::Install)?;
        if p.digest != digest {
            return Err("changed".into());
        }
        let id = p.info.id.clone();
        let _id_dir = disk::directory(&self.root.join(&id), true)?;
        let previous = records.get(&id);
        if let Some(old) = previous {
            self.checked(&old.current, false)?;
            if old.current.digest == digest {
                return Ok(old.info());
            }
        }
        let current = Release {
            values: previous
                .map(|r| settings::compatible(&p.info.settings, &r.current.values))
                .unwrap_or_default(),
            info: p.info,
            digest: p.digest,
            public_key: p.public_key,
        };
        let target = self.path(&current);
        // A previous crash may have left a fully written, unselected version.
        // Reuse only the exact confirmed bytes. Never replace another directory.
        let staged = !disk::exists(&target)?;
        if staged {
            disk::stage(&target, &p.files)?;
        }
        drop(p.files);
        let (held, _) = self.checked(&current, false)?;
        let record = Record {
            active: previous.map_or_else(
                || {
                    !records
                        .values()
                        .any(|r| r.current.info.capability == current.info.capability)
                },
                |r| r.active,
            ),
            enabled: previous.is_none_or(|r| r.enabled),
            previous: previous
                .filter(|r| !r.current.info.retired(&r.current.digest))
                .map(|r| r.current.clone()),
            current,
        };
        let info = record.info();
        let retired = records.insert(id.clone(), record);
        if let Err(error) = self.save(&records) {
            drop(held);
            if staged {
                if let Ok((guard, _)) = self.checked(&records[&id].current, true) {
                    let _ = guard.erase(&target);
                }
            }
            return Err(error);
        }
        for old in retired.into_iter().flat_map(|r| {
            r.previous
                .into_iter()
                .chain(Some(r.current).filter(|v| v.info.retired(&v.digest)))
        }) {
            if old.digest != digest {
                if let Ok((held, _)) = self.checked(&old, true) {
                    let _ = held.erase(&self.path(&old));
                }
            }
        }
        Ok(info)
    }

    /// Replace the provider's overrides. Unspecified options use package defaults.
    pub fn configure(&self, id: &str, values: Values) -> Result<()> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(false)?;
        let current = &mut records.get_mut(id).ok_or("unavailable")?.current;
        current.info.supported(&current.digest)?;
        settings::validate(&current.info.settings, &values)?;
        let (_guard, _) = self.checked(current, false)?;
        current.values = values;
        self.save(&records)
    }

    pub fn enable(&self, id: &str, enabled: bool) -> Result<()> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(false)?;
        let cap = &records
            .get(id)
            .ok_or("unavailable")?
            .current
            .info
            .capability;
        let other = records
            .iter()
            .any(|(k, r)| k != id && r.active && &r.current.info.capability == cap);
        let record = records.get_mut(id).ok_or("unavailable")?;
        if enabled {
            record.current.info.supported(&record.current.digest)?;
            self.checked(&record.current, false)?;
        }
        record.enabled = enabled;
        record.active = enabled && !other;
        self.save(&records)
    }

    pub fn select(&self, id: &str) -> Result<()> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(false)?;
        let target = records.get(id).ok_or("unavailable")?;
        target.current.info.supported(&target.current.digest)?;
        if !target.enabled {
            return Err("disabled".into());
        }
        self.checked(&target.current, false)?;
        let cap = target.current.info.capability.clone();
        for (key, record) in &mut records {
            if record.current.info.capability == cap {
                record.active = key == id;
            }
        }
        self.save(&records)
    }

    pub fn rollback(&self, id: &str) -> Result<()> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(false)?;
        let record = records.get_mut(id).ok_or("unavailable")?;
        let mut old = record.previous.take().ok_or("unavailable")?;
        old.info.supported(&old.digest)?;
        let (_guard, _) = self.checked(&old, false)?;
        // A reset in the newer version also clears a shared override. Keep
        // options it couldn't represent, e.g. a removed language, for rollback.
        for key in settings::compatible(&record.current.info.settings, &old.values).keys() {
            if !record.current.values.contains_key(key) {
                old.values.remove(key);
            }
        }
        old.values.extend(settings::compatible(
            &old.info.settings,
            &record.current.values,
        ));
        let retired = std::mem::replace(&mut record.current, old);
        self.save(&records)?;
        if let Ok((held, _)) = self.checked(&retired, true) {
            let _ = held.erase(&self.path(&retired));
        }
        Ok(())
    }
    pub fn uninstall(&self, id: &str) -> Result<()> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, mut records) = self.open(false)?;
        let r = records.remove(id).ok_or("unavailable")?;
        let mut releases = vec![];
        for release in std::iter::once(&r.current).chain(&r.previous) {
            releases.push((self.checked(release, true)?.0, self.path(release)));
        }
        self.save(&records)?;
        for (held, path) in releases {
            held.erase(&path)?;
        }
        let _ = fs::remove_dir(self.root.join(id));
        Ok(())
    }

    pub fn launch(&self, capability: &str) -> Result<Launch> {
        self.launch_with(capability, Values::new())
    }

    /// Validate a single invocation against the signed schema without changing preferences.
    pub fn launch_with(&self, capability: &str, overrides: Values) -> Result<Launch> {
        let _lock = ACCESS.lock().map_err(|_| "occupied")?;
        let (_dirs, records) = self.open(false)?;
        let active = records
            .values()
            .find(|r| r.active && r.current.info.capability == capability)
            .ok_or("unavailable")?;
        active.current.info.supported(&active.current.digest)?;
        settings::validate(&active.current.info.settings, &overrides)?;
        let (held, path) = self.checked(&active.current, false)?;
        let mut command = Command::new(path);
        command.creation_flags(CREATE_NO_WINDOW);
        if active.current.info.format == 2 {
            let mut settings = active.info().settings_values;
            settings.extend(overrides);
            let values = serde_json::to_string(&settings).map_err(|_| "invalid")?;
            command.env(SETTINGS_ENV, values);
        } else {
            command.env_remove(SETTINGS_ENV);
        }
        Ok(Launch {
            command,
            _held: held,
        })
    }
}

#[cfg(test)]
mod tests;
