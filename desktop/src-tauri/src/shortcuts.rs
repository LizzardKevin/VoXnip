pub(crate) mod activity;
mod canvas;
pub use canvas::capture_active;
mod session;

use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering},
        mpsc::{channel, Sender},
        Mutex,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// Tao otherwise registers raw keyboard/mouse input for the focused process.
// Windows then bypasses our low-level hook while Settings owns the foreground.
pub const DEVICE_EVENTS: tauri::DeviceEventFilter = tauri::DeviceEventFilter::Always;
pub const PASTE_INPUT_TAG: usize = 0x5658_4E50;
pub const EDIT_REDO: u32 = WM_APP + 0x92;
pub const PRESELECT: u32 = WM_APP + 0x93;
pub const PRESELECT_UP: u32 = WM_APP + 0x94;

pub struct Bindings {
    pub print: bool,
    pub win_s: bool,
    pub keys: Vec<String>,
    pub mouse: [bool; 3],
}

const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;
type Chord = (u16, u8);
const SNIP: Chord = (VK_S, WIN | SHIFT);

fn parse(text: &str) -> Result<Chord, String> {
    let invalid = || format!("无法使用“{text}”，请设置组合键或 F1 到 F24。");
    let mut parts = text.split('+').map(|s| s.trim().to_ascii_uppercase());
    let name = parts.next_back().ok_or_else(invalid)?;
    let mut mods = 0;
    for part in parts {
        let flag = match part.as_str() {
            "CTRL" | "CONTROL" => CTRL,
            "ALT" => ALT,
            "SHIFT" => SHIFT,
            "WIN" => WIN,
            _ => return Err(invalid()),
        };
        if mods & flag != 0 {
            return Err(invalid());
        }
        mods |= flag;
    }

    let key = match name.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => *c as u16,
        b"SPACE" => VK_SPACE,
        [b'F', b'1'..=b'9', ..] => {
            let n = name[1..]
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=24).contains(n))
                .ok_or_else(invalid)?;
            VK_F1 + (n - 1)
        }
        _ => return Err(invalid()),
    };
    if !(VK_F1..=VK_F24).contains(&key) && mods & !SHIFT == 0 {
        return Err(invalid());
    }
    if key == VK_L && mods == WIN {
        return Err("Win + L 已用于锁定电脑。".into());
    }
    if (key, mods) == SNIP {
        return Err("请在系统截图键中设置 Win + Shift + S。".into());
    }
    Ok((key, mods))
}

#[derive(Default)]
struct Mapping {
    keys: Vec<Chord>,
    mouse: [bool; 3],
}

impl Mapping {
    fn new(b: &Bindings) -> Result<Self, String> {
        if b.keys.len() > 3 {
            return Err("最多可以设置三个截图快捷键。".into());
        }
        let mut keys = Vec::new();
        if b.print {
            keys.push((VK_SNAPSHOT, 0));
        }
        if b.win_s {
            keys.push(SNIP);
        }
        for name in &b.keys {
            let chord = parse(name)?;
            if keys.contains(&chord) {
                return Err(format!("“{name}”已用于截图，请换一个组合键。"));
            }
            keys.push(chord);
        }
        Ok(Self {
            keys,
            mouse: b.mouse,
        })
    }
}

pub fn validate(b: &Bindings) -> Result<(), String> {
    Mapping::new(b).map(drop)
}

#[derive(Debug, PartialEq)]
enum Action {
    Pass,
    Consume,
    Fire,
    Record(u8),
}

#[derive(Default)]
struct Filter {
    map: Mapping,
    // Keep only consumed presses until release, even across a settings change.
    held: Vec<u16>,
    // A modified Print Screen press may be released after its modifiers.
    passed_print: bool,
    // Only the capture that swallowed the press may finish on its release.
    release: Option<(u16, isize)>,
}

const BUTTONS: [u16; 3] = [VK_MBUTTON, VK_XBUTTON2, VK_XBUTTON1];

impl Filter {
    // Resolve repeats and releases before checking the current modifiers or
    // editor. Both can change during one physical key press.
    fn continued(&mut self, key: u16, up: bool) -> Option<Action> {
        if key == VK_SNAPSHOT && self.passed_print {
            self.passed_print = !up;
            return Some(Action::Pass);
        }
        if let Some(i) = self.held.iter().position(|&k| k == key) {
            if up {
                self.held.swap_remove(i);
            }
            return Some(Action::Consume);
        }
        // Some keyboards deliver Print Screen only on release.
        (up && key != VK_SNAPSHOT).then_some(Action::Pass)
    }

    fn record(&mut self, key: u16, up: bool, modifiers: impl FnOnce() -> u8) -> Action {
        if let Some(action) = self.continued(key, up) {
            return action;
        }
        if key == VK_SNAPSHOT {
            if !up {
                self.held.push(key);
            }
            return Action::Consume;
        }
        let mask = modifiers();
        if !candidate(key, mask) {
            return Action::Pass;
        }
        self.held.push(key);
        Action::Record(mask)
    }

    fn event(&mut self, key: u16, up: bool, modifiers: impl FnOnce() -> u8) -> Action {
        if let Some(action) = self.continued(key, up) {
            return action;
        }
        let matches = if let Some(i) = BUTTONS.iter().position(|&b| b == key) {
            self.map.mouse[i] && modifiers() == 0
        } else {
            self.map.keys.iter().any(|&(k, _)| k == key)
                && self.map.keys.contains(&(key, modifiers()))
        };
        if !matches {
            if key == VK_SNAPSHOT && !up {
                self.passed_print = true;
            }
            return Action::Pass;
        }
        if !up {
            self.held.push(key);
        }
        Action::Fire
    }
}

fn modifiers() -> u8 {
    let down = |k| unsafe { GetAsyncKeyState(k as i32) < 0 };
    modifier_mask(
        down(VK_CONTROL),
        down(VK_MENU),
        down(VK_SHIFT),
        down(VK_LWIN) || down(VK_RWIN),
        down(VK_RMENU),
    )
}

fn modifier_mask(ctrl: bool, alt: bool, shift: bool, win: bool, right_alt: bool) -> u8 {
    // Windows reports AltGr as Ctrl + right Alt. Never match it as a shortcut.
    if ctrl && right_alt {
        return u8::MAX;
    }
    (CTRL * ctrl as u8) | (ALT * alt as u8) | (SHIFT * shift as u8) | (WIN * win as u8)
}

// Low-level callbacks run on the installing thread. No cross-thread locks in the input path.
thread_local! {
    static FILTER: RefCell<Filter> = RefCell::new(Filter::default());
    static FIRE: std::cell::OnceCell<Box<dyn Fn()>> = const { std::cell::OnceCell::new() };
}

static EDITOR: AtomicIsize = AtomicIsize::new(0);
static RECORDER: Mutex<Option<tauri::ipc::Channel<String>>> = Mutex::new(None);

pub fn editing(window: isize, channel: Option<tauri::ipc::Channel<String>>) {
    *RECORDER.lock().unwrap() = channel;
    EDITOR.store(window, Ordering::Release);
}
fn candidate(key: u16, mods: u8) -> bool {
    if mods == u8::MAX {
        return false;
    }
    (VK_F1..=VK_F24).contains(&key)
        || (mods & (CTRL | ALT | WIN) != 0 && matches!(key, VK_A..=VK_Z | VK_0..=VK_9 | VK_SPACE))
}

fn combination(key: u16, mods: u8) -> String {
    if (key, mods) == SNIP {
        return "Win + Shift + S".into();
    }
    let mut name = String::new();
    for (flag, text) in [
        (CTRL, "Ctrl + "),
        (ALT, "Alt + "),
        (SHIFT, "Shift + "),
        (WIN, "Win + "),
    ] {
        if mods & flag != 0 {
            name.push_str(text)
        }
    }
    match key {
        VK_F1..=VK_F24 => name.push_str(&format!("F{}", key - VK_F1 + 1)),
        VK_SPACE => name.push_str("Space"),
        _ => name.push(key as u8 as char),
    }
    name
}

fn consume(key: u16, up: bool) -> bool {
    let editor = EDITOR.load(Ordering::Acquire);
    let recording = editor != 0 && editor == unsafe { GetForegroundWindow() } as isize;
    if !up && !recording {
        if let Some(result) = canvas::press(key) {
            return result;
        }
    }
    let action = FILTER.with(|filter| {
        let mut filter = filter.borrow_mut();
        if up {
            canvas::release(&mut filter, key);
        }
        if recording {
            filter.record(key, up, modifiers)
        } else {
            filter.event(key, up, modifiers)
        }
    });
    match action {
        Action::Pass => false,
        Action::Consume => true,
        Action::Record(mask) => {
            unsafe {
                PostThreadMessageW(GetCurrentThreadId(), RECORD, key as usize, mask as isize);
            }
            true
        }

        Action::Fire => {
            FIRE.with(|f| {
                if let Some(fire) = f.get() {
                    fire()
                }
            });
            true
        }
    }
}

unsafe extern "system" fn keyboard(code: i32, msg: usize, data: isize) -> isize {
    if code == HC_ACTION as i32 {
        let event = &*(data as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != PASTE_INPUT_TAG {
            activity::action();
            if consume(event.vkCode as u16, event.flags & LLKHF_UP != 0) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}

unsafe extern "system" fn mouse(code: i32, msg: usize, data: isize) -> isize {
    if code == HC_ACTION as i32 {
        if msg as u32 != WM_MOUSEMOVE {
            activity::action();
        }
        let key = match msg as u32 {
            WM_MBUTTONDOWN | WM_MBUTTONUP => Some(VK_MBUTTON),
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                match ((*(data as *const MSLLHOOKSTRUCT)).mouseData >> 16) as u16 {
                    XBUTTON2 => Some(VK_XBUTTON2),
                    XBUTTON1 => Some(VK_XBUTTON1),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(k) = key {
            if consume(k, matches!(msg as u32, WM_MBUTTONUP | WM_XBUTTONUP)) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}

struct Hook(HHOOK);
impl Hook {
    fn install(kind: WINDOWS_HOOK_ID, callback: HOOKPROC) -> Result<Self, String> {
        let h = unsafe { SetWindowsHookExW(kind, callback, GetModuleHandleW(null_mut()), 0) };
        if h.is_null() {
            return Err(format!(
                "无法启用截图快捷键，{}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(h))
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            UnhookWindowsHookEx(self.0);
        }
    }
}

struct Hooks {
    keyboard: Hook,
    mouse: Option<Hook>,
}

impl Hooks {
    fn start(map: Mapping) -> Result<Self, String> {
        let mut hooks = Self {
            keyboard: Hook::install(WH_KEYBOARD_LL, Some(keyboard))?,
            mouse: None,
        };
        hooks.apply(map)?;
        Ok(hooks)
    }

    fn apply(&mut self, map: Mapping) -> Result<(), String> {
        // Install first. A failed change must leave the old mapping usable.
        if map.mouse.contains(&true) && self.mouse.is_none() {
            self.mouse = Some(Hook::install(WH_MOUSE_LL, Some(mouse))?);
        }
        FILTER.with(|filter| filter.borrow_mut().map = map);
        Ok(())
    }

    fn watch_chat(&mut self, enable: bool) {
        // Use the normal side-button hook if one is already installed.
        if enable && self.mouse.is_none() {
            self.mouse = Hook::install(WH_MOUSE_LL, Some(mouse)).ok();
        }
        activity::watching(enable && self.mouse.is_some());
        if !enable && !FILTER.with(|state| state.borrow().map.mouse.contains(&true)) {
            self.mouse = None;
        }
    }

    fn resume(&mut self) {
        activity::watching(false);
        // Releases on the lock screen do not reach hooks on the user's desktop.
        let needs_mouse = FILTER.with(|state| {
            let mut f = state.borrow_mut();
            f.held.clear();
            f.passed_print = false;
            f.map.mouse.contains(&true)
        });
        // Install each replacement before dropping the previous hook. Windows
        // may silently remove a low-level hook if it timed out during sleep.
        if let Ok(next) = Hook::install(WH_KEYBOARD_LL, Some(keyboard)) {
            self.keyboard = next;
        }
        if !needs_mouse {
            self.mouse = None;
        } else if let Ok(next) = Hook::install(WH_MOUSE_LL, Some(mouse)) {
            self.mouse = Some(next);
        }
    }
}

const UPDATE: u32 = WM_APP + 1;
const RECORD: u32 = WM_APP + 2;
const RESUME: u32 = WM_APP + 3;
const WATCH: u32 = WM_APP + 4;
type Reply = Sender<Result<(), String>>;
const STOPPED: &str = "截图快捷键服务已退出。";

pub struct Shortcuts {
    id: u32,
    updates: Sender<(Mapping, Reply)>,
    worker: Option<JoinHandle<()>>,
}

impl Shortcuts {
    pub fn start(b: Bindings, fire: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let map = Mapping::new(&b)?;
        let (updates, commands) = channel::<(Mapping, Reply)>();
        let (ready, started) = channel();
        let worker = thread::Builder::new()
            .name("screenshot-shortcuts".into())
            .spawn(move || {
                FIRE.with(|f| {
                    let _ = f.set(Box::new(fire));
                });
                let start = session::Window::new()
                    .and_then(|session| Hooks::start(map).map(|hooks| (session, hooks)));
                let (_session, mut hooks) = match start {
                    Ok(pair) => pair,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                let id = unsafe { GetCurrentThreadId() };
                activity::thread(id);
                if ready.send(Ok(id)).is_err() {
                    activity::thread(0);
                    return;
                }
                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                    if !msg.hwnd.is_null() {
                        unsafe {
                            DispatchMessageW(&msg);
                        }
                    } else if msg.message == UPDATE {
                        while let Ok((next, reply)) = commands.try_recv() {
                            let _ = reply.send(hooks.apply(next));
                        }
                    } else if msg.message == WATCH {
                        hooks.watch_chat(msg.wParam != 0);
                    } else if msg.message == RESUME {
                        hooks.resume();
                    } else if msg.message == RECORD {
                        let window = EDITOR.load(Ordering::Acquire);
                        let (key, mask) = (msg.wParam as u16, msg.lParam as u8);
                        if window != 0
                            && window == unsafe { GetForegroundWindow() } as isize
                            && candidate(key, mask)
                        {
                            let target = RECORDER.lock().unwrap().clone();
                            if let Some(channel) = target {
                                let _ = channel.send(combination(key, mask));
                            }
                        }
                    }
                }
                activity::thread(0);
            })
            .map_err(|e| e.to_string())?;
        let id = started.recv().map_err(|_| STOPPED)??;
        Ok(Self {
            id,
            updates,
            worker: Some(worker),
        })
    }

    pub fn update(&self, b: Bindings) -> Result<(), String> {
        let map = Mapping::new(&b)?;
        let (reply, result) = channel();

        self.updates.send((map, reply)).map_err(|_| STOPPED)?;
        if unsafe { PostThreadMessageW(self.id, UPDATE, 0, 0) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        result.recv().map_err(|_| STOPPED)?
    }
}

impl Drop for Shortcuts {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.id, WM_QUIT, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(all(test, feature = "acceptance"))]
mod live;
#[cfg(test)]
mod tests;
