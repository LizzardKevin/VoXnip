//! Optional capabilities. Only the user's settings window may change packages.
//! The capture window takes a read-only snapshot of availability per session.
use crate::voice;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::State;

#[derive(Default)]
pub struct Installer(Mutex<Option<Arc<AtomicBool>>>);

#[derive(Serialize)]
pub struct Components {
    voice: bool,
    busy: bool,
}

#[tauri::command]
pub async fn components(installer: State<'_, Installer>) -> Result<Components, String> {
    let busy = installer.0.lock().unwrap().is_some();
    Ok(Components {
        voice: voice::installed_dir().is_some(),
        busy,
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Install,
    Import,
    Uninstall,
    Cancel,
}

#[tauri::command]
pub async fn change_voice(
    installer: State<'_, Installer>,
    op: Operation,
    folder: Option<String>,
) -> Result<(), String> {
    let cancel = {
        let mut task = installer.0.lock().unwrap();
        if matches!(op, Operation::Cancel) {
            if let Some(token) = task.as_ref() {
                token.store(true, Ordering::Release)
            }
            return Ok(());
        }
        if task.is_some() {
            return Err("busy".into());
        }
        let token = Arc::new(AtomicBool::new(false));
        *task = Some(token.clone());
        token
    };
    let result = tauri::async_runtime::spawn_blocking(move || match op {
        Operation::Install => voice::install(&cancel),
        Operation::Import => {
            let path = Path::new(folder.as_deref().ok_or("failed")?);
            if !path.is_absolute() {
                return Err("failed".into());
            }
            voice::install_from(path)
        }
        Operation::Uninstall => voice::uninstall(),
        Operation::Cancel => unreachable!(),
    })
    .await;
    installer.0.lock().unwrap().take();
    result.map_err(|_| "failed".to_owned())?
}
