//! One visibility rule for clipboard text, audio, timeline and replay.
use super::{Doc, Mark, Tool};

impl Mark {
    pub(super) fn protects_pixels(&self) -> bool {
        matches!(self.tool, Tool::Blur | Tool::Mosaic | Tool::Cover)
            || (self.style.fill && matches!(self.tool, Tool::Rect | Tool::Ellipse))
    }
    pub(super) fn label(&self) -> Option<&Mark> {
        if self.tool == Tool::Text {
            Some(self)
        } else {
            self.note.as_deref()
        }
    }
}

impl Doc {
    pub fn draft_items(&self) -> Vec<(String, String)> {
        if self.crop().is_none() {
            return vec![];
        }
        let mut items = Vec::new();
        if !self.caption().trim().is_empty() {
            items.push(("caption".into(), self.caption().trim().into()));
        }
        for (i, mark) in self.marks().iter().enumerate() {
            if self.visible_note(i).is_some() {
                if let Some(label) = mark.label() {
                    items.push((format!("a{}", i + 1), label.text.trim().to_owned()));
                }
            }
        }
        items
    }

    pub fn raw_notes(&self) -> String {
        if self.crop().is_none() {
            return String::new();
        }
        let caption = self.caption().trim();
        (!caption.is_empty())
            .then(|| caption.to_owned())
            .into_iter()
            .chain((0..self.marks().len()).filter_map(|index| self.visible_note(index)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn visible_note(&self, index: usize) -> Option<String> {
        let crop = self.crop()?;
        let mark = self.marks().get(index)?;
        let label = mark.label()?;
        let text = label.text.trim();
        let rect = label.body_bounds();
        let subject = mark.body_bounds();
        // Even partial coverage of a label or its marker can hide private text.
        if text.is_empty()
            || rect.intersect(crop) != Some(rect)
            || subject.intersect(crop).is_none()
            || self.marks()[index + 1..]
                .iter()
                .filter(|later| later.protects_pixels())
                .any(|later| {
                    let covered = later.body_bounds();
                    covered.intersect(rect).is_some() || covered.intersect(subject).is_some()
                })
        {
            return None;
        }
        let prefix = match mark.tool {
            Tool::Count if mark.style.letters => format!(
                "{}. ",
                char::from(b'A' + (mark.n.saturating_sub(1) % 26) as u8)
            ),
            Tool::Count if (1..=20).contains(&mark.n) => {
                format!("{} ", char::from_u32(0x2460 + mark.n - 1).unwrap())
            }
            Tool::Count => format!("{}. ", mark.n),
            Tool::Pen => "◯ ".to_owned(),
            _ => String::new(),
        };
        Some(format!("{prefix}{text}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::{Point, Rect, Style};
    fn text(value: &str, x: i32, y: i32) -> Mark {
        let mut m = Mark::new(Tool::Text, Point { x, y }, &Style::default(), 100);
        m.text = value.into();
        m
    }
    #[test]
    fn draft_reflects_edits_undo_redaction_and_crop() {
        let mut doc = Doc::default();
        doc.set_crop(Some(Rect {
            x: 0,
            y: 0,
            w: 900,
            h: 640,
        }));
        doc.set_caption("整体说明".into(), None);
        let mut number = Mark::new(Tool::Count, Point { x: 60, y: 68 }, &Style::default(), 15);
        number.note = Some(Box::new(text("右移 16px", 100, 40)));
        doc.add(number);
        doc.add(text("稍后遮挡", 210, 311));
        assert_eq!(doc.notes(), "整体说明\n① 右移 16px\n稍后遮挡");
        let raw = doc.notes();
        assert_eq!(doc.draft_items().len(), 3);
        doc.set_brief("1. 右移 16px\n2. 稍后遮挡".into());
        assert_eq!(doc.notes(), "1. 右移 16px\n2. 稍后遮挡");
        doc.undo();
        assert_eq!(doc.notes(), raw);
        doc.redo();
        let mut mask = Mark::new(
            Tool::Mosaic,
            Point { x: 211, y: 312 },
            &Style::default(),
            240,
        );
        mask.straight();
        mask.drag(Point { x: 389, y: 349 }, false);
        doc.add(mask);
        assert_eq!(doc.draft_items().len(), 2);
        assert_eq!(doc.notes(), "整体说明\n① 右移 16px");
        doc.set_crop(Some(Rect {
            x: 151,
            y: 22,
            w: 500,
            h: 390,
        }));
        assert_eq!(doc.notes(), "整体说明");
        doc.undo();
        doc.remove(0);
        assert_eq!(doc.notes(), "整体说明");
        doc.undo();
        assert!(doc.notes().contains("16px"));
        doc.set_caption("补充".into(), None);
        doc.undo();
        assert_eq!(doc.caption(), "整体说明");
        doc.redo();
        assert_eq!(doc.caption(), "补充");
    }
}
