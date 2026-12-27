// Windows-only smoke test. Uses a unique registry value and removes it before exit.
#[cfg(windows)]
fn main() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use tauri_plugin_autostart::ManagerExt;
    let name = format!("NexLoad.Autostart.Test.{}", std::process::id());
    let success = Arc::new(AtomicBool::new(false));
    let result = success.clone();
    let plugin = tauri_plugin_autostart::Builder::new()
        .app_name(&name)
        .arg("--autostart")
        .build();
    tauri::Builder::default().plugin(plugin).setup(move |app| {
        let manager = app.autolaunch();
        let enabled = manager.enable().is_ok() && manager.is_enabled().unwrap_or(false);
        let executable = std::env::current_exe().ok().map(|p| p.display().to_string());
        let quoted_command = executable.as_ref().is_some_and(|path| {
            ["HKCU", "HKLM"].iter().any(|root| {
                std::process::Command::new("reg.exe").args(["query",
                    &format!("{root}\\Software\\Microsoft\\Windows\\CurrentVersion\\Run"), "/v", &name])
                    .output().ok().filter(|out| out.status.success()).is_some_and(|out| {
                        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{path}\" --autostart"))
                    })
            })
        });
        let removed = manager.disable().is_ok() && !manager.is_enabled().unwrap_or(true);
        let ok = enabled && quoted_command && removed;
        println!("Plugin enabled: {enabled}; quoted startup command: {quoted_command}; removed: {removed}");
        result.store(ok, Ordering::SeqCst);
        app.handle().exit(if ok { 0 } else { 1 });
        Ok(())
    }).run(tauri::generate_context!()).expect("Tauri smoke test failed");
    if !success.load(Ordering::SeqCst) {
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows is required.");
}
