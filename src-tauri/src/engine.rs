use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Client;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::http;
use crate::limiter::SpeedLimiter;
use crate::models::{
    Category, Download, DownloadEntry, DownloadSnapshot, DownloadStatus, DownloadsPayload, Drive,
    NoticePayload, ProgressEvent, ProgressPayload, Settings,
};
use crate::storage;
use crate::transfer::run_task;

pub(crate) struct TaskSlot {
    pub(crate) generation: u64,
    pub(crate) cancel: CancellationToken,
    pub(crate) join: tauri::async_runtime::JoinHandle<()>,
}

pub(crate) struct Inner {
    pub(crate) update_installing: bool,
    pub(crate) revision: u64,
    pub(crate) next_run_id: u64,
    pub(crate) settings: Settings,
    pub(crate) downloads: Vec<DownloadEntry>,
    pub(crate) tasks: HashMap<String, TaskSlot>,
    /// Serialises workers that share the same download entry/file. A resumed or retried
    /// download waits here until any cancelled previous worker has fully stopped writing.
    pub(crate) worker_locks: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
}

pub(crate) enum UiEvent {
    Downloads(DownloadsPayload),
    Progress(ProgressPayload),
    Notice(NoticePayload),
    CompletionNotification(String),
}

pub(crate) struct Shared {
    pub(crate) inner: Mutex<Inner>,
    pub(crate) limiter: Arc<SpeedLimiter>,
    pub(crate) client: Client,
    pub(crate) event_tx: mpsc::UnboundedSender<UiEvent>,
    pub(crate) persist_lock: tokio::sync::Mutex<()>,
    pub(crate) dirty: AtomicBool,
    pub(crate) downloads_path: PathBuf,
    pub(crate) settings_path: PathBuf,
}

#[derive(Clone)]
pub struct Engine {
    pub(crate) shared: Arc<Shared>,
}

pub(crate) enum WorkerOutcome {
    Completed { total_bytes: u64 },
    Failed(String),
    Cancelled,
}

fn backup_corrupt_state(path: &Path) {
    let backup = path.with_extension("json.corrupt");
    let _ = fs::rename(path, backup);
}

pub(crate) fn load_settings_file(path: &Path, default_save_dir: String) -> Settings {
    match fs::read_to_string(path) {
        Ok(contents) => match serde_json::from_str::<Settings>(&contents) {
            Ok(settings) => {
                let normalized = settings.normalized();
                if normalized.save_dir.is_empty() {
                    Settings::with_defaults(default_save_dir).normalized()
                } else {
                    normalized
                }
            }
            Err(_) => {
                backup_corrupt_state(path);
                Settings::with_defaults(default_save_dir).normalized()
            }
        },
        Err(_) => Settings::with_defaults(default_save_dir).normalized(),
    }
}

pub(crate) fn load_downloads_file(path: &Path) -> Vec<DownloadEntry> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<DownloadEntry>>(&contents) {
        Ok(mut downloads) => {
            for entry in &mut downloads {
                entry.speed = 0;
                entry.connections = 0;
                entry.run_id = 0;
                entry.sample_at = None;
                if matches!(
                    entry.status,
                    DownloadStatus::Downloading | DownloadStatus::Queued
                ) {
                    entry.status = DownloadStatus::Queued;
                    entry.error = None;
                }
                entry.sample_bytes = entry.downloaded_bytes;
            }
            downloads
        }
        Err(_) => {
            backup_corrupt_state(path);
            Vec::new()
        }
    }
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(http::USER_AGENT)
        .connect_timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|error| format!("Could not initialise the HTTP client: {error}"))
}

pub(crate) fn emit_downloads_locked(shared: &Shared, inner: &mut Inner) {
    inner.revision = inner.revision.saturating_add(1);
    let payload = DownloadsPayload {
        revision: inner.revision,
        downloads: inner.downloads.iter().map(DownloadEntry::to_public).collect(),
    };
    let _ = shared.event_tx.send(UiEvent::Downloads(payload));
}

pub(crate) fn send_notice(shared: &Shared, kind: &'static str, text: String) {
    let _ = shared.event_tx.send(UiEvent::Notice(NoticePayload { kind, text }));
}

fn spawn_worker(shared: &Arc<Shared>, inner: &mut Inner, index: usize) -> bool {
    let active = inner
        .downloads
        .iter()
        .filter(|entry| entry.status == DownloadStatus::Downloading)
        .count();
    if active >= inner.settings.max_concurrent.max(1) as usize {
        return false;
    }
    let Some(index) = inner.downloads.iter().skip(index).position(|entry| entry.status == DownloadStatus::Queued).map(|offset| offset + index) else {
        return false;
    };

    inner.next_run_id = inner.next_run_id.saturating_add(1).max(1);
    let generation = inner.next_run_id;
    let id = inner.downloads[index].id.clone();
    {
        let entry = &mut inner.downloads[index];
        entry.status = DownloadStatus::Downloading;
        entry.run_id = generation;
        entry.speed = 0;
        entry.connections = 0;
        entry.error = None;
        entry.sample_bytes = entry.downloaded_bytes;
        entry.sample_at = Some(Instant::now());
    }

    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let task_shared = Arc::clone(shared);
    let task_id = id.clone();
    let worker_lock = inner
        .worker_locks
        .entry(id.clone())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone();
    let join = tauri::async_runtime::spawn(async move {
        run_task(task_shared, task_id, generation, task_cancel, worker_lock).await;
    });
    let slot = TaskSlot {
        generation,
        cancel,
        join,
    };
    if let Some(previous) = inner.tasks.insert(id, slot) {
        previous.cancel.cancel();
    }
    true
}

/// Cancel every task, then wait briefly for workers to unwind. A worker that refuses
/// to stop within the grace period is aborted so it cannot stall queue promotion.
pub(crate) async fn stop_tasks(slots: Vec<TaskSlot>) {
    for slot in &slots {
        slot.cancel.cancel();
    }
    for slot in slots {
        let mut join = slot.join;
        if tokio::time::timeout(Duration::from_secs(5), &mut join)
            .await
            .is_err()
        {
            join.abort();
            let _ = tokio::time::timeout(Duration::from_secs(1), join).await;
        }
    }
}

/// Fill free download slots with queued entries. Returns true if anything was promoted.
pub(crate) fn promote_queued_locked(shared: &Arc<Shared>, inner: &mut Inner) -> bool {
    let mut changed = false;
    loop {
        let active = inner
            .downloads
            .iter()
            .filter(|entry| entry.status == DownloadStatus::Downloading)
            .count();
        if active >= inner.settings.max_concurrent.max(1) as usize {
            break;
        }
        let Some(index) = inner
            .downloads
            .iter()
            .position(|entry| entry.status == DownloadStatus::Queued)
        else {
            break;
        };
        if !spawn_worker(shared, inner, index) {
            break;
        }
        changed = true;
    }
    changed
}

fn validate_download_url(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err("Enter a download link.".to_string());
    }
    let parsed = reqwest::Url::parse(value).map_err(|_| "That doesn't look like a valid link.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http:// and https:// links are supported.".to_string());
    }
    if parsed.host_str().is_none() {
        return Err("That link is missing a host name.".to_string());
    }
    Ok(parsed.to_string())
}

pub(crate) async fn persist_downloads(shared: &Arc<Shared>) -> Result<(), String> {
    let _guard = shared.persist_lock.lock().await;
    let data = {
        let inner = shared.inner.lock().unwrap();
        serde_json::to_vec_pretty(&inner.downloads)
            .map_err(|error| format!("Could not encode download state: {error}"))?
    };
    storage::atomic_write_async(&shared.downloads_path, &data)
        .await
        .map_err(|error| format!("Could not write download state: {error}"))
}

async fn persist_settings(shared: &Arc<Shared>) -> Result<(), String> {
    let _guard = shared.persist_lock.lock().await;
    let data = {
        let inner = shared.inner.lock().unwrap();
        serde_json::to_vec_pretty(&inner.settings)
            .map_err(|error| format!("Could not encode settings: {error}"))?
    };
    storage::atomic_write_async(&shared.settings_path, &data)
        .await
        .map_err(|error| format!("Could not write settings: {error}"))
}

pub(crate) async fn finish_worker(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    outcome: WorkerOutcome,
) {
    let changed;
    let mut notice: Option<(&'static str, String)> = None;

    {
        let mut inner = shared.inner.lock().unwrap();
        let belongs_to_us = inner
            .tasks
            .get(id)
            .is_some_and(|slot| slot.generation == generation);
        if belongs_to_us {
            inner.tasks.remove(id);
        }

        let Some(index) = inner.downloads.iter().position(|entry| entry.id == id) else {
            return;
        };
        if inner.downloads[index].run_id != generation {
            return;
        }

        match outcome {
            WorkerOutcome::Completed { total_bytes } => {
                let file_name = {
                    let entry = &mut inner.downloads[index];
                    entry.status = DownloadStatus::Completed;
                    entry.total_bytes = Some(total_bytes);
                    entry.downloaded_bytes = total_bytes;
                    entry.speed = 0;
                    entry.connections = 0;
                    entry.error = None;
                    entry.run_id = 0;
                    entry.sample_at = None;
                    entry.file_name.clone()
                };
                changed = true;
                promote_queued_locked(shared, &mut inner);
                emit_downloads_locked(shared, &mut inner);
                if inner.settings.notify_on_complete {
                    notice = Some(("info", format!("{file_name} finished downloading.")));
                    let _ = shared.event_tx.send(UiEvent::CompletionNotification(file_name));
                }
            }
            WorkerOutcome::Failed(message) => {
                let file_name = {
                    let entry = &mut inner.downloads[index];
                    entry.status = DownloadStatus::Error;
                    entry.speed = 0;
                    entry.connections = 0;
                    entry.error = Some(message.clone());
                    entry.run_id = 0;
                    entry.sample_at = None;
                    entry.file_name.clone()
                };
                changed = true;
                promote_queued_locked(shared, &mut inner);
                emit_downloads_locked(shared, &mut inner);
                notice = Some(("error", format!("{file_name} failed: {message}")));
            }
            WorkerOutcome::Cancelled => {
                let entry = &mut inner.downloads[index];
                entry.status = DownloadStatus::Error;
                entry.speed = 0;
                entry.connections = 0;
                entry.error = Some("Download was interrupted.".to_string());
                entry.run_id = 0;
                entry.sample_at = None;
                changed = true;
                promote_queued_locked(shared, &mut inner);
                emit_downloads_locked(shared, &mut inner);
            }
        }
        if let Some((kind, text)) = notice {
            send_notice(shared, kind, text);
        }
    }

    if changed {
        if let Err(error) = persist_downloads(shared).await {
            send_notice(shared, "error", format!("Could not save download state: {error}"));
        }
    }
}

async fn ticker_loop(shared: Arc<Shared>) {
    let mut interval = tokio::time::interval(Duration::from_millis(250));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick: u32 = 0;

    loop {
        interval.tick().await;
        tick = tick.wrapping_add(1);

        let has_active;
        {
            let mut inner = shared.inner.lock().unwrap();
            let now = Instant::now();
            let mut items: Vec<ProgressEvent> = Vec::new();
            let mut active = false;
            let mut progressed = false;

            for entry in &mut inner.downloads {
                if entry.status == DownloadStatus::Downloading {
                    active = true;
                    match entry.sample_at {
                        Some(previous) => {
                            let dt = now.saturating_duration_since(previous).as_secs_f64();
                            if dt > 0.02 {
                                let delta = entry.downloaded_bytes.saturating_sub(entry.sample_bytes);
                                let instant = delta as f64 / dt;
                                let old = entry.speed as f64;
                                let smoothed = if old <= 0.0 {
                                    instant
                                } else {
                                    old * 0.45 + instant * 0.55
                                };
                                entry.speed = smoothed.max(0.0).round() as u64;
                                entry.sample_bytes = entry.downloaded_bytes;
                                entry.sample_at = Some(now);
                                if delta > 0 {
                                    progressed = true;
                                }
                            }
                        }
                        None => {
                            entry.sample_at = Some(now);
                            entry.sample_bytes = entry.downloaded_bytes;
                        }
                    }
                    items.push(entry.to_progress());
                } else {
                    entry.speed = 0;
                    entry.sample_at = None;
                }
            }
            has_active = active;
            if progressed {
                shared.dirty.store(true, Ordering::Release);
            }
            if !items.is_empty() {
                inner.revision = inner.revision.saturating_add(1);
                let payload = ProgressPayload {
                    revision: inner.revision,
                    items,
                };
                let _ = shared.event_tx.send(UiEvent::Progress(payload));
            }
        }

        if tick % 4 == 0 {
            let dirty = shared.dirty.swap(false, Ordering::AcqRel);
            if dirty || has_active {
                if let Err(error) = persist_downloads(&shared).await {
                    shared.dirty.store(true, Ordering::Release);
                    send_notice(&shared, "error", format!("Could not save download progress: {error}"));
                }
            }
        }
    }
}

impl Engine {
    pub fn new(app: &AppHandle) -> Result<Self, String> {
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| format!("Could not locate the app data folder: {error}"))?;
        fs::create_dir_all(&app_data_dir)
            .map_err(|error| format!("Could not create the app data folder: {error}"))?;
        let downloads_path = app_data_dir.join("downloads.json");
        let settings_path = app_data_dir.join("settings.json");

        let default_save_dir = app
            .path()
            .download_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| app_data_dir.to_string_lossy().into_owned());
        let settings = load_settings_file(&settings_path, default_save_dir);
        if !settings_path.exists() {
            if let Ok(data) = serde_json::to_vec_pretty(&settings) {
                let _ = storage::atomic_write_sync(&settings_path, &data);
            }
        }
        let downloads = load_downloads_file(&downloads_path);

        let client = build_http_client()?;
        let limiter = Arc::new(SpeedLimiter::new(settings.download_limit));
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<UiEvent>();

        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                update_installing: false,
                revision: 0,
                next_run_id: 0,
                settings,
                downloads,
                tasks: HashMap::new(),
                worker_locks: HashMap::new(),
            }),
            limiter,
            client,
            event_tx,
            persist_lock: tokio::sync::Mutex::new(()),
            dirty: AtomicBool::new(false),
            downloads_path,
            settings_path,
        });

        let app_for_events = app.clone();
        let _ = tauri::async_runtime::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                match event {
                    UiEvent::Downloads(payload) => {
                        let _ = app_for_events.emit("downloads-changed", payload);
                    }
                    UiEvent::Progress(payload) => {
                        let _ = app_for_events.emit("download-progress", payload);
                    }
                    UiEvent::CompletionNotification(file_name) => {
                        use tauri_plugin_notification::NotificationExt;
                        if let Err(error) = app_for_events.notification().builder()
                            .title("Download complete")
                            .body(format!("{file_name} finished downloading."))
                            .show()
                        {
                            eprintln!("Could not show completion notification: {error}");
                        }
                    }
                    UiEvent::Notice(payload) => {
                        let _ = app_for_events.emit("notice", payload);
                    }
                }
            }
        });

        let ticker_shared = Arc::clone(&shared);
        let _ = tauri::async_runtime::spawn(ticker_loop(ticker_shared));

        Ok(Self { shared })
    }

    /// Auto-resume work that was active when the previous session ended.
    pub fn start(&self) {
        {
            let mut inner = self.shared.inner.lock().unwrap();
            let promoted = promote_queued_locked(&self.shared, &mut inner);
            if promoted {
                emit_downloads_locked(&self.shared, &mut inner);
            }
        }
        if let Ok(snapshot) = {
            let inner = self.shared.inner.lock().unwrap();
            serde_json::to_vec_pretty(&inner.downloads)
                .map_err(|error| error.to_string())
        } {
            let _ = storage::atomic_write_sync(&self.shared.downloads_path, &snapshot);
        }
    }

    /// Persist the latest in-memory checkpoint synchronously during application exit.
    pub fn save_on_exit(&self) {
        if let Ok(inner) = self.shared.inner.lock() {
            if let Ok(data) = serde_json::to_vec_pretty(&inner.downloads) {
                let _ = storage::atomic_write_sync(&self.shared.downloads_path, &data);
            }
            if let Ok(data) = serde_json::to_vec_pretty(&inner.settings) {
                let _ = storage::atomic_write_sync(&self.shared.settings_path, &data);
            }
        }
    }

    pub fn list_downloads(&self) -> DownloadSnapshot {
        let inner = self.shared.inner.lock().unwrap();
        DownloadSnapshot {
            revision: inner.revision,
            downloads: inner.downloads.iter().map(DownloadEntry::to_public).collect(),
        }
    }

    /// Resolve a completed download to the file on disk. Rejects entries that are not
    /// completed and files that have since been moved or deleted, with a clear message.
    pub(crate) fn completed_file(&self, id: &str) -> Result<(String, PathBuf), String> {
        let (file_name, raw_path, status) = {
            let inner = self.shared.inner.lock().unwrap();
            let entry = inner
                .downloads
                .iter()
                .find(|entry| entry.id == id)
                .ok_or_else(|| "That download is no longer in the list.".to_string())?;
            (entry.file_name.clone(), entry.file_path.clone(), entry.status)
        };
        match status {
            DownloadStatus::Completed => {}
            DownloadStatus::Paused => {
                return Err(format!(
                    "\"{file_name}\" is paused. Resume it to finish downloading first."
                ))
            }
            DownloadStatus::Error => {
                return Err(format!("\"{file_name}\" didn't finish downloading."))
            }
            DownloadStatus::Queued | DownloadStatus::Downloading => {
                return Err(format!("\"{file_name}\" is still downloading."))
            }
        }
        let Some(raw_path) = raw_path else {
            return Err(format!("No file was recorded for \"{file_name}\"."));
        };
        let path = PathBuf::from(raw_path);
        if !path.is_file() {
            return Err(format!(
                "Couldn't find \"{file_name}\" at {}. It may have been moved or deleted.",
                path.display()
            ));
        }
        Ok((file_name, path))
    }

    pub async fn add_download(
        &self,
        url: String,
        file_name: Option<String>,
    ) -> Result<Download, String> {
        self.add_download_with_id(url, file_name, Uuid::new_v4()).await
    }

    pub async fn add_download_with_id(
        &self,
        url: String,
        file_name: Option<String>,
        request_id: Uuid,
    ) -> Result<Download, String> {
        self.add_download_with_client(url, file_name, request_id, None).await
    }

    pub async fn add_download_with_client(
        &self, url: String, file_name: Option<String>, request_id: Uuid, browser_client: Option<Client>,
    ) -> Result<Download, String> {
        let url = validate_download_url(&url)?;
        let explicit = file_name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        let custom_file_name = explicit.is_some();
        let initial_name = match explicit {
            Some(name) => storage::sanitize_file_name(&name),
            None => storage::derive_file_name_from_url(&url),
        };

        let public;
        {
            let mut inner = self.shared.inner.lock().unwrap();
            if inner.update_installing { return Err("An update is being installed. Try again after restarting.".into()); }
            let id = request_id.to_string();
            if let Some(existing) = inner.downloads.iter().find(|entry| entry.id == id) {
                return if existing.url == url {
                    Ok(existing.to_public())
                } else {
                    Err("Download request ID already exists.".into())
                };
            }
            let entry = DownloadEntry {
                browser_client,
                id: id.clone(),
                url,
                file_name: initial_name.clone(),
                save_dir: inner.settings.save_dir.clone(),
                total_bytes: None,
                downloaded_bytes: 0,
                status: DownloadStatus::Queued,
                speed: 0,
                category: Category::for_file_name(&initial_name),
                connections: 0,
                resumable: false,
                error: None,
                created_at: storage::now_millis(),
                custom_file_name,
                file_path: None,
                validator: None,
                segments: Vec::new(),
                run_id: 0,
                sample_bytes: 0,
                sample_at: None,
            };
            inner.downloads.push(entry);
            promote_queued_locked(&self.shared, &mut inner);
            emit_downloads_locked(&self.shared, &mut inner);
            public = inner
                .downloads
                .iter()
                .find(|entry| entry.id == id)
                .map(DownloadEntry::to_public)
                .ok_or_else(|| "Could not add the download.".to_string())?;
        }
        self.shared.dirty.store(true, Ordering::Release);
        if let Err(error) = persist_downloads(&self.shared).await {
            send_notice(&self.shared, "error", format!("Could not save download state: {error}"));
        }
        Ok(public)
    }

    pub async fn pause(&self, ids: Vec<String>) -> Result<(), String> {
        let mut joins = Vec::new();
        let mut changed = false;
        {
            let mut inner = self.shared.inner.lock().unwrap();
            let mut seen = HashSet::new();
            for id in ids {
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Some(index) = inner.downloads.iter().position(|entry| entry.id == id) else {
                    continue;
                };
                let status = inner.downloads[index].status;
                match status {
                    DownloadStatus::Downloading => {
                        let entry = &mut inner.downloads[index];
                        entry.status = DownloadStatus::Paused;
                        entry.speed = 0;
                        entry.connections = 0;
                        entry.error = None;
                        entry.run_id = 0;
                        entry.sample_at = None;
                        if let Some(slot) = inner.tasks.remove(&id) {
                            joins.push(slot);
                        }
                        changed = true;
                    }
                    DownloadStatus::Queued => {
                        let entry = &mut inner.downloads[index];
                        entry.status = DownloadStatus::Paused;
                        entry.speed = 0;
                        entry.connections = 0;
                        entry.error = None;
                        changed = true;
                    }
                    _ => {}
                }
            }
            if changed {
                emit_downloads_locked(&self.shared, &mut inner);
            }
        }

        stop_tasks(joins).await;

        if changed {
            {
                let mut inner = self.shared.inner.lock().unwrap();
                if promote_queued_locked(&self.shared, &mut inner) {
                    emit_downloads_locked(&self.shared, &mut inner);
                }
            }
            if let Err(error) = persist_downloads(&self.shared).await {
                send_notice(&self.shared, "error", format!("Could not save download state: {error}"));
            }
        }
        Ok(())
    }

    pub async fn resume(&self, ids: Vec<String>) -> Result<(), String> {
        let mut changed = false;
        {
            let mut inner = self.shared.inner.lock().unwrap();
            if inner.update_installing { return Err("An update is being installed. Try again after restarting.".into()); }
            let mut seen = HashSet::new();
            for id in ids {
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Some(index) = inner.downloads.iter().position(|entry| entry.id == id) else {
                    continue;
                };
                let status = inner.downloads[index].status;
                if matches!(status, DownloadStatus::Paused | DownloadStatus::Error) {
                    let entry = &mut inner.downloads[index];
                    entry.status = DownloadStatus::Queued;
                    entry.error = None;
                    entry.speed = 0;
                    entry.connections = 0;
                    entry.run_id = 0;
                    entry.sample_at = None;
                    entry.sample_bytes = entry.downloaded_bytes;
                    changed = true;
                }
            }
            if changed {
                promote_queued_locked(&self.shared, &mut inner);
                emit_downloads_locked(&self.shared, &mut inner);
            }
        }
        if changed {
            if let Err(error) = persist_downloads(&self.shared).await {
                send_notice(&self.shared, "error", format!("Could not save download state: {error}"));
            }
        }
        Ok(())
    }

    pub async fn remove(&self, ids: Vec<String>, delete_files: bool) -> Result<(), String> {
        let mut joins = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        let mut changed = false;
        {
            let mut inner = self.shared.inner.lock().unwrap();
            let mut seen = HashSet::new();
            for id in ids {
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Some(index) = inner.downloads.iter().position(|entry| entry.id == id) else {
                    continue;
                };
                let entry = inner.downloads.remove(index);
                if let Some(slot) = inner.tasks.remove(&entry.id) {
                    joins.push(slot);
                }
                inner.worker_locks.remove(&entry.id);
                if delete_files {
                    if let Some(path) = entry.file_path {
                        files.push(PathBuf::from(path));
                    }
                }
                changed = true;
            }
            if changed {
                emit_downloads_locked(&self.shared, &mut inner);
            }
        }

        stop_tasks(joins).await;

        let mut delete_error: Option<String> = None;
        for path in files {
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    delete_error = Some(format!(
                        "Could not delete {}: {error}",
                        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    ));
                }
            }
        }

        if changed {
            {
                let mut inner = self.shared.inner.lock().unwrap();
                if promote_queued_locked(&self.shared, &mut inner) {
                    emit_downloads_locked(&self.shared, &mut inner);
                }
            }
            if let Err(error) = persist_downloads(&self.shared).await {
                send_notice(&self.shared, "error", format!("Could not save download state: {error}"));
            }
        }
        if let Some(error) = delete_error {
            return Err(error);
        }
        Ok(())
    }

    pub fn get_settings(&self) -> Settings {
        self.shared.inner.lock().unwrap().settings.clone()
    }

    // The same queue lock protects both admission and the installation gate.
    pub fn begin_update(&self) -> Result<(), String> {
        let mut inner = self.shared.inner.lock().unwrap();
        if inner.update_installing { return Err("An update is already being installed.".into()); }
        if inner.downloads.iter().any(|d| matches!(d.status, DownloadStatus::Queued | DownloadStatus::Downloading))
            || !inner.tasks.is_empty() || inner.worker_locks.values().any(|lock| lock.try_lock().is_err()) {
            return Err("Finish or pause active downloads before installing an update.".into());
        }
        inner.update_installing = true;
        Ok(())
    }

    pub fn end_update(&self) {
        self.shared.inner.lock().unwrap().update_installing = false;
    }

    pub async fn record_autostart(&self, enabled: bool) -> Result<(), String> {
        {
            let mut inner = self.shared.inner.lock().unwrap();
            inner.settings.start_with_system = enabled;
            inner.settings.autostart_initialized = true;
        }
        persist_settings(&self.shared).await
    }

    pub async fn save_settings(&self, next: Settings) -> Result<Settings, String> {
        let next = next.normalized();
        if next.save_dir.is_empty() {
            return Err("Choose a folder to save files to.".to_string());
        }
        let promoted;
        {
            let mut inner = self.shared.inner.lock().unwrap();
            inner.settings = next.clone();
            promoted = promote_queued_locked(&self.shared, &mut inner);
            if promoted {
                emit_downloads_locked(&self.shared, &mut inner);
            }
        }
        self.shared.limiter.set_limit(next.download_limit);
        persist_settings(&self.shared).await?;
        if promoted {
            let _ = persist_downloads(&self.shared).await;
        }
        Ok(next)
    }

    pub async fn set_download_limit(&self, bytes_per_second: u64) -> Result<(), String> {
        {
            let mut inner = self.shared.inner.lock().unwrap();
            inner.settings.download_limit = bytes_per_second;
        }
        self.shared.limiter.set_limit(bytes_per_second);
        persist_settings(&self.shared).await
    }

    pub fn list_drives(&self) -> Vec<Drive> {
        crate::drives::list_drives()
    }
}
