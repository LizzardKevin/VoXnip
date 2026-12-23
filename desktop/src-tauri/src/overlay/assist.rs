//! A recording/result is owned by the current edit. Closing that edit drops
//! its receiver; a late transcription cannot target a newer annotation.
use crate::{compact, voice};
use std::{
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::Instant,
};

struct Job {
    result: Receiver<voice::Reply>,
    llm: Option<tauri::async_runtime::JoinHandle<()>>,
    input: String,
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(task) = self.llm.take() {
            task.abort();
        }
    }
}

#[derive(Default)]
pub(super) struct Assist {
    recorder: Option<(voice::Recording, Instant, String)>,
    job: Option<Job>,
    probe: Option<Receiver<bool>>,
    pub agent: Option<compact::Settings>,
    pub task: Option<(compact::Task, u64)>,
    include_audio: bool,
    pub peaks: [f32; 10],
}

impl Assist {
    pub fn new(include_audio: bool) -> Self {
        Self {
            include_audio,
            ..Default::default()
        }
    }
    pub fn check(&mut self) {
        self.agent = None;
        self.probe = None;
        if crate::plugins::agent().is_none() {
            return;
        }
        let (tx, rx) = channel();
        self.probe = Some(rx);
        tauri::async_runtime::spawn(async move {
            let ready = compact::ready().await;
            let _ = tx.send(ready);
        });
    }

    pub fn checking(&self) -> bool {
        self.probe.is_some()
    }
    pub fn ready_changed(&mut self) -> bool {
        let Some(rx) = &self.probe else { return false };
        match rx.try_recv() {
            Ok(value) => {
                self.probe = None;
                self.agent = value.then(crate::plugins::agent).flatten();
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.probe = None;
                false
            }
            _ => false,
        }
    }
    pub fn recording(&self) -> bool {
        self.recorder.is_some()
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn working(&self) -> bool {
        self.recording() || self.busy()
    }
    pub fn level(&self) -> f32 {
        self.recorder
            .as_ref()
            .map_or(0., |(r, ..)| r.level().clamp(0., 1.))
    }
    pub fn sample_level(&mut self) {
        self.peaks.rotate_left(1);
        self.peaks[self.peaks.len() - 1] = self.level();
    }
    pub fn seconds(&self) -> u64 {
        self.recorder
            .as_ref()
            .map_or(0, |(_, t, _)| t.elapsed().as_secs())
    }
    pub fn message(&self) -> &'static str {
        if self.job.as_ref().is_some_and(|j| j.llm.is_some()) {
            "正在处理文字…"
        } else {
            "正在转写…"
        }
    }
    pub fn cancel(&mut self) {
        self.recorder = None;
        self.job = None;
        self.task = None;
    }

    pub fn start(&mut self, prefs: &voice::Preferences, prior: &str) -> Result<(), &'static str> {
        self.cancel();
        if !voice::available() {
            return Err("未安装语音插件，可直接打字");
        }
        match voice::Recording::start(prefs, self.include_audio) {
            Ok(recording) => {
                self.peaks.fill(0.);
                self.recorder = Some((recording, Instant::now(), prior.to_owned()));
                Ok(())
            }
            Err(_) => Err("请检查麦克风，也可直接打字"),
        }
    }

    pub fn stop(&mut self) {
        if let Some((recorder, _, input)) = self.recorder.take() {
            self.job = Some(Job {
                result: recorder.finish(),
                llm: None,
                input,
            });
        }
    }

    pub fn import(&mut self, path: std::path::PathBuf, prefs: voice::Preferences, prior: &str) {
        self.cancel();
        let (tx, result) = channel();
        self.job = Some(Job {
            result,
            llm: None,
            input: prior.to_owned(),
        });
        let include = self.include_audio;
        tauri::async_runtime::spawn_blocking(move || {
            let _ = tx.send(voice::transcribe_file(&path, &prefs, include));
        });
    }

    pub fn edit(&mut self, request: compact::Request, text: &str, prior: String) {
        if self.working() {
            return;
        }
        let (tx, result) = channel();
        self.task = Some((request.task, request.revision));
        let task = tauri::async_runtime::spawn(async move {
            let result = request.run().await.map(|text| voice::Dictation {
                text: prior + &text,
                ..Default::default()
            });
            let _ = tx.send(result);
        });
        self.job = Some(Job {
            result,
            llm: Some(task),
            input: text.to_owned(),
        });
    }

    pub fn poll(&mut self, text: &str) -> Option<Result<voice::Dictation, &'static str>> {
        let job = self.job.as_ref()?;
        if job.input != text {
            self.cancel();
            return None;
        }
        let result = match job.result.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("failed".into()),
        };
        let is_llm = job.llm.is_some();
        self.job = None;
        self.task = None;
        Some(
            result
                .map(|mut result| {
                    if !is_llm && !text.trim().is_empty() {
                        result.text = format!("{}\r\n{}", text.trim_end(), result.text);
                    }
                    result
                })
                .map_err(|code| match code.as_str() {
                    "unchanged" if is_llm => "没有找到更短且保留原意的写法",
                    "runtime" | "startup" | "connection" | "inference" | "failed" if is_llm => {
                        "本地推理失败，请在 Agent 设置里测试精简"
                    }
                    "timeout" if is_llm => "推理超时，请尝试仅使用处理器",
                    "corrupt" | "missing" if is_llm => "分析失败，请在 Agent 设置中检查模型",
                    "invalid" if is_llm => "文字过长或关键内容发生变化，已保留原文",
                    _ if is_llm => "已保留原文",
                    "microphone" => "请检查麦克风，也可直接打字",
                    "silent" => "未识别到语音，可直接打字",
                    "format" => "请使用未压缩的 WAV 文件",
                    "replayLong" => "实况原声过长，请缩短录音或关闭原声",
                    "tooLong" => "音频请控制在 30 分钟以内",
                    "unavailable" => "未安装语音插件，可直接打字",
                    _ => "转写失败，可直接打字",
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_results_are_ignored_after_edit_or_cancel() {
        let (tx, rx) = channel();
        let mut a = Assist {
            job: Some(Job {
                result: rx,
                input: "之前".into(),
                llm: None,
            }),
            ..Default::default()
        };
        tx.send(Ok(voice::Dictation::default())).unwrap();
        assert!(a.poll("用户改过").is_none());
        assert!(!a.busy());
        let (tx, rx) = channel();
        a.job = Some(Job {
            result: rx,
            input: "新标注".into(),
            llm: None,
        });
        a.cancel();
        assert!(tx.send(Ok(voice::Dictation::default())).is_err());
    }
}
