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

    pub(super) fn fit(self, x: i32, y: i32, width: i32, height: i32) -> Self {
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
}
