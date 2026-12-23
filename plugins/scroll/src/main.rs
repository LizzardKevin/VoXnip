//! Usage: voxnip-scroll x y width height lang. Only a completed capture
//! writes to stdout. Pixels are physical, including on negative monitors.
mod panel;
mod stitch;

use std::{env, io, process::ExitCode, ptr::null_mut};
use stitch::{State, Strip};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Area {
    fn parse(args: &[String]) -> Option<Self> {
        let [x, y, width, height, _] = args else {
            return None;
        };
        let a = Self {
            x: x.parse().ok()?,
            y: y.parse().ok()?,
            width: width.parse().ok()?,
            height: height.parse().ok()?,
        };
        ((64..=8192).contains(&a.width)
            && (80..=8192).contains(&a.height)
            && (a.width * a.height) as usize <= stitch::MAX_AREA
            && a.x.checked_add(a.width).is_some()
            && a.y.checked_add(a.height).is_some())
        .then_some(a)
    }

    unsafe fn read(self, target: &mut [u32]) -> Result<(), ()> {
        let desktop = GetDC(null_mut());
        if desktop.is_null() {
            return Err(());
        }
        let result = self.copy(desktop, target);
        ReleaseDC(null_mut(), desktop);
        result
    }

    unsafe fn copy(self, source: HDC, target: &mut [u32]) -> Result<(), ()> {
        let Area {
            x,
            y,
            width,
            height,
        } = self;
        if target.len() != (width * height) as usize {
            return Err(());
        }
        let dc = CreateCompatibleDC(source);
        if dc.is_null() {
            return Err(());
        }
        let bitmap = CreateCompatibleBitmap(source, width, height);
        let old = SelectObject(dc, bitmap);
        let copied = !old.is_null()
            && BitBlt(dc, 0, 0, width, height, source, x, y, SRCCOPY | CAPTUREBLT) != 0;
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let ok = copied
            && GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                target.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            ) == height;
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok.then_some(()).ok_or(())
    }
}

unsafe fn run(area: Area, lang: &str) -> Result<Option<Strip>, ()> {
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(());
    }
    let mut frame = vec![0; (area.width * area.height) as usize];
    area.read(&mut frame)?;
    let mut image = Strip::new(area.width as usize, frame.clone());
    let panel = panel::Panel::create(area, lang)?;
    let mut state = State::Ready;
    panel.show(state, image.height());
    let mut msg = MSG::default();
    loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => return Err(()),
            0 => return Ok(None),
            _ => {}
        }
        let finish = msg.message == panel::DONE;
        match msg.message {
            panel::CANCEL | WM_CLOSE => return Ok(None),
            WM_TIMER | panel::DONE => {
                if state != State::Full {
                    area.read(&mut frame)?;
                    let old_height = image.height();
                    let next = image.push(&frame);
                    if next != state || old_height != image.height() {
                        state = next;
                        panel.show(state, image.height());
                    }
                }
                if finish {
                    return Ok(Some(image));
                }
            }
            _ => {
                DispatchMessageW(&msg);
            }
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let Some(area) = Area::parse(&args) else {
        return ExitCode::FAILURE;
    };
    match unsafe { run(area, &args[4]) } {
        Ok(Some(strip)) => {
            if strip.encode(io::stdout().lock()).is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(()) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_bad_geometry_before_accessing_screen() {
        let parse = |args: &str| {
            Area::parse(
                &args
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(parse("-1920 -50 1920 1050 en").unwrap().x, -1920);
        for args in [
            "0 0 8000 8000 zh",
            "0 0 80 -1 ko",
            "2147483647 0 640 320 ja",
            "0 0 1920 1080",
        ] {
            assert!(parse(args).is_none());
        }
    }

    #[test]
    fn capture_uses_only_selected_rectangle_in_top_down_order() {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bitmap = CreateBitmap(140, 120, 1, 32, null_mut());
            let old = SelectObject(dc, bitmap);
            SetPixel(dc, 20, 10, 0x332211);
            SetPixel(dc, 119, 109, 0x665544);
            let area = Area {
                x: 20,
                y: 10,
                width: 100,
                height: 100,
            };
            let mut pixels = vec![0; 10000];
            area.copy(dc, &mut pixels).unwrap();
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            assert_eq!(pixels[0] & 0xffffff, 0x112233);
            assert_eq!(pixels[9999] & 0xffffff, 0x445566);
        }
    }
}
