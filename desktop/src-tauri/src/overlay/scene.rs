//! Input arbitration for one frozen desktop. Transient UI modes get the
//! first chance to consume a key. Only a completion request may export.
mod agent;
mod caption;
mod commands;
mod handles;
mod history;
mod ink;
mod motion;
mod playback;
mod pointer;
mod processing;
mod reading;
mod ring;
#[cfg(test)]
mod tests;
mod translation;
mod view;
use super::{
    assist::Assist,
    board::{Board, Draft, Follow, Param, Variant},
    geometry::Handle,
    input::{Input, Request, TypingHistory},
    layout::{Area, Point},
    screen::Screen,
    snap::Detector,
    toolbar::{tr, Button, Cmd, Panel, ToolsUi},
    Options,
};
use crate::{
    config::editor::ToolId,
    markup::{Doc, HistoryPoint, Mark, Tool},
};
use std::time::{Duration, Instant};
pub(super) use view::ToolbarState;
pub(super) const POLL: Duration = Duration::from_millis(40);
const NOTICE: Duration = Duration::from_millis(2600);
const TIP: Duration = Duration::from_millis(400);
const SNAP: Duration = Duration::from_millis(60);
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Next {
    #[default]
    Stay,
    Cancel,
    Done,
    CopyOnly,
    CopyProcessed,
    Save,
    Pin,
    Color,
    CopyNotes,
    CopyText,
    Play,
    LiveSave,
    Read(crate::plugins::Kind),
    Scroll,
}

#[derive(Clone, Copy, Debug)]
enum Grip {
    Move,
    Note,
    A,
    B,
    Vertex(usize),
    Resize(Handle),
    TextFrame(Handle),
}

#[derive(Default, Debug, Clone, Copy)]
enum Drag {
    #[default]
    Idle,
    ReadText {
        start: Point,
    },
    Crop {
        at: Point,
        target: Option<Area>,
    },
    Move {
        at: Point,
        original: Area,
    },
    Resize {
        at: Point,
        original: Area,
        handle: Handle,
    },
    Button {
        cmd: Cmd,
        since: Instant,
        group: bool,
    },
    Flyout,
    Dictate,
    Bar {
        offset: Point,
    },
    Stroke {
        start: Point,
        last: Point,
        since: Instant,
        held: bool,
    },
    Vertex {
        start: Point,
        first: bool,
    },
    Transform {
        at: Point,
        grip: Grip,
    },
    TextSelection {
        start: usize,
    },
    TextSize {
        at: Point,
        original: Area,
        handle: Handle,
    },
    Double {
        full: bool,
    },
}

#[derive(Clone, Copy, Default, Debug)]
struct Modifiers {
    shift: bool,
    ctrl: bool,
    alt: bool,
}

struct UndoneText {
    position: HistoryPoint,
    draft: Draft,
    history: TypingHistory,
}

pub struct Scene<'a> {
    owner: HWND,
    pub options: &'a Options,
    desktop: Area,
    pub board: Board,
    pub input: Option<Input>,
    undone_text: Option<UndoneText>,
    assist: Assist,
    compact_fade: Option<(u64, Instant)>,
    ink: ink::Ink,
    ui: ToolsUi,
    review: Option<Mark>,
    processing: Option<processing::Preview>,
    reading: Option<reading::TextLayer>,
    playback: Option<playback::Player>,
    pub working: Option<&'static str>,
    panels: Vec<Panel>,
    layout_id: u64,
    drag: Drag,
    ring: Option<ring::Ring>,
    pub(super) picker: Option<super::picker::Picker>,
    pointer: Point,
    last_motion: u32,
    ink_start: Option<u32>,
    click_origin: Option<Point>,
    screen: Screen,
    monitor: Screen,
    buttons: Modifiers,
    detector: Detector,
    ignore_alt: bool,
    start_hits: Vec<Area>,
    candidates: Vec<Area>,
    snap_index: usize,
    snap_time: Instant,
    preview: Option<Area>,
    start: Instant,
    hover: Option<Cmd>,
    hover_at: Instant,
    hint_until: Option<Instant>,
    tip: bool,
    caret: bool,
    notice: Option<(String, Instant)>,
    pub dirty: bool,
    pending: Option<(u16, Next)>,
}

impl<'a> Scene<'a> {
    pub fn new(
        owner: HWND,
        desktop: Area,
        pointer: Point,
        options: &'a Options,
        doc: Doc,
        pin: bool,
    ) -> Self {
        let cursor = Screen::at(desktop, pointer);
        let screen = Screen::at(
            desktop,
            doc.crop().map_or(pointer, |r| Area::from(r).center()),
        );
        let now = Instant::now();
        let mut scene = Self {
            owner,
            options,
            desktop,
            pointer,
            last_motion: 0,
            ink_start: None,
            click_origin: None,
            screen,
            monitor: cursor,
            board: Board::new(doc, &options.editor, options.accent),
            input: None,
            undone_text: None,
            assist: Assist::new(options.editor.include_audio),
            compact_fade: None,
            ink: ink::Ink::default(),
            ui: ToolsUi {
                text_actions: [
                    crate::plugins::Kind::Translate,
                    crate::plugins::Kind::Selection,
                ]
                .into_iter()
                .filter(|&k| crate::plugins::accepts_text(k))
                .collect(),
                selection_name: crate::plugins::selection_name(&options.lang),
                plugins: [
                    crate::plugins::Kind::Ocr,
                    crate::plugins::Kind::Qr,
                    crate::plugins::Kind::Table,
                    crate::plugins::Kind::Translate,
                    crate::plugins::Kind::Redact,
                    crate::plugins::Kind::Palette,
                    crate::plugins::Kind::Selection,
                    crate::plugins::Kind::Scroll,
                    crate::plugins::Kind::Compact,
                ]
                .into_iter()
                .filter(|&kind| {
                    if kind == crate::plugins::Kind::Compact {
                        return crate::compact::installed();
                    }
                    if kind == crate::plugins::Kind::Scroll {
                        return !pin;
                    }
                    crate::plugins::available(kind)
                })
                .collect(),
                pin,
                ..Default::default()
            },
            review: None,
            processing: None,
            reading: None,
            playback: None,
            working: None,
            panels: vec![],
            layout_id: 0,
            drag: Drag::Idle,
            ring: None,
            picker: None,
            buttons: Modifiers::default(),
            detector: Detector::new(
                desktop,
                if pin {
                    crate::config::editor::Snap::Off
                } else {
                    options.editor.snap
                },
            ),
            ignore_alt: down(VK_MENU),
            start_hits: vec![],
            candidates: vec![],
            snap_time: now,
            snap_index: 0,
            preview: None,
            start: now,
            hover: None,
            hover_at: now,
            hint_until: None,
            tip: false,
            caret: false,
            notice: None,
            dirty: true,
            pending: None,
        };
        if options.editor.auto_snap {
            scene.snap();
        }
        scene.reflow();
        scene
    }

    fn elapsed(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    pub fn bounds(&self) -> Area {
        Area::new(0, 0, self.desktop.width, self.desktop.height)
    }
    pub fn desktop(&self) -> Area {
        self.desktop
    }
    pub fn problem(&mut self, e: String) {
        self.notice = Some((e, Instant::now()));
        self.dirty = true;
    }
    pub fn current_crop(&self) -> Option<Area> {
        self.preview
            .or_else(|| self.board.crop())
            .or_else(|| self.snap_target())
    }
    fn snap_target(&self) -> Option<Area> {
        self.candidates
            .get(self.snap_index)
            .copied()
            .filter(|_| self.snapping() && self.board.crop().is_none())
    }
    pub fn translation_pair(&self) -> Option<crate::plugins::LanguagePair> {
        self.ui.pair
    }
    pub fn sample_point(&self) -> Point {
        self.pointer
    }
    pub fn picks_ink(&self) -> bool {
        self.ui.pick == Some(Cmd::PickInk)
    }
    fn at_button(&self, p: Point) -> Option<&Button> {
        if self.ui.hidden || self.ui.pick.is_some() {
            return None;
        }
        self.panels
            .iter()
            .rev()
            .find(|a| a.rect.contains(p))
            .and_then(|panel| panel.hit(p))
    }
    fn over_panel(&self, p: Point) -> bool {
        !self.ui.hidden && self.panels.iter().any(|panel| panel.rect.contains(p))
    }
    fn reflow(&mut self) {
        self.ui.reviewing = self.review.is_some();
        self.ui.processing = self.processing.as_ref().map(processing::Preview::action);
        self.ui.has_processed_image = self.processed_image().is_some();
        self.ui.recognized &= self.ui.reviewing;
        self.ui.has_selection = self.selected_text().is_some();
        self.ui.copy_text = self.ui.recognized || self.ui.has_selection;
        self.ui.text_size = self.input.as_ref().map(|i| i.layout.font);
        self.ui.agent = self.assist.agent.clone();
        self.ui.recording = self.assist.recording();
        self.ui.busy = self.assist.busy();
        self.panels = self.ui.layout(&self.board, self.options, self.screen);
        static LAYOUTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.layout_id = LAYOUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.align_note();
        self.history_buttons();
        self.hover = self.at_button(self.pointer).map(|b| b.cmd);
        self.hover_at = Instant::now();
        self.tip = false;
        self.hint_until = self
            .options
            .editor
            .hints
            .then(|| Instant::now() + Duration::from_millis(3400));
        self.dirty = true;
    }

    pub fn set_destination(&mut self, destination: Option<crate::paste::Destination>) {
        self.ui.destination = destination;
        self.ui.attach_replay = destination == Some(crate::paste::Destination::Assistant)
            && self.options.editor.agent_replay;
        self.reflow();
    }

    pub fn notify(&mut self, msg: &'static str) {
        self.notice = Some((tr(&self.options.lang, msg).into(), Instant::now()));
        self.dirty = true;
    }

    fn commit_selection(&mut self, area: Area) {
        let first = self.board.crop().is_none();
        self.board.doc.set_crop(Some(area.into()));
        if first {
            if let Some(c) = self.options.editor.start_tool {
                let variant = c
                    .variant
                    .unwrap_or_else(|| self.board.tools.variant(c.tool));
                self.board.choose(c.tool, variant);
            }
        }
    }

    fn select_tool(&mut self, id: ToolId, variant: Variant) {
        if self.board.polyline() {
            self.board.end_polyline();
        }
        self.board.choose(id, variant);
        self.ui.pick = None;
        self.ui.menu = None;
        self.notice = None;
        self.reflow();
    }

    fn show_input(&mut self) -> Result<(), String> {
        let text = self.board.text().ok_or("未选中文字。")?;
        self.input = Some(Input::create(self.owner, text)?);
        self.undone_text = None;
        self.assist.check();
        self.reflow();
        Ok(())
    }

    fn complete_text(&mut self) -> bool {
        let Some(input) = self.input.as_mut() else {
            return true;
        };
        input.sync(&mut self.board, false);
        if !self.board.commit_text() {
            if self.board.text().is_some_and(|t| t.text_box.is_none()) {
                self.notify("请换行或调小字号");
            } else {
                self.notify("请扩大文本框或缩短内容");
            }
            return false;
        }
        self.input = None;
        self.assist.cancel();
        self.notice = None;
        self.reflow();
        true
    }

    /// An overfull text box is still an editable draft. First Esc leaves
    /// typing and keeps the resize handles. A second Esc dismisses the box
    /// with its undo history intact for Ctrl+Y.
    fn end_typing(&mut self) {
        if self.input.as_ref().is_some_and(Input::adjusting) {
            self.suspend_text();
            self.notify("文字已暂存，Ctrl+Y 恢复编辑");
            self.reflow();
        } else if !self.complete_text() {
            if let Some(input) = &self.input {
                input.adjust_frame();
            }
        }
    }

    pub unsafe fn dispatch_input(&mut self, msg: &MSG) {
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let key = msg.wParam as u16;
        if msg.message == WM_KEYDOWN
            && self.ui.menu.is_some()
            && matches!(key, VK_UP | VK_DOWN | VK_RETURN)
            && !input.composing()
        {
            if msg.lParam & (1 << 30) == 0 {
                if let Err(e) = self.menu_key(key) {
                    self.problem(e);
                }
            }
            return;
        }
        if msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_ESCAPE && !input.composing() {
            if msg.lParam & (1 << 30) != 0 {
                return;
            }
            if self.ui.pick.is_some() || self.ui.menu.is_some() || self.assist.working() {
                self.escape();
                return;
            }
        }
        if self.assist.recording() && msg.message == WM_KEYDOWN {
            if msg.wParam as u16 == VK_ESCAPE {
                self.assist.cancel()
            } else {
                self.assist.stop()
            }
            self.reflow();
            return;
        }
        let old = self.board.revision;
        match input.dispatch(msg, &mut self.board) {
            Request::Finish => {
                self.end_typing();
                return;
            }
            req @ (Request::Undo | Request::Redo) => {
                let cmd = if matches!(req, Request::Redo) {
                    Cmd::Redo
                } else {
                    Cmd::Undo
                };
                if let Err(e) = self.command(cmd) {
                    self.problem(e)
                }
                return;
            }
            Request::Stay => {}
        }
        if self.board.revision != old {
            self.assist.cancel();
            self.notice = None;
            self.reflow();
        } else if matches!(
            msg.message,
            WM_KEYDOWN | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION
        ) {
            self.dirty = true;
        }
    }

    fn finish_stroke(&mut self, held: bool) -> Result<(), String> {
        let tool = self.board.tools.id;
        let follow = self.board.finish_stroke(self.elapsed());
        if tool == ToolId::Pen
            && follow == Follow::Done
            && !held
            && !self.buttons.shift
            && self.options.editor.handwriting != crate::config::editor::Handwriting::Off
        {
            self.ink.finish(&self.board.doc, self.screen);
        } else {
            self.ink.reset();
        }
        if follow != Follow::Done {
            self.show_input()?;
            if follow == Follow::Voice {
                if tool == ToolId::Count {
                    if held {
                        self.assist.stop()
                    } else {
                        self.notify("此处按住说话，松开转写")
                    }
                } else if let Err(message) = self.assist.start(&self.options.editor.voice, "") {
                    self.notify(message);
                }
            }
        }
        self.reflow();
        Ok(())
    }

    fn update_alt(&mut self) {
        let alt = down(VK_MENU);
        if !alt {
            self.ignore_alt = false
        }
        self.buttons.alt = alt && !self.ignore_alt;
    }

    fn modifiers(&mut self) {
        self.update_alt();
        self.buttons.ctrl = down(VK_CONTROL);
        self.buttons.shift = down(VK_SHIFT);
    }

    // Mouse messages carry Ctrl and Shift as they were at the event. Reading
    // the live keyboard here loses quick releases while the frame is painting.
    pub fn pointer_keys(&mut self, flags: usize) {
        use windows_sys::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
        self.buttons.shift = flags as u32 & MK_SHIFT != 0;
        self.buttons.ctrl = flags as u32 & MK_CONTROL != 0;
    }

    fn snapping(&self) -> bool {
        if self.options.editor.snap == crate::config::editor::Snap::Off || self.ui.pin {
            return false;
        }
        if self.options.editor.auto_snap && self.board.crop().is_none() {
            return !self.buttons.alt && matches!(self.drag, Drag::Idle);
        }
        self.buttons.alt
    }

    fn snap(&mut self) {
        if self.snapping()
            && self.input.is_none()
            && self.ui.pick.is_none()
            && (self.board.crop().is_none()
                || matches!(self.drag, Drag::Crop { .. } | Drag::Resize { .. }))
        {
            let candidates = self.detector.candidates(self.pointer);
            if candidates != self.candidates {
                self.candidates = candidates;
                self.snap_index = 0;
                self.dirty = true;
            }
        } else if !self.candidates.is_empty() {
            self.candidates.clear();
            self.snap_index = 0;
            self.dirty = true;
        }
        self.snap_time = Instant::now();
    }

    pub fn remember_caret(&mut self) {
        self.caret = self.input.as_ref().is_some_and(Input::caret_on);
    }

    pub fn next_wake(&self, now: Instant) -> Option<Instant> {
        if let Some(at) = self.next_playback() {
            return Some(at);
        }
        [
            self.hint_until,
            self.notice.as_ref().map(|(_, at)| *at + NOTICE),
            (self.hover.is_some() && self.options.editor.tips && !self.tip)
                .then_some(self.hover_at + TIP),
            (self.snapping()
                && self.detector.refining()
                && self.input.is_none()
                && self.ui.pick.is_none()
                && (self.board.crop().is_none()
                    || matches!(self.drag, Drag::Crop { .. } | Drag::Resize { .. })))
            .then_some(self.snap_time + SNAP),
            self.hold_deadline(),
            self.next_ink(now),
            (self.options.editor.motion && self.picker.as_ref().is_some_and(|p| p.animating()))
                .then_some(now + Duration::from_millis(15)),
            self.input.as_ref().and_then(|i| i.next_blink(now)),
            (self.assist.checking() || self.assist.busy()).then_some(now + POLL),
            (self.assist.recording() || self.compact_fade.is_some())
                .then_some(now + Duration::from_millis(33)),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn tick(&mut self) {
        if let Some(picker) = &mut self.picker {
            self.dirty |= picker.tick();
        }
        if self.playback.is_some() {
            self.tick_playback();
            return;
        }
        let old = self.buttons.alt;
        self.modifiers();
        if old != self.buttons.alt
            || (self.snapping() && self.detector.refining() && self.snap_time.elapsed() >= SNAP)
        {
            self.snap();
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= NOTICE)
        {
            self.notice = None;
            self.dirty = true;
        }
        if self.hover.is_some()
            && self.options.editor.tips
            && !self.tip
            && self.hover_at.elapsed() >= TIP
        {
            self.tip = true;
            self.dirty = true;
        }
        if self
            .hint_until
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.hint_until = None;
            self.dirty = true;
        }
        self.hold();
        self.poll_ink();
        if self.assist.ready_changed() {
            self.reflow()
        }
        if self.assist.recording() {
            self.assist.sample_level();
            self.dirty = true;
            // A lost mouse-up or disconnected device must not run indefinitely.
            if self.assist.seconds() >= 180 {
                self.assist.stop();
                self.reflow();
            }
        }
        if self.compact_fade.is_some() {
            // Repaint the final frame without the highlight, even after an interruption.
            if self.input.is_none() || self.compact_alpha(Instant::now()) == 0 {
                self.compact_fade = None;
            }
            self.dirty = true;
        }
        if let Some(input) = self.input.as_mut() {
            let on = input.caret_on();
            if on != self.caret {
                self.caret = on;
                self.dirty = true
            }
            self.poll_agent();
        }
    }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
