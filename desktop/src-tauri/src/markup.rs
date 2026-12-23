//! Editable annotations in physical desktop pixels. Only explicit document edits
//! change a committed mark. In-progress gestures live in the input layer.
mod document;
mod notes;
pub(crate) mod replay;
pub use document::{Doc, HistoryPoint, HISTORY_LIMIT};
mod layout;
mod redact;
mod shape;
mod text;
use serde::{Deserialize, Serialize};
use tiny_skia::{FillRule, Paint, Path, PixmapMut};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A visual line in desktop pixels. UTF-16 offsets refer to the original
/// text, including any CRLF pairs. The line terminator is outside [start,end).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLine {
    pub start: usize,
    pub end: usize,
    pub x: i32,
    pub y: i32,
    pub height: i32,
    pub width: i32,
    /// Pixel offsets from x for each UTF-16 input position on this line.
    pub offsets: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLayout {
    pub font: i32,
    pub line_height: i32,
    pub bounds: Rect,
    pub fits: bool,
    pub lines: Vec<TextLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    Arrow,
    Rect,
    Ellipse,
    Pen,
    High,
    Text,
    Count,
    Mosaic,
    Blur,
    Cover,
    Polyline,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrow {
    Solid,
    Open,
    Double,
    Dash,
    None,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Smooth {
    Off,
    Light,
    Strong,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub color: u32,
    pub width: i32,
    pub fill: bool,
    pub round: bool,
    pub dash: bool,
    pub arrow: Arrow,
    pub smooth: Smooth,
    pub alpha: u8,
    pub font: i32,
    pub face: String,
    pub bold: bool,
    pub stroke: bool,
    pub background: bool,
    pub letters: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: 0xf86c6c,
            width: 8,
            fill: false,
            round: false,
            dash: false,
            arrow: Arrow::Solid,
            smooth: Smooth::Light,
            alpha: 107,
            font: 24,
            face: "Microsoft YaHei UI".to_owned(),
            bold: true,
            stroke: false,
            background: false,
            letters: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub tool: Tool,
    pub a: Point,
    pub b: Point,
    pub style: Style,
    pub at_ms: u64,
    pub text: String,
    pub n: u32,
    /// All vertices (including both ends) for a polyline. Empty for
    /// straight brush strokes and rectangular masks.
    pub points: Vec<Point>,
    /// A circle or number created with a note tool keeps its place in the
    /// palette even when the user leaves the accompanying text empty.
    pub callout: bool,
    #[serde(skip)]
    pub audio: Option<std::sync::Arc<[i16]>>,
    /// A pen loop or badge can own a single, independently positioned label.
    pub note: Option<Box<Mark>>,
    /// Maximum outer dimensions, including the outline and background.
    pub text_box: Option<(i32, i32)>,
    /// Keep the user-drawn frame even when its contents are smaller.
    pub fixed: bool,
}
impl Mark {
    pub fn new(tool: Tool, a: Point, style: &Style, at_ms: u64) -> Self {
        let points = if matches!(
            tool,
            Tool::Polyline | Tool::Pen | Tool::High | Tool::Mosaic | Tool::Blur | Tool::Cover
        ) {
            vec![a]
        } else {
            Vec::new()
        };
        Self {
            tool,
            a,
            b: a,
            style: style.clone(),
            at_ms,
            text: String::new(),
            n: 1,
            points,
            callout: false,
            audio: None,
            note: None,
            text_box: None,
            fixed: false,
        }
    }

    pub fn drag(&mut self, mut p: Point, shift: bool) {
        if matches!(self.tool, Tool::Text | Tool::Count) {
            return;
        }
        if shift {
            let anchor = if self.tool == Tool::Polyline {
                self.points.last().copied().unwrap_or(self.b)
            } else {
                self.a
            };
            let (dx, dy) = (p.x - anchor.x, p.y - anchor.y);
            match self.tool {
                Tool::Rect | Tool::Ellipse => {
                    let d = dx.abs().max(dy.abs());
                    p.x = self.a.x + if dx < 0 { -d } else { d };
                    p.y = self.a.y + if dy < 0 { -d } else { d };
                }
                Tool::Arrow | Tool::Polyline => {
                    let step = std::f64::consts::FRAC_PI_4;
                    let angle = ((dy as f64).atan2(dx as f64) / step).round() * step;
                    let len = (dx as f64).hypot(dy as f64);
                    p.x = anchor.x + (len * angle.cos()).round() as i32;
                    p.y = anchor.y + (len * angle.sin()).round() as i32;
                }
                Tool::Pen | Tool::High => self.points.truncate(1),
                _ => {}
            }
        }
        self.b = p;
        if !self.points.is_empty() && self.points.last() != Some(&p) {
            self.points.push(p);
        }
    }

    pub fn straight(&mut self) {
        if self.tool != Tool::Polyline {
            self.points.clear();
        }
    }

    pub fn move_vertex(&mut self, index: usize, p: Point) -> bool {
        if self.tool != Tool::Polyline {
            return false;
        }
        let Some(vertex) = self.points.get_mut(index) else {
            return false;
        };
        if *vertex == p {
            return false;
        }
        *vertex = p;
        self.sync_ends();
        true
    }

    fn sync_ends(&mut self) {
        if self.tool == Tool::Polyline && !self.points.is_empty() {
            self.a = self.points[0];
            self.b = self.points[self.points.len() - 1];
        }
    }

    pub fn close_loop(&mut self) {
        if self.tool == Tool::Pen && self.points.len() >= 3 && self.points.last() != Some(&self.a) {
            self.points.push(self.a);
            self.b = self.a;
        }
    }

    pub fn translate(&mut self, dx: i32, dy: i32) {
        if let Some(note) = &mut self.note {
            note.translate(dx, dy);
        }
        for pt in [&mut self.a, &mut self.b]
            .into_iter()
            .chain(&mut self.points)
        {
            pt.x += dx;
            pt.y += dy;
        }
    }

    pub fn set_color(&mut self, color: u32) {
        self.style.color = color;
        if let Some(note) = &mut self.note {
            note.style.color = color;
        }
    }

    fn valid_group(&self) -> bool {
        self.note.as_deref().is_none_or(|note| {
            matches!(self.tool, Tool::Pen | Tool::Count)
                && note.tool == Tool::Text
                && note.style.color == self.style.color
                && note.note.is_none()
        })
    }

    pub fn valid(&self) -> bool {
        self.valid_group() && self.fits() && self.note.as_deref().is_none_or(Mark::fits)
    }

    fn fits(&self) -> bool {
        self.body_valid()
            && (self.tool != Tool::Text
                || self.text_box.is_none()
                || self.shaped().is_some_and(|layout| layout.fits))
    }

    fn body_valid(&self) -> bool {
        match self.tool {
            Tool::Arrow => self.a != self.b,
            Tool::Polyline => self.points.windows(2).any(|pair| pair[0] != pair[1]),
            Tool::Text => !self.text.trim().is_empty(),
            Tool::Pen | Tool::High | Tool::Count => true,
            _ => !self.points.is_empty() || (self.a.x != self.b.x && self.a.y != self.b.y),
        }
    }
    pub fn bounds(&self) -> Rect {
        let body = self.body_bounds();
        let Some(note) = self.note.as_deref().filter(|n| n.body_valid()) else {
            return body;
        };
        let label = note.body_bounds();
        let x = body.x.min(label.x);
        let y = body.y.min(label.y);
        Rect {
            x,
            y,
            w: body.right().max(label.right()) - x,
            h: body.bottom().max(label.bottom()) - y,
        }
    }

    pub fn body_bounds(&self) -> Rect {
        if self.tool == Tool::Text {
            return self.text_bounds().unwrap_or_else(|| self.area());
        }
        if self.tool == Tool::Count {
            return self.badge_bounds();
        }
        self.outline()
            .as_ref()
            .map(Rect::enclosing)
            .unwrap_or_else(|| self.area())
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    view: Rect,
    origin: Point,
}

impl Canvas<'_> {
    fn paint(&mut self, m: &Mark) -> Option<()> {
        if !m.body_valid() {
            return Some(());
        }
        let alpha = if m.tool == Tool::High {
            m.style.alpha
        } else {
            255
        };
        match m.tool {
            Tool::Mosaic | Tool::Blur | Tool::Cover => self.redact(m),
            Tool::Text => self.text(m),
            Tool::Count => self.badge(m),
            _ => self.fill(&m.outline()?, m.style.color, alpha),
        }?;
        if let Some(note) = m.note.as_deref().filter(|note| note.body_valid()) {
            self.text(note)?;
        }
        Some(())
    }

    fn fill(&mut self, path: &Path, color: u32, alpha: u8) -> Option<()> {
        // tiny-skia's first channel is red. Swapping the paint's red and blue
        // lets it composite directly into the DIB without converting the frame.
        let mut paint = Paint::default();
        let [b, g, r, _] = color.to_le_bytes();
        paint.set_color_rgba8(b, g, r, alpha);
        let mut pixmap = PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(self.pixels),
            self.view.w as u32,
            self.view.h as u32,
        )?;
        pixmap.fill_path(
            path,
            &paint,
            FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
        Some(())
    }
}

// Fixed-point interpolation with eight bits between parallel color channels.
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let lerp = |mask: u32| (((a & mask) * (256 - t) + (b & mask) * t) >> 8) & mask;
    0xff00_0000 | lerp(0xff00ff) | lerp(0x00ff00)
}
