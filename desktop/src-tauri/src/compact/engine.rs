//! One idle session per app. Inference state belongs to the child. The
//! signed release stays open until Windows has terminated its process tree.
use super::model;
use crate::plugins::{self, Kind};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::{Child, ChildStdout, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

static IDLE: Mutex<Option<Session>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
const WARM: Duration = Duration::from_secs(180);
const LIMIT: u64 = 128 * 1024;

struct Session {
    process: Child,
    output: BufReader<ChildStdout>,
    vision: bool,
    tree: Option<OwnedHandle>,
    _release: plugins::Launch,
}
impl Drop for Session {
    fn drop(&mut self) {
        drop(self.tree.take());
        let _ = self.process.wait();
    }
}

fn job() -> Result<OwnedHandle, String> {
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return Err("failed".into());
        }
        let h = OwnedHandle::from_raw_handle(h);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            h.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
        {
            return Err("failed".into());
        }
        Ok(h)
    }
}

impl Session {
    fn start(vision: bool, cpu: bool) -> Result<Self, String> {
        model::check()?;
        let (path, projector) = model::paths()?;
        let mut cmd = plugins::launch(Kind::Compact)?;
        if cmd.id != super::AGENT || plugins::agent().is_none() {
            return Err("unavailable".into());
        }
        cmd.arg("--session")
            .env("VOXNIP_AGENT_MODEL", path)
            .env_remove("VOXNIP_AGENT_VISION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if vision {
            cmd.env("VOXNIP_AGENT_VISION", projector);
        }
        if cpu || (cfg!(feature = "acceptance") && std::env::var_os("VOXNIP_TEST_CPU").is_some()) {
            cmd.arg("--cpu");
        }
        let tree = job()?;
        let mut process = cmd.spawn_pinned().map_err(|_| "runtime")?;
        // The plugin waits for its first input before launching llama.cpp.
        if unsafe { AssignProcessToJobObject(tree.as_raw_handle(), process.as_raw_handle()) } == 0 {
            let _ = process.kill();
            let _ = process.wait();
            return Err("failed".into());
        }
        let output = BufReader::new(process.stdout.take().ok_or("failed")?);
        Ok(Self {
            process,
            output,
            vision,
            tree: Some(tree),
            _release: cmd,
        })
    }

    fn send(&mut self, request: Value, cancel: &AtomicBool, version: u64) -> Result<Value, String> {
        let input = self.process.stdin.as_mut().ok_or("failed")?;
        let reader = &mut self.output;
        let tree = &mut self.tree;
        let (tx, rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let mut call = || -> Option<Value> {
                    serde_json::to_writer(&mut *input, &request).ok()?;
                    input.write_all(b"\n").ok()?;
                    input.flush().ok()?;
                    let mut bytes = Vec::new();
                    reader.take(LIMIT + 1).read_until(b'\n', &mut bytes).ok()?;
                    if bytes.len() as u64 > LIMIT || !bytes.ends_with(b"\n") {
                        return None;
                    }
                    serde_json::from_slice(&bytes).ok()
                };
                let _ = tx.send(call());
            });
            let start = Instant::now();
            loop {
                if start.elapsed() > Duration::from_secs(240) {
                    drop(tree.take());
                    return Err("timeout".into());
                }
                if cancel.load(Ordering::Acquire) || GENERATION.load(Ordering::Acquire) != version {
                    drop(tree.take());
                    return Err("cancelled".into());
                }
                match rx.recv_timeout(Duration::from_millis(35)) {
                    Ok(Some(result)) => return Ok(result),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => return Err("runtime".into()),
                }
            }
        })
    }
}

pub fn reset() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut idle) = IDLE.lock() {
        idle.take();
    }
}

pub fn run(request: Value, vision: bool, cancel: &AtomicBool) -> Result<Value, String> {
    if !super::permitted() {
        return Err("runtimeTerms".into());
    }
    let prefs = plugins::agent().ok_or("unavailable")?;
    let version = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let old = IDLE.lock().map_err(|_| "failed")?.take();
    let mut session = match old.filter(|s| s.vision == vision) {
        Some(mut s) => {
            if s.process.try_wait().ok() == Some(None) {
                s
            } else {
                drop(s);
                Session::start(vision, prefs.cpu_only)?
            }
        }
        None => Session::start(vision, prefs.cpu_only)?,
    };
    if version != GENERATION.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    let answer = session.send(request, cancel, version)?;
    let error = answer.get("error").and_then(Value::as_str);
    if prefs.keep_warm && matches!(error, None | Some("unchanged" | "invalid")) {
        let mut slot = IDLE.lock().map_err(|_| "failed")?;
        if GENERATION.load(Ordering::Acquire) == version {
            *slot = Some(session);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(WARM).await;
                if let Ok(mut idle) = IDLE.lock() {
                    if GENERATION.load(Ordering::Acquire) == version {
                        idle.take();
                    }
                }
            });
        }
    }
    if let Some(code) = error {
        return Err(match code {
            "unchanged" => "unchanged",
            "missing" | "invalid" | "disabled" | "runtime" | "connection" | "timeout"
            | "inference" | "startup" => code,
            _ => "failed",
        }
        .into());
    }
    Ok(answer)
}
