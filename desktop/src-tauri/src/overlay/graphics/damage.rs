//! Tile the UI's physical pixel footprint, combining adjacent runs before
//! the copy. A thin outline must never turn into a whole-desktop repaint.
use super::Area;

const SIDE: i32 = 32;

pub(in crate::overlay) struct Damage {
    bounds: Area,
    columns: usize,
    tiles: Vec<bool>,
    top: usize,
    bottom: usize,
}

impl Damage {
    pub(in crate::overlay) fn new(bounds: Area) -> Self {
        let columns = ((bounds.width + SIDE - 1) / SIDE) as usize;
        let rows = ((bounds.height + SIDE - 1) / SIDE) as usize;
        Self {
            bounds,
            columns,
            tiles: vec![false; columns * rows],
            top: rows,
            bottom: 0,
        }
    }

    pub(in crate::overlay) fn add(&mut self, area: Area) {
        let Some(r) = self.bounds.intersection(area) else {
            return;
        };
        let first = (r.x / SIDE) as usize;
        let last = ((r.right() - 1) / SIDE) as usize;
        let top = (r.y / SIDE) as usize;
        let bottom = ((r.bottom() - 1) / SIDE) as usize + 1;
        self.top = self.top.min(top);
        self.bottom = self.bottom.max(bottom);
        for y in top..bottom {
            let i = y * self.columns;
            self.tiles[i + first..=i + last].fill(true);
        }
    }

    pub(super) fn difference(&mut self, area: Option<Area>, other: Option<Area>) {
        let Some(a) = area else { return };
        let Some(b) = other.and_then(|r| a.intersection(r)) else {
            self.add(a);
            return;
        };
        self.add(Area::new(a.x, a.y, a.width, b.y - a.y));
        self.add(Area::new(a.x, b.bottom(), a.width, a.bottom() - b.bottom()));
        self.add(Area::new(a.x, b.y, b.x - a.x, b.height));
        self.add(Area::new(b.right(), b.y, a.right() - b.right(), b.height));
    }

    pub(super) fn regions(&self) -> Vec<Area> {
        let mut out: Vec<Area> = vec![];
        for y in self.top..self.bottom {
            let row = &self.tiles[y * self.columns..][..self.columns];
            let top = y as i32 * SIDE;
            let h = (self.bounds.height - top).min(SIDE);
            let mut x = 0;
            while x < row.len() {
                if !row[x] {
                    x += 1;
                    continue;
                }
                let left = x as i32 * SIDE;
                while x < row.len() && row[x] {
                    x += 1;
                }
                let w = (x as i32 * SIDE).min(self.bounds.width) - left;
                if let Some(r) = out
                    .iter_mut()
                    .rev()
                    .find(|r| r.x == left && r.width == w && r.bottom() == top)
                {
                    r.height += h;
                } else {
                    out.push(Area::new(left, top, w, h));
                }
            }
        }
        out
    }
}
