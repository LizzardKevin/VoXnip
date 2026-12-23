//! Only explicitly listed, officially signed plugins enter the market.
use super::{access, component_file, Info, Preview};
use std::{
    fs,
    future::{poll_fn, Future},
    path::{Path, PathBuf},
    pin::pin,
    sync::Mutex,
    task::Poll,
};
use tauri::ipc::Channel;
use tokio::sync::watch;

const CATALOG: [(&str, &str); 5] = [
    (
        "qwen",
        concat!(
            "VoXnip-Agent-llama3-",
            env!("AGENT_VERSION"),
            "-windows-x64.vxplugin"
        ),
    ),
    (
        "recognition",
        concat!(
            "VoXnip-Recognition-",
            env!("CARGO_PKG_VERSION"),
            "-windows-x64.vxplugin"
        ),
    ),
    (
        "translate",
        concat!(
            "VoXnip-Translate-",
            env!("TRANSLATE_VERSION"),
            "-windows-x64.vxplugin"
        ),
    ),
    (
        "redact",
        concat!(
            "VoXnip-Redact-",
            env!("CARGO_PKG_VERSION"),
            "-windows-x64.vxplugin"
        ),
    ),
    (
        "stitch",
        concat!(
            "VoXnip-Stitch-",
            env!("CARGO_PKG_VERSION"),
            "-windows-x64.vxplugin"
        ),
    ),
];

#[tauri::command]
pub fn bundled_plugins() -> Vec<&'static str> {
    let Ok(exe) = std::env::current_exe() else {
        return vec![];
    };
    let dir = exe.with_file_name("plugins");
    CATALOG
        .iter()
        .filter_map(|&(id, file)| present(&dir.join(file)).ok()?.then_some(id))
        .collect()
}

fn matches_release(id: &str, info: &Info) -> bool {
    if id == "qwen" {
        return official_agent(info);
    }
    info.official
        && info.signed
        && !info.development
        && info.format == 2
        && info.key_id == "voxnip-release-1"
        && info.id == format!("org.voxnip.{id}")
        && info.capability == id
        && info.version
            == if id == "translate" {
                env!("TRANSLATE_VERSION")
            } else {
                env!("CARGO_PKG_VERSION")
            }
}
const LIMIT: u64 = 40 * 1024 * 1024;
const INVALID: &str = "agentInvalid";
const STORAGE: &str = "agentStorage";
const CANCELLED: &str = "cancelled";
static ACTIVE: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);

struct Fetch(watch::Receiver<bool>);

impl Fetch {
    fn start() -> Result<Self, String> {
        let mut active = ACTIVE.lock().map_err(|_| "occupied")?;
        if active.is_some() {
            return Err("busy".into());
        }
        let (sender, receiver) = watch::channel(false);
        *active = Some(sender);
        Ok(Self(receiver))
    }

    fn report(&self, events: &Channel<u8>, percent: u8) -> Result<(), String> {
        if *self.0.borrow() {
            return Err(CANCELLED.into());
        }
        events.send(percent).map_err(|_| CANCELLED.to_owned())
    }

    // Drop the entire request, including the staging file, even when no
    // response bytes have arrived yet.
    async fn interruptible<T>(
        &self,
        request: impl Future<Output = Result<T, &'static str>>,
    ) -> Result<T, String> {
        let mut signal = self.0.clone();
        let mut cancelled = pin!(signal.changed());
        let mut request = pin!(request);
        poll_fn(|cx| {
            if cancelled.as_mut().poll(cx).is_ready() {
                Poll::Ready(Err(CANCELLED))
            } else {
                request.as_mut().poll(cx)
            }
        })
        .await
        .map_err(|e| {
            match e {
                "unpublished" => "agentUnpublished",
                "rate_limited" => "agentRateLimited",
                "unwritable" => STORAGE,
                "invalid" => INVALID,
                CANCELLED => CANCELLED,
                _ => "agentNetwork",
            }
            .to_owned()
        })
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        if let Ok(mut task) = ACTIVE.lock() {
            task.take();
        }
    }
}

#[tauri::command]
pub fn cancel_plugin_fetch() {
    if let Ok(task) = ACTIVE.lock() {
        if let Some(sender) = task.as_ref() {
            let _ = sender.send(true);
        }
    }
}

fn official_agent(info: &Info) -> bool {
    info.official_agent() && info.version == env!("AGENT_VERSION")
}

fn present(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && component_file::plain(&m) && (1..=LIMIT).contains(&m.len()) => {
            Ok(true)
        }
        Ok(_) => Err(INVALID.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(STORAGE.into()),
    }
}

fn inspect(
    id: &str,
    path: PathBuf,
    task: &Fetch,
    events: &Channel<u8>,
    publish: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<Preview, String> {
    task.report(events, 95)?;
    access(|store| {
        // Keep the store lock across both checks. Even an unknown publisher
        // can create a pending import in the ordinary manual-import path.
        let result = store.inspect(Some(path), None);
        let pending = store.pending.take();
        let preview = result.map_err(|code| match code.as_str() {
            "versionConflict" | "occupied" => code,
            _ => INVALID.into(),
        })?;
        if !matches_release(id, &preview.info) {
            return Err(INVALID.into());
        }
        let mut pending = pending.ok_or(INVALID)?;
        task.report(events, 99)?;
        pending.file = publish()?;
        task.report(events, 100)?;
        store.pending = Some(pending);
        Ok(preview)
    })
}

#[tauri::command]
pub async fn fetch_official(
    id: String,
    local: bool,
    events: Channel<u8>,
) -> Result<Preview, String> {
    let asset = CATALOG.iter().find(|(key, _)| *key == id).ok_or(INVALID)?.1;
    let task = Fetch::start()?;
    task.report(&events, 0)?;
    let bundled = std::env::current_exe()
        .map_err(|_| STORAGE)?
        .with_file_name("plugins")
        .join(asset);
    if local {
        if !present(&bundled)? {
            return Err(STORAGE.into());
        }
        return inspect(&id, bundled.clone(), &task, &events, || Ok(bundled));
    }
    let root = component_file::root().ok_or(STORAGE)?;
    let downloads = root.join("downloads");
    for dir in [&root, &downloads] {
        fs::create_dir_all(dir).map_err(|_| STORAGE)?;
        let meta = dir.symlink_metadata().map_err(|_| STORAGE)?;
        if !meta.is_dir() || !component_file::plain(&meta) {
            return Err(STORAGE.into());
        }
    }
    let cache = downloads.join(asset);
    if present(&cache)? {
        return inspect(&id, cache.clone(), &task, &events, || Ok(cache));
    }
    let staged = task
        .interruptible(voxnip_updater::fetch_release_asset(
            asset,
            &downloads,
            LIMIT,
            |n| task.report(&events, n - n / 10).is_ok(),
        ))
        .await?;
    inspect(&id, staged.to_path_buf(), &task, &events, || {
        staged.persist_noclobber(&cache).map_err(|_| STORAGE)?;
        Ok(cache)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU8, Ordering};

    #[test]
    #[ignore = "requires isolated executable with signed sibling packages and an empty test profile"]
    fn market_installs_all_official_packages() {
        let profile = PathBuf::from(std::env::var_os("VOXNIP_MARKET_TEST").unwrap());
        assert_eq!(component_file::root().unwrap(), profile.join("VoXnip"));
        assert!(!profile.join("VoXnip").exists());
        assert_eq!(bundled_plugins().len(), CATALOG.len());
        tauri::async_runtime::block_on(async {
            for (id, _) in CATALOG {
                let preview = fetch_official(id.into(), true, Channel::new(|_| Ok(())))
                    .await
                    .unwrap();
                assert!(matches_release(id, &preview.info));
                assert!(!matches_release(
                    if id == "qwen" { "redact" } else { "qwen" },
                    &preview.info
                ));
                let rows = super::super::confirm_plugin(preview.digest).unwrap();
                assert!(rows.iter().any(|p| p.id == preview.info.id && p.active));
            }
        });
    }

    #[test]
    fn identity_requires_the_official_signed_agent() {
        let valid = serde_json::json!({
            "id":"org.voxnip.qwen", "version":env!("AGENT_VERSION"), "format":2, "capability":"compact", "protocol":"agent-text/3",
            "access":["annotation.text","selection.image"], "signed":true, "official":true, "development":false,
            "keyId":"voxnip-release-1", "name":{}, "publisher":"VoXnip", "fingerprint":"",
            "enabled":false, "active":false, "canRollback":false
        });
        assert!(official_agent(
            &serde_json::from_value(valid.clone()).unwrap()
        ));
        for (field, wrong) in [
            ("id", serde_json::json!("org.example.qwen")),
            ("version", serde_json::json!("0.0.1")),
            ("format", serde_json::json!(1)),
            ("protocol", serde_json::json!("compact-text/1")),
            ("protocol", serde_json::json!("agent-text/2")),
            ("capability", serde_json::json!("ocr")),
            ("access", serde_json::json!(["selection.image"])),
            ("access", serde_json::json!(["annotation.text"])),
            (
                "access",
                serde_json::json!(["selection.image", "annotation.text"]),
            ),
            ("signed", serde_json::json!(false)),
            ("official", serde_json::json!(false)),
            ("development", serde_json::json!(true)),
            ("keyId", serde_json::json!("voxnip-test-1")),
        ] {
            let mut altered = valid.clone();
            altered[field] = wrong;
            assert!(
                !official_agent(&serde_json::from_value(altered).unwrap()),
                "{field}"
            );
        }
    }

    #[test]
    fn pending_network_request_cancels_immediately_and_releases_slot() {
        static PROGRESS: AtomicU8 = AtomicU8::new(0);
        let events = Channel::new(|value| {
            if let tauri::ipc::InvokeResponseBody::Json(s) = value {
                PROGRESS.store(s.parse().unwrap(), Ordering::Relaxed);
            }
            Ok(())
        });
        let task = Fetch::start().unwrap();
        assert_eq!(Fetch::start().err().as_deref(), Some("busy"));
        task.report(&events, 51).unwrap();
        assert_eq!(PROGRESS.load(Ordering::Relaxed), 51);
        tauri::async_runtime::block_on(async {
            for (status, expected) in [
                ("unpublished", "agentUnpublished"),
                ("rate_limited", "agentRateLimited"),
                ("unavailable", "agentNetwork"),
                ("unwritable", STORAGE),
                ("invalid", INVALID),
            ] {
                assert_eq!(
                    task.interruptible(async { Err::<(), _>(status) })
                        .await
                        .unwrap_err(),
                    expected
                );
            }
            let request = async {
                cancel_plugin_fetch();
                std::future::pending::<Result<(), &'static str>>().await
            };
            let future = task.interruptible(request);
            let result = tokio::time::timeout(std::time::Duration::from_secs(1), future).await;
            assert_eq!(result.unwrap().unwrap_err(), CANCELLED);
        });
        assert_eq!(task.report(&events, 100).unwrap_err(), CANCELLED);
        assert_eq!(PROGRESS.load(Ordering::Relaxed), 51);
        drop(task);
        assert!(Fetch::start().is_ok());
    }
}
