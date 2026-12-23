//! Hit testing, resizing and movement of selected objects and their handles.
use super::*;

impl Scene<'_> {
    pub(super) fn grip(&self, p: Point) -> Option<Grip> {
        let mark = self.board.selected()?;
        let r = self.screen.px(7);
        match mark.tool {
            Tool::Polyline => {
                for (i, v) in mark.points.iter().enumerate() {
                    if p.close((*v).into(), r) {
                        return Some(Grip::Vertex(i));
                    }
                }
            }
            Tool::Arrow | Tool::Pen | Tool::High if mark.points.is_empty() => {
                if p.close(mark.a.into(), r) {
                    return Some(Grip::A);
                }
                if p.close(mark.b.into(), r) {
                    return Some(Grip::B);
                }
            }
            Tool::Text if mark.fixed => {
                let area = mark.body_bounds().into();
                if let Some(side) = Handle::at(area, p, r) {
                    return Some(Grip::TextFrame(side));
                }
            }
            Tool::Rect | Tool::Ellipse | Tool::Mosaic | Tool::Blur | Tool::Cover
                if mark.points.is_empty() =>
            {
                if let Some(side) = Handle::at(shape_bounds(mark), p, r) {
                    return Some(Grip::Resize(side));
                }
            }
            _ => {}
        }
        None
    }

    pub(super) fn crop_handle(&self, p: Point) -> Option<Handle> {
        let crop = self.board.crop()?;
        if self.ui.pin {
            return None;
        }
        // While drawing, leave the inside of a selection available for ink.
        if self.board.tools.id != ToolId::Move && crop.inset(2).contains(p) {
            return None;
        }
        Handle::at(crop, p, self.screen.px(7))
    }

    pub(super) fn transform(&mut self, at: Point, p: Point, grip: Grip) {
        let Some(crop) = self.board.crop() else {
            return;
        };
        let Some(draft) = &mut self.board.draft else {
            return;
        };
        let Some(i) = draft.replace else { return };
        let mut m = self.board.doc.marks()[i].clone();
        let Point(dx, dy) = p.minus(at);
        let edge = |pt: crate::markup::Point| crop.clamp(Point::from(pt).offset(dx, dy));
        match grip {
            Grip::Move => m.translate(dx, dy),
            Grip::Note => {
                if let Some(n) = m.note.as_mut() {
                    n.translate(dx, dy)
                }
            }
            Grip::A => m.a = edge(m.a).into(),
            Grip::B => m.drag(edge(m.b).into(), self.buttons.shift),
            Grip::Vertex(index) => {
                m.move_vertex(index, edge(m.points[index]).into());
            }
            Grip::Resize(side) => {
                let r = side.resize(shape_bounds(&m), Point(dx, dy), crop, self.buttons.shift, 1);
                m.a = r.pos().into();
                m.b = Point(r.right(), r.bottom()).into();
            }
            Grip::TextFrame(side) => {
                let r = side.resize(m.body_bounds().into(), Point(dx, dy), crop, false, 20);
                m.a = r.pos().into();
                m.text_box = Some((r.width, r.height));
                m.style.font = r.height.clamp(12, 256);
            }
        }
        draft.mark = m;
        self.board.touch();
    }

    pub(in crate::overlay) fn brush_tip(&self) -> Option<crate::overlay::graphics::cursor::Tip> {
        use crate::overlay::graphics::cursor::Tip;
        if !self.board.crop()?.contains(self.pointer)
            || self.ui.pick.is_some()
            || self.over_panel(self.pointer)
            || self.ui.pair.is_some()
            || self.processing.is_some()
            || self.review.is_some()
            || self.playback.is_some()
            || self.working.is_some()
            || !matches!(
                self.drag,
                Drag::Idle | Drag::Stroke { .. } | Drag::Vertex { .. }
            )
            || matches!(
                self.board.tools.id,
                ToolId::Move | ToolId::Erase | ToolId::Text
            )
        {
            return None;
        }
        let tool = self.board.tools.kind();
        let next = self.board.next_style();
        let style = self.board.showing().map_or(next.as_ref(), |m| &m.style);
        let mask = matches!(tool, Tool::Mosaic | Tool::Blur | Tool::Cover);
        let round = mask || tool == Tool::High;
        if mask && self.board.showing().is_some_and(|m| m.points.is_empty()) {
            return None;
        }
        Some(Tip {
            diameter: round.then(|| tool.brush_diameter(style.width)),
            color: (!mask && matches!(self.drag, Drag::Idle)).then_some(style.color),
            dpi: self.monitor.dpi,
        })
    }

    pub fn cursor(&self) -> *const u16 {
        if self.picker.is_some() || self.ring_active() {
            return IDC_ARROW;
        }
        if matches!(self.drag, Drag::Stroke { .. }) {
            return IDC_CROSS;
        }
        let p = self.pointer;
        if self.hover.is_some() {
            return IDC_HAND;
        }
        if self.ui.pick.is_some() {
            return IDC_CROSS;
        }
        if let Some(input) = &self.input {
            if input.resizable(&self.board) {
                if let Some(side) = Handle::at(input.layout.bounds.into(), p, self.screen.px(7)) {
                    return resize_cursor(side);
                }
            }
            return IDC_IBEAM;
        }
        if self.reading.is_some() && self.board.crop().is_some_and(|r| r.contains(p)) {
            return IDC_IBEAM;
        }
        if let Some(grip) = self.grip(p) {
            return match grip {
                Grip::Resize(handle) | Grip::TextFrame(handle) => resize_cursor(handle),
                _ => IDC_SIZEALL,
            };
        }
        if let Some(handle) = self.crop_handle(p) {
            return resize_cursor(handle);
        }
        if self.board.crop().is_some_and(|r| r.contains(p)) {
            match self.board.tools.id {
                ToolId::Text => return IDC_IBEAM,
                ToolId::Move => return IDC_SIZEALL,
                ToolId::Erase => return IDC_HAND,
                _ => {}
            }
        }
        IDC_CROSS
    }
}

fn resize_cursor(side: Handle) -> *const u16 {
    match side {
        Handle::N | Handle::S => IDC_SIZENS,
        Handle::E | Handle::W => IDC_SIZEWE,
        Handle::Nw | Handle::Se => IDC_SIZENWSE,
        Handle::Ne | Handle::Sw => IDC_SIZENESW,
    }
}

fn shape_bounds(m: &Mark) -> Area {
    let (a, b) = (m.a, m.b);
    Area::new(
        a.x.min(b.x),
        a.y.min(b.y),
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
    )
}
