//! Settings microphone check. There is no recognizer and no audio file.
use super::{microphone, Input, Preferences, MIN_PEAK, MIN_SAMPLES, RATE};
use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const IDLE: u8 = 0;
const RECORD: u8 = 1;
const STOP: u8 = 2;
const CANCEL: u8 = 3;
const LIMIT: Duration = Duration::from_secs(12);

#[derive(serde::Serialize)]
pub struct Progress {
    phase: &'static str,
    level: f32,
}

#[derive(Default, Clone)]
pub struct TestSession(Arc<AtomicU8>);

impl TestSession {
    pub(super) fn begin(&self) -> Result<(), String> {
        self.0
            .compare_exchange(IDLE, RECORD, Ordering::Relaxed, Ordering::Relaxed)
            .map(|_| ())
            .map_err(|_| "busy".into())
    }
    pub(super) fn stop(&self) {
        let _ = self
            .0
            .compare_exchange(RECORD, STOP, Ordering::Relaxed, Ordering::Relaxed);
    }
    pub fn cancel(&self) {
        let _ = self
            .0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |state| {
                (state != IDLE).then_some(CANCEL)
            });
    }
    pub(super) fn end(&self) {
        self.0.store(IDLE, Ordering::Relaxed);
    }
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed) == CANCEL
    }

    pub(super) fn run(
        &self,
        device: String,
        events: tauri::ipc::Channel<Progress>,
    ) -> Result<(), String> {
        let prefs = Preferences {
            device,
            ..Default::default()
        };
        if !prefs.validate() {
            return Err("microphone".into());
        }
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let send = |event| events.send(event).map_err(|_| "cancelled".to_string());
        #[cfg(feature = "acceptance")]
        if let Some(path) = std::env::var_os("VOXNIP_TEST_AUDIO") {
            return self.check(
                super::fixture::Source::open(path.as_ref())?,
                send,
                LIMIT,
                |samples| microphone::play(samples, || self.cancelled()),
            );
        }
        self.check(microphone::open(&prefs.device)?, send, LIMIT, |samples| {
            microphone::play(samples, || self.cancelled())
        })
    }

    fn check(
        &self,
        mut input: impl Input,
        send: impl Fn(Progress) -> Result<(), String>,
        limit: Duration,
        play: impl FnOnce(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.cancelled() {
            return Err("cancelled".into());
        }
        if self.0.load(Ordering::Relaxed) != RECORD {
            return Err("silent".into());
        }
        input.start()?;
        let start = Instant::now();
        let mut audio = Vec::new();
        let mut peak = 0_f32;
        let mut level = 0_f32;
        let result = loop {
            let state = self.0.load(Ordering::Relaxed);
            if state == CANCEL {
                break Err("cancelled".to_string());
            }
            if state == STOP || start.elapsed() >= limit {
                break Ok(());
            }
            let before = audio.len();
            if let Err(error) = input.drain(&mut audio) {
                break Err(error);
            }
            let amplitude = super::peak(&audio[before..]);
            peak = peak.max(amplitude);
            level = (level * 0.72).max(amplitude.sqrt()).min(1.);
            if let Err(error) = send(Progress {
                phase: "recording",
                level,
            }) {
                break Err(error);
            }
            thread::sleep(Duration::from_millis(40));
        };
        let stopped = input.stop();
        result?;
        stopped?;
        let before = audio.len();
        input.drain(&mut audio)?;
        peak = peak.max(super::peak(&audio[before..]));
        drop(input);
        if self.cancelled() {
            return Err("cancelled".into());
        }
        audio.truncate(RATE * LIMIT.as_secs() as usize);
        if audio.len() < MIN_SAMPLES || peak <= MIN_PEAK {
            return Err("silent".into());
        }
        send(Progress {
            phase: "playing",
            level: 0.,
        })?;
        if self.cancelled() {
            return Err("cancelled".into());
        }
        play(&audio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Fake<'a>(&'a Cell<bool>, f32);
    impl Input for Fake<'_> {
        fn start(&mut self) -> Result<(), String> {
            self.0.set(true);
            Ok(())
        }
        fn drain(&mut self, samples: &mut Vec<f32>) -> Result<(), String> {
            if samples.is_empty() {
                samples.resize(MIN_SAMPLES, self.1);
            }
            Ok(())
        }
        fn stop(&mut self) -> Result<(), String> {
            self.0.set(false);
            Ok(())
        }
    }

    #[test]
    fn stop_replays_only_after_capture_has_ended_and_timeout_also_plays() {
        for auto in [false, true] {
            let session = TestSession::default();
            session.begin().unwrap();
            assert_eq!(session.begin().unwrap_err(), "busy");
            let active = Cell::new(false);
            let played = Cell::new(false);
            let progress = |event: Progress| {
                if event.phase == "recording" {
                    assert!(active.get());
                    assert_eq!(event.level, 0.5);
                    if !auto {
                        session.stop();
                    }
                } else {
                    assert!(!active.get());
                }
                Ok(())
            };
            session
                .check(
                    Fake(&active, 0.25),
                    progress,
                    if auto {
                        Duration::from_millis(20)
                    } else {
                        LIMIT
                    },
                    |audio| {
                        assert!(!active.get());
                        assert_eq!(audio.len(), MIN_SAMPLES);
                        played.set(true);
                        Ok(())
                    },
                )
                .unwrap();
            assert!(played.get());
            session.end();
            session.begin().unwrap();
        }
    }

    #[test]
    fn cancel_or_silence_never_replays() {
        let session = TestSession::default();
        for cancel in [true, false] {
            let active = Cell::new(false);
            session.begin().unwrap();
            let result = session.check(
                Fake(&active, if cancel { 1. } else { 0. }),
                |_| {
                    session.stop();
                    if cancel {
                        session.cancel();
                        session.stop();
                    }
                    Ok(())
                },
                LIMIT,
                |_| panic!("trial must not play"),
            );
            assert_eq!(
                result.unwrap_err(),
                if cancel { "cancelled" } else { "silent" }
            );
            assert!(!active.get());
            session.end();
        }
    }
}
