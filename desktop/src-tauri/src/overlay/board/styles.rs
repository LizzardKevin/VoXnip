use super::*;
use crate::markup::{Arrow, Smooth};
use std::{borrow::Cow, collections::BTreeMap};

/// Settings for the next mark are kept separately from previously drawn ink.
pub struct Tools {
    pub id: ToolId,
    pub palette: [u32; 6],
    mask: Tool,
    cycle_from: Option<usize>,
    pub(super) next_note_ink: Option<u32>,
    choices: BTreeMap<ToolId, Variant>,
    styles: BTreeMap<ToolId, Style>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    Color(u32),
    Width(i32),
    Arrow(Arrow),
    Mask(Tool),
    Size(i32),
    Fill,
    Round,
    Dash,
    Bold,
    Stroke,
    Background,
    Letters,
}

impl Tools {
    pub fn new(p: &Editor, accent: u32) -> Self {
        let palette = p.palette(accent);
        let style = Style {
            color: palette[p.ink],
            width: p.thick,
            arrow: match p.arrow.as_str() {
                "open" => Arrow::Open,
                "double" => Arrow::Double,
                "dash" => Arrow::Dash,
                _ => Arrow::Solid,
            },
            smooth: match p.smooth.as_str() {
                "off" => Smooth::Off,
                "strong" => Smooth::Strong,
                _ => Smooth::Light,
            },
            dash: p.dash,
            round: p.round,
            fill: p.fill,
            font: p.font,
            face: p.face.clone(),
            letters: p.letters,
            bold: p.bold,
            stroke: p.stroke,
            background: p.background,
            alpha: (p.opacity as u32 * 255 / 100) as u8,
        };
        let mut styles = BTreeMap::new();
        for id in p.order {
            let mut item = style.clone();
            match id {
                ToolId::High => item.width = 26,
                ToolId::Blur => item.width = p.mask_size,
                ToolId::Count => item.fill = true,
                _ => {}
            }
            styles.insert(id, item);
        }
        let mask = match p.mask.as_str() {
            "blur" => Tool::Blur,
            "cover" => Tool::Cover,
            _ => Tool::Mosaic,
        };
        Self {
            id: ToolId::Move,
            palette,
            mask,
            cycle_from: p.cycle_note_colors.then_some(p.ink),
            next_note_ink: None,
            choices: BTreeMap::from(p.tool_variants.entries()),
            styles,
        }
    }

    pub fn select(&mut self, id: ToolId, variant: Variant) {
        self.id = id;
        self.choices.insert(id, variant);
    }
    pub fn variant(&self, id: ToolId) -> Variant {
        self.choices.get(&id).copied().unwrap_or_default()
    }
    pub(super) fn is_callout(&self) -> bool {
        matches!(self.id, ToolId::Pen | ToolId::Count)
            && matches!(self.variant(self.id), Variant::Text | Variant::Voice)
    }

    // Derive the next swatch from committed groups, not a second undo stack.
    // Prefer unused colors, then the least recently used one. This also skips
    // duplicates when the user assigns the same color to two swatches.
    fn note_color(&self, marks: &[Mark]) -> Option<u32> {
        let start = self.cycle_from?;
        if !self.is_callout() {
            return None;
        }
        if let Some(ink) = self.next_note_ink {
            return Some(ink);
        }
        let palette = &self.palette;
        let last = marks.iter().rev().find(|m| m.callout);
        let first = last
            .and_then(|mark| palette.iter().position(|&c| c == mark.style.color))
            .map_or(start, |i| (i + 1) % palette.len());
        palette[first..]
            .iter()
            .chain(&palette[..first])
            .copied()
            .min_by_key(|color| {
                marks
                    .iter()
                    .rposition(|m| m.callout && m.style.color == *color)
            })
    }

    fn current(&self) -> &Style {
        &self.styles[&self.id]
    }
    pub fn text_style(&self) -> &Style {
        &self.styles[&ToolId::Text]
    }
    pub fn kind(&self) -> Tool {
        match self.id {
            ToolId::Arrow if self.variant(self.id) == Variant::Polyline => Tool::Polyline,
            ToolId::Arrow => Tool::Arrow,
            ToolId::Pen => Tool::Pen,
            ToolId::High => Tool::High,
            ToolId::Count => Tool::Count,
            ToolId::Rect => Tool::Rect,
            ToolId::Ellipse => Tool::Ellipse,
            ToolId::Text => Tool::Text,
            ToolId::Blur => self.mask,
            ToolId::Move | ToolId::Erase => unreachable!("指针和橡皮擦不能创建标注"),
        }
    }
}

impl Param {
    fn apply(self, s: &mut Style) {
        match self {
            Self::Color(c) => s.color = c,
            Self::Width(w) => s.width = w,
            Self::Arrow(a) => s.arrow = a,
            Self::Size(n) => s.font = n,
            Self::Fill => s.fill = !s.fill,
            Self::Round => s.round = !s.round,
            Self::Dash => s.dash = !s.dash,
            Self::Bold => s.bold = !s.bold,
            Self::Stroke => s.stroke = !s.stroke,
            Self::Background => s.background = !s.background,
            Self::Letters => s.letters = !s.letters,
            Self::Mask(_) => {}
        }
    }
    pub fn active(self, s: &Style, kind: Tool) -> bool {
        match self {
            Self::Color(c) => s.color == c,
            Self::Width(w) => s.width == w,
            Self::Arrow(a) => s.arrow == a,
            Self::Size(n) => s.font == n,
            Self::Fill => s.fill,
            Self::Round => s.round,
            Self::Dash => s.dash,
            Self::Bold => s.bold,
            Self::Stroke => s.stroke,
            Self::Background => s.background,
            Self::Letters => s.letters,
            Self::Mask(tool) => tool == kind,
        }
    }
}

impl Board {
    pub fn property_tool(&self) -> Option<Tool> {
        if self.text().is_some() {
            return Some(Tool::Text);
        }
        if let Some(m) = self.selected() {
            return Some(m.tool);
        }
        (!matches!(self.tools.id, ToolId::Move | ToolId::Erase)).then(|| self.tools.kind())
    }

    pub(in crate::overlay) fn next_style(&self) -> Cow<'_, Style> {
        let mut style = Cow::Borrowed(self.tools.current());
        if let Some(color) = self.tools.note_color(self.doc.marks()) {
            style.to_mut().color = color;
        }
        style
    }

    pub fn style(&self) -> Cow<'_, Style> {
        self.text()
            .or_else(|| self.selected())
            .or_else(|| self.showing())
            .map(|m| Cow::Borrowed(&m.style))
            .unwrap_or_else(|| self.next_style())
    }

    fn change_style(&mut self, apply: impl FnOnce(&mut Style), mask: Option<Tool>) {
        if let Some(d) = &mut self.draft {
            let target = if d.writing {
                d.label_mut()
            } else {
                &mut d.mark
            };
            apply(&mut target.style);
            let color = target.style.color;
            d.mark.set_color(color);
            if let Some(tool) = mask {
                d.mark.tool = tool;
            }
        } else if let Some(i) = self.focus {
            let mut selected = self.doc.marks()[i].clone();
            apply(&mut selected.style);
            selected.set_color(selected.style.color);
            if let Some(tool) = mask {
                selected.tool = tool
            }
            self.doc.replace(i, selected);
        } else {
            if let Some(tool) = mask {
                self.tools.mask = tool;
            }
            if let Some(style) = self.tools.styles.get_mut(&self.tools.id) {
                apply(style)
            }
        }
        self.touch();
    }
    pub fn set(&mut self, p: Param) {
        if let Param::Color(color) = p {
            if self.draft.is_none()
                && self.focus.is_none()
                && self.tools.is_callout()
                && self.tools.cycle_from.is_some()
            {
                self.tools.next_note_ink = Some(color);
                self.touch();
                return;
            }
        }
        let mask = match p {
            Param::Mask(tool) => Some(tool),
            _ => None,
        };
        self.change_style(|s| p.apply(s), mask);
    }
    pub fn set_face(&mut self, name: String) {
        self.change_style(|s| s.face = name, None);
    }
}
