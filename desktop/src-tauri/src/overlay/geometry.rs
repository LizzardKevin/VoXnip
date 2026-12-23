//! Physical pixel geometry. Areas have exclusive right and bottom edges.
use super::layout::{Area, Point};
use crate::markup;

impl From<Point> for markup::Point {
    fn from(p: Point) -> Self {
        Self { x: p.0, y: p.1 }
    }
}
impl From<markup::Point> for Point {
    fn from(p: markup::Point) -> Self {
        Self(p.x, p.y)
    }
}
impl From<Area> for markup::Rect {
    fn from(a: Area) -> Self {
        Self {
            x: a.x,
            y: a.y,
            w: a.width,
            h: a.height,
        }
    }
}
impl From<markup::Rect> for Area {
    fn from(a: markup::Rect) -> Self {
        Self::new(a.x, a.y, a.w, a.h)
    }
}

impl Point {
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self(self.0 + dx, self.1 + dy)
    }
    pub fn minus(self, other: Self) -> Self {
        self.offset(-other.0, -other.1)
    }
    pub fn close(self, other: Self, radius: i32) -> bool {
        (self.0 - other.0).abs().max((self.1 - other.1).abs()) <= radius
    }
}

impl Area {
    pub fn pos(self) -> Point {
        Point(self.x, self.y)
    }
    pub fn center(self) -> Point {
        Point(self.x + self.width / 2, self.y + self.height / 2)
    }
    pub fn shift(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }
    pub fn intersection(self, b: Self) -> Option<Self> {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        let w = self.right().min(b.right()) - x;
        let h = self.bottom().min(b.bottom()) - y;
        (w > 0 && h > 0).then(|| Self::new(x, y, w, h))
    }
    pub fn union(self, b: Self) -> Self {
        let x = self.x.min(b.x);
        let y = self.y.min(b.y);
        Self::new(
            x,
            y,
            self.right().max(b.right()) - x,
            self.bottom().max(b.bottom()) - y,
        )
    }
    pub fn clamp(self, p: Point) -> Point {
        Point(
            p.0.clamp(self.x, self.right() - 1),
            p.1.clamp(self.y, self.bottom() - 1),
        )
    }
    pub fn moved(self, delta: Point, bounds: Area) -> Self {
        bounds.fit(self.x + delta.0, self.y + delta.1, self.width, self.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl Handle {
    pub fn points(rect: Area) -> [(Self, Point); 8] {
        use Handle::*;
        let Point(x, y) = rect.center();
        [
            (Nw, rect.pos()),
            (Ne, Point(rect.right(), rect.y)),
            (Se, Point(rect.right(), rect.bottom())),
            (Sw, Point(rect.x, rect.bottom())),
            (N, Point(x, rect.y)),
            (E, Point(rect.right(), y)),
            (S, Point(x, rect.bottom())),
            (W, Point(rect.x, y)),
        ]
    }

    pub fn at(rect: Area, p: Point, r: i32) -> Option<Self> {
        // Prefer corners on a narrow selection; the middle must remain clickable.
        let t = r.min((rect.width.min(rect.height) / 3).max(2));
        Self::points(rect)
            .into_iter()
            .find(|(_, pt)| p.close(*pt, t))
            .map(|(h, _)| h)
    }

    pub fn resize(self, original: Area, delta: Point, bounds: Area, lock: bool, min: i32) -> Area {
        use Handle::*;
        // Partially clipped annotations must remain resizable after a re-crop.
        let bounds = bounds.union(original);
        let (mut l, mut t, mut r, mut b) =
            (original.x, original.y, original.right(), original.bottom());
        let left = matches!(self, Nw | W | Sw);
        let top = matches!(self, Nw | N | Ne);
        let min_x = min.min(original.width);
        let min_y = min.min(original.height);
        if left {
            l = (l + delta.0).clamp(bounds.x, r - min_x)
        }
        if top {
            t = (t + delta.1).clamp(bounds.y, b - min_y)
        }
        if matches!(self, Ne | E | Se) {
            r = (r + delta.0).clamp(l + min_x, bounds.right())
        }
        if matches!(self, Se | S | Sw) {
            b = (b + delta.1).clamp(t + min_y, bounds.bottom())
        }
        if lock && matches!(self, Nw | Ne | Se | Sw) {
            let a = Point(if left { r } else { l }, if top { b } else { t });
            let p = Point(if left { l } else { r }, if top { t } else { b });
            if let Some(locked) = constrained(bounds, a, p, true, &[], 0) {
                if locked.width >= min_x && locked.height >= min_y {
                    return locked;
                }
            }
        }
        Area::new(l, t, r - l, b - t)
    }
}

pub(super) fn snap_point(p: Point, targets: &[Area], tolerance: i32) -> Point {
    let mut near = p;
    let (mut dx, mut dy) = (tolerance + 1, tolerance + 1);
    for r in targets {
        if !r.inset(-tolerance - 1).contains(p) {
            continue;
        }
        for x in [r.x, r.right()] {
            let d = (p.0 - x).abs();
            if d < dx {
                dx = d;
                near.0 = x
            }
        }
        for y in [r.y, r.bottom()] {
            let d = (p.1 - y).abs();
            if d < dy {
                dy = d;
                near.1 = y
            }
        }
    }
    near
}

pub fn constrained(
    bounds: Area,
    a: Point,
    p: Point,
    lock: bool,
    targets: &[Area],
    tolerance: i32,
) -> Option<Area> {
    let a = snap_point(a, targets, tolerance);
    let p = snap_point(p, targets, tolerance);
    if !lock {
        return bounds.drag(a, p);
    }
    let dx = p.0 - a.0;
    let dy = p.1 - a.1;
    let (w, h) = (dx.abs() as f64, dy.abs() as f64);
    if w == 0.0 || h == 0.0 {
        return None;
    }
    let (s, c) = (w.min(h), w.max(h));
    let ratio = [
        (1., 1.),
        (4., 3.),
        (3., 2.),
        (16., 10.),
        (16., 9.),
        (2., 1.),
        (21., 9.),
    ]
    .into_iter()
    .min_by(|(x, y), (u, v)| (c / s - x / y).abs().total_cmp(&(c / s - u / v).abs()))
    .unwrap();
    let (u, v) = if w >= h { ratio } else { (ratio.1, ratio.0) };
    let max_x = if dx > 0 {
        bounds.right() - a.0
    } else {
        a.0 - bounds.x
    };
    let max_y = if dy > 0 {
        bounds.bottom() - a.1
    } else {
        a.1 - bounds.y
    };
    // Project the free pointer onto the nearest common aspect ratio.
    let scale = ((w * u + h * v) / (u * u + v * v))
        .min(max_x as f64 / u)
        .min(max_y as f64 / v);
    if scale <= 0. {
        return None;
    }
    let w = (scale * u).round().max(1.) as i32;
    let h = (scale * v).round().max(1.) as i32;
    let r = Area::new(
        if dx > 0 { a.0 } else { a.0 - w },
        if dy > 0 { a.1 } else { a.1 - h },
        w,
        h,
    );
    r.intersection(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DESKTOP: Area = Area {
        x: 0,
        y: 0,
        width: 4480,
        height: 2160,
    };

    #[test]
    fn snaps_both_edges_even_when_dragged_backwards() {
        let frame = Area::new(412, 112, 790, 605);
        for (a, b) in [
            (Point(408, 116), Point(1207, 715)),
            (Point(1207, 715), Point(408, 116)),
        ] {
            assert_eq!(constrained(DESKTOP, a, b, false, &[frame], 8), Some(frame));
        }
        let free = constrained(
            DESKTOP,
            Point(432, 154),
            Point(1120, 680),
            false,
            &[frame],
            8,
        )
        .unwrap();
        assert_eq!(free, Area::new(432, 154, 688, 526));
    }

    #[test]
    fn ratios_hold_over_snap_and_screen_edges() {
        let frame = Area::new(35, 42, 810, 448);
        let rect = constrained(DESKTOP, Point(33, 44), Point(844, 489), true, &[frame], 9).unwrap();
        assert_eq!((rect.x, rect.y), (35, 42));
        assert!((rect.width * 9 - rect.height * 16).abs() <= 8);
        let r = constrained(DESKTOP, Point(38, 50), Point(-4, 90), true, &[], 0).unwrap();
        assert_eq!(r.width, r.height);
        assert!(r.x >= 0);
    }
    #[test]
    fn every_handle_is_distinct_and_moves_by_one_physical_pixel() {
        let original = Area::new(1830, 20, 380, 230);
        for (handle, p) in Handle::points(original) {
            assert_eq!(Handle::at(original, p, 6), Some(handle));
            let changed = handle.resize(original, Point(1, 1), DESKTOP, false, 1);
            assert_ne!(original, changed);
            assert!(changed.width.abs_diff(original.width) <= 1);
            assert!(changed.height.abs_diff(original.height) <= 1);
            let clamped = handle.resize(original, Point(8999, -999), DESKTOP, false, 1);
            assert_eq!(clamped.intersection(DESKTOP), Some(clamped));
        }
    }
    #[test]
    fn moving_a_crop_preserves_size_and_limits_all_four_edges() {
        let frame = Area::new(150, 180, 440, 300);
        assert_eq!(
            frame.moved(Point(-888, -888), DESKTOP),
            Area::new(0, 0, 440, 300)
        );
        assert_eq!(
            frame.moved(Point(5000, 3000), DESKTOP),
            Area::new(4040, 1860, 440, 300)
        );
    }
}
