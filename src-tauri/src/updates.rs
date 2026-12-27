use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    repository: String,

}

fn valid_repository(repo: &str) -> bool {
    let parts: Vec<_> = repo.split('/').collect();
    parts.len() == 2 && parts.iter().all(|part| !part.is_empty() && *part != "." && *part != ".." &&
        part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.'))
}

#[cfg(windows)]
#[derive(Default)]
pub struct UpdateState(pub Mutex<Option<tauri_plugin_updater::Update>>);
#[cfg(not(windows))]
#[derive(Default)]
pub struct UpdateState(pub Mutex<Option<()>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    configured: bool,
    version: Option<String>,
    notes: Option<String>,
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle, state: tauri::State<'_, UpdateState>) -> Result<UpdateInfo, String> {
    let channel: Channel = serde_json::from_str(include_str!("../update-channel.json"))
        .map_err(|e| format!("Invalid update channel: {e}"))?;
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
        .map_err(|e| format!("Invalid app configuration: {e}"))?;
    let public_key = config["plugins"]["updater"]["pubkey"].as_str().unwrap_or("").trim();
    if !valid_repository(&channel.repository) || public_key.is_empty() {
        return Ok(UpdateInfo { configured: false, version: None, notes: None });
    }
    #[cfg(windows)]
    {
        use tauri_plugin_updater::UpdaterExt;
        let mut pending = state.0.lock().await;
        let endpoint = format!("https://github.com/{}/releases/latest/download/latest.json", channel.repository)
            .parse().map_err(|e| format!("Invalid update endpoint: {e}"))?;
        let updater = app.updater_builder().pubkey(public_key)
            .endpoints(vec![endpoint]).map_err(|e| e.to_string())?
            .timeout(std::time::Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
        let update = updater.check().await.map_err(|e| format!("Update check failed: {e}"))?;
        if let Some(ref candidate) = update {
            let prefix = format!("https://github.com/{}/releases/download/", channel.repository);
            if !candidate.download_url.as_str().starts_with(&prefix) {
                return Err("The update package is outside the configured GitHub repository.".into());
            }
        }
        let info = UpdateInfo { configured: true, version: update.as_ref().map(|u| u.version.clone()),
            notes: update.as_ref().and_then(|u| u.body.clone()) };
        *pending = update;
        Ok(info)
    }
    #[cfg(not(windows))]
    { let _ = (app, state); Ok(UpdateInfo { configured: false, version: None, notes: None }) }
}

#[tauri::command]
pub async fn install_update(state: tauri::State<'_, UpdateState>, engine: tauri::State<'_, crate::engine::Engine>) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut pending = state.0.lock().await;
        let update = pending.as_ref().ok_or("Check for an update first.")?.clone();
        // The official plugin verifies the signature before returning these bytes.
        let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| format!("Update download failed: {e}"))?;
        engine.begin_update()?;
        engine.save_on_exit();
        let result = update.install(bytes).map_err(|e| format!("Update installation failed: {e}"));
        if result.is_err() { engine.end_update(); }
        if result.is_ok() { *pending = None; }
        result
    }
    #[cfg(not(windows))]
    { let _ = (state, engine); Err("Updates are available on Windows.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repository_cannot_inject_an_endpoint() {
        assert!(valid_repository("owner/NexLoad"));
        for repo in ["", "../repo", "owner/repo?x", "https://example.com", "owner/repo/path"] {
            assert!(!valid_repository(repo));
        }
    }
}
