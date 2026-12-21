//! One capture on its own Win32 message thread. Only the frozen frame can be exported.
mod graphics;
mod layout;

use graphics::Frame;
use layout::{Action, Area, Layout, Point};
use std::{ptr::null_mut, sync::Mutex};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

pub struct Options {
    pub full_double: bool,
    pub double_copy: bool,
    pub accent: u32,
    pub shade: u8,
    pub edge: i32,
    pub measure: bool,
    pub roomy: bool,
    pub dark: bool,
    pub lang: String,
}

// Cover the interval between the capture request and window creation as well.
enum Active {
    Idle,
    Preparing,
    Visible(usize),
    Cancelled,
}

static ACTIVE: Mutex<Active> = Mutex::new(Active::Idle);

pub fn cancel() {
    let mut state = ACTIVE.lock().unwrap();
    if let Active::Visible(hwnd) = *state {
        unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) };
    }
    if !matches!(*state, Active::Idle) {
        *state = Active::Cancelled;
    }
}

struct Session {
    previous: HWND,
    window: HWND,
    dpi: DPI_AWARENESS_CONTEXT,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Unpublish before Windows can recycle the handle. A new capture must
        // wait until this overlay has left the desktop.
        crate::shortcuts::capture_active(0);
        *ACTIVE.lock().unwrap() = Active::Cancelled;
        unsafe {
            if !self.window.is_null() {
                if GetCapture() == self.window {
                    ReleaseCapture();
                }
                // Respect a deliberate switch to another application.
                if GetForegroundWindow() == self.window && IsWindow(self.previous) != 0 {
                    SetForegroundWindow(self.previous);
                }
                DestroyWindow(self.window);
            }
            if !self.dpi.is_null() {
                SetThreadDpiAwarenessContext(self.dpi);
            }
        }
        *ACTIVE.lock().unwrap() = Active::Idle;
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Synchronous window messages can arrive inside other Win32 calls. Keep all
    // interaction state on the stack in run(), never behind a raw user pointer.
    match msg {
        WM_ERASEBKGND => 1,
        WM_CLOSE | WM_DISPLAYCHANGE | WM_CANCELMODE | WM_DESTROY => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_ACTIVATEAPP if wp == 0 => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn capture(options: Options) -> Result<bool, String> {
    {
        let mut state = ACTIVE.lock().unwrap();
        if !matches!(*state, Active::Idle) {
            return Err("已有截图正在进行。".into());
        }
        *state = Active::Preparing;
    }
    unsafe {
        let mut session = Session {
            previous: GetForegroundWindow(),
            window: null_mut(),
            dpi: SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2),
        };
        if session.dpi.is_null() {
            return Err("无法读取屏幕的实际缩放比例。".into());
        }
        let desktop = Area::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let frame = Frame::freeze(desktop, &options)?;
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: w!("VoXnip.Capture"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err("无法注册截图窗口。".into());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("VoXnip"),
            WS_POPUP,
            desktop.x,
            desktop.y,
            desktop.width,
            desktop.height,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err("无法打开截图窗口。".into());
        }
        session.window = hwnd;
        {
            let mut state = ACTIVE.lock().unwrap();
            if matches!(*state, Active::Cancelled) {
                return Ok(false);
            }
            *state = Active::Visible(hwnd as usize);
            crate::shortcuts::capture_active(hwnd as isize);
        }
        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        InvalidateRect(hwnd, null_mut(), 0);
        if let Some(area) = run(hwnd, desktop, &frame, &options)? {
            if !matches!(*ACTIVE.lock().unwrap(), Active::Cancelled) {
                frame.copy(hwnd, area)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Default)]
struct Selection {
    selected: Option<(Area, Layout)>,
    preview: Option<(Area, Layout)>,
    anchor: Option<Point>,
    pressed: Option<Action>,
    hover: Option<Action>,
}

impl Selection {
    fn visible(&self) -> Option<(Area, Layout)> {
        self.preview.or(self.selected)
    }

    fn area(&self) -> Option<Area> {
        self.selected.map(|(area, _)| area)
    }

    fn hit(&self, point: Point) -> Option<Action> {
        self.selected?.1.hit(point)
    }

    fn drag(&mut self, preview: Option<(Area, Layout)>, released: bool) {
        self.hover = None;
        self.preview = preview;
        if released {
            self.anchor = None;
            // A click, or dragging back to the starting point, keeps the
            // previous selection, including its clickable toolbar.
            if let Some(next) = self.preview.take() {
                self.selected = Some(next);
            }
        }
    }

    unsafe fn invalidate(&self, hwnd: HWND, options: &Options) {
        if let Some((area, layout)) = self.visible() {
            InvalidateRect(hwnd, &area.inset(-layout.px(options.edge)).rect(), 0);
            if options.measure {
                InvalidateRect(hwnd, &layout.measure.rect(), 0);
            }
            if layout.show_bar {
                InvalidateRect(hwnd, &layout.bar.rect(), 0);
            }
        }
    }

    fn double_click(&self, point: Point, bounds: Area, options: &Options) -> Option<Area> {
        match self.area() {
            Some(area) => (area.contains(point) && options.double_copy).then_some(area),
            None => (bounds.contains(point) && options.full_double).then_some(bounds),
        }
    }
}

unsafe fn run(
    hwnd: HWND,
    desktop: Area,
    frame: &Frame,
    options: &Options,
) -> Result<Option<Area>, String> {
    let bounds = Area::new(0, 0, desktop.width, desktop.height);
    let drag_threshold = Point(GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG));
    let mut s = Selection::default();
    let mut msg = MSG::default();
    loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => return Err("截图窗口无法继续响应。".into()),
            0 => return Ok(None),
            _ => {}
        }
        if msg.hwnd != hwnd {
            DispatchMessageW(&msg);
            continue;
        }
        match msg.message {
            WM_CLOSE | WM_RBUTTONDOWN => return Ok(None),
            WM_KEYDOWN | WM_SYSKEYDOWN if msg.wParam == VK_ESCAPE as usize => return Ok(None),
            WM_KEYDOWN if msg.wParam == VK_RETURN as usize => {
                if s.anchor.is_none() && s.pressed.is_none() && s.selected.is_some() {
                    return Ok(s.area());
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP => {
                let p = Point::mouse(&msg, desktop);
                let hit = s.hit(p);
                let over_bar = s.selected.is_some_and(|(_, layout)| layout.bar.contains(p));
                if msg.message == WM_MOUSEMOVE && s.anchor.is_none() {
                    let cursor = if hit.is_some() {
                        IDC_HAND
                    } else if over_bar {
                        IDC_ARROW
                    } else {
                        IDC_CROSS
                    };
                    SetCursor(LoadCursorW(null_mut(), cursor));
                    if s.hover != hit {
                        s.hover = hit;
                        if let Some((_, layout)) = s.selected {
                            InvalidateRect(hwnd, &layout.bar.rect(), 0);
                        }
                    }
                    continue;
                }
                if matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                    if over_bar && hit.is_none() {
                        continue;
                    }
                    if msg.message == WM_LBUTTONDBLCLK && hit.is_none() {
                        if let Some(area) = s.double_click(p, bounds, options) {
                            return Ok(Some(area));
                        }
                    }
                    SetCapture(hwnd);
                    s.pressed = hit;
                    s.anchor = hit.is_none().then_some(p);
                    continue;
                }
                let released = msg.message == WM_LBUTTONUP;
                if released {
                    ReleaseCapture();
                    if let Some(pressed) = s.pressed.take() {
                        if hit == Some(pressed) {
                            return Ok(match pressed {
                                Action::Copy => s.area(),
                                Action::Cancel => None,
                            });
                        }
                    }
                }
                if let Some(anchor) = s.anchor {
                    // Follow Windows' click tolerance so an unsteady double-click
                    // cannot turn into a tiny replacement selection.
                    let preview = match bounds.drag(anchor, p) {
                        Some(a) if a.width >= drag_threshold.0 || a.height >= drag_threshold.1 => {
                            Some((a, Layout::at(desktop, a, p, released, options.roomy)?))
                        }
                        _ => None,
                    };
                    s.invalidate(hwnd, options);
                    s.drag(preview, released);
                    s.invalidate(hwnd, options);
                }
            }
            WM_PAINT => frame.paint(hwnd, &s, options)?,
            _ => {
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_double_click_requires_no_selection() {
        let desktop = Area::new(0, 0, 3840, 2160);
        let crop = Area::new(20, 20, 800, 600);
        let inside = Point(30, 30);
        let outside = Point(crop.right(), crop.bottom());
        for full_double in [false, true] {
            for double_copy in [false, true] {
                let options = Options {
                    full_double,
                    double_copy,
                    accent: 0xc4f678,
                    shade: 56,
                    edge: 2,
                    measure: true,
                    roomy: false,
                    dark: true,
                    lang: "zh".into(),
                };
                let mut s = Selection::default();
                assert_eq!(
                    s.double_click(outside, desktop, &options),
                    full_double.then_some(desktop)
                );
                s.drag(
                    Some((crop, Layout::place(desktop, crop, 96, true, false))),
                    true,
                );
                assert_eq!(
                    s.double_click(inside, desktop, &options),
                    double_copy.then_some(crop)
                );
                assert_eq!(s.double_click(outside, desktop, &options), None);
            }
        }
    }

    #[test]
    fn returning_to_anchor_restores_original_crop_and_toolbar() {
        let desktop = Area::new(0, 0, 1920, 1080);
        let crop = Area::new(40, 80, 640, 480);
        let layout = Layout::place(desktop, crop, 144, true, false);
        let mut s = Selection::default();
        s.drag(Some((crop, layout)), true);
        s.anchor = Some(Point(0, 0));
        s.drag(
            Some((desktop, Layout::place(desktop, desktop, 144, false, false))),
            false,
        );
        assert_eq!(s.visible().unwrap().0, desktop);
        s.drag(None, true);
        assert_eq!(s.visible().unwrap().0, crop);
        assert_eq!(
            s.hit(Point(layout.copy.x, layout.copy.y)),
            Some(Action::Copy)
        );
        assert_eq!(s.anchor, None);
    }
}
