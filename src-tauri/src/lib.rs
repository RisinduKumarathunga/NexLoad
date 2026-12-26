#[cfg(windows)]
#[allow(dead_code)]
mod native_protocol;
#[cfg(windows)]
#[allow(dead_code)]
mod native_pipe;
#[cfg(windows)]
mod browser_bridge;
#[cfg(windows)]
mod capture_verify;

mod drives;
mod engine;
mod http;
mod limiter;
mod models;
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
async fn get_settings(state: tauri::State<'_, Engine>) -> Result<Settings, String> {
    Ok(state.get_settings())
}

#[tauri::command]
async fn save_settings(
    settings: Settings,
    state: tauri::State<'_, Engine>,
) -> Result<Settings, String> {
    state.save_settings(settings).await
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
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        show_main_window(app);
    }));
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
            let engine = Engine::new(&handle).map_err(|error| -> Box<dyn std::error::Error> {
                error.into()
            })?;
            app.manage(engine.clone());
            engine.start();
            #[cfg(windows)]
            browser_bridge::start(engine.clone());
            build_tray(app)?;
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
            save_settings,
            set_download_limit,
            list_drives,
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
    }
}