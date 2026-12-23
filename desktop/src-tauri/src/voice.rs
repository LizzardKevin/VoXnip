//! A recording owns one input session and one result channel. The native
//! recognizer can stay warm briefly between consecutive notes.
#[cfg(feature = "acceptance")]
mod fixture;
mod microphone;
mod pack;
mod preferences;
mod recognition;
mod session;
mod trial;
mod wav;

use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread,
    time::Duration,
};

pub use pack::{install, install_from, installed_dir};
pub use preferences::Preferences;
pub use session::uninstall;
pub use trial::TestSession;
pub use wav::transcribe_file;

pub const RATE: usize = 16_000;
pub const MAX_REPLAY_SAMPLES: usize = RATE * 295;

/// Recordings are only retained when the user chose to include original audio.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Dictation {
    pub text: String,
    pub audio: Option<Arc<[i16]>>,
}
pub type Reply = Result<Dictation, String>;

fn pcm(samples: &[f32]) -> impl Iterator<Item = i16> + '_ {
    samples
        .iter()
        .map(|v| (v.clamp(-1., 1.) * 32767.).round() as i16)
}
const MIN_PEAK: f32 = 0.0005;
const MIN_SAMPLES: usize = RATE / 10;
type Transcript = Result<String, String>;

#[tauri::command]
pub async fn voice_devices() -> Result<Vec<microphone::Device>, String> {
    tauri::async_runtime::spawn_blocking(microphone::devices)
        .await
        .map_err(|_| "failed")?
}

#[tauri::command]
pub async fn voice_test(
    session: tauri::State<'_, TestSession>,
    device: String,
    events: tauri::ipc::Channel<trial::Progress>,
) -> Result<(), String> {
    session.begin()?;
    let test = session.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || test.run(device, events)).await;
    session.end();
    result.map_err(|_| "failed")?
}

#[tauri::command]
pub fn voice_test_stop(session: tauri::State<'_, TestSession>) {
    session.stop();
}

#[tauri::command]
pub fn voice_test_cancel(session: tauri::State<'_, TestSession>) {
    session.cancel();
}

pub fn available() -> bool {
    installed_dir().is_some()
}

pub struct Recording {
    // Dropping the only sender without sending a finish command cancels capture.
    stop: Sender<()>,
    result: Receiver<Reply>,
    meter: Arc<AtomicU32>,
}

impl Recording {
    pub fn start(prefs: &Preferences, include_audio: bool) -> Result<Self, String> {
        if !prefs.validate() {
            return Err("failed".into());
        }
        let prefs = prefs.clone();
        let dir = installed_dir().ok_or("unavailable")?;
        #[cfg(feature = "acceptance")]
        if let Some(path) = std::env::var_os("VOXNIP_TEST_AUDIO") {
            return Self::spawn(
                include_audio,
                move || fixture::Source::open(path.as_ref()),
                move || session::Session::prepare(dir, prefs),
            );
        }
        let device = prefs.device.clone();
        Self::spawn(
            include_audio,
            move || microphone::open(&device),
            move || session::Session::prepare(dir, prefs),
        )
    }

    fn spawn<M: Input, D: Decoder>(
        include_audio: bool,
        open: impl FnOnce() -> Result<M, String> + Send + 'static,
        prepare: impl FnOnce() -> Result<D, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (stop, signal) = mpsc::channel();
        let (reply, result) = mpsc::channel();
        let meter = Arc::new(AtomicU32::new(0));
        let level = meter.clone();
        thread::Builder::new()
            .name("voice-note".into())
            .spawn(move || {
                let text = thread::scope(|scope| -> Reply {
                    let (detected, speech) = mpsc::channel();
                    let mic = thread::Builder::new()
                        .name("microphone".into())
                        .spawn_scoped(scope, move || capture(open, &signal, &level, detected))
                        .map_err(|_| "failed")?;
                    // Verify and load while the user speaks. Even if initialization
                    // takes time, the mic thread can stop immediately on release.
                    let engine = speech.recv().map(|()| prepare());
                    let audio = mic.join().map_err(|_| "failed")??;
                    let text = engine.map_err(|_| "silent")??.decode(&audio)?;
                    Ok(Dictation {
                        text,
                        audio: include_audio.then(|| pcm(&audio).collect()),
                    })
                });
                let _ = reply.send(text);
            })
            .map_err(|_| "failed")?;
        Ok(Self {
            stop,
            result,
            meter,
        })
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.meter.load(Ordering::Relaxed))
    }

    pub fn finish(self) -> Receiver<Reply> {
        let _ = self.stop.send(());
        self.result
    }
}

trait Decoder {
    fn decode(&self, samples: &[f32]) -> Transcript;
}

trait Input {
    fn start(&mut self) -> Result<(), String>;
    fn drain(&mut self, audio: &mut Vec<f32>) -> Result<(), String>;
    fn stop(&mut self) -> Result<(), String>;
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0_f32, |p, x| p.max(x.abs()))
}

fn capture<M: Input>(
    open: impl FnOnce() -> Result<M, String>,
    signal: &Receiver<()>,
    meter: &AtomicU32,
    detected: Sender<()>,
) -> Result<Vec<f32>, String> {
    let pending = || match signal.try_recv() {
        Ok(()) => Err("silent".to_owned()),
        Err(mpsc::TryRecvError::Disconnected) => Err("cancelled".to_owned()),
        Err(mpsc::TryRecvError::Empty) => Ok(()),
    };
    pending()?;
    let mut mic = open()?;
    // The user may already have released the mouse during device initialization.
    pending()?;
    mic.start()?;
    let mut samples = Vec::new();
    let mut notify = Some(detected);
    let mut loudest = 0_f32;
    loop {
        let finished = match signal.recv_timeout(Duration::from_millis(10)) {
            Ok(()) => {
                mic.stop()?;
                true
            }
            Err(RecvTimeoutError::Disconnected) => {
                mic.stop()?;
                return Err("cancelled".into());
            }
            Err(RecvTimeoutError::Timeout) => false,
        };
        let begin = samples.len();
        mic.drain(&mut samples)?;
        let peak = peak(&samples[begin..]);
        let level = f32::from_bits(meter.load(Ordering::Relaxed)) * 0.9;
        meter.store(level.max(peak.sqrt()).min(1.0).to_bits(), Ordering::Relaxed);
        loudest = loudest.max(peak);
        if samples.len() >= MIN_SAMPLES && loudest > MIN_PEAK {
            if let Some(tx) = notify.take() {
                let _ = tx.send(());
            }
        }
        if finished {
            return Ok(samples);
        }
    }
}

#[cfg(test)]
mod tests;
