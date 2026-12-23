//! Paint only the current presentation buffer after redaction, before ink.
use super::*;
use crate::optics::{Finish, Glass};

impl Palette<'_> {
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
        if matches!(finish, Finish::Panel) {
            if let Some(lenses) = self.lenses.as_mut() {
                lenses.paint(self.pixels, self.bounds, r, radius, &glass);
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
            for x in work.x..work.right() {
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
