use super::*;

pub const DONE: u32 = WM_APP + 1;
pub const CANCEL: u32 = WM_APP + 2;

fn labels(lang: &str) -> [&'static str; 5] {
    match lang {
        "zh" => ["向下滚动", "未接上，请向上回滚", "已到上限", "完成", "取消"],
        "ja" => [
            "下へスクロール",
            "上に戻してください",
            "上限に達しました",
            "完了",
            "キャンセル",
        ],
        "ko" => [
            "아래로 스크롤",
            "위로 다시 스크롤하세요",
            "한도에 도달했습니다",
            "완료",
            "취소",
        ],
        "es" => [
            "Desplázate hacia abajo",
            "Vuelve a subir un poco",
            "Límite alcanzado",
            "Terminar",
            "Cancelar",
        ],
        "fr" => [
            "Défilez vers le bas",
            "Remontez un peu",
            "Limite atteinte",
            "Terminer",
            "Annuler",
        ],
        _ => [
            "Scroll down",
            "Gap detected, scroll back up",
            "Size limit reached",
            "Finish",
            "Cancel",
        ],
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_COMMAND if matches!(wp as u32, DONE | CANCEL) => {
            PostMessageW(hwnd, wp as u32, 0, 0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn place(area: RECT, work: RECT, w: i32, h: i32) -> (i32, i32) {
    let x = area.left.clamp(work.left, (work.right - w).max(work.left));
    let y = area.top.clamp(work.top, (work.bottom - h).max(work.top));
    if area.bottom <= work.bottom - h {
        (x, area.bottom)
    } else if area.top >= work.top + h {
        (x, area.top - h)
    } else if area.right <= work.right - w {
        (area.right, y)
    } else if area.left >= work.left + w {
        (area.left - w, y)
    } else {
        (x, work.bottom - h)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub struct Panel {
    hwnd: HWND,
    font: HFONT,
    status: HWND,
    text: [&'static str; 5],
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
        }
    }
}

impl Panel {
    pub unsafe fn create(a: Area, lang: &str) -> Result<Self, ()> {
        let area = RECT {
            left: a.x,
            top: a.y,
            right: a.x + a.width,
            bottom: a.y + a.height,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromRect(&area, MONITOR_DEFAULTTONULL), &mut info) == 0 {
            return Err(());
        }
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: w!("VoXnip.Scroll"),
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
            info.rcWork.left,
            info.rcWork.top,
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
        let dpi =
            (GetDpiForWindow(hwnd) as i32).min((info.rcWork.right - info.rcWork.left) * 96 / 480);
        let scale = |v: i32| (v * dpi + 48) / 96;
        let font = CreateFontW(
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
        let mut panel = Self {
            hwnd,
            font,
            status: null_mut(),
            text: labels(lang),
        };
        let (w, h) = (scale(480), scale(46));
        let (x, y) = place(area, info.rcWork, w, h);
        let overlaps = x < area.right && x + w > area.left && y < area.bottom && y + h > area.top;
        if overlaps && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
            return Err(());
        }
        if SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE) == 0 {
            return Err(());
        }
        for (id, left, width, label) in [
            (0, 12, 270, ""),
            (DONE, 286, 90, panel.text[3]),
            (CANCEL, 382, 90, panel.text[4]),
        ] {
            let (kind, style) = if id == 0 {
                (w!("STATIC"), 0x0200 /* SS_CENTERIMAGE */)
            } else {
                (w!("BUTTON"), BS_PUSHBUTTON as u32)
            };
            let child = CreateWindowExW(
                0,
                kind,
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                scale(left),
                scale(7),
                scale(width),
                scale(32),
                hwnd,
                id as HMENU,
                class.hInstance,
                null_mut(),
            );
            if child.is_null() {
                return Err(());
            }
            SendMessageW(child, WM_SETFONT, font as usize, 1);
            if id == 0 {
                panel.status = child;
            }
        }
        let interval = std::env::var("VOXNIP_PLUGIN_SETTINGS")
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|values| values["interval"].as_str()?.parse::<u32>().ok())
            .filter(|ms| matches!(ms, 60 | 100 | 200))
            .unwrap_or(100);
        if SetTimer(hwnd, 1, interval, None) == 0 {
            return Err(());
        }
        Ok(panel)
    }

    pub unsafe fn show(&self, state: State, height: usize) {
        let label = self.text[match state {
            State::Ready => 0,
            State::Gap => 1,
            State::Full => 2,
        }];
        SetWindowTextW(
            self.status,
            wide(&format!("{height} px   {label}")).as_ptr(),
        );
        if IsWindowVisible(self.hwnd) == 0 {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

#[test]
fn controls_return_actions_without_activating_the_hidden_window() {
    unsafe {
        let panel = Panel::create(
            Area {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
            },
            "zh",
        )
        .unwrap();
        assert_eq!(
            GetWindowLongW(panel.hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE,
            WS_EX_NOACTIVATE
        );
        assert_eq!(IsWindowVisible(panel.hwnd), 0);
        for id in [DONE, CANCEL] {
            let child = GetDlgItem(panel.hwnd, id as i32);
            assert!(!child.is_null());
            SendMessageW(child, BM_CLICK, 0, 0);
            let mut message = MSG::default();
            assert_ne!(PeekMessageW(&mut message, panel.hwnd, id, id, PM_REMOVE), 0);
        }
        assert_eq!(
            SendMessageW(panel.hwnd, WM_MOUSEACTIVATE, 0, 0),
            MA_NOACTIVATE as isize
        );
    }
}

#[test]
fn placement_avoids_selected_pixels_on_negative_displays() {
    let work = RECT {
        left: -1920,
        top: -200,
        right: 0,
        bottom: 840,
    };
    for (top, bottom) in [(0, 680), (-50, 840), (-200, 840)] {
        let area = RECT {
            left: -1600,
            top,
            right: -500,
            bottom,
        };
        let (x, y) = place(area, work, 480, 46);
        assert!(x >= work.left && y >= work.top && x + 480 <= work.right && y + 46 <= work.bottom);
        assert!(x >= area.right || x + 480 <= area.left || y >= area.bottom || y + 46 <= area.top);
    }
}
