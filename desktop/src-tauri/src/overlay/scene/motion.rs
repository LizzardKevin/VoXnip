//! Recover only omitted samples of the current, captured mouse stroke.
//! No background listener, timer or persistent pointer history is needed.
use super::*;

impl Scene<'_> {
    pub fn start_motion(&mut self, time: u32) {
        self.last_motion = time;
        self.ink_start = Some(time);
    }

    pub fn ink_motion(&mut self, p: Point, time: u32, release: bool) {
        let since = std::mem::replace(&mut self.last_motion, time);
        if !matches!(self.drag, Drag::Stroke { held: false, .. })
            || !self.board.showing().is_some_and(|m| !m.points.is_empty())
            || self.desktop.width > u16::MAX as i32
            || self.desktop.height > u16::MAX as i32
            || unsafe { GetCapture() } != self.owner
        {
            return;
        }
        let Some(area) = self.board.crop() else {
            return;
        };
        let query = MOUSEMOVEPOINT {
            x: (p.0 + self.desktop.x) & 0xffff,
            y: (p.1 + self.desktop.y) & 0xffff,
            // Button-up may follow the last motion by several milliseconds.
            time: if release { 0 } else { time },
            ..Default::default()
        };
        let mut recent = [MOUSEMOVEPOINT::default(); 64];
        let samples = history(query, &mut recent);
        if samples.len() < 2 {
            return;
        }
        let shift = self.buttons.shift;
        let mut extra = if release && p == self.pointer {
            &[][..]
        } else {
            between(samples, self.desktop, (self.pointer, since), (p, time))
        };
        // If the whole gesture is available, align its interior samples once
        // at release. The real press and release coordinates remain exact.
        if release && !shift {
            if let (Some(start), Some(draft)) = (self.ink_start, self.board.draft.as_mut()) {
                let mark = &mut draft.mark;
                if let Some(interior) =
                    complete_stroke(samples, self.desktop, (mark.a.into(), start), (p, time))
                {
                    if interior.len() + 2 >= mark.points.len() {
                        mark.points.truncate(1);
                        mark.b = mark.a;
                        extra = interior;
                    }
                }
            }
        }
        for sample in extra.iter().rev() {
            let pt = area.clamp(position(sample, self.desktop));
            self.track_travel(pt);
            self.board.drag(pt, shift);
        }
    }
}

// Absolute devices can round an intermediate coordinate differently in
// WM_MOUSEMOVE and GetMouseMovePointsEx. Prefer exact matches and only check
// neighbouring pixels when Windows cannot find the reported coordinate.
fn history(query: MOUSEMOVEPOINT, recent: &mut [MOUSEMOVEPOINT; 64]) -> &[MOUSEMOVEPOINT] {
    for (dx, dy) in [
        (0, 0),
        (1, 0),
        (0, 1),
        (-1, 0),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ] {
        let q = MOUSEMOVEPOINT {
            x: (query.x + dx) & 0xffff,
            y: (query.y + dy) & 0xffff,
            ..query
        };
        let n = unsafe {
            GetMouseMovePointsEx(
                size_of::<MOUSEMOVEPOINT>() as u32,
                &q,
                recent.as_mut_ptr(),
                64,
                GMMP_USE_DISPLAY_POINTS,
            )
        };
        if n > 0 {
            return &recent[..n as usize];
        }
    }
    &[]
}

fn complete_stroke(
    samples: &[MOUSEMOVEPOINT],
    desktop: Area,
    start: (Point, u32),
    end: (Point, u32),
) -> Option<&[MOUSEMOVEPOINT]> {
    let (tip, rest) = samples.split_first()?;
    let span = end.1.wrapping_sub(start.1);
    if !position(tip, desktop).close(end.0, 1) || tip.time.wrapping_sub(start.1) > span {
        return None;
    }
    let bounds = Area::new(0, 0, desktop.width, desktop.height);
    let mut same_tick = false;
    for (i, sample) in rest.iter().enumerate() {
        let elapsed = sample.time.wrapping_sub(start.1);
        if elapsed > span {
            return (!same_tick).then_some(&rest[..i]);
        }
        let point = position(sample, desktop);
        if !bounds.contains(point) {
            return None;
        }
        if elapsed == 0 {
            if point.close(start.0, 1) {
                return Some(&rest[..i]);
            }
            same_tick = true;
        }
    }
    None
}

// Windows packs each display coordinate into 16 bits, including negatives.
// Subtracting the virtual origin before masking also covers left-hand displays.
fn position(sample: &MOUSEMOVEPOINT, desktop: Area) -> Point {
    Point(
        (sample.x - desktop.x) & 0xffff,
        (sample.y - desktop.y) & 0xffff,
    )
}

fn between(
    samples: &[MOUSEMOVEPOINT],
    desktop: Area,
    previous: (Point, u32),
    current: (Point, u32),
) -> &[MOUSEMOVEPOINT] {
    let Some((last, rest)) = samples.split_first() else {
        return &[];
    };
    let span = current.1.wrapping_sub(previous.1);
    if !position(last, desktop).close(current.0, 1) || last.time.wrapping_sub(previous.1) > span {
        return &[];
    }
    let bounds = Area::new(0, 0, desktop.width, desktop.height);
    let mut count = 0;
    for (i, sample) in rest.iter().enumerate() {
        let elapsed = sample.time.wrapping_sub(previous.1);
        let point = position(sample, desktop);
        if elapsed > span || !bounds.contains(point) {
            break;
        }
        if elapsed == 0 && point.close(previous.0, 1) {
            return &rest[..i];
        }
        // Without an exact prior endpoint, reject samples sharing a timestamp
        // with mouse-down: their order relative to the press is ambiguous.
        if elapsed > 0 {
            count = i + 1;
        }
    }
    &rest[..count]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(x: i32, t: u32) -> MOUSEMOVEPOINT {
        MOUSEMOVEPOINT {
            x: x & 0xffff,
            y: 20,
            time: t,
            ..Default::default()
        }
    }
    #[test]
    fn coalesced_strokes_cross_zero_and_never_reach_back_before_the_press() {
        let virtual_screen = Area::new(-300, -100, 1000, 600);
        let records = [
            sample(40, 20),
            sample(-5, 19),
            sample(-19, 15),
            sample(-28, 15),
            sample(-38, 14),
        ];
        let middle = between(
            &records,
            virtual_screen,
            (Point(272, 120), 15),
            (Point(340, 120), 20),
        );
        assert_eq!(
            middle
                .iter()
                .rev()
                .map(|p| position(p, virtual_screen))
                .collect::<Vec<_>>(),
            [Point(281, 120), Point(295, 120)]
        );
        let no_anchor = between(
            &records,
            virtual_screen,
            (Point(290, 120), 15),
            (Point(340, 120), 20),
        );
        assert_eq!(no_anchor.len(), 1);
    }
    #[test]
    fn a_rounded_coalesced_position_keeps_the_next_corner_and_both_ends() {
        let area = Area::new(0, 0, 600, 150);
        let samples = [
            sample(346, 104),
            sample(345, 104),
            sample(333, 104),
            sample(305, 104),
            sample(270, 104),
            sample(106, 58),
            sample(13, 56),
        ];
        let extra = between(&samples, area, (Point(332, 20), 104), (Point(346, 20), 104));
        assert_eq!(extra.iter().map(|q| q.x).collect::<Vec<_>>(), [345]);
        let all =
            complete_stroke(&samples, area, (Point(106, 20), 58), (Point(346, 20), 105)).unwrap();
        assert_eq!(
            all.iter().rev().map(|q| q.x).collect::<Vec<_>>(),
            [270, 305, 333, 345]
        );
        assert!(
            complete_stroke(
                &samples[..4],
                area,
                (Point(106, 20), 58),
                (Point(346, 20), 105)
            )
            .is_none(),
            "不完整的尾部记录不得覆盖整条笔迹"
        );
        assert!(
            complete_stroke(&samples, area, (Point(106, 20), 105), (Point(346, 20), 115)).is_none(),
            "不能串入上一笔的采样"
        );
    }
    #[test]
    fn motion_clock_wrap_and_missing_endpoints_cannot_add_unrelated_segments() {
        let area = Area::new(0, 0, 200, 120);
        let samples = [
            sample(90, 1),
            sample(85, 0),
            sample(80, u32::MAX),
            sample(70, u32::MAX - 1),
        ];
        let start = (Point(80, 20), u32::MAX);
        assert_eq!(between(&samples, area, start, (Point(90, 20), 1)).len(), 1);
        assert!(between(&samples, area, start, (Point(100, 20), 1)).is_empty());
        assert!(between(&samples, area, (Point(85, 20), 2), (Point(90, 20), 3)).is_empty());
    }
}
