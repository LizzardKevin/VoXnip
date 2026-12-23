//! A real EDIT child owns keyboard input, the IME and UTF-16 selection.
//! Its text is painted by the same DirectWrite layout as the final image.
mod history;
#[cfg(test)]
mod tests;
use super::{
    board::Board,
    layout::{Area, Point},
};
use crate::markup::{Mark, TextLayout};
use history::Snapshot;
pub(super) use history::TypingHistory;
use std::{ptr::null_mut, time::Instant};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{EM_GETSEL, EM_SETLIMITTEXT, EM_SETSEL},
            Input::{Ime::*, KeyboardAndMouse::*},
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKey {
    Pass,
    Undo,
    Redo,
    Finish,
    SelectAll,
    Vertical,
}

pub(super) enum Request {
    Stay,
    Finish,
    Undo,
    Redo,
}

fn route(key: u16, ctrl: bool, shift: bool, ime: bool) -> EditKey {
    if ime {
        return EditKey::Pass;
    }
    match (key, ctrl) {
        (VK_ESCAPE, _) | (VK_RETURN, true) => EditKey::Finish,
        (VK_A, true) => EditKey::SelectAll,
        (VK_Z, true) if !shift => EditKey::Undo,
        (VK_Y | VK_Z, true) => EditKey::Redo,
        (VK_UP | VK_DOWN | VK_HOME | VK_END, false) => EditKey::Vertical,
        _ => EditKey::Pass,
    }
}

fn windows_text(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(super) struct Input {
    pub hwnd: HWND,
    owner: HWND,
    pub history: TypingHistory,
    selected: (usize, usize),
    blink: Instant,
    pub layout: TextLayout,
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            if GetFocus() == self.hwnd {
                SetFocus(self.owner);
            }
            DestroyWindow(self.hwnd);
        }
    }
}

impl Input {
    pub fn create(owner: HWND, text: &Mark) -> Result<Self, String> {
        let layout = text.text_layout().ok_or("无法排版文字。")?;
        let end = text.text.encode_utf16().count();
        let content = wide(&text.text);
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                w!("EDIT"),
                content.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | (ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                GetModuleHandleW(null_mut()),
                null_mut(),
            );
            if hwnd.is_null() {
                return Err("无法打开文本框。".into());
            }
            ImmAssociateContextEx(hwnd, null_mut(), IACE_DEFAULT);
            let hidden = CreateRectRgn(0, 0, 0, 0);
            if !hidden.is_null() && SetWindowRgn(hwnd, hidden, 0) == 0 {
                DeleteObject(hidden);
            }
            SendMessageW(hwnd, EM_SETLIMITTEXT, 65535, 0);
            let mut input = Self {
                hwnd,
                owner,
                history: TypingHistory::new(Snapshot::from(text, (end, end))),
                selected: (end, end),
                blink: Instant::now(),
                layout,
            };
            input.focus();
            input.select(end, end);
            Ok(input)
        }
    }

    pub fn focus(&self) {
        unsafe {
            if GetFocus() != self.hwnd {
                SetFocus(self.hwnd);
                HideCaret(self.hwnd);
            }
        }
    }
    pub fn adjusting(&self) -> bool {
        unsafe { GetFocus() == self.owner }
    }
    pub fn resizable(&self, b: &Board) -> bool {
        if b.editing_caption() {
            return false;
        }
        b.text()
            .is_some_and(|m| m.fixed || m.text_box.is_some() && !self.layout.fits)
    }
    pub fn adjust_frame(&self) {
        unsafe {
            SetFocus(self.owner);
        }
    }
    pub fn composing(&self) -> bool {
        unsafe {
            let ime = ImmGetContext(self.hwnd);
            if ime.is_null() {
                return false;
            }
            let count = ImmGetCompositionStringW(ime, GCS_COMPSTR, null_mut(), 0);
            ImmReleaseContext(self.hwnd, ime);
            count > 0
        }
    }
    fn ime_position(&self) {
        let caret = self.layout.caret(self.selected.1);
        let line_h = self.layout.line_height;
        // Moving the clipped EDIT keeps the OS candidate popup adjacent to the
        // drawn caret on monitors with a negative screen origin as well.
        unsafe {
            SetWindowPos(
                self.hwnd,
                null_mut(),
                caret.x,
                caret.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let ime = ImmGetContext(self.hwnd);
            if !ime.is_null() {
                let point = POINT { x: 0, y: line_h };
                let form = CANDIDATEFORM {
                    dwIndex: 0,
                    dwStyle: CFS_CANDIDATEPOS,
                    ptCurrentPos: point,
                    ..Default::default()
                };
                ImmSetCandidateWindow(ime, &form);
                let comp = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: point,
                    ..Default::default()
                };
                ImmSetCompositionWindow(ime, &comp);
                ImmReleaseContext(self.hwnd, ime);
            }
        }
    }

    pub fn selection(&self) -> (usize, usize) {
        self.selected
    }
    pub fn caret_on(&self) -> bool {
        !self.adjusting() && self.blink.elapsed().as_millis() % 1000 < 555
    }
    pub fn next_blink(&self, now: Instant) -> Option<Instant> {
        if self.adjusting() || self.selected.0 != self.selected.1 {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.blink).as_millis() as u64;
        let period = elapsed / 1000 * 1000;
        let edge = if elapsed - period < 555 { 555 } else { 1000 };
        Some(self.blink + std::time::Duration::from_millis(period + edge))
    }
    pub fn select(&mut self, anchor: usize, caret: usize) {
        unsafe {
            SendMessageW(self.hwnd, EM_SETSEL, anchor, caret as isize);
        }
        self.selected = (anchor, caret);
        self.history.now.selection = self.selected;
        self.history.break_batch();
        self.ime_position();
        self.blink = Instant::now();
    }

    fn set_value(&self, text: &str) {
        unsafe {
            SetWindowTextW(self.hwnd, wide(text).as_ptr());
        }
    }
    pub fn replace(&mut self, b: &mut Board, value: &str) {
        let text = windows_text(value);
        self.set_value(&text);
        let end = text.encode_utf16().count();
        unsafe {
            SendMessageW(self.hwnd, EM_SETSEL, end, end as isize);
        }
        self.sync(b, false);
    }
    fn current_value(&self) -> String {
        unsafe {
            let n = GetWindowTextLengthW(self.hwnd);
            let mut buf = vec![0u16; n as usize + 1];
            let used = GetWindowTextW(self.hwnd, buf.as_mut_ptr(), n + 1);
            String::from_utf16_lossy(&buf[..used as usize])
        }
    }
    fn selection_of_child(&self) -> (usize, usize) {
        let (mut a, mut b) = (0u32, 0u32);
        unsafe {
            SendMessageW(
                self.hwnd,
                EM_GETSEL,
                (&mut a as *mut u32) as usize,
                (&mut b as *mut u32) as isize,
            );
        }
        (a as usize, b as usize)
    }
    pub fn sync(&mut self, b: &mut Board, coalesce: bool) {
        let value = self.current_value();
        let changed = b.text().is_some_and(|m| m.text != value);
        if changed {
            b.update_text(value);
        }
        let previous = self.selected;
        let (start, end) = self.selection_of_child();
        self.selected = if end == self.selected.0 && start != end {
            (end, start)
        } else {
            (start, end)
        };
        if let Some(mark) = b.text() {
            self.history
                .observe(Snapshot::from(mark, self.selected), coalesce);
            if changed {
                self.refresh_layout(mark);
            } else if previous != self.selected {
                self.ime_position();
                self.blink = Instant::now();
            }
        }
    }
    pub fn restyle(&mut self, b: &mut Board) {
        b.keep_text_inside();
        if let Some(mark) = b.text() {
            self.history
                .observe(Snapshot::from(mark, self.selected), false);
            self.refresh_layout(mark);
        }
    }
    // The floating card follows the toolbar. This is not a user edit and
    // must not clear redo when Windows sends the next selection event.
    pub fn place_note(&mut self, mark: &Mark) {
        self.history.now.a = mark.a;
        self.history.now.frame = mark.text_box;
        self.history.now.style = mark.style.clone();
        self.refresh_layout(mark);
    }

    pub fn refresh_layout(&mut self, mark: &Mark) {
        if let Some(next) = mark.text_layout() {
            self.layout = next;
            self.ime_position();
            self.blink = Instant::now();
        }
    }

    pub fn can_step(&self, redo: bool) -> bool {
        self.history.can_step(redo)
    }
    pub fn restore(&mut self, history: TypingHistory) {
        let (anchor, caret) = history.now.selection;
        self.history = history;
        self.select(anchor, caret);
    }
    pub fn step(&mut self, b: &mut Board, redo: bool) -> bool {
        let Some(change) = self.history.step(redo) else {
            return false;
        };
        self.set_value(&change.text);
        if let Some(d) = &mut b.draft {
            let value = d.label_mut();
            value.style = change.style;
            value.text = change.text;
            value.audio = change.audio;
            value.text_box = change.frame;
            value.a = change.a;
            let color = value.style.color;
            d.mark.set_color(color);
            self.refresh_layout(d.label_mut());
        }
        self.select(change.selection.0, change.selection.1);
        b.touch();
        true
    }

    fn by_line(&mut self, key: u16, shift: bool) {
        let (anchor, current) = self.selected;
        let lines = &self.layout.lines;
        if lines.is_empty() {
            return;
        }
        let index = lines
            .partition_point(|l| l.start <= current)
            .saturating_sub(1);
        let line = &lines[index];
        let caret = self.layout.caret(current);
        let end = match key {
            VK_HOME => line.start,
            VK_END => line.end,
            VK_UP if index == 0 => 0,
            VK_DOWN if index + 1 >= lines.len() => line.end,
            _ => {
                let target = if key == VK_UP {
                    &lines[index - 1]
                } else {
                    &lines[index + 1]
                };
                self.layout.hit(crate::markup::Point {
                    x: caret.x,
                    y: target.y + target.height / 2,
                })
            }
        };
        self.select(if shift { anchor } else { end }, end);
    }

    /// Undo/redo share the same routing as the toolbar, including the
    /// boundary between the initial text box and the previous annotation.
    pub unsafe fn dispatch(&mut self, msg: &MSG, b: &mut Board) -> Request {
        if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
            let key = msg.wParam as u16;
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            match route(key, ctrl, shift, self.composing() || key == VK_PROCESSKEY) {
                EditKey::Finish => {
                    self.sync(b, false);
                    return Request::Finish;
                }
                EditKey::SelectAll => {
                    self.select(0, self.history.now.text.encode_utf16().count());
                    return Request::Stay;
                }
                EditKey::Undo | EditKey::Redo if msg.lParam & (1 << 30) != 0 => {
                    return Request::Stay
                }
                EditKey::Undo => return Request::Undo,
                EditKey::Redo => return Request::Redo,
                EditKey::Vertical => {
                    self.by_line(key, shift);
                    return Request::Stay;
                }
                EditKey::Pass => {}
            }
        }
        TranslateMessage(msg);
        DispatchMessageW(msg);
        if matches!(
            msg.message,
            WM_CHAR
                | WM_SYSCHAR
                | WM_KEYDOWN
                | WM_UNICHAR
                | WM_IME_COMPOSITION
                | WM_IME_ENDCOMPOSITION
                | WM_IME_CHAR
                | WM_PASTE
                | WM_CUT
                | WM_CLEAR
        ) {
            let coalesce = msg.message == WM_CHAR && msg.wParam >= 32;
            self.sync(b, coalesce);
        }
        Request::Stay
    }

    pub fn context_menu(&mut self, p: Point, b: &mut Board) {
        let mut at = windows_sys::Win32::Foundation::POINT { x: p.0, y: p.1 };
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(self.owner, &mut at);
            SendMessageW(
                self.hwnd,
                WM_CONTEXTMENU,
                self.hwnd as usize,
                ((at.x & 0xffff) | ((at.y & 0xffff) << 16)) as isize,
            );
        }
        self.sync(b, false);
        self.focus();
    }

    pub fn hit(&self, p: Point) -> Option<usize> {
        let box_area = Area::from(self.layout.bounds).inset(-6);
        box_area.contains(p).then(|| self.layout.hit(p.into()))
    }
}
