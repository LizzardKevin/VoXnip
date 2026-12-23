//! One request per process. File handles stay pinned through spawn. The timeout
//! includes writing stdin, the bounded reply and the process exiting.
use super::Launch;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub fn exchange(
    mut cmd: Launch,
    input: Option<&[u8]>,
    max: usize,
    timeout: Option<Duration>,
    cancel: Option<&AtomicBool>,
    progress: Option<&tauri::ipc::Channel<u8>>,
) -> Result<Vec<u8>, String> {
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut child = cmd.start().map_err(|_| "failed")?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let start = Instant::now();
    thread::scope(|scope| {
        let read = thread::Builder::new().spawn_scoped(scope, move || {
            if let Some(bytes) = input {
                stdin?.write_all(bytes).ok()?;
            }
            if let Some(events) = progress {
                let mut lines = BufReader::new(stdout?.take(max as u64 + 1));
                let mut reply = Vec::new();
                while lines.read_until(b'\n', &mut reply).ok()? > 0 {
                    let value: serde_json::Value = serde_json::from_slice(&reply).ok()?;
                    if let Some(n) = value.get("progress").and_then(|n| n.as_u64()) {
                        if n > 100 {
                            return None;
                        }
                        let _ = events.send(n as u8);
                        reply.clear();
                    } else {
                        return Some(reply);
                    }
                }
                None
            } else {
                read_limited(stdout?, max)
            }
        });
        let Ok(read) = read else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("failed".into());
        };
        let completed = if timeout.is_some() {
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status.success(),
                    Err(_) => break false,
                    Ok(None) => {}
                }
                if timeout.is_some_and(|limit| start.elapsed() >= limit)
                    || cancel.is_some_and(|c| c.load(Ordering::Acquire))
                {
                    break false;
                }
                thread::sleep(Duration::from_millis(15));
            }
        } else {
            child.wait().is_ok_and(|status| status.success())
        };
        if !completed {
            let _ = child.kill();
            let _ = child.wait();
            return Err("failed".into());
        }
        read.join().ok().flatten().ok_or_else(|| "failed".into())
    })
}

fn read_limited(pipe: impl Read, max: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.take(max as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= max).then_some(bytes)
}

#[test]
fn bounded_reads_reject_even_one_extra_byte() {
    assert_eq!(read_limited(&b"abc"[..], 3).unwrap(), b"abc");
    assert!(read_limited(&b"abcd"[..], 3).is_none());
}
