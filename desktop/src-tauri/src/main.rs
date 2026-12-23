#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod colors;
mod compact;
mod component_file;
mod components;
mod config;
mod dialogs;
mod glass;
mod handwriting;
mod history;
mod markup;
mod optics;
mod output;
mod overlay;
mod paste;
mod pin;
mod plugins;
mod shortcuts;
mod system;
mod updates;
mod voice;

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
use tauri::utils::config::AppDirectoriesOverride;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

// Acceptance builds always keep their disposable profile, even with --all-features.
const PORTABLE: bool = cfg!(all(feature = "portable", not(feature = "acceptance")));

fn portable_data() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("Data"))
}

struct Desktop {
    updates: updates::Schedule,
    config: Arc<Mutex<Config>>,
    material: Arc<glass::Material>,
    default_folder: String,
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
    let close = match cfg.lang() {
        "zh" => "关闭全部贴图",
        "ja" => "すべてのピンを閉じる",
        "ko" => "모든 핀 닫기",
        "es" => "Cerrar todas las capturas fijadas",
        "fr" => "Fermer toutes les épingles",
        _ => "Close all pins",
    };
    let pins = MenuItem::with_id(app, "close-pins", close, true, None::<&str>)?;
    Menu::with_items(app, &[&shot, &settings, &pins, &sep, &quit])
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
                .disable_drag_drop_handler()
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

// All entry points leave Settings before DwmFlush, including global hotkeys.
fn capture_from_app(app: &AppHandle) -> Result<(), String> {
    let Some(d) = app.try_state::<Desktop>() else {
        return Ok(());
    };
    if let Some(settings) = app.get_webview_window("settings") {
        // Tauri queues destruction. Starting a capture here can freeze the last
        // composited frame of Settings, even after hide() has returned.
        if d.capture_on_close.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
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
    version: &'static str,
    pending_version: Option<String>,
    elevated: Option<bool>,
    default_shortcut: String,
    default_folder: String,
    system_language: &'static str,
    startup: &'static str,
    plugins: Vec<voxnip_plugin_host::Info>,
}
#[tauri::command]
fn preferences(d: State<'_, Desktop>) -> Initial {
    Initial {
        settings: d.config.lock().unwrap().clone(),
        version: env!("CARGO_PKG_VERSION"),
        pending_version: voxnip_updater::pending_version(),
        elevated: system::elevated(),
        default_shortcut: Config::default().shortcut,
        default_folder: d.default_folder.clone(),
        system_language: system::system_language(),
        startup: system::startup_state().unwrap_or("unknown"),
        plugins: plugins::installed(),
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
        d.updates.set(cur.auto_update);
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
    colors::init(base.join("recent-colors.json"));
    let file = base.join("settings.json");
    let default_folder = if cfg!(feature = "acceptance") {
        base.join("export")
    } else if PORTABLE {
        base.join("Captures")
    } else {
        app.path()
            .picture_dir()
            .unwrap_or_else(|_| base.clone())
            .join("VoXnip")
    }
    .to_string_lossy()
    .into_owned();
    let picture_dir = default_folder.clone();
    let cfg = if cfg!(feature = "acceptance") {
        let surface = std::env::var("VOXNIP_TEST_SURFACE").unwrap_or_default();
        Config {
            theme: if surface.starts_with("light") {
                "light"
            } else {
                "dark"
            }
            .into(),
            material: if surface.ends_with("solid") {
                "solid"
            } else {
                "auto"
            }
            .into(),
            additional: vec!["Ctrl + Shift + F9".into(), "Alt + S".into()],
            mouse: [false, false, std::env::var_os("VOXNIP_TEST_CHAT").is_none()],
            language: "zh".into(),
            editor: config::editor::Editor {
                tour_done: true,
                include_audio: std::env::var_os("VOXNIP_TEST_MEDIA_AUDIO").is_some(),
                handwriting: match std::env::var("VOXNIP_TEST_INK").as_deref() {
                    Ok("auto") => config::editor::Handwriting::Auto,
                    Ok("off") => config::editor::Handwriting::Off,
                    _ => config::editor::Handwriting::Prompt,
                },
                auto_save: std::env::var_os("VOXNIP_TEST_AUTOSAVE").is_some(),
                ..Default::default()
            },
            ..Config::default()
        }
    } else {
        Config::load(&file)?
    };
    if PORTABLE && !file.exists() {
        cfg.write(&file)
            .map_err(|e| format!("无法保存便携版配置，请先解压到可写的文件夹。{e}"))?;
    }
    let menu = tray_menu(app.handle(), &cfg)?;
    if cfg.editor.auto_paste {
        paste::warm_up();
    }
    let tooltip = format!("VoXnip · {}", cfg.shortcut);
    let config = Arc::new(Mutex::new(cfg.clone()));
    let worker_config = config.clone();
    let material = Arc::new(glass::Material::default());
    let capture_material = material.clone();
    let history = Arc::new(history::Archive::new(base.join("History")));
    app.manage(history.clone());
    // A rendezvous channel cannot queue captures while a selection is active.
    let (trigger, requests) = sync_channel::<()>(0);
    thread::Builder::new()
        .name("selection".into())
        .spawn(move || {
            while requests.recv().is_ok() {
                let mut options = Config::capture_options(&worker_config);
                options.history = Some(history.clone());
                options.glass = capture_material.for_capture(options.glass, system::allow_glass());
                if options.editor.folder.is_empty() {
                    options.editor.folder.clone_from(&picture_dir);
                }
                if let Err(e) = overlay::capture(options) {
                    system::report(&e)
                }
            }
        })?;
    let events = app.handle().clone();
    let keys = Shortcuts::start(cfg.bindings(), move || {
        // The low-level shortcut callback must return before any WebView or
        // foreground work. Only the UI thread owns the settings lifecycle.
        let handle = events.clone();
        let _ = events.run_on_main_thread(move || route(&handle, "--capture"));
    })?;
    app.manage(Desktop {
        updates: updates::Schedule::start(cfg.auto_update),
        config,
        material,
        default_folder,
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
            "close-pins" => pin::close_all(),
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
fn desktop_builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default().device_event_filter(shortcuts::DEVICE_EVENTS)
}

#[cfg(all(not(feature = "acceptance"), not(debug_assertions)))]
static CHANNEL: [u8; 27] = if PORTABLE {
    *b"VoXnip update v1: portable\0"
} else {
    *b"VoXnip update v1: desktop\0\0"
};

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--pin-options")
    {
        std::process::exit(
            if pin::panel::run_panel() == std::process::ExitCode::SUCCESS {
                0
            } else {
                1
            },
        );
    }
    voxnip_updater::initialize(
        env!("CARGO_PKG_VERSION"),
        PORTABLE,
        plugins::PUBLIC_KEY.trim(),
    );
    #[cfg(all(not(feature = "acceptance"), not(debug_assertions)))]
    std::hint::black_box(&CHANNEL);
    let mut context = tauri::generate_context!();
    if PORTABLE {
        // Use the executable's native path for both WebView2 and the editable
        // save location. Canonical paths can include a Windows device prefix.
        let Ok(data) = portable_data() else {
            system::report("无法确定便携版所在位置，请先将压缩包完整解压。");
            return;
        };
        context.config_mut().app.app_directories_override =
            Some(AppDirectoriesOverride::Root(data));
    }
    let result = desktop_builder()
        .manage(components::Installer::default())
        .manage(voice::TestSession::default())
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            route(app, args.get(1).map_or("", String::as_str))
        }))
        .invoke_handler(tauri::generate_handler![
            preferences,
            colors::recent_colors,
            colors::remember_color,
            history::history_list,
            history::history_image,
            history::history_action,
            updates::check_updates,
            save_settings,
            set_startup,
            startup_state,
            open_startup_panel,
            components::components,
            components::change_voice,
            plugins::inspect_plugin,
            plugins::confirm_plugin,
            plugins::manage_plugin,
            plugins::configure_plugin,
            compact::model_action,
            plugins::distribution::fetch_official,
            plugins::distribution::bundled_plugins,
            plugins::distribution::cancel_plugin_fetch,
            voice::voice_devices,
            voice::voice_test,
            voice::voice_test_stop,
            voice::voice_test_cancel,
            dialogs::choose_folder,
            dialogs::choose_font,
            glass::set_glass,
            record_shortcut,
            settings_window
        ])
        .setup(setup)
        .build(context);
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
                app.state::<voice::TestSession>().cancel();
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
                pin::close_all();
                plugins::shutdown();
                if let Some(d) = app.try_state::<Desktop>() {
                    d.keys.lock().unwrap().take();
                }
            }
            _ => {}
        }),
    }
}
