//! Placement and hit testing share one geometry. Never draw over the word
//! being recognized or over a toolbar button.
use super::*;
use crate::optics::Finish;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkAction {
    Convert,
    Next,
    Dismiss,
}

pub struct InkPrompt<'a> {
    pub area: Area,
    label: Area,
    apply: Area,
    next: Option<Area>,
    close: Area,
    text: &'a str,
}

fn width(text: &str) -> i32 {
    text.chars()
        .map(|ch| if ch.is_ascii() { 8 } else { 15 })
        .sum()
}

impl<'a> InkPrompt<'a> {
    pub fn place(
        choices: &'a [String],
        word: Area,
        screen: Screen,
        bars: &[Panel],
        options: &Options,
    ) -> Option<Self> {
        let px = |n| screen.px(n);
        let safe = screen.work.inset(px(6));
        let text = choices.first()?;
        let action = px(width(tr(&options.lang, "转为文字")) + 44);
        let buttons = px(30) * if choices.len() > 1 { 2 } else { 1 };
        let content = choices.iter().map(|s| width(s)).max()?.clamp(28, 204);
        let w = px(content + 26) + buttons + action;
        let h = px(38);
        if safe.width < action + buttons + px(32) || safe.height < h {
            return None;
        }
        let x = word.center().0 - w / 2;
        let y = word.center().1 - h / 2;
        let gap = px(12);
        let area = [
            (x, word.y - h - gap),
            (x, word.bottom() + gap),
            (word.right() + gap, y),
            (word.x - gap - w, y),
        ]
        .into_iter()
        .map(|(x, y)| safe.fit(x, y, w, h))
        .find(|a| {
            word.inset(-px(5)).intersection(*a).is_none()
                && bars
                    .iter()
                    .all(|b| b.rect.inset(-px(3)).intersection(*a).is_none())
        })?;
        let button = |n| {
            Area::new(
                area.right() - px(4) - n * px(30),
                area.y + px(4),
                px(30),
                area.height - px(8),
            )
        };
        let close = button(1);
        let next = (choices.len() > 1).then(|| button(2));
        let apply = Area::new(
            area.right() - buttons - action - px(4),
            close.y,
            action,
            close.height,
        );
        let label = Area::new(
            area.x + px(8),
            area.y,
            apply.x - area.x - px(13),
            area.height,
        );
        Some(Self {
            area,
            label,
            apply,
            next,
            close,
            text,
        })
    }

    pub fn hit(&self, p: Point) -> Option<InkAction> {
        if !self.area.contains(p) {
            return None;
        }
        Some(if self.close.contains(p) {
            InkAction::Dismiss
        } else if self.next.is_some_and(|r| r.contains(p)) {
            InkAction::Next
        } else {
            InkAction::Convert
        })
    }
}

impl Palette<'_> {
    pub fn ink_prompt(&mut self, prompt: &InkPrompt, screen: Screen, o: &Options, pointer: Point) {
        let px = |n| screen.px(n);
        let ink = if o.dark { 0xf4f7fb } else { 0x1b2028 };
        let hover = prompt.hit(pointer);
        self.panel(prompt.area, px(19), screen, o);
        self.label(prompt.label, prompt.text, px(15), ink);
        let b = prompt.apply;
        let tone = if hover == Some(InkAction::Convert) {
            mix(o.accent, 0xffffff, 45)
        } else {
            o.accent
        };
        if o.glass {
            self.lens(b, b.height / 2, screen, o.dark, Finish::Accent(tone))
        } else {
            self.rounded(b, b.height / 2, tone, 256)
        }
        self.label(
            b,
            format!("F2  {}", tr(&o.lang, "转为文字")),
            px(13),
            contrast(tone),
        );
        for (button, action, icon) in [
            (prompt.next, InkAction::Next, Icon::ArrowRight),
            (Some(prompt.close), InkAction::Dismiss, Icon::X),
        ] {
            let Some(rect) = button else { continue };
            if hover == Some(action) {
                self.rounded(rect, rect.height / 2, ink, 31)
            }
            self.icon(icon, rect.center(), px(16), ink, ink);
        }
    }
}
