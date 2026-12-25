//! Paint only the current presentation buffer after redaction, before ink.
use super::*;
use crate::optics::{Finish, Glass};

impl Palette<'_> {
    // A small highlight on the curved lip, drawn after the cached glass
    // but before text and icons. No clock or background animation.
    pub(super) fn highlight(&mut self, r: Area, radius: i32, screen: Screen) {
        let Some(light) = self.light.filter(|p| r.inset(-screen.px(4)).contains(*p)) else {
            return;
        };
        let Some(clip) = r.intersection(self.bounds) else {
            return;
        };
        let gain = 1. / (r.height.max(1) as f32 * 0.94).powi(2);
        let scale = 96. / screen.dpi as f32;
        let inset = screen.px(3);
        let core = r.inset(inset);
        for y in clip.y..clip.bottom() {
            let dy = (y - light.1) as f32;
            let (l, h) = interior(core, (radius - inset).max(0), y, clip);
            for x in (clip.x..l).chain(h..clip.right()) {
                let d = distance(r, x, y, radius) * scale;
                if !(0.0..2.5).contains(&d) {
                    continue;
                }
                let dx = (x - light.0) as f32;
                let reach = (1. - (dx * dx + dy * dy) * gain).max(0.);
                let gleam = (1. - ((d - 0.74) * 0.74).powi(2)).max(0.) * reach * reach;
                let i = self.index(x, y);
                self.pixels[i] = mix(self.pixels[i], 0xf2fbff, (gleam * 152.) as u32);
            }
        }
    }

    pub(super) fn lens(
        &mut self,
        r: Area,
        radius: i32,
        screen: Screen,
        dark: bool,
        finish: Finish,
    ) {
        let glass = Glass {
            scale: screen.dpi as f32 / 96.,
            dark,
        };
        self.damage.add(r);
        if let Some(lenses) = self.lenses.as_mut() {
            if matches!(finish, Finish::Panel) {
                lenses.paint(self.pixels, self.bounds, r, radius, &glass);
                return;
            }
            if lenses.control(self.pixels, self.bounds, r, radius, &glass, finish) {
                return;
            }
        }
        glass.paint(
            self.pixels,
            self.bounds.width as usize,
            r.into(),
            radius as f32,
            finish,
        )
    }

    pub fn panel(&mut self, r: Area, radius: i32, screen: Screen, options: &Options) {
        // Preserve the shadow and the unfiltered Solid treatment. The lens
        // never sees shadow pixels inside the panel's rounded contour.
        let Some(work) = r.inset(-5).intersection(self.bounds) else {
            return;
        };
        self.damage.add(work);
        for y in work.y..work.bottom() {
            let (left, right) = if options.glass && !(r.y..r.bottom()).contains(&y) {
                let left = (r.x + radius).clamp(work.x, work.right());
                let right = (r.right() - radius).clamp(left, work.right());
                let d = (y - r.y).min(r.bottom() - 1 - y) as f32 + 0.5;
                if d < -0.5 {
                    self.rect(
                        Area::new(left, y, right - left, 1),
                        0x03070f,
                        ((5. + d) * 9.) as u32,
                    );
                }
                (left, right)
            } else if options.glass {
                interior(r, radius, y, work)
            } else {
                (work.x, work.x)
            };
            for x in (work.x..left).chain(right..work.right()) {
                let d = distance(r, x, y, radius);
                let i = self.index(x, y);
                let source = self.pixels[i];
                if d < -0.5 {
                    if d > -5. {
                        self.pixels[i] = mix(source, 0x03070f, ((5. + d) * 9.) as u32);
                    }
                } else if !options.glass {
                    let u = (x - r.x) as f32 / r.width as f32;
                    let v = (y - r.y) as f32 / r.height as f32;
                    let base = if options.dark { 0x20242a } else { 0xf4f6f9 };
                    let lip = (1.5 - d).max(0.) * (24. + 80. * (u + v - 1.).abs());
                    let col = mix(base, 0xffffff, lip as u32);
                    self.pixels[i] = mix(source, col, ((d + 0.5) * 256.).min(256.) as u32);
                }
            }
        }
        if options.glass {
            self.lens(r, radius, screen, options.dark, Finish::Panel);
        }
    }
}
