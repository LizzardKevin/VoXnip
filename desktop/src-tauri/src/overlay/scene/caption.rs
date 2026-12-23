//! The whole-image note shares the text editor and its undo history but
//! lives outside the bitmap. Only the transient overlay paints the card.
use super::*;
use crate::{dialogs, markup::Style, voice};

impl Scene<'_> {
    pub fn text_for_copy(&self) -> String {
        if let Some(processing::Preview::Translation { text, .. }) = &self.processing {
            return text.clone();
        }
        if let Some(selected) = self.selected_text() {
            return selected.to_owned();
        }
        if let Some(m) = self.review.as_ref().filter(|_| self.ui.recognized) {
            return m.text.clone();
        }
        self.board.doc.notes()
    }

    pub(super) fn caption_action(&mut self, cmd: Cmd) -> Result<Next, String> {
        if self.ui.pin || self.board.crop().is_none() {
            return Ok(Next::Stay);
        }
        if self.assist.working() {
            self.assist.stop();
            self.reflow();
            return Ok(Next::Stay);
        }

        let file = if cmd == Cmd::ImportAudio {
            if !voice::available() {
                self.reflow();
                self.notify("未安装语音插件，可直接打字");
                return Ok(Next::Stay);
            }
            let Some(path) = dialogs::choose_file(self.owner, "WAV (*.wav)\0*.wav") else {
                if let Some(input) = &self.input {
                    input.focus()
                }
                self.reflow();
                return Ok(Next::Stay);
            };
            Some(path)
        } else {
            None
        };

        let compose = matches!(cmd, Cmd::Caption | Cmd::Speak | Cmd::ImportAudio);
        if compose && self.board.draft.as_ref().is_some_and(|d| d.brief) {
            self.complete_text();
        }
        if !(compose && self.board.editing_caption()) && !self.complete_text() {
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.board.polyline() {
            self.board.end_polyline();
        }
        self.board.focus = None;
        if compose {
            if !self.board.editing_caption() {
                self.board.draft = Some(Draft {
                    mark: Mark {
                        audio: self.board.doc.caption_audio(),
                        ..self.note_card(self.board.doc.caption().to_owned())
                    },
                    replace: None,
                    writing: true,
                    caption: true,
                    brief: false,
                });
                self.board.touch();
                if let Err(e) = self.show_input() {
                    self.board.cancel();
                    self.reflow();
                    return Err(e);
                }
            }
            let prior = &self.board.text().unwrap().text;
            let prefs = &self.options.editor.voice;
            if let Some(path) = file {
                self.assist.import(path, prefs.clone(), prior);
            } else if cmd == Cmd::Speak {
                if let Err(reason) = self.assist.start(prefs, prior) {
                    self.notify(reason);
                }
            }
            if let Some(input) = &self.input {
                input.focus()
            }
        } else if matches!(cmd, Cmd::Review | Cmd::CopyNotes) {
            let text = self.board.doc.notes();
            if text.is_empty() {
                self.notify("还没有说明");
            } else if cmd == Cmd::CopyNotes {
                self.reflow();
                return Ok(Next::CopyNotes);
            } else {
                self.review = Some(self.note_card(text));
                self.assist.check();
            }
        }
        self.reflow();
        Ok(Next::Stay)
    }

    pub(super) fn align_note(&mut self) {
        if self.ui.menu.is_some() || !(self.board.editing_caption() || self.review.is_some()) {
            return;
        }
        let target = self.note_card(String::new());
        let current = if let Some(mark) = &mut self.review {
            mark
        } else if let Some(draft) = &mut self.board.draft {
            &mut draft.mark
        } else {
            return;
        };
        if target.a != current.a
            || target.text_box != current.text_box
            || target.style != current.style
        {
            *current = Mark {
                text: std::mem::take(&mut current.text),
                audio: current.audio.take(),
                ..target
            };
            if let Some(input) = &mut self.input {
                input.place_note(current);
            }
        }
    }

    pub(super) fn note_card(&self, text: String) -> Mark {
        let px = |n| self.screen.px(n);
        let safe = self.screen.work.inset(px(12));
        let top = self
            .panels
            .iter()
            .map(|p| p.rect.y)
            .min()
            .unwrap_or(safe.bottom());
        let bottom = self
            .panels
            .iter()
            .map(|p| p.rect.bottom())
            .max()
            .unwrap_or(safe.y);
        let height = px(194)
            .min((top - safe.y).max(safe.bottom() - bottom) - px(10))
            .max(px(94));
        let width = px(512).min(safe.width);
        let center = self
            .panels
            .first()
            .map_or(safe.center(), |p| p.rect.center());
        let y = if safe.bottom() - bottom >= height + px(10) {
            bottom + px(10)
        } else {
            top - px(10) - height
        };
        let frame = safe.fit(center.0 - width / 2, y, width, height);
        let style = Style {
            color: if self.options.dark {
                0xf4f7fb
            } else {
                0x161d26
            },
            font: px(18),
            bold: false,
            ..Style::default()
        };
        let mut m = Mark::new(
            Tool::Text,
            frame.pos().offset(px(18), px(40)).into(),
            &style,
            self.elapsed(),
        );
        m.fixed = true;
        m.text_box = Some((
            (frame.width - px(36)).max(1),
            (frame.height - px(56)).max(1),
        ));
        m.text = text;
        m
    }
}
