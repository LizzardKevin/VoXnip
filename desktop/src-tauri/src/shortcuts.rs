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
}

#[derive(Default)]
struct Filter {
    map: Mapping,
    // Keep only consumed presses until release, even across a settings change.
    held: Vec<u16>,
}

const BUTTONS: [u16; 3] = [VK_MBUTTON, VK_XBUTTON2, VK_XBUTTON1];

impl Filter {
    fn event(&mut self, key: u16, up: bool, modifiers: impl FnOnce() -> u8) -> Action {
        if let Some(i) = self.held.iter().position(|&k| k == key) {
            if up {
                self.held.swap_remove(i);
            }
            return Action::Consume;
        }
        // Some keyboards deliver Print Screen only on release.
        if up && key != VK_SNAPSHOT {
            return Action::Pass;
        }
        let matches = if let Some(i) = BUTTONS.iter().position(|&b| b == key) {
            self.map.mouse[i] && modifiers() == 0
        } else {
            self.map.keys.iter().any(|&(k, _)| k == key)
                && self.map.keys.contains(&(key, modifiers()))
        };
        if !matches {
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

static CAPTURE: AtomicIsize = AtomicIsize::new(0);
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

pub fn capture_active(hwnd: isize) {
    CAPTURE.store(hwnd, Ordering::Release);
}

fn consume(key: u16, up: bool) -> bool {
    let editor = EDITOR.load(Ordering::Acquire);
    if editor != 0
        && editor == unsafe { GetForegroundWindow() } as isize
        && (!up || key == VK_SNAPSHOT)
    {
        // An already registered combination would go to its owner before WebView2.
        // Only handle eligible shortcut chords while the editor has focus.
        if key == VK_SNAPSHOT {
            return true;
        }
        let mask = modifiers();
        if !candidate(key, mask) {
            return false;
        }
        return FILTER.with(|f| {
            let mut filter = f.borrow_mut();
            if !filter.held.contains(&key) {
                filter.held.push(key);
                unsafe {
                    PostThreadMessageW(GetCurrentThreadId(), RECORD, key as usize, mask as isize);
                }
            }
            true
        });
    }
    if key == VK_ESCAPE && !up {
        let target = CAPTURE.load(Ordering::Acquire);
        if target != 0 && modifiers() == 0 {
            return FILTER.with(|f| {
                let mut filter = f.borrow_mut();
                if filter.held.contains(&key) {
                    return true;
                }
                if unsafe { PostMessageW(target as _, WM_CLOSE, 0, 0) } == 0 {
                    return false;
                }
                filter.held.push(key);
                true
            });
        }
    }
    match FILTER.with(|filter| filter.borrow_mut().event(key, up, modifiers)) {
        Action::Pass => false,
        Action::Consume => true,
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
        if consume(event.vkCode as u16, event.flags & LLKHF_UP != 0) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}

unsafe extern "system" fn mouse(code: i32, msg: usize, data: isize) -> isize {
    if code == HC_ACTION as i32 {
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

const UPDATE: u32 = WM_APP + 1;
const RECORD: u32 = WM_APP + 2;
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
                let mut msg = MSG::default();
                unsafe {
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                }
                let mut keys = None;
                let mut buttons = None;
                let mut apply = |map: Mapping| -> Result<(), String> {
                    // Install before changing the active mapping. Failure preserves prior bindings.
                    if keys.is_none() {
                        keys = Some(Hook::install(WH_KEYBOARD_LL, Some(keyboard))?);
                    }
                    if map.mouse.contains(&true) && buttons.is_none() {
                        buttons = Some(Hook::install(WH_MOUSE_LL, Some(mouse))?);
                    }
                    FILTER.with(|filter| filter.borrow_mut().map = map);
                    Ok(())
                };
                let result = apply(map).map(|_| unsafe { GetCurrentThreadId() });
                let failed = result.is_err();
                if ready.send(result).is_err() || failed {
                    return;
                }
                while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                    if msg.message == UPDATE {
                        while let Ok((next, reply)) = commands.try_recv() {
                            let _ = reply.send(apply(next));
                        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn settings(keys: &[&str]) -> Bindings {
        Bindings {
            print: true,
            win_s: true,
            keys: keys.iter().map(|s| s.to_string()).collect(),
            mouse: [false; 3],
        }
    }
    fn filter(keys: &[&str]) -> Filter {
        Filter {
            map: Mapping::new(&settings(keys)).unwrap(),
            ..Default::default()
        }
    }
    #[test]
    fn editor_only_accepts_shortcuts_and_preserves_their_names() {
        assert!(!candidate(VK_A, 0));
        assert!(!candidate(VK_A, SHIFT));
        assert!(!candidate(VK_A, u8::MAX));
        for (key, mask) in [
            (VK_A, ALT),
            (VK_F24, 0),
            (VK_SPACE, CTRL | SHIFT),
            (VK_2, WIN),
        ] {
            assert!(candidate(key, mask));
            assert_eq!(parse(&combination(key, mask)).unwrap(), (key, mask));
        }
    }
    #[test]
    fn parses_chords() {
        fn check<T: Send + Sync>() {}
        check::<Shortcuts>();
        assert_eq!(parse("  alt + A ").unwrap(), (VK_A, ALT));
        assert_eq!(parse("Ctrl + Shift + D").unwrap(), (VK_D, CTRL | SHIFT));
        assert_eq!(parse("F8").unwrap(), (VK_F8, 0));
        assert_eq!(parse("Win + Space").unwrap(), (VK_SPACE, WIN));
        assert!(validate(&settings(&["Alt+A", "Ctrl+D", "F24"])).is_ok());
    }
    #[test]
    fn rejects_duplicates_and_invalid_keys() {
        for bad in [
            "",
            "A",
            "Shift+D",
            "Ctrl+",
            "Alt+Alt+A",
            "F25",
            "F0",
            "Win+L",
            "Win+Shift+S",
            "Ctrl+Alt+Delete",
            "Print Screen",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(validate(&settings(&["Ctrl + Shift + D", "shift+control+d"])).is_err());
        assert!(validate(&settings(&["F1", "F2", "F3", "F4"])).is_err());
    }
    #[test]
    fn exact_modifiers_and_altgr() {
        let mut f = filter(&["Alt+A"]);
        for (k, m) in [
            (VK_SNAPSHOT, ALT),
            (VK_SNAPSHOT, WIN),
            (VK_A, ALT | CTRL),
            (VK_S, CTRL),
            (VK_S, SHIFT),
            (VK_S, WIN | SHIFT | ALT),
        ] {
            assert_eq!(f.event(k, false, || m), Pass);
            assert_eq!(f.event(k, true, || m), Pass);
        }
        assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Fire);
        let mut f = filter(&["Ctrl+Alt+A"]);
        assert_eq!(
            f.event(VK_A, false, || modifier_mask(
                true, true, false, false, true
            )),
            Pass
        );
        assert_eq!(
            f.event(VK_A, false, || modifier_mask(
                true, true, false, false, false
            )),
            Fire
        );
    }
    #[test]
    fn release_only_print_and_independent_toggles() {
        let mut f = filter(&[]);
        assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Fire);
        assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
        assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Consume);
        let mut b = settings(&[]);
        b.print = false;
        f.map = Mapping::new(&b).unwrap();
        assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Pass);
        assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Fire);
        assert_eq!(f.event(VK_S, true, || 0), Consume);
        b.win_s = false;
        b.print = true;
        f.map = Mapping::new(&b).unwrap();
        assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
        assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Pass);
    }
    #[test]
    fn held_key_survives_update_without_refiring() {
        let mut f = filter(&["Alt+A"]);
        assert_eq!(f.event(VK_A, false, || ALT), Fire);
        assert_eq!(f.event(VK_A, false, || ALT), Consume);
        f.map = filter(&["F8"]).map;
        assert_eq!(f.event(VK_A, true, || 0), Consume);
        assert_eq!(f.event(VK_A, false, || ALT), Pass);
        assert_eq!(f.event(VK_F8, false, || 0), Fire);
    }
    #[test]
    fn mouse_is_opt_in_and_preserves_modified_clicks() {
        let mut f = filter(&[]);
        for (i, k) in [VK_MBUTTON, VK_XBUTTON2, VK_XBUTTON1]
            .into_iter()
            .enumerate()
        {
            assert_eq!(f.event(k, false, || 0), Pass);
            f.map.mouse[i] = true;
            assert_eq!(f.event(k, false, || CTRL), Pass);
            assert_eq!(f.event(k, false, || 0), Fire);
            f.map.mouse[i] = false;
            assert_eq!(f.event(k, true, || 0), Consume);
        }
    }
}
