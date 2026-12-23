//! One capture on its own Win32 message thread. Only the frozen frame can be exported.
mod assist;
mod board;
mod delivery;
mod geometry;
mod graphics;
mod input;
mod layout;
mod paint;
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
    run(&options, None)
}

pub fn edit_pin(pin: &mut Pin, options: &Options, x: i32, y: i32) -> Result<(), String> {
    run(options, Some((pin, Point(x, y))))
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

fn run(options: &Options, mut pinned: Option<(&mut Pin, Point)>) -> Result<(), String> {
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
        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
        frame.first_frame(hwnd, &scene)?;
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetTimer(hwnd, 1, 34, None);
        scene.dirty = false;
        let mut msg = MSG::default();
        let mut pending: Option<delivery::Job> = None;
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err("截图窗口无法继续响应。".into()),
                0 => return Ok(()),
                _ => {}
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
                    InvalidateRect(hwnd, null_mut(), 0);
                    continue;
                }
                if event == WM_PAINT {
                    frame.paint(hwnd, &scene)?;
                }
                if event != WM_TIMER {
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
                    Err(err) => {
                        scene.disable_replay();
                        scene.problem(err)
                    }
                    Ok(delivery::ResultView::Text(text)) => scene.show_reading(text),
                    Ok(delivery::ResultView::Files(mut files)) if !files.agent => {
                        files.keep();
                        scene.notify("实况已保存");
                    }
                    Ok(delivery::ResultView::Files(mut files)) => {
                        match output::copy_files(hwnd, &files.attachments(), state.before) {
                            Ok(Some(seq)) => {
                                files.keep();
                                drop(scene);
                                drop(session);
                                if let Some(t) = target {
                                    t.paste_if_unchanged(
                                        seq,
                                        std::mem::take(&mut files.draft),
                                        true,
                                    );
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
                InvalidateRect(hwnd, null_mut(), 0);
                continue;
            }
            let next = dispatch(&mut scene, &mut frame, hwnd, &msg)?;
            if scene.dirty {
                InvalidateRect(hwnd, null_mut(), 0);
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
                InvalidateRect(hwnd, null_mut(), 0);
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
                            InvalidateRect(hwnd, null_mut(), 0);
                            continue;
                        }
                    }
                    target = None;
                    scene.set_destination(None);
                }
                InvalidateRect(hwnd, null_mut(), 0);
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
                let image = frame.final_image(&scene.board, area)?;
                let work = match next {
                    Next::Read(crate::plugins::Kind::Compact) => {
                        let question: Vec<u16> = toolbar::tr(
                            &options.lang,
                            "仅将当前已遮挡的选区交给本机模型分析，继续吗？",
                        )
                        .encode_utf16()
                        .chain([0])
                        .collect();
                        if MessageBoxW(
                            hwnd,
                            question.as_ptr(),
                            windows_sys::w!("VoXnip Agent"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                        ) != IDYES
                        {
                            InvalidateRect(hwnd, null_mut(), 0);
                            continue;
                        }
                        scene.working = Some("正在分析选区 · Esc 取消");
                        delivery::Job::describe(image, options.lang.clone())
                    }
                    Next::Read(kind) => {
                        scene.working = Some("正在识别 · Esc 取消");
                        delivery::Job::read(kind, image)
                    }
                    _ => {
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
                                InvalidateRect(hwnd, null_mut(), 0);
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
                InvalidateRect(hwnd, null_mut(), 0);
                continue;
            }
            if next == Next::Pin {
                let original = frame.crop(area)?;
                let mut doc = std::mem::take(&mut scene.board.doc);
                doc.translate(-area.x, -area.y);
                doc.fix_crop(Area::new(0, 0, area.width, area.height).into());
                drop(scene);
                drop(session);
                return pin::open(
                    Pin { original, doc },
                    options.clone(),
                    desktop.x + area.x,
                    desktop.y + area.y,
                );
            }
            if let Some((pin, _)) = pinned.as_mut() {
                if next == Next::Done {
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
                .and_then(|receipt| state.record(position, receipt));
            let sequence = match result {
                Ok(seq) => seq,
                Err(e) => {
                    scene.problem(e);
                    InvalidateRect(hwnd, null_mut(), 0);
                    continue;
                }
            };
            if copy && sequence.is_none() {
                target = None;
                state.before = output::sequence();
                scene.set_destination(None);
                scene.notify("剪贴板已变化，未覆盖。再次确认可复制本图");
                InvalidateRect(hwnd, null_mut(), 0);
                continue;
            }
            if pinned.is_some() {
                scene.notify(if !save {
                    "已复制"
                } else if state.saved != Some(position) {
                    "已复制，自动保存失败"
                } else {
                    "截图已保存"
                });
                InvalidateRect(hwnd, null_mut(), 0);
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
            drop(scene);
            drop(session);
            if next == Next::Done {
                if let (Some(t), Some(seq)) = (target, sequence) {
                    t.paste_if_unchanged(seq, notes, false)
                }
            }
            return Ok(());
        }
    }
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
            sequence: None,
            delivered: Some(()),
            copy_error: failure.clone(),
        };
        assert_eq!(state.record(position, saved).err(), failure);
        assert_eq!(state.before, 12);
        assert!(state.saved == Some(position));
        let retry = output::Receipt {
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
    if msg.hwnd != hwnd {
        if s.input.as_ref().is_some_and(|edit| edit.hwnd == msg.hwnd) {
            s.dispatch_input(msg)
        } else {
            DispatchMessageW(msg);
        }
        return Ok(Next::Stay);
    }
    let desktop = s.desktop();
    let button = || Point::mouse(msg, desktop);
    if matches!(
        msg.message,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP
    ) {
        s.pointer_keys(msg.wParam);
    }
    match msg.message {
        WM_CLOSE => return Ok(Next::Cancel),
        WM_TIMER => s.tick(),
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
            SetCursor(LoadCursorW(null_mut(), s.cursor()));
        }
        WM_LBUTTONUP => {
            let p = button();
            s.ink_motion(p, msg.time, true);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            return s.release(p);
        }
        WM_PAINT => frame.paint(hwnd, s)?,
        _ => {
            DispatchMessageW(msg);
        }
    }
    Ok(Next::Stay)
}
