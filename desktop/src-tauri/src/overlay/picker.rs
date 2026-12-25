use super::{
    layout::{Area, Point},
    paint::{self, Palette},
    screen::Screen,
    toolbar::Icon,
    Options,
};
use std::{
    f32::consts::TAU,
    time::{Duration, Instant},
};
const TRANSITION: Duration = Duration::from_millis(235);

#[derive(Clone, Copy)]
enum Drag {
    Hue,
    Sat,
    Light,
}

pub(super) enum Action {
    Stay,
    Cancel,
    Apply(u32),
}

pub(super) struct Picker {
    pub(super) panel: Area,
    pub(super) screen: Screen,
    h: f32,
    s: f32,
    l: f32,
    pub rgb: u32,
    original: u32,
    transition: Option<Instant>,
    pub(super) recent: Vec<u32>,
    drag: Option<Drag>,
    wheel: HueBand,
}

fn rgb(h: f32, s: f32, l: f32) -> u32 {
    let a = s * l.min(1. - l);
    let channel = |n: f32| {
        let k = (n + h * 12.).rem_euclid(12.);
        ((l - a * (k - 3.).min(9. - k).clamp(-1., 1.)) * 255.).round() as u32
    };
    channel(0.) << 16 | channel(8.) << 8 | channel(4.)
}

// The ring does not depend on the dragged color. Cache just its two
// chromatic bands per row; never cache any pixels from the user's image.
struct HueBand {
    radius: i32,
    rows: Vec<(i32, i32, usize)>,
    pixels: Vec<(u32, f32)>,
}

impl HueBand {
    fn new(screen: Screen) -> Self {
        let r = screen.px(55);
        let rim = screen.px(9);
        let radius = r + rim + 1;
        let mut rows = Vec::with_capacity((2 * radius) as usize);
        let mut pixels = Vec::with_capacity((r * rim * 13) as usize);
        for y in -radius..radius {
            let mut left = 0;
            let mut right = 0;
            let offset = pixels.len();
            for x in 0..radius {
                let f = x as f32;
                let g = y as f32;
                let a = rim as f32 + 0.5 - (f.hypot(g) - r as f32).abs();
                if a <= 0. {
                    continue;
                }
                if offset == pixels.len() {
                    left = x;
                }
                right = x + 1;
                pixels.push((rgb(f.atan2(-g) / TAU, 1., 0.5), a));
                pixels.push((rgb((-f).atan2(-g) / TAU, 1., 0.5), a));
            }
            rows.push((left, right, offset));
        }
        Self {
            radius,
            rows,
            pixels,
        }
    }
    fn draw(&self, c: &mut Palette<'_>, mid: Point) {
        for (row, &(from, to, index)) in self.rows.iter().enumerate() {
            if from == to {
                continue;
            }
            let y = mid.1 + row as i32 - self.radius;
            c.gradient(Area::new(mid.0 + from, y, to - from, 1), |x, _| {
                self.pixels[index + ((x - mid.0 - from) as usize) * 2]
            });
            let skip = from.max(1);
            c.gradient(Area::new(mid.0 - to + 1, y, to - skip, 1), |x, _| {
                self.pixels[index + ((mid.0 - x - from) as usize) * 2 + 1]
            });
        }
    }
}

impl Picker {
    pub fn new(p: Point, screen: Screen, color: u32) -> Self {
        let px = |n| screen.px(n);
        let work = screen.work;
        let y = if p.1 + px(172) <= work.bottom() {
            p.1 + px(12)
        } else {
            p.1 - px(172)
        };
        let panel = work.fit(p.0 - px(76), y, px(310), px(160));
        let (h, s, l) = paint::hsl(color);
        Self {
            panel,
            screen,
            h: h as f32 / 360.,
            s: s as f32 / 100.,
            l: l as f32 / 100.,
            rgb: color,
            original: color,
            transition: None,
            recent: crate::colors::recent_colors(),
            drag: None,
            wheel: HueBand::new(screen),
        }
    }
    fn set_preview(&mut self, color: u32) {
        if color == self.original {
            self.transition = None;
        } else if self.rgb == self.original {
            self.transition = Some(Instant::now());
        }
        self.rgb = color;
    }
    pub fn confirm(&self) -> Action {
        if self.rgb == self.original {
            Action::Cancel
        } else {
            Action::Apply(self.rgb)
        }
    }
    pub fn animating(&self) -> bool {
        self.transition.is_some()
    }
    pub fn tick(&mut self) -> bool {
        let Some(start) = self.transition else {
            return false;
        };
        if start.elapsed() >= TRANSITION {
            self.transition = None
        }
        true
    }

    fn at(&self, x: i32, y: i32) -> Point {
        self.panel
            .pos()
            .offset(self.screen.px(x), self.screen.px(y))
    }
    fn swatch(&self, i: usize) -> Point {
        self.at(169 + 29 * (i % 5) as i32, 108 + 28 * (i / 5) as i32)
    }
    pub fn press(&mut self, p: Point) -> Action {
        let px = |v| self.screen.px(v);
        if !self.panel.contains(p) {
            return Action::Cancel;
        }
        if self.at(287, 21).close(p, px(13)) {
            return Action::Cancel;
        }
        let Point(x, y) = p.minus(self.at(76, 80));
        let radius = (x as f32).hypot(y as f32);
        if radius <= px(42) as f32 {
            return if self.rgb == self.original {
                Action::Stay
            } else {
                self.confirm()
            };
        }
        for (i, &color) in self.recent.iter().enumerate() {
            if self.swatch(i).close(p, px(12)) {
                let (h, s, l) = paint::hsl(color);
                self.h = h as f32 / 360.;
                self.s = s as f32 / 100.;
                self.l = l as f32 / 100.;
                self.set_preview(color);
                return Action::Stay;
            }
        }
        self.drag = if radius <= px(68) as f32 {
            Some(Drag::Hue)
        } else if p.0 >= self.at(163, 0).0 && p.0 <= self.at(301, 0).0 {
            [(49, Drag::Sat), (76, Drag::Light)]
                .into_iter()
                .find_map(|(y, drag)| ((p.1 - self.at(0, y).1).abs() <= px(12)).then_some(drag))
        } else {
            None
        };
        self.move_to(p);
        Action::Stay
    }
    pub fn release(&mut self) {
        self.drag = None;
    }
    pub fn move_to(&mut self, p: Point) -> bool {
        let Some(drag) = self.drag else { return false };
        let previous = (self.h, self.s, self.l, self.rgb);
        let value = ((p.0 - self.at(176, 0).0) as f32 / self.screen.px(114) as f32).clamp(0., 1.);
        match drag {
            Drag::Hue => {
                let Point(x, y) = p.minus(self.at(76, 80));
                self.h = ((x as f32).atan2(-y as f32) / TAU).rem_euclid(1.);
                if self.s == 0. {
                    self.s = 1.;
                }
                if self.l == 0. || self.l == 1. {
                    self.l = 0.5;
                }
            }
            Drag::Sat => self.s = value,
            Drag::Light => self.l = value,
        }
        self.set_preview(rgb(self.h, self.s, self.l));
        (self.h, self.s, self.l, self.rgb) != previous
    }

    // Smooth union of the swatch and a smaller lens on the hue ring.
    // The gradient of the same surface supplies the refracting edge normal.
    fn draw_drop(&self, c: &mut Palette<'_>, mid: Point, glass: bool) {
        let scale = self.screen.dpi as f32 / 96.;
        let radius = self.screen.px(68);
        let (sin, cos) = (self.h * TAU).sin_cos();
        let bounds = Area::new(
            mid.0 - radius,
            mid.1 - radius,
            2 * radius + 1,
            2 * radius + 1,
        );
        c.gradient(bounds, |x, y| {
            let x = (x - mid.0) as f32 / scale;
            let y = (y - mid.1) as f32 / scale;
            let distance2 = x * x + y * y;
            if distance2 < 33. * 33. {
                return (self.rgb, 1.);
            }
            if distance2 > 67. * 67. {
                return (0, 0.);
            }
            let r = distance2.sqrt();
            let u = x - 54. * sin;
            let v = y + 54. * cos;
            let t = (u * u + v * v).sqrt().max(0.001);
            let join = ((r - 41. - t + 10.) / 40. + 0.5).clamp(0., 1.);
            let d = (41. - r) * (1. - join) + (10. - t) * join + 20. * join * (1. - join);
            if d <= -2.5 {
                return (0, 0.);
            }
            if join == 0. && d >= 5. {
                return (self.rgb, 1.);
            }
            let alpha = (d * scale + 0.5).clamp(0., 1.);
            if d < 0. && alpha == 0. {
                return (0x101428, 0.26 * (1. + d / 2.5).max(0.));
            }
            let rim = (1. - d / 1.35).clamp(0., 1.);
            if !glass {
                return (
                    paint::mix(self.rgb, paint::contrast(self.rgb), (rim * 198.) as u32),
                    alpha,
                );
            }
            let nx = x / r * (1. - join) + u / t * join;
            let ny = y / r * (1. - join) + v / t * join;
            let light = (-0.52 * nx - 0.85 * ny).clamp(-1., 1.);
            let edge = (1. - d / 5.).clamp(0., 1.);
            let bend = 6. * edge;
            let hue = (x - bend * nx).atan2(bend * ny - y) / TAU;
            let glass_color = rgb(hue, 1., 0.5);
            let amount = (0.45 * join + 0.18 * edge).min(0.7);
            let color = paint::mix(self.rgb, glass_color, (amount * 256.) as u32);
            let shadow = edge * (0.13 - 0.09 * light);
            let color = paint::mix(color, 0x101428, (shadow * 256.) as u32);
            let shine = rim * (0.58 + 0.37 * light) + edge * edge * 0.32 * light.max(0.);
            let sparkle = (1. - ((u + 3.2).powi(2) + (v + 4.7).powi(2)) / 7.).max(0.);
            (
                paint::mix(
                    color,
                    0xffffff,
                    ((shine + sparkle * 0.95).min(1.) * 256.) as u32,
                ),
                alpha * (1. - 0.14 * join),
            )
        });

        // A white drag handle needs a quiet outside edge even on yellow.
        let tip_x = mid.0 as f32 + 54. * scale * sin;
        let tip_y = mid.1 as f32 - 54. * scale * cos;
        let span = self.screen.px(11);
        c.gradient(
            Area::new(
                tip_x as i32 - span,
                tip_y as i32 - span,
                span * 2 + 1,
                span * 2 + 1,
            ),
            |x, y| {
                let offset = ((x as f32 - tip_x).hypot(y as f32 - tip_y) - 7.25 * scale).abs();
                let white = (scale + 0.5 - offset).clamp(0., 1.);
                let shadow = (1. - offset / (2.7 * scale)).max(0.) * 0.48;
                let opacity = white + shadow * (1. - white);
                let color = paint::mix(
                    0x172236,
                    0xffffff,
                    (256. * white / opacity.max(0.001)) as u32,
                );
                (color, opacity)
            },
        );
    }

    fn draw_confirmation(&self, c: &mut Palette<'_>, o: &Options, ink: u32) {
        let changed = self.rgb != self.original;
        let t = if o.editor.motion {
            self.transition.map_or(1., |start| {
                (start.elapsed().as_secs_f32() / TRANSITION.as_secs_f32()).min(1.)
            })
        } else {
            1.
        };
        let ease = 1. - (1. - t).powi(3);
        c.icon(Icon::X, self.at(287, 21), self.screen.px(15), ink, ink);
        if changed {
            let size = (self.screen.px(34) as f32
                * ease
                * (1. + 0.16 * (t * TAU - 1.3).sin() * (1. - t))) as i32;
            if size > 1 {
                let color = paint::contrast(self.rgb);
                c.icon(Icon::Check, self.at(76, 80), size, color, color);
            }
        }
    }

    pub fn draw(&self, c: &mut Palette<'_>, o: &Options) {
        let px = |n| self.screen.px(n);
        let ink = if o.dark { 0xf6f9ff } else { 0x152030 };
        c.labels
            .retain(|l| l.area.intersection(self.panel).is_none());
        c.panel(self.panel, px(21), self.screen, o);
        let mid = self.at(76, 80);
        let handle = |c: &mut Palette<'_>, p: Point, color: u32| {
            c.dot(p, px(18), 0x253041);
            c.dot(p, px(16), 0xffffff);
            c.dot(p, px(11), color);
        };
        self.wheel.draw(c, mid);
        self.draw_drop(c, mid, o.glass);
        c.label(
            Area::new(self.at(154, 9).0, self.at(0, 9).1, px(93), px(24)),
            format!("#{:06X}", self.rgb),
            px(14),
            ink,
        );
        self.draw_confirmation(c, o, ink);
        for (name, y, value) in [("S", 49, self.s), ("L", 76, self.l)] {
            let start = self.at(176, y);
            c.label(
                Area::new(self.at(148, 0).0, start.1 - px(10), px(18), px(20)),
                name,
                px(12),
                ink,
            );
            let width = px(114);
            let color = |t| {
                if y == 49 {
                    rgb(self.h, t, self.l)
                } else {
                    rgb(self.h, self.s, t)
                }
            };
            let radius = px(5);
            c.gradient(
                Area::new(
                    start.0 - radius,
                    start.1 - radius,
                    width + 2 * radius + 1,
                    radius * 2 + 1,
                ),
                |x, y| {
                    let t = (x - start.0).clamp(0, width);
                    let d = ((x - start.0 - t) as f32).hypot((y - start.1) as f32);
                    (color(t as f32 / width as f32), radius as f32 + 0.5 - d)
                },
            );
            handle(
                c,
                start.offset((width as f32 * value).round() as i32, 0),
                self.rgb,
            );
        }
        for i in 0..10 {
            let center = self.swatch(i);
            let side = px(23);
            let rect = Area::new(center.0 - side / 2, center.1 - side / 2, side, side);
            c.rounded(rect, px(8), ink, 45);
            if let Some(&color) = self.recent.get(i) {
                c.rounded(rect.inset(px(1)), px(7), color, 256);
                if color == self.rgb {
                    let fg = paint::contrast(color);
                    c.icon(Icon::Check, center, px(14), fg, fg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_ring_preserves_every_pixel_and_never_freezes_its_backdrop() {
        for dpi in [96, 120, 144, 192] {
            let mut screen = Screen::test();
            screen.dpi = dpi;
            let band = HueBand::new(screen);
            let r = screen.px(55);
            let rim = screen.px(9);
            for (p, bg) in [(Point(151, 151), 0xff1a2230), (Point(285, 100), 0xfff4f6fc)] {
                let mut reference = vec![bg; 306 * 306];
                let mut output = reference.clone();
                Palette::new(&mut reference, 306, 306).gradient(
                    Area::new(0, 0, 306, 306),
                    |x, y| {
                        let x = (x - p.0) as f32;
                        let y = (y - p.1) as f32;
                        let a = rim as f32 + 0.5 - (x.hypot(y) - r as f32).abs();
                        if a <= 0. {
                            return (0, 0.);
                        }
                        (rgb(x.atan2(-y) / TAU, 1., 0.5), a)
                    },
                );
                band.draw(&mut Palette::new(&mut output, 306, 306), p);
                assert!(
                    reference == output,
                    "unexpected hue / coverage at {dpi} DPI"
                );
            }
        }
    }

    #[test]
    fn stationary_drag_and_return_to_original_stop_the_preview() {
        let mut p = Picker::new(Point(100, 150), Screen::test(), 0x123456);
        let anchor = p.at(76, 25);
        p.press(anchor);
        assert!(p.animating());
        assert!(!p.move_to(anchor));
        p.set_preview(p.original);
        assert!(!p.animating());
        assert!(!p.tick());
    }

    #[test]
    fn wheel_rails_and_history_align_at_screen_edges() {
        for dpi in [96, 120, 144, 192] {
            let mut screen = Screen::test();
            screen.dpi = dpi;
            let mut picker = Picker::new(Point(1919, 1079), screen, 0xffffff);
            assert_eq!(picker.panel.intersection(screen.work), Some(picker.panel));
            assert!(matches!(picker.press(picker.at(287, 21)), Action::Cancel));
            assert!(matches!(picker.press(picker.at(76, 25)), Action::Stay));
            assert_eq!(picker.rgb, 0xff0000);
            picker.release();
            picker.press(picker.at(176, 49));
            assert_eq!(picker.rgb, 0x808080);
            picker.release();
            picker.press(picker.at(290, 76));
            assert_eq!(picker.rgb, 0xffffff);
            picker.release();
            picker.press(picker.at(76, 25));
            picker.release();
            assert!(matches!(picker.press(picker.at(287, 21)), Action::Cancel));
            picker.recent = vec![0x123456; 10];
            assert!(matches!(
                picker.press(picker.at(76, 80)),
                Action::Apply(0xff0000)
            ));
            assert!(matches!(picker.press(picker.swatch(9)), Action::Stay));
            assert!(matches!(
                picker.press(picker.at(76, 80)),
                Action::Apply(0x123456)
            ));
            picker = Picker::new(Point(1919, 1079), screen, 0xff0000);
            assert!(matches!(picker.press(picker.at(287, 21)), Action::Cancel));
            picker.recent = vec![0x123456; 10];
            assert!(matches!(picker.press(Point(0, 0)), Action::Cancel));
            for dark in [true, false] {
                for glass in [true, false] {
                    let mut o = crate::config::Config::default().options();
                    o.dark = dark;
                    o.glass = glass;
                    let mut pixels = vec![0xff8499ae; 1920 * 1080];
                    let mut canvas = Palette::new(&mut pixels, 1920, 1080);
                    picker.draw(&mut canvas, &o);
                    assert_eq!(canvas.labels[0].text, "#FF0000");
                    let Point(cx, cy) = picker.at(76, 80);
                    for dy in -10..=10 {
                        for dx in -10..=10 {
                            assert_eq!(
                                pixels[((cy + dy) * 1920 + cx + dx) as usize] & 0xffffff,
                                picker.rgb,
                                "center must show the exact selected color"
                            );
                        }
                    }
                    let scale = dpi as f32 / 96.;
                    let tip_y = cy - (54. * scale).round() as i32;
                    let tip_x = cx + (7.25 * scale).round() as i32;
                    assert_eq!(
                        pixels[(tip_y * 1920 + tip_x) as usize] & 0xffffff,
                        0xffffff,
                        "drag handle must stay visible"
                    );
                    let Point(x, y) = picker.swatch(9);
                    assert_eq!(pixels[(y * 1920 + x) as usize] & 0xffffff, 0x123456);
                }
            }
        }
    }
}
