//! One recognition request belongs to one run of strokes. The receiver is
//! dropped as soon as another gesture, tool or document supersedes that run.
mod group;
#[cfg(test)]
mod tests;

use super::*;
use crate::{
    config::editor::Handwriting,
    handwriting::{Reading, Worker},
    overlay::paint::{InkAction, InkPrompt},
};
use group::Line;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Ink {
    line: Option<Line>,
    released: Option<Instant>,
    worker: Worker,
    phase: Phase,
    missing_reported: bool,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Waiting,
    Reading(Receiver<Option<Reading>>),
    Suggest(Vec<String>),
}

impl Ink {
    pub fn reset(&mut self) {
        self.line = None;
        self.released = None;
        self.phase = Phase::Idle;
    }

    pub fn dismiss(&mut self) -> bool {
        let visible = matches!(self.phase, Phase::Suggest(_));
        self.reset();
        visible
    }

    pub fn begin(&mut self, doc: &Doc) {
        if self
            .line
            .is_none_or(|line| line.history != doc.history_point())
            || self
                .released
                .is_none_or(|time| time.elapsed() > Duration::from_millis(1800))
        {
            self.reset();
        }
        self.phase = Phase::Idle;
    }

    pub fn finish(&mut self, doc: &Doc, screen: Screen) {
        self.line = Line::append(self.line.take(), doc, screen);
        self.released = Some(Instant::now());
        self.phase = Phase::Waiting;
    }
}

impl Scene<'_> {
    pub(super) fn ink_prompt(&self) -> Option<InkPrompt<'_>> {
        let Phase::Suggest(choices) = &self.ink.phase else {
            return None;
        };
        let line = self.ink.line?;
        if line.history != self.board.doc.history_point()
            || self.ui.hidden
            || self.ui.menu.is_some()
            || self.ui.pick.is_some()
            || !matches!(self.drag, Drag::Idle)
            || self.input.is_some()
        {
            return None;
        }
        InkPrompt::place(choices, line.area, self.screen, &self.panels, self.options)
    }

    pub(super) fn ink_action(&mut self, action: InkAction) {
        match action {
            InkAction::Dismiss => self.ink.reset(),
            InkAction::Next => {
                if let Phase::Suggest(choices) = &mut self.ink.phase {
                    choices.rotate_left(1);
                }
            }
            InkAction::Convert => {
                if let Phase::Suggest(choices) = &self.ink.phase {
                    self.convert_ink(choices[0].clone(), false);
                }
            }
        }
        self.dirty = true;
    }

    fn convert_ink(&mut self, value: String, auto: bool) {
        let Some(line) = self.ink.line else { return };
        self.ink.reset();
        let Some(text) = line.typeset(&self.board, value) else {
            return;
        };
        if self.board.doc.convert_ink(line.history, line.first, text) {
            self.board.focus = None;
            self.board.touch();
            self.reflow();
            if auto {
                self.notify("已转为文字 · Ctrl+Z 恢复笔迹")
            }
        }
    }

    pub(super) fn next_ink(&self, now: Instant) -> Option<Instant> {
        let line = self.ink.line?;
        let released = self.ink.released?;
        if line.history != self.board.doc.history_point() {
            return Some(now);
        }
        if !matches!(self.drag, Drag::Idle)
            || self.input.is_some()
            || self.ui.hidden
            || self.ui.pick.is_some()
            || self.ui.menu.is_some()
        {
            return None;
        }
        Some(match self.ink.phase {
            Phase::Waiting => released + self.ink_delay(),
            Phase::Reading(_) => now + POLL,
            Phase::Suggest(_) | Phase::Idle => released + Duration::from_secs(10),
        })
    }

    fn ink_delay(&self) -> Duration {
        Duration::from_millis(if self.options.editor.handwriting == Handwriting::Auto {
            1150
        } else {
            560
        })
    }

    pub(super) fn poll_ink(&mut self) {
        let Some(line) = self.ink.line else { return };
        if line.history != self.board.doc.history_point() {
            self.ink.reset();
            self.dirty = true;
            return;
        }
        if !matches!(self.drag, Drag::Idle)
            || self.input.is_some()
            || self.ui.hidden
            || self.ui.pick.is_some()
            || self.ui.menu.is_some()
        {
            return;
        }
        let Some(released) = self.ink.released else {
            return;
        };
        let mode = self.options.editor.handwriting;
        let age = released.elapsed();
        if age >= Duration::from_secs(10) || mode == Handwriting::Off {
            if matches!(self.ink.phase, Phase::Reading(_)) {
                self.ink.worker.cancel();
            }
            self.ink.reset();
            self.dirty = true;
            return;
        }
        let delay = self.ink_delay();
        match &self.ink.phase {
            Phase::Waiting if age >= delay => {
                let result = line
                    .sample(&self.board.doc, self.screen)
                    .and_then(|points| self.ink.worker.submit(points));
                self.ink.phase = result.map_or(Phase::Idle, Phase::Reading);
            }
            Phase::Reading(rx) => {
                let response = match rx.try_recv() {
                    Ok(reply) => reply,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        self.ink.reset();
                        return;
                    }
                };
                self.ink.phase = Phase::Idle;
                let Some(reading) = response else {
                    if !self.ink.missing_reported {
                        self.ink.missing_reported = true;
                        self.notify("请先安装 Windows 手写语言包");
                    }
                    return;
                };
                self.offer_ink(reading, mode);
            }
            _ => {}
        }
    }

    fn offer_ink(&mut self, reading: Reading, mode: Handwriting) {
        let Some(first) = reading.candidates.first() else {
            return;
        };
        if mode == Handwriting::Auto && reading.confident {
            self.convert_ink(first.clone(), true);
        } else if mode != Handwriting::Off {
            self.ink.phase = Phase::Suggest(reading.candidates);
            self.dirty = true;
        }
    }
}
