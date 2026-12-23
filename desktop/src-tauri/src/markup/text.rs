//! Rasterize DirectWrite's shaped glyph runs into grayscale coverage without
//! a screen DC, ClearType fringes or a second text layout pass.
use super::{layout::Shaped, mix, shape::rect_path, Canvas, Mark, Point, Rect, Style, Tool};
use std::{cell::RefCell, ffi::c_void};
use tiny_skia::{PathBuilder, Stroke};
use windows::{
    core::{implement, ComObject, IUnknown, Ref, Result, BOOL},
    Win32::{
        Foundation::{E_NOTIMPL, E_POINTER},
        Graphics::DirectWrite::*,
    },
};

#[implement(IDWriteTextRenderer)]
struct Renderer {
    factory: IDWriteFactory2,
    w: i32,
    h: i32,
    alpha: RefCell<Vec<u8>>,
}

impl IDWritePixelSnapping_Impl for Renderer_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const c_void, t: *mut DWRITE_MATRIX) -> Result<()> {
        if t.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: DirectWrite passed a non-null output matrix.
        unsafe {
            *t = DWRITE_MATRIX {
                m11: 1.,
                m22: 1.,
                ..Default::default()
            };
        }
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.)
    }
}

impl IDWriteTextRenderer_Impl for Renderer_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite owns the shaped run throughout this callback.
        unsafe {
            let analysis = self.factory.CreateGlyphRunAnalysis(
                run,
                Some(&DWRITE_MATRIX {
                    m11: 2.,
                    m22: 2.,
                    ..Default::default()
                }),
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                mode,
                DWRITE_GRID_FIT_MODE_DISABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                x,
                y,
            )?;
            let kind = DWRITE_TEXTURE_ALIASED_1x1;
            let mut r = analysis.GetAlphaTextureBounds(kind)?;
            r.left = r.left.max(0);
            r.top = r.top.max(0);
            r.right = r.right.min(self.w);
            r.bottom = r.bottom.min(self.h);
            if r.right <= r.left || r.bottom <= r.top {
                return Ok(());
            }
            let w = (r.right - r.left) as usize;
            let mut run_alpha = vec![0; w * (r.bottom - r.top) as usize];
            analysis.CreateAlphaTexture(kind, &r, &mut run_alpha)?;
            let mut alpha = self.alpha.borrow_mut();
            for (y, row) in run_alpha.chunks_exact(w).enumerate() {
                let pos = (r.top as usize + y) * self.w as usize + r.left as usize;
                for (a, b) in alpha[pos..pos + w].iter_mut().zip(row) {
                    *a = (*a).max(*b);
                }
            }
            Ok(())
        }
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

fn raster(layout: &Shaped, area: Rect) -> Option<Glyphs> {
    // Use a double-resolution mask for fine stems at small font sizes.
    let renderer = ComObject::new(Renderer {
        factory: layout.factory.clone(),
        w: area.w * 2,
        h: area.h * 2,
        alpha: RefCell::new(vec![0; area.w as usize * area.h as usize * 4]),
    });
    // SAFETY: the layout and the renderer both live through the synchronous draw.
    unsafe {
        layout
            .native
            .Draw(
                None,
                &*renderer.as_interface::<IDWriteTextRenderer>(),
                (layout.origin.x - area.x) as f32,
                (layout.origin.y - area.y) as f32,
            )
            .ok()?;
    }
    let source = renderer.get().alpha.take();
    let mut alpha = Vec::with_capacity(source.len() / 4);
    for pair in source.chunks_exact(area.w as usize * 4) {
        let (top, bottom) = pair.split_at(area.w as usize * 2);
        for ([a, b], [c, d]) in top.as_chunks::<2>().0.iter().zip(bottom.as_chunks::<2>().0) {
            alpha.push(((*a as u16 + *b as u16 + *c as u16 + *d as u16 + 2) / 4) as u8);
        }
    }
    Some(Glyphs { area, alpha })
}

struct Glyphs {
    area: Rect,
    alpha: Vec<u8>,
}

impl Glyphs {
    fn ink_bounds(&self) -> Option<Rect> {
        let (mut left, mut top, mut right, mut bottom) = (self.area.w, self.area.h, 0, 0);
        for (i, &a) in self.alpha.iter().enumerate() {
            if a == 0 {
                continue;
            }
            let x = i as i32 % self.area.w;
            let y = i as i32 / self.area.w;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        (left < right && top < bottom).then_some(Rect {
            x: self.area.x + left,
            y: self.area.y + top,
            w: right - left,
            h: bottom - top,
        })
    }

    fn centre_ink(&mut self, at: Point) {
        if let Some(r) = self.ink_bounds() {
            self.area.x += at.x - (r.x + r.w / 2);
            self.area.y += at.y - (r.y + r.h / 2);
        }
    }

    fn outline(&self, radius: i32) -> Self {
        let mut alpha = vec![0; self.alpha.len()];
        let w = self.area.w;
        let h = self.area.h;
        // Dilate the grayscale mask with a circular, antialiased border.
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let coverage = (radius as f32 + 1. - (dx as f32).hypot(dy as f32)).clamp(0., 1.);
                if coverage == 0. {
                    continue;
                }
                let weight = (coverage * 255.).round() as u32;
                for y in 0.max(-dy)..h.min(h - dy) {
                    let x = 0.max(-dx);
                    let count = (w - dx.abs()).max(0) as usize;
                    let from = (y * w + x) as usize;
                    let to = ((y + dy) * w + x + dx) as usize;
                    if count == 0 {
                        continue;
                    }
                    for (dest, &a) in alpha[to..to + count]
                        .iter_mut()
                        .zip(&self.alpha[from..from + count])
                    {
                        *dest = (*dest).max(((a as u32 * weight + 127) / 255) as u8);
                    }
                }
            }
        }
        Self {
            area: self.area,
            alpha,
        }
    }
}

fn contrast(color: u32) -> u32 {
    let [b, g, r, _] = color.to_le_bytes();
    if 299 * r as u32 + 587 * g as u32 + 114 * (b as u32) < 148000 {
        0xffffff
    } else {
        0x101318
    }
}

impl Mark {
    /// Visible pixels exclude the font's ascent/descent padding.
    pub(crate) fn text_ink(&self) -> Option<(Rect, i32, i32)> {
        let layout = self.shaped()?;
        if !layout.fits || i64::from(layout.ink.w) * i64::from(layout.ink.h) > 4_000_000 {
            return None;
        }
        Some((
            raster(&layout, layout.ink)?.ink_bounds()?,
            layout.font,
            layout.ink.h,
        ))
    }

    fn font_px(&self) -> i32 {
        self.style.font.clamp(8, 256)
    }
    pub(super) fn text_bounds(&self) -> Option<Rect> {
        Some(self.shaped()?.bounds)
    }

    pub(super) fn radius(&self) -> i32 {
        ((self.font_px() * 19 + 16) / 32).max(10)
    }

    pub(super) fn badge_bounds(&self) -> Rect {
        Rect {
            x: self.a.x,
            y: self.a.y,
            w: 0,
            h: 0,
        }
        .pad(self.radius())
    }
}

impl Canvas<'_> {
    fn glyphs(&mut self, ink: &Glyphs, color: u32) {
        let Some(r) = ink.area.intersect(self.view) else {
            return;
        };
        for y in r.y..r.bottom() {
            let base = self.index(r.x, y);
            let from = ((y - ink.area.y) * ink.area.w + r.x - ink.area.x) as usize;
            for (pixel, &a) in self.pixels[base..base + r.w as usize]
                .iter_mut()
                .zip(&ink.alpha[from..])
            {
                if a != 0 {
                    *pixel = mix(*pixel, color, a as u32 + u32::from(a >= 128));
                }
            }
        }
    }

    pub(super) fn text(&mut self, m: &Mark) -> Option<()> {
        let layout = m.shaped()?;
        if !layout.fits {
            return Some(());
        }
        let key = contrast(m.style.color);
        if m.style.background {
            self.fill(
                &rect_path(layout.bounds, (layout.font / 5) as f32)?,
                key,
                224,
            )?;
        }
        let Some(area) = layout.ink.intersect(self.view.pad(layout.stroke)) else {
            return Some(());
        };
        let ink = raster(&layout, area)?;
        if layout.stroke > 0 {
            self.glyphs(&ink.outline(layout.stroke), key);
        }
        self.glyphs(&ink, m.style.color);
        Some(())
    }

    pub(super) fn badge(&mut self, m: &Mark) -> Option<()> {
        if m.badge_bounds().intersect(self.view).is_none() {
            return Some(());
        }
        let radius = m.radius();
        let weight = (radius as f32 * 0.15).max(2.);
        let filled = m.style.fill;
        let r = if filled {
            radius as f32
        } else {
            radius as f32 - weight * 0.5
        };
        let mut circle = PathBuilder::from_circle(m.a.x as f32, m.a.y as f32, r)?;
        if !filled {
            circle = circle.stroke(
                &Stroke {
                    width: weight,
                    ..Stroke::default()
                },
                1.,
            )?;
        }
        self.fill(&circle, m.style.color, 255)?;
        let label = if m.style.letters {
            char::from(b'A' + (m.n.saturating_sub(1) % 26) as u8).to_string()
        } else {
            m.n.to_string()
        };
        let size = (radius * 5 / 4)
            .min(radius * 5 / (2 * label.len() as i32))
            .max(6);
        let mut text = Mark::new(
            Tool::Text,
            m.a,
            &Style {
                face: "Segoe UI".into(),
                bold: true,
                font: size,
                ..Style::default()
            },
            m.at_ms,
        );
        text.text = label;
        let layout = text.shaped()?;
        let mut ink = raster(&layout, layout.ink.pad(2))?;
        ink.centre_ink(m.a);
        self.glyphs(
            &ink,
            if filled {
                contrast(m.style.color)
            } else {
                m.style.color
            },
        );
        Some(())
    }
}
