//! A single shaped layout supplies drawing, selection, and the edit caret.
use super::{Mark, Point, Rect, TextLayout, TextLine, Tool};
use unicode_segmentation::UnicodeSegmentation;
use windows::{
    core::{w, PCWSTR},
    Win32::Graphics::DirectWrite::*,
};

impl TextLine {
    fn at(&self, index: usize) -> i32 {
        self.x + self.offsets[index.clamp(self.start, self.end) - self.start]
    }
}

impl TextLayout {
    pub fn caret(&self, index: usize) -> Point {
        let i = self
            .lines
            .partition_point(|l| l.start <= index)
            .saturating_sub(1);
        let l = &self.lines[i];
        Point {
            x: l.at(index),
            y: l.y,
        }
    }

    pub fn hit(&self, p: Point) -> usize {
        let i = self.lines.partition_point(|l| l.y <= p.y).saturating_sub(1);
        let l = &self.lines[i];
        let x = p.x - l.x;
        if x >= l.width {
            return l.end;
        }
        if x <= 0 {
            return l.start;
        }
        let right = l.offsets.partition_point(|&pos| pos < x);
        let before = l.offsets[right - 1];
        let after = l.offsets[right];
        if x - before < after - x {
            l.start + l.offsets.partition_point(|&pos| pos < before)
        } else {
            l.start + right
        }
    }

    pub fn selection(&self, start: usize, end: usize) -> Vec<Rect> {
        let (a, b) = (start.min(end), start.max(end));
        if a == b {
            return Vec::new();
        }
        let mut result = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            let next = self.lines.get(i + 1).map_or(l.end, |n| n.start);
            if b <= l.start {
                break;
            }
            if a >= next {
                continue;
            }
            let x = l.at(a);
            let mut right = l.at(b);
            if next > l.end && b > l.end {
                right = (right + (self.font / 5).max(1)).min(self.bounds.right());
            }
            if right > x {
                result.push(Rect {
                    x,
                    y: l.y,
                    w: right - x,
                    h: l.height,
                });
            }
        }
        result
    }
}

// A break penalty represents the percentage of type size worth trading for
// a better break. None of these preferences can prevent a frame from fitting.
fn break_costs(text: &str, wide: &[u16]) -> Vec<i32> {
    use windows_sys::Win32::Globalization::{ubrk_close, ubrk_next, ubrk_open, UBRK_WORD};
    let mut costs = vec![0; wide.len() + 1];
    let mut status = 0;
    // SAFETY: ICU reads this UTF-16 slice until the iterator is closed.
    // Its offsets and DirectWrite's line lengths use the same code units.
    unsafe {
        let words = ubrk_open(
            UBRK_WORD,
            c"zh".as_ptr().cast(),
            wide.as_ptr(),
            wide.len() as i32,
            &mut status,
        );
        if !words.is_null() {
            costs.fill(15);
            costs[0] = 0;
            loop {
                let i = ubrk_next(words);
                if i < 0 {
                    break;
                }
                costs[i as usize] = 0;
            }
            ubrk_close(words);
        }
    }
    let mut index = 0;
    let mut opening = false;
    for (byte, c) in text.char_indices() {
        if opening || "，。！？、；：）】」』”’》…,.!?;:%％)］]".contains(c) {
            costs[index] = 30;
        }
        opening = "（【「『“‘《([［".contains(c);
        index += c.len_utf16();
        if c.is_numeric() {
            let after = &text[byte + c.len_utf8()..];
            let tail = after.trim_start_matches([' ', '\t', '　', '\u{a0}']);
            let length = unit_len(tail);
            if length > 0 {
                let spaces = after[..after.len() - tail.len()].encode_utf16().count();
                let end = index + spaces + length;
                costs[index..end].fill(30);
            }
        }
    }
    costs
}

fn unit_len(tail: &str) -> usize {
    // Some Chinese measurement words (including 像素) are not segmented
    // as a single word on every Windows language pack.
    const UNITS: &str = concat!(
        "个像素 像素 字号 英寸 厘米 毫米 千米 公里 平方米 分钟 小时 毫秒 ",
        "千克 公斤 字节 毫升 摄氏度 磅 米 秒 天 倍 度 页 字 行 列 个 % ％ ‰ ℃ °",
    );
    if let Some(s) = UNITS.split_ascii_whitespace().find(|s| tail.starts_with(s)) {
        return s.encode_utf16().count();
    }
    const SYMBOLS: &str = concat!(
        "px pt dp dip sp em rem in mm cm m km g kg ml l s ms fps hz khz mhz ghz ",
        "b kb mb gb tb kib mib gib dpi ppi",
    );
    let n = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
    if n > 0
        && SYMBOLS
            .split_ascii_whitespace()
            .any(|unit| tail[..n].eq_ignore_ascii_case(unit))
    {
        n
    } else {
        0
    }
}

fn break_penalty(lines: &[DWRITE_LINE_METRICS], costs: &[i32]) -> i32 {
    let mut index = 0;
    let mut result = 0;
    for line in &lines[..lines.len() - 1] {
        index += line.length as usize;
        if line.newlineLength == 0 {
            result += costs[index];
        }
    }
    result
}

const MIN_FONT: i32 = 4;
const UNBOUNDED: f32 = 1_000_000.;

thread_local! {
    static SHAPER: Option<IDWriteFactory2> = unsafe {DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()};
}

struct Input {
    factory: IDWriteFactory2,
    face: Vec<u16>,
    wide: Vec<u16>,
    boundary: Vec<bool>,
}

impl Input {
    fn new(mark: &Mark) -> Option<Self> {
        let wide: Vec<_> = mark.text.encode_utf16().collect();
        let mut boundary = vec![false; wide.len() + 1];
        boundary[0] = true;
        let mut index = 0;
        for cluster in mark.text.graphemes(true) {
            index += cluster.encode_utf16().count();
            boundary[index] = true;
        }
        Some(Self {
            factory: SHAPER.with(Clone::clone)?,
            face: mark.style.face.encode_utf16().chain([0]).collect(),
            wide,
            boundary,
        })
    }

    fn measure(&self, m: &Mark, font: i32) -> Option<Shaped> {
        self.measure_width(m, font, UNBOUNDED)
    }

    fn measure_width(&self, m: &Mark, font: i32, limit: f32) -> Option<Shaped> {
        let stroke = if m.style.stroke {
            ((font + 8) / 16).clamp(1, 5)
        } else {
            0
        };
        let pad = stroke
            + if m.style.background {
                (font / 6).max(2)
            } else {
                0
            };
        let width = m
            .text_box
            .map_or(UNBOUNDED, |(w, _)| (w - 2 * pad).max(1) as f32)
            .min(limit);
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: face has a NUL terminator. DirectWrite receives the original
        // UTF-16 data so its line indices include CRLF and surrogate pairs.
        let (native, overhang, lines) = unsafe {
            let format = self
                .factory
                .CreateTextFormat(
                    PCWSTR(self.face.as_ptr()),
                    None,
                    if m.style.bold {
                        DWRITE_FONT_WEIGHT_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font as f32,
                    w!("zh-CN"),
                )
                .ok()?;
            if m.text_box.is_none() {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            }
            let native = self
                .factory
                .CreateTextLayout(&self.wide, &format, width, UNBOUNDED)
                .ok()?;
            native.GetMetrics(&mut metrics).ok()?;
            let overhang = native.GetOverhangMetrics().ok()?;
            let mut lines = vec![DWRITE_LINE_METRICS::default(); metrics.lineCount as usize];
            let mut count = 0;
            native.GetLineMetrics(Some(&mut lines), &mut count).ok()?;
            lines.truncate(count as usize);
            (native, overhang, lines)
        };
        if lines.is_empty() {
            return None;
        }
        let left = overhang.left.max(0.).ceil() as i32;
        let top = overhang.top.max(0.).ceil() as i32;
        let origin = if m.text_box.is_some() {
            Point {
                x: m.a.x + pad + left,
                y: m.a.y + pad + top,
            }
        } else {
            m.a
        };
        let visible_width = metrics.width.max(metrics.layoutWidth + overhang.right);
        let content_width = visible_width
            .max(metrics.widthIncludingTrailingWhitespace.min(width))
            .ceil() as i32;
        let content_height = metrics
            .height
            .max(metrics.layoutHeight + overhang.bottom)
            .ceil() as i32;
        let ink = Rect {
            x: origin.x - left,
            y: origin.y - top,
            w: left + content_width,
            h: top + content_height,
        };
        let mut bounds = ink.pad(pad);
        let mut fits = true;
        if let Some((w, h)) = m.text_box {
            let mut end = 0;
            fits = bounds.w <= w
                && bounds.h <= h
                && lines.iter().all(|line| {
                    end += line.length as usize;
                    !line.isTrimmed.as_bool() && self.boundary[end]
                });
            // A note that no longer fits must keep its real, draggable
            // frame inside the crop even when the laid-out ink is taller.
            if m.fixed || !fits {
                bounds = Rect {
                    x: m.a.x,
                    y: m.a.y,
                    w,
                    h,
                };
            }
        }
        Some(Shaped {
            factory: self.factory.clone(),
            font,
            native,
            lines,
            origin,
            ink: ink.pad(stroke),
            bounds,
            stroke,
            fits,
        })
    }

    fn caption(&self, m: &Mark, mut best: Shaped, costs: &[i32]) -> Option<Shaped> {
        let max_font = best.font;
        let max_lines = best.lines.len();
        let mut score = break_penalty(&best.lines, costs);
        // Test full width and a narrower measure that moves an incomplete
        // word to the next line. Keep the original string and UTF-16 offsets.
        let smallest = ((max_font * 3 + 3) / 4).max(MIN_FONT);
        for font in (smallest..=max_font).rev() {
            let loss = (max_font - font) * 100 / max_font;
            if loss >= score {
                break;
            }
            let mut limit = UNBOUNDED;
            for pass in 0..3 {
                let candidate = self.measure_width(m, font, limit)?;
                if !candidate.fits || candidate.lines.len() > max_lines {
                    break;
                }
                let penalty = break_penalty(&candidate.lines, costs);
                let narrower = if penalty > 0 && pass < 2 {
                    let layout = candidate.details(self)?;
                    layout
                        .lines
                        .iter()
                        .zip(&candidate.lines)
                        .filter(|(l, d)| {
                            d.newlineLength == 0 && l.end < self.wide.len() && costs[l.end] > 0
                        })
                        .filter_map(|(l, _)| {
                            let split = (l.start + 1..l.end)
                                .rev()
                                .find(|&i| costs[i] == 0 && self.boundary[i])?;
                            Some(l.offsets[split - l.start] + 1)
                        })
                        .max()
                } else {
                    None
                };
                if penalty + loss < score {
                    score = penalty + loss;
                    best = candidate;
                }
                let Some(width) = narrower else {
                    break;
                };
                if width as f32 >= limit {
                    break;
                }
                limit = width as f32;
            }
        }
        Some(best)
    }

    fn fit(&self, m: &Mark) -> Option<Shaped> {
        let mut shaped = self.fit_font(m)?;
        if !shaped.fits || m.text_box.is_none() || !(2..=12).contains(&shaped.lines.len()) {
            return Some(shaped);
        }
        let costs = break_costs(&m.text, &self.wide);
        shaped = self.caption(m, shaped, &costs)?;
        if m.text.contains(['\r', '\n']) {
            return Some(shaped);
        }
        // For a short caption with an orphaned final word, try a narrower
        // measure. Preserve the selected font, manual breaks, and the
        // original UTF-16 indices; never insert artificial newlines into text.
        let visual = shaped.details(self)?;
        let n = visual.lines.len() as i32;
        let longest = visual.lines.iter().map(|l| l.width).max()?;
        let last = visual.lines.last()?.width;
        if last * 2 >= longest {
            return Some(shaped);
        }
        let average = (visual.lines.iter().map(|l| l.width).sum::<i32>() + n - 1) / n;
        for width in [
            average,
            average + shaped.font / 2,
            average + shaped.font,
            (average + longest) / 2,
        ] {
            if width < 1 || width >= longest {
                continue;
            }
            let Some(candidate) = self.measure_width(m, shaped.font, width as f32) else {
                continue;
            };
            if candidate.fits
                && candidate.lines.len() == shaped.lines.len()
                && break_penalty(&candidate.lines, &costs) <= break_penalty(&shaped.lines, &costs)
                && candidate.details(self)?.lines.last()?.width > last
            {
                return Some(candidate);
            }
        }
        Some(shaped)
    }

    fn fit_font(&self, m: &Mark) -> Option<Shaped> {
        let mut high = m.style.font.clamp(MIN_FONT, 256);
        let preferred = self.measure(m, high)?;
        if preferred.fits || high == MIN_FONT {
            return Some(preferred);
        }
        let mut best = self.measure(m, MIN_FONT)?;
        if !best.fits {
            return Some(best);
        }
        while high - best.font > 1 {
            let size = (best.font + high) / 2;
            let candidate = self.measure(m, size)?;
            if candidate.fits {
                best = candidate;
            } else {
                high = size;
            }
        }
        Some(best)
    }
}

pub(super) struct Shaped {
    pub factory: IDWriteFactory2,
    pub native: IDWriteTextLayout,
    pub origin: Point,
    pub font: i32,
    pub ink: Rect,
    pub bounds: Rect,
    pub stroke: i32,
    pub fits: bool,
    lines: Vec<DWRITE_LINE_METRICS>,
}

impl Shaped {
    fn details(&self, input: &Input) -> Option<TextLayout> {
        // Get all shaped advances at once, never remeasure a growing prefix.
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); input.wide.len().max(1)];
        let mut count = 0;
        unsafe {
            self.native
                .GetClusterMetrics(Some(&mut clusters), &mut count)
                .ok()?;
        }
        let mut positions = vec![0.0f64; input.wide.len() + 1];
        let mut pos = 0;
        let mut pen = 0.0;
        for c in &clusters[..count as usize] {
            let end = pos + c.length as usize;
            let before = pen;
            pen += c.width as f64;
            let stops = input.boundary[pos + 1..=end].iter().filter(|&&b| b).count();
            let mut i = 0;
            while pos < end {
                pos += 1;
                positions[pos] = if input.boundary[pos] {
                    i += 1;
                    before + (pen - before) * i as f64 / stops as f64
                } else {
                    positions[pos - 1]
                };
            }
        }
        let mut start = 0;
        let mut y = 0.0f32;
        let mut lines = Vec::with_capacity(self.lines.len());
        for l in &self.lines {
            let next = start + l.length as usize;
            let end = next - l.newlineLength as usize;
            let limit = if self.fits {
                self.ink.right() - self.stroke - self.origin.x
            } else {
                i32::MAX
            };
            let offsets: Vec<_> = positions[start..=end]
                .iter()
                .map(|v| ((v - positions[start]).round() as i32).min(limit))
                .collect();
            let top = y.round() as i32;
            y += l.height;
            let height = y.round() as i32 - top;
            lines.push(TextLine {
                start,
                end,
                x: self.origin.x,
                y: self.origin.y + top,
                height,
                width: *offsets.last()?,
                offsets,
            });
            start = next;
        }
        Some(TextLayout {
            font: self.font,
            line_height: lines[0].height,
            bounds: self.bounds,
            fits: self.fits,
            lines,
        })
    }
}

impl Mark {
    pub(super) fn shaped(&self) -> Option<Shaped> {
        Input::new(self)?.fit(self)
    }
    pub fn text_layout(&self) -> Option<TextLayout> {
        if self.tool != Tool::Text {
            return None;
        }
        let input = Input::new(self)?;
        input.fit(self)?.details(&input)
    }
}
