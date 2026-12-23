use super::layout::{Area, Point};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::*,
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};

/// UI controls are sized in DIPs. Crops and the document never are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub full: Area,
    pub work: Area,
    pub dpi: i32,
}

impl Screen {
    pub fn at(desktop: Area, p: Point) -> Self {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let (mut dpi, mut y) = (96, 96);
        unsafe {
            let monitor = MonitorFromPoint(
                POINT {
                    x: p.0 + desktop.x,
                    y: p.1 + desktop.y,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                let full = Area::new(0, 0, desktop.width, desktop.height);
                return Self {
                    full,
                    work: full,
                    dpi: 96,
                };
            }
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) < 0 {
                dpi = 96
            }
        }
        let map = |r: windows_sys::Win32::Foundation::RECT| {
            Area::new(
                r.left - desktop.x,
                r.top - desktop.y,
                r.right - r.left,
                r.bottom - r.top,
            )
        };
        let full = map(info.rcMonitor);
        Self {
            full,
            work: map(info.rcWork).intersection(full).unwrap_or(full),
            dpi: dpi as i32,
        }
    }

    pub fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }

    #[cfg(test)]
    pub fn test() -> Self {
        let full = Area::new(0, 0, 1920, 1080);
        Self {
            full,
            work: full,
            dpi: 96,
        }
    }
}
