use super::*;
use crate::{markup::replay::Replay, overlay::paint::Palette};

pub(super) struct Player {
    replay: Replay,
    started: Instant,
    pixels: Vec<u32>,
    _sound: Option<voxnip_media::Playback>,
    ms: u64,
}
impl Scene<'_> {
    pub(super) fn next_playback(&self) -> Option<Instant> {
        let p = self.playback.as_ref()?;
        let ms = ((p.ms / 50 + 1) * 50).min(p.replay.duration);
        Some(p.started + Duration::from_millis(ms))
    }
    pub fn disable_replay(&mut self) {
        self.ui.attach_replay = false;
        self.reflow();
    }
    pub fn attach_replay(&self) -> bool {
        self.ui.attach_replay && self.board.doc.has_replay()
    }
    pub fn stop_playback(&mut self) -> bool {
        if self.playback.take().is_none() {
            return false;
        }
        self.click_origin = None;
        self.reflow();
        true
    }
    pub fn play(&mut self, replay: Replay) -> Result<(), String> {
        let mut pixels = vec![0; replay.cover.pixels.len()];
        replay.render(0, &mut pixels)?;
        let sound = if replay.sound.is_empty() {
            None
        } else {
            Some(voxnip_media::Playback::start(&replay.sound)?)
        };
        self.playback = Some(Player {
            replay,
            pixels,
            started: Instant::now(),
            _sound: sound,
            ms: 0,
        });
        self.dirty = true;
        Ok(())
    }
    pub fn playing_frame(&self) -> Option<(Area, &[u32])> {
        Some((self.board.crop()?, &self.playback.as_ref()?.pixels))
    }
    pub(super) fn tick_playback(&mut self) {
        let Some(player) = self.playback.as_mut() else {
            return;
        };
        let ms = player.started.elapsed().as_millis() as u64;
        if ms >= player.replay.duration {
            self.stop_playback();
            return;
        }
        if ms / 50 == player.ms / 50 {
            return;
        }
        player.ms = ms;
        if let Err(e) = player.replay.render(ms, &mut player.pixels) {
            self.stop_playback();
            self.problem(e);
        }
        self.dirty = true
    }
    pub(super) fn draw_progress(&self, canvas: &mut Palette<'_>) {
        let (Some(player), Some(rect)) = (&self.playback, self.board.crop()) else {
            return;
        };
        let px = |n| self.screen.px(n);
        let o = self.options;
        canvas.border(rect.inset(-px(2)), px(2), o.accent);
        let w = px(316);
        let h = px(36);
        let space = self.screen.work.inset(px(9));
        let y = if rect.bottom() + px(12) + h <= space.bottom() {
            rect.bottom() + px(10)
        } else if rect.y - px(12) - h >= space.y {
            rect.y - px(10) - h
        } else {
            rect.bottom() - h - px(12)
        };
        let panel = space.fit(rect.center().0 - w / 2, y, w, h);
        canvas.panel(panel, px(18), self.screen, o);
        let clock = |ms: u64| format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60);
        canvas.label(
            panel.shift(0, -px(2)),
            format!(
                "{}    {} / {}    Esc",
                tr(&o.lang, "标注回放"),
                clock(player.ms),
                clock(player.replay.duration)
            ),
            px(13),
            if o.dark { 0xf5f8fe } else { 0x172330 },
        );
        let line = Area::new(
            panel.x + px(18),
            panel.bottom() - px(6),
            panel.width - px(36),
            px(2),
        );
        canvas.rect(line, 0x888888, 118);
        canvas.rect(
            Area {
                width: (line.width as u64 * player.ms / player.replay.duration) as i32,
                ..line
            },
            o.accent,
            256,
        );
    }
}
