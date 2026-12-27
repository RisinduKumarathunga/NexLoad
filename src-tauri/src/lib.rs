#[allow(dead_code)]
mod native_protocol;
#[cfg(windows)]
#[allow(dead_code)]
mod native_pipe;
#[cfg(windows)]
mod browser_bridge;
#[cfg(windows)]
mod capture_verify;

mod browser_http;
mod drives;
mod engine;
mod http;
mod limiter;
mod models;
mod startup;
mod file_tools;
mod clipboard;
mod updates;
mod storage;
mod transfer;
#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod transfer_tests;

use engine::Engine;
use models::{Download, DownloadSnapshot, Drive, Settings};
use tauri::Manager;
use tauri::{menu::{Menu, MenuItem}, tray::TrayIconBuilder, WindowEvent};

#[tauri::command]
async fn list_downloads(state: tauri::State<'_, Engine>) -> Result<DownloadSnapshot, String> {
    Ok(state.list_downloads())
}

#[tauri::command]
async fn add_download(
    url: String,
    file_name: Option<String>,
    state: tauri::State<'_, Engine>,
) -> Result<Download, String> {
    state.add_download(url, file_name).await
}

#[tauri::command]
async fn pause_downloads(
    ids: Vec<String>,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    state.pause(ids).await
}

#[tauri::command]
async fn resume_downloads(
    ids: Vec<String>,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    state.resume(ids).await
}

#[tauri::command]
async fn remove_downloads(
    ids: Vec<String>,
    delete_files: bool,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    state.remove(ids, delete_files).await
}

#[tauri::command]
async fn get_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
) -> Result<Settings, String> {
    let mut settings = state.get_settings();
    if let Some(enabled) = startup::read(&app).enabled {
        settings.start_with_system = enabled;
    }
    Ok(settings)
}

#[tauri::command]
async fn get_startup_state(
    app: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
) -> Result<startup::StartupState, String> {
    let mut result = startup::read(&app);
    if let Some(actual) = result.enabled {
        let saved = state.get_settings();
        if actual != saved.start_with_system || !saved.autostart_initialized {
            if let Err(error) = state.record_autostart(actual).await {
                result.error = Some(error);
            }
        }
    }
    Ok(result)
}

#[tauri::command]
async fn set_startup_state(
    app: tauri::AppHandle,
    enabled: bool,
    state: tauri::State<'_, Engine>,
) -> Result<startup::StartupState, String> {
    let mut result = startup::set(&app, enabled);
    if let Some(actual) = result.enabled {
        if let Err(error) = state.record_autostart(actual).await {
            result.error = Some(match result.error {
                Some(previous) => format!("{previous} {error}"),
                None => error,
            });
        }
    }
    Ok(result)
}

#[tauri::command]
async fn save_settings(
    settings: Settings,
    app: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
) -> Result<Settings, String> {
    // Startup is changed immediately through the OS-backed command.
    let current = state.get_settings();
    let mut settings = settings;
    settings.start_with_system = startup::read(&app)
        .enabled
        .unwrap_or(current.start_with_system);
    settings.autostart_initialized = current.autostart_initialized;
    state.save_settings(settings).await
}

#[tauri::command]
fn clipboard_file_link(state: tauri::State<'_, Engine>) -> Option<String> {
    if !state.get_settings().clipboard_monitor { return None; }
    clipboard::file_link()
}

#[tauri::command]
async fn scan_download_defender(id: String, state: tauri::State<'_, Engine>) -> Result<file_tools::ScanResult, String> {
    let (_, path) = state.completed_file(&id)?;
    tauri::async_runtime::spawn_blocking(move || file_tools::scan_defender(&path))
        .await.map_err(|e| format!("Scan task failed: {e}"))
}

#[tauri::command]
async fn download_sha256(id: String, state: tauri::State<'_, Engine>) -> Result<String, String> {
    let (_, path) = state.completed_file(&id)?;
    tauri::async_runtime::spawn_blocking(move || file_tools::sha256(&path)
        .map_err(|e| format!("Could not hash the file: {e}")))
        .await.map_err(|e| format!("Hash task failed: {e}"))?
}

#[tauri::command]
async fn set_download_limit(
    bytes_per_second: u64,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    state.set_download_limit(bytes_per_second).await
}

#[tauri::command]
async fn list_drives(state: tauri::State<'_, Engine>) -> Result<Vec<Drive>, String> {
    let engine = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || engine.list_drives())
        .await
        .map_err(|error| format!("Could not list drives: {error}"))
}

/// Open a completed download with the system's default application.
///
/// The opener plugin is only called from Rust with a path that was resolved from the
/// download record, so the webview never gets generic "open any path" permission.
#[tauri::command]
async fn open_download_file(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    let (file_name, path) = state.completed_file(&id)?;
    let open_name = file_name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        app.opener()
            .open_path(path.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|error| format!("Could not open \"{open_name}\": {error}"))
    })
    .await
    .map_err(|error| format!("Could not open \"{file_name}\": {error}"))?
}

/// Show a completed download selected in the system file manager.
#[tauri::command]
async fn reveal_download_file(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, Engine>,
) -> Result<(), String> {
    let (file_name, path) = state.completed_file(&id)?;
    let reveal_name = file_name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_opener::OpenerExt;
        app.opener()
            .reveal_item_in_dir(&path)
            .map_err(|error| format!("Could not show \"{reveal_name}\" in its folder: {error}"))
    })
    .await
    .map_err(|error| format!("Could not show \"{file_name}\" in its folder: {error}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        if !startup::is_startup(args.iter()) {
            show_main_window(app);
        }
    }));
    #[cfg(windows)]
    let builder = builder.plugin(
        tauri_plugin_autostart::Builder::new()
            .app_name("NexLoad")
            .arg(startup::STARTUP_ARG)
            .build(),
    );
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    let app = builder
        // Opening and revealing files is done from Rust in the commands above. The plugin's
        // JavaScript link handler is disabled and no `opener:*` permission is granted to the
        // webview, so it cannot call the plugin's commands directly.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let engine = Engine::new(&handle)
                .map_err(|error| -> Box<dyn std::error::Error> { error.into() })?;
            #[cfg(windows)]
            {
                let saved = engine.get_settings();
                // Older versions saved the choice without registering it.
                let result = if saved.autostart_initialized {
                    startup::read(&handle)
                } else {
                    startup::set(&handle, saved.start_with_system)
                };
                if let Some(actual) = result.enabled {
                    if !saved.autostart_initialized || actual != saved.start_with_system {
                        if let Err(error) =
                            tauri::async_runtime::block_on(engine.record_autostart(actual))
                        {
                            eprintln!("Could not save startup state: {error}");
                        }
                    }
                }
                if let Some(error) = result.error {
                    eprintln!("{error}");
                }
            }
            app.manage(updates::UpdateState::default());
            app.manage(engine.clone());
            engine.start();
            #[cfg(windows)]
            browser_bridge::start(engine.clone(), handle.clone());
            build_tray(app)?;
            if !cfg!(windows) || !startup::is_startup(std::env::args()) {
                show_main_window(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if let Err(error) = window.hide() {
                        eprintln!("Could not hide the main window: {error}");
                        let _ = window.show();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_downloads,
            add_download,
            pause_downloads,
            resume_downloads,
            remove_downloads,
            get_settings,
            get_startup_state,
            set_startup_state,
            save_settings,
            set_download_limit,
            list_drives,
            updates::check_update,
            updates::install_update,
            clipboard_file_link,
            scan_download_defender,
            download_sha256,
            open_download_file,
            reveal_download_file
        ])
        .build(tauri::generate_context!())
        .expect("error while building NexLoad");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            if let Some(engine) = app_handle.try_state::<Engine>() {
                engine.save_on_exit();
            }
        }
    });
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut tray = TrayIconBuilder::new().menu(&menu).tooltip("NexLoad");
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id().as_ref() {
        "show" => {
            show_main_window(app);
        }
        "quit" => {
            if let Some(engine) = app.try_state::<Engine>() {
                engine.save_on_exit();
            }
            app.exit(0);
        }
        _ => {}
    }).build(app)?;
    Ok(())
}
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        #[cfg(windows)]
        {
            let _ = app.run_on_main_thread(move || {
                use windows_sys::Win32::{
                    System::Threading::{AttachThreadInput, GetCurrentThreadId},
                    UI::WindowsAndMessaging::{BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, SetWindowPos, HWND_TOPMOST, HWND_NOTOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_NOACTIVATE},
                };
                if let Ok(handle) = window.hwnd() {
                    unsafe {
                        let hwnd = handle.0 as _;
                        let foreground = GetForegroundWindow();
                        let foreground_thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
                        let current_thread = GetCurrentThreadId();
                        let attached = foreground_thread != 0 && foreground_thread != current_thread
                            && AttachThreadInput(current_thread, foreground_thread, 1) != 0;
                        BringWindowToTop(hwnd);
                        SetForegroundWindow(hwnd);
                        if GetForegroundWindow() != hwnd {
                            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
                            SetForegroundWindow(hwnd);
                        }
                        if attached { AttachThreadInput(current_thread, foreground_thread, 0); }
                    }
                }
            });
        }
    }
}