//! Generates both hit targets and paint data. No duplicated button coordinates.
mod items;
pub(super) use items::symbol;
#[cfg(test)]
mod tests;
use super::{
    board::{Board, Param, Variant},
    layout::{Area, Point},
    screen::Screen,
    Options,
};
use crate::config::editor::ToolId;
use std::{collections::HashMap, sync::LazyLock};
include!(concat!(env!("OUT_DIR"), "/icons.rs"));

static STRINGS: LazyLock<HashMap<&'static str, [&'static str; 5]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../dist/labels.json")).expect("原生界面文字列表无效")
});
pub fn tr(lang: &str, zh: &'static str) -> &'static str {
    let i = match lang {
        "zh" => return zh,
        "fr" => 1,
        "ja" => 2,
        "es" => 3,
        "ko" => 4,
        _ => 0,
    };
    STRINGS.get(zh).map_or(zh, |values| values[i])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Grip,
    Play,
    LiveSave,
    ToggleReplay,
    Extras,
    Language(bool),
    SetLanguage(bool, &'static str),
    SwapLanguages,
    TranslateNow,
    ProcessText(crate::plugins::Kind),
    Recognize(crate::plugins::Kind),
    Scroll,
    Choose(ToolId),
    Variant(ToolId, Variant),
    Set(Param),
    Palette,
    Font,
    Undo,
    Redo,
    Pin,
    Save,
    Cancel,
    Done,
    Delete,
    Clear,
    Edit,
    PickInk,
    PickCopy,
    Speak,
    Caption,
    ImportAudio,
    Review,
    CopyNotes,
    EndCaption,
    Agent(crate::compact::Task),
    Stop,
    CancelJob,
    ApplyResult,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Icon(Icon),
    Dot(i32),
    Color(u32),
    Rainbow,
    Number(i32),
    Compact,
    Language(&'static str),
    Swap,
    CopyText,
    Done,
    Option(Icon, &'static str),
    Speaking,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub rect: Area,
    pub cmd: Cmd,
    pub face: Face,
    pub name: &'static str,
    pub caption: Option<String>,
    pub enabled: bool,
    pub selected: bool,
    pub group: bool,
    pub line: bool,
}

#[derive(Debug)]
pub struct Panel {
    pub rect: Area,
    pub items: Vec<Button>,
}

#[derive(Default)]
pub struct ToolsUi {
    pub menu: Option<Cmd>,
    pub text_size: Option<i32>,
    pub agent: Option<crate::compact::Settings>,
    pub destination: Option<crate::paste::Destination>,
    pub attach_replay: bool,
    pub plugins: Vec<crate::plugins::Kind>,
    pub recognized: bool,
    pub selection_name: Option<String>,
    pub pair: Option<crate::plugins::LanguagePair>,
    pub processing: Option<&'static str>,
    pub copy_text: bool,
    pub has_processed_image: bool,
    pub text_actions: Vec<crate::plugins::Kind>,
    pub has_selection: bool,
    pub reviewing: bool,
    pub pick: Option<Cmd>,
    pub moved: Option<Point>,
    pub hidden: bool,
    pub pin: bool,
    pub recording: bool,
    pub busy: bool,
}

impl Panel {
    fn strip(items: Vec<Button>, screen: Screen, roomy: bool, secondary: bool) -> Self {
        let px = |v| screen.px(v);
        let margin = px(if roomy { 8 } else { 6 });
        let item_size = px(match (roomy, secondary) {
            (true, false) => 44,
            (true, true) => 36,
            (false, false) => 34,
            (false, true) => 28,
        });
        let gap = px(if secondary { 1 } else { 2 });
        let limit = screen.work.width - 2 * margin - px(16);
        let mut x = 0;
        let mut y = 0;
        let mut w = 0;
        let mut buttons = items;
        for item in &mut buttons {
            let width = match item.face {
                Face::Icon(Icon::GripVertical) => px(15),
                Face::CopyText => px(if roomy { 136 } else { 120 }),
                Face::Done => px(if roomy { 88 } else { 72 }),
                Face::Compact => px(83),
                Face::Language(_) => px(102),
                Face::Number(_) => px(38),
                Face::Color(_) | Face::Rainbow => px(if roomy { 30 } else { 26 }),
                Face::Dot(_) => px(if roomy { 31 } else { 26 }),
                _ => item_size,
            };
            let sep = if item.line { px(11) } else { 0 };
            if x > 0 && x + sep + width > limit {
                y += item_size + gap;
                x = 0;
            }
            if x == 0 {
                item.line = false
            } else {
                x += sep
            }
            item.rect = Area::new(x + margin, y + margin, width, item_size);
            x += width + gap;
            w = w.max(x - gap);
        }
        Self {
            items: buttons,
            rect: Area::new(0, 0, w + 2 * margin, y + item_size + 2 * margin),
        }
    }

    fn flyout(items: Vec<Button>, screen: Screen) -> Self {
        let pad = screen.px(5);
        let width = screen.px(202).min(screen.work.width - screen.px(14));
        let h = screen.px(34);
        let mut buttons = items;
        for (i, item) in buttons.iter_mut().enumerate() {
            item.rect = Area::new(pad, pad + i as i32 * h, width - 2 * pad, h);
        }
        let height = h * buttons.len() as i32 + 2 * pad;
        Self {
            items: buttons,
            rect: Area::new(0, 0, width, height),
        }
    }

    fn place(&mut self, x: i32, y: i32) {
        let offset = Point(x, y).minus(self.rect.pos());
        self.rect = self.rect.shift(offset.0, offset.1);
        for b in &mut self.items {
            b.rect = b.rect.shift(offset.0, offset.1)
        }
    }

    pub fn hit(&self, p: Point) -> Option<&Button> {
        self.items.iter().find(|b| b.rect.contains(p))
    }
}

impl Button {
    pub fn in_corner(&self, p: Point) -> bool {
        if !self.group {
            return false;
        }
        let extent = self.rect.height / 3;
        p.0 >= self.rect.right() - extent && p.1 >= self.rect.bottom() - extent
    }
    pub fn tooltip(&self, options: &Options) -> String {
        let lang = &options.lang;
        if let Some(name) = &self.caption {
            return name.clone();
        }
        let label = tr(lang, self.name);
        let key = match self.cmd {
            Cmd::Choose(id) if self.group => {
                return format!(
                    "{}   {}   ·   {}",
                    label,
                    options.editor.toolkeys[&id],
                    tr(lang, "长按或右键切换")
                )
            }
            Cmd::Choose(id) => return format!("{}   {}", label, options.editor.toolkeys[&id]),
            Cmd::Undo => "Ctrl+Z",
            Cmd::Redo => "Ctrl+Y",
            Cmd::Save => "Ctrl+S",
            Cmd::Cancel => "Esc",
            Cmd::Done => "Enter",
            Cmd::Delete => "Del",
            Cmd::Speak => return format!("{}   ·   {}", label, tr(lang, "右键打字或导入音频")),
            Cmd::Play => return format!("{}   ·   {}", label, tr(lang, "右键保存实况")),
            Cmd::PickCopy => "C",
            Cmd::Grip => "Space",
            Cmd::Set(Param::Color(c)) => return format!("#{c:06X}"),
            Cmd::Set(Param::Width(n)) => return format!("{n} px"),
            _ => return label.into(),
        };
        format!("{label}   {key}")
    }
}

impl ToolsUi {
    pub fn layout(&self, board: &Board, options: &Options, screen: Screen) -> Vec<Panel> {
        let safe = screen.work.inset(screen.px(7));
        let gap = screen.px(7);
        let roomy = options.roomy;
        if self.hidden || self.pick.is_some() {
            return vec![];
        }
        let mut main = Panel::strip(self.buttons(board, options), screen, roomy, false);
        let Some(rect) = board.crop() else {
            main.place(
                safe.center().0 - main.rect.width / 2,
                safe.bottom() - main.rect.height - screen.px(15),
            );
            return vec![main];
        };
        let secondary = self.properties(board);
        let mut sub = (!secondary.is_empty()).then(|| Panel::strip(secondary, screen, roomy, true));
        let w = main.rect.width;
        let h = main.rect.height;
        let extra = sub.as_ref().map_or(0, |p| gap + p.rect.height);
        let height = h + extra;
        let below = rect.bottom() + gap;
        let above = rect.y - gap;
        let (x, y, sub_above) = if let Some(pos) = self.moved {
            (pos.0, pos.1, pos.1 + h + extra > safe.bottom())
        } else if below + height <= safe.bottom() {
            (rect.right() - w, below, false)
        } else if above - height >= safe.y {
            (rect.right() - w, above - h, true)
        } else {
            // Near full-screen captures keep the controls reachable inside the image.
            (
                rect.right() - w - gap,
                rect.bottom().min(safe.bottom()) - gap - h,
                true,
            )
        };
        let min_y = safe.y + if sub_above { extra } else { 0 };
        let max_y = (safe.bottom() - h - if sub_above { 0 } else { extra }).max(min_y);
        let anchor = safe.fit(x, y.clamp(min_y, max_y), w, h);
        main.place(anchor.x, anchor.y);
        let mut panels = vec![main];
        if let Some(p) = &mut sub {
            let row = &panels[0];
            let mid = row
                .items
                .iter()
                .find(|i| i.selected && matches!(i.cmd, Cmd::Choose(_)))
                .map_or(row.rect.center().0, |i| i.rect.center().0);
            let y = if sub_above {
                anchor.y - gap - p.rect.height
            } else {
                anchor.bottom() + gap
            };
            let target = safe.fit(mid - p.rect.width / 2, y, p.rect.width, p.rect.height);
            p.place(target.x, target.y);
        }
        if let Some(p) = sub {
            panels.push(p)
        }
        if let Some(group) = self.menu {
            let menu = self.variants(board, group, options);
            if !menu.is_empty() {
                let mut pop = Panel::flyout(menu, screen);
                let left = panels[0]
                    .items
                    .iter()
                    .find(|i| i.cmd == group)
                    .map_or(anchor.x, |i| i.rect.x);
                let top = panels.iter().map(|p| p.rect.y).min().unwrap();
                let bottom = panels.iter().map(|p| p.rect.bottom()).max().unwrap();
                let py = if bottom + gap + pop.rect.height <= safe.bottom() {
                    bottom + gap
                } else {
                    top - gap - pop.rect.height
                };
                let loc = safe.fit(left, py, pop.rect.width, pop.rect.height);
                pop.place(loc.x, loc.y);
                panels.push(pop);
            }
        }
        panels
    }
}
