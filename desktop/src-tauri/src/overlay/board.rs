//! Editor transitions, independent of HWNDs. A draft never mutates the
//! committed layer stack, so cancellation and live preview have one meaning.
mod styles;
#[cfg(test)]
mod tests;
mod text;
use super::layout::{Area, Point};
pub(super) use crate::config::editor::Variant;
use crate::{
    config::editor::{Editor, ToolId},
    markup::{Doc, Mark, Style, Tool},
};
pub(super) use styles::Param;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    Done,
    Text,
    Voice,
}

pub struct Draft {
    pub mark: Mark,
    pub replace: Option<usize>,
    pub writing: bool,
    pub caption: bool,
    pub brief: bool,
}

pub struct Board {
    pub doc: Doc,
    pub focus: Option<usize>,
    pub draft: Option<Draft>,
    pub tools: styles::Tools,
    // The moving endpoint is deliberately absent from the confirmed path.
    preview: Option<Mark>,
    popped: Vec<crate::markup::Point>,
    pub revision: u64,
}

impl Board {
    pub fn new(doc: Doc, prefs: &Editor, accent: u32) -> Self {
        Self {
            doc,
            focus: None,
            draft: None,
            tools: styles::Tools::new(prefs, accent),
            preview: None,
            popped: vec![],
            revision: 0,
        }
    }

    pub fn crop(&self) -> Option<Area> {
        self.doc.crop().map(Into::into)
    }

    pub fn choose(&mut self, id: ToolId, variant: Variant) {
        self.focus = None;
        self.tools.select(id, variant);
    }

    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1)
    }

    pub fn begin(&mut self, p: Point, ms: u64) {
        self.focus = None;
        let mut mark = Mark::new(self.tools.kind(), p.into(), &self.next_style(), ms);
        mark.callout = self.tools.is_callout();
        if mark.tool == Tool::Count {
            mark.n = self.doc.next_number()
        }
        self.draft = Some(Draft {
            mark,
            replace: None,
            writing: false,
            caption: false,
            brief: false,
        });
        self.popped.clear();
        self.touch();
    }

    pub fn begin_edit(&mut self, index: usize) {
        self.focus = Some(index);
        self.draft = Some(Draft {
            mark: self.doc.marks()[index].clone(),
            replace: Some(index),
            writing: false,
            caption: false,
            brief: false,
        });
        self.touch();
    }

    pub fn drag(&mut self, p: Point, shift: bool) {
        let Some(d) = self.draft.as_mut() else { return };
        if d.mark.tool == Tool::Text {
            d.mark.b = p.into()
        } else {
            d.mark.drag(p.into(), shift)
        }
        self.touch();
    }

    pub fn straight(&mut self) {
        if let Some(d) = &mut self.draft {
            d.mark.straight();
            self.touch()
        }
    }

    pub fn cancel(&mut self) {
        self.draft = None;
        self.preview = None;
        self.popped.clear();
        self.touch();
    }

    pub fn finish_stroke(&mut self, ms: u64) -> Follow {
        let Some(d) = self.draft.as_ref() else {
            return Follow::Done;
        };
        if d.mark.tool == Tool::Text {
            self.start_text(ms);
            return Follow::Text;
        }
        if d.mark.callout {
            let variant = self.tools.variant(self.tools.id);
            self.start_text(ms);
            return if variant == Variant::Voice {
                Follow::Voice
            } else {
                Follow::Text
            };
        }
        self.commit();
        Follow::Done
    }

    /// No implicit focus for a newly drawn item: picking a different colour
    /// immediately afterwards must affect the next stroke only.
    pub fn commit(&mut self) {
        let Some(d) = self.draft.take() else { return };
        self.cancel();
        if let Some(i) = d.replace {
            self.doc.replace(i, d.mark);
            self.focus = Some(i);
        } else {
            let callout = d.mark.callout;
            if self.doc.add(d.mark) && callout {
                self.tools.next_note_ink = None;
            }
            self.focus = None;
        }
    }

    pub fn selected(&self) -> Option<&Mark> {
        self.focus.and_then(|i| self.doc.marks().get(i))
    }

    pub fn delete(&mut self) {
        if let Some(i) = self.focus.take() {
            self.doc.remove(i);
            self.touch()
        }
    }

    pub fn polyline(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.replace.is_none() && d.mark.tool == Tool::Polyline)
    }
    pub fn preview_vertex(&mut self, p: Point, shift: bool) {
        if let Some(d) = &self.draft {
            let mut m = d.mark.clone();
            m.drag(p.into(), shift);
            self.preview = Some(m);
            self.touch();
        }
    }
    pub fn vertex(&mut self, p: Point, shift: bool) {
        self.drag(p, shift);
        self.preview = None;
        self.popped.clear();
    }
    pub fn end_polyline(&mut self) {
        if self.polyline() {
            self.commit()
        }
    }
    pub fn can_undo(&self) -> bool {
        self.draft.is_some() || self.doc.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        if self.polyline() {
            !self.popped.is_empty()
        } else {
            self.doc.can_redo()
        }
    }

    pub fn undo(&mut self) {
        if self.polyline() && self.draft.as_ref().unwrap().mark.points.len() > 1 {
            let m = &mut self.draft.as_mut().unwrap().mark;
            self.popped.push(m.points.pop().unwrap());
            m.b = *m.points.last().unwrap();
            self.preview = None;
        } else if self.draft.is_some() {
            self.cancel()
        } else {
            self.doc.undo();
        }
        self.focus = None;
        self.touch();
    }
    pub fn redo(&mut self) {
        if self.polyline() {
            if let Some(p) = self.popped.pop() {
                self.drag(p.into(), false);
                self.preview = None;
            }
        } else if self.draft.is_none() {
            self.doc.redo();
        }
        self.focus = None;
        self.touch();
    }

    pub fn showing(&self) -> Option<&Mark> {
        self.preview
            .as_ref()
            .or_else(|| self.draft.as_ref().filter(|d| !d.caption).map(|d| &d.mark))
    }
    pub fn render(&self, pixels: &mut [u32], area: Area) -> bool {
        self.doc.render(
            pixels,
            area.into(),
            self.showing(),
            self.draft.as_ref().and_then(|d| d.replace),
        )
    }
}
