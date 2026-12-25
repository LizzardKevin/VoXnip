use super::*;
use crate::compact::Task;
use crate::markup::{Arrow, Tool};
use crate::plugins::Kind;

fn item(cmd: Cmd, face: Face, name: &'static str) -> Button {
    Button {
        cmd,
        face,
        name,
        caption: None,
        rect: Area::new(0, 0, 0, 0),
        enabled: true,
        group: false,
        selected: false,
        line: false,
    }
}
fn icon(cmd: Cmd, glyph: Icon, name: &'static str) -> Button {
    item(cmd, Face::Icon(glyph), name)
}
impl Button {
    fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    fn line(mut self) -> Self {
        self.line = true;
        self
    }
}

pub(crate) fn symbol(id: ToolId, variant: Variant) -> (Icon, &'static str) {
    use ToolId::*;
    match (id, variant) {
        (Arrow, Variant::Polyline) => (Icon::Polyline, "折线箭头"),
        (Pen, Variant::Text) => (Icon::CircleText, "圈注 · 文字"),
        (Pen, Variant::Voice) => (Icon::CircleVoice, "圈注 · 语音"),
        (Count, Variant::Text) => (Icon::CountText, "序号 · 文字"),
        (Count, Variant::Voice) => (Icon::CountVoice, "序号 · 语音"),
        (Move, _) => (Icon::MousePointer2, "选择"),
        (Rect, _) => (Icon::Square, "矩形"),
        (Ellipse, _) => (Icon::Circle, "椭圆"),
        (Arrow, _) => (Icon::ArrowUpRight, "箭头"),
        (Pen, _) => (Icon::Pencil, "画笔"),
        (High, _) => (Icon::Highlighter, "荧光笔"),
        (Text, _) => (Icon::Type, "文字"),
        (Count, _) => (Icon::Circle1, "序号"),
        (Blur, _) => (Icon::Mask, "马赛克"),
        (Erase, _) => (Icon::Eraser, "橡皮擦"),
    }
}

fn language(code: &str) -> &'static str {
    match code {
        "zh" => "简体中文",
        "en" => "English",
        "ja" => "日本語",
        "ko" => "한국어",
        "fr" => "Français",
        "es" => "Español",
        _ => "自动识别",
    }
}

fn has_notes(board: &Board) -> bool {
    board.text().is_some_and(|m| !m.text.trim().is_empty()) || !board.doc.notes().is_empty()
}

impl ToolsUi {
    pub(super) fn buttons(&self, b: &Board, o: &Options) -> Vec<Button> {
        let cancel = icon(Cmd::Cancel, Icon::X, "取消");
        if b.crop().is_none() {
            return vec![
                icon(Cmd::PickCopy, Icon::Pipette, "复制色值"),
                cancel.line(),
            ];
        }
        let mut items = vec![icon(Cmd::Grip, Icon::GripVertical, "移动工具栏")];
        if let Some(pair) = self.pair {
            items.push(item(
                Cmd::Language(true),
                Face::Language(language(pair.source)),
                "原文语言",
            ));
            items.push(item(Cmd::SwapLanguages, Face::Swap, "交换语言"));
            items.push(item(
                Cmd::Language(false),
                Face::Language(language(pair.target)),
                "目标语言",
            ));
            if self.processing.is_none() {
                items.push(cancel.line());
                items.push(item(Cmd::TranslateNow, Face::CopyText, "翻译").selected(true));
                return items;
            }
        }
        if let Some(action) = self.processing {
            items.push(cancel.line());
            items.push(item(Cmd::ApplyResult, Face::CopyText, action));
            if self.has_processed_image {
                items.push(item(Cmd::Done, Face::Done, "复制"));
            } else if self.recognized {
                items.push(item(Cmd::Done, Face::CopyText, "复制译文"));
            }
            return items;
        }
        if !self.pin {
            let mut play = icon(Cmd::Play, Icon::Play, "标注回放").selected(self.attach_replay);
            play.group = true;
            items.push(play);
        }
        if self.plugins == [Kind::Scroll] {
            items.push(icon(Cmd::Scroll, Icon::GalleryVerticalEnd, "长截图"));
        } else if !self.plugins.is_empty() {
            let mut extras = icon(Cmd::Extras, Icon::Puzzle, "截图插件");
            extras.group = true;
            items.push(extras);
        }
        for id in o.editor.order {
            if o.editor.invisible.contains(&id) {
                continue;
            }
            let (face, name) = symbol(id, b.tools.variant(id));
            let mut button = icon(Cmd::Choose(id), face, name).selected(id == b.tools.id);
            button.group = !id.variants().is_empty();
            items.push(button)
        }
        if !self.pin {
            let mut mic = if self.recording {
                item(Cmd::Stop, Face::Speaking, "停止录音")
            } else {
                icon(Cmd::Speak, Icon::Mic, "整图语音")
                    .selected(b.editing_caption() || !b.doc.caption().is_empty())
            };
            mic.group = !self.recording;
            items.push(mic);
        }
        items.extend([
            icon(Cmd::Undo, Icon::Undo2, "撤销")
                .line()
                .enabled(b.can_undo()),
            icon(Cmd::Redo, Icon::Redo2, "重做").enabled(b.can_redo()),
        ]);
        if !self.pin {
            items.push(icon(Cmd::Pin, Icon::Pin, "贴图").line())
        }
        items.push(icon(Cmd::Save, Icon::Download, "保存"));
        items.push(cancel.line());
        if self.copy_text {
            if self.has_selection {
                for &kind in &self.text_actions {
                    let mut action = if kind == Kind::Translate {
                        icon(Cmd::ProcessText(kind), Icon::Languages, "翻译所选文字")
                    } else {
                        icon(Cmd::ProcessText(kind), Icon::Puzzle, "选区处理")
                    };
                    if kind == Kind::Selection {
                        action.caption = self.selection_name.clone();
                    }
                    items.push(action);
                }
            }
            items.push(item(Cmd::Done, Face::CopyText, "复制文本"));
            return items;
        }
        items.push(item(
            Cmd::Done,
            Face::Done,
            if self.pin {
                "确认"
            } else if self.attach_replay && b.doc.has_replay() {
                "实况"
            } else if self.destination == Some(crate::paste::Destination::Chat) {
                "粘贴"
            } else if self.destination == Some(crate::paste::Destination::Assistant)
                && o.editor.agent_text
                && has_notes(b)
            {
                "图文"
            } else {
                "复制"
            },
        ));
        items
    }

    pub(super) fn variants(&self, b: &Board, group: Cmd, o: &Options) -> Vec<Button> {
        if let (Cmd::Language(src), Some(pair)) = (group, self.pair) {
            let active = if src { pair.source } else { pair.target };
            return crate::plugins::LANGUAGES
                .iter()
                .copied()
                .filter(|&v| src || v != "auto")
                .map(|code| {
                    let text = language(code);
                    item(
                        Cmd::SetLanguage(src, code),
                        Face::Option(Icon::Languages, tr(&o.lang, text)),
                        text,
                    )
                    .selected(code == active)
                })
                .collect();
        }
        let Cmd::Choose(id) = group else {
            let text = has_notes(b);
            let mut entries = match group {
                Cmd::Speak => vec![
                    (Cmd::Speak, Icon::Mic, "整图语音", true),
                    (Cmd::Caption, Icon::SquarePen, "整图说明", true),
                    (Cmd::ImportAudio, Icon::FileAudio, "导入 WAV", true),
                    (Cmd::Review, Icon::ClipboardList, "图文预览", text),
                    (Cmd::CopyNotes, Icon::Copy, "复制说明", text),
                ],
                Cmd::Play => vec![
                    (Cmd::Play, Icon::Play, "标注回放", true),
                    (Cmd::LiveSave, Icon::Clapperboard, "保存实况截图", true),
                ],
                Cmd::Extras => self
                    .plugins
                    .iter()
                    .filter_map(|k| match k {
                        Kind::Ocr => {
                            Some((Cmd::Recognize(*k), Icon::ScanText, "图片文字识别", true))
                        }
                        Kind::Compact => {
                            Some((Cmd::Recognize(*k), Icon::Sparkles, "分析选区", true))
                        }
                        Kind::Qr => Some((Cmd::Recognize(*k), Icon::QrCode, "二维码识别", true)),
                        Kind::Translate => {
                            Some((Cmd::Recognize(*k), Icon::Languages, "选区翻译", true))
                        }
                        Kind::Table => Some((Cmd::Recognize(*k), Icon::Table2, "提取表格", true)),
                        Kind::Palette => {
                            Some((Cmd::Recognize(*k), Icon::Palette, "生成色卡", true))
                        }
                        Kind::Redact => Some((Cmd::Recognize(*k), Icon::Mask, "智能脱敏", true)),
                        Kind::Selection => {
                            Some((Cmd::Recognize(*k), Icon::Puzzle, "选区处理", true))
                        }
                        Kind::Scroll => {
                            Some((Cmd::Scroll, Icon::GalleryVerticalEnd, "长截图", true))
                        }
                        _ => None,
                    })
                    .collect(),
                _ => return vec![],
            };
            if group == Cmd::Play && self.destination == Some(crate::paste::Destination::Assistant)
            {
                entries.push((
                    Cmd::ToggleReplay,
                    Icon::Clapperboard,
                    if self.attach_replay {
                        "本次只贴图文"
                    } else {
                        "本次附回放"
                    },
                    true,
                ));
            }
            return entries
                .into_iter()
                .enumerate()
                .map(|(i, (cmd, icon, label, enabled))| {
                    let mut button = item(cmd, Face::Option(icon, tr(&o.lang, label)), label)
                        .enabled(enabled)
                        .selected(i == 0);
                    if cmd == Cmd::Recognize(Kind::Selection) {
                        button.caption.clone_from(&self.selection_name);
                    }
                    button
                })
                .collect();
        };
        id.variants()
            .iter()
            .map(|&v| {
                let (image, label) = symbol(id, v);
                item(
                    Cmd::Variant(id, v),
                    Face::Option(image, tr(&o.lang, label)),
                    label,
                )
                .selected(b.tools.variant(id) == v)
            })
            .collect()
    }

    fn agent_tools(&self, board: &Board, row: &mut Vec<Button>) {
        let (Some(agent), Some(mark)) = (&self.agent, board.text()) else {
            return;
        };
        let has_text = !mark.text.trim().is_empty();
        if agent.compact {
            row.push(
                item(Cmd::Agent(Task::Shorten), Face::Compact, "Compact")
                    .line()
                    .enabled(has_text),
            );
        }
        row.push(icon(Cmd::Agent(Task::Correct), Icon::SpellCheck, "纠错").enabled(has_text));
        row.push(icon(Cmd::Agent(Task::Translate), Icon::Languages, "翻译").enabled(has_text));
        if mark.fixed && !board.editing_caption() {
            row.push(icon(Cmd::Agent(Task::Fit), Icon::Scaling, "适配文本框").enabled(has_text));
        }
    }

    pub(super) fn properties(&self, b: &Board) -> Vec<Button> {
        let mut row = Vec::new();
        if self.processing.is_some() || self.pair.is_some() {
            return row;
        }
        if self.recording {
            row.push(item(Cmd::Stop, Face::Speaking, "停止录音"));
            row.push(icon(Cmd::CancelJob, Icon::X, "取消"));
            return row;
        }
        if self.recognized {
            return vec![
                icon(Cmd::CopyNotes, Icon::Copy, "复制结果"),
                icon(Cmd::EndCaption, Icon::Check, "完成").line(),
            ];
        }
        if b.editing_caption() || self.reviewing {
            if self.busy {
                return vec![icon(Cmd::CancelJob, Icon::X, "取消")];
            }
            if b.editing_caption() {
                if !b.draft.as_ref().is_some_and(|d| d.brief) {
                    row.push(icon(Cmd::ImportAudio, Icon::FileAudio, "导入 WAV"));
                }
                self.agent_tools(b, &mut row);
                row.push(icon(Cmd::Review, Icon::ClipboardList, "图文预览"));
            } else {
                if self.agent.is_some() {
                    row.push(icon(Cmd::Agent(Task::Draft), Icon::Sparkles, "整理草稿"));
                }
                row.push(icon(Cmd::Caption, Icon::SquarePen, "整图说明"));
            }
            row.push(icon(Cmd::CopyNotes, Icon::Copy, "复制说明"));
            row.push(icon(Cmd::EndCaption, Icon::Check, "完成").line());
            return row;
        }
        let Some(kind) = b.property_tool() else {
            if b.tools.id == ToolId::Erase {
                row.push(
                    icon(Cmd::Clear, Icon::Trash2, "清空标注").enabled(!b.doc.marks().is_empty()),
                )
            }
            return row;
        };
        let s = b.style();
        let prop = |param, glyph, label| {
            icon(Cmd::Set(param), glyph, label).selected(param.active(&s, kind))
        };
        if kind == Tool::Text || kind == Tool::Count {
            if kind == Tool::Text {
                row.push(icon(Cmd::Font, Icon::CaseSensitive, "字体"))
            }
            let size = self
                .text_size
                .or_else(|| {
                    b.selected()
                        .filter(|m| m.fixed)
                        .and_then(|m| m.text_layout())
                        .map(|l| l.font)
                })
                .unwrap_or(s.font);
            row.push(
                icon(
                    Cmd::Set(Param::Size((size - 2).max(4))),
                    Icon::Minus,
                    "缩小字号",
                )
                .enabled(size > 4),
            );
            row.push(item(Cmd::Size, Face::Number(size), "字号").enabled(false));
            row.push(
                icon(
                    Cmd::Set(Param::Size((size + 2).min(256))),
                    Icon::Plus,
                    "增加字号",
                )
                .enabled(size < 256),
            );
            if kind == Tool::Count {
                row.push(prop(Param::Letters, Icon::Type, "字母").line());
                row.push(prop(Param::Fill, Icon::Filled, "填充"));
            } else {
                row.push(prop(Param::Bold, Icon::Bold, "粗体").line());
                row.push(prop(Param::Stroke, Icon::TypeOutline, "文字描边"));
                row.push(prop(Param::Background, Icon::PaintBucket, "文字背景"));
            }
        } else {
            match kind {
                Tool::Arrow | Tool::Polyline => {
                    for (mode, glyph, name) in [
                        (Arrow::Solid, Icon::SolidArrow, "实心箭头"),
                        (Arrow::Open, Icon::ArrowRight, "线形箭头"),
                        (Arrow::Double, Icon::DoubleArrow, "双向箭头"),
                        (Arrow::Dash, Icon::DashedArrow, "虚线箭头"),
                        (Arrow::None, Icon::Line, "无箭头"),
                    ] {
                        row.push(prop(Param::Arrow(mode), glyph, name))
                    }
                }
                Tool::Rect | Tool::Ellipse => {
                    row.push(prop(
                        Param::Fill,
                        if s.fill { Icon::Filled } else { Icon::Hollow },
                        "填充",
                    ));
                    row.push(prop(Param::Dash, Icon::Dashes, "虚线"));
                    if kind == Tool::Rect {
                        row.push(prop(Param::Round, Icon::SquareRoundCorner, "圆角"))
                    }
                }
                Tool::Mosaic | Tool::Blur | Tool::Cover => {
                    row.push(prop(Param::Mask(Tool::Mosaic), Icon::Mask, "马赛克"));
                    row.push(prop(Param::Mask(Tool::Blur), Icon::Droplet, "模糊"));
                    row.push(prop(Param::Mask(Tool::Cover), Icon::Filled, "纯色遮盖"));
                }
                _ => {}
            }
            let widths = match kind {
                Tool::Mosaic | Tool::Blur | Tool::Cover => [6, 12, 16, 24],
                Tool::High => [12, 20, 26, 36],
                _ => [2, 5, 8, 12],
            };
            for (i, width) in widths.into_iter().enumerate() {
                let mut dot = item(
                    Cmd::Set(Param::Width(width)),
                    Face::Dot(4 + 3 * i as i32),
                    "线条粗细",
                )
                .selected(s.width == width);
                dot.line = i == 0;
                row.push(dot)
            }
        }
        if !matches!(kind, Tool::Mosaic | Tool::Blur) {
            for (i, c) in b.tools.palette.iter().copied().enumerate() {
                let mut color = item(Cmd::Set(Param::Color(c)), Face::Color(c), "调色盘")
                    .selected(s.color == c);
                color.line = i == 0;
                row.push(color);
            }
            row.push(item(Cmd::Palette, Face::Rainbow, "自定义颜色"));
            row.push(icon(Cmd::PickInk, Icon::Pipette, "取色"));
        }
        if self.busy {
            row.push(icon(Cmd::CancelJob, Icon::X, "取消").line())
        } else {
            self.agent_tools(b, &mut row);
        }
        if let Some(mark) = b.selected().filter(|_| b.text().is_none()) {
            if mark.tool == Tool::Text || mark.note.is_some() {
                row.push(icon(Cmd::Edit, Icon::SquarePen, "编辑").line());
            }
            row.push(icon(Cmd::Delete, Icon::Trash2, "删除标注").line());
        }
        row
    }
}
