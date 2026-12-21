#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod glass;
mod overlay;
mod shortcuts;
mod system;

use config::Config;
use shortcuts::Shortcuts;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex,
    },
    thread,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

struct Desktop {
    config: Arc<Mutex<Config>>,
    file: PathBuf,
    keys: Mutex<Option<Shortcuts>>,
    trigger: SyncSender<()>,
    opening: AtomicBool,
    capture_on_close: AtomicBool,
}

fn labels(lang: &str) -> [&'static str; 3] {
    match lang {
        "zh" => ["截图", "设置中心", "退出截语"],
        "ja" => ["スクリーンショット", "設定", "終了"],
        "fr" => ["Capturer", "Paramètres", "Quitter"],
        "ko" => ["캡처", "설정", "종료"],
        "es" => ["Capturar", "Ajustes", "Salir"],
        _ => ["Capture", "Settings", "Quit VoXnip"],
    }
}

fn tray_menu(app: &AppHandle, cfg: &Config) -> tauri::Result<Menu<tauri::Wry>> {
    let [shot, settings, quit] = labels(cfg.lang());
    let shot = MenuItem::with_id(
        app,
        "shot",
        format!("{}    {}", shot, cfg.shortcut),
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, "preferences", settings, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(app, &[&shot, &settings, &sep, &quit])
}

fn open_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let Some(desktop) = app.try_state::<Desktop>() else {
        return;
    };
    if desktop.opening.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    // On Windows, never synchronously build a WebView from an input/menu event.
    thread::spawn(move || {
        let mut width = 1060.;
        let mut height = 736.;
        if let Ok(Some(screen)) = app.primary_monitor() {
            let usable = screen
                .work_area()
                .size
                .to_logical::<f64>(screen.scale_factor());
            width = (usable.width - 24.).clamp(660., width);
            height = (usable.height - 24.).clamp(480., height);
        }
        let result =
            WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App("index.html".into()))
                .title("VoXnip")
                .inner_size(width, height)
                .min_inner_size(660., 480.)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .resizable(true)
                .center()
                .visible(false)
                .build();
        app.state::<Desktop>()
            .opening
            .store(false, Ordering::Release);
        if let Err(e) = result {
            system::report(&format!("无法打开设置中心：{e}"));
        }
    });
}
fn route(app: &AppHandle, cmd: &str) {
    match cmd {
        "--quit" => app.exit(0),
        "--background" => (),
        "--capture" => {
            if let Err(e) = capture_from_app(app) {
                system::report(&e);
            }
        }
        _ => open_settings(app),
    }
}

// Both tray actions and the Settings button must leave the screen before DwmFlush.
fn capture_from_app(app: &AppHandle) -> Result<(), String> {
    let Some(d) = app.try_state::<Desktop>() else {
        return Ok(());
    };
    if let Some(settings) = app.get_webview_window("settings") {
        // Tauri queues destruction. Starting a capture here can freeze the last
        // composited frame of Settings, even after hide() has returned.
        d.capture_on_close.store(true, Ordering::Release);
        if let Err(e) = system::hide_for_capture(&settings) {
            d.capture_on_close.store(false, Ordering::Release);
            return Err(e);
        }
    } else {
        let _ = d.trigger.try_send(());
    }
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Initial {
    settings: Config,
    default_shortcut: String,
    system_language: &'static str,
    startup: &'static str,
}
#[tauri::command]
fn preferences(d: State<'_, Desktop>) -> Initial {
    Initial {
        settings: d.config.lock().unwrap().clone(),
        default_shortcut: Config::default().shortcut,
        system_language: system::system_language(),
        startup: system::startup_state().unwrap_or("unknown"),
    }
}
#[tauri::command]
fn startup_state() -> Result<&'static str, String> {
    system::startup_state()
}
#[tauri::command]
fn set_startup(enable: bool) -> Result<&'static str, String> {
    system::set_startup(enable)
}
#[tauri::command]
fn open_startup_panel() {
    system::open_startup_panel()
}

#[tauri::command]
fn save_settings(app: AppHandle, d: State<'_, Desktop>, settings: Config) -> Result<(), String> {
    settings.validate()?;
    let menu_changed = {
        let mut cur = d.config.lock().unwrap();
        if *cur == settings {
            return Ok(());
        }
        let lock = d.keys.lock().unwrap();
        let keys = lock.as_ref().ok_or("快捷键已退出")?;
        keys.update(settings.bindings())?;
        if let Err(e) = settings.write(&d.file) {
            keys.update(cur.bindings())?;
            return Err(e);
        }
        let changed = cur.shortcut != settings.shortcut || cur.language != settings.language;
        cur.clone_from(&settings);
        changed
    };
    if menu_changed {
        if let Some(tray) = app.tray_by_id("voxnip") {
            let menu = tray_menu(&app, &settings).map_err(|e| e.to_string())?;
            tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
            tray.set_tooltip(Some(format!("VoXnip · {}", settings.shortcut)))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
fn record_shortcut(
    window: WebviewWindow,
    channel: tauri::ipc::Channel<String>,
) -> Result<(), String> {
    window
        .hwnd()
        .map(|h| shortcuts::editing(h.0 as isize, Some(channel)))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn settings_window(window: WebviewWindow, op: &str) -> Result<(), String> {
    match op {
        "stop-record" => {
            shortcuts::editing(0, None);
            Ok(())
        }
        "show" => {
            system::round_settings(&window);
            window.show().and_then(|_| window.set_focus())
        }
        "drag" => window.start_dragging(),
        "minimize" => window.minimize(),
        "close" => window.destroy(),
        "capture" => return capture_from_app(window.app_handle()),
        "quit" => {
            window.app_handle().exit(0);
            Ok(())
        }
        _ => return Err("未知窗口操作".into()),
    }
    .map_err(|e| e.to_string())
}

#[cfg(feature = "acceptance")]
fn test_ready() {
    use windows_sys::Win32::System::Threading::CreateEventW;
    let name: Vec<_> = format!("Local\\VoXnip.Ready.{}\0", std::process::id())
        .encode_utf16()
        .collect();
    // Lifetime is the entire test process.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 1, name.as_ptr()) };
    assert!(!event.is_null());
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    if cmd == "--quit" {
        app.handle().exit(0);
        return Ok(());
    }
    let base = if cfg!(feature = "acceptance") {
        std::env::temp_dir().join(format!("VoXnip-check-{}", std::process::id()))
    } else {
        app.path().app_local_data_dir()?
    };
    let file = base.join("settings.json");
    let cfg = Config::load(&file)?;
    #[cfg(feature = "acceptance")]
    let cfg = Config {
        additional: vec!["Ctrl + Shift + F9".into()],
        mouse: [false, false, true],
        ..cfg
    };
    let menu = tray_menu(app.handle(), &cfg)?;
    let tooltip = format!("VoXnip · {}", cfg.shortcut);
    let config = Arc::new(Mutex::new(cfg.clone()));
    let worker_config = config.clone();
    // A rendezvous channel cannot queue captures while a selection is active.
    let (trigger, requests) = sync_channel::<()>(0);
    thread::Builder::new()
        .name("selection".into())
        .spawn(move || {
            while requests.recv().is_ok() {
                let options = worker_config.lock().unwrap().options();
                unsafe {
                    windows_sys::Win32::Graphics::Dwm::DwmFlush();
                }
                if let Err(e) = overlay::capture(options) {
                    system::report(&e)
                }
            }
        })?;
    let events = trigger.clone();
    let keys = Shortcuts::start(cfg.bindings(), move || {
        let _ = events.try_send(());
    })?;
    app.manage(Desktop {
        config,
        file,
        keys: Mutex::new(Some(keys)),
        trigger,
        opening: AtomicBool::new(false),
        capture_on_close: AtomicBool::new(false),
    });
    TrayIconBuilder::with_id("voxnip")
        .icon(app.default_window_icon().ok_or("缺少托盘图标")?.clone())
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "shot" => route(app, "--capture"),
            "preferences" => open_settings(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                route(tray.app_handle(), "--capture")
            }
        })
        .build(app)?;
    #[cfg(feature = "acceptance")]
    test_ready();
    route(app.handle(), &cmd);
    Ok(())
}
fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            route(app, args.get(1).map_or("", String::as_str))
        }))
        .invoke_handler(tauri::generate_handler![
            preferences,
            save_settings,
            set_startup,
            startup_state,
            open_startup_panel,
            glass::set_glass,
            record_shortcut,
            settings_window
        ])
        .setup(setup)
        .build(tauri::generate_context!());
    match result {
        Err(err) => system::report(&err.to_string()),
        Ok(app) => app.run(|app, event| match event {
            RunEvent::WindowEvent {
                label,
                event:
                    tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(window) = app.get_webview_window(&label) {
                    system::round_settings(&window);
                    glass::resize(&window);
                }
            }
            RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } if label == "settings" => {
                shortcuts::editing(0, None);
                glass::close();
                let d = app.state::<Desktop>();
                if d.capture_on_close.swap(false, Ordering::AcqRel) {
                    let _ = d.trigger.try_send(());
                }
            }
            RunEvent::WindowEvent {
                event: tauri::WindowEvent::Focused(false),
                ..
            } => shortcuts::editing(0, None),
            RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            RunEvent::Exit => {
                overlay::cancel();
                if let Some(d) = app.try_state::<Desktop>() {
                    d.keys.lock().unwrap().take();
                }
            }
            _ => {}
        }),
    }
}
