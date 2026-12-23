use super::*;
use crate::markup::TextLayout;

impl Draft {
    fn label(&self) -> &Mark {
        self.mark.note.as_deref().unwrap_or(&self.mark)
    }
    pub(in crate::overlay) fn label_mut(&mut self) -> &mut Mark {
        match &mut self.mark {
            Mark {
                note: Some(label), ..
            } => label,
            plain => plain,
        }
    }
}

impl Board {
    pub fn text(&self) -> Option<&Mark> {
        self.draft.as_ref().filter(|d| d.writing).map(Draft::label)
    }

    pub fn start_text(&mut self, ms: u64) {
        let Some(crop) = self.crop() else { return };
        let Some(d) = self.draft.as_mut() else { return };
        if d.replace.is_none() {
            if d.mark.tool == Tool::Text {
                let a = d.mark.a.into();
                let p = d.mark.b.into();
                if let Some(rect) = crop.drag(a, p).filter(|r| r.width >= 14 && r.height >= 12) {
                    d.mark.a = rect.pos().into();
                    d.mark.fixed = true;
                    d.mark.text_box = Some((rect.width, rect.height));
                    // A dragged frame asks for automatic sizing. The user's
                    // click-to-type size stays intact for the next free label.
                    d.mark.style.font = rect.height.clamp(12, 256);
                }
            } else {
                d.mark.close_loop();
                let mut style = self.tools.text_style().clone();
                style.color = d.mark.style.color;
                let bounds: Area = d.mark.body_bounds().into();
                let target = note_room(crop, bounds, style.font, self.doc.marks());
                let mut label = Mark::new(Tool::Text, target.pos().into(), &style, ms);
                label.text_box = Some((target.width, target.height));
                d.mark.note = Some(Box::new(label));
            }
        }
        d.writing = true;
        self.touch();
        self.keep_text_inside();
    }

    /// Re-open just the textual part of a group, keeping its original layer.
    pub fn edit_text(&mut self, i: usize) -> bool {
        let Some(m) = self.doc.marks().get(i) else {
            return false;
        };
        if m.tool != Tool::Text && m.note.is_none() {
            return false;
        }
        self.begin_edit(i);
        self.start_text(0);
        true
    }

    pub fn add_audio(&mut self, audio: Option<std::sync::Arc<[i16]>>) -> bool {
        let Some(samples) = audio else { return true };
        let Some(draft) = self.draft.as_mut().filter(|d| d.writing) else {
            return false;
        };
        let label = draft.label_mut();
        label.audio = match &label.audio {
            None => Some(samples),
            Some(prior) => {
                if prior.len() + samples.len() > crate::voice::MAX_REPLAY_SAMPLES {
                    return false;
                }
                Some([prior.as_ref(), samples.as_ref()].concat().into())
            }
        };
        true
    }

    pub fn update_text(&mut self, text: String) {
        if let Some(d) = self.draft.as_mut().filter(|d| d.writing) {
            if text.trim().is_empty() {
                d.label_mut().audio = None;
            }
            d.label_mut().text = text;
            self.keep_text_inside();
            self.touch();
        }
    }

    pub fn keep_text_inside(&mut self) {
        if self.editing_caption() {
            return;
        }
        let Some(crop) = self.crop() else { return };
        let Some(d) = self.draft.as_mut().filter(|d| d.writing) else {
            return;
        };
        let item = d.label_mut();
        let Some(layout) = item.text_layout() else {
            return;
        };
        let rect: Area = layout.bounds.into();
        let pos = rect.moved(Point(0, 0), crop).pos();
        item.translate(pos.0 - rect.x, pos.1 - rect.y);
    }

    pub fn text_fits(&self) -> bool {
        self.text()
            .is_none_or(|m| m.text_layout().is_some_and(|l| self.layout_fits(&l)))
    }

    pub fn layout_fits(&self, layout: &TextLayout) -> bool {
        if self.editing_caption() {
            return layout.fits;
        }
        if self.text().is_none_or(|m| m.text.trim().is_empty()) {
            return true;
        }
        let bounds: Area = layout.bounds.into();
        layout.fits && self.crop().and_then(|r| r.intersection(bounds)) == Some(bounds)
    }

    pub fn editing_caption(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.caption)
    }

    pub fn commit_text(&mut self) -> bool {
        if self.editing_caption() {
            let text = self.text().unwrap().text.trim().to_owned();
            if self.draft.as_ref().is_some_and(|d| d.brief) {
                self.cancel();
                self.doc.set_brief(text);
                return true;
            }
            let audio = self
                .text()
                .and_then(|m| m.audio.clone())
                .filter(|_| !text.is_empty());
            self.cancel();
            self.doc.set_caption(text, audio);
            return true;
        }
        if !self.text_fits() && self.text().is_some_and(|m| m.text_box.is_some()) {
            return false;
        }
        if let Some(d) = &mut self.draft {
            if d.label().text.trim().is_empty() {
                if d.mark.note.is_some() {
                    d.mark.note = None;
                } else {
                    let replace = d.replace;
                    self.cancel();
                    if let Some(i) = replace {
                        self.doc.remove(i);
                    }
                    self.focus = None;
                    return true;
                }
            }
        }
        self.commit();
        true
    }
}

/// Prefer the right-hand side. Otherwise find the largest usable region
/// without overlapping the mark. Tiny crops still retain the whole input.
fn note_room(crop: Area, body: Area, font: i32, marks: &[Mark]) -> Area {
    let gap = (font / 3).max(6);
    let h = (font * 5).min(crop.height);
    let w = (font * 15)
        .min((crop.width * 3 / 5).max(font * 7))
        .min(crop.width);
    let y = body.y.clamp(crop.y, crop.bottom() - h);
    let x = body.x.clamp(crop.x, crop.right() - w);
    let right = crop.right() - body.right() - gap;
    let left = body.x - crop.x - gap;
    let below = crop.bottom() - body.bottom() - gap;
    let above = body.y - crop.y - gap;
    let rooms = [
        Area::new(body.right() + gap, y, right.min(w), h),
        Area::new(body.x - gap - left.min(w), y, left.min(w), h),
        Area::new(x, body.bottom() + gap, w, below.min(h)),
        Area::new(x, body.y - gap - above.min(h), w, above.min(h)),
    ];
    // Choose once, before typing starts. Keep the caret still even if the
    // label grows. Avoid placing a whole text box over an earlier annotation.
    let obstacles: Vec<Area> = marks
        .iter()
        .flat_map(|m| {
            std::iter::once(m.body_bounds()).chain(m.note.as_deref().map(Mark::body_bounds))
        })
        .map(|r| Area::from(r).inset(-gap / 2))
        .collect();
    let mut candidates = Vec::new();
    for room in rooms {
        if let Some(room) = room.intersection(crop) {
            candidates.push(room);
        }
    }
    if let Some(&clear) = candidates.iter().find(|r| {
        r.width >= font * 4
            && r.height >= font * 2
            && obstacles
                .iter()
                .all(|other| r.intersection(*other).is_none())
    }) {
        return clear;
    }
    for block in &obstacles {
        for r in &mut candidates {
            if let Some(cut) = block.intersection(*r) {
                let pieces = [
                    Area::new(r.x, r.y, cut.x - r.x, r.height),
                    Area::new(r.x, r.y, r.width, cut.y - r.y),
                    Area::new(cut.right(), r.y, r.right() - cut.right(), r.height),
                    Area::new(r.x, cut.bottom(), r.width, r.bottom() - cut.bottom()),
                ];
                *r = pieces
                    .into_iter()
                    .max_by_key(|p| p.width * p.height)
                    .unwrap();
            }
        }
    }
    if let Some(clear) = candidates
        .into_iter()
        .filter(|r| r.width >= font * 3 && r.height >= font * 3 / 2)
        .max_by_key(|r| r.width * r.height)
    {
        return clear;
    }
    rooms
        .into_iter()
        .find(|r| r.width >= font * 4 && r.height >= font * 2)
        .or_else(|| {
            rooms
                .into_iter()
                .filter(|r| r.width >= font * 2 && r.height >= font)
                .max_by_key(|r| r.width * r.height)
        })
        .unwrap_or_else(|| crop.fit(body.x + gap, body.y + gap, w, h))
}
