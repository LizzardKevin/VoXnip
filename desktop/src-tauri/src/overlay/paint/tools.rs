use super::*;
use crate::optics::Finish;

const DARK_INK: u32 = 0x1b2028;
const LIGHT_INK: u32 = 0xf4f7fb;

fn readable_accent(accent: u32, dark: bool) -> u32 {
    if dark {
        return accent;
    }
    match accent {
        0x82d3ff => 0x006fdf,
        0xf9a080 => 0xdf440d,
        0xbfaaff => 0x7440ed,
        0x45dabb => 0x008d72,
        0xd3dce7 => 0x191e25,
        _ => 0x008735,
    }
}

impl Palette<'_> {
    pub(in crate::overlay) fn swap_hint(&mut self, r: Area, saved: &mut [u32]) {
        let w = r.width as usize;
        for (y, background) in (r.y..r.bottom()).zip(saved.chunks_exact_mut(w)) {
            let i = self.index(r.x, y);
            self.pixels[i..i + w].swap_with_slice(background);
        }
        self.damage.add(r);
    }

    pub fn tools(
        &mut self,
        panels: &[Panel],
        options: &Options,
        screen: Screen,
        hover: Option<Cmd>,
        meter: f32,
    ) {
        let px = |n| screen.px(n);
        let ink = if options.dark { LIGHT_INK } else { DARK_INK };
        let accent = options.accent;
        let tone = readable_accent(accent, options.dark);
        for panel in panels {
            let r = panel.rect;
            let radius = px(if options.roomy { 20 } else { 16 });
            let strip = !panel
                .items
                .iter()
                .any(|item| matches!(item.face, Face::Option(..)));
            let radius = if strip && options.glass {
                (r.height / 2).min(px(30))
            } else {
                radius
            };
            if self.previous_hover.is_none() {
                self.panel(r, radius, screen, options);
            }
            for item in &panel.items {
                let b = item.rect;
                if let Some(old) = self.previous_hover {
                    if Some(item.cmd) != old && Some(item.cmd) != hover {
                        continue;
                    }
                    self.lenses
                        .as_mut()
                        .unwrap()
                        .restore_button(self.pixels, self.bounds, r, b);
                    self.damage.add(b);
                }
                let center = b.center();
                let over = hover == Some(item.cmd) && item.enabled;
                if item.line && self.previous_hover.is_none() {
                    self.rect(
                        Area::new(b.x - px(6), b.y + px(6), px(1), b.height - px(12)),
                        ink,
                        57,
                    )
                }
                let primary_action =
                    matches!(item.cmd, Cmd::Done | Cmd::ApplyResult | Cmd::TranslateNow);
                let selected = item.selected && !matches!(item.face, Face::Color(_));
                if options.glass {
                    if primary_action || selected {
                        let radius = if primary_action {
                            b.height / 2
                        } else {
                            px(14).min(b.height * 2 / 5)
                        };
                        let fill = if over {
                            mix(accent, 0xffffff, 45)
                        } else {
                            accent
                        };
                        self.lens(b, radius, screen, options.dark, Finish::Accent(fill));
                        if over {
                            self.highlight(b, radius, screen);
                        }
                    } else if over {
                        self.lens(b, px(13), screen, options.dark, Finish::Hover);
                        self.highlight(b, px(13), screen);
                    }
                } else if primary_action {
                    self.rounded(b, px(11), accent, 256);
                    if over {
                        self.rounded(b, px(11), 0xffffff, 70)
                    }
                } else if selected {
                    self.rounded(b, px(9), tone, if options.dark { 64 } else { 43 });
                    if over {
                        self.rounded(b, px(9), tone, 25)
                    }
                } else if over {
                    self.rounded(b, px(9), ink, if options.dark { 36 } else { 21 })
                }
                let primary = if !item.enabled && item.cmd != Cmd::Size {
                    mix(self.get(center), ink, 90)
                } else if matches!(
                    item.cmd,
                    Cmd::Cancel | Cmd::Delete | Cmd::CancelJob | Cmd::Clear
                ) && over
                {
                    0xff625e
                } else if options.glass && selected {
                    DARK_INK
                } else if item.selected {
                    tone
                } else {
                    ink
                };
                let detail = if !item.enabled
                    || item.selected
                    || matches!(item.cmd, Cmd::Cancel | Cmd::Delete | Cmd::Clear)
                {
                    primary
                } else {
                    tone
                };
                let size = px(if options.roomy { 23 } else { 20 });
                match item.face {
                    Face::Icon(glyph) => {
                        let s = if matches!(glyph, Icon::GripVertical) {
                            px(15)
                        } else {
                            size.min(b.height - px(6))
                        };
                        self.icon(glyph, center, s, primary, detail);
                        if item.group {
                            // Keep the variant indicator inside the curved lens.
                            let inset = px(if options.glass { 5 } else { 4 });
                            let side = px(if options.glass { 4 } else { 5 });
                            for line in 0..side {
                                self.rect(
                                    Area::new(
                                        b.right() - inset - line,
                                        b.bottom() - inset - side + line,
                                        line + 1,
                                        1,
                                    ),
                                    primary,
                                    220,
                                );
                            }
                        }
                    }
                    Face::Dot(dia) => self.dot(center, px(dia), primary),
                    Face::Color(c) => {
                        let d = px(if options.roomy { 22 } else { 19 });
                        if item.selected {
                            self.dot(center, d + px(5), ink);
                            self.dot(
                                center,
                                d + px(2),
                                if options.dark { 0x20242a } else { 0xffffff },
                            );
                        }
                        self.dot(center, d, c);
                        if item.selected {
                            self.icon(Icon::Check, center, px(14), contrast(c), contrast(c));
                        }
                    }
                    Face::Rainbow => {
                        let radius = px(10);
                        for y in -radius..=radius {
                            for x in -radius..=radius {
                                if x * x + y * y > radius * radius {
                                    continue;
                                }
                                let a = ((y as f32).atan2(x as f32) + std::f32::consts::PI) * 3.
                                    / std::f32::consts::PI;
                                let colors = [
                                    0xf68377, 0xffbe6b, 0xd5ef75, 0x3be1ab, 0x60adf6, 0xc383f4,
                                    0xf68377,
                                ];
                                let j = (a as usize).min(5);
                                let rgb = mix(colors[j], colors[j + 1], (a.fract() * 256.) as u32);
                                self.rect(Area::new(center.0 + x, center.1 + y, 1, 1), rgb, 256)
                            }
                        }
                        self.icon(Icon::Plus, center, px(14), 0xffffff, 0xffffff);
                    }
                    Face::Number(n) => self.label(b, n.to_string(), px(13), primary),
                    Face::Language(text) => {
                        self.label(
                            Area::new(b.x, b.y, b.width - px(14), b.height),
                            tr(&options.lang, text),
                            px(13),
                            primary,
                        );
                        self.label(
                            Area::new(b.right() - px(20), b.y, px(18), b.height),
                            "▾",
                            px(14),
                            primary,
                        );
                    }
                    Face::Swap => self.label(b, "⇄", px(20), primary),
                    Face::Compact => self.label(b, "Compact", px(13), primary),
                    Face::CopyText => {
                        self.label(b, tr(&options.lang, item.name), px(13), contrast(accent))
                    }
                    Face::Done => {
                        let ink = contrast(accent);
                        let label = tr(&options.lang, item.name);
                        if label.encode_utf16().count() > 6 {
                            self.icon(Icon::Check, center, size, ink, ink);
                        } else {
                            self.icon(Icon::Check, center.offset(-px(20), 0), px(17), ink, ink);
                            self.label(
                                Area::new(b.x + px(21), b.y, b.width - px(23), b.height),
                                label,
                                px(13),
                                ink,
                            );
                        }
                    }
                    Face::Option(glyph, caption) => {
                        self.icon(
                            glyph,
                            Point(b.x + px(17), center.1),
                            px(19),
                            primary,
                            detail,
                        );
                        self.labels.push(Label {
                            area: Area::new(b.x + px(36), b.y, b.width - px(62), b.height),
                            text: item.caption.as_deref().unwrap_or(caption).into(),
                            size: px(13),
                            color: primary,
                            left: true,
                        });
                        if item.selected {
                            self.icon(
                                Icon::Check,
                                Point(b.right() - px(14), center.1),
                                px(15),
                                primary,
                                primary,
                            );
                        }
                    }
                    Face::Speaking => {
                        let d = px(13);
                        self.rounded(
                            Area::new(center.0 - d / 2, center.1 - d / 2, d, d),
                            px(3),
                            0xf96460,
                            256,
                        );
                        self.rect(
                            Area::new(
                                b.x + 2,
                                b.bottom() - 3,
                                ((b.width - 4) as f32 * meter) as i32,
                                2,
                            ),
                            tone,
                            256,
                        );
                    }
                }
            }
        }
    }

    pub fn recording(
        &mut self,
        anchor: Area,
        bars: &[Panel],
        screen: Screen,
        options: &Options,
        voice: &crate::overlay::assist::Assist,
        holding: bool,
    ) {
        let px = |n| screen.px(n);
        let prompt = tr(
            &options.lang,
            if holding {
                "松开转写"
            } else {
                "单击停止"
            },
        );
        let label_width = prompt
            .chars()
            .map(|c| if c.is_ascii() { 8 } else { 14 })
            .sum::<i32>();
        let width = px(136 + label_width);
        let height = px(38);
        let work = screen.work.inset(px(6));
        let y = anchor.center().1 - height / 2;
        let gap = px(12);
        let areas = [
            work.fit(anchor.right() + gap, y, width, height),
            work.fit(anchor.x - width - gap, y, width, height),
            work.fit(anchor.x, anchor.bottom() + gap, width, height),
            work.fit(anchor.x, anchor.y - height - gap, width, height),
        ];
        let r = areas
            .iter()
            .copied()
            .find(|a| {
                a.intersection(anchor).is_none()
                    && bars.iter().all(|b| a.intersection(b.rect).is_none())
            })
            .unwrap_or(areas[0]);
        self.panel(r, height / 2, screen, options);
        let ink = if options.dark { LIGHT_INK } else { DARK_INK };
        let tone = readable_accent(options.accent, options.dark);
        self.dot(Point(r.x + px(17), r.center().1), px(9), 0xff5f58);
        for (i, peak) in voice.peaks.iter().enumerate() {
            let h = px(3) + (*peak * px(21) as f32).round() as i32;
            let x = r.x + px(30 + i as i32 * 4);
            self.rounded(
                Area::new(x, r.center().1 - h / 2, px(2), h),
                px(1),
                tone,
                256,
            );
        }
        let seconds = voice.seconds();
        self.label(
            Area::new(r.x + px(73), r.y, px(48), height),
            format!("{:02}:{:02}", seconds / 60, seconds % 60),
            px(14),
            ink,
        );
        self.label(
            Area::new(r.x + px(121), r.y, px(label_width + 4), height),
            prompt,
            px(13),
            ink,
        );
    }

    pub fn toast(&mut self, around: Area, message: &str, screen: Screen, above: bool) {
        let px = |n| screen.px(n);
        let w = message
            .chars()
            .map(|c| if c.is_ascii() { 8 } else { 14 })
            .sum::<i32>()
            + 24;
        let h = px(30);
        let y = if above && around.y > screen.work.y + h + px(7)
            || around.bottom() + px(7) + h > screen.work.bottom()
        {
            around.y - px(7) - h
        } else {
            around.bottom() + px(7)
        };
        let rect = screen
            .work
            .inset(px(3))
            .fit(around.center().0 - px(w) / 2, y, px(w), h);
        // Labels are composited later. Never restore an unfinished label
        // or a region a hovering control can change underneath this hint.
        if self.retain_hint
            && self
                .labels
                .iter()
                .all(|l| l.area.intersection(rect).is_none())
        {
            if let Some(lenses) = &mut self.lenses {
                lenses.keep_hint(self.pixels, self.bounds, rect);
            }
        }
        self.rounded(rect, px(9), 0x101720, 244);
        self.label(rect.inset(px(3)), message, px(13), 0xf5f8fe);
    }
}
