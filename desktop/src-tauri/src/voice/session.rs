//! One owner for the native handles. Only the verified model is reused.
//! Each utterance gets fresh streams, dictionary snapshot and reply channel.
use super::{pack, recognition::Engine, Decoder, Preferences, Transcript};
use std::{
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        LazyLock,
    },
    thread,
    time::Duration,
};

const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, PartialEq)]
struct Model {
    folder: PathBuf,
    language: String,
}

enum Request {
    Run(Model, Option<Vec<f32>>, Sender<Transcript>),
    Uninstall(Sender<Result<(), String>>),
}

static WORKER: LazyLock<Result<Sender<Request>, String>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("voice-model".into())
        .spawn(move || {
            serve(rx, IDLE, |model| {
                Engine::load(&model.folder, &model.language)
            })
        })
        .map_err(|_| "failed")?;
    Ok(tx)
});

fn serve<D: Decoder>(
    rx: Receiver<Request>,
    idle: Duration,
    load: impl Fn(&Model) -> Result<D, String>,
) {
    let mut cache: Option<(Model, D)> = None;
    loop {
        let request = if cache.is_some() {
            match rx.recv_timeout(idle) {
                Ok(req) => req,
                Err(RecvTimeoutError::Timeout) => {
                    cache = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            let Ok(req) = rx.recv() else { break };
            req
        };
        match request {
            Request::Run(model, audio, result) => {
                if cache.as_ref().is_none_or(|(key, _)| *key != model) {
                    // Close DLLs and deny-write file handles before changing model.
                    drop(cache.take());
                    match load(&model) {
                        Ok(engine) => cache = Some((model, engine)),
                        Err(e) => {
                            let _ = result.send(Err(e));
                            continue;
                        }
                    }
                }
                let engine = &cache.as_ref().unwrap().1;
                let text = match audio {
                    Some(samples) => engine.decode(&samples),
                    None => Ok(String::new()),
                };
                let _ = result.send(text);
            }
            Request::Uninstall(reply) => {
                cache = None;
                let _ = reply.send(pack::uninstall());
            }
        }
    }
}

fn request<T>(make: impl FnOnce(Sender<Result<T, String>>) -> Request) -> Result<T, String> {
    let (send, recv) = mpsc::channel();
    WORKER
        .as_ref()
        .map_err(Clone::clone)?
        .send(make(send))
        .map_err(|_| "failed")?;
    recv.recv().map_err(|_| "failed")?
}

pub fn uninstall() -> Result<(), String> {
    request(Request::Uninstall)
}

pub(super) struct Session {
    model: Model,
    prefs: Preferences,
}

impl Session {
    pub(super) fn prepare(folder: PathBuf, prefs: Preferences) -> Result<Self, String> {
        let model = Model {
            folder,
            language: prefs.language.clone(),
        };
        request(|reply| Request::Run(model.clone(), None, reply))?;
        Ok(Self { model, prefs })
    }
}

impl Decoder for Session {
    fn decode(&self, samples: &[f32]) -> Transcript {
        let text =
            request(|reply| Request::Run(self.model.clone(), Some(samples.to_vec()), reply))?;
        Ok(self.prefs.normalize(&text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ModelStub(Sender<&'static str>);
    impl Decoder for ModelStub {
        fn decode(&self, audio: &[f32]) -> Transcript {
            Ok(format!("{}", audio[0]))
        }
    }
    impl Drop for ModelStub {
        fn drop(&mut self) {
            let _ = self.0.send("released");
        }
    }

    #[cfg(feature = "acceptance")]
    #[test]
    fn local_sample_recognizes_twice_and_applies_only_the_current_dictionary() {
        let (Some(model), Some(sample)) = (
            std::env::var_os("VOXNIP_TEST_MODEL"),
            std::env::var_os("VOXNIP_TEST_AUDIO"),
        ) else {
            return;
        };
        let frames = std::fs::read(sample)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>();
        let mut prefs = Preferences::default();
        for lang in ["auto", "zh", "en", "yue", "ja", "ko"] {
            prefs.language = lang.to_owned();
            prefs.dictionary.clear();
            let start = std::time::Instant::now();
            let first = Session::prepare(model.clone().into(), prefs.clone())
                .unwrap()
                .decode(&frames)
                .unwrap();
            let cold = start.elapsed();
            let first_word = first
                .split_terminator(|c: char| !c.is_alphanumeric())
                .find(|s| !s.is_empty())
                .unwrap();
            prefs.dictionary = vec![format!("VoXnip={first_word}")];
            let start = std::time::Instant::now();
            let second = Session::prepare(model.clone().into(), prefs.clone())
                .unwrap()
                .decode(&frames)
                .unwrap();
            eprintln!(
                "language={lang}, first={cold:?}, second={:?}",
                start.elapsed()
            );
            assert!(second.contains("VoXnip"));
        }
    }

    #[test]
    fn continuous_notes_share_only_the_model_until_language_change_or_idle() {
        let (events, seen) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            serve(rx, Duration::from_millis(400), |model| {
                events.send("loaded").unwrap();
                assert_eq!(model.folder, PathBuf::from("test"));
                Ok(ModelStub(events.clone()))
            })
        });
        let run = |language: &str, audio| {
            let (reply, result) = mpsc::channel();
            tx.send(Request::Run(
                Model {
                    folder: "test".into(),
                    language: language.into(),
                },
                audio,
                reply,
            ))
            .unwrap();
            result
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
        };
        assert_eq!(run("auto", None), "");
        assert_eq!(run("auto", Some(vec![1.])), "1");
        assert_eq!(run("auto", Some(vec![2.])), "2");
        assert_eq!(run("zh", Some(vec![3.])), "3");
        for event in ["loaded", "released", "loaded", "released"] {
            assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap(), event);
        }
        drop(tx);
        worker.join().unwrap();
        assert!(seen.try_recv().is_err());
    }
}
