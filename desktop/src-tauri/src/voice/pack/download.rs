//! Invoked only by the explicit install action. Neither binary nor command-line
//! options come from the import folder, the network, or the process search path.
use super::{cancelled, check};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::Seek,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE,
    System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW},
};

struct Archive {
    url: &'static str,
    size: u64,
    sha256: &'static str,
    prefix: &'static str,
    names: &'static [&'static str],
}

const MODEL: Archive = Archive {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
    size: 163_002_883,
    sha256: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
    prefix: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/",
    names: &["model.int8.onnx", "tokens.txt", "LICENSE"],
};

const RUNTIME: Archive = Archive {
    url: "https://files.pythonhosted.org/packages/17/1c/c257f40d17c228c627961f7d65fbb2aa4397c7393cb6779b99eeb32f9947/sherpa_onnx_core-2.0.4-py3-none-win_amd64.whl",
    size: 18_346_926,
    sha256: "c4ae7a06bedc35b52f1278c2dbddd5d33758ae0573a11357bcf87577c8502574",
    prefix: "sherpa_onnx/lib/",
    names: &["onnxruntime.dll", "sherpa-onnx-c-api.dll"],
};

fn run(cmd: &mut Command, cancel: &AtomicBool) -> Result<(), String> {
    cancelled(cancel)?;
    let mut child = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "failed")?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("failed".into()),
            Ok(None) if cancelled(cancel).is_ok() => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                cancelled(cancel)?;
                return Err("failed".into());
            }
        }
    }
}

pub(super) fn fetch(stage: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let mut path = [0; 260];
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if n == 0 || n >= path.len() {
        return Err("failed".into());
    }
    let system = PathBuf::from(OsString::from_wide(&path[..n]));
    for package in [RUNTIME, MODEL] {
        // Use the same exclusive handle for download, hashing and extraction;
        // the archive disappears on close, even on failure or cancellation.
        let mut archive = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(stage.join("download.tmp"))
            .map_err(|_| "failed")?;
        run(
            Command::new(system.join("curl.exe"))
                .current_dir(&system)
                .args([
                    "-q",
                    "--fail",
                    "--silent",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--connect-timeout",
                    "20",
                    "--max-time",
                    "1200",
                    "--max-filesize",
                    &package.size.to_string(),
                    package.url,
                ])
                .stdin(Stdio::null())
                .stdout(archive.try_clone().map_err(|_| "failed")?),
            cancel,
        )?;
        archive.rewind().map_err(|_| "failed")?;
        check(&mut archive, package.size, package.sha256).map_err(|_| "failed")?;
        run(
            Command::new(system.join("tar.exe"))
                .current_dir(stage)
                .env_remove("TAR_OPTIONS")
                .args([
                    "-xkf",
                    "-",
                    "--strip-components",
                    &package.prefix.matches('/').count().to_string(),
                ])
                .args(
                    package
                        .names
                        .iter()
                        .map(|name| format!("{}{name}", package.prefix)),
                )
                .stdin(archive)
                .stdout(Stdio::null()),
            cancel,
        )?;
    }
    Ok(())
}
