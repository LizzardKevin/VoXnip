//! Capability routing for local providers. No package dictates a command,
//! an executable path outside its release, or its own trust root.
pub(crate) mod distribution;
pub(crate) mod image;
mod legacy;
pub(crate) mod pipe;
mod scroll;
use crate::{component_file, dialogs};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    ops::{Deref, DerefMut},
    os::windows::io::{AsHandle, AsRawHandle, OwnedHandle},
    path::PathBuf,
    process::{Child, Command},
    sync::Mutex,
};
use voxnip_plugin_host::{Catalog, Info, Preview};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::Threading::{TerminateProcess, WaitForSingleObject},
};

pub(crate) const PUBLIC_KEY: &str = include_str!("../../../plugins/voxnip-release-1.pub");
static STORE: Mutex<Option<Store>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Handwriting,
    Ocr,
    Qr,
    Scroll,
    PinPlus,
    Compact,
    Translate,
    Redact,
    Selection,
    Stitch,
    Table,
    Palette,
}
impl Kind {
    pub(crate) fn selection_action(self) -> bool {
        matches!(
            self,
            Self::Translate | Self::Redact | Self::Selection | Self::Table | Self::Palette
        )
    }

    fn name(self) -> &'static str {
        match self {
            Self::Handwriting => "handwriting",
            Self::Ocr => "ocr",
            Self::Qr => "qr",
            Self::Scroll => "scroll",
            Self::PinPlus => "pinPlus",
            Self::Compact => "compact",
            Self::Translate => "translate",
            Self::Redact => "redact",
            Self::Selection => "selection",
            Self::Stitch => "stitch",
            Self::Table => "table",
            Self::Palette => "palette",
        }
    }
}

struct Pending {
    file: PathBuf,
    key: Option<String>,
    preview: Option<Preview>,
}
struct Store {
    catalog: Catalog,
    providers: Vec<Info>,
    pending: Option<Pending>,
    children: Vec<(String, Kind, OwnedHandle)>,
}

impl Store {
    fn new() -> Result<Self, String> {
        let root = component_file::root().ok_or("unavailable")?.join("plugins");
        let catalog = Catalog::new(
            root,
            Some(("voxnip-release-1", PUBLIC_KEY.trim())),
            env!("CARGO_PKG_VERSION"),
        )?;
        let mut store = Self {
            catalog,
            providers: vec![],
            pending: None,
            children: vec![],
        };
        store.refresh()?;
        Ok(store)
    }
    fn refresh(&mut self) -> Result<Vec<Info>, String> {
        let mut rows = self.catalog.list()?;
        // Keep old test installations readable without exposing retired tools.
        rows.retain(|row| !matches!(row.capability.as_str(), "compare" | "scan"));
        if let Some(old) = legacy::current() {
            if old.active {
                for row in rows.iter_mut().filter(|p| p.capability == "handwriting") {
                    row.active = false
                }
            }
            rows.push(old);
        }
        self.providers = rows;
        Ok(self.providers.clone())
    }
    fn active(&self, kind: Kind) -> Option<&Info> {
        // Keep a user's explicitly selected single-purpose provider. The combined
        // package supplies the remaining readers, including on a clean install.
        let active = |capability: &str| {
            self.providers
                .iter()
                .find(|p| p.enabled && p.active && p.capability == capability)
        };
        active(kind.name()).or_else(|| match kind {
            Kind::Handwriting | Kind::Ocr | Kind::Qr => active("recognition"),
            _ => None,
        })
    }

    // Hold a duplicate handle to the actual child, never look it up again by
    // PID. A provider switch must also release any click-through pin session.
    fn stop(&mut self, id: &str) {
        if id == crate::compact::AGENT {
            crate::compact::stop();
        }
        self.stop_matching(id, None)
    }
    fn stop_matching(&mut self, id: &str, only: Option<Kind>) {
        self.children.retain(|(owner, kind, child)| unsafe {
            let h = child.as_raw_handle();
            if WaitForSingleObject(h, 0) != WAIT_TIMEOUT {
                return false;
            }
            if id != owner || only.is_some_and(|wanted| wanted != *kind) {
                return true;
            }
            TerminateProcess(h, 1);
            WaitForSingleObject(h, 500) == WAIT_TIMEOUT
        })
    }
    fn deactivate_legacy(&mut self, cap: &str) -> Result<(), String> {
        if cap == "handwriting"
            && self
                .providers
                .iter()
                .any(|p| p.id == legacy::ID && p.active)
        {
            self.stop(legacy::ID);
            legacy::enable(false)?;
        }
        Ok(())
    }
    fn inspect(&mut self, source: Option<PathBuf>, key: Option<String>) -> Result<Preview, String> {
        let file = if let Some(path) = source {
            path
        } else {
            self.pending.take().ok_or("changed")?.file
        };
        self.pending = None;
        let mut magic = [0u8; 2];
        File::open(&file)
            .and_then(|mut f| f.read_exact(&mut magic))
            .map_err(|_| "invalid")?;
        let result = if magic == [0x1f, 0x8b] {
            legacy::preview(&file)
        } else {
            self.catalog.inspect(&file, key.as_deref())
        };
        if result.is_ok()
            || matches!(
                result.as_ref().err().map(String::as_str),
                Some("unknownPublisher" | "invalidKey" | "invalidSignature")
            )
        {
            self.pending = Some(Pending {
                file,
                key,
                preview: result.as_ref().ok().cloned(),
            });
        }
        result
    }
    fn confirm(&mut self, digest: &str) -> Result<Vec<Info>, String> {
        let pending = self.pending.take().ok_or("changed")?;
        let preview = pending
            .preview
            .filter(|v| v.digest == digest)
            .ok_or("changed")?;
        if preview.info.id == legacy::ID {
            legacy::install(
                &pending.file,
                digest,
                self.active(Kind::Handwriting).is_none(),
            )?;
        } else {
            let installed = self
                .catalog
                .install(&pending.file, pending.key.as_deref(), digest)?;
            self.stop(&installed.id);
            if installed.id == "org.voxnip.handwriting" {
                self.deactivate_legacy("handwriting")?;
            }
        }
        self.refresh()
    }
    fn manage(&mut self, id: &str, op: Action) -> Result<Vec<Info>, String> {
        let row = self
            .providers
            .iter()
            .find(|row| row.id == id)
            .ok_or("unavailable")?
            .clone();
        if !matches!(op, Action::Enable | Action::Select) {
            self.stop(id)
        }
        if id == legacy::ID {
            match op {
                Action::Select | Action::Enable => {
                    if let Some(active) = self.active(Kind::Handwriting) {
                        let name = active.id.clone();
                        self.stop(&name);
                    }
                    legacy::enable(true)?;
                }
                Action::Disable => legacy::enable(false)?,
                Action::Uninstall => legacy::uninstall()?,
                Action::Rollback => return Err("unavailable".into()),
            }
        } else {
            match op {
                Action::Select => {
                    self.catalog.select(id)?;
                    self.deactivate_legacy(&row.capability)?;
                    if let Some(old) = self
                        .providers
                        .iter()
                        .find(|v| v.active && v.capability == row.capability && v.id != id)
                    {
                        let old_id = old.id.clone();
                        self.stop(&old_id)
                    }
                }
                Action::Enable | Action::Disable => {
                    self.catalog.enable(id, op == Action::Enable)?
                }
                Action::Rollback => self.catalog.rollback(id)?,
                Action::Uninstall => self.catalog.uninstall(id)?,
            }
        }
        self.refresh()
    }
}

fn access<T>(f: impl FnOnce(&mut Store) -> Result<T, String>) -> Result<T, String> {
    let mut store = STORE.lock().map_err(|_| "occupied")?;
    if store.is_none() {
        *store = Some(Store::new()?);
    }
    f(store.as_mut().unwrap())
}

pub fn shutdown() {
    crate::compact::stop();
    if let Ok(mut lock) = STORE.lock() {
        if let Some(store) = lock.as_mut() {
            let ids: Vec<_> = store.children.iter().map(|(id, _, _)| id.clone()).collect();
            for id in ids {
                store.stop(&id)
            }
        }
    }
}

pub fn stop(kind: Kind) {
    let _ = access(|store| {
        if let Some(id) = store.active(kind).map(|p| p.id.clone()) {
            store.stop_matching(&id, Some(kind));
        }
        Ok(())
    });
}
pub fn installed() -> Vec<Info> {
    access(|s| s.refresh()).unwrap_or_default()
}
pub fn agent() -> Option<crate::compact::Settings> {
    access(|s| Ok(s.active(Kind::Compact).and_then(crate::compact::settings)))
        .ok()
        .flatten()
}
pub(crate) const LANGUAGES: [&str; 7] = ["auto", "zh", "en", "ja", "ko", "fr", "es"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LanguagePair {
    pub source: &'static str,
    pub target: &'static str,
}

impl LanguagePair {
    pub fn default_for_capture() -> Self {
        access(|s| {
            let row = s.active(Kind::Translate).ok_or("unavailable")?;
            let setting = |key: &str| {
                row.settings_values
                    .get(key)
                    .and_then(|v| v.as_str())
                    .and_then(|v| LANGUAGES.iter().copied().find(|code| *code == v))
            };
            Ok(Self {
                source: setting("language").unwrap_or("auto"),
                target: setting("target").filter(|t| *t != "auto").unwrap_or("zh"),
            })
        })
        .unwrap_or(Self {
            source: "auto",
            target: "zh",
        })
    }

    pub fn swap(&mut self) {
        if self.source == "auto" {
            self.source = self.target;
            self.target = if self.source == "zh" { "en" } else { "zh" };
        } else {
            std::mem::swap(&mut self.source, &mut self.target);
        }
    }

    pub fn set(&mut self, source: bool, code: &'static str) {
        if source {
            if self.target == code && self.source != code {
                self.swap();
            }
            self.source = code;
        } else if code != "auto" {
            if self.source == code && self.target != code {
                self.swap();
            }
            self.target = code;
        }
    }
}

pub fn accepts_text(kind: Kind) -> bool {
    access(|s| {
        Ok(s.active(kind)
            .is_some_and(|p| p.inputs == ["selection-text/1"]))
    })
    .unwrap_or(false)
}

pub fn selection_name(lang: &str) -> Option<String> {
    access(|store| {
        Ok(store.active(Kind::Selection).map(|row| {
            row.name
                .get(lang)
                .or_else(|| row.name.get("en"))
                .unwrap_or(&row.id)
                .clone()
        }))
    })
    .ok()
    .flatten()
}
pub fn available(kind: Kind) -> bool {
    access(|s| Ok(s.active(kind).is_some())).unwrap_or(false)
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Enable,
    Disable,
    Select,
    Rollback,
    Uninstall,
}

#[tauri::command]
pub fn inspect_plugin(
    window: tauri::WebviewWindow,
    key: Option<String>,
) -> Result<Option<Preview>, String> {
    if window.label() != "settings" {
        return Err("unavailable".into());
    }
    let source = if key.is_none() {
        access(|s| {
            s.pending = None;
            Ok(())
        })?;
        let hwnd = window.hwnd().map_err(|_| "failed")?.0;
        let Some(path) = dialogs::choose_file(hwnd, "VoXnip (*.vxplugin)\0*.vxplugin") else {
            return Ok(None);
        };
        Some(path)
    } else {
        None
    };
    access(|s| s.inspect(source, key).map(Some))
}
#[tauri::command]
pub fn confirm_plugin(digest: String) -> Result<Vec<Info>, String> {
    access(|s| s.confirm(&digest))
}
#[tauri::command]
pub fn manage_plugin(id: String, op: Action) -> Result<Vec<Info>, String> {
    access(|s| s.manage(&id, op))
}

#[tauri::command]
pub fn configure_plugin(
    id: String,
    values: BTreeMap<String, serde_json::Value>,
) -> Result<Vec<Info>, String> {
    access(|store| {
        store.catalog.configure(&id, values)?;
        if id == crate::compact::AGENT {
            crate::compact::reset_engine();
        }
        store.refresh()
    })
}

pub fn handwriting_mode(
    legacy: crate::config::editor::Handwriting,
) -> crate::config::editor::Handwriting {
    use crate::config::editor::Handwriting;
    access(|store| {
        let Some(provider) = store.active(Kind::Handwriting) else {
            return Ok(Handwriting::Off);
        };
        if provider.format == 1 {
            return Ok(legacy);
        }
        Ok(
            match provider
                .settings_values
                .get("mode")
                .and_then(|v| v.as_str())
            {
                Some("off") => Handwriting::Off,
                Some("auto") => Handwriting::Auto,
                _ => Handwriting::Prompt,
            },
        )
    })
    .unwrap_or(Handwriting::Off)
}

enum Verified {
    Package(voxnip_plugin_host::Launch),
    Legacy { cmd: Command, _file: File },
}
pub struct Launch {
    pub(super) accepts_text: bool,
    pub format: u32,
    kind: Kind,
    pub(super) id: String,
    release: Verified,
}
impl Deref for Launch {
    type Target = Command;
    fn deref(&self) -> &Command {
        match &self.release {
            Verified::Package(c) => c,
            Verified::Legacy { cmd: c, .. } => c,
        }
    }
}
impl DerefMut for Launch {
    fn deref_mut(&mut self) -> &mut Command {
        match &mut self.release {
            Verified::Package(c) => c,
            Verified::Legacy { cmd: c, .. } => c,
        }
    }
}
impl Launch {
    pub fn start(mut self) -> io::Result<Child> {
        self.spawn_pinned()
    }
    pub fn spawn_pinned(&mut self) -> io::Result<Child> {
        access(|store| {
            if !store.active(self.kind).is_some_and(|p| p.id == self.id) {
                return Err("changed".into());
            }
            let mut child = self.spawn().map_err(|e| e.to_string())?;
            let handle = child.as_handle().try_clone_to_owned().map_err(|e| {
                let _ = child.kill();
                e.to_string()
            })?;
            store.children.retain(|(_, _, h)| unsafe {
                WaitForSingleObject(h.as_raw_handle(), 0) == WAIT_TIMEOUT
            });
            store.children.push((self.id.clone(), self.kind, handle));
            Ok(child)
        })
        .map_err(io::Error::other)
    }
}
pub fn launch(kind: Kind) -> Result<Launch, String> {
    launch_with(kind, BTreeMap::new())
}
pub(crate) type Overrides = BTreeMap<String, serde_json::Value>;
fn launch_with(kind: Kind, overrides: Overrides) -> Result<Launch, String> {
    access(|s| {
        let row = s.active(kind).ok_or("unavailable")?;
        let release = if row.id == legacy::ID {
            let (mut cmd, file) = legacy::launch()?;
            cmd.env_remove("VOXNIP_PLUGIN_SETTINGS");
            Verified::Legacy { cmd, _file: file }
        } else {
            let mut cmd = s.catalog.launch_with(&row.capability, overrides)?;
            if row.capability == "recognition" {
                cmd.arg(kind.name());
            }
            Verified::Package(cmd)
        };
        Ok(Launch {
            accepts_text: row.inputs == ["selection-text/1"],
            format: row.format,
            kind,
            id: row.id.clone(),
            release,
        })
    })
}
