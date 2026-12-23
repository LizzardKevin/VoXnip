use crate::markup::{Mark, Point, Style, HISTORY_LIMIT};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Snapshot {
    pub text: String,
    pub audio: Option<std::sync::Arc<[i16]>>,
    pub style: Style,
    pub a: Point,
    pub frame: Option<(i32, i32)>,
    pub selection: (usize, usize),
}

impl Snapshot {
    pub fn from(mark: &Mark, selection: (usize, usize)) -> Self {
        Self {
            text: mark.text.clone(),
            audio: mark.audio.clone(),
            style: mark.style.clone(),
            a: mark.a,
            frame: mark.text_box,
            selection,
        }
    }
}

#[derive(Clone)]
pub(in crate::overlay) struct TypingHistory {
    pub(super) now: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    batch: Option<Instant>,
    truncated: bool,
}

impl TypingHistory {
    pub(super) fn new(now: Snapshot) -> Self {
        Self {
            now,
            undo: Vec::new(),
            redo: Vec::new(),
            batch: None,
            truncated: false,
        }
    }
    pub fn break_batch(&mut self) {
        self.batch = None
    }
    pub(super) fn observe(&mut self, next: Snapshot, coalesce: bool) {
        if next.text == self.now.text
            && next.audio == self.now.audio
            && next.style == self.now.style
            && next.a == self.now.a
            && next.frame == self.now.frame
        {
            if self.now.selection != next.selection {
                self.break_batch();
            }
            self.now.selection = next.selection;
            return;
        }
        let previous = std::mem::replace(&mut self.now, next);
        if !coalesce
            || self
                .batch
                .is_none_or(|when| when.elapsed() > Duration::from_millis(600))
        {
            self.undo.push(previous);
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.remove(0);
                self.truncated = true;
            }
        }
        self.batch = coalesce.then(Instant::now);
        self.redo.clear()
    }
    pub(super) fn step(&mut self, redo: bool) -> Option<Snapshot> {
        self.break_batch();
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let restored = from.pop()?;
        to.push(std::mem::replace(&mut self.now, restored));
        Some(self.now.clone())
    }
    pub fn can_step(&self, redo: bool) -> bool {
        !(if redo { &self.redo } else { &self.undo }).is_empty()
    }
    pub fn at_start(&self) -> bool {
        !self.truncated && self.undo.is_empty()
    }
}
