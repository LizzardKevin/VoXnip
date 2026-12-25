//! One capture on its own Win32 message thread. Only the frozen frame can be exported.
mod assist;
mod board;
mod delivery;
mod geometry;
mod graphics;
mod input;
mod layout;
mod paint;
mod picker;
mod scene;
mod screen;
mod snap;
mod toolbar;

use graphics::Frame;
use layout::{Area, Point};
use std::{ptr::null_mut, sync::Mutex};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone)]
pub struct Options {
    pub history: Option<std::sync::Arc<crate::history::Archive>>,
    pub settings: std::sync::Weak<Mutex<crate::config::Config>>,
    pub full_double: bool,
    pub double_copy: bool,
    pub accent: u32,
    pub shade: u8,
    pub edge: i32,
    pub measure: bool,
    pub roomy: bool,
    pub dark: bool,
    pub glass: bool,
    pub editor: crate::config::editor::Editor,
    pub lang: String,
}

// Cover the interval between the capture request and window creation as well.
enum Active {
    Idle,
    Preparing,
    Visible(usize),
    Cancelled,
}

static ACTIVE: Mutex<Active> = Mutex::new(Active::Idle);

pub fn cancel() {
    let mut state = ACTIVE.lock().unwrap();
    if let Active::Visible(hwnd) = *state {
        unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) };
    }
    if !matches!(*state, Active::Idle) {
        *state = Active::Cancelled;
    }
}

struct Session {
    previous: HWND,
    window: HWND,
    dpi: DPI_AWARENESS_CONTEXT,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Unpublish before Windows can recycle the handle. A new capture must
        // wait until this overlay has left the desktop.
        crate::shortcuts::capture_active(0, 0);
        *ACTIVE.lock().unwrap() = Active::Cancelled;
        unsafe {
            if !self.window.is_null() {
                if GetCapture() == self.window {
                    ReleaseCapture();
                }
                // Respect a deliberate switch to another application.
                if GetForegroundWindow() == self.window && IsWindow(self.previous) != 0 {
                    SetForegroundWindow(self.previous);
                }
                DestroyWindow(self.window);
            }
            if !self.dpi.is_null() {
                SetThreadDpiAwarenessContext(self.dpi);
            }
        }
        *ACTIVE.lock().unwrap() = Active::Idle;
    }
}

use crate::{
    markup::{Doc, HistoryPoint},
    output, paste,
    pin::{self, Pin},
};
use scene::{Next, Scene};

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Synchronous calls can re-enter a window procedure. Keep all mutable
    // state in the owning thread's loop, not behind a raw window pointer.
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => 1,
        WM_CLOSE | WM_DISPLAYCHANGE => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_ACTIVATEAPP if wp == 0 => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn virtual_desktop() -> Area {
    unsafe {
        Area::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

pub(crate) fn sample_region(r: RECT) -> Option<Vec<u32>> {
    Frame::sample_region(Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

impl Session {
    unsafe fn start() -> Result<Option<Self>, String> {
        {
            let mut active = ACTIVE.lock().unwrap();
            if !matches!(*active, Active::Idle) {
                return Ok(None);
            }
            *active = Active::Preparing;
        }
        let s = Self {
            previous: GetForegroundWindow(),
            window: null_mut(),
            dpi: SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2),
        };
        if s.dpi.is_null() {
            return Err("无法读取屏幕的实际缩放比例。".into());
        }
        Ok(Some(s))
    }
    unsafe fn create(&mut self, r: Area) -> Result<(), String> {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null_mut()),
            lpszClassName: w!("VoXnip.Capture"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err("无法注册截图窗口。".into());
        }
        self.window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("VoXnip"),
            WS_POPUP,
            r.x,
            r.y,
            r.width,
            r.height,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        if self.window.is_null() {
            return Err("无法打开截图窗口。".into());
        }
        crate::system::canvas_keyboard(self.window);
        Ok(())
    }
    unsafe fn activate(&self) -> bool {
        let mut state = ACTIVE.lock().unwrap();
        if matches!(*state, Active::Cancelled) {
            return false;
        }
        *state = Active::Visible(self.window as usize);
        crate::shortcuts::capture_active(self.window as isize, self.previous as isize);
        true
    }
}

pub fn capture(options: Options) -> Result<(), String> {
    run(&options, None, false)
}

pub fn edit_pin(pin: &mut Pin, options: &Options, x: i32, y: i32) -> Result<(), String> {
    run(options, Some((pin, Point(x, y))), false)
}

// Like pin editing, the crop stays fixed and has no original paste target.
// Finishing creates a new capture, leaving the historical entry unchanged.
pub fn edit_history(pin: &mut Pin, options: &Options, x: i32, y: i32) -> Result<(), String> {
    run(options, Some((pin, Point(x, y))), true)
}

#[cfg(test)]
pub(crate) fn edit_test_arrow(doc: Doc) -> Doc {
    use crate::config::editor::{Editor, ToolId, Variant};
    let mut board = board::Board::new(doc, &Editor::default(), 0x37e2bc);
    if board.doc.marks().is_empty() {
        board.choose(ToolId::Arrow, Variant::Plain);
        board.begin(Point(7, 8), 30);
        board.drag(Point(62, 48), false);
        board.finish_stroke(70);
        assert_eq!(board.doc.marks().len(), 1);
        board.undo();
        assert!(board.doc.marks().is_empty());
        board.redo();
    } else {
        board.begin_edit(0);
        board.drag(Point(45, 54), false);
        board.commit();
    }
    board.doc
}

struct OutputState {
    before: u32,
    saved: Option<(HistoryPoint, Area)>,
}

impl OutputState {
    fn record<T>(
        &mut self,
        position: (HistoryPoint, Area),
        receipt: output::Receipt<T>,
    ) -> Result<Option<u32>, String> {
        // Retry only the clipboard if the file is already on disk.
        if receipt.delivered.is_some() {
            self.saved = Some(position);
        }
        if let Some(e) = receipt.copy_error {
            return Err(e);
        }
        // A manual save never grants ownership of a newer clipboard.
        if let Some(seq) = receipt.sequence {
            self.before = seq;
        }
        Ok(receipt.sequence)
    }
}

fn run(
    options: &Options,
    mut pinned: Option<(&mut Pin, Point)>,
    history_edit: bool,
) -> Result<(), String> {
    // Every HWND and bitmap stays on this thread until the session drops.
    unsafe {
        let Some(mut session) = Session::start()? else {
            return Ok(());
        };
        let mut state = OutputState {
            before: output::sequence(),
            saved: None,
        };
        let mut target = if options.editor.auto_paste && pinned.is_none() {
            paste::Target::remember()
        } else {
            None
        };
        let desktop = virtual_desktop();
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
        let mut frame = Frame::freeze(desktop, options)?;
        if desktop != virtual_desktop() {
            return Ok(());
        }
        let bounds = Area::new(0, 0, desktop.width, desktop.height);
        let mut doc = Doc::default();
        if let Some((pin, at)) = pinned.as_ref() {
            let base = &pin.original;
            if base.width > desktop.width || base.height > desktop.height {
                return Err("原图大于当前桌面，请在更大的显示器上继续标注。".into());
            }
            let r = bounds.fit(at.0 - desktop.x, at.1 - desktop.y, base.width, base.height);
            frame.place_pin(r, base);
            doc = pin.doc.clone();
            doc.translate(r.x, r.y);
            doc.fix_crop(r.into());
        }
        session.create(desktop)?;
        let hwnd = session.window;
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let cursor = bounds.clamp(Point(p.x - desktop.x, p.y - desktop.y));
        let mut scene = Scene::new(hwnd, desktop, cursor, options, doc, pinned.is_some());
        if let Some(t) = target.as_mut() {
            t.seal(|r| {
                frame
                    .crop(Area::new(
                        r.left - desktop.x,
                        r.top - desktop.y,
                        r.right - r.left,
                        r.bottom - r.top,
                    ))
                    .ok()
                    .map(|image| image.pixels)
            });
            scene.set_destination(t.destination());
        }
        if !session.activate() {
            return Ok(());
        }
        let mut cursor = graphics::cursor::CursorCache::default();
        cursor.show(&scene);
        frame.first_frame(hwnd, &scene)?;
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        let mut armed = None;
        scene.dirty = false;
        let mut msg = MSG::default();
        let mut pending: Option<delivery::Job> = None;
        let mut recorded = None;
        let keep = (pinned.is_none() || history_edit)
            && options.editor.history != crate::config::editor::History::Off;
        loop {
            let now = std::time::Instant::now();
            let deadline = if pending.is_some() {
                Some(now + scene::POLL)
            } else {
                scene.next_wake(now)
            };
            // Keep the earlier deadline through mouse/keyboard bursts. A
            // fresh relative timeout per message would starve long presses.
            match (armed, deadline) {
                (Some(_), None) => {
                    KillTimer(hwnd, 1);
                    armed = None;
                }
                (old, Some(at)) if old.is_none_or(|t| at < t) => {
                    let ms = at
                        .saturating_duration_since(now)
                        .as_millis()
                        .clamp(1, u32::MAX as u128);
                    if SetTimer(hwnd, 1, ms as u32, None) == 0 {
                        return Err("无法更新截图窗口。".into());
                    }
                    armed = Some(at);
                }
                _ => {}
            }
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err("截图窗口无法继续响应。".into()),
                0 => return Ok(()),
                _ => {}
            }
            if msg.hwnd == hwnd && msg.message == WM_TIMER && msg.wParam == 1 {
                KillTimer(hwnd, 1);
                armed = None;
            }
            if let Some(job) = &pending {
                let event = msg.message;
                if event == WM_CLOSE || matches!(*ACTIVE.lock().unwrap(), Active::Cancelled) {
                    return Ok(());
                }
                if event == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                    pending = None;
                    scene.working = None;
                    scene.dirty = true;
                    frame.invalidate(hwnd);
                    continue;
                }
                if event == WM_PAINT && msg.hwnd == hwnd {
                    frame.paint(hwnd, &scene)?;
                }
                if event != WM_TIMER || msg.hwnd != hwnd || msg.wParam != 1 {
                    continue;
                }
                let Some(reply) = job.poll() else { continue };
                pending = None;
                scene.working = None;
                match reply {
                    Err(err) if err == "imageSize" => scene.notify("图片过大，请缩小选区"),
                    Err(err) if err == "visionFailed" => {
                        scene.notify("分析失败，请在 Agent 设置中检查模型")
                    }
                    Err(err) if err == "unavailable" => scene.notify("请检查插件和系统语言包"),
                    Err(err) if err == "failed" => scene.notify("识别失败，请缩小选区后重试"),
                    Err(err) if err == "agentRequired" => {
                        scene.notify("请先安装并启用 Agent，在 Agent 设置中下载模型")
                    }
                    Err(err) if err == "readerFailed" => {
                        scene.notify("无法读取选区，请检查视觉模型或指定原文语言")
                    }
                    Err(err) if err == "invalidSelection" => scene.notify("请重新选择较短的文字"),
                    Err(err) if err == "translationSameLanguage" => {
                        scene.notify("原文与目标语言相同，请切换翻译方向")
                    }
                    Err(err) if err == "translationUnchanged" => {
                        scene.notify("未得到可核对的译文，请检查原文或更换语言")
                    }
                    Err(err) if err == "translationFailed" => {
                        scene.notify("翻译失败，请在 Agent 设置中测试模型")
                    }
                    Err(err) => {
                        scene.disable_replay();
                        scene.problem(err)
                    }
                    Ok(delivery::ResultView::Processed(result)) => {
                        // Inspect only the flattened crop, never the live screen or the UI.
                        let image =
                            if matches!(result, crate::plugins::image::Outcome::Translation { .. })
                            {
                                scene
                                    .board
                                    .crop()
                                    .and_then(|area| frame.final_image(&scene.board, area).ok())
                            } else {
                                None
                            };
                        scene.show_processed(result, image.as_ref().map(|rendered| &rendered.0));
                    }
                    Ok(delivery::ResultView::Text(text)) => scene.show_reading(text),
                    Ok(delivery::ResultView::Files(mut files)) if !files.agent => {
                        files.keep();
                        if keep && recorded != Some(scene.board.doc.history_point()) {
                            if let Some(area) = scene.board.crop() {
                                if let Ok(image) = frame.final_image(&scene.board, area) {
                                    remember_crop(
                                        options,
                                        &frame,
                                        area,
                                        &scene.board.doc,
                                        &image,
                                        None,
                                    );
                                    recorded = Some(scene.board.doc.history_point());
                                }
                            }
                        }
                        scene.notify("实况已保存");
                    }
                    Ok(delivery::ResultView::Files(mut files)) => {
                        match output::copy_files(hwnd, &files.attachments(), state.before) {
                            Ok(Some(seq)) => {
                                files.keep();
                                let area = scene.board.crop();
                                let image =
                                    if keep && recorded != Some(scene.board.doc.history_point()) {
                                        area.and_then(|a| frame.final_image(&scene.board, a).ok())
                                    } else {
                                        None
                                    };
                                let doc = std::mem::take(&mut scene.board.doc);
                                drop(scene);
                                drop(session);
                                if let Some(t) = target {
                                    t.paste_if_unchanged(
                                        seq,
                                        std::mem::take(&mut files.draft),
                                        true,
                                    );
                                }
                                if let (Some(area), Some(image)) = (area, image) {
                                    remember_crop(options, &frame, area, &doc, &image, None);
                                }
                                return Ok(());
                            }
                            Ok(None) => {
                                state.before = output::sequence();
                                target = None;
                                scene.set_destination(None);
                                scene.notify("剪贴板已变化，未覆盖。再次确认可复制本图");
                            }
                            Err(e) => scene.problem(e),
                        }
                    }
                }
                frame.invalidate(hwnd);
                continue;
            }
            let next = dispatch(&mut scene, &mut frame, hwnd, &msg)?;
            if msg.message == WM_MOUSEMOVE || scene.dirty {
                cursor.show(&scene);
            }
            if scene.dirty {
                frame.invalidate(hwnd);
                scene.dirty = false;
            }
            if next == Next::Stay {
                continue;
            }
            if next == Next::Cancel || matches!(*ACTIVE.lock().unwrap(), Active::Cancelled) {
                return Ok(());
            }
            if next == Next::Color {
                let color = frame.sample(&scene.board, scene.sample_point())?;
                match output::copy_hex(hwnd, color, state.before) {
                    Ok(Some(_)) => return Ok(()),
                    Ok(None) => {
                        state.before = output::sequence();
                        target = None;
                        scene.notify("剪贴板已变化，未覆盖。再次确认可复制色值");
                    }
                    Err(e) => scene.problem(e),
                }
                frame.invalidate(hwnd);
                continue;
            }
            if next == Next::CopyProcessed {
                if let Some(image) = scene.processed_image() {
                    match image.finish(hwnd, Some(state.before), None::<&std::path::Path>) {
                        Ok(receipt) if receipt.sequence.is_some() => {
                            if keep {
                                crate::history::remember(options, image, None, Some(&receipt.png));
                            }
                            return Ok(());
                        }
                        Ok(receipt) => {
                            if let Some(err) = receipt.copy_error {
                                scene.problem(err);
                            } else {
                                target = None;
                                state.before = output::sequence();
                                scene.set_destination(None);
                                scene.notify("剪贴板已变化，未覆盖。再次确认可复制本图");
                            }
                        }
                        Err(e) => scene.problem(e),
                    }
                    frame.invalidate(hwnd);
                }
                continue;
            }
            if matches!(next, Next::CopyNotes | Next::CopyText) {
                let notes = scene.text_for_copy();
                if !notes.is_empty() {
                    match output::copy_text(hwnd, &notes, state.before) {
                        Ok(Some(_)) if next == Next::CopyText => return Ok(()),
                        Ok(Some(seq)) => {
                            state.before = seq;
                            scene.notify("已复制说明");
                        }
                        Ok(None) => {
                            state.before = output::sequence();
                            scene.notify(if next == Next::CopyText {
                                "剪贴板已变化，再次确认可复制文本"
                            } else {
                                "剪贴板已变化，再次点击可复制说明"
                            });
                        }
                        Err(e) => {
                            scene.problem(e);
                            frame.invalidate(hwnd);
                            continue;
                        }
                    }
                    target = None;
                    scene.set_destination(None);
                }
                frame.invalidate(hwnd);
                continue;
            }
            let Some(area) = scene.board.crop() else {
                continue;
            };
            if next == Next::Scroll {
                let [x, y] = [desktop.x + area.x, desktop.y + area.y];
                drop(scene);
                drop(frame);
                drop(session);
                windows_sys::Win32::Graphics::Dwm::DwmFlush();
                return delivery::scroll([x, y, area.width, area.height], options, state.before);
            }
            let attach = next == Next::Done && scene.attach_replay();
            if matches!(next, Next::Play | Next::LiveSave | Next::Read(_)) || attach {
                let work = match next {
                    Next::Read(crate::plugins::Kind::Compact) => {
                        scene.working = Some("正在分析选区 · Esc 取消");
                        delivery::Job::describe(
                            frame.final_image(&scene.board, area)?,
                            options.lang.clone(),
                        )
                    }
                    Next::Read(kind) => {
                        scene.working = Some(if kind == crate::plugins::Kind::Translate {
                            "正在翻译 · Esc 取消"
                        } else {
                            "正在识别 · Esc 取消"
                        });
                        let dictionary = if kind == crate::plugins::Kind::Translate {
                            options.editor.voice.dictionary.clone()
                        } else {
                            vec![]
                        };
                        if scene.has_selected_input() {
                            match scene.selected_payload() {
                                Some(selected) => delivery::Job::selected(
                                    kind,
                                    selected,
                                    [area.width, area.height],
                                    dictionary,
                                    scene.translation_pair(),
                                ),
                                None => Err("invalidSelection".into()),
                            }
                        } else {
                            delivery::Job::read(
                                kind,
                                frame.final_image(&scene.board, area)?,
                                dictionary,
                                scene.translation_pair(),
                                &options.lang,
                            )
                        }
                    }
                    _ => {
                        let image = frame.final_image(&scene.board, area)?;
                        let replay = crate::markup::replay::Replay::new(
                            &scene.board.doc,
                            frame.crop(area)?,
                            image,
                            options.editor.include_audio,
                        );
                        match replay {
                            Err(err) => Err(err),
                            Ok(movie) if next == Next::Play => {
                                if let Err(e) = scene.play(movie) {
                                    scene.problem(e)
                                }
                                frame.invalidate(hwnd);
                                continue;
                            }
                            Ok(movie) => {
                                scene.working = Some("正在生成实况 · Esc 取消");
                                delivery::Job::export(
                                    movie,
                                    options.editor.folder.clone().into(),
                                    attach,
                                    options.editor.agent_text,
                                )
                            }
                        }
                    }
                };
                match work {
                    Ok(job) => pending = Some(job),
                    Err(err) => {
                        scene.working = None;
                        scene.problem(err)
                    }
                }
                frame.invalidate(hwnd);
                continue;
            }
            if next == Next::Pin {
                let original = frame.crop(area)?;
                let image = if keep && recorded != Some(scene.board.doc.history_point()) {
                    frame.final_image(&scene.board, area).ok()
                } else {
                    None
                };
                let mut doc = std::mem::take(&mut scene.board.doc);
                doc.translate(-area.x, -area.y);
                doc.fix_crop(Area::new(0, 0, area.width, area.height).into());
                drop(scene);
                drop(session);
                if let Some(image) = image {
                    crate::history::remember(options, &image, Some((&original, &doc)), None);
                }
                return pin::open(
                    Pin { original, doc },
                    options.clone(),
                    desktop.x + area.x,
                    desktop.y + area.y,
                );
            }
            if let Some((pin, _)) = pinned.as_mut() {
                if next == Next::Done && !history_edit {
                    let mut doc = std::mem::take(&mut scene.board.doc);
                    doc.translate(-area.x, -area.y);
                    pin.doc = doc;
                    return Ok(());
                }
            }
            let copy = next != Next::Save;
            let position = (scene.board.doc.history_point(), area);
            let save = !copy || (options.editor.auto_save && state.saved != Some(position));
            let image = frame.final_image(&scene.board, area)?;
            let dir = save.then(|| std::path::Path::new(&options.editor.folder));
            let result = image
                .finish(hwnd, copy.then_some(state.before), dir)
                .and_then(|mut receipt| {
                    let png = std::mem::take(&mut receipt.png);
                    state.record(position, receipt).map(|seq| (seq, png))
                });
            let (sequence, png) = match result {
                Ok(seq) => seq,
                Err(e) => {
                    scene.problem(e);
                    frame.invalidate(hwnd);
                    continue;
                }
            };
            if copy && sequence.is_none() {
                target = None;
                state.before = output::sequence();
                scene.set_destination(None);
                scene.notify("剪贴板已变化，未覆盖。再次确认可复制本图");
                frame.invalidate(hwnd);
                continue;
            }
            if pinned.is_some() && !history_edit {
                scene.notify(if !save {
                    "已复制"
                } else if state.saved != Some(position) {
                    "已复制，自动保存失败"
                } else {
                    "截图已保存"
                });
                frame.invalidate(hwnd);
                continue;
            }
            let notes = if next == Next::Done
                && options.editor.agent_text
                && target.as_ref().and_then(paste::Target::destination)
                    == Some(paste::Destination::Assistant)
            {
                scene.board.doc.notes()
            } else {
                String::new()
            };
            let doc = std::mem::take(&mut scene.board.doc);
            drop(scene);
            drop(session);
            if next == Next::Done {
                if let (Some(t), Some(seq)) = (target, sequence) {
                    t.paste_if_unchanged(seq, notes, false)
                }
            }
            if keep && recorded != Some(doc.history_point()) {
                remember_crop(options, &frame, area, &doc, &image, Some(&png));
            }
            return Ok(());
        }
    }
}

fn remember_crop(
    options: &Options,
    frame: &Frame,
    area: Area,
    doc: &Doc,
    image: &output::Rendered,
    png: Option<&[u8]>,
) {
    if doc.marks().is_empty() {
        return crate::history::remember(options, image, Some((&image.0, doc)), png);
    }
    let original = (options.editor.history == crate::config::editor::History::Editable)
        .then(|| frame.crop(area).ok())
        .flatten();
    crate::history::remember(
        options,
        image,
        original.as_ref().map(|source| (source, doc)),
        png,
    );
}

#[test]
fn retries_keep_the_saved_edit_and_never_adopt_another_clipboard() {
    let doc = Doc::default();
    let position = (doc.history_point(), Area::new(20, 20, 100, 80));
    for failure in [None, Some("占用中".to_owned())] {
        let mut state = OutputState {
            before: 12,
            saved: None,
        };
        let saved = output::Receipt {
            png: vec![],
            sequence: None,
            delivered: Some(()),
            copy_error: failure.clone(),
        };
        assert_eq!(state.record(position, saved).err(), failure);
        assert_eq!(state.before, 12);
        assert!(state.saved == Some(position));
        let retry = output::Receipt {
            png: vec![],
            sequence: Some(14),
            delivered: None::<()>,
            copy_error: None,
        };
        assert_eq!(state.record(position, retry).unwrap(), Some(14));
        assert_eq!(state.before, 14);
        assert!(state.saved == Some(position));
    }
}

unsafe fn dispatch(
    s: &mut Scene,
    frame: &mut Frame,
    hwnd: HWND,
    msg: &MSG,
) -> Result<Next, String> {
    let desktop = s.desktop();
    if let Some(picker) = &mut s.picker {
        use picker::Action;
        let point = Point::mouse(msg, desktop);
        let action = match msg.message {
            WM_MOUSEMOVE => {
                s.dirty |= picker.move_to(point);
                Action::Stay
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let result = picker.press(point);
                if matches!(result, Action::Stay) {
                    SetCapture(hwnd);
                }
                s.dirty = true;
                result
            }
            WM_LBUTTONUP => {
                s.dirty |= picker.move_to(point);
                picker.release();
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                Action::Stay
            }
            WM_CAPTURECHANGED => {
                picker.release();
                Action::Stay
            }
            WM_RBUTTONDOWN | WM_CANCELMODE => Action::Cancel,
            WM_KEYDOWN | WM_SYSKEYDOWN | crate::shortcuts::PRESELECT => match msg.wParam as u16 {
                VK_ESCAPE => Action::Cancel,
                VK_RETURN => picker.confirm(),
                _ => Action::Stay,
            },
            WM_CLOSE if msg.hwnd == hwnd => return Ok(Next::Cancel),
            WM_PAINT if msg.hwnd == hwnd => {
                frame.paint(hwnd, s)?;
                Action::Stay
            }
            WM_TIMER if msg.wParam == 1 => {
                s.tick();
                Action::Stay
            }
            _ => {
                if !(WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message)
                    && !(WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg.message)
                {
                    DispatchMessageW(msg);
                }
                Action::Stay
            }
        };
        if !matches!(action, Action::Stay) && GetCapture() == hwnd {
            ReleaseCapture();
        }
        match action {
            Action::Stay => {}
            Action::Apply(color) => s.close_picker(Some(color)),
            Action::Cancel => s.close_picker(None),
        }
        return Ok(Next::Stay);
    }
    if msg.hwnd != hwnd {
        if s.input.as_ref().is_some_and(|edit| edit.hwnd == msg.hwnd) {
            s.dispatch_input(msg)
        } else {
            DispatchMessageW(msg);
        }
        return Ok(Next::Stay);
    }
    let button = || Point::mouse(msg, desktop);
    if s.ring_active() {
        match msg.message {
            WM_MOUSEMOVE => s.move_ring(button()),
            WM_MBUTTONUP | WM_RBUTTONDOWN | WM_CANCELMODE | WM_KILLFOCUS => {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return s.close_ring((msg.message == WM_MBUTTONUP).then(button));
            }
            WM_CAPTURECHANGED => return s.close_ring(None),
            WM_KEYDOWN | WM_SYSKEYDOWN | crate::shortcuts::PRESELECT
                if msg.wParam as u16 == VK_ESCAPE =>
            {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return s.close_ring(None);
            }
            WM_TIMER if msg.wParam == 1 => s.tick(),
            WM_CLOSE => return Ok(Next::Cancel),
            WM_PAINT => frame.paint(hwnd, s)?,
            _ => {}
        }
        return Ok(Next::Stay);
    }
    if matches!(msg.message, WM_MBUTTONDOWN | WM_MBUTTONDBLCLK) && s.open_ring(button()) {
        SetCapture(hwnd);
        return Ok(Next::Stay);
    }
    if matches!(
        msg.message,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP
    ) {
        s.pointer_keys(msg.wParam);
    }
    match msg.message {
        WM_CLOSE => return Ok(Next::Cancel),
        WM_TIMER if msg.wParam == 1 => s.tick(),
        crate::shortcuts::EDIT_REDO => return s.redo(),
        crate::shortcuts::PRESELECT => return s.preselect(msg.wParam as u16, msg.lParam != 0),
        crate::shortcuts::PRESELECT_UP => return Ok(s.key_up(msg.wParam as u16)),
        WM_KEYDOWN | WM_SYSKEYDOWN => return s.key(msg.wParam as u16, msg.lParam & (1 << 30) != 0),
        WM_KEYUP | WM_SYSKEYUP => return Ok(s.key_up(msg.wParam as u16)),
        WM_RBUTTONDOWN => return s.right(button()),
        WM_MOUSEWHEEL => s.wheel((msg.wParam >> 16) as i16 as i32),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let p = button();
            s.start_motion(msg.time);
            let color = if s.picks_ink() {
                frame.sample(&s.board, p)?
            } else {
                0
            };
            let result = s.press(p, msg.message == WM_LBUTTONDBLCLK, color)?;
            if s.captured() {
                SetCapture(hwnd);
            }
            return Ok(result);
        }
        WM_MOUSEMOVE => {
            let p = button();
            s.ink_motion(p, msg.time, false);
            s.move_to(p);
        }
        WM_LBUTTONUP => {
            let p = button();
            s.ink_motion(p, msg.time, true);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            return s.release(p);
        }
        WM_PAINT => {
            s.remember_caret();
            frame.paint(hwnd, s)?
        }
        _ => {
            DispatchMessageW(msg);
        }
    }
    Ok(Next::Stay)
}
