//! Manual opt-in desktop integration test. Uses only disposable windows and
//! test shortcuts owned by this process or its child. No settings or capture.
use super::*;
use std::{process::Command, sync::mpsc::Receiver, time::Duration};
use tauri::{WebviewUrl, WebviewWindowBuilder};
use windows_sys::{
    core::w,
    Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::{GetRegisteredRawInputDevices, RegisterRawInputDevices, RAWINPUTDEVICE},
    },
};

fn pause(ms: u64) {
    thread::sleep(Duration::from_millis(ms))
}

fn idle() -> bool {
    unsafe {
        let mut last = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            ..Default::default()
        };
        GetLastInputInfo(&mut last) != 0
            && GetTickCount().wrapping_sub(last.dwTime) >= 240
            && [
                VK_CONTROL,
                VK_SHIFT,
                VK_MENU,
                VK_LWIN,
                VK_RWIN,
                VK_F23,
                VK_F24,
                VK_LBUTTON,
                VK_RBUTTON,
                VK_MBUTTON,
                VK_XBUTTON1,
                VK_XBUTTON2,
            ]
            .iter()
            .all(|&k| GetAsyncKeyState(k as i32) >= 0)
    }
}

// A separate WM_HOTKEY owner, with the same two combinations in either startup order.
struct Competitor;
impl Competitor {
    fn register() -> Self {
        unsafe {
            assert_ne!(
                RegisterHotKey(null_mut(), 1, MOD_ALT, VK_F23 as u32),
                0,
                "Alt+F23 不可用"
            );
            assert_ne!(
                RegisterHotKey(null_mut(), 2, 0, VK_F24 as u32),
                0,
                "F24 不可用"
            );
        }
        Self
    }

    fn press(&self, hwnd: isize, key: u16, tag: usize) -> usize {
        let mut events = vec![];
        let mut add = |vk, flags| {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: flags,
                        dwExtraInfo: tag,
                        ..Default::default()
                    },
                },
            })
        };
        if key == VK_F23 {
            add(VK_LMENU, 0);
        }
        add(key, 0);
        add(key, KEYEVENTF_KEYUP);
        if key == VK_F23 {
            add(VK_LMENU, KEYEVENTF_KEYUP);
        }
        assert!(idle(), "用户正在使用键鼠，停止测试");
        unsafe {
            assert_eq!(GetForegroundWindow() as isize, hwnd, "测试窗口已失去焦点");
            assert_eq!(
                SendInput(
                    events.len() as u32,
                    events.as_ptr(),
                    size_of::<INPUT>() as i32
                ),
                events.len() as u32
            );
            pause(350);
            let mut msg = MSG::default();
            let mut count = 0;
            while PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                count += 1;
            }
            count
        }
    }
}
impl Drop for Competitor {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(null_mut(), 1);
            UnregisterHotKey(null_mut(), 2);
        }
    }
}

fn bindings(key: &str) -> Bindings {
    Bindings {
        keys: vec![key.into()],
        win_s: false,
        print: false,
        mouse: [false; 3],
    }
}
fn recorder(hwnd: isize) -> Receiver<String> {
    let (sender, rx) = channel();
    editing(
        hwnd,
        Some(tauri::ipc::Channel::new(move |message| {
            let _ = sender.send(message.deserialize::<String>()?);
            Ok(())
        })),
    );
    rx
}

fn simulate_resume(service: &Shortcuts) {
    unsafe extern "system" fn find(hwnd: windows_sys::Win32::Foundation::HWND, out: isize) -> i32 {
        let mut name = [0; 64];
        let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        if String::from_utf16_lossy(&name[..len as usize]) == "VoXnip.Shortcuts" {
            *(out as *mut isize) = hwnd as isize;
            return 0;
        }
        1
    }
    let mut window = 0isize;
    unsafe {
        EnumThreadWindows(service.id, Some(find), (&mut window as *mut isize) as isize);
        assert_ne!(window, 0, "快捷键服务没有接收唤醒通知的窗口");
        for (message, value) in [
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK),
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK),
            (WM_POWERBROADCAST, PBT_APMSUSPEND),
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC),
        ] {
            SendMessageW(window as _, message, value as usize, 0);
        }
    }
}

fn exercise(hwnd: isize) {
    let mut count = 0;
    unsafe {
        assert_eq!(
            GetRegisteredRawInputDevices(
                null_mut(),
                &mut count,
                size_of::<RAWINPUTDEVICE>() as u32
            ),
            0
        );
    }
    assert_eq!(count, 0, "设置窗口不能同时订阅原始输入，否则会漏掉截图键");
    let first = Competitor::register();
    let (sender, trigger) = channel();
    let service = Shortcuts::start(bindings("Alt+F23"), move || {
        let _ = sender.send(());
    })
    .unwrap();
    let stale = recorder(hwnd);
    simulate_resume(&service);
    assert_eq!(first.press(hwnd, VK_F23, 0), 0);
    assert_eq!(stale.try_iter().count(), 0);
    assert_eq!(trigger.try_iter().count(), 1);
    editing(0, None);
    drop(first);

    let later = Competitor::register();
    assert_eq!(later.press(hwnd, VK_F23, 0), 0);
    assert_eq!(trigger.try_iter().count(), 1);
    assert_eq!(later.press(hwnd, VK_F23, PASTE_INPUT_TAG), 1);
    assert_eq!(trigger.try_iter().count(), 0);

    for (vk, name) in [(VK_F24, "F24"), (VK_F23, "Alt + F23")] {
        let recorded = recorder(hwnd);
        assert_eq!(later.press(hwnd, vk, 0), 0);
        editing(0, None);
        assert_eq!(recorded.try_recv().unwrap(), name);
        assert_eq!(recorded.try_iter().count(), 0);
        assert_eq!(trigger.try_iter().count(), 0);
        service.update(bindings(name)).unwrap();
        assert_eq!(later.press(hwnd, vk, 0), 0);
        assert_eq!(trigger.try_iter().count(), 1);
    }
    drop(later);

    assert!(idle());
    assert_eq!(unsafe { GetForegroundWindow() } as isize, hwnd);
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "shortcuts::live::raw_input_host",
            "--ignored",
            "--nocapture",
        ])
        .env("VOXNIP_TEST_RAW_HOST", "1")
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(trigger.try_iter().count(), 1);

    drop(service);
    let restored = Competitor::register();
    pause(350);
    assert_eq!(restored.press(hwnd, VK_F23, 0), 1);
    assert_eq!(trigger.try_iter().count(), 0);
}

#[test]
#[ignore = "短暂使用独立窗口和已登记的测试快捷键"]
fn webview_foreground() {
    assert!(idle());
    let app = crate::desktop_builder()
        .any_thread()
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(
        &app,
        "test",
        WebviewUrl::External("about:blank".parse().unwrap()),
    )
    .title("VoXnip 输入测试")
    .inner_size(300., 140.)
    .data_directory(
        std::env::temp_dir().join(format!("VoXnip-shortcut-test-{}", std::process::id())),
    )
    .build()
    .unwrap();
    window.set_focus().unwrap();
    let hwnd = window.hwnd().unwrap().0 as isize;
    let handle = app.handle().clone();
    let check = thread::spawn(move || {
        pause(600);
        let result = std::panic::catch_unwind(|| exercise(hwnd));
        editing(0, None);
        handle.exit(0);
        result
    });
    app.run_return(|_, _| {});
    if let Err(e) = check.join().unwrap() {
        std::panic::resume_unwind(e);
    }
}

// Unlike the settings process, this foreground process subscribes to raw keyboard data.
#[test]
#[ignore = "仅供前台测试作为独立进程启动"]
fn raw_input_host() {
    if std::env::var_os("VOXNIP_TEST_RAW_HOST").is_none() {
        return;
    }
    let other = Competitor::register();
    assert!(idle());
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("VoXnip 输入测试"),
            WS_OVERLAPPEDWINDOW,
            150,
            150,
            300,
            140,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null_mut()),
            null_mut(),
        );
        assert!(!hwnd.is_null());
        let device = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: 0,
            hwndTarget: hwnd,
        };
        assert_ne!(
            RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32),
            0
        );
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let hits = other.press(hwnd as isize, VK_F23, 0);
        DestroyWindow(hwnd);
        assert_eq!(hits, 0);
    }
}
