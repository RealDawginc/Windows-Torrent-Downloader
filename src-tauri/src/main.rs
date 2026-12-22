// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod default_app;
mod engine;
mod settings;
mod unpack;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use engine::{Engine, Extras, FileView, Installed, Preview, TorrentView};
use settings::Settings;
use tauri::{Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

type Res<T> = Result<T, String>;

fn text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

static MICA: OnceLock<bool> = OnceLock::new();

/// The Windows accent colour, as `#RRGGBB`.
#[tauri::command]
fn get_accent_color() -> String {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    UISettings::new()
        .and_then(|s| s.GetColorValue(UIColorType::Accent))
        .map(|c| format!("#{:02X}{:02X}{:02X}", c.R, c.G, c.B))
        .unwrap_or_else(|_| "#0067C0".into())
}

#[tauri::command]
fn has_mica() -> bool {
    MICA.get().copied().unwrap_or(false)
}

#[tauri::command]
fn torrents_list(engine: State<Engine>) -> Vec<TorrentView> {
    engine.list()
}

#[tauri::command]
fn torrent_files(engine: State<Engine>, id: String) -> Res<Vec<FileView>> {
    engine.files(&id).map_err(text)
}

#[tauri::command]
async fn torrent_preview(engine: State<'_, Engine>, source: String) -> Res<Preview> {
    engine.preview(source.trim()).await.map_err(text)
}

/// Gives back false, having done nothing, when files are already there and `overwrite` is off.
#[tauri::command]
async fn torrent_add(app: tauri::AppHandle, engine: State<'_, Engine>, id: String, folder: PathBuf, files: Vec<usize>, overwrite: bool) -> Res<bool> {
    let added = engine.add(&id, folder, files, overwrite).await.map_err(text)?;
    publish(&app);
    Ok(added)
}

#[tauri::command]
async fn torrent_pause(app: tauri::AppHandle, engine: State<'_, Engine>, id: String) -> Res<()> {
    engine.pause(&id).await.map_err(text)?;
    publish(&app);
    Ok(())
}

#[tauri::command]
async fn torrent_resume(app: tauri::AppHandle, engine: State<'_, Engine>, id: String) -> Res<()> {
    engine.resume(&id).await.map_err(text)?;
    publish(&app);
    Ok(())
}

#[tauri::command]
async fn torrent_remove(app: tauri::AppHandle, engine: State<'_, Engine>, id: String, delete_files: bool) -> Res<()> {
    let result = engine.remove(&id, delete_files).await.map_err(text);
    publish(&app);
    result
}

#[tauri::command]
fn torrent_open_folder(engine: State<Engine>, id: String) -> Res<()> {
    let path = engine.location(&id).map_err(text)?;
    if path.is_dir() {
        tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
    } else {
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn torrent_extras(engine: State<'_, Engine>, id: String) -> Res<Extras> {
    engine.extras(&id).map_err(text)
}

#[tauri::command]
async fn torrent_unpack(app: tauri::AppHandle, engine: State<'_, Engine>, id: String) -> Res<bool> {
    let result = engine.unpack(&id, || publish(&app)).await.map_err(text);
    publish(&app); // may all have happened since the last refresh
    result
}

#[tauri::command]
fn torrent_unpack_stop(engine: State<Engine>, id: String) {
    engine.stop_unpacking(&id);
}

#[tauri::command]
async fn torrent_setup(engine: State<'_, Engine>, id: String) -> Res<()> {
    let setup = engine.setup(&id).map_err(text)?;
    tauri::async_runtime::spawn_blocking(move || unpack::start_setup(&setup)).await.map_err(|e| e.to_string())?.map_err(text)
}

#[tauri::command]
async fn torrent_install(app: tauri::AppHandle, engine: State<'_, Engine>, id: String, folder: String) -> Res<Installed> {
    let result = engine.install(&id, folder.into(), || publish(&app)).await.map_err(text);
    publish(&app);
    result
}

#[tauri::command]
fn free_space(folder: PathBuf) -> Option<u64> {
    unpack::free_space(&folder)
}

#[tauri::command]
fn settings_get(engine: State<Engine>) -> Settings {
    engine.settings()
}

#[tauri::command]
fn settings_set(engine: State<Engine>, settings: Settings) -> Res<()> {
    engine.set_settings(settings).map_err(text)
}

/// Torrents Windows asked WTD to open, until the page picks them up.
#[derive(Default)]
struct ToOpen(Mutex<Vec<String>>);

#[tauri::command]
fn take_to_open(to_open: State<ToOpen>) -> Vec<String> {
    std::mem::take(&mut to_open.0.lock().unwrap())
}

#[tauri::command]
fn default_app_get() -> bool {
    default_app::is_default()
}

/// False when the user has to pick WTD in Windows Settings, which this opens.
#[tauri::command]
fn default_app_set() -> Res<bool> {
    let done = default_app::make_default().map_err(text)?;
    if !done {
        tauri_plugin_opener::open_url("ms-settings:defaultapps?registeredAppUser=WTD", None::<&str>).map_err(|e| e.to_string())?;
    }
    Ok(done)
}

fn publish(app: &tauri::AppHandle) {
    let _ = app.emit("torrents", &app.state::<Engine>().list());
}

/// Once a second: stops finished torrents from sharing (unless wanted), says what's new.
async fn watch(app: tauri::AppHandle) {
    loop {
        let engine = app.state::<Engine>();
        engine.stop_finished().await;
        let notes = engine.notes();
        if engine.settings().notifications {
            for (title, body) in notes {
                let _ = app.notification().builder().title(title).body(body).show();
            }
        }
        publish(&app);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Windows only shows notifications of apps it knows by name.
fn register_notifications(app: &tauri::App) -> anyhow::Result<()> {
    let icon = app.path().local_data_dir()?.join("WTD").join("icon.png");
    std::fs::write(&icon, include_bytes!("../icons/128x128.png"))?;
    let key = windows_registry::CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{}", app.config().identifier))?;
    key.set_string("DisplayName", "WTD")?;
    key.set_string("IconUri", icon.display().to_string())?;
    let handle = app.handle().clone();
    app.notification().on_action(move |_| bring_up(&handle))?;
    Ok(())
}

/// The icon beside the clock, for as long as WTD runs.
fn add_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let menu = MenuBuilder::new(app)
        .items(&[&item("open", "Open WTD")?, &item("pause", "Pause all")?, &item("resume", "Resume all")?])
        .separator()
        .item(&item("quit", "Quit")?)
        .build()?;
    let mut tray = TrayIconBuilder::new().tooltip("WTD").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_tray_icon_event(|tray, event| {
        if matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            bring_up(tray.app_handle());
        }
    })
    .on_menu_event(|app, event| drop(tauri::async_runtime::spawn(tray_chosen(app.clone(), event.id().0.clone()))))
    .build(app)?;
    Ok(())
}

async fn tray_chosen(app: tauri::AppHandle, id: String) {
    let engine = app.state::<Engine>();
    match id.as_str() {
        "pause" => engine.pause_all().await,
        "resume" => engine.resume_all().await,
        "quit" => {
            engine.stop().await;
            app.exit(0);
        }
        _ => bring_up(&app),
    }
    publish(&app);
}

fn bring_up(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn start_engine(app: &tauri::App) -> anyhow::Result<Engine> {
    let data = app.path().local_data_dir()?.join("WTD");
    let downloads = app.path().download_dir()?;
    tauri::async_runtime::block_on(Engine::start(data, downloads))
}

/// There is no window to show it in yet.
fn show_fatal(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    unsafe { MessageBoxW(None, &windows::core::HSTRING::from(message), windows::core::w!("WTD"), MB_ICONERROR) };
}

fn main() {
    // Works while WTD is open, and without a window. Exit code 1: the user has to choose in Windows Settings.
    if std::env::args().nth(1).as_deref() == Some("--make-default") {
        std::process::exit(if default_app_set() == Ok(true) { 0 } else { 1 });
    }
    tauri::Builder::default()
        // First, per the plugin docs: a second copy must not use the same files.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            app.state::<ToOpen>().0.lock().unwrap().extend(default_app::torrents_in(&args));
            let _ = app.emit("to-open", ());
            bring_up(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(ToOpen(Mutex::new(default_app::torrents_in(&std::env::args().collect::<Vec<_>>()))))
        .setup(|app| {
            let window = app.get_webview_window("main").expect("main window");
            let _ = MICA.set(window_vibrancy::apply_mica(&window, None).is_ok());
            match start_engine(app) {
                Ok(engine) => app.manage(engine),
                Err(e) => {
                    show_fatal(&format!("WTD couldn't start.\n\n{e:#}"));
                    std::process::exit(1);
                }
            };
            if let Err(e) = register_notifications(app) {
                eprintln!("no notifications: {e:#}"); // everything else still works
            }
            add_tray(app)?;
            tauri::async_runtime::spawn(watch(app.handle().clone()));
            Ok(())
        })
        .on_window_event(|window, event| {
            let engine = window.state::<Engine>();
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } if engine.is_busy() => {
                    api.prevent_close();
                    let _ = window.hide(); // the icon beside the clock brings it back
                }
                tauri::WindowEvent::Destroyed => tauri::async_runtime::block_on(engine.stop()),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_accent_color,
            has_mica,
            torrents_list,
            torrent_files,
            torrent_preview,
            torrent_add,
            torrent_pause,
            torrent_resume,
            torrent_remove,
            torrent_open_folder,
            torrent_extras,
            torrent_unpack,
            torrent_unpack_stop,
            torrent_setup,
            torrent_install,
            free_space,
            take_to_open,
            default_app_get,
            default_app_set,
            settings_get,
            settings_set,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WTD");
}
