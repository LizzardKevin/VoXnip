//! Each pin owns a cropped source and an editable document on its own UI thread.
//! The window frame and zoom never become part of the displayed image's pixels.
mod menu;
pub(crate) mod panel;
mod plus;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    markup::{Doc, Rect},
    output::{self, Image},
    overlay::{self, Options},
    system,
};
use menu::Action;
use std::{path::Path, ptr::null_mut, thread};
use view::{Window, Zoom, BORDER};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

pub struct Pin {
    pub original: Image,
    pub doc: Doc,
}

pub fn owns(hwnd: HWND) -> bool {
    let mut pid = 0;
    let mut name = [0; 64];
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            return false;
        }
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) as usize;
        name[..n].iter().copied().eq(view::CLASS.encode_utf16())
    }
}

impl Pin {
    fn render(&self) -> Option<output::Rendered> {
        let mut frame = Image {
            pixels: self.original.pixels.clone(),
            ..self.original
        };
        let view = Rect {
            x: 0,
            y: 0,
            w: frame.width,
            h: frame.height,
        };
        self.doc
            .render(&mut frame.pixels, view, None, None)
            .then_some(output::Rendered(frame))
    }
}

pub fn open(pin: Pin, options: Options, x: i32, y: i32) -> Result<(), String> {
    thread::Builder::new()
        .name("pin".into())
        .spawn(move || {
            if let Err(message) = unsafe { run(pin, options, x, y) } {
                system::report(&message);
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// Enumerate even hidden pins (currently being edited), without a shared list
// of handles that may be stale after a window closes.
pub fn close_all() {
    unsafe extern "system" fn visit(hwnd: HWND, _: LPARAM) -> i32 {
        if owns(hwnd) {
            PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        1
    }
    unsafe { EnumWindows(Some(visit), 0) };
}

// A pin can outlive several settings changes. Preserve its own window state.
fn refresh_toolbar(options: &mut Options) {
    if let Some(settings) = options.settings.upgrade() {
        let editor = &settings.lock().unwrap().editor;
        options.editor.order = editor.order;
        options.editor.invisible.clone_from(&editor.invisible);
        options.editor.toolkeys.clone_from(&editor.toolkeys);
        options.editor.tool_variants = editor.tool_variants;
    }
}

unsafe fn run(mut pin: Pin, mut options: Options, x: i32, y: i32) -> Result<(), String> {
    let failed = menu::failure(&options.lang);
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(failed.into());
    }
    let window = Window::new(&pin.original, &options, x, y)?;
    let hwnd = window.0;
    let mut image = pin.render().ok_or(failed)?;
    let mut zoom = Zoom::default();
    let mut panel: Option<plus::Session> = None;
    let mut offset = POINT::default();
    let mut msg = MSG::default();
    window.show(&image, &options)?;
    loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => return Err(failed.into()),
            0 => return Ok(()),
            _ => {}
        }
        if msg.hwnd != hwnd {
            DispatchMessageW(&msg);
            continue;
        }
        let action = match msg.message {
            plus::CHANGE => {
                if panel
                    .as_ref()
                    .is_some_and(|p| !p.update(msg.wParam, msg.lParam))
                {
                    panel = None;
                    system::report(menu::failure(&options.lang));
                }
                continue;
            }
            WM_TIMER if msg.wParam == plus::WATCH => {
                if panel.as_mut().is_some_and(|p| !p.running()) {
                    panel = None;
                }
                continue;
            }
            WM_CLOSE => return Ok(()),
            WM_LBUTTONDBLCLK if options.editor.pin_close => return Ok(()),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let r = window.rect();
                offset = POINT {
                    x: msg.pt.x - r.left,
                    y: msg.pt.y - r.top,
                };
                SetCapture(hwnd);
                continue;
            }
            WM_MOUSEMOVE if GetCapture() == hwnd => {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    msg.pt.x - offset.x,
                    msg.pt.y - offset.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                continue;
            }
            WM_LBUTTONUP if GetCapture() == hwnd => {
                ReleaseCapture();
                continue;
            }
            WM_MOUSEWHEEL
                if options.editor.pin_zoom
                    && GetCapture() != hwnd
                    && PtInRect(&window.rect(), msg.pt) != 0 =>
            {
                if let Some(percent) = zoom.wheel((msg.wParam >> 16) as i16) {
                    window.resize(&image, percent, msg.pt);
                }
                continue;
            }
            WM_PAINT => {
                window.paint(&image, options.accent);
                continue;
            }
            crate::shortcuts::EDIT_REDO => Some(Action::Redo),
            WM_KEYDOWN if msg.lParam & (1 << 30) == 0 => {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let action = menu::key(msg.wParam as u16, ctrl, shift);
                if action.is_none() {
                    DispatchMessageW(&msg);
                }
                action
            }
            view::CONTEXT => {
                let at = if msg.lParam == -1 {
                    window.visible_center()
                } else {
                    POINT {
                        x: msg.lParam as i16 as i32,
                        y: (msg.lParam >> 16) as i16 as i32,
                    }
                };
                menu::choose(hwnd, &options, &pin.doc, at, panel.is_some())
            }
            _ => {
                DispatchMessageW(&msg);
                continue;
            }
        };
        let Some(action) = action else {
            continue;
        };
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
        let redraw = match action {
            Action::Close => return Ok(()),
            Action::Copy | Action::Save => {
                let (seq, dir) = if action == Action::Copy {
                    (Some(output::sequence()), None)
                } else {
                    (None, Some(Path::new(&options.editor.folder)))
                };
                if let Err(e) = image.finish(hwnd, seq, dir) {
                    system::report(&e);
                }
                false
            }
            Action::Top => {
                let top = !options.editor.pin_top;
                let order = if top { HWND_TOPMOST } else { HWND_NOTOPMOST };
                if SetWindowPos(
                    hwnd,
                    order,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
                ) != 0
                {
                    options.editor.pin_top = top;
                }
                false
            }
            Action::Reset if !options.editor.pin_zoom => continue,
            Action::Reset => {
                zoom = Zoom::default();
                window.resize(&image, 100, window.visible_center());
                false
            }
            Action::Undo => pin.doc.undo(),
            Action::Redo => pin.doc.redo(),
            Action::Plus => {
                if panel.take().is_none() {
                    match plus::Session::start(hwnd, &options) {
                        Ok(open) => panel = Some(open),
                        Err(e) => system::report(&e),
                    }
                }
                false
            }
            Action::Edit => {
                panel = None;
                refresh_toolbar(&mut options);
                let r = window.rect();
                ShowWindow(hwnd, SW_HIDE);
                let edited = overlay::edit_pin(&mut pin, &options, r.left + BORDER, r.top + BORDER);
                // The overlay's nested message loop also dispatches WM_CLOSE.
                if IsWindow(hwnd) == 0 {
                    return Ok(());
                }
                if let Err(e) = edited {
                    system::report(&e);
                }
                true
            }
        };
        if redraw {
            image = pin.render().ok_or(failed)?;
            window.show(&image, &options)?;
        }
    }
}
