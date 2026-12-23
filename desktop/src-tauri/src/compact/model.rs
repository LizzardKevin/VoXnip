//! Signed host policy pins both weight files. Resuming a partial file never
//! skips the full digest check. Verified read handles stay open during use.
use crate::component_file;
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::ipc::Channel;
use tokio::sync::watch;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, FILE_FLAG_OPEN_REPARSE_POINT};

const BASE:&str="https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523";
struct Asset {
    name: &'static str,
    size: u64,
    hash: &'static str,
}
const TEXT: Asset = Asset {
    name: "Qwen3.5-4B-Q4_K_M.gguf",
    size: 2740937888,
    hash: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
};
const VISION: Asset = Asset {
    name: "mmproj-F16.gguf",
    size: 672423616,
    hash: "cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864",
};
const TOTAL: u64 = TEXT.size + VISION.size;
const STORAGE: &str = "storage";
const NETWORK: &str = "network";
type Result<T> = std::result::Result<T, &'static str>;
static VERIFIED: Mutex<Option<(File, File)>> = Mutex::new(None);
static TRANSFER: Mutex<Option<watch::Sender<bool>>> = Mutex::new(None);
pub fn directory() -> Result<PathBuf> {
    let root = component_file::root().ok_or(STORAGE)?;
    let dir = root.join("models").join("Qwen3.5-4B");
    for path in [&root, dir.parent().unwrap(), &dir] {
        if path.exists()
            && !path
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && component_file::plain(&m))
        {
            return Err(STORAGE);
        }
    }
    Ok(dir)
}
pub fn paths() -> Result<(PathBuf, PathBuf)> {
    let dir = directory()?;
    Ok((dir.join(TEXT.name), dir.join(VISION.name)))
}
fn available(dir: &Path) -> u64 {
    let Some(existing) = dir.ancestors().find(|p| p.is_dir()) else {
        return 0;
    };
    let path: Vec<u16> = existing.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
    free
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub bytes: u64,
    pub total: u64,
    pub free: u64,
    pub speed: u64,
    pub checking: bool,
    pub directory: String,
}
impl Progress {
    fn new(dir: &Path, bytes: u64, speed: u64, checking: bool) -> Self {
        Self {
            bytes,
            total: TOTAL,
            free: available(dir),
            speed,
            checking,
            directory: dir.display().to_string(),
        }
    }
}

fn verify(path: &Path, asset: &Asset) -> Result<File> {
    component_file::open(path, asset.size, &[asset.hash], false).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => "missing",
        io::ErrorKind::InvalidData => "corrupt",
        _ => STORAGE,
    })
}
pub fn check() -> Result<()> {
    let mut guard = VERIFIED.lock().map_err(|_| STORAGE)?;
    if guard.is_none() {
        let (a, b) = paths()?;
        *guard = Some((verify(&a, &TEXT)?, verify(&b, &VISION)?));
    }
    Ok(())
}
pub fn ready() -> bool {
    VERIFIED.lock().is_ok_and(|cache| cache.is_some())
}
pub fn cancel() {
    if let Ok(slot) = TRANSFER.lock() {
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(true);
        }
    }
}
pub fn release() {
    cancel();
    if let Ok(mut guard) = VERIFIED.lock() {
        guard.take();
    }
}
fn partial(path: &Path) -> PathBuf {
    path.with_extension("gguf.part")
}
fn size(path: &Path) -> Result<u64> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && component_file::plain(&m) => Ok(m.len()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        _ => Err(STORAGE),
    }
}
fn present(dir: &Path) -> Result<u64> {
    let mut total = 0;
    for asset in [&TEXT, &VISION] {
        let path = dir.join(asset.name);
        total += if size(&path)? == asset.size {
            asset.size
        } else {
            size(&partial(&path))?.min(asset.size)
        };
    }
    Ok(total)
}
// Before consent only inspect metadata. Partial downloads do not count.
// The full digest check and inference still require an accepted receipt.
pub(super) fn local_files() -> bool {
    directory().is_ok_and(|dir| complete_files(&dir, [&TEXT, &VISION]))
}
fn complete_files(dir: &Path, assets: [&Asset; 2]) -> bool {
    assets
        .into_iter()
        .all(|asset| size(&dir.join(asset.name)) == Ok(asset.size))
}
pub async fn status(events: &Channel<Progress>) -> Result<()> {
    let dir = directory()?;
    let bytes = present(&dir)?;
    let _ = events.send(Progress::new(&dir, bytes, 0, bytes == TOTAL && !ready()));
    tauri::async_runtime::spawn_blocking(check)
        .await
        .map_err(|_| STORAGE)?
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let u = attempt.url();
            let host = u.host_str().unwrap_or_default();
            if attempt.previous().len() < 6
                && u.scheme() == "https"
                && (host == "huggingface.co"
                    || host.ends_with(".huggingface.co")
                    || host.ends_with(".hf.co"))
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| NETWORK)
}

async fn fetch(
    client: &reqwest::Client,
    asset: &'static Asset,
    dir: &Path,
    base: u64,
    events: &Channel<Progress>,
) -> Result<()> {
    let path = dir.join(asset.name);
    if path.exists() {
        let candidate = path.clone();
        match tauri::async_runtime::spawn_blocking(move || verify(&candidate, asset))
            .await
            .map_err(|_| STORAGE)?
        {
            Ok(_) => return Ok(()),
            Err("corrupt") => quarantine(&path)?,
            Err(e) => return Err(e),
        }
    }
    let part = partial(&path);
    let mut offset = size(&part)?;
    if offset > asset.size {
        quarantine(&part)?;
        offset = 0;
    }
    if offset < asset.size {
        let mut req = client.get(format!("{BASE}/{}?download=true", asset.name));
        if offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let mut res = req.send().await.map_err(|_| NETWORK)?;
        match res.status() {
            reqwest::StatusCode::PARTIAL_CONTENT => {
                let expected = format!("bytes {offset}-{}/{}", asset.size - 1, asset.size);
                if res
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    != Some(&expected)
                {
                    return Err(NETWORK);
                }
            }
            reqwest::StatusCode::OK => {
                if offset != 0 {
                    quarantine(&part)?;
                    offset = 0;
                }
            }
            _ => return Err(NETWORK),
        }
        if res
            .content_length()
            .is_some_and(|n| n != asset.size - offset)
        {
            return Err(NETWORK);
        }
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&part)
            .map_err(|_| STORAGE)?;
        let meta = file.metadata().map_err(|_| STORAGE)?;
        if meta.len() != offset || !component_file::plain(&meta) {
            return Err(STORAGE);
        }
        let mut written = offset;
        let start = Instant::now();
        let mut last = start;
        while let Some(chunk) = res.chunk().await.map_err(|_| NETWORK)? {
            written += chunk.len() as u64;
            if written > asset.size {
                return Err(NETWORK);
            }
            file.write_all(&chunk).map_err(|_| STORAGE)?;
            if last.elapsed() >= Duration::from_millis(220) {
                let rate = ((written - offset) as f64 / start.elapsed().as_secs_f64()) as u64;
                let _ = events.send(Progress::new(dir, base + written, rate, false));
                last = Instant::now();
            }
        }
        if written != asset.size {
            return Err(NETWORK);
        }
        file.sync_all().map_err(|_| STORAGE)?;
    }
    let _ = events.send(Progress::new(dir, base + asset.size, 0, true));
    let candidate = part.clone();
    let result = tauri::async_runtime::spawn_blocking(move || verify(&candidate, asset))
        .await
        .map_err(|_| STORAGE)?;
    match result {
        Ok(file) => drop(file),
        Err("corrupt") => {
            quarantine(&part)?;
            return Err("corrupt");
        }
        Err(e) => return Err(e),
    }
    if path.exists() {
        return Err(STORAGE);
    }
    fs::rename(part, path).map_err(|_| STORAGE)
}

fn quarantine(path: &Path) -> Result<()> {
    let rejected = path.with_extension(format!(
        "rejected-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::rename(path, rejected).map_err(|_| STORAGE)
}

#[test]
fn first_use_only_counts_complete_local_model_files() {
    let dir = std::env::temp_dir().join(format!(
        "voxnip-model-status-{}-{}",
        std::process::id(),
        crate::output::file_stem()
    ));
    let text = Asset {
        name: TEXT.name,
        size: 4,
        hash: "",
    };
    let vision = Asset {
        name: VISION.name,
        size: 3,
        hash: "",
    };
    let present = || complete_files(&dir, [&text, &vision]);
    assert!(!present());
    assert!(!dir.exists());
    fs::create_dir(&dir).unwrap();
    let adapter = dir.join(vision.name);
    fs::write(dir.join(text.name), b"text").unwrap();
    fs::write(partial(&adapter), b"img").unwrap();
    assert!(!present());
    fs::write(&adapter, b"i").unwrap();
    assert!(!present());
    fs::write(&adapter, b"img").unwrap();
    assert!(present());
    assert_eq!(fs::read(&adapter).unwrap(), b"img");
    fs::remove_dir_all(dir).unwrap();
}

struct Transfer;
impl Drop for Transfer {
    fn drop(&mut self) {
        if let Ok(mut slot) = TRANSFER.lock() {
            slot.take();
        }
    }
}
pub async fn download(events: &Channel<Progress>) -> Result<()> {
    let (tx, mut rx) = watch::channel(false);
    {
        let mut slot = TRANSFER.lock().map_err(|_| STORAGE)?;
        if slot.is_some() {
            return Err("busy");
        }
        *slot = Some(tx);
    }
    let _transfer = Transfer;
    let dir = directory()?;
    fs::create_dir_all(&dir).map_err(|_| STORAGE)?;
    let bytes = present(&dir)?;
    let free = available(&dir);
    if free < TOTAL - bytes {
        return Err("noSpace");
    }
    let _ = events.send(Progress::new(&dir, bytes, 0, false));
    let client = client()?;
    tokio::select! {
        _=rx.changed()=> Err("cancelled"),
        result=async{
            fetch(&client,&TEXT,&dir,0,events).await?;
            fetch(&client,&VISION,&dir,TEXT.size,events).await?;
            status(events).await
        }=>result
    }
}
