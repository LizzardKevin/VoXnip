//! Temporary companion panel for a single pin. The host owns restoration.
//! No pixels or document contents cross the process boundary.
use std::{env, process::ExitCode, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

const DIM: usize = 1;
const BRIGHTEN: usize = 2;
const TOGGLE: usize = 3;
const RESTORE: usize = 4;
const PERCENT: usize = 5;
const ACTION: u32 = WM_APP + 1;
const CHANGE: u32 = WM_APP + 2;

fn labels(lang: &str) -> [&'static str; 3] {
    match lang {
        "zh" => ["鼠标穿透", "停止穿透", "恢复并关闭"],
        "ja" => ["クリック透過", "透過を解除", "元に戻して閉じる"],
        "ko" => ["클릭 통과", "클릭 통과 해제", "복원 후 닫기"],
        "fr" => [
            "Laisser passer les clics",
            "Capter les clics",
            "Rétablir et fermer",
        ],
        "es" => ["Dejar pasar clics", "Capturar clics", "Restaurar y cerrar"],
        _ => ["Click through", "Stop click-through", "Restore and close"],
    }
}

struct Pin {
    hwnd: HWND,
    pid: u32,
    alpha: i32,
    step: i32,
    through: bool,
}

impl Pin {
    fn parse(args: &[String]) -> Option<Self> {
        let [hwnd, pid, alpha, _] = args else {
            return None;
        };
        let pin = Self {
            hwnd: hwnd.parse::<usize>().ok()? as HWND,
            pid: pid.parse().ok()?,
            alpha: alpha.parse().ok()?,
            step: env::var("VOXNIP_PLUGIN_SETTINGS")
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|values| values["step"].as_str()?.parse::<i32>().ok())
                .filter(|step| matches!(step, 5 | 10 | 20))
                .unwrap_or(10),
            through: false,
        };
        (!pin.hwnd.is_null() && pin.pid != 0 && (30..=100).contains(&pin.alpha)).then_some(pin)
    }

    unsafe fn bounds(&self) -> Option<RECT> {
        let mut pid = 0;
        let mut name = [0; 32];
        let mut rect = RECT::default();
        GetWindowThreadProcessId(self.hwnd, &mut pid);
        if self.pid != pid {
            return None;
        }
        let len = GetClassNameW(self.hwnd, name.as_mut_ptr(), name.len() as i32);
        (name[..len as usize]
            .iter()
            .copied()
            .eq("VoXnip.Pin".encode_utf16())
            && GetWindowRect(self.hwnd, &mut rect) != 0)
            .then_some(rect)
    }

    fn change(&mut self, id: usize) -> Option<isize> {
        match id {
            DIM => self.alpha = (self.alpha - self.step).max(30),
            BRIGHTEN => self.alpha = (self.alpha + self.step).min(100),
            TOGGLE => self.through = !self.through,
            _ => return None,
        }
        Some(if self.through {
            -self.alpha
        } else {
            self.alpha
        } as isize)
    }

    unsafe fn dispatch(&mut self, id: usize) -> bool {
        let Some(value) = self.change(id) else {
            return false;
        };
        self.bounds().is_some()
            && PostMessageW(self.hwnd, CHANGE, std::process::id() as usize, value) != 0
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_COMMAND if matches!(wp, DIM | BRIGHTEN | TOGGLE | RESTORE) => {
            PostMessageW(hwnd, ACTION, wp, 0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn place(pin: RECT, work: RECT, w: i32, h: i32) -> (i32, i32) {
    let x = pin.left.clamp(work.left, (work.right - w).max(work.left));
    let y = if pin.bottom + h <= work.bottom {
        pin.bottom
    } else {
        pin.top - h
    };
    (x, y.clamp(work.top, (work.bottom - h).max(work.top)))
}

unsafe fn layout(hwnd: HWND, pin: RECT, dpi: i32, font: &mut HFONT) -> Result<(), ()> {
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(MonitorFromRect(&pin, MONITOR_DEFAULTTONEAREST), &mut screen) == 0 {
        return Err(());
    }
    let dpi = dpi.min((screen.rcWork.right - screen.rcWork.left) * 96 / 446);
    let scale = |v: i32| (v * dpi + 48) / 96;
    let (w, h) = (scale(446), scale(46));
    let (x, y) = place(pin, screen.rcWork, w, h);
    if SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE) == 0 {
        return Err(());
    }
    let new_font = CreateFontW(
        -scale(14),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        0,
        0,
        w!("Segoe UI"),
    );
    for (id, left, width) in [
        (DIM, 7, 36),
        (PERCENT, 43, 52),
        (BRIGHTEN, 95, 36),
        (TOGGLE, 139, 154),
        (RESTORE, 299, 140),
    ] {
        let child = GetDlgItem(hwnd, id as i32);
        SetWindowPos(
            child,
            null_mut(),
            scale(left),
            scale(7),
            scale(width),
            scale(32),
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        SendMessageW(child, WM_SETFONT, new_font as usize, 1);
    }
    DeleteObject(*font);
    *font = new_font;
    Ok(())
}

unsafe fn run(mut pin: Pin, lang: &str) -> Result<(), ()> {
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(());
    }
    let mut rect = pin.bounds().ok_or(())?;
    let text = labels(lang);
    let class = WNDCLASSW {
        hInstance: GetModuleHandleW(null_mut()),
        lpszClassName: w!("VoXnip.PinPlus"),
        lpfnWndProc: Some(proc),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(());
    }
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        class.lpszClassName,
        w!("VoXnip"),
        WS_POPUP,
        rect.left,
        rect.top,
        1,
        1,
        null_mut(),
        null_mut(),
        class.hInstance,
        null_mut(),
    );
    if hwnd.is_null() {
        return Err(());
    }
    for (id, label) in [
        (DIM, "−"),
        (PERCENT, ""),
        (BRIGHTEN, "+"),
        (TOGGLE, text[0]),
        (RESTORE, text[2]),
    ] {
        let (kind, style) = if id == PERCENT {
            (w!("STATIC"), 0x0201 /* SS_CENTERIMAGE | SS_CENTER */)
        } else {
            (w!("BUTTON"), BS_PUSHBUTTON as u32)
        };
        let child = CreateWindowExW(
            0,
            kind,
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            hwnd,
            id as HMENU,
            class.hInstance,
            null_mut(),
        );
        if child.is_null() {
            return Err(());
        }
    }
    let mut font = null_mut();
    let mut dpi = GetDpiForWindow(pin.hwnd) as i32;
    layout(hwnd, rect, dpi, &mut font)?;
    let refresh = |pin: &Pin| {
        SetDlgItemTextW(
            hwnd,
            PERCENT as i32,
            wide(&format!("{}%", pin.alpha)).as_ptr(),
        );
        SetDlgItemTextW(
            hwnd,
            TOGGLE as i32,
            wide(text[pin.through as usize]).as_ptr(),
        );
    };
    refresh(&pin);
    if SetTimer(hwnd, 1, 100, None) == 0 {
        return Err(());
    }
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    let mut msg = MSG::default();
    loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => return Err(()),
            0 => break,
            _ => {}
        }
        match msg.message {
            ACTION => {
                if !pin.dispatch(msg.wParam) {
                    break;
                }
                refresh(&pin);
            }
            WM_TIMER => {
                let Some(next) = pin.bounds() else {
                    break;
                };
                let next_dpi = GetDpiForWindow(pin.hwnd) as i32;
                if EqualRect(&rect, &next) == 0 || next_dpi != dpi {
                    rect = next;
                    dpi = next_dpi;
                    layout(hwnd, rect, dpi, &mut font)?;
                }
            }
            WM_CLOSE => break,
            _ => {
                DispatchMessageW(&msg);
            }
        }
    }
    DestroyWindow(hwnd);
    DeleteObject(font);
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let Some(pin) = Pin::parse(&args) else {
        return ExitCode::FAILURE;
    };
    if unsafe { run(pin, &args[3]) }.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_are_bounded_and_restore_exits() {
        let mut pin = Pin::parse(&["123", "888", "97", "fr"].map(String::from)).unwrap();
        pin.step = 5;
        assert_eq!(pin.change(DIM), Some(92));
        pin.step = 10;
        assert_eq!(pin.change(BRIGHTEN), Some(100));
        assert_eq!(pin.change(TOGGLE), Some(-100));
        for _ in 0..9 {
            pin.change(DIM);
        }
        assert_eq!(pin.change(DIM), Some(-30));
        assert_eq!(pin.change(TOGGLE), Some(30));
        assert_eq!(pin.change(RESTORE), None);
        assert!(Pin::parse(&["123", "888", "0", "fr"].map(String::from)).is_none());
    }

    #[test]
    fn moves_above_pin_near_taskbar_on_negative_screen() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let pin = RECT {
            left: -160,
            top: 890,
            right: -10,
            bottom: 1020,
        };
        assert_eq!(place(pin, work, 446, 46), (-446, 844));
    }

    #[test]
    fn dispatch_targets_only_the_named_private_window_and_pid() {
        unsafe {
            let class = WNDCLASSW {
                hInstance: GetModuleHandleW(null_mut()),
                lpszClassName: w!("VoXnip.Pin"),
                lpfnWndProc: Some(DefWindowProcW),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let hwnd = CreateWindowExW(
                0,
                class.lpszClassName,
                null_mut(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                class.hInstance,
                null_mut(),
            );
            assert!(!hwnd.is_null());
            let mut pin = Pin {
                hwnd,
                pid: std::process::id(),
                alpha: 80,
                step: 10,
                through: false,
            };
            assert!(pin.dispatch(TOGGLE));
            let mut message = MSG::default();
            assert_ne!(
                PeekMessageW(&mut message, hwnd, CHANGE, CHANGE, PM_REMOVE),
                0
            );
            assert_eq!(
                (message.wParam, message.lParam),
                (std::process::id() as usize, -80)
            );
            pin.pid += 1;
            assert!(!pin.dispatch(BRIGHTEN));
            DestroyWindow(hwnd);
        }
    }
}
