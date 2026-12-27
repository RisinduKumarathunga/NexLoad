use serde::Serialize;

pub const STARTUP_ARG: &str = "--autostart";

pub fn is_startup<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().any(|arg| arg.as_ref() == STARTUP_ARG)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupState {
    pub enabled: Option<bool>,
    pub error: Option<String>,
}

// Always read back the OS state, including after a failed write.
fn change_and_read(
    enabled: bool,
    change: impl FnOnce(bool) -> Result<(), String>,
    read: impl FnOnce() -> Result<bool, String>,
) -> StartupState {
    let change_error = change(enabled).err();
    match read() {
        Ok(actual) => StartupState {
            enabled: Some(actual),
            error: change_error.or_else(|| {
                (actual != enabled).then(|| "Windows did not apply the startup setting.".into())
            }),
        },
        Err(error) => StartupState {
            enabled: None,
            error: Some(
                change_error
                    .unwrap_or_else(|| format!("Could not read Windows startup state: {error}")),
            ),
        },
    }
}

#[cfg(windows)]
pub fn read(app: &tauri::AppHandle) -> StartupState {
    use tauri_plugin_autostart::ManagerExt;
    match app.autolaunch().is_enabled() {
        Ok(enabled) => StartupState {
            enabled: Some(enabled),
            error: None,
        },
        Err(error) => StartupState {
            enabled: None,
            error: Some(format!("Could not read Windows startup state: {error}")),
        },
    }
}

#[cfg(windows)]
pub fn set(app: &tauri::AppHandle, enabled: bool) -> StartupState {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    change_and_read(
        enabled,
        |value| {
            if value {
                manager.enable()
            } else {
                manager.disable()
            }
            .map_err(|e| format!("Could not change Windows startup: {e}"))
        },
        || manager.is_enabled().map_err(|e| e.to_string()),
    )
}

#[cfg(not(windows))]
pub fn read(_: &tauri::AppHandle) -> StartupState {
    StartupState {
        enabled: Some(false),
        error: Some("Windows startup is unavailable on this platform.".into()),
    }
}
#[cfg(not(windows))]
pub fn set(app: &tauri::AppHandle, _: bool) -> StartupState {
    read(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_startup_launches_are_hidden() {
        assert!(is_startup(["nexload.exe", "--autostart"]));
        assert!(!is_startup(["nexload.exe"]));
        assert!(!is_startup(["nexload.exe", "--other"]));
    }
    #[test]
    fn failed_write_reports_actual_state() {
        let state = change_and_read(true, |_| Err("Access denied".into()), || Ok(false));
        assert_eq!(state.enabled, Some(false));
        assert_eq!(state.error.as_deref(), Some("Access denied"));
        let state = change_and_read(false, |_| Ok(()), || Ok(true));
        assert_eq!(state.enabled, Some(true));
        assert!(state.error.is_some());
    }
    #[test]
    fn failed_read_does_not_claim_a_state() {
        let state = change_and_read(true, |_| Ok(()), || Err("Unavailable".into()));
        assert_eq!(state.enabled, None);
        assert!(state.error.is_some());
    }
}
