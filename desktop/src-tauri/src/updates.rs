//! Stable release updates are opt-in. A background check never opens UI.
use std::time::Duration;
use tokio::sync::watch;
use voxnip_updater::{pending_version, Status};

const PERIOD: Duration = Duration::from_secs(24 * 60 * 60);

#[tauri::command]
pub async fn check_updates() -> Result<Status, String> {
    voxnip_updater::check(
        env!("CARGO_PKG_VERSION"),
        crate::PORTABLE,
        crate::plugins::PUBLIC_KEY.trim(),
    )
    .await
}

pub struct Schedule(watch::Sender<bool>);
impl Schedule {
    pub fn start(enabled: bool) -> Self {
        let (tx, mut rx) = watch::channel(enabled);
        tauri::async_runtime::spawn(async move {
            loop {
                let enabled = *rx.borrow_and_update();
                if !enabled {
                    if rx.changed().await.is_err() {
                        break;
                    }
                    continue;
                }
                let _ = check_updates().await;
                if pending_version().is_some() {
                    break;
                }
                if let Ok(Err(_)) = tokio::time::timeout(PERIOD, rx.changed()).await {
                    break;
                }
            }
        });
        Self(tx)
    }
    pub fn set(&self, enabled: bool) {
        self.0.send_if_modified(|old| {
            let changed = *old != enabled;
            *old = enabled;
            changed
        });
    }
}
