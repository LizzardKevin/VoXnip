//! System cursors move independently of the frozen frame. Their pixels cannot
//! appear in a saved image, a color sample, a pin or a replay.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::overlay) struct Tip {
    pub diameter: Option<i32>,
    pub color: Option<u32>,
    pub dpi: i32,
}

impl Tip {
    fn geometry(self) -> (i32, i32, i32) {
        let radius = (self.diameter.unwrap_or_default() + 1) / 2;
        let dot = (5 * self.dpi + 48) / 96;
        let offset = if radius == 0 {
            (12 * self.dpi + 48) / 96
        } else {
            ((radius + dot + 3) as f32 * std::f32::consts::FRAC_1_SQRT_2).ceil() as i32
        };
        let half = (offset + dot + 3).max(radius + 3);
        (half, dot, offset)
    }

    // The Win32 color cursor uses premultiplied BGRA. White plus an outside
    // dark hairline keeps the footprint legible on both light and dark work.
    fn pixel(self, x: i32, y: i32) -> u32 {
        let (_, dot, offset) = self.geometry();
        let alpha = |rgb: u32, coverage: f32| {
            let a = (coverage.clamp(0., 1.) * 255.).round() as u32;
            (a << 24) | (paint::mix(0, rgb, if a == 255 { 256 } else { a }) & 0xffffff)
        };
        if let Some(color) = self.color {
            let edge = ((x - offset) as f32).hypot((y + offset) as f32) - dot as f32;
            if edge < 1.5 {
                let rim = paint::contrast(color);
                return alpha(
                    paint::mix(color, rim, ((edge + 0.5).clamp(0., 1.) * 256.) as u32),
                    1.5 - edge,
                );
            }
        }
        let d = if let Some(diameter) = self.diameter {
            ((x as f32).hypot(y as f32) - diameter as f32 * 0.5).abs()
        } else {
            let (a, b) = (x.abs(), y.abs());
            a.min(b).max(a.max(b) - (8 * self.dpi + 48) / 96) as f32
        };
        let c = paint::mix(0xffffff, 0x11151c, ((d - 0.3).clamp(0., 1.) * 256.) as u32);
        alpha(c, 1.85 - d)
    }

    fn create(self) -> Option<OwnedCursor> {
        let half = self.geometry().0;
        let side = half * 2 + 1;
        // SAFETY: Surface owns the DIB. Deselect it before passing the
        // bitmaps to CreateIconIndirect, which makes its own copies.
        unsafe {
            let mut surface = Surface::new(side, side).ok()?;
            let pixels = surface.data_mut();
            for (i, pixel) in pixels.iter_mut().enumerate() {
                *pixel = self.pixel(i as i32 % side - half, i as i32 / side - half);
            }
            SelectObject(surface.dc, surface.previous);
            surface.previous = null_mut();
            let mask = CreateBitmap(side, side, 1, 1, null_mut());
            if mask.is_null() {
                return None;
            }
            let handle = CreateIconIndirect(&ICONINFO {
                fIcon: 0,
                xHotspot: half as u32,
                yHotspot: half as u32,
                hbmMask: mask,
                hbmColor: surface.bitmap,
            });
            DeleteObject(mask);
            if handle.is_null() {
                None
            } else {
                Some(OwnedCursor { tip: self, handle })
            }
        }
    }
}

struct OwnedCursor {
    tip: Tip,
    handle: HCURSOR,
}
impl Drop for OwnedCursor {
    fn drop(&mut self) {
        unsafe {
            if GetCursor() == self.handle {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            DestroyCursor(self.handle);
        }
    }
}

#[derive(Default)]
pub(in crate::overlay) struct CursorCache {
    // Reuse both shapes across consecutive strokes without recreating a
    // Windows cursor on every press and release.
    with_swatch: Option<OwnedCursor>,
    plain: Option<OwnedCursor>,
}
impl CursorCache {
    pub(in crate::overlay) fn show(&mut self, scene: &Scene<'_>) {
        let system = scene.cursor();
        if system == IDC_CROSS {
            if let Some(tip) = scene.brush_tip() {
                let slot = if tip.color.is_some() {
                    &mut self.with_swatch
                } else {
                    &mut self.plain
                };
                if slot.as_ref().is_none_or(|old| old.tip != tip) {
                    *slot = tip.create();
                }
                if let Some(cursor) = slot {
                    unsafe {
                        SetCursor(cursor.handle);
                    }
                    return;
                }
            }
        }
        unsafe {
            SetCursor(LoadCursorW(null_mut(), system));
        }
    }
}

#[test]
fn windows_brush_cursors_use_physical_pixels_and_centered_hotspots() {
    let mut sheet = unsafe { Surface::new(480, 160).unwrap() };
    for (i, p) in sheet.data_mut().iter_mut().enumerate() {
        *p = if i % 480 < 240 {
            0xff29394a
        } else {
            0xffeceff6
        };
    }
    for (i, (diameter, color)) in [
        (None, Some(0xfd7a65)),
        (Some(42), None),
        (Some(26), Some(0xffd13c)),
        (None, Some(0x27ce8c)),
        (Some(78), None),
        (Some(50), Some(0xff9695)),
    ]
    .into_iter()
    .enumerate()
    {
        let tip = Tip {
            diameter,
            color,
            dpi: 144,
        };
        let cursor = tip.create().unwrap();
        let (half, _, offset) = tip.geometry();
        let x = 40 + i as i32 * 80;
        let mut info = ICONINFO::default();
        unsafe {
            assert_ne!(GetIconInfo(cursor.handle, &mut info), 0);
            assert_eq!((info.xHotspot, info.yHotspot), (half as u32, half as u32));
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
            assert_ne!(
                DrawIconEx(
                    sheet.dc,
                    x - half,
                    80 - half,
                    cursor.handle,
                    0,
                    0,
                    0,
                    null_mut(),
                    DI_NORMAL
                ),
                0
            );
            GdiFlush();
        }
        let at = |dx: i32, dy: i32| sheet.data()[((80 + dy) * 480 + x + dx) as usize] & 0xffffff;
        let bg = if i < 3 { 0x29394a } else { 0xeceff6 };
        if let Some(w) = diameter {
            assert_eq!(at(0, 0), bg);
            assert_ne!(at(0, w / 2), bg);
            assert_eq!(at(0, w / 2 + 3), bg);
        } else {
            assert_eq!(at(0, 0), 0xffffff);
        }
        if let Some(c) = color {
            assert_eq!(at(offset, -offset), c);
        }
    }
    if let Some(dir) = std::env::var_os("VOXNIP_TEST_ACTIONS") {
        let image = crop_image(sheet.data(), 480, Area::new(0, 0, 480, 160));
        std::fs::write(
            std::path::Path::new(&dir).join("brush-tips.png"),
            image.png().unwrap(),
        )
        .unwrap();
    }
}
