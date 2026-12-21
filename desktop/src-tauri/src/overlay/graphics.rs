use super::*;
use std::{mem::size_of, slice};
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

// The standard CF_DIB identifier. windows-sys puts it in the unrelated Ole feature.
const CF_DIB: u32 = 8;
const MEMORY_ERROR: &str = "内存不足，无法准备截图。";

fn header(width: i32, height: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    }
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
}

impl Surface {
    unsafe fn new(width: i32, height: i32) -> Result<Self, String> {
        let mut surface = Self {
            dc: CreateCompatibleDC(null_mut()),
            bitmap: null_mut(),
            previous: null_mut(),
            pixels: null_mut(),
        };
        if surface.dc.is_null() {
            return Err(MEMORY_ERROR.into());
        }
        // A top-down DIB shares the selection's coordinate system, including
        // monitors whose absolute origin is above or to the left of (0, 0).
        let info = BITMAPINFO {
            bmiHeader: header(width, -height),
            ..Default::default()
        };
        let mut bits = null_mut();
        surface.bitmap =
            CreateDIBSection(surface.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if surface.bitmap.is_null() || bits.is_null() {
            return Err(MEMORY_ERROR.into());
        }
        surface.previous = SelectObject(surface.dc, surface.bitmap);
        if surface.previous.is_null() {
            return Err("无法准备截图画面。".into());
        }
        surface.pixels = bits.cast();
        Ok(surface)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

pub(super) struct Frame {
    original: Surface,
    shaded: Surface,
    bounds: Area,
}

impl Frame {
    pub unsafe fn freeze(desktop: Area, options: &Options) -> Result<Self, String> {
        let (w, h) = (desktop.width, desktop.height);
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > (i32::MAX / 4) as i64 {
            return Err("当前桌面尺寸不支持截图。".into());
        }
        let original = Surface::new(w, h)?;
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("无法读取桌面。".into());
        }
        let captured = BitBlt(
            original.dc,
            0,
            0,
            w,
            h,
            screen,
            desktop.x,
            desktop.y,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(null_mut(), screen);
        if captured == 0 {
            return Err("无法截取当前桌面。".into());
        }

        // Shade once. Every repaint thereafter only reads these two surfaces.
        let shaded = Surface::new(w, h)?;
        let blend = BLENDFUNCTION {
            SourceConstantAlpha: ((100 - options.shade.min(100)) as u16 * 255 / 100) as u8,
            ..Default::default()
        };
        if PatBlt(shaded.dc, 0, 0, w, h, BLACKNESS) == 0
            || GdiAlphaBlend(shaded.dc, 0, 0, w, h, original.dc, 0, 0, w, h, blend) == 0
        {
            return Err("无法准备截图预览。".into());
        }
        Ok(Self {
            original,
            shaded,
            bounds: Area::new(0, 0, w, h),
        })
    }

    pub unsafe fn paint(&self, hwnd: HWND, s: &Selection, options: &Options) -> Result<(), String> {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        if dc.is_null() {
            return Err("无法显示截图窗口。".into());
        }
        let mut ok = true;
        let saved = SaveDC(dc);
        if let Some((a, _)) = s.visible() {
            // Paint the selected pixels exactly once to avoid flashing the dim
            // layer through the selection during a drag.
            ok = BitBlt(
                dc,
                a.x,
                a.y,
                a.width,
                a.height,
                self.original.dc,
                a.x,
                a.y,
                SRCCOPY,
            ) != 0;
            ExcludeClipRect(dc, a.x, a.y, a.right(), a.bottom());
        }
        let r = ps.rcPaint;
        ok &= BitBlt(
            dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            self.shaded.dc,
            r.left,
            r.top,
            SRCCOPY,
        ) != 0;
        RestoreDC(dc, saved);
        if let Some((area, layout)) = s.visible() {
            draw_controls(dc, area, layout, options, s.hover);
        }
        EndPaint(hwnd, &ps);
        if !ok {
            return Err("无法显示截图预览。".into());
        }
        Ok(())
    }

    pub unsafe fn copy(&self, hwnd: HWND, area: Area) -> Result<(), String> {
        if area.width <= 0
            || area.height <= 0
            || area.x < 0
            || area.y < 0
            || area.right() > self.bounds.width
            || area.bottom() > self.bounds.height
        {
            return Err("选区超出截图范围。".into());
        }
        if GdiFlush() == 0 {
            return Err("无法读取截图。".into());
        }
        let (width, height) = (self.bounds.width as usize, self.bounds.height as usize);
        let source = slice::from_raw_parts(self.original.pixels, width * height);
        let count = area.width as usize * area.height as usize;
        let dib = ClipboardBlock::new(size_of::<BITMAPINFOHEADER>() + count * 4)?;
        let ptr = GlobalLock(dib.0).cast::<BITMAPINFOHEADER>();
        if ptr.is_null() {
            return Err(MEMORY_ERROR.into());
        }
        ptr.write(header(area.width, area.height));
        let pixels = slice::from_raw_parts_mut(ptr.add(1).cast::<u32>(), count);
        crop_bottom_up(source, width, area, pixels);
        GlobalUnlock(dib.0);

        // Do not open or empty the user's clipboard until the selected image
        // is complete. Successful SetClipboardData transfers ownership to Windows.
        if OpenClipboard(hwnd) == 0 {
            return Err("剪贴板正被占用，请稍后再试。".into());
        }
        let result = publish(dib);
        CloseClipboard();
        result
    }
}

fn crop_bottom_up(source: &[u32], stride: usize, area: Area, pixels: &mut [u32]) {
    // Standard positive-height CF_DIB rows run bottom to top. Screen captures
    // can have undefined alpha, so make every exported pixel opaque.
    for (row, dst) in pixels
        .chunks_exact_mut(area.width as usize)
        .rev()
        .enumerate()
    {
        let start = (area.y as usize + row) * stride + area.x as usize;
        for (out, &pixel) in dst.iter_mut().zip(&source[start..]) {
            *out = pixel | 0xff00_0000;
        }
    }
}

struct ClipboardBlock(HGLOBAL);

impl ClipboardBlock {
    unsafe fn new(size: usize) -> Result<Self, String> {
        let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size);
        if handle.is_null() {
            return Err(MEMORY_ERROR.into());
        }
        Ok(Self(handle))
    }

    unsafe fn transfer(self, format: u32) -> Result<(), String> {
        if SetClipboardData(format, self.0).is_null() {
            return Err("无法将截图复制到剪贴板。".into());
        }
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for ClipboardBlock {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.0);
        }
    }
}

unsafe fn publish(dib: ClipboardBlock) -> Result<(), String> {
    if EmptyClipboard() == 0 {
        return Err("无法更新剪贴板。".into());
    }
    #[cfg(feature = "acceptance")]
    {
        // Mark only our test frames so restoring the pre-test clipboard cannot
        // overwrite a new image copied in another application.
        let marker: Vec<_> = format!("VoXnip.Acceptance.{}\0", std::process::id())
            .encode_utf16()
            .collect();
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("CanIncludeInClipboardHistory"),
            w!("CanUploadToCloudClipboard"),
            marker.as_ptr(),
        ] {
            let format = RegisterClipboardFormatW(name);
            if format == 0 {
                return Err("无法设置测试截图的剪贴板标记。".into());
            }
            ClipboardBlock::new(size_of::<u32>())?.transfer(format)?;
        }
    }
    dib.transfer(CF_DIB)
}

// UI colors are supplied as #RRGGBB. Windows COLORREF stores red first.
fn color(rgb: u32) -> COLORREF {
    rgb.swap_bytes() >> 8
}

unsafe fn rounded(dc: HDC, a: Area, radius: i32, fill: u32, edge: u32) {
    SetDCPenColor(dc, color(edge));
    SetDCBrushColor(dc, color(fill));
    RoundRect(dc, a.x, a.y, a.right(), a.bottom(), 2 * radius, 2 * radius);
}

unsafe fn label(dc: HDC, a: Area, text: &str, size: i32, rgb: u32, lang: &str) {
    let face = match lang {
        "zh" => w!("Microsoft YaHei UI"),
        "ja" => w!("Yu Gothic UI"),
        "ko" => w!("Malgun Gothic"),
        _ => w!("Segoe UI"),
    };
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        FW_SEMIBOLD as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        face,
    );
    let old = SelectObject(dc, font);
    let text: Vec<_> = text.encode_utf16().collect();
    SetTextColor(dc, color(rgb));
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut a.rect(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}

unsafe fn draw_controls(dc: HDC, area: Area, l: Layout, options: &Options, hover: Option<Action>) {
    let px = |n| l.px(n);
    let accent = options.accent;
    let brush = GetStockObject(DC_BRUSH);
    SelectObject(dc, brush);
    SelectObject(dc, GetStockObject(DC_PEN));
    SetBkMode(dc, TRANSPARENT as i32);
    SetDCBrushColor(dc, color(accent));
    for offset in 0..px(options.edge).max(1) {
        FrameRect(dc, &area.inset(-offset).rect(), brush);
    }
    if options.measure {
        let size = format!("{} × {}", area.width, area.height);
        rounded(dc, l.measure, px(6), 0x1b1e23, 0x43474e);
        label(dc, l.measure, &size, px(13), 0xffffff, "en");
    }
    if !l.show_bar {
        return;
    }
    let (panel, outline, ink, over) = if options.dark {
        (0x232528, 0x494c51, 0xf4f5f6, 0x3b3e42)
    } else {
        (0xffffff, 0xd5dae0, 0x242831, 0xecf0f5)
    };
    rounded(dc, l.bar, px(18), panel, outline);
    if hover == Some(Action::Cancel) {
        rounded(dc, l.cancel, px(12), over, over);
    }
    label(dc, l.cancel, "×", px(24), ink, "en");
    let fill = if hover == Some(Action::Copy) {
        accent - ((accent & 0xf0f0f0) >> 4)
    } else {
        accent
    };
    rounded(dc, l.copy, px(12), fill, fill);
    let lang = options.lang.split('-').next().unwrap_or_default();
    let copy = match lang {
        "zh" => "复制",
        "fr" => "Copier",
        "ja" => "コピー",
        "es" => "Copiar",
        "ko" => "복사",
        _ => "Copy",
    };
    label(dc, l.copy, copy, px(14), 0x141820, lang);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_preserves_color_and_excludes_unselected_pixels() {
        let desktop = [
            0, 0, 0, 0, 0, 0x010203, 0x88abcdef, 0, 0, 0x123456, 0x654321, 0,
        ];
        let mut copy = [0; 4];
        crop_bottom_up(&desktop, 4, Area::new(1, 1, 2, 2), &mut copy);
        assert_eq!(copy, [0xff123456, 0xff654321, 0xff010203, 0xffabcdef]);
        assert_eq!(color(0x82d3ff), 0xffd382);
    }
}
