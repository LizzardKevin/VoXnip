//! Weixin 4.2 can expose only a Win32 Qt window, with no accessible editor or
//! system caret. Check the composer in the already frozen frame, then require
//! its insertion bar after activation. No OCR, saved pixels or pointer input.
use super::focus::Focus;
use std::hash::{DefaultHasher, Hasher};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetClientRect, GetSystemMetrics, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        },
    },
};

pub(super) fn host_class(class: &str) -> bool {
    class
        .strip_prefix("Qt")
        .and_then(|s| s.strip_suffix("QWindowIcon"))
        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Region {
    x: i32,
    bottom: i32,
    width: usize,
    height: usize,
    dpi: usize,
}

impl Region {
    fn current(focus: Focus) -> Option<Self> {
        let hwnd = focus.unobstructed_host()? as HWND;
        let mut origin = POINT::default();
        let mut r = RECT::default();
        unsafe {
            if GetClientRect(hwnd, &mut r) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
                return None;
            }
            let dpi = GetDpiForWindow(hwnd) as usize;
            if dpi == 0 || r.right <= 0 || r.bottom <= 0 {
                return None;
            }
            // A partially off-screen contact list need not hide the editor.
            let x = origin.x.max(GetSystemMetrics(SM_XVIRTUALSCREEN));
            let y = origin.y.max(GetSystemMetrics(SM_YVIRTUALSCREEN));
            let bottom = origin.y + r.bottom;
            Some(Self {
                x,
                bottom,
                width: usize::try_from(origin.x + r.right - x).ok()?,
                height: usize::try_from(bottom - y).ok()?.min(480 * dpi / 96),
                dpi,
            })
        }
    }

    fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.bottom - self.height as i32,
            right: self.x + self.width as i32,
            bottom: self.bottom,
        }
    }
}

pub(super) struct Composer {
    region: Region,
    before: Field,
}

impl Composer {
    pub(super) fn remember(
        focus: Focus,
        crop: impl FnOnce(RECT) -> Option<Vec<u32>>,
    ) -> Option<Self> {
        let region = Region::current(focus)?;
        let before = inspect(&crop(region.rect())?, region.width, region.dpi)?;
        Some(Self { region, before })
    }

    pub(super) fn restored(&self, focus: Focus) -> bool {
        let region = self.region;
        if Region::current(focus) != Some(region) {
            return false;
        }
        // Recheck only the original composer and its bottom/right margins.
        let mut rect = region.rect();
        let (width, height, ..) = self.before.bounds;
        rect.left = rect.right - width as i32;
        rect.top = rect.bottom - height as i32;
        crate::overlay::sample_region(rect)
            .and_then(|pixels| inspect(&pixels, width, region.dpi))
            .is_some_and(|now| self.before.accepts(&now))
    }
}

struct Field {
    bounds: (usize, usize, usize, usize),
    caret: Option<(usize, usize)>,
    draft: u64,
}

impl Field {
    fn accepts(&self, now: &Self) -> bool {
        self.bounds == now.bounds
            && self.draft == now.draft
            && now.caret.is_some()
            && (self.caret.is_none() || self.caret == now.caret)
    }
}

// The editor is a rounded rectangle inset from the lower-right client edge.
// Find its actual top and left rules; neither the split nor its height is fixed.
fn inspect(data: &[u32], w: usize, dpi: usize) -> Option<Field> {
    let h = data.len().checked_div(w)?;
    let px = |n: usize| (n * dpi + 48) / 96;
    if !(96..=768).contains(&dpi) || w < px(188) || h < px(101) {
        return None;
    }
    let at = |x: usize, y: usize| data[y * w + x] & 0xffffff;
    let base = at(w - px(19), h - px(60));
    let grey = |c: u32| (c >> 8) & 255;
    let rule = |x, y| grey(at(x, y)).abs_diff(grey(base)) >= 7;
    let right = (w - px(18)..w - px(8)).find(|&x| (45..95).all(|n| rule(x, h - px(n))))?;
    let bottom = (h - px(18)..h - px(8)).find(|&y| (45..185).all(|n| rule(w - px(n), y)))?;
    let top = (0..h - px(100))
        .rev()
        .find(|&y| (45..185).all(|n| rule(w - px(n), y)))?;
    let left = (0..=right.checked_sub(px(180))?)
        .rev()
        .find(|&x| (45..95).all(|n| rule(x, h - px(n))))?;
    // Both full edges and a distinct action button are required. A search
    // field, login window, photo viewer or plain Qt text box isn't enough.
    if !(left + px(14)..right - px(14)).all(|x| rule(x, top) && rule(x, bottom))
        || !(top + px(14)..bottom - px(14)).all(|y| rule(left, y) && rule(right, y))
        || !(29..=40).all(|n| rule(w - px(30), h - px(n)))
        || rule(w - px(30), h - px(57))
    {
        return None;
    }
    let mut hash = DefaultHasher::new();
    let mut caret = None;
    let mut last = (0, 0);
    let mut count = 0;
    for y in top + px(5)..bottom - px(40) {
        for x in left + px(6)..right - px(6) {
            let mut c = at(x, y);
            let (r, g, b) = (c >> 16, grey(c), c & 255);
            if g > r + 22 && g > b + 12 {
                // A selection has a tinted background, even when its end
                // also has a blinking caret. Never replace selected text.
                if r > 30 || g < 135 || !(65..=150).contains(&b) {
                    return None;
                }
                let (cx, cy) = *caret.get_or_insert((x, y));
                if x < cx || x - cx >= px(3) || y - cy > px(44) {
                    return None;
                }
                last = (x, y);
                count += 1;
                c = base;
            }
            hash.write_u32(c);
        }
    }
    if let Some((x, y)) = caret {
        let height = last.1 - y + 1;
        if height < px(12) || count != (last.0 - x + 1) * height {
            return None;
        }
    }
    Some(Field {
        // Anchor coordinates to the lower-right corner so the second sample
        // can omit both the message history and the contact list.
        bounds: (w - left, h - top, w - right, h - bottom),
        caret: caret.map(|(x, y)| (w - x, h - y)),
        draft: hash.finish(),
    })
}

#[cfg(test)]
mod tests;
