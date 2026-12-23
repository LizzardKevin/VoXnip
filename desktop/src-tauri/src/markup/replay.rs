//! Reconstruct only the surviving annotations. Neither undo history nor
//! pixels hidden in the final composition are a video source.
use super::{Doc, Mark, Point, Rect, Tool};
use crate::{
    output::{Image, Rendered},
    voice::RATE,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
struct Cue {
    start_ms: u64,
    end_ms: u64,
    text: String,
    #[serde(rename = "box")]
    area: [i32; 4],
    kind: &'static str,
    color: String,
    #[serde(skip)]
    mark: Option<Mark>,
}

pub struct Replay {
    pub cover: Rendered,
    base: Image,
    protected: Vec<Rect>,
    cues: Vec<Cue>,
    pub duration: u64,
    pub sound: Vec<i16>,
    pub notes: String,
}

fn kind(tool: Tool) -> &'static str {
    match tool {
        Tool::Text => "text",
        Tool::Count => "badge",
        Tool::Pen => "ink",
        Tool::High => "highlight",
        Tool::Polyline => "polyline",
        Tool::Arrow => "arrow",
        Tool::Rect => "rectangle",
        Tool::Ellipse => "ellipse",
        Tool::Mosaic | Tool::Cover | Tool::Blur => "mask",
    }
}

impl Replay {
    pub fn new(
        doc: &Doc,
        source: Image,
        cover: Rendered,
        include_audio: bool,
    ) -> Result<Self, String> {
        let crop = doc.crop().ok_or("未选择区域")?;
        if (crop.w, crop.h) != (source.width, source.height)
            || (crop.w, crop.h) != (cover.width, cover.height)
            || source.pixels.len() != cover.pixels.len()
            || crop.w <= 0
            || crop.h <= 0
            || source.pixels.len() != crop.w as usize * crop.h as usize
        {
            return Err("回放尺寸不匹配".into());
        }
        let mut replay = Self {
            cover,
            base: source,
            protected: vec![],
            cues: vec![],
            duration: 180,
            sound: vec![],
            notes: doc.notes(),
        };
        let local = |r: Rect| Rect {
            x: r.x - crop.x,
            y: r.y - crop.y,
            ..r
        };
        for (i, mark) in doc.marks().iter().enumerate() {
            let Some(bounds) = mark.bounds().intersect(crop) else {
                continue;
            };
            let note = doc.visible_note(i);
            if mark.protects_pixels() || (mark.label().is_some() && note.is_none()) {
                // Bake the final region into the very first frame, including
                // any later ink above it. Never export its prior text or audio.
                replay
                    .protected
                    .push(local(bounds.pad(2).intersect(crop).unwrap()));
                continue;
            }
            let mut m = mark.clone();
            m.translate(-crop.x, -crop.y);
            let audio = if include_audio {
                mark.label().and_then(|l| l.audio.clone())
            } else {
                None
            };
            let gap = doc
                .marks()
                .get(i + 1)
                .map_or(680, |next| next.at_ms.saturating_sub(mark.at_ms));
            let dwell = if note.is_some() {
                1150
            } else {
                gap.clamp(350, 900)
            };
            let subject = mark.body_bounds().intersect(crop).unwrap_or(bounds);
            replay.push(
                Some(m),
                local(subject),
                note.unwrap_or_default(),
                dwell,
                audio,
            )?;
        }
        if !doc.caption().trim().is_empty() {
            let audio = if include_audio {
                doc.caption_audio()
            } else {
                None
            };
            replay.push(None, local(crop), doc.caption().trim().into(), 1200, audio)?;
        }
        replay.duration = (replay.duration + 480).max(1600);
        if !replay.sound.is_empty() {
            replay
                .sound
                .resize(replay.duration as usize * RATE / 1000, 0);
        }
        Self::protect(&replay.protected, &replay.cover, &mut replay.base.pixels);
        Ok(replay)
    }

    fn push(
        &mut self,
        mark: Option<Mark>,
        r: Rect,
        text: String,
        dwell: u64,
        audio: Option<Arc<[i16]>>,
    ) -> Result<(), String> {
        let start_ms = self.duration;
        let duration = audio
            .as_ref()
            .map_or(0, |s| (s.len() as u64 * 1000).div_ceil(RATE as u64));
        let end_ms = start_ms + dwell.max(duration + 160);
        if end_ms + 480 > 300_000 || self.cues.len() >= 100 {
            return Err("实况最多支持 100 条标注和 5 分钟回放".into());
        }
        if let Some(samples) = audio {
            self.sound.resize(start_ms as usize * RATE / 1000, 0);
            self.sound.extend_from_slice(&samples);
        }
        self.duration = end_ms;
        let color = mark
            .as_ref()
            .map(|m| format!("#{:06X}", m.style.color & 0xffffff))
            .unwrap_or_default();
        let kind = mark.as_ref().map_or("caption", |m| kind(m.tool));
        self.cues.push(Cue {
            start_ms,
            end_ms,
            text,
            area: [r.x, r.y, r.w, r.h],
            kind,
            color,
            mark,
        });
        Ok(())
    }

    pub fn omit_text(&mut self) {
        self.notes.clear();
        for cue in &mut self.cues {
            cue.text.clear()
        }
    }

    pub fn timeline(&self) -> Result<String, String> {
        serde_json::to_string(&self.cues).map_err(|e| e.to_string())
    }

    fn protect(regions: &[Rect], cover: &Image, frame: &mut [u32]) {
        for r in regions {
            for y in r.y..r.bottom() {
                let start = (y * cover.width + r.x) as usize;
                let range = start..start + r.w as usize;
                frame[range.clone()].copy_from_slice(&cover.pixels[range]);
            }
        }
    }

    pub fn render(&self, ms: u64, frame: &mut [u32]) -> Result<(), String> {
        if frame.len() != self.cover.pixels.len() {
            return Err("回放帧尺寸不正确".into());
        }
        if ms + 480 >= self.duration {
            frame.copy_from_slice(&self.cover.pixels);
            return Ok(());
        }
        frame.copy_from_slice(&self.base.pixels);
        let viewport = Rect {
            x: 0,
            y: 0,
            w: self.base.width,
            h: self.base.height,
        };
        let canvas = Doc::default();
        for cue in &self.cues {
            if ms < cue.start_ms {
                break;
            }
            let Some(mark) = &cue.mark else { continue };
            let draw_ms = ((cue.end_ms - cue.start_ms) * 2 / 3).min(540);
            let drawn = ms - cue.start_ms;
            let partial;
            let shown = if drawn < draw_ms {
                partial = progress(mark, drawn as f32 / draw_ms as f32);
                &partial
            } else {
                mark
            };
            if !canvas.render_top(frame, viewport, shown) {
                return Err("无法绘制标注回放".into());
            }
        }
        Self::protect(&self.protected, &self.cover, frame);
        Ok(())
    }
}

// Interpolate geometry rather than intermediate text keystrokes. This is
// important when the user corrected a transcription or erased a draft.
fn progress(mark: &Mark, t: f32) -> Mark {
    let mut m = mark.clone();
    let interpolate = |a: Point, b: Point, f: f32| Point {
        x: a.x + ((b.x - a.x) as f32 * f).round() as i32,
        y: a.y + ((b.y - a.y) as f32 * f).round() as i32,
    };
    if t < 0.8 {
        m.note = None
    }
    match m.tool {
        Tool::Pen | Tool::High | Tool::Polyline if m.points.len() >= 2 => {
            let at = t * (m.points.len() - 1) as f32;
            let i = (at.floor() as usize).min(m.points.len() - 2);
            m.b = interpolate(m.points[i], m.points[i + 1], at - i as f32);
            m.points.truncate(i + 1);
            if m.points.last() == Some(&m.b) {
                m.b = mark.points[i + 1];
            }
            m.points.push(m.b);
        }
        Tool::Pen | Tool::High | Tool::Arrow | Tool::Rect | Tool::Ellipse => {
            m.b = interpolate(m.a, m.b, t.max(0.05));
            if m.a == m.b {
                m.b = mark.b
            }
        }
        _ => {}
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::Style;

    fn setup() -> Doc {
        let mut doc = Doc::default();
        doc.set_crop(Some(Rect {
            x: 30,
            y: 20,
            w: 480,
            h: 236,
        }));
        doc
    }
    fn make(doc: &Doc, voice: bool) -> Replay {
        let r = doc.crop().unwrap();
        let original = Image {
            width: r.w,
            height: r.h,
            pixels: vec![0xff007093; (r.w * r.h) as usize],
        };
        let mut final_image = Image {
            width: r.w,
            height: r.h,
            pixels: original.pixels.clone(),
        };
        assert!(doc.render(&mut final_image.pixels, r, None, None));
        Replay::new(doc, original, Rendered(final_image), voice).unwrap()
    }
    fn speak(doc: &mut Doc, x: i32, y: i32, text: &str, sample: i16) {
        let mut m = Mark::new(Tool::Text, Point { x, y }, &Style::default(), 1000);
        m.text = text.into();
        m.audio = Some(vec![sample; RATE / 2].into());
        assert!(doc.add(m));
    }

    #[test]
    fn masks_apply_before_frame_zero_and_hidden_notes_have_no_audio_or_metadata() {
        let mut d = setup();
        speak(&mut d, 84, 65, "never disclose", 733);
        let mut m = Mark::new(Tool::Cover, Point { x: 43, y: 35 }, &Style::default(), 2500);
        m.straight();
        m.drag(Point { x: 290, y: 121 }, false);
        d.add(m);
        speak(&mut d, 57, 163, "visible", 144);
        let movie = make(&d, true);
        assert!(!movie.timeline().unwrap().contains("disclose"));
        assert_eq!(movie.notes, "visible");
        assert!(!movie.sound.contains(&733));
        assert!(movie.sound.contains(&144));
        let mut frame = vec![0; movie.base.pixels.len()];
        for ms in (0..movie.duration).step_by(50) {
            movie.render(ms, &mut frame).unwrap();
            for y in 16..100 {
                let at = 480 * y + 14;
                assert_eq!(&frame[at..at + 240], &movie.cover.pixels[at..at + 240]);
            }
        }
        assert_eq!(frame, movie.cover.pixels);
    }

    #[test]
    fn motion_uses_final_state_and_preserves_relative_coordinates_and_sound_order() {
        let mut doc = setup();
        let mut pen = Mark::new(Tool::Pen, Point { x: 40, y: 43 }, &Style::default(), 10);
        for x in 50..200 {
            pen.drag(Point { x, y: 45 }, false);
        }
        doc.add(pen);
        speak(&mut doc, 60, 94, "first", 812);
        speak(&mut doc, 141, 170, "second", 200);
        speak(&mut doc, 232, 180, "discarded", 399);
        doc.undo();
        let mut movie = make(&doc, true);
        assert_eq!(movie.notes, "first\nsecond");
        assert!(!movie.sound.contains(&399));
        let mut f = vec![0; movie.base.pixels.len()];
        movie.render(0, &mut f).unwrap();
        let first = f.clone();
        movie.render(300, &mut f).unwrap();
        assert_ne!(first, f);
        assert_ne!(f, movie.cover.pixels);
        assert_eq!(movie.cues[1].area[0], 30);
        for (i, value) in [(1, 812), (2, 200)] {
            let tick = movie.cues[i].start_ms as usize * RATE / 1000;
            assert_eq!(movie.sound[tick], value);
        }
        movie.omit_text();
        assert!(!movie.timeline().unwrap().contains("first"));
        assert!(movie.notes.is_empty());
        assert!(make(&doc, false).sound.is_empty());
    }
}
