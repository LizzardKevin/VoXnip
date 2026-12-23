//! Only the coordinates of a run of ordinary pen strokes are sent.
use crate::plugins::{self, Kind};
use serde::Deserialize;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::Stdio,
    sync::mpsc::{self, Receiver, SyncSender},
};

#[derive(Deserialize)]
pub struct Reading {
    pub candidates: Vec<String>,
    pub confident: bool,
}

pub type Strokes = Vec<Vec<(i32, i32)>>;
type Request = (Strokes, mpsc::Sender<Option<Reading>>);

/// The worker and its pipes live only as long as the current capture. Each
/// request gets its own reply channel, so a cancelled job cannot target a
/// later word or a new document.
#[derive(Default)]
pub struct Worker(Option<SyncSender<Request>>);

impl Worker {
    pub fn cancel(&mut self) {
        if self.0.take().is_some() {
            plugins::stop(Kind::Handwriting)
        }
    }
    pub fn submit(&mut self, strokes: Strokes) -> Option<Receiver<Option<Reading>>> {
        if self.0.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("handwriting".into())
                .spawn(move || {
                    let _ = serve(rx);
                })
                .ok()?;
            self.0 = Some(tx);
        }
        let (tx, rx) = mpsc::channel();
        self.0.as_ref()?.try_send((strokes, tx)).ok()?;
        Some(rx)
    }
}

fn serve(requests: Receiver<Request>) -> io::Result<()> {
    let mut cmd = plugins::launch(Kind::Handwriting).map_err(io::Error::other)?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.start()?;
    let result = (|| {
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        for (points, reply) in requests {
            serde_json::to_writer(&mut input, &points)?;
            input.write_all(b"\n")?;
            input.flush()?;
            let mut line = String::new();
            output.by_ref().take(64 * 1024).read_line(&mut line)?;
            if !line.ends_with('\n') {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut reading: Option<Reading> = serde_json::from_str(&line)?;
            if let Some(item) = &mut reading {
                item.candidates.truncate(5);
                if item.candidates.iter().any(|s| {
                    s.trim().is_empty()
                        || s.chars().any(char::is_control)
                        || s.chars().count() > 512
                }) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            let _ = reply.send(reading);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}
