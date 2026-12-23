use super::{gpu, put_image, Area};
use crate::optics::{Finish, Glass};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(in crate::overlay) struct Lenses {
    pub(super) device: Option<gpu::Device>,
    pub(super) pending: Option<Receiver<Option<gpu::Device>>>,
    panels: Vec<Panel>,
    index: usize,
}

struct Panel {
    radius: i32,
    scale: f32,
    dark: bool,
    area: Area,
    input: Vec<u32>,
    output: Vec<u32>,
}

impl Lenses {
    pub(super) fn begin(&mut self) {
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
        if let Some(panel) = self.panels.get(index).filter(|panel| {
            panel.area == r
                && panel.radius == radius
                && panel.scale == glass.scale
                && panel.dark == glass.dark
                && rows.clone().eq(panel.input.chunks_exact(width))
        }) {
            put_image(pixels, bounds.width, r, &panel.output);
            return;
        }
        let mut input = Vec::with_capacity((r.width * r.height) as usize);
        for row in rows {
            input.extend_from_slice(row);
        }
        let mut output = input.clone();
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
        };
        if index < self.panels.len() {
            self.panels[index] = panel;
        } else {
            self.panels.push(panel);
        }
    }
}
