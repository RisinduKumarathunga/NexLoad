//! Command-level tests for the engine: scheduling, pause/resume, retry, removal and
//! persistence, using the same local HTTP test server as the transfer tests.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::engine::{
    load_downloads_file, load_settings_file, promote_queued_locked, Engine, Shared, UiEvent,
};
use crate::models::{
    build_segments, Category, DownloadEntry, DownloadStatus, Settings, Validator,
};
use crate::transfer_tests::{
    get_entry, make_body, queued_entry, test_dir, test_shared, RangeBehavior, ServerState,
    TestServer,
};

fn make_engine(dir: &Path) -> (Engine, Arc<Shared>, mpsc::UnboundedReceiver<UiEvent>) {
    let (shared, events) = test_shared(dir);
    (
        Engine {
            shared: Arc::clone(&shared),
        },
        shared,
        events,
    )
}

async fn wait_until<F>(
    shared: &Arc<Shared>,
    id: &str,
    timeout: Duration,
    mut predicate: F,
) -> DownloadEntry
where
    F: FnMut(&DownloadEntry) -> bool,
{
    let started = Instant::now();
    loop {
        let entry = get_entry(shared, id);
        if predicate(&entry) {
            return entry;
        }
        if started.elapsed() > timeout {
            panic!(
                "timed out waiting for download {id}: status={:?}, downloaded={}, total={:?}, error={:?}",
                entry.status, entry.downloaded_bytes, entry.total_bytes, entry.error
            );
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn add_pause_resume_and_remove_flow() {
    let dir = test_dir("engine-flow");
    let body = make_body(3_000_000);
    let mut server_state = ServerState::new(body.clone(), RangeBehavior::Honor, Some("\"flow-v1\""));
    server_state.chunk_delay_ms = 12;
    server_state.chunk_size = 16 * 1024;
    let server = TestServer::start(server_state);
    let (engine, shared, mut events) = make_engine(&dir);

    // Invalid URLs are rejected before anything is queued.
    for bad in ["", "   ", "not a link", "ftp://example.com/file.bin"] {
        assert!(engine.add_download(bad.to_string(), None).await.is_err(), "accepted {bad:?}");
    }
    assert!(engine.list_downloads().downloads.is_empty());

    let added = engine.add_download(server.url("/flow.bin"), None).await.unwrap();
    assert_eq!(added.file_name, "flow.bin");
    assert_eq!(added.save_dir, dir.to_string_lossy());
    assert_eq!(added.category, Category::Other);
    assert_eq!(added.status, DownloadStatus::Downloading);
    let id = added.id.clone();

    wait_until(&shared, &id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Downloading
            && entry.downloaded_bytes >= 64_000
            && entry.downloaded_bytes + 500_000 < entry.total_bytes.unwrap_or(0)
    })
    .await;

    engine.pause(vec![id.clone()]).await.unwrap();
    let paused = get_entry(&shared, &id);
    assert_eq!(paused.status, DownloadStatus::Paused);
    assert_eq!(paused.run_id, 0);
    assert_eq!(paused.speed, 0);
    assert_eq!(paused.connections, 0);
    assert!(paused.error.is_none());
    assert!(paused.downloaded_bytes >= 64_000);
    assert!(paused.downloaded_bytes < body.len() as u64);
    assert_eq!(paused.segments.len(), 3);
    let paused_path = PathBuf::from(paused.file_path.as_ref().expect("partial file path"));
    assert_eq!(paused_path, dir.join("flow.bin"));
    assert!(paused_path.exists());
    let persisted: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(dir.join("downloads.json")).unwrap()).unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0]["status"], "paused");
    assert_eq!(persisted[0]["id"], id);

    engine.resume(vec![id.clone()]).await.unwrap();
    assert_eq!(get_entry(&shared, &id).status, DownloadStatus::Downloading);
    let completed = wait_until(&shared, &id, Duration::from_secs(10), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(completed.total_bytes, Some(body.len() as u64));
    assert_eq!(completed.downloaded_bytes, body.len() as u64);
    assert_eq!(completed.connections, 0);
    assert_eq!(completed.speed, 0);
    assert!(completed.error.is_none());
    assert_eq!(fs::read(&paused_path).unwrap(), body);

    // A second download with the same URL must not overwrite the first file.
    server.state.lock().unwrap().chunk_delay_ms = 0;
    let second = engine.add_download(server.url("/flow.bin"), None).await.unwrap();
    assert_ne!(second.id, id);
    let second_done = wait_until(&shared, &second.id, Duration::from_secs(10), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(second_done.file_name, "flow (1).bin");
    let second_path = dir.join("flow (1).bin");
    assert_eq!(
        second_done.file_path.as_deref(),
        Some(second_path.to_string_lossy().as_ref())
    );
    assert_eq!(fs::read(&second_path).unwrap(), body);
    assert_eq!(fs::read(&paused_path).unwrap(), body);

    // Delete with files removes only the selected download's file.
    engine.remove(vec![second.id.clone()], true).await.unwrap();
    assert!(!second_path.exists());
    assert!(paused_path.exists());
    assert!(shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .iter()
        .all(|entry| entry.id != second.id));

    // Delete without files keeps the downloaded file on disk.
    engine.remove(vec![id.clone()], false).await.unwrap();
    assert!(paused_path.exists());
    assert!(shared.inner.lock().unwrap().downloads.is_empty());
    let persisted: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(dir.join("downloads.json")).unwrap()).unwrap();
    assert!(persisted.is_empty());

    let mut last_revision = 0;
    let mut saw_paused_snapshot = false;
    let mut saw_completed_snapshot = false;
    while let Ok(event) = events.try_recv() {
        match event {
            UiEvent::Downloads(payload) => {
                assert!(payload.revision > last_revision);
                last_revision = payload.revision;
                if payload
                    .downloads
                    .iter()
                    .any(|item| item.id == id && item.status == DownloadStatus::Paused)
                {
                    saw_paused_snapshot = true;
                }
                if payload
                    .downloads
                    .iter()
                    .any(|item| item.id == id && item.status == DownloadStatus::Completed)
                {
                    saw_completed_snapshot = true;
                }
            }
            UiEvent::Progress(payload) => {
                assert!(payload.revision > last_revision);
                last_revision = payload.revision;
            }
            UiEvent::Notice(_) | UiEvent::CompletionNotification(_) => {}
        }
    }
    assert!(saw_paused_snapshot);
    assert!(saw_completed_snapshot);

    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_respects_max_concurrent_and_save_settings_promotes() {
    let dir = test_dir("engine-queue");
    let body = make_body(700_000);
    let mut server_state = ServerState::new(body.clone(), RangeBehavior::Honor, Some("\"q-v1\""));
    server_state.chunk_delay_ms = 15;
    server_state.chunk_size = 16 * 1024;
    let server = TestServer::start(server_state);
    let (engine, shared, _events) = make_engine(&dir);

    // Empty save folders are rejected.
    let mut invalid = engine.get_settings();
    invalid.save_dir = "   ".to_string();
    assert!(engine.save_settings(invalid).await.is_err());

    let mut settings = engine.get_settings();
    settings.max_concurrent = 1;
    settings.download_limit = 0;
    let saved = engine.save_settings(settings).await.unwrap();
    assert_eq!(saved.max_concurrent, 1);
    assert_eq!(saved.download_limit, 0);

    let first = engine.add_download(server.url("/q1.bin"), None).await.unwrap();
    let second = engine.add_download(server.url("/q2.bin"), None).await.unwrap();
    let third = engine.add_download(server.url("/q3.bin"), None).await.unwrap();

    let snapshot = engine.list_downloads();
    assert_eq!(snapshot.downloads.len(), 3);
    assert_eq!(
        snapshot
            .downloads
            .iter()
            .filter(|item| item.status == DownloadStatus::Downloading)
            .count(),
        1
    );
    assert_eq!(
        snapshot
            .downloads
            .iter()
            .filter(|item| item.status == DownloadStatus::Queued)
            .count(),
        2
    );
    assert_eq!(get_entry(&shared, &first.id).status, DownloadStatus::Downloading);
    assert_eq!(get_entry(&shared, &second.id).status, DownloadStatus::Queued);
    assert_eq!(get_entry(&shared, &third.id).status, DownloadStatus::Queued);

    // Pausing a queued entry keeps it out of the promotion pass.
    engine.pause(vec![second.id.clone()]).await.unwrap();
    assert_eq!(get_entry(&shared, &second.id).status, DownloadStatus::Paused);

    // Raising concurrency promotes only the queued entry.
    let mut next = engine.get_settings();
    next.max_concurrent = 3;
    next.download_limit = 0;
    let saved = engine.save_settings(next).await.unwrap();
    assert_eq!(saved.max_concurrent, 3);
    assert_eq!(get_entry(&shared, &first.id).status, DownloadStatus::Downloading);
    assert_eq!(get_entry(&shared, &second.id).status, DownloadStatus::Paused);
    assert_eq!(get_entry(&shared, &third.id).status, DownloadStatus::Downloading);

    for download in [&first, &third] {
        let done = wait_until(&shared, &download.id, Duration::from_secs(10), |entry| {
            entry.status == DownloadStatus::Completed
        })
        .await;
        assert_eq!(done.downloaded_bytes, body.len() as u64);
        assert_eq!(fs::read(dir.join(&done.file_name)).unwrap(), body);
    }
    assert_eq!(get_entry(&shared, &second.id).status, DownloadStatus::Paused);

    // Resuming the paused entry starts it now that slots are free.
    engine.resume(vec![second.id.clone()]).await.unwrap();
    let resumed = wait_until(&shared, &second.id, Duration::from_secs(10), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(resumed.file_name, "q2.bin");
    assert_eq!(resumed.downloaded_bytes, body.len() as u64);
    assert_eq!(fs::read(dir.join("q2.bin")).unwrap(), body);

    // The global speed limit is persisted with settings.
    engine.set_download_limit(123_456).await.unwrap();
    assert_eq!(engine.get_settings().download_limit, 123_456);
    let stored: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(stored["downloadLimit"].as_u64(), Some(123_456));
    assert_eq!(stored["maxConcurrent"].as_u64(), Some(3));

    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn failed_download_can_be_retried_with_resume() {
    let dir = test_dir("engine-retry");
    let body = make_body(120_000);
    let mut server_state = ServerState::new(body.clone(), RangeBehavior::Honor, Some("\"r-v1\""));
    server_state.force_status = Some(404);
    let server = TestServer::start(server_state);
    let (engine, shared, _events) = make_engine(&dir);

    let added = engine.add_download(server.url("/retry.bin"), None).await.unwrap();
    let failed = wait_until(&shared, &added.id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Error
    })
    .await;
    let message = failed.error.as_deref().unwrap_or("");
    assert!(message.contains("404"), "unexpected error: {message}");
    assert_eq!(failed.speed, 0);
    assert_eq!(failed.connections, 0);
    assert_eq!(failed.file_path, None);
    assert!(!dir.join("retry.bin").exists());

    // The server recovers; the UI's Resume button retries an errored row.
    server.state.lock().unwrap().force_status = None;
    engine.resume(vec![added.id.clone()]).await.unwrap();
    let completed = wait_until(&shared, &added.id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(completed.error, None);
    assert_eq!(completed.downloaded_bytes, body.len() as u64);
    assert_eq!(completed.total_bytes, Some(body.len() as u64));
    assert_eq!(fs::read(dir.join("retry.bin")).unwrap(), body);

    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn removing_active_download_cancels_worker_and_deletes_file() {
    let dir = test_dir("engine-remove-active");
    let body = make_body(3_000_000);
    let mut server_state = ServerState::new(body, RangeBehavior::Honor, Some("\"rm-v1\""));
    server_state.chunk_delay_ms = 15;
    server_state.chunk_size = 16 * 1024;
    let server = TestServer::start(server_state);
    let (engine, shared, _events) = make_engine(&dir);

    let added = engine.add_download(server.url("/active.bin"), None).await.unwrap();
    let active = wait_until(&shared, &added.id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Downloading
            && entry.file_path.is_some()
            && entry.downloaded_bytes >= 32_000
    })
    .await;
    let path = PathBuf::from(active.file_path.as_ref().unwrap());
    assert_eq!(path, dir.join("active.bin"));
    assert!(path.exists());

    engine.remove(vec![added.id.clone()], true).await.unwrap();
    assert!(shared.inner.lock().unwrap().downloads.is_empty());
    assert!(!path.exists(), "delete_files should remove the partial file");

    // Let any stale worker have a chance to (incorrectly) touch the entry or file again.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!path.exists());
    assert!(shared.inner.lock().unwrap().downloads.is_empty());
    let persisted: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(dir.join("downloads.json")).unwrap()).unwrap();
    assert!(persisted.is_empty());

    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn custom_file_name_is_sanitized_and_used() {
    let dir = test_dir("engine-custom-name");
    let body = make_body(40_000);
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::Honor,
        Some("\"name-v1\""),
    ));
    let (engine, shared, _events) = make_engine(&dir);

    let added = engine
        .add_download(server.url("/ignored.bin"), Some(" ..\\my:file?.txt ".to_string()))
        .await
        .unwrap();
    assert_eq!(added.file_name, ".._my_file_.txt");
    let completed = wait_until(&shared, &added.id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(completed.file_name, ".._my_file_.txt");
    assert_eq!(fs::read(dir.join(".._my_file_.txt")).unwrap(), body);

    // An explicit file name is respected even if Content-Disposition suggests another one.
    let mut state = server.state.lock().unwrap();
    state.disposition = Some("attachment; filename=\"server-name.bin\"".to_string());
    drop(state);
    let added = engine
        .add_download(server.url("/ignored.bin"), Some("chosen.txt".to_string()))
        .await
        .unwrap();
    let completed = wait_until(&shared, &added.id, Duration::from_secs(5), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(completed.file_name, "chosen.txt");
    assert_eq!(completed.category, Category::Documents);
    assert_eq!(fs::read(dir.join("chosen.txt")).unwrap(), body);

    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn restart_resumes_active_downloads_and_keeps_paused_ones_paused() {
    let dir = test_dir("engine-restart");
    let body = make_body(2_600_000);
    let total = body.len() as u64;
    let validator = Validator {
        etag: Some("\"restart-v1\"".into()),
        last_modified: None,
    };
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::Honor,
        Some("\"restart-v1\""),
    ));

    // Entry A was still Downloading when the app closed: multi-segment with partial data on disk.
    let a_path = dir.join("active.bin");
    let mut a_segments = build_segments(total);
    let partial_multi = 180_000u64;
    {
        let mut file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&a_path)
            .unwrap();
        for segment in &mut a_segments {
            segment.downloaded = partial_multi.min(segment.len());
            file.seek(SeekFrom::Start(segment.start)).unwrap();
            file.write_all(
                &body[segment.start as usize..(segment.start + segment.downloaded) as usize],
            )
            .unwrap();
        }
        file.flush().unwrap();
    }
    let a_downloaded: u64 = a_segments.iter().map(|segment| segment.downloaded).sum();
    let mut a = queued_entry("active", &server.url("/active.bin"), &dir, "active.bin");
    a.status = DownloadStatus::Downloading;
    a.total_bytes = Some(total);
    a.downloaded_bytes = a_downloaded;
    a.validator = Some(validator.clone());
    a.segments = a_segments;
    a.resumable = true;
    a.file_path = Some(a_path.to_string_lossy().into_owned());

    // Entry B was explicitly Paused when the app closed: single stream with partial data.
    let b_path = dir.join("paused.bin");
    let b_offset = 300_000u64;
    fs::write(&b_path, &body[..b_offset as usize]).unwrap();
    let mut b = queued_entry("paused", &server.url("/paused.bin"), &dir, "paused.bin");
    b.status = DownloadStatus::Paused;
    b.total_bytes = Some(total);
    b.downloaded_bytes = b_offset;
    b.validator = Some(validator.clone());
    b.resumable = true;
    b.file_path = Some(b_path.to_string_lossy().into_owned());

    let state_path = dir.join("downloads.json");
    fs::write(&state_path, serde_json::to_vec(&vec![a, b]).unwrap()).unwrap();

    // Simulate the next app launch: load the state file and auto-promote queued work.
    let (shared, _events) = test_shared(&dir);
    let loaded = load_downloads_file(&state_path);
    assert_eq!(loaded.len(), 2);
    assert_eq!(
        loaded[0].status,
        DownloadStatus::Queued,
        "work that was active at shutdown is queued again"
    );
    assert_eq!(
        loaded[1].status,
        DownloadStatus::Paused,
        "explicitly paused work must stay paused across restarts"
    );
    let active_id = loaded[0].id.clone();
    let paused_id = loaded[1].id.clone();
    {
        let mut inner = shared.inner.lock().unwrap();
        inner.downloads = loaded;
        assert!(promote_queued_locked(&shared, &mut inner));
    }
    let active_done = wait_until(&shared, &active_id, Duration::from_secs(10), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(active_done.downloaded_bytes, total);
    assert_eq!(active_done.file_name, "active.bin");
    assert_eq!(fs::read(&a_path).unwrap(), body);

    let still_paused = get_entry(&shared, &paused_id);
    assert_eq!(still_paused.status, DownloadStatus::Paused);
    assert_eq!(still_paused.downloaded_bytes, b_offset);
    assert_eq!(still_paused.connections, 0);
    assert_eq!(fs::read(&b_path).unwrap(), &body[..b_offset as usize]);

    // Pressing Resume afterwards continues from the saved offset instead of restarting.
    let engine = Engine {
        shared: Arc::clone(&shared),
    };
    engine.resume(vec![paused_id.clone()]).await.unwrap();
    let paused_done = wait_until(&shared, &paused_id, Duration::from_secs(10), |entry| {
        entry.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(paused_done.downloaded_bytes, total);
    assert_eq!(paused_done.file_name, "paused.bin");
    assert_eq!(fs::read(&b_path).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert!(
        st.requested_ranges.contains(&format!("bytes={b_offset}-")),
        "paused single-stream download did not resume from its offset: {:?}",
        st.requested_ranges
    );
    assert!(
        st.requested_ranges
            .iter()
            .any(|range| range != "bytes=0-0" && !range.ends_with('-')),
        "multi-segment download did not resume with range requests: {:?}",
        st.requested_ranges
    );
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_downloads_normalizes_transient_statuses_and_keeps_saved_fields() {
    let dir = test_dir("engine-load-downloads");
    let validator = Validator {
        etag: Some("\"v1\"".into()),
        last_modified: None,
    };
    let mut entries = Vec::new();

    let mut active = queued_entry("active", "https://example.com/a.bin", &dir, "a.bin");
    active.status = DownloadStatus::Downloading;
    active.speed = 1234;
    active.connections = 3;
    active.run_id = 7;
    active.sample_bytes = 10;
    active.sample_at = Some(Instant::now());
    active.error = Some("stale".into());
    active.total_bytes = Some(300);
    active.downloaded_bytes = 100;
    active.validator = Some(validator.clone());
    active.custom_file_name = true;
    active.file_path = Some(dir.join("a.bin").to_string_lossy().into_owned());
    active.segments = build_segments(300);
    active.segments[0].downloaded = 100;
    active.resumable = true;
    entries.push(active);

    let mut queued = queued_entry("queued", "https://example.com/q.bin", &dir, "q.bin");
    queued.status = DownloadStatus::Queued;
    queued.speed = 77;
    queued.connections = 1;
    queued.error = Some("old".into());
    entries.push(queued);

    let mut paused = queued_entry("paused", "https://example.com/p.bin", &dir, "p.bin");
    paused.status = DownloadStatus::Paused;
    paused.downloaded_bytes = 42;
    paused.total_bytes = Some(100);
    paused.file_path = Some(dir.join("p.bin").to_string_lossy().into_owned());
    entries.push(paused);

    let mut completed = queued_entry("done", "https://example.com/d.bin", &dir, "d.bin");
    completed.status = DownloadStatus::Completed;
    completed.total_bytes = Some(10);
    completed.downloaded_bytes = 10;
    entries.push(completed);

    let mut failed = queued_entry("failed", "https://example.com/e.bin", &dir, "e.bin");
    failed.status = DownloadStatus::Error;
    failed.error = Some("HTTP 404".into());
    failed.downloaded_bytes = 5;
    failed.total_bytes = Some(50);
    entries.push(failed);

    let path = dir.join("downloads.json");
    fs::write(&path, serde_json::to_vec_pretty(&entries).unwrap()).unwrap();
    let loaded = load_downloads_file(&path);
    assert_eq!(loaded.len(), 5);
    let statuses: Vec<DownloadStatus> = loaded.iter().map(|entry| entry.status).collect();
    assert_eq!(
        statuses,
        vec![
            DownloadStatus::Queued,
            DownloadStatus::Queued,
            DownloadStatus::Paused,
            DownloadStatus::Completed,
            DownloadStatus::Error,
        ]
    );
    for entry in &loaded {
        assert_eq!(entry.speed, 0);
        assert_eq!(entry.connections, 0);
        assert_eq!(entry.run_id, 0);
        assert!(entry.sample_at.is_none());
        assert_eq!(entry.sample_bytes, entry.downloaded_bytes);
    }
    assert_eq!(loaded[0].error, None);
    assert_eq!(loaded[1].error, None);
    assert_eq!(loaded[0].file_path, entries[0].file_path);
    assert_eq!(loaded[0].validator, Some(validator));
    assert_eq!(loaded[0].segments, entries[0].segments);
    assert_eq!(loaded[0].downloaded_bytes, 100);
    assert_eq!(loaded[0].total_bytes, Some(300));
    assert!(loaded[0].custom_file_name);
    assert!(loaded[0].resumable);
    assert_eq!(loaded[2].downloaded_bytes, 42);
    assert_eq!(loaded[3].total_bytes, Some(10));
    assert_eq!(loaded[4].error.as_deref(), Some("HTTP 404"));

    let corrupt = dir.join("broken.json");
    fs::write(&corrupt, b"{not json").unwrap();
    assert!(load_downloads_file(&corrupt).is_empty());
    assert!(dir.join("broken.json.corrupt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn completed_file_reports_missing_moved_and_unfinished_downloads() {
    let dir = test_dir("engine-completed-file");
    let (engine, shared, _events) = make_engine(&dir);
    let done_path = dir.join("done.bin");
    fs::write(&done_path, b"hello").unwrap();

    let mut done = queued_entry("done", "https://example.com/done.bin", &dir, "done.bin");
    done.status = DownloadStatus::Completed;
    done.file_path = Some(done_path.to_string_lossy().into_owned());
    done.downloaded_bytes = 5;
    done.total_bytes = Some(5);

    let mut no_path = queued_entry("no-path", "https://example.com/no.bin", &dir, "no.bin");
    no_path.status = DownloadStatus::Completed;

    let mut paused = queued_entry("paused", "https://example.com/paused.bin", &dir, "paused.bin");
    paused.status = DownloadStatus::Paused;
    paused.file_path = Some(dir.join("paused.bin").to_string_lossy().into_owned());

    let mut failed = queued_entry("failed", "https://example.com/failed.bin", &dir, "failed.bin");
    failed.status = DownloadStatus::Error;
    failed.file_path = Some(dir.join("failed.bin").to_string_lossy().into_owned());

    let mut active = queued_entry("active", "https://example.com/active.bin", &dir, "active.bin");
    active.status = DownloadStatus::Downloading;
    active.file_path = Some(dir.join("active.bin").to_string_lossy().into_owned());

    shared.inner.lock().unwrap().downloads = vec![done, no_path, paused, failed, active];

    let (name, resolved) = engine.completed_file("done").unwrap();
    assert_eq!(name, "done.bin");
    assert_eq!(resolved, done_path);

    assert!(engine.completed_file("unknown").unwrap_err().contains("no longer in the list"));
    assert!(engine.completed_file("no-path").unwrap_err().contains("No file was recorded"));
    assert!(engine.completed_file("paused").unwrap_err().contains("is paused"));
    assert!(engine.completed_file("failed").unwrap_err().contains("didn't finish"));
    assert!(engine.completed_file("active").unwrap_err().contains("still downloading"));

    // The file was moved or deleted after the download completed.
    fs::remove_file(&done_path).unwrap();
    let missing = engine.completed_file("done").unwrap_err();
    assert!(missing.contains("Couldn't find \"done.bin\""), "{missing}");
    assert!(missing.contains("moved or deleted"), "{missing}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_settings_normalizes_and_recovers_from_corrupt_files() {
    let dir = test_dir("engine-load-settings");
    let default_dir = dir.join("fallback").to_string_lossy().into_owned();

    // Missing file: defaults are returned without creating or backing up anything.
    let missing_path = dir.join("missing.json");
    let defaults = load_settings_file(&missing_path, default_dir.clone());
    assert_eq!(defaults.save_dir, default_dir);
    assert!(!missing_path.exists());
    assert!(!dir.join("missing.json.corrupt").exists());

    // Valid file: values are trimmed, concurrency clamped and unsupported display options fixed.
    let path = dir.join("settings.json");
    let mut raw = Settings::with_defaults(String::new());
    raw.save_dir = "  D:\\Downloads  ".into();
    raw.max_concurrent = 99;
    raw.download_limit = 4_096;
    raw.notify_on_complete = false;
    raw.auto_sort = false;
    raw.theme = "light".into();
    raw.language = "fr".into();
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let loaded = load_settings_file(&path, default_dir.clone());
    assert_eq!(loaded.save_dir, "D:\\Downloads");
    assert_eq!(loaded.max_concurrent, 10);
    assert_eq!(loaded.download_limit, 4_096);
    assert!(!loaded.notify_on_complete);
    assert!(!loaded.auto_sort);
    assert_eq!(loaded.theme, "dark");
    assert_eq!(loaded.language, "en");

    // A blank save folder is unusable, so the defaults are used instead.
    raw.save_dir = "   ".into();
    raw.max_concurrent = 2;
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let fallback = load_settings_file(&path, default_dir.clone());
    assert_eq!(fallback.save_dir, default_dir);
    assert_eq!(fallback.max_concurrent, 3);

    // Corrupt file: set aside and replaced by defaults.
    fs::write(&path, b"not json").unwrap();
    let recovered = load_settings_file(&path, default_dir.clone());
    assert_eq!(recovered.save_dir, default_dir);
    assert!(dir.join("settings.json.corrupt").exists());

    let _ = fs::remove_dir_all(&dir);
}


#[tokio::test]
async fn completion_notification_respects_setting() {
    for enabled in [false, true] {
        let dir = test_dir("completion-notification");
        let (_, shared, mut events) = make_engine(&dir);
        {
            let mut inner = shared.inner.lock().unwrap();
            inner.settings.notify_on_complete = enabled;
            let mut entry = queued_entry("notification", "https://example.com/file", &dir, "file.bin");
            entry.status = DownloadStatus::Downloading;
            entry.run_id = 1;
            inner.downloads.push(entry);
        }
        crate::engine::finish_worker(
            &shared,
            "notification",
            1,
            crate::engine::WorkerOutcome::Completed { total_bytes: 10 },
        ).await;
        let mut notifications = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let UiEvent::CompletionNotification(name) = event {
                notifications.push(name);
            }
        }
        assert_eq!(notifications, if enabled { vec!["file.bin".to_string()] } else { vec![] });
        let _ = fs::remove_dir_all(&dir);
    }
}