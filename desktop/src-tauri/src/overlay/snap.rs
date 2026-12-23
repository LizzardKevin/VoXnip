//! Work in physical screen coordinates until returning the hits to the overlay.
//! The top-level Z order belongs to the frozen frame, before we cover it.
mod probe;

use super::{Area, Point};
use crate::config::editor::Snap;
use std::{cell::LazyCell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::{Dwm::*, Gdi::MapWindowPoints},
    UI::WindowsAndMessaging::*,
};

pub(super) struct Detector {
    desktop: Area,
    mode: Snap,
    windows: Vec<Window>,
    refining: bool,
    probe: LazyCell<Option<probe::Probe>>,
}

#[derive(Clone, Copy)]
struct Window {
    hwnd: HWND,
    frame: Area,
    outer: Area,
    client: Option<Area>,
}

impl Detector {
    pub(super) fn new(desktop: Area, mode: Snap) -> Self {
        let mut windows = Vec::new();
        if mode != Snap::Off {
            // EnumWindows calls collect synchronously, in front-to-back order.
            unsafe { EnumWindows(Some(collect), &mut windows as *mut Vec<Window> as LPARAM) };
        }
        Self {
            desktop,
            mode,
            windows,
            refining: false,
            probe: LazyCell::new(probe::Probe::start),
        }
    }

    pub(super) fn refining(&self) -> bool {
        self.refining
    }

    pub(super) fn candidates(&mut self, point: Point) -> Vec<Area> {
        self.refining = false;
        let screen = self.desktop;
        if !(0..screen.width).contains(&point.0) || !(0..screen.height).contains(&point.1) {
            return Vec::new();
        }
        let p = Point(point.0 + screen.x, point.1 + screen.y);
        let Some(&window) = self.windows.iter().find(|w| w.frame.contains(p)) else {
            return Vec::new();
        };
        let mut hits = vec![window.frame];
        if self.mode == Snap::Controls {
            if let Some(client) = window.client.filter(|a| a.contains(p)) {
                hits.push(client);
                // A moving or closed application cannot refine a frozen rectangle.
                if unsafe { bounds(window.hwnd) } == Some(window.outer) {
                    unsafe { children(window.hwnd, p, client, &mut hits) };
                    if let Some(probe) = LazyCell::force_mut(&mut self.probe) {
                        hits.extend(probe.at(window.hwnd, p, client));
                        self.refining = probe.refining();
                    }
                }
            }
        }
        local_hits(hits, window.frame, screen, p)
    }
}

fn local_hits(hits: Vec<Area>, frame: Area, screen: Area, p: Point) -> Vec<Area> {
    let mut hits: Vec<_> = hits
        .into_iter()
        .filter(|a| a.contains(p))
        .filter_map(|a| clip(a, frame).and_then(|a| clip(a, screen)))
        .map(|a| Area::new(a.x - screen.x, a.y - screen.y, a.width, a.height))
        .collect();
    hits.sort_unstable_by_key(|a| (i64::from(a.width) * i64::from(a.height), a.x, a.y, a.width));
    hits.dedup();
    hits
}

fn clip(a: Area, b: Area) -> Option<Area> {
    area(
        a.x.max(b.x),
        a.y.max(b.y),
        a.right().min(b.right()),
        a.bottom().min(b.bottom()),
    )
}

fn area(left: i32, top: i32, right: i32, bottom: i32) -> Option<Area> {
    let w = right.checked_sub(left)?;
    let h = bottom.checked_sub(top)?;
    (w > 0 && h > 0).then_some(Area::new(left, top, w, h))
}

fn rect(r: RECT) -> Option<Area> {
    area(r.left, r.top, r.right, r.bottom)
}

unsafe fn bounds(hwnd: HWND) -> Option<Area> {
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r) == 0 {
        return None;
    }
    rect(r)
}

unsafe fn client_area(hwnd: HWND, frame: Area) -> Option<Area> {
    let mut r = RECT::default();
    if GetClientRect(hwnd, &mut r) == 0 {
        return None;
    }
    // Map both corners together so Windows accounts for mirrored windows.
    MapWindowPoints(hwnd, null_mut(), (&mut r as *mut RECT).cast(), 2);
    clip(rect(r)?, frame)
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
    if let Some(window) = snapshot(hwnd) {
        (*(data as *mut Vec<Window>)).push(window);
    }
    1
}

unsafe fn snapshot(hwnd: HWND) -> Option<Window> {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || hwnd == GetShellWindow() {
        return None;
    }
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if style & WS_EX_LAYERED != 0 {
        let (mut alpha, mut flags) = (0, 0);
        if style & WS_EX_TRANSPARENT != 0
            || (GetLayeredWindowAttributes(hwnd, null_mut(), &mut alpha, &mut flags) != 0
                && flags & LWA_ALPHA != 0
                && alpha == 0)
        {
            return None;
        }
    }
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    ) >= 0
        && cloaked != 0
    {
        return None;
    }
    let outer = bounds(hwnd)?;
    // GetWindowRect includes the invisible resize margin on modern Windows.
    let mut r = RECT::default();
    let frame = if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut r as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    ) >= 0
    {
        rect(r).unwrap_or(outer)
    } else {
        outer
    };
    Some(Window {
        hwnd,
        frame,
        outer,
        client: client_area(hwnd, frame),
    })
}

// ChildWindowFromPointEx only returns direct children. A partially scrolled
// control is clipped by every ancestor's visible client area.
unsafe fn children(mut hwnd: HWND, p: Point, mut parent: Area, hits: &mut Vec<Area>) {
    loop {
        let mut pt = POINT { x: p.0, y: p.1 };
        MapWindowPoints(null_mut(), hwnd, &mut pt, 1);
        let child = ChildWindowFromPointEx(hwnd, pt, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
        if child.is_null() || child == hwnd {
            break;
        }
        let Some(hit) = bounds(child)
            .and_then(|a| clip(a, parent))
            .filter(|a| a.contains(p))
        else {
            break;
        };
        hits.push(hit);
        let Some(client) = client_area(child, hit).filter(|a| a.contains(p)) else {
            break;
        };
        hwnd = child;
        parent = client;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_to_frozen_frame_and_virtual_desktop_then_ranks_unique_hits() {
        let desktop = Area::new(-1920, -540, 4480, 2160);
        let frame = Area::new(-2100, -300, 2600, 2200);
        let content = Area::new(-1980, -200, 2420, 1330);
        let button = Area::new(-15, 30, 120, 42);
        let unrelated = Area::new(-15, 0, 120, 30);
        assert_eq!(
            local_hits(
                vec![frame, content, button, unrelated, content, desktop],
                frame,
                desktop,
                Point(-1, 30),
            ),
            vec![
                Area::new(1905, 570, 120, 42),
                Area::new(0, 340, 2360, 1330),
                Area::new(0, 240, 2420, 1920),
            ]
        );
        assert_eq!(area(i32::MIN, 0, i32::MAX, 10), None);
        assert_eq!(area(20, 0, 20, 10), None);
    }

    #[test]
    fn window_mode_uses_only_the_frontmost_frozen_window() {
        let desktop = Area::new(-500, 0, 1000, 700);
        let mut detector = Detector::new(desktop, Snap::Off);
        let p = Point(300, 320);
        assert!(detector.candidates(p).is_empty());
        let front = Window {
            hwnd: null_mut(),
            frame: Area::new(-310, 200, 340, 300),
            client: Some(Area::new(-305, 220, 330, 275)),
            outer: Area::new(-315, 195, 350, 310),
        };
        let behind = Window {
            frame: Area::new(-210, 300, 200, 200),
            ..front
        };
        detector.windows = vec![front, behind];
        detector.mode = Snap::Window;
        assert_eq!(detector.candidates(p), [Area::new(190, 200, 340, 300)]);
        assert!(detector.candidates(Point(-1, 320)).is_empty());
        assert!(detector.candidates(Point(530, 320)).is_empty());
    }
}
