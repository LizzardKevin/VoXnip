use super::*;
use crate::markup::TextLayout;
use crate::overlay::paint::Palette;

#[derive(Clone, Copy)]
pub(in crate::overlay) struct ToolbarState {
    pub layout: u64,
    pub revision: u64,
    pub focus: Option<usize>,
    pub hover: Option<Cmd>,
    pub hint: bool,
}

impl Scene<'_> {
    // Track reflections only on pointer input. Quantising in physical pixels
    // avoids a new frame for each single-pixel movement on a high-DPI screen.
    pub(super) fn light_at(&self, p: Point) -> Option<Point> {
        if !self.options.glass
            || !self.options.editor.motion
            || !self.at_button(p).is_some_and(|b| b.enabled)
        {
            return None;
        }
        let step = self.screen.px(6).max(1);
        let snap = |x| x / step * step + step / 2;
        Some(Point(snap(p.0), snap(p.1)))
    }
    // Only the two buttons and the operation hint can change in this
    // state. A layout change, edit or transient surface requires a full
    // UI pass, even if several input messages were coalesced into one paint.
    pub(in crate::overlay) fn retained_toolbar(&self) -> Option<ToolbarState> {
        if !self.options.glass
            || self.board.crop().is_none()
            || self.board.draft.is_some()
            || !matches!(self.drag, Drag::Idle)
            || self.ui.hidden
            || self.ui.pick.is_some()
            || self.ui.menu.is_some()
            || self.assist.busy()
            || self.assist.recording()
            || self.tip
            || self.preview.is_some()
            || self.playback.is_some()
            || self.ring.is_some()
            || self.reading.is_some()
            || self.processing.is_some()
            || self.review.is_some()
            || self.picker.is_some()
            || self.input.is_some()
            || self.ink_prompt().is_some()
            || self.working.is_some()
            || self.notice.is_some()
            || self.panels.iter().any(|p| {
                p.rect.intersection(self.bounds()) != Some(p.rect)
                    || p.items
                        .iter()
                        .any(|b| b.rect.intersection(p.rect) != Some(b.rect))
            })
            || self
                .panels
                .windows(2)
                .any(|pair| pair[0].rect.inset(-5).intersection(pair[1].rect).is_some())
        {
            return None;
        }
        Some(ToolbarState {
            layout: self.layout_id,
            revision: self.board.revision,
            focus: self.board.focus,
            hover: self.hover,
            hint: self.operation_hint().is_some(),
        })
    }

    pub(in crate::overlay) fn repaint_toolbar(
        &self,
        canvas: &mut Palette<'_>,
        previous: Option<Cmd>,
    ) {
        canvas.previous_hover = Some(previous);
        canvas.light = self.light_at(self.pointer);
        canvas.tools(
            &self.panels,
            self.options,
            self.screen,
            self.hover,
            self.assist.level(),
        );
    }

    pub(super) fn draw_compact(&self, canvas: &mut Palette<'_>, layout: &TextLayout, now: Instant) {
        let alpha = self.compact_alpha(now);
        if alpha == 0 {
            return;
        }
        let bounds = Area::from(layout.bounds);
        for line in &layout.lines {
            let area = Area::new(line.x, line.y, line.width, line.height);
            if let Some(visible) = area.intersection(bounds) {
                canvas.rect(visible, self.options.accent, alpha);
            }
        }
    }

    pub(super) fn operation_hint(&self) -> Option<&'static str> {
        if self.hint_until.is_none()
            || self.ui.hidden
            || self.hover.is_some()
            || self.over_panel(self.pointer)
        {
            return None;
        }
        if self.reading.is_some() {
            return Some("拖动选择文字 · Ctrl+A 全选");
        }
        let snap = self.options.editor.snap != crate::config::editor::Snap::Off;
        match self.drag {
            Drag::Crop { .. } | Drag::Resize { .. } => Some(
                if snap
                    && !(self.options.editor.auto_snap && matches!(self.drag, Drag::Crop { .. }))
                {
                    "Shift 锁定比例 · Alt 吸附边缘"
                } else {
                    "Shift 锁定比例"
                },
            ),
            Drag::Idle if self.board.crop().is_none() && snap && self.options.editor.auto_snap => {
                Some("单击吸附 · 拖动自由框选 · Alt 暂停吸附")
            }
            Drag::Idle if self.board.crop().is_none() => {
                Some(match (snap, self.options.full_double) {
                    (true, true) => "拖动框选 · 按住 Alt 吸附窗口 · 双击全屏",
                    (false, true) => "拖动框选 · 双击全屏",
                    (true, false) => "拖动框选 · 按住 Alt 吸附窗口",
                    (false, false) => "拖动框选",
                })
            }
            Drag::Idle => match self.board.tools.id {
                ToolId::Move => Some("Ctrl+Z 撤销 · 按住空格隐藏工具栏"),
                ToolId::Text => Some("单击打字 · 拖出文本框自动排版"),
                id if !id.variants().is_empty() => Some("长按或右键切换"),
                ToolId::Blur => Some("按住一秒切换矩形马赛克"),
                _ => None,
            },
            _ => None,
        }
    }

    /// Samples are supplied from the composited crop or unshaded desktop.
    /// The painter can never feed a pixel of its own tools back into the export.
    pub fn draw(&self, canvas: &mut Palette<'_>, sample: impl Fn(Point) -> u32) {
        let selecting = matches!(
            self.drag,
            Drag::Crop { .. } | Drag::Resize { .. } | Drag::Move { .. }
        );
        let p = self.pointer;
        let screen = if selecting { self.monitor } else { self.screen };
        let px = |n| screen.px(n);
        let o = self.options;
        if self.playback.is_some() {
            self.draw_progress(canvas);
            return;
        }
        let editing = self.board.crop().is_some();
        let pick = self.ui.pick.is_some();
        let show_bars = !self.ui.hidden
            && !pick
            && !selecting
            && !matches!(
                self.drag,
                Drag::Stroke { .. } | Drag::Transform { .. } | Drag::TextSize { .. }
            );
        let bars = if show_bars {
            self.panels.as_slice()
        } else {
            &[]
        };
        let crop = self.current_crop();
        let fits = self
            .input
            .as_ref()
            .is_none_or(|input| self.board.layout_fits(&input.layout));
        if !pick {
            if let Some(area) = crop {
                if let Some(layer) = &self.reading {
                    layer.draw(canvas, o.accent);
                }
                self.draw_processed(canvas);
                let handles = editing
                    && self.processing.is_none()
                    && self.reading.is_none()
                    && !selecting
                    && !self.ui.pin
                    && self.input.is_none()
                    && !self.ui.hidden;
                canvas.crop(
                    area,
                    o,
                    screen,
                    handles,
                    bars,
                    (!self.ring_active()).then(|| self.desktop.pos()),
                );
            }
            let caption = self.board.editing_caption();
            let card = self
                .review
                .as_ref()
                .or_else(|| self.board.text().filter(|_| caption));
            if let Some(mark) = card.filter(|_| !self.assist.recording() && self.ui.menu.is_none())
            {
                let title = tr(
                    &o.lang,
                    if self.processing.is_some() {
                        "选区翻译"
                    } else if self.ui.recognized {
                        "识别结果"
                    } else if self.board.draft.as_ref().is_some_and(|d| d.brief) {
                        "编辑草稿"
                    } else if self.review.is_some() {
                        "图文预览"
                    } else {
                        "整图说明"
                    },
                );
                let sub = if caption && o.editor.hints {
                    tr(&o.lang, "回车换行 · Esc 结束编辑")
                } else if self.ui.destination == Some(crate::paste::Destination::Assistant)
                    && o.editor.agent_text
                {
                    "AI"
                } else {
                    ""
                };
                let header = if sub.is_empty() {
                    title.to_owned()
                } else {
                    format!("{title}    ·    {sub}")
                };
                canvas.note_card(&self.board.doc, mark, screen, o, &header);
            }
            if let Some(input) = self.input.as_ref().filter(|_| {
                !self.assist.recording() && (!caption || self.ui.menu.is_none() && fits)
            }) {
                let rect = Area::from(input.layout.bounds);
                if !caption {
                    canvas.edit_frame(rect.inset(-2), if fits { o.accent } else { 0xff8063 });
                }
                if input.resizable(&self.board) {
                    for (_, pt) in Handle::points(rect) {
                        canvas.dot(pt, px(8), o.accent);
                        canvas.dot(pt, px(4), 0xf8f9fa);
                    }
                }
                let (a, b) = input.selection();
                if a == b {
                    self.draw_compact(canvas, &input.layout, Instant::now());
                }
                if a != b && !input.adjusting() {
                    for r in input.layout.selection(a.min(b), a.max(b)) {
                        canvas.rect(r.into(), o.accent, 97);
                    }
                } else if input.caret_on() {
                    let caret: Point = input.layout.caret(b).into();
                    let h = input
                        .layout
                        .lines
                        .iter()
                        .find(|line| line.y == caret.1)
                        .map_or(input.layout.line_height, |l| l.height);
                    let caret = Area::new(caret.0, caret.1, px(2), h.max(6));
                    canvas.rect(caret.inset(-1), 0x11151c, 162);
                    canvas.rect(caret, 0xffffff, 256);
                }
            } else if matches!(self.drag, Drag::Stroke { .. })
                && self.board.tools.id == ToolId::Text
            {
                if let Some(mark) = self.board.showing() {
                    if let Some(r) = self.bounds().drag(mark.a.into(), mark.b.into()) {
                        canvas.edit_frame(r, o.accent);
                    }
                }
            } else if !self.ui.hidden {
                if let Some(mark) = self
                    .board
                    .showing()
                    .filter(|_| {
                        self.board.polyline() || matches!(self.drag, Drag::Transform { .. })
                    })
                    .or_else(|| self.board.selected())
                {
                    canvas.selected(mark, screen, o.accent);
                }
            }
        }

        if pick || (o.editor.magnifier && (!editing || selecting) && !self.over_panel(p)) {
            canvas.magnifier(
                p,
                self.monitor,
                sample(p),
                &sample,
                self.ui.pick != Some(Cmd::PickInk),
            );
        }
        canvas.light = self.light_at(p);
        canvas.tools(bars, o, screen, self.hover, self.assist.level());
        if let Some(picker) = &self.picker {
            picker.draw(canvas, o);
            return;
        }
        if self.draw_ring(canvas) {
            return;
        }
        if let Some(prompt) = self.ink_prompt() {
            canvas.ink_prompt(&prompt, screen, o, p);
            return;
        }
        let language = &o.lang;
        if self.assist.recording() {
            let holding = matches!(self.drag, Drag::Stroke { .. } | Drag::Dictate);
            let anchor = if matches!(self.drag, Drag::Stroke { .. }) {
                self.board.showing().map(|m| Area::from(m.body_bounds()))
            } else {
                self.board
                    .text()
                    .map(|m| Area::new(m.a.x - px(12), m.a.y, 0, px(40)))
            };
            if let Some(anchor) = anchor {
                canvas.recording(anchor, bars, screen, o, &self.assist, holding);
            }
            return;
        }
        let msg = if let Some(label) = self.working {
            Some(tr(language, label).to_owned())
        } else if self.assist.busy() {
            Some(tr(language, self.assist.message()).into())
        } else if let Some((message, _)) = &self.notice {
            Some(message.clone())
        } else if let Some(processing::Preview::Masks(_)) = &self.processing {
            Some(tr(language, "单击切换遮挡区域，确认前请检查遗漏").into())
        } else if self.board.editing_caption() || self.review.is_some() || self.ui.menu.is_some() {
            None
        } else if let Some(mark) = self.board.text() {
            if !fits {
                Some(
                    tr(
                        language,
                        if mark.text_box.is_some() {
                            "请扩大文本框或缩短内容"
                        } else {
                            "请换行或调小字号"
                        },
                    )
                    .into(),
                )
            } else if mark.text.is_empty() && o.editor.hints {
                Some(tr(language, "回车换行 · Esc 结束编辑").into())
            } else {
                None
            }
        } else if self.board.polyline() && o.editor.hints {
            Some(tr(language, "双击或回车完成折线，退格删除折点").into())
        } else if pick {
            Some(
                tr(
                    language,
                    if self.ui.pick == Some(Cmd::PickCopy) {
                        "取色后单击复制"
                    } else {
                        "取色"
                    },
                )
                .into(),
            )
        } else {
            self.operation_hint()
                .map(|text| tr(language, text).to_owned())
        };
        if self.working.is_none() && self.tip && show_bars && self.ui.menu.is_none() {
            if let Some(b) = self
                .at_button(p)
                .filter(|b| !b.name.is_empty() && b.enabled)
            {
                let above = bars.len() < 2 || bars[0].rect.y < bars[1].rect.y;
                canvas.toast(b.rect, &b.tooltip(o), screen, above);
                return;
            }
        }
        if let Some(text) = msg {
            let at = if let Some(p) = bars.iter().min_by_key(|p| p.rect.y) {
                p.rect
            } else {
                Area::new(
                    screen.work.center().0 - 1,
                    screen.work.bottom() - px(40),
                    2,
                    px(30),
                )
            };
            let above = !editing || crop.is_none_or(|r| at.y <= r.bottom()) || selecting;
            let at = if !above {
                bars.iter()
                    .max_by_key(|p| p.rect.bottom())
                    .map_or(at, |p| p.rect)
            } else {
                at
            };
            canvas.toast(at, &text, screen, above);
        }
    }
}
