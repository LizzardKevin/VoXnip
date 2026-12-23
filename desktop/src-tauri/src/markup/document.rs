//! Reversible edits and rendering order of a single crop.
use super::{Canvas, Mark, Point, Rect, Tool};

pub const HISTORY_LIMIT: usize = 20;
// Inverse commands store only affected marks and frame coordinates, never pixel buffers.
#[derive(Clone, Debug)]
enum Edit {
    Caption(Caption),
    Brief(Option<Brief>),
    Crop(Option<Rect>),
    Insert(usize, Mark),
    Remove(usize),
    Replace(usize, Mark),
    ReplaceTail(usize, Vec<Mark>),
    Clear,
    Restore(Vec<Mark>),
}

impl Edit {
    fn apply(self, doc: &mut Doc) -> Self {
        let marks = &mut doc.marks;
        let crop = &mut doc.crop;
        match self {
            Self::Brief(value) => Self::Brief(std::mem::replace(&mut doc.brief, value)),
            Self::Caption(value) => Self::Caption(std::mem::replace(&mut doc.caption, value)),
            Self::Crop(rect) => Self::Crop(std::mem::replace(crop, rect)),
            Self::Insert(i, m) => {
                marks.insert(i, m);
                Self::Remove(i)
            }
            Self::Remove(i) => Self::Insert(i, marks.remove(i)),
            Self::Replace(i, m) => Self::Replace(i, std::mem::replace(&mut marks[i], m)),
            Self::ReplaceTail(first, replacement) => {
                let original = marks.splice(first.., replacement).collect();
                Self::ReplaceTail(first, original)
            }
            Self::Clear => Self::Restore(std::mem::take(marks)),
            Self::Restore(v) => {
                *marks = v;
                Self::Clear
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Caption {
    text: String,
    audio: Option<std::sync::Arc<[i16]>>,
}

#[derive(Clone, Debug)]
struct Brief {
    source: String,
    text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
    origin: Point,
    crop: Option<Rect>,
    marks: Vec<Mark>,
    caption: Caption,
    brief: Option<Brief>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    branch: u64,
}

/// A draft can be restored at its original place in the edit sequence, never
/// after a different edit happens to bring the stack back to the same depth.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HistoryPoint(u64, usize);

// The editable snapshot contains the current crop only. In particular it cannot
// recover deleted marks, previous captions, microphone buffers or stale briefs.
#[derive(serde::Deserialize, serde::Serialize)]
struct Snapshot {
    origin: Point,
    marks: Vec<Mark>,
    caption: String,
    brief: Option<String>,
}

impl Doc {
    pub(crate) fn snapshot(&self) -> Option<Vec<u8>> {
        let crop = self.crop?;
        let mut marks = self.marks.clone();
        marks.retain(|mark| mark.bounds().intersect(crop).is_some());
        for mark in &mut marks {
            mark.translate(-crop.x, -crop.y);
        }
        serde_json::to_vec(&Snapshot {
            origin: Point {
                x: self.origin.x - crop.x,
                y: self.origin.y - crop.y,
            },
            marks,
            caption: self.caption.text.clone(),
            brief: self
                .brief
                .as_ref()
                .filter(|brief| brief.source == self.raw_notes())
                .map(|brief| brief.text.clone()),
        })
        .ok()
    }

    pub(crate) fn restore(bytes: &[u8], crop: Rect) -> Option<Self> {
        let saved: Snapshot = serde_json::from_slice(bytes).ok()?;
        let mut doc = Self {
            crop: Some(crop),
            origin: saved.origin,
            marks: saved.marks,
            caption: Caption {
                text: saved.caption,
                audio: None,
            },
            ..Self::default()
        };
        doc.brief = saved.brief.map(|text| Brief {
            source: doc.raw_notes(),
            text,
        });
        Some(doc)
    }

    pub fn crop(&self) -> Option<Rect> {
        self.crop
    }

    /// Only call at pointer release. Live drag previews don't consume history.
    pub fn set_crop(&mut self, rect: Option<Rect>) -> bool {
        if rect == self.crop || rect.is_some_and(|r| r.w <= 0 || r.h <= 0) {
            return false;
        }
        self.edit(Edit::Crop(rect))
    }

    /// The pin retains only its original crop. It cannot be resized to expose
    /// pixels outside it, but all edits of the annotations remain reversible.
    pub fn fix_crop(&mut self, rect: Rect) {
        self.crop = Some(rect);
        self.undo.retain(|edit| !matches!(edit, Edit::Crop(_)));
        self.redo.retain(|edit| !matches!(edit, Edit::Crop(_)));
    }

    /// Change coordinate systems without adding an edit. A pinned selection
    /// retains its sampling grid and can undo edits made before it moved.
    pub fn translate(&mut self, dx: i32, dy: i32) {
        let shift = |r: &mut Rect| {
            r.x += dx;
            r.y += dy;
        };
        if let Some(crop) = self.crop.as_mut() {
            shift(crop)
        }
        self.origin.x += dx;
        self.origin.y += dy;
        for m in &mut self.marks {
            m.translate(dx, dy);
        }
        for edit in self.undo.iter_mut().chain(&mut self.redo) {
            match edit {
                Edit::Crop(Some(r)) => shift(r),
                Edit::Crop(None) => {}
                Edit::Insert(_, m) | Edit::Replace(_, m) => m.translate(dx, dy),
                Edit::Restore(marks) | Edit::ReplaceTail(_, marks) => {
                    for m in marks {
                        m.translate(dx, dy);
                    }
                }
                Edit::Remove(_) | Edit::Clear | Edit::Caption(_) | Edit::Brief(_) => {}
            }
        }
    }
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }
    pub fn caption(&self) -> &str {
        &self.caption.text
    }
    pub fn has_replay(&self) -> bool {
        !self.marks.is_empty() || self.caption.audio.is_some()
    }
    pub fn caption_audio(&self) -> Option<std::sync::Arc<[i16]>> {
        self.caption.audio.clone()
    }
    pub fn set_caption(&mut self, text: String, audio: Option<std::sync::Arc<[i16]>>) -> bool {
        let value = Caption { text, audio };
        self.caption != value && self.edit(Edit::Caption(value))
    }
    // A later crop, deletion or mask must also hide any draft derived from that text.
    pub fn notes(&self) -> String {
        let source = self.raw_notes();
        self.brief
            .as_ref()
            .filter(|b| b.source == source)
            .map_or(source, |b| b.text.clone())
    }

    pub fn set_brief(&mut self, text: String) -> bool {
        if text == self.notes() {
            return false;
        }
        let source = self.raw_notes();
        self.edit(Edit::Brief(
            (!text.trim().is_empty() && text != source).then_some(Brief { source, text }),
        ))
    }

    pub fn next_number(&self) -> u32 {
        self.marks
            .iter()
            .filter(|m| m.tool == Tool::Count)
            .map(|m| m.n)
            .max()
            .unwrap_or_default()
            .saturating_add(1)
    }
    pub fn hit(&self, p: Point, margin: i32) -> Option<usize> {
        self.marks.iter().rposition(|m| m.hit(p, margin))
    }
    fn edit(&mut self, action: Edit) -> bool {
        self.branch = self.branch.wrapping_add(1);
        self.redo.clear();
        let inverse = action.apply(self);
        self.undo.push(inverse);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        true
    }
    pub fn add(&mut self, mut m: Mark) -> bool {
        m.sync_ends();
        m.valid() && self.edit(Edit::Insert(self.marks.len(), m))
    }
    /// One user confirmation produces a single reversible edit.
    pub fn add_batch(&mut self, mut marks: Vec<Mark>) -> bool {
        for mark in &mut marks {
            mark.sync_ends();
        }
        !marks.is_empty()
            && marks.iter().all(Mark::valid)
            && self.edit(Edit::ReplaceTail(self.marks.len(), marks))
    }
    /// Only the uninterrupted run of pen strokes seen by the recognizer can
    /// change. One undo restores all original samples, even across pinning.
    pub fn convert_ink(&mut self, point: HistoryPoint, first: usize, mut text: Mark) -> bool {
        let Some(strokes) = self.marks.get(first..) else {
            return false;
        };
        let Some(source) = strokes.first() else {
            return false;
        };
        if self.history_point() != point
            || text.tool != Tool::Text
            || !text.valid()
            || strokes.iter().any(|m| {
                m.tool != Tool::Pen
                    || m.callout
                    || m.note.is_some()
                    || m.style.color != source.style.color
                    || m.points.is_empty()
            })
        {
            return false;
        }
        text.at_ms = source.at_ms;
        text.set_color(source.style.color);
        self.edit(Edit::ReplaceTail(first, vec![text]))
    }

    pub fn replace(&mut self, index: usize, mut m: Mark) -> bool {
        let Some(old) = self.marks.get(index) else {
            return false;
        };
        m.sync_ends();
        m.at_ms = old.at_ms;
        if let (Some(before), Some(after)) = (&old.note, &mut m.note) {
            after.at_ms = before.at_ms;
        }
        m.valid() && old != &m && self.edit(Edit::Replace(index, m))
    }
    pub fn remove(&mut self, index: usize) -> bool {
        index < self.marks.len() && self.edit(Edit::Remove(index))
    }
    pub fn clear(&mut self) -> bool {
        !self.marks.is_empty() && self.edit(Edit::Clear)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn history_point(&self) -> HistoryPoint {
        HistoryPoint(self.branch, self.undo.len())
    }
    pub fn undo(&mut self) -> bool {
        let Some(action) = self.undo.pop() else {
            return false;
        };
        let inverse = action.apply(self);
        self.redo.push(inverse);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(action) = self.redo.pop() else {
            return false;
        };
        let inverse = action.apply(self);
        self.undo.push(inverse);
        true
    }
    /// `pixels` is the opaque, tightly packed, top-down BGRA selection. Preview
    /// an edit in its original stacking position; new drafts go on top. A failed
    /// render must not be exported, since a redaction could be incomplete.
    pub fn render(
        &self,
        pixels: &mut [u32],
        viewport: Rect,
        draft: Option<&Mark>,
        replace: Option<usize>,
    ) -> bool {
        if replace.is_some_and(|i| i >= self.marks.len()) {
            return false;
        }
        let layers = self
            .marks
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                if replace == Some(i) {
                    draft
                } else {
                    Some(item)
                }
            })
            .chain(draft.filter(|_| replace.is_none()));
        self.render_layers(pixels, viewport, layers)
    }

    /// The caller already rendered all committed layers at this viewport.
    pub fn render_top(&self, pixels: &mut [u32], viewport: Rect, mark: &Mark) -> bool {
        self.render_layers(pixels, viewport, std::iter::once(mark))
    }

    fn render_layers<'a>(
        &self,
        pixels: &mut [u32],
        viewport: Rect,
        mut layers: impl Iterator<Item = &'a Mark>,
    ) -> bool {
        if viewport.w <= 0
            || viewport.h <= 0
            || i64::from(viewport.w) * i64::from(viewport.h) != pixels.len() as i64
        {
            return false;
        }
        let mut canvas = Canvas {
            pixels,
            view: Rect {
                x: 0,
                y: 0,
                ..viewport
            },
            origin: Point {
                x: self.origin.x - viewport.x,
                y: self.origin.y - viewport.y,
            },
        };
        // Subtract the viewport in integer space before tiny-skia builds
        // floating-point curves. Moving a pin to a different monitor must
        // not change even its antialiased edge pixels.
        let mut draw = |m: &Mark| {
            if viewport.x == 0 && viewport.y == 0 {
                return canvas.paint(m);
            }
            let mut local = m.clone();
            local.translate(-viewport.x, -viewport.y);
            canvas.paint(&local)
        };
        layers.all(|m| m.valid_group() && draw(m).is_some())
    }
}
