use super::{gpu, put_image, restore, Area};
use crate::optics::{Finish, Glass};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(in crate::overlay) struct Lenses {
    pub(super) device: Option<gpu::Device>,
    pub(super) pending: Option<Receiver<Option<gpu::Device>>>,
    panels: Vec<Panel>,
    index: usize,
    pub(super) hint: Option<(Area, Vec<u32>)>,
}

struct Panel {
    radius: i32,
    scale: f32,
    dark: bool,
    area: Area,
    input: Vec<u32>,
    output: Vec<u32>,
    controls: Vec<Control>,
}

struct Control {
    area: Area,
    radius: i32,
    finish: Finish,
    output: Vec<u32>,
}

impl Lenses {
    pub(in crate::overlay) fn keep_hint(&mut self, pixels: &[u32], bounds: Area, r: Area) {
        if r.intersection(bounds) != Some(r)
            || self.panels[..self.index]
                .iter()
                .any(|p| p.area.intersection(r).is_some())
        {
            return;
        }
        let mut saved = Vec::with_capacity((r.width * r.height) as usize);
        for y in r.y..r.bottom() {
            let offset = (y * bounds.width + r.x) as usize;
            saved.extend_from_slice(&pixels[offset..][..r.width as usize]);
        }
        self.hint = Some((r, saved));
    }

    pub(in crate::overlay) fn restore_button(
        &self,
        pixels: &mut [u32],
        bounds: Area,
        bar: Area,
        area: Area,
    ) {
        let panel = self.panels.iter().find(|p| p.area == bar).unwrap();
        restore(pixels, bounds.width, &panel.output, bar, area);
    }

    pub(in crate::overlay) fn control(
        &mut self,
        pixels: &mut [u32],
        bounds: Area,
        area: Area,
        radius: i32,
        glass: &Glass,
        finish: Finish,
    ) -> bool {
        let Some(panel) = self.panels[..self.index].iter_mut().rev().find(|p| {
            p.area.intersection(area) == Some(area)
                && p.scale == glass.scale
                && p.dark == glass.dark
        }) else {
            return false;
        };
        // A control may overlap another surface. Only reuse a lens over
        // exactly its own pristine, already-redacted parent pixels.
        let width = area.width as usize;
        let rows = |y: i32| {
            let i = (y * bounds.width + area.x) as usize;
            &pixels[i..i + width]
        };
        for y in area.y..area.bottom() {
            let start = ((y - panel.area.y) * panel.area.width + area.x - panel.area.x) as usize;
            if rows(y) != &panel.output[start..start + width] {
                return false;
            }
        }
        if let Some(entry) = panel
            .controls
            .iter()
            .find(|c| c.area == area && c.radius == radius && c.finish == finish)
        {
            put_image(pixels, bounds.width, area, &entry.output);
            return true;
        }
        panel.controls.retain(|c| {
            c.area.intersection(area).is_none() || c.area == area && c.finish != finish
        });
        let mut output = Vec::with_capacity(width * area.height as usize);
        for y in area.y..area.bottom() {
            output.extend_from_slice(rows(y));
        }
        let local = Area::new(0, 0, area.width, area.height);
        glass.paint(&mut output, width, local.into(), radius as f32, finish);
        put_image(pixels, bounds.width, area, &output);
        panel.controls.push(Control {
            area,
            radius,
            finish,
            output,
        });
        true
    }

    pub(super) fn begin(&mut self) {
        self.hint = None;
        self.panels.truncate(self.index);
        self.index = 0;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(device) => self.device = device,
                Err(_) => {}
            }
            self.pending = None;
        }
    }

    pub(in crate::overlay) fn paint(
        &mut self,
        pixels: &mut [u32],
        bounds: Area,
        r: Area,
        radius: i32,
        glass: &Glass,
    ) {
        // For clipped controls preserve the full lens' optical centre.
        if r.intersection(bounds) != Some(r) {
            glass.paint(
                pixels,
                bounds.width as usize,
                r.into(),
                radius as f32,
                Finish::Panel,
            );
            return;
        }
        let stride = bounds.width as usize;
        let width = r.width as usize;
        let rows = pixels[(r.y * bounds.width + r.x) as usize..]
            .chunks(stride)
            .take(r.height as usize)
            .map(|row| &row[..width]);
        let index = self.index;
        self.index += 1;
        // Never trust a document version for the backdrop: overlapping controls,
        // playback or a new redaction can all change it. Compare every pixel.
        if let Some(panel) = self.panels.get_mut(index).filter(|panel| {
            panel.area.width == r.width
                && panel.area.height == r.height
                && panel.radius == radius
                && panel.scale == glass.scale
                && panel.dark == glass.dark
                && rows.clone().eq(panel.input.chunks_exact(width))
        }) {
            if panel.area != r {
                for c in &mut panel.controls {
                    c.area = c.area.shift(r.x - panel.area.x, r.y - panel.area.y);
                }
                panel.area = r;
            }
            put_image(pixels, bounds.width, r, &panel.output);
            return;
        }
        let (mut input, mut output) = self
            .panels
            .get_mut(index)
            .map(|panel| {
                (
                    std::mem::take(&mut panel.input),
                    std::mem::take(&mut panel.output),
                )
            })
            .unwrap_or_default();
        input.clear();
        input.reserve((r.width * r.height) as usize);
        for row in rows {
            input.extend_from_slice(row);
        }
        output.clone_from(&input);
        let local = Area::new(0, 0, r.width, r.height);
        let accelerated = self
            .device
            .as_mut()
            .is_some_and(|d| d.glass(&mut output, local, radius, glass).is_ok());
        if !accelerated {
            self.device = None;
            glass.paint(
                &mut output,
                width,
                local.into(),
                radius as f32,
                Finish::Panel,
            );
        }
        put_image(pixels, bounds.width, r, &output);
        let panel = Panel {
            area: r,
            radius,
            scale: glass.scale,
            dark: glass.dark,
            input,
            output,
            controls: Vec::new(),
        };
        if index < self.panels.len() {
            self.panels[index] = panel;
        } else {
            self.panels.push(panel);
        }
    }
}
