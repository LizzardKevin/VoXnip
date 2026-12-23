//! The frozen source is immutable after opening a session. Tools and guides
//! are drawn on a separate DIB. Preview and export share one flattened crop.
use super::{
    board::Board,
    paint::{Label, Palette},
    scene::Scene,
    *,
};
use crate::{markup::HistoryPoint, output::Image};
use std::{mem::size_of, slice};

const MEMORY: &str = "内存不足，无法准备截图。";
const INCOMPLETE: &str = "无法完整绘制标注，已阻止输出。";

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
    len: usize,
}

impl Surface {
    unsafe fn new(width: i32, height: i32) -> Result<Self, String> {
        if width <= 0
            || height <= 0
            || i64::from(width) * i64::from(height) > i64::from(i32::MAX) / 4
        {
            return Err("当前桌面尺寸不支持截图。".into());
        }
        let mut surface = Self {
            dc: CreateCompatibleDC(null_mut()),
            bitmap: null_mut(),
            previous: null_mut(),
            pixels: null_mut(),
            len: (width * height) as usize,
        };
        if surface.dc.is_null() {
            return Err(MEMORY.into());
        }
        let info = BITMAPINFO {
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
        let mut bits = null_mut();
        surface.bitmap =
            CreateDIBSection(surface.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if surface.bitmap.is_null() || bits.is_null() {
            return Err(MEMORY.into());
        }
        surface.previous = SelectObject(surface.dc, surface.bitmap);
        if surface.previous.is_null() {
            return Err("无法准备截图画面。".into());
        }
        surface.pixels = bits.cast();
        Ok(surface)
    }

    // DIBs are accessed exclusively on their creating thread. Call GdiFlush
    // before taking these slices if Windows previously used this DC.
    fn data(&self) -> &[u32] {
        unsafe { slice::from_raw_parts(self.pixels, self.len) }
    }
    fn data_mut(&mut self) -> &mut [u32] {
        unsafe { slice::from_raw_parts_mut(self.pixels, self.len) }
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

struct Layer {
    area: Area,
    revision: u64,
    committed: Option<HistoryPoint>,
    image: Image,
}

pub(super) struct Frame {
    source: Surface,
    shade: Surface,
    back: Surface,
    bounds: Area,
    layer: Option<Layer>,
    /// Only present while drawing a new topmost mark. Never cache the
    /// desktop or a flattened edit in the document's undo history.
    underlay: Option<Layer>,
}

impl Frame {
    unsafe fn read_screen(desktop: Area) -> Result<Surface, String> {
        let (w, h) = (desktop.width, desktop.height);
        let source = Surface::new(w, h)?;
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("无法读取桌面。".into());
        }
        let ok = BitBlt(
            source.dc,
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
        if ok == 0 {
            return Err("无法截取当前桌面。".into());
        }
        Ok(source)
    }

    pub unsafe fn freeze(desktop: Area, options: &Options) -> Result<Self, String> {
        let (w, h) = (desktop.width, desktop.height);
        let source = Self::read_screen(desktop)?;
        let shade = Surface::new(w, h)?;
        let blend = BLENDFUNCTION {
            SourceConstantAlpha: ((100 - options.shade.min(100)) as u16 * 255 / 100) as u8,
            ..Default::default()
        };
        if PatBlt(shade.dc, 0, 0, w, h, BLACKNESS) == 0
            || GdiAlphaBlend(shade.dc, 0, 0, w, h, source.dc, 0, 0, w, h, blend) == 0
            || GdiFlush() == 0
        {
            return Err("无法准备截图预览。".into());
        }
        Ok(Self {
            source,
            shade,
            back: Surface::new(w, h)?,
            bounds: Area::new(0, 0, w, h),
            layer: None,
            underlay: None,
        })
    }

    pub(super) fn sample_region(area: Area) -> Option<Vec<u32>> {
        let surface = unsafe { Self::read_screen(area) }.ok()?;
        (unsafe { GdiFlush() } != 0).then(|| surface.data().to_vec())
    }

    pub fn place_pin(&mut self, area: Area, image: &Image) {
        put_image(
            self.source.data_mut(),
            self.bounds.width,
            area,
            &image.pixels,
        );
    }

    pub fn crop(&self, area: Area) -> Result<Image, String> {
        if area.intersection(self.bounds) != Some(area) {
            return Err("选区超出截图范围。".into());
        }
        Ok(crop_image(
            self.source.data(),
            self.bounds.width as usize,
            area,
        ))
    }

    fn compose(&mut self, b: &Board, area: Option<Area>) -> Result<(), String> {
        let Some(area) = area.filter(|_| !b.doc.marks().is_empty() || b.draft.is_some()) else {
            self.layer = None;
            self.underlay = None;
            return Ok(());
        };
        if self
            .layer
            .as_ref()
            .is_some_and(|l| l.area == area && l.revision == b.revision)
        {
            return Ok(());
        }
        let position = b.doc.history_point();
        let top = b.showing().filter(|_| {
            !b.doc.marks().is_empty() && b.draft.as_ref().is_some_and(|d| d.replace.is_none())
        });
        let image = if let Some(mark) = top {
            let mut image = self.draft_background(b, area, position)?;
            if !b.doc.render_top(&mut image.pixels, area.into(), mark) {
                return Err(INCOMPLETE.into());
            }
            image
        } else {
            // A replacement may lie below a mask. Replay the complete stack
            // in its original order instead of painting it over the mask.
            self.underlay = None;
            let mut image = self.crop(area)?;
            if !b.render(&mut image.pixels, area) {
                return Err(INCOMPLETE.into());
            }
            image
        };
        self.layer = Some(Layer {
            area,
            revision: b.revision,
            committed: b.draft.is_none().then_some(position),
            image,
        });
        Ok(())
    }

    fn draft_background(
        &mut self,
        b: &Board,
        area: Area,
        position: HistoryPoint,
    ) -> Result<Image, String> {
        let matches = |l: &Layer| l.area == area && l.committed == Some(position);
        if self.layer.as_ref().is_some_and(matches) {
            self.underlay = self.layer.take();
        }
        if !self.underlay.as_ref().is_some_and(matches) {
            let mut image = self.crop(area)?;
            if !b.doc.render(&mut image.pixels, area.into(), None, None) {
                return Err(INCOMPLETE.into());
            }
            self.underlay = Some(Layer {
                area,
                revision: b.revision,
                committed: Some(position),
                image,
            });
        }
        let base = &self.underlay.as_ref().ok_or(INCOMPLETE)?.image;
        let mut pixels = self
            .layer
            .take()
            .map(|l| l.image.pixels)
            .unwrap_or_default();
        pixels.clone_from(&base.pixels);
        Ok(Image {
            width: area.width,
            height: area.height,
            pixels,
        })
    }

    pub fn final_image(&mut self, b: &Board, area: Area) -> Result<output::Rendered, String> {
        if b.draft.is_some() || b.crop() != Some(area) {
            return Err(INCOMPLETE.into());
        }
        self.compose(b, Some(area))?;
        if let Some(layer) = self.layer.take() {
            Ok(output::Rendered(layer.image))
        } else {
            self.crop(area).map(output::Rendered)
        }
    }

    pub fn sample(&mut self, board: &Board, p: Point) -> Result<u32, String> {
        // Input can arrive before WM_PAINT, or just after an export consumed
        // the preview. A stale frame must not reveal ink below a fresh mask.
        self.compose(board, board.crop())?;
        Ok(visible_pixel(
            self.source.data(),
            self.bounds,
            self.layer.as_ref(),
            p,
        ))
    }

    unsafe fn render(&mut self, s: &Scene<'_>) -> Result<(), String> {
        let area = s.current_crop();
        self.compose(&s.board, area)?;
        GdiFlush();
        let width = self.bounds.width;
        let source = self.source.data();
        let stage = self.back.data_mut();
        stage.copy_from_slice(self.shade.data());
        if let Some((rect, pixels)) = s.playing_frame() {
            put_image(stage, width, rect, pixels);
        } else if let Some(layer) = &self.layer {
            put_image(stage, width, layer.area, &layer.image.pixels);
        } else if let Some(r) = area {
            if r.intersection(self.bounds) != Some(r) {
                return Err("预览区域超出屏幕。".into());
            }
            for y in r.y..r.bottom() {
                let start = (y * width + r.x) as usize;
                let range = start..start + r.width as usize;
                stage[range.clone()].copy_from_slice(&source[range]);
            }
        }
        let mut palette = Palette::new(stage, width, self.bounds.height);
        s.draw(&mut palette, |p| {
            visible_pixel(source, self.bounds, self.layer.as_ref(), p)
        });
        let labels = palette.labels;
        let dc = self.back.dc;
        SetBkMode(dc, TRANSPARENT as i32);
        for label in labels {
            draw_label(dc, label, &s.options.lang);
        }
        Ok(())
    }

    pub unsafe fn first_frame(&mut self, hwnd: HWND, s: &Scene<'_>) -> Result<(), String> {
        self.render(s)?;
        ShowWindow(hwnd, SW_SHOW);
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err("无法显示截图。".into());
        }
        let ok = BitBlt(
            dc,
            0,
            0,
            self.bounds.width,
            self.bounds.height,
            self.back.dc,
            0,
            0,
            SRCCOPY,
        );
        ReleaseDC(hwnd, dc);
        if ok == 0 {
            return Err("无法显示截图。".into());
        }
        ValidateRect(hwnd, null_mut());
        Ok(())
    }

    pub unsafe fn paint(&mut self, hwnd: HWND, s: &Scene<'_>) -> Result<(), String> {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        if dc.is_null() {
            return Err("无法显示截图。".into());
        }
        let r = ps.rcPaint;
        let result = self.render(s).and_then(|_| {
            if BitBlt(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                self.back.dc,
                r.left,
                r.top,
                SRCCOPY,
            ) == 0
            {
                Err("截图预览绘制失败。".into())
            } else {
                Ok(())
            }
        });
        EndPaint(hwnd, &ps);
        result
    }
}

fn put_image(destination: &mut [u32], width: i32, area: Area, pixels: &[u32]) {
    for (y, row) in pixels.chunks_exact(area.width as usize).enumerate() {
        let first = ((area.y + y as i32) * width + area.x) as usize;
        destination[first..first + row.len()].copy_from_slice(row)
    }
}

fn crop_image(source: &[u32], stride: usize, area: Area) -> Image {
    let mut pixels = Vec::with_capacity((area.width * area.height) as usize);
    for y in area.y..area.bottom() {
        let first = y as usize * stride + area.x as usize;
        pixels.extend(
            source[first..first + area.width as usize]
                .iter()
                .map(|p| p | 0xff00_0000),
        );
    }
    Image {
        width: area.width,
        height: area.height,
        pixels,
    }
}

fn visible_pixel(source: &[u32], bounds: Area, layer: Option<&Layer>, point: Point) -> u32 {
    let p = bounds.clamp(point);
    let (pixels, index) = if let Some(l) = layer.filter(|l| l.area.contains(p)) {
        (
            &l.image.pixels[..],
            (p.1 - l.area.y) * l.area.width + p.0 - l.area.x,
        )
    } else {
        (source, p.1 * bounds.width + p.0)
    };
    pixels[index as usize] & 0xffffff
}

fn color(rgb: u32) -> COLORREF {
    rgb.swap_bytes() >> 8
}

unsafe fn draw_label(dc: HDC, label: Label, language: &str) {
    let face = match language {
        "zh" => w!("Microsoft YaHei UI"),
        "ja" => w!("Yu Gothic UI"),
        "ko" => w!("Malgun Gothic"),
        _ => w!("Segoe UI"),
    };
    let font = CreateFontW(
        -label.size,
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
    let text = label.text.encode_utf16().collect::<Vec<_>>();
    SetTextColor(dc, color(label.color));
    let alignment = if label.left { DT_LEFT } else { DT_CENTER };
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut label.area.rect(),
        alignment | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}

#[cfg(test)]
mod tests;
