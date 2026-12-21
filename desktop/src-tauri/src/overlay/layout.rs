use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Point(pub i32, pub i32);

impl Point {
    pub fn mouse(msg: &MSG, desktop: Area) -> Self {
        // lParam packs two signed 16-bit coordinates. MSG.pt keeps the full range.
        if desktop.width > i16::MAX as i32 || desktop.height > i16::MAX as i32 {
            Self(msg.pt.x - desktop.x, msg.pt.y - desktop.y)
        } else {
            Self(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }
    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }

    pub fn contains(self, p: Point) -> bool {
        (self.x..self.right()).contains(&p.0) && (self.y..self.bottom()).contains(&p.1)
    }

    pub fn drag(self, a: Point, b: Point) -> Option<Self> {
        let left = a.0.min(b.0).max(self.x);
        let top = a.1.min(b.1).max(self.y);
        let mut right = a.0.max(b.0).min(self.right());
        let mut bottom = a.1.max(b.1).min(self.bottom());
        if right <= left || bottom <= top {
            return None;
        }
        // The pointer can't go one pixel past the screen to select the last row/column.
        if right >= self.right() - 1 {
            right = self.right();
        }
        if bottom >= self.bottom() - 1 {
            bottom = self.bottom();
        }
        Some(Self::new(left, top, right - left, bottom - top))
    }

    pub fn inset(self, n: i32) -> Self {
        Self::new(
            self.x + n,
            self.y + n,
            self.width - 2 * n,
            self.height - 2 * n,
        )
    }

    fn fit(self, x: i32, y: i32, width: i32, height: i32) -> Self {
        let width = width.min(self.width);
        let height = height.min(self.height);
        Self::new(
            x.clamp(self.x, self.right() - width),
            y.clamp(self.y, self.bottom() - height),
            width,
            height,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Copy,
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub bar: Area,
    pub measure: Area,
    pub cancel: Area,
    pub copy: Area,
    pub show_bar: bool,
    dpi: i32,
}

impl Layout {
    pub unsafe fn at(
        desktop: Area,
        area: Area,
        pointer: Point,
        released: bool,
        roomy: bool,
    ) -> Result<Self, String> {
        let monitor = MonitorFromPoint(
            POINT {
                x: desktop.x + pointer.0,
                y: desktop.y + pointer.1,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err("无法读取当前显示器的范围。".into());
        }
        let r = info.rcMonitor;
        let screen = Area::new(
            r.left - desktop.x,
            r.top - desktop.y,
            r.right - r.left,
            r.bottom - r.top,
        );
        let (mut dpi, mut y) = (96, 96);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) < 0 {
            return Err("无法读取当前显示器的缩放比例。".into());
        }
        Ok(Self::place(screen, area, dpi as i32, released, roomy))
    }

    pub(super) fn place(screen: Area, area: Area, dpi: i32, show_bar: bool, roomy: bool) -> Self {
        let px = |n: i32| (n * dpi + 48) / 96;
        let gap = px(8);
        let safe = screen.inset(gap);
        let (w, h) = if roomy {
            (px(178), px(62))
        } else {
            (px(148), px(50))
        };
        let y = if area.bottom() + gap + h <= safe.bottom() {
            area.bottom() + gap
        } else if area.y - gap - h >= safe.y {
            area.y - gap - h
        } else {
            area.bottom() - gap - h
        };
        let bar = safe.fit(area.right() - w, y, w, h);
        let inner = bar.inset(px(if roomy { 8 } else { 6 }));
        let cancel = Area::new(inner.x, inner.y, inner.height, inner.height);
        let split = cancel.right() + px(4);
        let copy = Area::new(split, inner.y, inner.right() - split, inner.height);
        let label_h = px(26);
        let mut measure = safe.fit(area.x, area.y - gap - label_h, px(122), label_h);
        if measure.bottom() > area.y {
            measure.y = (area.y + gap).max(safe.y);
        }
        if show_bar
            && measure.bottom() > bar.y
            && measure.y < bar.bottom()
            && measure.right() > bar.x
            && measure.x < bar.right()
        {
            measure.y = if bar.y - gap - label_h >= safe.y {
                bar.y - gap - label_h
            } else {
                bar.bottom() + gap
            };
        }
        Self {
            bar,
            measure,
            cancel,
            copy,
            show_bar,
            dpi,
        }
    }

    pub fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }

    pub fn hit(self, p: Point) -> Option<Action> {
        if self.show_bar && self.cancel.contains(p) {
            Some(Action::Cancel)
        } else if self.show_bar && self.copy.contains(p) {
            Some(Action::Copy)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backwards_drag_reaches_last_pixel_and_clips_to_desktop() {
        let screen = Area::new(0, 0, 3840, 2160);
        assert_eq!(screen.drag(Point(3839, 2159), Point(-8, -20)), Some(screen));
        assert_eq!(
            screen.drag(Point(27, 93), Point(11, 20)),
            Some(Area::new(11, 20, 16, 73))
        );
        assert_eq!(screen.drag(Point(3839, 2159), Point(3839, 2159)), None);
        assert_eq!(screen.drag(Point(3841, 200), Point(3845, 220)), None);
    }

    #[test]
    fn mouse_positions_use_physical_client_coordinates_on_offset_displays() {
        let mut msg = MSG {
            lParam: ((15 << 16) | 40) as isize,
            pt: POINT { x: -1880, y: -1065 },
            ..Default::default()
        };
        let desktop = Area::new(-1920, -1080, 4480, 2520);
        assert_eq!(Point::mouse(&msg, desktop), Point(40, 15));
        msg.lParam = ((20 << 16) | 0xfffd) as isize;
        assert_eq!(Point::mouse(&msg, desktop), Point(-3, 20));
        let wide = Area::new(-40000, -1080, 46000, 2520);
        assert_eq!(Point::mouse(&msg, wide), Point(38120, 15));
    }

    #[test]
    fn roomy_only_enlarges_the_toolbar() {
        let screen = Area::new(0, 0, 1920, 1080);
        let crop = Area::new(0, 100, 380, 320);
        for dpi in [96, 120, 144, 192] {
            let compact = Layout::place(screen, crop, dpi, true, false);
            let roomy = Layout::place(screen, crop, dpi, true, true);
            assert!(
                roomy.copy.width > compact.copy.width
                    && roomy.cancel.height > compact.cancel.height
            );
            assert_eq!(roomy.measure, compact.measure);
            assert_eq!(roomy.px(2), compact.px(2));
        }
    }

    #[test]
    fn full_height_and_edge_placement_stays_on_release_monitor() {
        for dpi in [96, 120, 144, 192] {
            let right = Area::new(1920, 350, 2560, 1440);
            for area in [
                right,
                Area::new(5, 0, 2200, 1600),
                Area::new(4478, 1788, 2, 2),
                Area::new(1920, 351, 20, 15),
                Area::new(1920, 457, 132, 128),
            ] {
                for roomy in [false, true] {
                    let l = Layout::place(right, area, dpi, true, roomy);
                    for r in [l.bar, l.measure, l.copy, l.cancel] {
                        assert!(right.contains(Point(r.x, r.y)));
                        assert!(right.contains(Point(r.right() - 1, r.bottom() - 1)));
                    }
                    assert_eq!(l.hit(Point(l.cancel.x, l.cancel.y)), Some(Action::Cancel));
                    assert_eq!(l.hit(Point(l.copy.x, l.copy.y)), Some(Action::Copy));
                    assert!(
                        l.measure.bottom() <= l.bar.y
                            || l.measure.y >= l.bar.bottom()
                            || l.measure.right() <= l.bar.x
                            || l.measure.x >= l.bar.right()
                    );
                }
            }
        }
    }
}
