use super::*;
use crate::{
    config::editor::RingSlot,
    overlay::{
        paint::Palette,
        toolbar::{self, Icon},
    },
};

#[derive(Clone, Copy)]
pub(super) struct Ring {
    origin: Point,
    center: Point,
    screen: Screen,
    active: Option<usize>,
}

fn direction(x: i32, y: i32, dead: i32) -> Option<usize> {
    let (x, y) = (x as f64, y as f64);
    if x.hypot(y) < dead as f64 {
        return None;
    }
    Some(((x.atan2(-y) / std::f64::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize)
}

impl Ring {
    fn new(origin: Point, screen: Screen) -> Self {
        let edge = screen.px(102);
        let work = screen.full;
        let center = if work.width <= edge * 2 || work.height <= edge * 2 {
            work.center()
        } else {
            work.inset(edge).clamp(origin)
        };
        Self {
            origin,
            center,
            screen,
            active: None,
        }
    }

    fn hit(&self, p: Point) -> Option<usize> {
        let offset = p.minus(self.origin);
        // At a monitor edge the visual centre can move. A stationary release
        // must still cancel, then use the visible wheel as the hit target.
        if offset.close(Point(0, 0), self.screen.px(4)) {
            return None;
        }
        let d = p.minus(self.center);
        direction(d.0, d.1, self.screen.px(26))
    }
}

impl Scene<'_> {
    pub fn ring_active(&self) -> bool {
        self.ring.is_some()
    }

    pub fn open_ring(&mut self, at: Point) -> bool {
        if self.ring_active()
            || self.captured()
            || self.board.crop().is_none()
            || self.ui.pick.is_some()
            || self.ui.pair.is_some()
            || self.processing.is_some()
            || self.playback.is_some()
            || self.review.is_some()
            || self.reading.is_some()
            || self.assist.busy()
            || self.working.is_some()
            || self.board.polyline()
        {
            return false;
        }
        self.pending = None;
        self.click_origin = None;
        self.ui.menu = None;
        self.tip = false;
        self.hover = None;
        self.ring = Some(Ring::new(at, Screen::at(self.desktop, at)));
        self.dirty = true;
        true
    }

    pub fn move_ring(&mut self, p: Point) {
        if let Some(r) = &mut self.ring {
            let next = r.hit(p);
            self.dirty |= r.active != next;
            r.active = next;
        }
    }

    pub fn close_ring(&mut self, at: Option<Point>) -> Result<Next, String> {
        let Some(r) = self.ring.take() else {
            return Ok(Next::Stay);
        };
        self.reflow();
        let Some(index) = at.and_then(|p| r.hit(p)) else {
            return Ok(Next::Stay);
        };
        let slot = &self.options.editor.ring[index];
        let cmd = match slot {
            RingSlot::Tool { choice } => choice
                .variant
                .map_or(Cmd::Choose(choice.tool), |v| Cmd::Variant(choice.tool, v)),
            RingSlot::Palette => Cmd::Palette,
            RingSlot::Picker => Cmd::PickInk,
            RingSlot::Empty => return Ok(Next::Stay),
            _ => Cmd::Set(Param::Color(
                slot.color(&self.board.tools.palette)
                    .ok_or("invalid swatch")?,
            )),
        };
        self.command(cmd)
    }

    pub(super) fn draw_ring(&self, canvas: &mut Palette<'_>) -> bool {
        let Some(r) = self.ring else { return false };
        let o = self.options;
        let px = |v| r.screen.px(v);
        let disc = |p: Point, rad: i32| Area::new(p.0 - rad, p.1 - rad, rad * 2, rad * 2);
        let base = if o.dark { 0x151820 } else { 0xf6f8fa };
        let fg = if o.dark { 0xf8fafc } else { 0x14171a };
        let panel = disc(r.center, px(96));
        // Text runs are painted after the optical layer, so clip underlying labels first.
        canvas
            .labels
            .retain(|label| label.area.intersection(panel).is_none());
        canvas.panel(panel, px(96), r.screen, o);
        canvas.dot(r.center, px(42), base);
        canvas.dot(r.center, px(24), self.board.style().color);
        for (i, item) in o.editor.ring.iter().enumerate() {
            let angle = i as f32 * std::f32::consts::FRAC_PI_4;
            let selected = r.active == Some(i);
            let radius = px(if selected { 68 } else { 64 }) as f32;
            let p = r.center.offset(
                (angle.sin() * radius).round() as i32,
                (-angle.cos() * radius).round() as i32,
            );
            let d = px(if selected { 47 } else { 40 });
            if selected {
                canvas.dot(p, d + px(5), o.accent);
            }
            canvas.rounded(disc(p, d / 2), d / 2, base, 222);
            if let Some(color) = item.color(&self.board.tools.palette) {
                canvas.dot(p, d - px(8), color);
                continue;
            }
            match item {
                RingSlot::Tool { choice } => {
                    let v = choice
                        .variant
                        .unwrap_or_else(|| self.board.tools.variant(choice.tool));
                    let (icon, _) = toolbar::symbol(choice.tool, v);
                    canvas.icon(icon, p, d - px(17), fg, o.accent);
                }
                RingSlot::Picker => canvas.icon(Icon::Pipette, p, d - px(17), fg, o.accent),
                RingSlot::Palette => {
                    for (j, c) in self.board.tools.palette.iter().enumerate() {
                        let a = j as f32 * std::f32::consts::FRAC_PI_3;
                        canvas.dot(
                            p.offset(
                                (px(9) as f32 * a.cos()) as i32,
                                (px(9) as f32 * a.sin()) as i32,
                            ),
                            px(9),
                            *c,
                        );
                    }
                }
                _ => canvas.dot(p, px(4), fg),
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_clockwise_slots_and_dead_zone() {
        let points = [
            (0, -50),
            (40, -40),
            (50, 0),
            (40, 40),
            (0, 50),
            (-40, 40),
            (-50, 0),
            (-40, -40),
        ];
        for (i, (x, y)) in points.into_iter().enumerate() {
            assert_eq!(direction(x, y, 26), Some(i))
        }
        assert_eq!(direction(8, 6, 26), None);
        let r = Ring::new(Point(0, 0), Screen::test());
        assert_eq!(r.hit(Point(0, 0)), None);
        assert_eq!(r.hit(r.center), None);
        assert_eq!(r.hit(r.center.offset(0, 64)), Some(4));
    }
}

#[cfg(test)]
mod interaction {
    use super::*;
    use crate::config::{
        editor::{Snap, ToolChoice},
        Config,
    };
    use std::ptr::null_mut;

    #[test]
    fn choice_applies_only_to_new_selection_and_wheel_cancels() {
        let mut options = Config::default().options();
        options.editor.snap = Snap::Off;
        options.editor.start_tool = Some(ToolChoice {
            tool: ToolId::Count,
            variant: Some(Variant::Text),
        });
        options.editor.ring[2] = RingSlot::Color {
            color: "#abc123".into(),
        };
        options.editor.ring[4] = RingSlot::Tool {
            choice: ToolChoice {
                tool: ToolId::Arrow,
                variant: Some(Variant::Polyline),
            },
        };
        let center = Point(410, 340);
        let mut s = Scene::new(
            null_mut(),
            Area::new(0, 0, 1280, 800),
            center,
            &options,
            Doc::default(),
            false,
        );
        assert!(!s.open_ring(center));
        s.press(Point(130, 130), false, 0).unwrap();
        s.release(Point(770, 540)).unwrap();
        assert_eq!(s.board.tools.id, ToolId::Count);
        assert_eq!(s.board.tools.variant(ToolId::Count), Variant::Text);
        assert!(s.open_ring(center));
        let mut pixels = vec![0; 1280 * 800];
        let mut canvas = Palette::new(&mut pixels, 1280, 800);
        canvas.label(Area::new(398, 330, 90, 30), "under", 14, 0xffffff);
        canvas.label(Area::new(20, 40, 90, 30), "outside", 14, 0xffffff);
        assert!(s.draw_ring(&mut canvas));
        assert_eq!(canvas.labels.len(), 1);
        assert_eq!(canvas.labels[0].text, "outside");
        s.close_ring(Some(center)).unwrap();
        assert_eq!(s.board.tools.id, ToolId::Count);
        assert!(s.open_ring(center));
        s.close_ring(Some(center.offset(0, 160))).unwrap();
        assert_eq!(s.board.tools.id, ToolId::Arrow);
        assert_eq!(s.board.tools.variant(ToolId::Arrow), Variant::Polyline);
        s.commit_selection(Area::new(20, 20, 860, 690));
        assert_eq!(s.board.tools.id, ToolId::Arrow);
        assert!(s.open_ring(center));
        s.close_ring(Some(center.offset(220, 0))).unwrap();
        assert_eq!(s.board.style().color, 0xabc123);
        assert!(s.board.doc.marks().is_empty());
    }

    #[test]
    fn snap_click_uses_displayed_bounds_and_drag_ignores_them() {
        let mut opts = Config::default().options();
        opts.editor.snap = Snap::Off;
        opts.editor.auto_snap = true;
        for drag in [false, true] {
            let mut s = Scene::new(
                null_mut(),
                Area::new(0, 0, 1280, 800),
                Point(110, 110),
                &opts,
                Doc::default(),
                false,
            );
            let at = Point(110, 110);
            let hit = Area::new(105, 105, 295, 295);
            s.start_crop(at, Some(hit));
            let end = if drag { Point(395, 395) } else { at };
            s.release(end).unwrap();
            let expected = if drag {
                Area::new(110, 110, 285, 285)
            } else {
                hit
            };
            assert_eq!(s.board.crop(), Some(expected));
        }
    }
}
