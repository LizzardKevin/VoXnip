//! Selection belongs to the preview only. Keep byte boundaries into the original
//! text so a mixed-language selection retains the exact spaces and line breaks.
use super::*;
use crate::{overlay::paint::Palette, plugins::image::Recognition};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct Run {
    area: Area,
    line: u32,
    // OCR supplies word boxes. Interpolate only between grapheme boundaries.
    edges: Vec<usize>,
}

impl Run {
    fn at(&self, x: i32) -> Range<usize> {
        let count = self.edges.len() - 1;
        let dx = (x - self.area.x).clamp(0, self.area.width - 1) as usize;
        let index = dx * count / self.area.width as usize;
        self.edges[index]..self.edges[index + 1]
    }
    fn range(&self) -> Range<usize> {
        self.edges[0]..*self.edges.last().unwrap()
    }
    fn x(&self, position: usize) -> i32 {
        let i = self
            .edges
            .partition_point(|&b| b < position)
            .min(self.edges.len() - 1);
        self.area.x + (self.area.width as usize * i / (self.edges.len() - 1)) as i32
    }
}

pub(super) struct TextLayer {
    text: String,
    runs: Vec<Run>,
    selection: Option<Range<usize>>,
}

impl TextLayer {
    fn new(result: Recognition, crop: Area) -> Self {
        let text = result.text;
        let mut rest = text.as_str();
        let runs = result
            .words
            .into_iter()
            .map(|word| {
                rest = rest.trim_start();
                let start = text.len() - rest.len();
                let mut edges: Vec<_> = word
                    .text
                    .grapheme_indices(true)
                    .map(|(i, _)| start + i)
                    .collect();
                edges.push(start + word.text.len());
                rest = &rest[word.text.len()..];
                Run {
                    area: Area::new(crop.x + word.x, crop.y + word.y, word.w, word.h),
                    line: word.line,
                    edges,
                }
            })
            .collect();
        Self {
            text,
            runs,
            selection: None,
        }
    }

    fn nearest(&self, p: Point) -> &Run {
        self.runs
            .iter()
            .min_by_key(|run| {
                let q = run.area.clamp(p);
                let dx = i64::from(q.0 - p.0);
                let dy = i64::from(q.1 - p.1);
                dx * dx + 4 * dy * dy
            })
            .unwrap()
    }

    pub(super) fn click(&mut self, p: Point, double: bool) {
        let run = self.nearest(p);
        self.selection = if !run.area.inset(-3).contains(p) {
            None
        } else if double {
            let mut line = self.runs.iter().filter(|r| r.line == run.line);
            let mut range = line.next().unwrap().range();
            if let Some(end) = line.next_back() {
                range.end = end.range().end;
            }
            Some(range)
        } else {
            let glyph = run.at(p.0);
            if self.text[glyph.clone()].chars().any(|ch|matches!(ch,'\u{3040}'..='\u{30ff}'|'\u{3400}'..='\u{9fff}'|'\u{ac00}'..='\u{d7a3}')) {
                Some(glyph)
            } else {Some(run.range())}
        };
    }

    pub(super) fn drag(&mut self, start: Point, end: Point) {
        let a = self.nearest(start).at(start.0);
        let b = self.nearest(end).at(end.0);
        self.selection = Some(a.start.min(b.start)..a.end.max(b.end));
    }

    pub(super) fn select_all(&mut self) {
        self.selection = Some(0..self.text.len());
    }

    pub(super) fn draw(&self, canvas: &mut Palette<'_>, accent: u32) {
        for run in &self.runs {
            let rect = run.area;
            canvas.rect(rect, accent, 42);
            if let Some(sel) = &self.selection {
                let left = run.x(sel.start);
                let right = run.x(sel.end);
                if left < right {
                    canvas.rect(
                        Area::new(left, rect.y, right - left, rect.height),
                        accent,
                        105,
                    );
                    canvas.rect(
                        Area::new(left, rect.bottom() - 1, right - left, 1),
                        accent,
                        232,
                    );
                }
            }
        }
    }
}

impl Scene<'_> {
    pub fn show_reading(&mut self, result: Recognition) {
        if result.text.trim().is_empty() {
            self.notify("没有识别到内容");
            return;
        }
        self.board.focus = None;
        if result.words.is_empty() {
            // QR results and v1 providers have no glyph positions.
            self.review = Some(self.note_card(result.text));
            self.ui.recognized = true;
        } else if let Some(crop) = self.board.crop() {
            self.reading = Some(TextLayer::new(result, crop));
        }
        self.reflow();
    }
    pub fn has_selected_input(&self) -> bool {
        self.selected_text().is_some()
    }
    pub(crate) fn selected_payload(&self) -> Option<crate::plugins::image::SelectedText> {
        let layer = self.reading.as_ref()?;
        let sel = layer.selection.as_ref()?;
        let crop = self.board.crop()?;
        let (mut left, mut top, mut right, mut bottom) =
            (crop.right(), crop.bottom(), crop.x, crop.y);
        for run in &layer.runs {
            let x = run.x(sel.start);
            let end = run.x(sel.end);
            if x >= end {
                continue;
            }
            left = left.min(x);
            right = right.max(end);
            top = top.min(run.area.y);
            bottom = bottom.max(run.area.bottom());
        }
        if left >= right || top >= bottom {
            return None;
        }
        Some(crate::plugins::image::SelectedText {
            text: layer.text[sel.clone()].to_owned(),
            area: [left - crop.x, top - crop.y, right - left, bottom - top],
        })
    }
    pub(super) fn selected_text(&self) -> Option<&str> {
        let layer = self.reading.as_ref()?;
        Some(&layer.text[layer.selection.clone()?])
    }
    pub(super) fn select_all_text(&mut self) -> bool {
        if let Some(layer) = self.reading.as_mut() {
            layer.select_all();
            self.reflow();
            true
        } else {
            false
        }
    }
    pub(super) fn copy_action(&self, fallback: Next) -> Next {
        if self.ui.copy_text {
            Next::CopyText
        } else {
            fallback
        }
    }
}
