//! Keys and toolbar buttons follow one timeline. An uncommitted text box
//! can be stepped across without retaining an HWND, a recorder or any pixels.
use super::*;

impl Scene<'_> {
    fn can_reopen(&self) -> bool {
        self.board.draft.is_none()
            && self
                .undone_text
                .as_ref()
                .is_some_and(|u| u.position == self.board.doc.history_point())
    }

    pub(super) fn history_buttons(&mut self) {
        let reopen = self.can_reopen();
        for button in self.panels.iter_mut().flat_map(|p| &mut p.items) {
            match (button.cmd, self.input.as_ref()) {
                (Cmd::Undo, Some(input)) => {
                    button.enabled = input.can_step(false) || input.history.at_start()
                }
                (Cmd::Redo, Some(input)) => button.enabled = input.can_step(true),
                (Cmd::Redo, None) => button.enabled |= reopen,
                _ => {}
            }
        }
    }

    pub(super) fn suspend_text(&mut self) {
        if let (Some(draft), Some(input)) = (self.board.draft.take(), self.input.take()) {
            self.undone_text = Some(UndoneText {
                position: self.board.doc.history_point(),
                draft,
                history: input.history.clone(),
            });
            self.board.focus = None;
            self.board.touch();
        }
    }

    fn reopen_text(&mut self) -> Result<(), String> {
        let Some(undone) = self.undone_text.take() else {
            return Ok(());
        };
        self.board.focus = undone.draft.replace;
        self.board.draft = Some(undone.draft);
        self.board.touch();
        self.show_input()?;
        if let Some(input) = &mut self.input {
            input.restore(undone.history);
        }
        Ok(())
    }

    pub(super) fn history(&mut self, redo: bool) -> Result<(), String> {
        self.assist.cancel();
        let stopped = std::mem::take(&mut self.drag);
        if !matches!(stopped, Drag::Idle) {
            unsafe {
                if !self.owner.is_null() && GetCapture() == self.owner {
                    ReleaseCapture();
                }
            }
        }
        self.preview = None;
        match stopped {
            // A live drag is a preview, not a committed operation. Releasing
            // the button afterwards cannot reapply the discarded geometry.
            Drag::Crop { .. } | Drag::Move { .. } | Drag::Resize { .. } | Drag::Double { .. } => {
                return Ok(())
            }
            Drag::Transform { .. } | Drag::Stroke { .. } => {
                self.board.cancel();
                return Ok(());
            }
            Drag::TextSize { .. } => {
                if let Some(input) = &mut self.input {
                    input.restyle(&mut self.board);
                }
            }
            _ => {}
        }

        if let Some(input) = &mut self.input {
            if !input.step(&mut self.board, redo) && !redo && input.history.at_start() {
                self.suspend_text();
            }
        } else if redo && self.can_reopen() {
            self.reopen_text()?;
        } else {
            if redo {
                self.board.redo()
            } else {
                self.board.undo()
            }
            if let Some(crop) = self.board.crop() {
                self.screen = Screen::at(self.desktop, self.pointer_for(crop));
            } else {
                self.ui.moved = None;
                self.screen = self.monitor;
                self.board.choose(ToolId::Move, Variant::Plain)
            }
        }
        Ok(())
    }
}
