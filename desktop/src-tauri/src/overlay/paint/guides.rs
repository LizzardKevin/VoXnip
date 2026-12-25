//! Selection edges and the pixel magnifier are visual aids only.
use super::*;
use crate::markup::{Mark, Tool};
use crate::overlay::geometry::Handle;

impl Palette<'_> {
    // Full-size images use a direct row copy. A provider may return a
    // different shape; preserve its aspect ratio inside the frozen crop.
    pub fn processed_preview(&mut self, crop: Area, image: &crate::output::Image) {
        let scale =
            (crop.width as f64 / image.width as f64).min(crop.height as f64 / image.height as f64);
        let w = (image.width as f64 * scale)
            .round()
            .clamp(1., crop.width as f64) as i32;
        let h = (image.height as f64 * scale)
            .round()
            .clamp(1., crop.height as f64) as i32;
        if w != crop.width || h != crop.height {
            self.rect(crop, 0x18202a, 256);
        }
        let rect = Area::new(
            crop.x + (crop.width - w) / 2,
            crop.y + (crop.height - h) / 2,
            w,
            h,
        );
        let Some(visible) = rect.intersection(self.bounds) else {
            return;
        };
        self.damage.add(visible);
        for y in visible.y..visible.bottom() {
            let sy = (y - rect.y) as usize * image.height as usize / h as usize;
            let begin = sy * image.width as usize;
            let row = &image.pixels[begin..begin + image.width as usize];
            let start = self.index(visible.x, y);
            let out = &mut self.pixels[start..start + visible.width as usize];
            if w == image.width && visible.width == w {
                out.copy_from_slice(row);
            } else {
                for (i, p) in out.iter_mut().enumerate() {
                    *p = row
                        [((visible.x - rect.x) as usize + i) * image.width as usize / w as usize];
                }
            }
        }
    }

    pub fn note_card(
        &mut self,
        doc: &crate::markup::Doc,
        mark: &Mark,
        screen: Screen,
        o: &Options,
        title: &str,
    ) {
        let px = |n| screen.px(n);
        let Some((w, h)) = mark.text_box else { return };
        let area = Area::new(mark.a.x - px(18), mark.a.y - px(40), w + px(36), h + px(56));
        self.panel(area, px(18), screen, o);
        let header = Area::new(mark.a.x, area.y + px(6), w, px(28));
        self.icon(
            Icon::ClipboardList,
            Point(header.x + px(8), header.center().1),
            px(16),
            mark.style.color,
            o.accent,
        );
        self.labels.push(Label {
            area: Area::new(header.x + px(24), header.y, w - px(24), header.height),
            text: title.into(),
            size: px(13),
            color: mark.style.color,
            left: true,
        });
        if mark.text_layout().is_some_and(|l| l.fits) {
            self.damage.add(Area::from(mark.body_bounds()));
            doc.render_top(self.pixels, self.bounds.into(), mark);
        } else {
            self.label(
                Area::new(mark.a.x, mark.a.y, w, h),
                tr(&o.lang, "说明较长，可复制全文"),
                px(15),
                mark.style.color,
            );
        }
    }

    pub fn crop(
        &mut self,
        area: Area,
        options: &Options,
        screen: Screen,
        handles: bool,
        bars: &[Panel],
        label_origin: Option<Point>,
    ) {
        let px = |n| screen.px(n);
        let width = px(options.edge).max(1);
        self.border(area.inset(-width), width, options.accent);
        if handles {
            for (_, pt) in Handle::points(area) {
                self.dot(pt, px(10), 0x28303b);
                self.dot(pt, px(9), options.accent);
                self.dot(pt, px(5), 0xffffff);
            }
        }
        let Some(origin) = label_origin else {
            return;
        };
        if !options.measure && !options.editor.coordinate {
            return;
        }
        let mut text = String::new();
        if options.measure {
            text = format!("{} × {}", area.width, area.height);
        }
        if options.editor.coordinate {
            if options.measure {
                text.push_str("   ");
            }
            text.push_str(&format!("({}, {})", area.x + origin.0, area.y + origin.1))
        }
        let w = px(21 + 8 * text.chars().count() as i32);
        let h = px(26);
        let gap = px(9);
        let visible = area.intersection(screen.full).unwrap_or(area);
        let safe = screen.full.inset(px(3));
        let mut rect = safe.fit(visible.x, visible.y - h - gap, w, h);
        if rect.bottom() > area.y {
            rect = safe.fit(visible.x + gap, visible.y + gap, w, h)
        }
        if bars.iter().any(|p| p.rect.intersection(rect).is_some()) {
            rect = safe.fit(visible.right() - w - gap, visible.y + gap, w, h);
        }
        if !bars.iter().any(|p| p.rect.intersection(rect).is_some()) {
            if options.glass {
                self.panel(rect, px(10), screen, options);
            } else {
                self.rounded(rect, px(7), 0x10151e, 244);
            }
            let ink = if options.glass && !options.dark {
                0x1b2028
            } else {
                0xf5f7f8
            };
            self.label(rect, text, px(13), ink);
        }
    }

    fn dashed(&mut self, r: Area, c: u32) {
        let Some(visible) = r.intersection(self.bounds) else {
            return;
        };
        for x in (visible.x..visible.right()).step_by(7) {
            for y in [r.y, r.bottom()] {
                self.rect(Area::new(x, y, 4, 1), c, 232);
            }
        }
        for y in (visible.y..visible.bottom()).step_by(7) {
            for x in [r.x, r.right()] {
                self.rect(Area::new(x, y, 1, 4), c, 232)
            }
        }
    }

    pub fn edit_frame(&mut self, r: Area, accent: u32) {
        self.dashed(r, 0x172735);
        self.dashed(r.inset(-1), accent);
    }

    pub fn selected(&mut self, m: &Mark, screen: Screen, accent: u32) {
        let px = |n| screen.px(n);
        let mut handle = |pos| {
            self.dot(pos, px(11), 0x121721);
            self.dot(pos, px(9), accent);
            self.dot(pos, px(5), 0xffffff);
        };
        if m.tool == Tool::Polyline {
            for pt in &m.points {
                handle((*pt).into())
            }
        } else if m.tool == Tool::Arrow
            || (m.points.is_empty() && matches!(m.tool, Tool::Pen | Tool::High))
        {
            handle(m.a.into());
            handle(m.b.into());
        } else {
            let body = Area::from(m.body_bounds());
            self.edit_frame(body.inset(-px(3)), accent);
            if matches!(m.tool, Tool::Rect | Tool::Ellipse)
                || (m.tool == Tool::Text && m.fixed)
                || (m.points.is_empty()
                    && matches!(m.tool, Tool::Mosaic | Tool::Cover | Tool::Blur))
            {
                let corners = if m.tool == Tool::Text {
                    body
                } else {
                    let (a, b) = (m.a, m.b);
                    Area::new(
                        a.x.min(b.x),
                        a.y.min(b.y),
                        (a.x - b.x).abs(),
                        (a.y - b.y).abs(),
                    )
                };
                for (_, p) in Handle::points(corners) {
                    self.dot(p, px(9), 0x293039);
                    self.dot(p, px(7), accent);
                }
            }
            if let Some(note) = m.note.as_ref() {
                self.edit_frame(Area::from(note.bounds()).inset(-px(2)), accent)
            }
        }
    }

    pub fn magnifier(
        &mut self,
        cursor: Point,
        screen: Screen,
        rgb: u32,
        sample: impl Fn(Point) -> u32,
        copy_hint: bool,
    ) {
        let px = |n| screen.px(n);
        let side = px(12);
        let (w, h) = (13 * side + px(4), 7 * side + px(74));
        let safe = screen.full.inset(px(7));
        let mut x = cursor.0 + px(23);
        let mut y = cursor.1 + px(23);
        if x + w > safe.right() {
            x = cursor.0 - px(23) - w
        }
        if y + h > safe.bottom() {
            y = cursor.1 - px(23) - h
        }
        let rect = safe.fit(x, y, w, h);
        self.rounded(rect, px(10), 0x0b1119, 248);
        let x = rect.x + px(2);
        let y = rect.y + px(2);
        for j in 0..7 {
            for i in 0..13 {
                let pos = cursor.offset(i - 6, j - 3);
                let square = Area::new(x + i * side, y + j * side, side, side);
                self.rect(square, sample(pos), 256);
                self.rect(Area::new(square.x, square.y, 1, side), 0x172535, 64);
                self.rect(Area::new(square.x, square.y, side, 1), 0x172535, 64);
            }
        }
        let center = Area::new(x + 6 * side, y + 3 * side, side, side);
        self.border(center.inset(-2), 1, 0);
        self.border(center.inset(-1), px(2), 0xffffff);
        self.border(center.inset(1), 1, 0);
        let baseline = y + 7 * side;
        let [_, r, g, b] = rgb.to_be_bytes();
        let (hue, s, l) = hsl(rgb);
        self.dot(Point(x + px(20), baseline + px(14)), px(15), rgb);
        self.label(
            Area::new(x + px(21), baseline, w - px(28), px(26)),
            format!(
                "#{:06X}{}",
                rgb & 0xffffff,
                if copy_hint { "  ·  C" } else { "" }
            ),
            px(14),
            0xffffff,
        );
        self.label(
            Area::new(x, baseline + px(25), w - px(4), px(18)),
            format!("RGB  {r}  {g}  {b}"),
            px(12),
            0xd7e2ed,
        );
        self.label(
            Area::new(x, baseline + px(43), w - px(4), px(18)),
            format!("HSL  {hue}°  {s}%  {l}%"),
            px(12),
            0xd7e2ed,
        );
    }
}
