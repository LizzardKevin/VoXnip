//! Use the same filled outlines for display, hit tests and freehand redactions.
use super::{Arrow, Mark, Point, Rect, Smooth, Tool};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Path, PathBuilder, Stroke, StrokeDash, Transform,
};

impl Rect {
    pub(super) fn right(self) -> i32 {
        self.x + self.w
    }
    pub(super) fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub(super) fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        (w > 0 && h > 0).then_some(Self { x, y, w, h })
    }
    pub(super) fn pad(self, amount: i32) -> Self {
        Self {
            x: self.x - amount,
            y: self.y - amount,
            w: self.w + amount * 2,
            h: self.h + amount * 2,
        }
    }
    pub(super) fn offset(self) -> Transform {
        Transform::from_translate(-(self.x as f32), -(self.y as f32))
    }
    pub(super) fn enclosing(path: &Path) -> Self {
        let r = path.bounds();
        let x = r.left().floor() as i32;
        let y = r.top().floor() as i32;
        Self {
            x,
            y,
            w: r.right().ceil() as i32 - x,
            h: r.bottom().ceil() as i32 - y,
        }
    }
    pub(super) fn mask(self, path: &Path) -> Option<Mask> {
        let mut mask = Mask::new(self.w as u32, self.h as u32)?;
        mask.fill_path(path, FillRule::Winding, true, self.offset());
        Some(mask)
    }
}

pub(super) fn rect_path(rect: Rect, radius: f32) -> Option<Path> {
    let x = rect.x as f32;
    let y = rect.y as f32;
    let r = rect.right() as f32;
    let b = rect.bottom() as f32;
    if radius <= 0.0 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(
            x, y, r, b,
        )?));
    }
    let d = radius.min((r - x) * 0.5).min((b - y) * 0.5);
    let t = d * 0.44771525;
    let mut path = PathBuilder::new();
    path.move_to(x + d, y);
    path.line_to(r - d, y);
    path.cubic_to(r - t, y, r, y + t, r, y + d);
    path.line_to(r, b - d);
    path.cubic_to(r, b - t, r - t, b, r - d, b);
    path.line_to(x + d, b);
    path.cubic_to(x + t, b, x, b - t, x, b - d);
    path.line_to(x, y + d);
    path.cubic_to(x, y + t, x + t, y, x + d, y);
    path.close();
    path.finish()
}

fn stroke(mut path: Path, width: f32, dash: bool) -> Option<Path> {
    if dash {
        path = path.dash(&StrokeDash::new(vec![width * 2.5, width * 1.8], 0.0)?, 1.0)?;
    }
    path.stroke(
        &Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        },
        1.0,
    )
}

impl Tool {
    pub(crate) fn brush_diameter(self, width: i32) -> i32 {
        let width = width.max(1);
        if matches!(self, Self::Mosaic | Self::Blur | Self::Cover) {
            3 * width
        } else {
            width
        }
    }
}

impl Mark {
    pub(super) fn area(&self) -> Rect {
        Rect {
            x: self.a.x.min(self.b.x),
            y: self.a.y.min(self.b.y),
            w: (self.a.x - self.b.x).abs(),
            h: (self.a.y - self.b.y).abs(),
        }
    }

    pub(super) fn outline(&self) -> Option<Path> {
        let s = &self.style;
        let width = self.tool.brush_diameter(s.width) as f32;
        match self.tool {
            Tool::Arrow | Tool::Polyline => self.arrow(width, true),
            Tool::Rect | Tool::Ellipse => {
                let r = self.area();
                let path = if self.tool == Tool::Ellipse {
                    PathBuilder::from_oval(tiny_skia::Rect::from_xywh(
                        r.x as f32, r.y as f32, r.w as f32, r.h as f32,
                    )?)?
                } else {
                    rect_path(
                        r,
                        if s.round {
                            (r.w.min(r.h) as f32 * 0.25).min(18.0)
                        } else {
                            0.0
                        },
                    )?
                };
                if s.fill {
                    Some(path)
                } else {
                    stroke(path, width, s.dash)
                }
            }
            Tool::Pen | Tool::High => self.brush(width, s.smooth, self.tool == Tool::Pen && s.dash),
            Tool::Mosaic | Tool::Blur | Tool::Cover => {
                if self.points.is_empty() {
                    rect_path(self.area(), 0.0)
                } else {
                    // Smoothing a corner could miss the very pixels the pointer crossed.
                    self.brush(width, Smooth::Off, false)
                }
            }
            Tool::Count | Tool::Text => None,
        }
    }

    fn brush(&self, width: f32, smooth: Smooth, dash: bool) -> Option<Path> {
        let (x, y) = (self.a.x as f32, self.a.y as f32);
        // Keep the original final segment intact. Feeding the closing edge
        // through smoothing would pull the final corner away from the cursor.
        let closed =
            self.tool == Tool::Pen && self.points.len() > 3 && self.points.last() == Some(&self.a);
        let (points, end) = if closed {
            let pts = &self.points[..self.points.len() - 1];
            (pts, pts[pts.len() - 1])
        } else {
            (self.points.as_slice(), self.b)
        };
        if self.a == self.b && points.len() <= 1 {
            return PathBuilder::from_circle(x, y, width * 0.5);
        }
        let mut path = PathBuilder::new();
        path.move_to(x, y);
        if points.len() > 2 && smooth != Smooth::Off {
            let (mut u, mut v) = (x, y);
            for i in 1..points.len() {
                let (mut dx, mut dy) = (points[i].x as f32, points[i].y as f32);
                if smooth == Smooth::Strong && i + 1 < points.len() {
                    dx = (points[i - 1].x as f32 + 2. * dx + points[i + 1].x as f32) * 0.25;
                    dy = (points[i - 1].y as f32 + 2. * dy + points[i + 1].y as f32) * 0.25;
                }
                path.quad_to(u, v, (u + dx) * 0.5, (v + dy) * 0.5);
                (u, v) = (dx, dy);
            }
        } else {
            for p in points.iter().skip(1).take(points.len().saturating_sub(2)) {
                path.line_to(p.x as f32, p.y as f32);
            }
        }
        path.line_to(end.x as f32, end.y as f32);
        if closed {
            path.close();
        }
        stroke(path.finish()?, width, dash)
    }

    fn arrow(&self, width: f32, draw_dashes: bool) -> Option<Path> {
        let simple = [self.a, self.b];
        let points = if self.tool == Tool::Arrow {
            simple.as_slice()
        } else {
            &self.points
        };
        // Preserve duplicate editable vertices in the document. Only the
        // rendered path ignores them when determining a head's direction.
        let mut pts: Vec<_> = points.iter().map(|p| (p.x as f32, p.y as f32)).collect();
        pts.dedup();
        if pts.len() < 2 {
            return None;
        }
        let kind = self.style.arrow;
        let length = |line: &[(f32, f32)]| {
            line.windows(2)
                .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
                .sum::<f32>()
        };
        let width = if kind == Arrow::None {
            width
        } else {
            width.min(length(&pts) * 0.14).max(1.)
        };
        let bent = pts.len() > 2;
        let mut heads = PathBuilder::new();
        let mut tip = |(x, y): (f32, f32), (from_x, from_y): (f32, f32)| {
            let len = (x - from_x).hypot(y - from_y);
            // Keep a short terminal segment's arrowhead wider than the shaft
            // without moving the adjacent bend or reversing the segment.
            let limit = if bent {
                (len * 0.8).max(width * 2.3)
            } else if kind == Arrow::Double {
                len * 0.36
            } else {
                len * 0.47
            };
            let size = (width * 4.1).max(13.).min(limit);
            let dx = (x - from_x) * size / len;
            let dy = (y - from_y) * size / len;
            let left = (x - dx - 0.48 * dy, y - dy + 0.48 * dx);
            let right = (x - dx + 0.48 * dy, y - dy - 0.48 * dx);
            if kind == Arrow::Open {
                heads.move_to(left.0, left.1);
                heads.line_to(x, y);
                heads.line_to(right.0, right.1);
                (x, y)
            } else {
                heads.move_to(x, y);
                heads.line_to(left.0, left.1);
                heads.line_to(x - dx * 0.73, y - dy * 0.73);
                heads.line_to(right.0, right.1);
                heads.close();
                let inset = 0.60_f32.min(len * 0.75 / size);
                (x - dx * inset, y - dy * inset)
            }
        };
        let end = pts.len() - 1;
        let first_segment = pts[1];
        if kind != Arrow::None {
            pts[end] = tip(pts[end], pts[end - 1]);
        }
        if kind == Arrow::Double {
            pts[0] = tip(pts[0], first_segment);
        }

        let mut line = PathBuilder::new();
        line.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            line.line_to(x, y);
        }
        let mut shaft = line.finish()?;
        if draw_dashes && (kind == Arrow::Dash || (kind == Arrow::None && self.style.dash)) {
            // Distribute whole dashes along the complete path, including bends,
            // so the final dash stays attached to the arrowhead.
            let len = length(&pts);
            let gaps = (len / (width * 4.3)).floor();
            if gaps >= 1. {
                let gap = width * 1.8;
                let dash = (len - gaps * gap) / (gaps + 1.);
                shaft = shaft.dash(&StrokeDash::new(vec![dash, gap], 0.)?, 1.)?;
            }
        }
        let body = stroke(shaft, width, false)?;
        let Some(head) = heads.finish() else {
            return Some(body);
        };
        let mut combined = PathBuilder::new();
        combined.push_path(&body);
        if kind == Arrow::Open {
            combined.push_path(&stroke(head, width, false)?);
        } else {
            combined.push_path(&head);
        }
        combined.finish()
    }

    pub(super) fn hit(&self, p: Point, margin: i32) -> bool {
        let probe = Rect {
            x: p.x,
            y: p.y,
            w: 1,
            h: 1,
        }
        .pad(margin.max(0));
        if self
            .note
            .as_deref()
            .is_some_and(|note| note.body_bounds().intersect(probe).is_some())
        {
            return true;
        }
        if self.tool == Tool::Text {
            return self.body_bounds().intersect(probe).is_some();
        }
        if self.tool == Tool::Count {
            return ((p.x - self.a.x) as f32).hypot((p.y - self.a.y) as f32)
                <= (self.radius() + margin) as f32;
        }
        // Gaps in a dashed connector are still part of the selectable line.
        let path = if matches!(self.tool, Tool::Arrow | Tool::Polyline) {
            self.arrow(self.style.width.max(1) as f32, false)
        } else {
            self.outline()
        };
        let Some(path) = path else {
            return false;
        };
        Rect::enclosing(&path)
            .intersect(probe)
            .and_then(|r| r.mask(&path))
            .is_some_and(|mask| mask.data().iter().any(|&a| a > 0))
    }
}
