use super::*;

pub(super) const CLASS: &str = "VoXnip.Pin";
pub(super) const CONTEXT: u32 = WM_APP + 1;
pub(super) const BORDER: i32 = 2;

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_CONTEXTMENU => {
            PostMessageW(hwnd, CONTEXT, wp, lp);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub(super) struct Zoom {
    percent: i32,
    remainder: i32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            percent: 100,
            remainder: 0,
        }
    }
}

impl Zoom {
    pub(super) fn wheel(&mut self, delta: i16) -> Option<i32> {
        self.remainder += i32::from(delta);
        let steps = self.remainder / WHEEL_DELTA as i32;
        self.remainder %= WHEEL_DELTA as i32;
        let next = (self.percent + 10 * steps).clamp(10, 400);
        let changed = next != self.percent;
        self.percent = next;
        changed.then_some(next)
    }
}

pub(super) fn anchored(r: RECT, anchor: POINT, width: i32, height: i32) -> (i32, i32) {
    let origin = |p: i32, start: i32, end: i32, size: i32| {
        let old = (end - start - 2 * BORDER).max(1);
        let ratio = f64::from(p - start - BORDER) / f64::from(old);
        p - BORDER - (ratio * f64::from(size)).round() as i32
    };
    (
        origin(anchor.x, r.left, r.right, width),
        origin(anchor.y, r.top, r.bottom, height),
    )
}

pub(super) unsafe fn set_opacity(hwnd: HWND, percent: u8) -> bool {
    let alpha = (u16::from(percent) * 255 + 50) / 100;
    SetLayeredWindowAttributes(hwnd, 0, alpha as u8, LWA_ALPHA) != 0
}

pub(super) struct Window(pub(super) HWND);

impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

impl Window {
    pub(super) unsafe fn new(
        image: &Image,
        options: &Options,
        x: i32,
        y: i32,
    ) -> Result<Self, String> {
        let failed = menu::failure(&options.lang);
        let name: Vec<_> = CLASS.encode_utf16().chain([0]).collect();
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(failed.into());
        }
        let top = if options.editor.pin_top {
            WS_EX_TOPMOST
        } else {
            0
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | top,
            class.lpszClassName,
            w!("VoXnip"),
            WS_POPUP,
            x - BORDER,
            y - BORDER,
            image.width + 2 * BORDER,
            image.height + 2 * BORDER,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err(failed.into());
        }
        let window = Self(hwnd);
        system::canvas_keyboard(hwnd);
        window.opacity(options)?;
        Ok(window)
    }

    unsafe fn opacity(&self, options: &Options) -> Result<(), String> {
        if !set_opacity(self.0, options.editor.pin_alpha) {
            return Err(menu::failure(&options.lang).into());
        }
        Ok(())
    }

    pub(super) unsafe fn rect(&self) -> RECT {
        let mut r = RECT::default();
        GetWindowRect(self.0, &mut r);
        r
    }

    pub(super) unsafe fn visible_center(&self) -> POINT {
        // A zoomed pin may span several screens. Its geometric midpoint can
        // be off-screen, which would hide the whole pin on Ctrl+0.
        let mut screen = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST),
            &mut screen,
        );
        let mut r = RECT::default();
        if IntersectRect(&mut r, &self.rect(), &screen.rcWork) == 0 {
            r = self.rect();
        }
        POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        }
    }

    pub(super) unsafe fn show(&self, image: &Image, options: &Options) -> Result<(), String> {
        if IsWindowVisible(self.0) != 0 {
            InvalidateRect(self.0, null_mut(), 0);
            return Ok(());
        }
        // Windows caches the surface of a layered window while it is hidden.
        // Paint newly applied redactions before exposing that surface again.
        let failed = menu::failure(&options.lang);
        if SetLayeredWindowAttributes(self.0, 0, 0, LWA_ALPHA) == 0 {
            return Err(failed.into());
        }
        ShowWindow(self.0, SW_SHOWNA);
        let dc = GetDC(self.0);
        let ok = self.draw_frame(dc, image, options.accent);
        ReleaseDC(self.0, dc);
        if !ok {
            return Err(failed.into());
        }
        ValidateRect(self.0, null_mut());
        self.opacity(options)
    }

    pub(super) unsafe fn resize(&self, image: &Image, percent: i32, anchor: POINT) {
        let scaled = |d: i32| ((d * percent + 50) / 100).max(1);
        let (w, h) = (scaled(image.width), scaled(image.height));
        let (x, y) = anchored(self.rect(), anchor, w, h);
        SetWindowPos(
            self.0,
            null_mut(),
            x,
            y,
            w + 2 * BORDER,
            h + 2 * BORDER,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
        InvalidateRect(self.0, null_mut(), 0);
    }

    pub(super) unsafe fn paint(&self, image: &Image, accent: u32) {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(self.0, &mut paint);
        self.draw_frame(dc, image, accent);
        EndPaint(self.0, &paint);
    }

    unsafe fn draw_frame(&self, dc: HDC, image: &Image, accent: u32) -> bool {
        let mut rect = RECT::default();
        GetClientRect(self.0, &mut rect);
        draw(dc, rect, image, accent)
    }
}

pub(super) unsafe fn draw(dc: HDC, mut r: RECT, image: &Image, accent: u32) -> bool {
    // A dark hairline outside the theme accent keeps both edges off the photo.
    for color in [0x202530, accent] {
        SetDCBrushColor(dc, color.swap_bytes() >> 8);
        FrameRect(dc, &r, GetStockObject(DC_BRUSH));
        InflateRect(&mut r, -1, -1);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.width,
            biHeight: -image.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    if r.right - r.left < image.width || r.bottom - r.top < image.height {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
    } else {
        SetStretchBltMode(dc, COLORONCOLOR);
    }
    StretchDIBits(
        dc,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        0,
        0,
        image.width,
        image.height,
        image.pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    ) != 0
}
