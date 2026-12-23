//! Limit recognition to one nearby, uninterrupted line of ordinary pen ink.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Line {
    pub first: usize,
    pub end: usize,
    pub area: Area,
    pub history: HistoryPoint,
    points: usize,
}

fn bounds(m: &Mark) -> Area {
    m.points
        .iter()
        .fold(Area::new(m.a.x, m.a.y, 1, 1), |area, p| {
            area.union(Area::new(p.x, p.y, 1, 1))
        })
}

impl Line {
    pub fn append(previous: Option<Self>, doc: &Doc, screen: Screen) -> Option<Self> {
        let marks = doc.marks();
        let m = marks.last()?;
        if m.tool != Tool::Pen || m.callout || m.points.is_empty() || m.points.len() > 8192 {
            return None;
        }
        let area = bounds(m);
        let joined = previous.filter(|line| {
            let b = line.area;
            let xgap = (area.x - b.right()).max(b.x - area.right());
            let ygap = (area.y - b.bottom()).max(b.y - area.bottom());
            let height = b.height.max(area.height);
            line.end + 1 == marks.len()
                && marks[line.first].style.color == m.style.color
                && xgap <= height.clamp(screen.px(24), screen.px(104))
                && ygap <= (height / 3).clamp(screen.px(15), screen.px(36))
                && line.end - line.first < 96
                && line.points + m.points.len() <= 8192
        });
        Some(Self {
            first: joined.map_or(marks.len() - 1, |p| p.first),
            end: marks.len(),
            history: doc.history_point(),
            area: joined.map_or(area, |p| p.area.union(area)),
            points: joined.map_or(0, |p| p.points) + m.points.len(),
        })
    }

    pub fn sample(&self, doc: &Doc, screen: Screen) -> Option<crate::handwriting::Strokes> {
        if doc.history_point() != self.history
            || self.area.height < screen.px(9)
            || self.area.width < screen.px(3)
        {
            return None;
        }
        let marks = &doc.marks()[self.first..self.end];
        if diagram(marks, self.area) {
            return None;
        }
        Some(
            marks
                .iter()
                .map(|m| {
                    m.points
                        .iter()
                        .map(|p| (p.x - self.area.x, p.y - self.area.y))
                        .collect()
                })
                .collect(),
        )
    }

    /// Use the ink's height as the initial type size. Reduce it only if the
    /// natural single-line bounds would spill far beyond the handwritten word.
    pub fn typeset(&self, board: &Board, value: String) -> Option<Mark> {
        let crop = board.crop()?;
        let a = self.area;
        let mut style = board.tools.text_style().clone();
        style.font = (a.height * 4 / 5).clamp(10, 256);
        let mut text = Mark::new(Tool::Text, a.pos().into(), &style, 0);
        text.text = value;
        let w = crop.width.min((a.width * 5 / 4).max(a.height * 3 / 4));
        let h = crop.height.min(a.height + style.stroke as i32 * 4 + 4);
        let size = |text: &Mark| text.text_layout().map(|l| Area::from(l.bounds));
        let mut r = size(&text)?;
        if r.width > w || r.height > h {
            let scale = (w as f64 / r.width as f64).min(h as f64 / r.height as f64);
            text.style.font = ((style.font as f64 * scale) as i32).max(8);
            r = size(&text)?;
        }
        if r.width > crop.width || r.height > crop.height {
            return None;
        }
        let center = a.center();
        let pos = crop.fit(
            center.0 - r.width / 2,
            center.1 - r.height / 2,
            r.width,
            r.height,
        );
        text.translate(pos.x - r.x, pos.y - r.y);
        Some(text)
    }
}

fn straight(m: &Mark) -> bool {
    let dx = (m.b.x - m.a.x) as f64;
    let dy = (m.b.y - m.a.y) as f64;
    let length = dx.hypot(dy);
    length > 0.
        && m.points.iter().all(|p| {
            let cross = dx * (p.y - m.a.y) as f64 - dy * (p.x - m.a.x) as f64;
            cross.abs() <= length * (length * 0.045).max(1.5)
        })
}

pub(super) fn diagram(marks: &[Mark], area: Area) -> bool {
    let w = area.width;
    let h = area.height;
    match marks {
        [m] => {
            let closed = Point::from(m.a).close(m.b.into(), (w.max(h) / 7).max(3));
            if straight(m) || (closed && w * 4 >= h * 3) {
                return true;
            }
            // A check mark has a short descending arm then a long rising arm.
            let low = m.points.iter().max_by_key(|p| p.y).unwrap();
            let tick = m.a.x < low.x
                && low.x < m.b.x
                && m.a.y - low.y < -h / 4
                && m.a.y - m.b.y > h / 4
                && low.x - area.x < w / 2
                && w >= h;
            let wave = w > h * 3 && m.points.windows(2).all(|p| p[1].x >= p[0].x);
            tick || wave
        }
        [a, b] => {
            // Long stem with a much smaller arrowhead, or two diagonal
            // strokes crossing both corners of the same box.
            let stem = bounds(a);
            let tip = bounds(b);
            let arrow = straight(a)
                && stem.width.max(stem.height) > 2 * tip.width.max(tip.height)
                && tip.inset(-4).contains(a.b.into());
            let cross = straight(a)
                && straight(b)
                && [stem, tip]
                    .iter()
                    .all(|r| r.width * 5 >= w * 4 && r.height * 5 >= h * 4);
            arrow || cross
        }
        _ => false,
    }
}
