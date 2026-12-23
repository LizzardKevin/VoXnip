use super::*;
use crate::compact::{Request as AgentRequest, Task};
use serde_json::json;

fn system_motion() -> bool {
    let mut enabled = 0i32;
    let queried = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut enabled).cast(),
            0,
        )
    };
    queried != 0 && enabled != 0
}

impl Scene<'_> {
    pub(super) fn compact_alpha(&self, now: Instant) -> u32 {
        const FADE_MS: u128 = 160;
        let Some((revision, start)) = self.compact_fade else {
            return 0;
        };
        if revision != self.board.revision {
            return 0;
        }
        let left = FADE_MS.saturating_sub(now.duration_since(start).as_millis());
        (96 * left * left / (FADE_MS * FADE_MS)) as u32
    }

    // A draft is edited in the existing note card. Its contents replace only
    // the outgoing text, never the marks or the recorded whole-image note.
    fn draft_request(&mut self) -> Result<(), String> {
        let items: Vec<_> = self
            .board
            .doc
            .draft_items()
            .into_iter()
            .map(|(id, text)| json!({"id":id,"text":text}))
            .collect();
        if items.is_empty() {
            return Ok(());
        }
        let source = self.board.doc.notes();
        self.board.draft = Some(Draft {
            mark: self.note_card(source.clone()),
            replace: None,
            writing: true,
            caption: true,
            brief: true,
        });
        self.board.touch();
        if let Err(e) = self.show_input() {
            self.board.cancel();
            return Err(e);
        }
        self.assist.edit(
            AgentRequest {
                task: Task::Draft,
                revision: self.board.revision,
                target: "draft".into(),
                input: json!({"items":items}),
            },
            &source,
            String::new(),
        );
        Ok(())
    }

    pub(super) fn run_agent(&mut self, task: Task) -> Result<(), String> {
        self.edit_note(task, String::new())
    }

    fn edit_note(&mut self, task: Task, prior: String) -> Result<(), String> {
        if self.assist.working() {
            return Ok(());
        }
        let Some(settings) = crate::plugins::agent() else {
            return Ok(());
        };
        if task == Task::Draft {
            return self.draft_request();
        }
        let Some(mark) = self.board.text() else {
            return Ok(());
        };
        if mark.text.trim().is_empty() || (task == Task::Shorten && !settings.compact) {
            return Ok(());
        }
        // Only the newly transcribed suffix can be corrected automatically.
        let Some(text) = mark.text.strip_prefix(&prior) else {
            return Ok(());
        };
        let mut data = json!({"text":text});
        match task {
            Task::Shorten => data["longForm"] = json!(crate::compact::long_form(text)),
            Task::Fit => {
                let Some((w, h)) = mark
                    .text_box
                    .filter(|_| mark.fixed && !self.board.editing_caption())
                else {
                    return Ok(());
                };
                if mark
                    .text_layout()
                    .is_some_and(|l| self.board.layout_fits(&l) && l.font >= settings.min_font)
                {
                    self.notify("当前字号已合适");
                    return Ok(());
                }
                let size = settings.min_font;
                let capacity = (w / size).max(1) * (h * 4 / (size * 5)).max(1);
                data["maxChars"] = json!((capacity as usize)
                    .min(mark.text.chars().count().saturating_sub(1))
                    .max(1));
            }
            Task::Translate => data["language"] = json!(settings.language),
            Task::Correct => {
                let terms: Vec<_> = self
                    .options
                    .editor
                    .voice
                    .dictionary
                    .iter()
                    .filter(|term| {
                        term.split(['=', '|'])
                            .any(|s| !s.is_empty() && text.contains(s))
                    })
                    .take(64)
                    .collect();
                data["terms"] = json!(terms);
            }
            _ => {}
        }
        let target = if self.board.editing_caption() {
            "caption".into()
        } else {
            let index = self
                .board
                .draft
                .as_ref()
                .and_then(|d| d.replace)
                .unwrap_or_else(|| self.board.doc.marks().len());
            format!("a{}", index + 1)
        };
        self.assist.edit(
            AgentRequest {
                task,
                revision: self.board.revision,
                target,
                input: data,
            },
            &mark.text,
            prior,
        );
        Ok(())
    }

    pub(super) fn poll_agent(&mut self) {
        let task = self.assist.task;
        let settings = crate::plugins::agent;
        if task.is_some_and(|(_, rev)| rev != self.board.revision || settings().is_none()) {
            self.assist.cancel();
            self.reflow();
            return;
        }
        let Some(source) = self.board.text() else {
            return;
        };
        let Some(reply) = self.assist.poll(&source.text) else {
            return;
        };
        if let Ok(answer) = reply {
            let correct = task.is_none() && settings().is_some_and(|p| p.correct);
            let prior = if correct && !source.text.trim().is_empty() {
                format!("{}\r\n", source.text.trim_end())
            } else {
                String::new()
            };
            if let Some((Task::Fit, _)) = task {
                let mut proposal = source.clone();
                proposal.text = answer.text.clone();
                if !proposal.text_layout().is_some_and(|l| {
                    self.board.layout_fits(&l) && settings().is_some_and(|s| l.font >= s.min_font)
                }) {
                    self.notify("文字仍放不下，已保留原文");
                    self.reflow();
                    return;
                }
            }
            if !self.board.add_audio(answer.audio) {
                self.notify("实况原声过长，请缩短录音或关闭原声");
                return;
            }
            if let Some(input) = &mut self.input {
                input.replace(&mut self.board, &answer.text);
                self.compact_fade = (matches!(task, Some((Task::Shorten, _)))
                    && self.options.editor.motion
                    && system_motion())
                .then(|| (self.board.revision, Instant::now()));
                self.notice = None;
            }
            if correct {
                if let Err(e) = self.edit_note(Task::Correct, prior) {
                    self.problem(e);
                }
            }
        } else if let Err(msg) = reply {
            self.notify(msg);
        }
        self.reflow();
    }
}
