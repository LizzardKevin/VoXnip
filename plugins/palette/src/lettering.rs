//! Use the same Windows type family as the editor. The mask contains only
//! grayscale coverage, so coloured ClearType fringes never reach the PNG.
use crate::{colors::luminance, rgb::Image};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

const SCALE: usize = 3;
pub struct Font {
    dc: HDC,
    font: HFONT,
    bitmap: HBITMAP,
    old_font: HGDIOBJ,
    old_bitmap: HGDIOBJ,
    pixels: *mut u32,
    stride: usize,
    height: usize,
}

impl Font {
    pub fn new(size: usize) -> Option<Self> {
        let stride = size * SCALE * 6;
        let height = size * SCALE * 2;
        // All handles belong to this thread and are released on failure too.
        unsafe {
            let mut f = Self {
                dc: CreateCompatibleDC(null_mut()),
                bitmap: null_mut(),
                font: null_mut(),
                old_bitmap: null_mut(),
                old_font: null_mut(),
                pixels: null_mut(),
                stride,
                height,
            };
            if f.dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: stride as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            f.bitmap = CreateDIBSection(f.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            f.pixels = bits.cast();
            f.font = CreateFontW(
                -((size * SCALE) as i32),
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
                ANTIALIASED_QUALITY as u32,
                DEFAULT_PITCH as u32,
                windows_sys::core::w!("Segoe UI"),
            );
            if bits.is_null() || f.bitmap.is_null() || f.font.is_null() {
                return None;
            }
            f.old_bitmap = SelectObject(f.dc, f.bitmap);
            f.old_font = SelectObject(f.dc, f.font);
            if f.old_bitmap.is_null() || f.old_font.is_null() {
                return None;
            }
            SetTextColor(f.dc, 0xffffff);
            SetBkColor(f.dc, 0);
            Some(f)
        }
    }
    pub fn label(
        &mut self,
        out: &mut Image,
        rgb: [u8; 3],
        x: usize,
        y: usize,
        right: bool,
    ) -> Option<()> {
        let [r, g, b] = rgb;
        let text = format!("#{r:02X}{g:02X}{b:02X}");
        let wide: Vec<_> = text.encode_utf16().collect();
        let mut bounds = SIZE::default();
        let w;
        let h;
        // Flush before borrowing the top-down DIB and only inspect its text rectangle.
        let mask = unsafe {
            if GetTextExtentPoint32W(self.dc, wide.as_ptr(), 7, &mut bounds) == 0 {
                return None;
            }
            w = bounds.cx as usize;
            h = bounds.cy as usize;
            if w > self.stride
                || h > self.height
                || TextOutW(self.dc, 0, 0, wide.as_ptr(), 7) == 0
                || GdiFlush() == 0
            {
                return None;
            }
            std::slice::from_raw_parts(self.pixels, self.height * self.stride)
        };
        let left = x.checked_sub(if right { w / SCALE } else { w / SCALE / 2 })?;
        let top = y.checked_sub(h / SCALE / 2)?;
        if left + w / SCALE > out.width || top + h / SCALE > out.height {
            return None;
        }
        // The brighter of black/white against the exact sRGB fill is always >= 4.58:1.
        let ink = if luminance(rgb) > 0.179 { 0u32 } else { 255 };
        let max = (SCALE * SCALE) as u32 * 255;
        for row in 0..h / SCALE {
            for col in 0..w / SCALE {
                let mut sum = 0;
                for j in 0..SCALE {
                    let i = (row * SCALE + j) * self.stride + col * SCALE;
                    sum += mask[i..i + SCALE].iter().map(|p| p & 255).sum::<u32>();
                }
                if sum != 0 {
                    out.pixels[(top + row) * out.width + left + col] =
                        rgb.map(|v| ((v as u32 * (max - sum) + ink * sum + max / 2) / max) as u8);
                }
            }
        }
        Some(())
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            if !self.old_bitmap.is_null() {
                SelectObject(self.dc, self.old_bitmap);
            }
            if !self.old_font.is_null() {
                SelectObject(self.dc, self.old_font);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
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
