use super::*;
use crate::overlay::geometry::constrained;

impl Scene<'_> {
    pub fn press(&mut self, p: Point, double: bool, color: u32) -> Result<Next, String> {
        self.pending = None;
        if self.stop_playback() {
            return Ok(Next::Stay);
        }
        // Windows compares button-down positions. A stroke that returns
        // to its starting point must never arm double-click completion.
        let double = double
            && self
                .click_origin
                .is_some_and(|at| at.close(p, self.monitor.px(5)));
        self.click_origin = Some(p);
        self.pointer = p;
        if let Some(action) = self.ink_prompt().and_then(|prompt| prompt.hit(p)) {
            self.click_origin = None;
            self.ink_action(action);
            return Ok(Next::Stay);
        }
        self.ink.begin(&self.board.doc);
        self.dirty = true;
        let highlighted = self.snap_target().filter(|r| r.contains(p));
        self.update_alt();
        self.monitor = Screen::at(self.desktop, p);
        if let Some(pick) = self.ui.pick.take() {
            if pick == Cmd::PickCopy {
                return Ok(Next::Color);
            }
            self.set(Param::Color(color & 0xffffff));
            if let Some(input) = &self.input {
                input.focus()
            }
            return Ok(Next::Stay);
        }
        if let Some(button) = self.at_button(p) {
            if !button.enabled {
                return Ok(Next::Stay);
            }
            let cmd = button.cmd;
            if cmd == Cmd::Extras
                && !matches!(button.face, crate::overlay::toolbar::Face::Option(..))
            {
                self.popup(cmd);
            } else if button.group && button.in_corner(p) {
                self.popup(cmd);
                if self.ui.menu.is_some() {
                    self.drag = Drag::Flyout
                }
            } else if cmd == Cmd::Speak
                && self.options.editor.record_mode == crate::config::editor::RecordMode::Hold
            {
                self.command(Cmd::Speak)?;
                if self.assist.recording() {
                    self.drag = Drag::Dictate;
                }
            } else if cmd == Cmd::Grip {
                self.drag = Drag::Bar {
                    offset: p.minus(self.panels[0].rect.pos()),
                };
            } else {
                self.drag = Drag::Button {
                    cmd,
                    since: Instant::now(),
                    group: button.group,
                };
            }
            return Ok(Next::Stay);
        }
        if self.ui.menu.take().is_some() {
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.over_panel(p) {
            return Ok(Next::Stay);
        }
        if self.processing.is_some() {
            self.toggle_processed(p);
            return Ok(Next::Stay);
        }
        if self.ui.pair.is_some() {
            self.discard_processed();
            return Ok(Next::Stay);
        }
        if let Some(layer) = self.reading.as_mut() {
            if self.board.crop().is_some_and(|area| area.contains(p)) {
                layer.click(p, double);
                self.drag = Drag::ReadText { start: p };
            } else {
                self.reading = None;
            }
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.review.take().is_some() {
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.assist.recording() {
            self.assist.stop();
            self.reflow();
            return Ok(Next::Stay);
        }
        if let Some(input) = self.input.as_mut() {
            let rect = Area::from(input.layout.bounds);
            if input.resizable(&self.board) {
                if let Some(handle) = Handle::at(rect, p, self.screen.px(7)) {
                    self.drag = Drag::TextSize {
                        at: p,
                        original: rect,
                        handle,
                    };
                    return Ok(Next::Stay);
                }
            }
            if let Some(at) = input.hit(p) {
                if double {
                    input.select(0, self.board.text().unwrap().text.encode_utf16().count());
                } else {
                    let start = if self.buttons.shift {
                        input.selection().0
                    } else {
                        at
                    };
                    input.select(start, at);
                    self.drag = Drag::TextSelection { start };
                }
                input.focus();
            } else if !self.assist.busy() {
                self.complete_text();
            }
            return Ok(Next::Stay);
        }
        let margin = self.monitor.px(4);
        if self.board.polyline() {
            if double {
                self.board.end_polyline();
            } else if self.board.crop().is_some_and(|r| r.contains(p)) {
                self.drag = Drag::Vertex {
                    start: p,
                    first: false,
                };
            }
            self.reflow();
            return Ok(Next::Stay);
        }
        self.snap();
        let crop = self.board.crop();
        if let Some(rect) = crop {
            let hit = rect
                .contains(p)
                .then(|| self.board.doc.hit(p.into(), margin))
                .flatten();
            // The text tool edits an existing label in place on the first
            // click. Switching back to the pointer is never required.
            if self.board.tools.id == ToolId::Text && !self.buttons.ctrl {
                if let Some(index) = hit.filter(|&index| {
                    let m = &self.board.doc.marks()[index];
                    m.tool == Tool::Text
                        || m.note
                            .as_ref()
                            .is_some_and(|n| Area::from(n.bounds()).contains(p))
                }) {
                    if self.board.edit_text(index) {
                        self.show_input()?;
                        if let Some(input) = &mut self.input {
                            let at = input.layout.hit(p.into());
                            input.select(at, at);
                            self.drag = Drag::TextSelection { start: at };
                        }
                        return Ok(Next::Stay);
                    }
                }
            }
            if double && rect.contains(p) {
                if let Some(index) = hit {
                    if self.board.edit_text(index) {
                        self.show_input()?;
                        return Ok(Next::Stay);
                    }
                }
                if hit.is_none() && self.options.double_copy {
                    self.drag = Drag::Double { full: false };
                    return Ok(Next::Stay);
                }
            }
            if let (Some(index), Some(grip)) = (self.board.focus, self.grip(p)) {
                self.board.begin_edit(index);
                self.drag = Drag::Transform { at: p, grip };
            } else if let Some(handle) = self.crop_handle(p) {
                self.drag = Drag::Resize {
                    at: p,
                    original: rect,
                    handle,
                };
                self.board.focus = None;
                self.start_hits = self.candidates.clone();
            } else if rect.contains(p) {
                let id = self.board.tools.id;
                if id == ToolId::Move || self.buttons.ctrl || down(VK_SPACE) {
                    if let Some(i) = hit.filter(|_| !down(VK_SPACE)) {
                        let m = &self.board.doc.marks()[i];
                        let note = m
                            .note
                            .as_deref()
                            .is_some_and(|n| Area::from(n.body_bounds()).contains(p));
                        self.board.begin_edit(i);
                        self.drag = Drag::Transform {
                            at: p,
                            grip: if note { Grip::Note } else { Grip::Move },
                        };
                    } else {
                        self.board.focus = None;
                        if !self.ui.pin {
                            self.drag = Drag::Move {
                                at: p,
                                original: rect,
                            };
                        }
                    }
                } else if id == ToolId::Erase {
                    if let Some(i) = hit {
                        self.board.doc.remove(i);
                        self.board.touch();
                    }
                } else {
                    self.board.begin(p, self.elapsed());
                    self.drag = if self.board.polyline() {
                        Drag::Vertex {
                            start: p,
                            first: true,
                        }
                    } else {
                        Drag::Stroke {
                            start: p,
                            last: p,
                            since: Instant::now(),
                            held: false,
                        }
                    };
                }
            } else if !self.ui.pin {
                self.start_crop(p, None);
            }
        } else if double && self.options.full_double && !self.buttons.alt {
            self.drag = Drag::Double { full: true };
        } else {
            self.start_crop(p, highlighted.or_else(|| self.snap_target()));
        }
        self.reflow();
        Ok(Next::Stay)
    }

    pub(super) fn start_crop(&mut self, p: Point, target: Option<Area>) {
        self.start_hits = self.candidates.clone();
        self.drag = Drag::Crop { at: p, target };
        self.board.focus = None;
        self.ui.moved = None;
    }

    fn popup(&mut self, id: Cmd) {
        self.ui.menu = if self.ui.menu == Some(id) {
            None
        } else {
            Some(id)
        };
        self.drag = Drag::Idle;
        self.reflow();
    }

    pub fn right(&mut self, p: Point) -> Result<Next, String> {
        if self.processing.is_some() {
            return Ok(self.escape());
        }
        if self.stop_playback() {
            return Ok(Next::Stay);
        }
        self.click_origin = None;
        self.pending = None;
        self.pointer = p;
        if let Some(button) = self.at_button(p) {
            if button.group {
                self.popup(button.cmd)
            }
            return Ok(Next::Stay);
        }
        if self.ui.menu.take().is_some() || self.ui.pick.take().is_some() {
            self.reflow();
            return Ok(Next::Stay);
        }
        if let Some(input) = &mut self.input {
            input.context_menu(p, &mut self.board);
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.board.polyline() {
            self.board.end_polyline();
            self.drag = Drag::Idle;
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.board.focus.take().is_some() {
            self.reflow();
            return Ok(Next::Stay);
        }
        Ok(self.escape())
    }

    pub fn move_to(&mut self, p: Point) {
        let previous = self.pointer;
        if let Some(prompt) = self.ink_prompt() {
            self.dirty |= prompt.hit(previous) != prompt.hit(p);
        }
        self.track_travel(p);
        self.pointer = self.bounds().clamp(p);
        self.monitor = Screen::at(self.desktop, p);
        self.update_alt();
        let hover = self.at_button(p).map(|b| b.cmd);
        if self.hint_until.is_some() && self.over_panel(previous) != self.over_panel(p) {
            self.dirty = true;
        }
        if self.hover != hover {
            self.hover = hover;
            self.hover_at = Instant::now();
            self.tip = false;
            self.dirty = true
        } else if hover.is_some()
            && self.light_at(previous) != self.light_at(p)
            && self.retained_toolbar().is_some()
        {
            self.dirty = true;
        }
        if self.ui.pick.is_some() {
            self.dirty = true;
            return;
        }
        let crop = self.board.crop();
        if crop.is_none()
            && self.screen != self.monitor
            && !matches!(self.drag, Drag::Button { .. })
        {
            self.screen = self.monitor;
            self.reflow();
        }
        if self.snapping() || !self.candidates.is_empty() {
            self.snap();
        }
        let threshold = self.monitor.px(3);
        let point = crop.map_or(p, |r| r.clamp(p));
        match self.drag {
            Drag::Idle => {
                if self.board.polyline() && !self.over_panel(p) {
                    self.board.preview_vertex(point, self.buttons.shift);
                    self.dirty = true;
                }
                if crop.is_none() {
                    self.dirty |= previous != p
                }
                return;
            }
            Drag::Button { .. } | Drag::Flyout | Drag::Double { .. } | Drag::Dictate => return,
            Drag::ReadText { start } => {
                if !start.close(p, threshold) {
                    if let Some(layer) = self.reading.as_mut() {
                        layer.drag(start, point);
                        self.dirty = true;
                    }
                }
            }
            Drag::Bar { offset } => {
                self.ui.moved = Some(p.minus(offset));
                self.screen = self.monitor;
                self.reflow();
            }
            Drag::Crop { at, .. } => {
                let empty = Vec::new();
                let mut candidates = if self.snapping() {
                    self.start_hits.clone()
                } else {
                    empty
                };
                if self.snapping() {
                    candidates.extend(&self.candidates)
                }
                self.preview = if at.close(p, threshold) {
                    None
                } else {
                    constrained(
                        self.bounds(),
                        at,
                        p,
                        self.buttons.shift,
                        &candidates,
                        self.monitor.px(7),
                    )
                };
            }
            Drag::Move { at, original } => {
                self.preview = Some(original.moved(p.minus(at), self.bounds()))
            }
            Drag::Resize {
                at,
                original,
                handle,
            } => {
                let target = if self.buttons.alt {
                    crate::overlay::geometry::snap_point(p, &self.candidates, self.monitor.px(7))
                } else {
                    p
                };
                self.preview = Some(handle.resize(
                    original,
                    target.minus(at),
                    self.bounds(),
                    self.buttons.shift,
                    1,
                ));
            }
            Drag::Transform { at, grip } => self.transform(at, p, grip),
            Drag::Stroke {
                start,
                last,
                since: _,
                held,
            } => {
                if !held && !last.close(p, threshold) {
                    self.drag = Drag::Stroke {
                        start,
                        last: p,
                        since: Instant::now(),
                        held: false,
                    };
                }
                if self.buttons.shift {
                    self.ink_start = None;
                }
                self.board.drag(point, self.buttons.shift);
            }
            Drag::Vertex { .. } => self.board.preview_vertex(point, self.buttons.shift),
            Drag::TextSelection { start } => {
                if let Some(input) = &mut self.input {
                    let at = if self.board.editing_caption() {
                        p
                    } else {
                        point
                    };
                    let pos = input.layout.hit(at.into());
                    input.select(start, pos);
                }
            }
            Drag::TextSize {
                at,
                original,
                handle,
            } => {
                let rect = handle.resize(original, p.minus(at), crop.unwrap(), false, 16);
                if let (Some(d), Some(input)) = (&mut self.board.draft, &mut self.input) {
                    let mark = d.label_mut();
                    mark.text_box = Some((rect.width, rect.height));
                    mark.a = rect.pos().into();
                    mark.style.font = rect.height.clamp(12, 256);
                    input.refresh_layout(mark);
                    self.board.touch();
                }
            }
        }
        self.dirty = true;
    }

    pub fn release(&mut self, p: Point) -> Result<Next, String> {
        if matches!(self.drag, Drag::Idle) {
            return Ok(Next::Stay);
        }
        self.move_to(p);
        let gesture = std::mem::take(&mut self.drag);
        match gesture {
            Drag::Dictate => self.assist.stop(),
            Drag::Flyout => {
                if let Some(cmd) = self
                    .at_button(p)
                    .filter(|b| {
                        b.enabled && matches!(b.face, crate::overlay::toolbar::Face::Option(..))
                    })
                    .map(|b| b.cmd)
                {
                    return self.command(cmd);
                }
                // A stationary long press leaves the menu open for a click.
            }
            Drag::Button { cmd, .. } => {
                if self.at_button(p).is_some_and(|b| b.cmd == cmd) {
                    return self.command(cmd);
                }
            }
            Drag::Double { full } => {
                if self.click_origin.is_none() {
                    return Ok(Next::Stay);
                }
                if full {
                    self.board.doc.set_crop(Some(self.bounds().into()));
                }
                return Ok(if full { Next::CopyOnly } else { Next::Done });
            }
            Drag::Crop { .. } | Drag::Move { .. } | Drag::Resize { .. } => {
                // A click selects exactly the target seen at mouse-down. The
                // actual drag preview takes precedence as soon as it exists.
                let click = if let Drag::Crop { at, target } = gesture {
                    target.filter(|_| at.close(p, self.monitor.px(3)))
                } else {
                    None
                };
                if let Some(area) = self.preview.take().or(click).or_else(|| self.snap_target()) {
                    self.commit_selection(area);
                    self.screen = self.monitor;
                    self.candidates.clear();
                }
            }
            Drag::Stroke { held, .. } => self.finish_stroke(held)?,
            Drag::Transform { .. } => self.board.commit(),
            Drag::Vertex { start, first } => {
                if !first || !start.close(p, self.screen.px(3)) {
                    let pt = self.board.crop().unwrap().clamp(p);
                    self.board.vertex(pt, self.buttons.shift);
                    if first {
                        self.board.end_polyline()
                    }
                }
            }
            Drag::TextSize { .. } => {
                if let Some(input) = &mut self.input {
                    input.restyle(&mut self.board);
                    if input.adjusting() {
                        self.complete_text();
                    }
                }
            }
            _ => {}
        }
        self.reflow();
        Ok(Next::Stay)
    }

    pub(super) fn hold_deadline(&self) -> Option<Instant> {
        match self.drag {
            Drag::Button {
                cmd,
                since,
                group: true,
            } if self.at_button(self.pointer).is_some_and(|b| b.cmd == cmd) => {
                Some(since + Duration::from_millis(430))
            }
            Drag::Stroke {
                since, held: false, ..
            } => {
                let id = self.board.tools.id;
                match (id, self.board.tools.variant(id)) {
                    (ToolId::Count, Variant::Voice) => Some(since + Duration::from_millis(280)),
                    (ToolId::Pen | ToolId::High | ToolId::Blur, Variant::Plain) => {
                        Some(since + Duration::from_secs(1))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn hold(&mut self) {
        if self.hold_deadline().is_none_or(|at| Instant::now() < at) {
            return;
        }
        match self.drag {
            Drag::Button { cmd, .. } => {
                self.ui.menu = Some(cmd);
                self.drag = Drag::Flyout;
                self.reflow();
            }
            Drag::Stroke {
                start,
                last,
                since,
                held: false,
            } => {
                if self.board.tools.id == ToolId::Count {
                    if let Err(msg) = self.assist.start(&self.options.editor.voice, "") {
                        self.notify(msg);
                    }
                } else {
                    self.board.straight();
                }
                self.drag = Drag::Stroke {
                    start,
                    last,
                    since,
                    held: true,
                };
                self.reflow();
            }
            _ => {}
        }
    }

    pub fn captured(&self) -> bool {
        !matches!(self.drag, Drag::Idle)
    }

    pub(super) fn track_travel(&mut self, p: Point) {
        if self
            .click_origin
            .is_some_and(|start| !start.close(p, self.monitor.px(4)))
        {
            self.click_origin = None;
        }
    }

    pub fn wheel(&mut self, delta: i32) {
        if self.snapping() && !self.candidates.is_empty() {
            self.snap_index = (self.snap_index as i32 + delta.signum())
                .rem_euclid(self.candidates.len() as i32) as usize;
            self.dirty = true;
        }
    }
}
