use super::*;
use crate::dialogs;

impl Scene<'_> {
    pub fn preselect(&mut self, key: u16, ctrl: bool) -> Result<Next, String> {
        // Before the first click Ctrl+A can already have created a crop.
        // Never let a subsequent undo or Enter reach the underlying editor.
        self.pending = None;
        if key == VK_ESCAPE {
            return Ok(self.escape());
        }
        if self.input.is_some() || !matches!(self.drag, Drag::Idle) {
            return Ok(Next::Stay);
        }
        if self.ui.pair.is_some() {
            if self.ui.menu.is_some() && matches!(key, VK_UP | VK_DOWN | VK_RETURN) {
                return self.menu_key(key);
            }
            if self.processing.is_none() {
                return if key == VK_RETURN {
                    self.command(Cmd::TranslateNow)
                } else {
                    Ok(Next::Stay)
                };
            }
        }
        if self.processing.is_some() {
            return self.process_key(key, ctrl);
        }
        if key == VK_A && ctrl && self.select_all_text() {
            return Ok(Next::Stay);
        }
        let selected = self.board.crop().is_some();
        match key {
            VK_C if !selected && !ctrl => self.pending = Some((key, Next::Color)),
            VK_C if selected && ctrl => {
                self.pending = Some((key, self.copy_action(Next::CopyOnly)))
            }
            VK_S if selected && ctrl => self.pending = Some((key, Next::Save)),
            VK_RETURN if selected => self.pending = Some((key, self.copy_action(Next::Done))),
            VK_Z if ctrl => return self.command(Cmd::Undo),
            VK_Y if ctrl => return self.command(Cmd::Redo),

            VK_A if ctrl => {
                self.commit_selection(self.bounds());
                self.screen = self.monitor;
                self.reflow();
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => self.nudge(key),
            _ => {}
        }
        Ok(Next::Stay)
    }
    pub fn redo(&mut self) -> Result<Next, String> {
        if self.input.as_ref().is_some_and(|edit| edit.composing()) {
            return Ok(Next::Stay);
        }
        self.command(Cmd::Redo)
    }

    pub(super) fn pointer_for(&self, crop: Area) -> Point {
        if crop.contains(self.pointer) {
            self.pointer
        } else {
            crop.center()
        }
    }

    pub(super) fn escape(&mut self) -> Next {
        // One press can dismiss only one transient state. In particular an IME
        // or text edit can never fall through to closing the capture.
        if self.stop_playback() {
            return Next::Stay;
        }
        if self.ink.dismiss() {
            self.dirty = true;
            return Next::Stay;
        }
        if self.ui.pair.is_some() {
            if self.ui.menu.take().is_none() {
                self.discard_processed();
            }
            self.reflow();
            return Next::Stay;
        }
        if self.processing.is_some() {
            self.discard_processed();
            return Next::Stay;
        }
        if self.ui.menu.take().is_some() || self.ui.pick.take().is_some() {
            if matches!(self.drag, Drag::Flyout) {
                self.drag = Drag::Idle;
            }
            self.reflow();
        } else if self.reading.take().is_some() {
            if matches!(self.drag, Drag::ReadText { .. }) {
                self.drag = Drag::Idle;
                unsafe {
                    if GetCapture() == self.owner {
                        ReleaseCapture();
                    }
                }
            }
            self.reflow();
        } else if self.review.take().is_some() {
            self.reflow();
        } else if self.assist.working() {
            self.assist.cancel();
            self.reflow();
        } else if self.input.is_some() {
            self.end_typing();
        } else if self.board.draft.is_some() || !matches!(self.drag, Drag::Idle) {
            self.board.cancel();
            self.preview = None;
            self.drag = Drag::Idle;
            unsafe {
                if GetCapture() == self.owner {
                    ReleaseCapture();
                }
            }
            self.reflow();
        } else if self.board.focus.take().is_some() {
            self.reflow();
        } else {
            return Next::Cancel;
        }
        Next::Stay
    }

    pub(super) fn set(&mut self, p: Param) {
        if let Param::Color(color) = p {
            crate::colors::remember_color(color);
        }
        self.board.set(p);
        if let Some(input) = self.input.as_mut() {
            input.restyle(&mut self.board);
            input.focus();
        }
        self.reflow();
    }

    pub(in crate::overlay) fn close_picker(&mut self, color: Option<u32>) {
        self.picker = None;
        if let Some(color) = color {
            self.set(Param::Color(color));
        } else if let Some(input) = &self.input {
            input.focus();
        }
        self.dirty = true;
    }

    fn start_translation(&mut self) -> Next {
        let pair = *self
            .ui
            .pair
            .get_or_insert_with(crate::plugins::LanguagePair::default_for_capture);
        self.reflow();
        if pair.source == pair.target {
            self.notify("原文与目标语言相同，请切换翻译方向");
            Next::Stay
        } else {
            Next::Read(crate::plugins::Kind::Translate)
        }
    }

    pub(super) fn command(&mut self, cmd: Cmd) -> Result<Next, String> {
        self.ink.reset();
        let previous_menu = self.ui.menu.take();
        self.notice = None;
        if self.ui.copy_text && matches!(cmd, Cmd::Done | Cmd::CopyNotes) {
            return Ok(Next::CopyText);
        }
        if let Some(mut pair) = self.ui.pair {
            match cmd {
                Cmd::Language(_) => {
                    self.ui.menu = (previous_menu != Some(cmd)).then_some(cmd);
                    self.reflow();
                    return Ok(Next::Stay);
                }
                Cmd::SetLanguage(source, code) => pair.set(source, code),
                Cmd::SwapLanguages => pair.swap(),
                Cmd::TranslateNow => return Ok(self.start_translation()),
                Cmd::Cancel => {
                    self.discard_processed();
                    return Ok(Next::Stay);
                }
                Cmd::ApplyResult => {
                    self.apply_processed();
                    return Ok(Next::Stay);
                }
                _ => return Ok(Next::Stay),
            }
            if self.ui.pair != Some(pair) {
                self.review = None;
                self.processing = None;
                self.ui.recognized = false;
                self.ui.pair = Some(pair);
            }
            self.reflow();
            return Ok(Next::Stay);
        }
        if self.processing.is_some() {
            match cmd {
                Cmd::Cancel => self.discard_processed(),
                Cmd::Done if self.ui.has_processed_image => return Ok(Next::CopyProcessed),
                Cmd::ApplyResult => self.apply_processed(),
                _ => {}
            }
            return Ok(Next::Stay);
        }
        let cmd = match cmd {
            Cmd::Recognize(kind)
                if self.selected_text().is_some() && self.ui.text_actions.contains(&kind) =>
            {
                Cmd::ProcessText(kind)
            }
            other => other,
        };
        if let Cmd::ProcessText(kind) = cmd {
            if self.ui.text_actions.contains(&kind) && self.selected_text().is_some() {
                if kind == crate::plugins::Kind::Translate {
                    return Ok(self.start_translation());
                } else {
                    return Ok(Next::Read(kind));
                }
            }
            return Ok(Next::Stay);
        }
        self.reading = None;
        self.review = None;
        if matches!(
            cmd,
            Cmd::Choose(_)
                | Cmd::Variant(..)
                | Cmd::Done
                | Cmd::Save
                | Cmd::Pin
                | Cmd::Play
                | Cmd::LiveSave
                | Cmd::Scroll
                | Cmd::Recognize(_)
        ) {
            if self.assist.working() {
                if self.assist.recording() {
                    self.assist.stop();
                }
                self.reflow();
                return Ok(Next::Stay);
            }
            if !self.complete_text() {
                return Ok(Next::Stay);
            }
            if self.board.polyline() {
                self.board.end_polyline()
            }
        }
        match cmd {
            Cmd::ProcessText(_) => unreachable!(),
            Cmd::Extras => {
                self.ui.menu = Some(Cmd::Extras);
            }
            Cmd::Play | Cmd::LiveSave => {
                if self.board.doc.has_replay() {
                    self.reflow();
                    return Ok(if cmd == Cmd::Play {
                        Next::Play
                    } else {
                        Next::LiveSave
                    });
                }
                self.notify("先添加标注或讲解");
            }
            Cmd::ToggleReplay => {
                self.ui.attach_replay = !self.ui.attach_replay;
            }
            Cmd::Recognize(crate::plugins::Kind::Translate) => {
                return Ok(self.start_translation());
            }
            Cmd::Language(_) | Cmd::SetLanguage(..) | Cmd::SwapLanguages | Cmd::TranslateNow => {}
            Cmd::Recognize(kind) => {
                self.reflow();
                return Ok(Next::Read(kind));
            }
            Cmd::Scroll => {
                if self.board.doc.marks().is_empty() && self.board.doc.caption().is_empty() {
                    return Ok(Next::Scroll);
                }
                self.notify("请在标注前启动长截图");
            }
            Cmd::Cancel => return Ok(Next::Cancel),
            Cmd::Done => return Ok(Next::Done),
            Cmd::Save => return Ok(Next::Save),
            Cmd::Pin => return Ok(Next::Pin),
            Cmd::Undo | Cmd::Redo => self.history(cmd == Cmd::Redo)?,
            Cmd::Clear => {
                self.board.doc.clear();
                self.board.focus = None;
                self.board.touch();
            }
            Cmd::Delete => self.board.delete(),
            Cmd::Choose(id) => {
                let variant = self.board.tools.variant(id);
                self.select_tool(id, variant);
            }
            Cmd::Variant(id, v) => self.select_tool(id, v),
            Cmd::Edit => {
                if let Some(i) = self.board.focus {
                    if self.board.edit_text(i) {
                        self.show_input()?
                    }
                }
            }
            Cmd::Set(p) => self.set(p),
            Cmd::PickInk | Cmd::PickCopy => {
                self.ui.pick = Some(cmd);
            }

            Cmd::Palette => {
                self.picker = Some(super::super::picker::Picker::new(
                    self.pointer,
                    Screen::at(self.desktop, self.pointer),
                    self.board.style().color,
                ));
                self.click_origin = None;
                self.pending = None;
                self.reflow();
                return Ok(Next::Stay);
            }
            Cmd::Font => {
                if let Some(name) = dialogs::font(self.owner, &self.board.style().face) {
                    self.board.set_face(name);
                    if let Some(input) = &mut self.input {
                        input.restyle(&mut self.board)
                    }
                }
            }
            Cmd::Agent(task) => self.run_agent(task)?,
            Cmd::Stop => self.assist.stop(),
            Cmd::CancelJob => self.assist.cancel(),
            Cmd::Speak
            | Cmd::ImportAudio
            | Cmd::Caption
            | Cmd::Review
            | Cmd::CopyNotes
            | Cmd::EndCaption => return self.caption_action(cmd),
            Cmd::Grip | Cmd::Size | Cmd::ApplyResult => {}
        }
        if let Some(input) = &self.input {
            input.focus()
        }
        self.reflow();
        Ok(Next::Stay)
    }

    fn nudge(&mut self, key: u16) {
        if self.reading.is_some() {
            return;
        }
        let step = if self.buttons.ctrl { 10 } else { 1 };
        let delta = match key {
            VK_LEFT => Point(-step, 0),
            VK_RIGHT => Point(step, 0),
            VK_DOWN => Point(0, step),
            _ => Point(0, -step),
        };
        if self.board.crop().is_none() || self.ui.pick.is_some() {
            let p = self.bounds().clamp(self.pointer.offset(delta.0, delta.1));
            self.pointer = p;
            unsafe {
                SetCursorPos(self.desktop.x + p.0, self.desktop.y + p.1);
            }
        } else if let Some(index) = self.board.focus {
            let mut mark = self.board.doc.marks()[index].clone();
            mark.translate(delta.0, delta.1);
            self.board.doc.replace(index, mark);
            self.board.touch();
        } else if !self.ui.pin {
            let area = self.board.crop().unwrap();
            let next = if self.buttons.shift {
                Handle::Se.resize(area, delta, self.bounds(), false, 1)
            } else {
                area.moved(delta, self.bounds())
            };
            self.board.doc.set_crop(Some(next.into()));
            self.screen = Screen::at(self.desktop, self.pointer_for(next));
        }
        self.reflow();
    }

    pub(super) fn menu_key(&mut self, key: u16) -> Result<Next, String> {
        let Some(menu) = self.panels.last() else {
            return Ok(Next::Stay);
        };
        let Some(index) = menu
            .items
            .iter()
            .position(|b| Some(b.cmd) == self.hover)
            .or_else(|| menu.items.iter().position(|b| b.selected))
        else {
            return Ok(Next::Stay);
        };
        if key == VK_RETURN {
            let cmd = menu.items[index].cmd;
            if menu.items[index].enabled
                && matches!(
                    menu.items[index].face,
                    crate::overlay::toolbar::Face::Option(..)
                )
            {
                self.drag = Drag::Idle;
                return self.command(cmd);
            }
        } else {
            let n = menu.items.len();
            let delta = if key == VK_UP { n - 1 } else { 1 };
            self.hover = Some(menu.items[(index + delta) % n].cmd);
            self.dirty = true;
        }
        Ok(Next::Stay)
    }

    pub fn key(&mut self, key: u16, repeat: bool) -> Result<Next, String> {
        self.click_origin = None;
        if self.stop_playback() {
            return Ok(Next::Stay);
        }
        self.modifiers();
        if repeat && !matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_BACK) {
            return Ok(Next::Stay);
        }
        self.pending = None;
        if key == VK_ESCAPE {
            return Ok(self.escape());
        }
        if self.ui.pair.is_some() {
            if self.ui.menu.is_some() && matches!(key, VK_UP | VK_DOWN | VK_RETURN) {
                return self.menu_key(key);
            }
            if self.processing.is_none() {
                return if key == VK_RETURN {
                    self.command(Cmd::TranslateNow)
                } else {
                    Ok(Next::Stay)
                };
            }
        }
        if self.processing.is_some() {
            return self.process_key(key, unsafe { GetKeyState(VK_CONTROL as i32) < 0 });
        }
        if self.ui.menu.is_some() && matches!(key, VK_UP | VK_DOWN | VK_RETURN) {
            return self.menu_key(key);
        }
        if self.ui.copy_text && key == VK_C && unsafe { GetKeyState(VK_CONTROL as i32) < 0 } {
            self.pending = Some((key, Next::CopyText));
            return Ok(Next::Stay);
        }
        if self.review.is_some() && !matches!(key, VK_RETURN | VK_CONTROL) {
            self.review = None;
            self.reflow();
        }
        if key == VK_MENU || key == VK_SHIFT {
            self.snap();
            if !matches!(self.drag, Drag::Idle) {
                self.move_to(self.pointer);
            }
            return Ok(Next::Stay);
        }
        // Read modifiers for this particular message, including fast taps
        // whose key-up may already have arrived in the raw keyboard state.
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
        if ctrl && matches!(key, VK_Z | VK_Y) {
            return self.command(if key == VK_Y || shift {
                Cmd::Redo
            } else {
                Cmd::Undo
            });
        }
        if let Some(input) = &self.input {
            if key == VK_RETURN && input.adjusting() {
                input.focus();
                self.dirty = true;
            }
            return Ok(Next::Stay);
        }
        if !matches!(self.drag, Drag::Idle) {
            return Ok(Next::Stay);
        }
        if key == VK_F2 && !ctrl && !shift && !self.buttons.alt && self.ink_prompt().is_some() {
            self.ink_action(crate::overlay::paint::InkAction::Convert);
            return Ok(Next::Stay);
        }
        if key != VK_CONTROL {
            self.dirty |= self.ink.dismiss();
        }
        if self.board.polyline() {
            match key {
                VK_RETURN => self.board.end_polyline(),
                VK_BACK | VK_DELETE => self.board.undo(),
                _ => {}
            }
            self.reflow();
            return Ok(Next::Stay);
        }
        if ctrl && key == VK_A && self.select_all_text() {
            return Ok(Next::Stay);
        }
        if matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
            self.nudge(key);
        } else if ctrl && key == VK_A && !self.ui.pin {
            self.commit_selection(self.bounds());
            self.board.focus = None;
            self.screen = self.monitor;
            self.ui.moved = None;
            self.reflow();
        } else if self.board.crop().is_none() {
            if key == VK_C && !ctrl {
                self.pending = Some((key, Next::Color));
                return Ok(Next::Stay);
            }
            if key == VK_RETURN {
                if let Some(r) = self.snap_target() {
                    self.commit_selection(r);
                    self.reflow();
                }
            }
        } else if !self.buttons.alt {
            match key {
                VK_C if ctrl => self.pending = Some((key, self.copy_action(Next::CopyOnly))),
                VK_S if ctrl => self.pending = Some((key, Next::Save)),
                VK_RETURN => self.pending = Some((key, self.copy_action(Next::Done))),
                VK_DELETE | VK_BACK => return self.command(Cmd::Delete),
                VK_TAB if !ctrl => {
                    self.ui.hidden = !self.ui.hidden;
                    self.reflow();
                }
                VK_SPACE if !ctrl => {
                    self.ui.hidden = true;
                    self.reflow();
                }
                _ if !ctrl && !shift => {
                    if let Some((&id, _)) = self
                        .options
                        .editor
                        .toolkeys
                        .iter()
                        .find(|(_, c)| **c as u16 == key)
                    {
                        return self.command(Cmd::Choose(id));
                    }
                }
                _ => {}
            }
        }
        Ok(Next::Stay)
    }

    pub fn key_up(&mut self, key: u16) -> Next {
        self.modifiers();
        // Leave focus on the overlay until the physical key is released.
        // Enter used in text editing or a polyline never arms this path.
        if let Some((pressed, next)) = self.pending {
            if pressed == key {
                self.pending = None;
                return next;
            }
        }
        if key == VK_SPACE {
            self.ui.hidden = false;
            self.reflow();
        }
        if key == VK_MENU || key == VK_SHIFT {
            self.snap();
            if !matches!(self.drag, Drag::Idle) {
                self.move_to(self.pointer);
            }
        }
        Next::Stay
    }
}
