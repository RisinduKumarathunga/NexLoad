use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use futures_util::StreamExt;
use reqwest::header::{ACCEPT_ENCODING, IF_RANGE, RANGE};
use reqwest::{RequestBuilder, Response, StatusCode};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::engine::{
    emit_downloads_locked, finish_worker, persist_downloads, WorkerOutcome, Shared,
};
use crate::http::{self, ProbeInfo, TransferError};
use crate::models::{
    build_segments, downloaded_from_segments, segment_count, segments_are_valid, Category,
    DownloadEntry, DownloadStatus, Segment, Validator,
};
use crate::storage;

enum PlanAction {
    Complete,
    Single,
    Multi,
}

struct PreparedTransfer {
    file: tokio::fs::File,
    action: PlanAction,
    total_bytes: Option<u64>,
    downloaded_bytes: u64,
    validator: Option<Validator>,
    segments: Vec<Segment>,
    reset_file: bool,
}

struct OpenOutcome {
    path: PathBuf,
    reserved_name: Option<String>,
    file: std::fs::File,
    opened_existing: bool,
}

fn non_empty_validator(validator: Validator) -> Option<Validator> {
    if validator.is_empty() {
        None
    } else {
        Some(validator)
    }
}

fn validators_compatible(old: &Validator, new: &Validator) -> bool {
    if old.is_empty() {
        return true;
    }
    if let Some(old_etag) = &old.etag {
        if let Some(new_etag) = &new.etag {
            return old_etag == new_etag;
        }
        return match (&old.last_modified, &new.last_modified) {
            (Some(old_lm), Some(new_lm)) => old_lm == new_lm,
            _ => false,
        };
    }
    if let Some(old_lm) = &old.last_modified {
        if let Some(new_lm) = &new.last_modified {
            return old_lm == new_lm;
        }
        return false;
    }
    true
}

fn active_entry(shared: &Shared, id: &str, generation: u64) -> Option<DownloadEntry> {
    let inner = shared.inner.lock().unwrap();
    inner
        .downloads
        .iter()
        .find(|entry| {
            entry.id == id
                && entry.run_id == generation
                && entry.status == DownloadStatus::Downloading
        })
        .cloned()
}

fn is_active(shared: &Shared, id: &str, generation: u64) -> bool {
    let inner = shared.inner.lock().unwrap();
    inner.downloads.iter().any(|entry| {
        entry.id == id
            && entry.run_id == generation
            && entry.status == DownloadStatus::Downloading
    })
}

fn io_write_error(error: std::io::Error) -> TransferError {
    TransferError::Message(format!("Could not write the file: {error}"))
}

fn update_single_progress(shared: &Shared, id: &str, generation: u64, downloaded: u64) -> bool {
    let mut inner = shared.inner.lock().unwrap();
    let Some(entry) = inner.downloads.iter_mut().find(|entry| entry.id == id) else {
        return false;
    };
    if entry.run_id != generation || entry.status != DownloadStatus::Downloading {
        return false;
    }
    entry.downloaded_bytes = downloaded;
    shared.dirty.store(true, std::sync::atomic::Ordering::Release);
    true
}

fn update_segment_progress(
    shared: &Shared,
    id: &str,
    generation: u64,
    index: usize,
    downloaded: u64,
) -> bool {
    let mut inner = shared.inner.lock().unwrap();
    let Some(entry) = inner.downloads.iter_mut().find(|entry| entry.id == id) else {
        return false;
    };
    if entry.run_id != generation || entry.status != DownloadStatus::Downloading {
        return false;
    }
    let Some(segment) = entry.segments.get_mut(index) else {
        return false;
    };
    segment.downloaded = downloaded.min(segment.len());
    entry.downloaded_bytes = downloaded_from_segments(&entry.segments);
    shared.dirty.store(true, std::sync::atomic::Ordering::Release);
    true
}

pub(crate) async fn run_task(
    shared: Arc<Shared>,
    id: String,
    generation: u64,
    cancel: CancellationToken,
    worker_lock: Arc<tokio::sync::Mutex<()>>,
) {
    // Wait for any cancelled worker of the same entry to finish before touching its file.
    let _worker_guard = worker_lock.lock_owned().await;
    let outcome = match execute(&shared, &id, generation, &cancel).await {
        Ok(total_bytes) => WorkerOutcome::Completed { total_bytes },
        Err(TransferError::Cancelled) => WorkerOutcome::Cancelled,
        Err(error @ (TransferError::Message(_) | TransferError::Restart(_))) => {
            WorkerOutcome::Failed(error.message())
        }
    };
    finish_worker(&shared, &id, generation, outcome).await;
}

async fn execute(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    cancel: &CancellationToken,
) -> Result<u64, TransferError> {
    let snapshot = active_entry(shared, id, generation).ok_or(TransferError::Cancelled)?;
    let client = snapshot.browser_client.as_ref().unwrap_or(&shared.client);
    let probe = http::probe(client, &snapshot.url, cancel).await?;
    let prepared = match prepare_transfer(shared, id, generation, &snapshot, &probe).await? {
        Some(prepared) => prepared,
        None => return Err(TransferError::Cancelled),
    };

    let PreparedTransfer {
        mut file,
        action,
        total_bytes,
        downloaded_bytes,
        validator,
        segments,
        reset_file,
    } = prepared;

    if reset_file {
        file.set_len(0).await.map_err(io_write_error)?;
        file.seek(SeekFrom::Start(0)).await.map_err(io_write_error)?;
    }
    let _ = persist_downloads(shared).await;

    match action {
        PlanAction::Complete => {
            let total = total_bytes.unwrap_or(downloaded_bytes);
            file.flush().await.map_err(io_write_error)?;
            file.set_len(total).await.map_err(io_write_error)?;
            Ok(total)
        }
        PlanAction::Single => {
            let mut file = file;
            run_single_phase(
                shared,
                id,
                generation,
                &mut file,
                snapshot.url.clone(),
                downloaded_bytes,
                total_bytes,
                validator,
                probe.supports_ranges,
                cancel,
            )
            .await
        }
        PlanAction::Multi => {
            let total = total_bytes.unwrap_or(0);
            let file = Arc::new(tokio::sync::Mutex::new(file));
            match run_multi(
                shared,
                id,
                generation,
                Arc::clone(&file),
                snapshot.url.clone(),
                total,
                validator.clone(),
                segments,
                cancel,
            )
            .await
            {
                Ok(()) => {
                    {
                        let mut guard = file.lock().await;
                        guard.flush().await.map_err(io_write_error)?;
                        guard.set_len(total).await.map_err(io_write_error)?;
                    }
                    Ok(total)
                }
                Err(TransferError::Cancelled) => Err(TransferError::Cancelled),
                Err(TransferError::Message(message)) => Err(TransferError::Message(message)),
                Err(TransferError::Restart(_reason)) => {
                    // Range requests stopped working or the remote file changed. Reset only our
                    // reserved file and finish with a single full GET.
                    {
                        let mut guard = file.lock().await;
                        guard.set_len(0).await.map_err(io_write_error)?;
                        guard.seek(SeekFrom::Start(0)).await.map_err(io_write_error)?;
                    }
                    let still_active = {
                        let mut inner = shared.inner.lock().unwrap();
                        match inner.downloads.iter_mut().find(|entry| {
                            entry.id == id
                                && entry.run_id == generation
                                && entry.status == DownloadStatus::Downloading
                        }) {
                            Some(entry) => {
                                entry.downloaded_bytes = 0;
                                entry.segments.clear();
                                entry.resumable = false;
                                entry.connections = 1;
                                entry.validator = non_empty_validator(probe.validator.clone());
                                entry.total_bytes = probe.total_bytes;
                                entry.sample_bytes = 0;
                                entry.sample_at = Some(Instant::now());
                                emit_downloads_locked(shared, &mut inner);
                                true
                            }
                            None => false,
                        }
                    };
                    if !still_active {
                        return Err(TransferError::Cancelled);
                    }
                    shared
                        .dirty
                        .store(true, std::sync::atomic::Ordering::Release);
                    let _ = persist_downloads(shared).await;
                    let mut guard = file.lock().await;
                    run_single_phase(
                        shared,
                        id,
                        generation,
                        &mut guard,
                        snapshot.url.clone(),
                        0,
                        probe.total_bytes,
                        non_empty_validator(probe.validator.clone()),
                        false,
                        cancel,
                    )
                    .await
                }
            }
        }
    }
}

fn desired_file_name(entry: &DownloadEntry, probe: &ProbeInfo) -> String {
    if entry.custom_file_name {
        return storage::sanitize_file_name(&entry.file_name);
    }
    if let Some(name) = &probe.content_disposition_name {
        let sanitized = storage::sanitize_file_name(name);
        if !sanitized.is_empty() {
            return sanitized;
        }
    }
    let derived = storage::derive_file_name_from_url(&probe.final_url);
    if derived != "download" {
        derived
    } else {
        storage::sanitize_file_name(&entry.file_name)
    }
}

async fn open_or_reserve(
    existing_path: Option<PathBuf>,
    save_dir: PathBuf,
    desired_name: String,
) -> Result<OpenOutcome, TransferError> {
    tokio::task::spawn_blocking(move || -> Result<OpenOutcome, TransferError> {
        if let Some(path) = existing_path {
            match storage::open_reserved_file(&path) {
                Ok(file) => {
                    return Ok(OpenOutcome {
                        path,
                        reserved_name: None,
                        file,
                        opened_existing: true,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(TransferError::Message(format!(
                        "Could not open the partial download: {error}"
                    )));
                }
            }
        }
        let (path, name, file) = storage::reserve_unique_file(&save_dir, &desired_name)
            .map_err(|error| {
                TransferError::Message(format!("Could not create the download file: {error}"))
            })?;
        Ok(OpenOutcome {
            path,
            reserved_name: Some(name),
            file,
            opened_existing: false,
        })
    })
    .await
    .map_err(|error| TransferError::Message(format!("Could not prepare the download file: {error}")))?
}

async fn prepare_transfer(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    snapshot: &DownloadEntry,
    probe: &ProbeInfo,
) -> Result<Option<PreparedTransfer>, TransferError> {
    let desired = desired_file_name(snapshot, probe);
    let existing_path = snapshot.file_path.as_ref().map(PathBuf::from);
    let opened = open_or_reserve(existing_path, PathBuf::from(&snapshot.save_dir), desired).await?;
    let OpenOutcome {
        path,
        reserved_name,
        file: std_file,
        opened_existing,
    } = opened;
    let actual_name = reserved_name.unwrap_or_else(|| snapshot.file_name.clone());
    let file = tokio::fs::File::from_std(std_file);
    let file_len = file
        .metadata()
        .await
        .map_err(|error| TransferError::Message(format!("Could not inspect the download file: {error}")))?
        .len();
    let newly_reserved = !opened_existing;

    let total = probe.total_bytes;
    let had_progress =
        snapshot.downloaded_bytes > 0 || snapshot.segments.iter().any(|segment| segment.downloaded > 0);
    let mut keep_progress = false;
    let mut segments: Vec<Segment> = Vec::new();
    let mut downloaded: u64 = 0;

    if opened_existing && had_progress && probe.supports_ranges {
        let total_matches = matches!((snapshot.total_bytes, total), (Some(old), Some(new)) if old == new);
        let validator_matches = snapshot
            .validator
            .as_ref()
            .map(|old| validators_compatible(old, &probe.validator))
            .unwrap_or(true);
        if total_matches && validator_matches {
            if let Some(total) = total {
                if !snapshot.segments.is_empty() {
                    if segments_are_valid(&snapshot.segments, total) {
                        let highest = snapshot
                            .segments
                            .iter()
                            .filter(|segment| segment.downloaded > 0)
                            .map(|segment| segment.start.saturating_add(segment.downloaded))
                            .max()
                            .unwrap_or(0);
                        if file_len >= highest {
                            segments = snapshot.segments.clone();
                            downloaded = downloaded_from_segments(&segments);
                            keep_progress = true;
                        }
                    }
                } else if snapshot.downloaded_bytes <= total && file_len >= snapshot.downloaded_bytes {
                    downloaded = snapshot.downloaded_bytes;
                    keep_progress = true;
                }
            }
        }
    }

    let resumable;
    if keep_progress {
        resumable = true;
    } else {
        downloaded = 0;
        segments.clear();
        match total {
            Some(value) if value > 0 && probe.supports_ranges && segment_count(value) >= 2 => {
                segments = build_segments(value);
                resumable = true;
            }
            Some(value) => {
                resumable = probe.supports_ranges && value > 0;
            }
            None => {
                resumable = false;
            }
        }
    }

    let validator = if keep_progress {
        match &snapshot.validator {
            Some(old) if !old.is_empty() => Some(old.clone()),
            _ => non_empty_validator(probe.validator.clone()),
        }
    } else {
        non_empty_validator(probe.validator.clone())
    };

    let action = match total {
        Some(value) if downloaded >= value => PlanAction::Complete,
        Some(_) if !segments.is_empty() => PlanAction::Multi,
        _ => PlanAction::Single,
    };

    let committed = {
        let mut inner = shared.inner.lock().unwrap();
        match inner.downloads.iter_mut().find(|entry| {
            entry.id == id
                && entry.run_id == generation
                && entry.status == DownloadStatus::Downloading
        }) {
            Some(entry) => {
                entry.file_name = actual_name.clone();
                entry.category = Category::for_file_name(&actual_name);
                entry.file_path = Some(path.to_string_lossy().into_owned());
                entry.total_bytes = total;
                entry.downloaded_bytes = downloaded;
                entry.validator = validator.clone();
                entry.segments = segments.clone();
                entry.resumable = resumable;
                entry.connections = 0;
                entry.error = None;
                entry.sample_bytes = downloaded;
                entry.sample_at = Some(Instant::now());
                emit_downloads_locked(shared, &mut inner);
                true
            }
            None => false,
        }
    };
    if !committed {
        drop(file);
        if newly_reserved {
            let _ = tokio::fs::remove_file(&path).await;
        }
        return Ok(None);
    }
    shared
        .dirty
        .store(true, std::sync::atomic::Ordering::Release);

    Ok(Some(PreparedTransfer {
        file,
        action,
        total_bytes: total,
        downloaded_bytes: downloaded,
        validator,
        segments,
        reset_file: !keep_progress,
    }))
}

async fn send_request(
    request: RequestBuilder,
    cancel: &CancellationToken,
) -> Result<Response, TransferError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(TransferError::Cancelled),
        result = request.send() => result.map_err(|error| {
            TransferError::Message(http::network_error("The download request failed", error))
        }),
    }
}

async fn next_chunk(
    stream: &mut (impl futures_util::Stream<Item = reqwest::Result<bytes::Bytes>> + Unpin),
    cancel: &CancellationToken,
) -> Result<Option<bytes::Bytes>, TransferError> {
    let timed = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(TransferError::Cancelled),
        timed = tokio::time::timeout(http::READ_IDLE_TIMEOUT, stream.next()) => timed,
    };
    match timed {
        Err(_) => Err(TransferError::Message(
            "The connection stalled while downloading.".to_string(),
        )),
        Ok(None) => Ok(None),
        Ok(Some(Err(error))) => Err(TransferError::Message(http::network_error(
            "The download was interrupted",
            error,
        ))),
        Ok(Some(Ok(chunk))) => Ok(Some(chunk)),
    }
}

async fn run_single_phase(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    file: &mut tokio::fs::File,
    url: String,
    initial_offset: u64,
    total_hint: Option<u64>,
    validator: Option<Validator>,
    range_possible: bool,
    cancel: &CancellationToken,
) -> Result<u64, TransferError> {
    if initial_offset > 0 {
        match run_single_stream(
            shared,
            id,
            generation,
            file,
            &url,
            initial_offset,
            total_hint,
            validator,
            range_possible,
            cancel,
        )
        .await
        {
            Err(TransferError::Restart(_reason)) => {
                // The server ignored the range or the file changed. Restart from zero in our own
                // reserved file and consume the new full response.
                file.set_len(0).await.map_err(io_write_error)?;
                file.seek(SeekFrom::Start(0)).await.map_err(io_write_error)?;
                let still_active = {
                    let mut inner = shared.inner.lock().unwrap();
                    match inner.downloads.iter_mut().find(|entry| {
                        entry.id == id
                            && entry.run_id == generation
                            && entry.status == DownloadStatus::Downloading
                    }) {
                        Some(entry) => {
                            entry.downloaded_bytes = 0;
                            entry.segments.clear();
                            entry.resumable = false;
                            entry.connections = 1;
                            entry.validator = None;
                            entry.sample_bytes = 0;
                            entry.sample_at = Some(Instant::now());
                            emit_downloads_locked(shared, &mut inner);
                            true
                        }
                        None => false,
                    }
                };
                if !still_active {
                    return Err(TransferError::Cancelled);
                }
                shared
                    .dirty
                    .store(true, std::sync::atomic::Ordering::Release);
                let _ = persist_downloads(shared).await;
                run_single_stream(
                    shared,
                    id,
                    generation,
                    file,
                    &url,
                    0,
                    total_hint,
                    // The previous validator may belong to the old/changed file.
                    None,
                    range_possible,
                    cancel,
                )
                .await
            }
            other => other,
        }
    } else {
        run_single_stream(
            shared,
            id,
            generation,
            file,
            &url,
            0,
            total_hint,
            validator,
            range_possible,
            cancel,
        )
        .await
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_single_stream(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    file: &mut tokio::fs::File,
    url: &str,
    offset: u64,
    total_hint: Option<u64>,
    mut validator: Option<Validator>,
    range_possible: bool,
    cancel: &CancellationToken,
) -> Result<u64, TransferError> {
    let resume_request = offset > 0;
    let client = active_entry(shared, id, generation).ok_or(TransferError::Cancelled)?.browser_client
        .unwrap_or_else(|| shared.client.clone());
    let mut request = client.get(url)
        .header(ACCEPT_ENCODING, "identity");
    if resume_request {
        request = request.header(RANGE, format!("bytes={offset}-"));
        if let Some(if_range) = validator.as_ref().and_then(Validator::if_range) {
            request = request.header(IF_RANGE, if_range);
        }
    }

    let response = send_request(request, cancel).await?;
    let status = response.status();
    let headers = response.headers().clone();
    let response_validator = non_empty_validator(http::validator_from_headers(&headers));
    let mut total = total_hint;
    let expected_len: Option<u64>;

    if resume_request {
        if status == StatusCode::OK {
            return Err(TransferError::Restart(
                "The server restarted the download instead of resuming it.".to_string(),
            ));
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            return Err(TransferError::Restart(
                "The server rejected the resume range.".to_string(),
            ));
        }
        if status.is_client_error() || status.is_server_error() {
            return Err(TransferError::Message(http::status_error(status)));
        }
        let Some(known_total) = total else {
            return Err(TransferError::Restart(
                "The server did not provide a total size for resuming.".to_string(),
            ));
        };
        http::validate_range_response(
            status,
            &headers,
            offset,
            known_total.saturating_sub(1),
            known_total,
            validator.as_ref(),
        )?;
        if let Some(fresh) = response_validator {
            validator = Some(fresh);
        }
        expected_len = Some(known_total.saturating_sub(offset));
    } else {
        if !status.is_success() {
            return Err(TransferError::Message(http::status_error(status)));
        }
        if status != StatusCode::OK {
            return Err(TransferError::Message(format!(
                "The server returned an unexpected response (HTTP {}).",
                status.as_u16()
            )));
        }
        total = http::parse_content_length(&headers);
        if let Some(fresh) = response_validator {
            validator = Some(fresh);
        }
        expected_len = total;
    }

    let resumable = resume_request || (range_possible && total.is_some());
    let still_active = {
        let mut inner = shared.inner.lock().unwrap();
        match inner.downloads.iter_mut().find(|entry| {
            entry.id == id
                && entry.run_id == generation
                && entry.status == DownloadStatus::Downloading
        }) {
            Some(entry) => {
                entry.total_bytes = total;
                entry.validator = validator.clone();
                entry.resumable = resumable;
                entry.connections = 1;
                entry.segments.clear();
                entry.downloaded_bytes = offset;
                entry.sample_bytes = offset;
                entry.sample_at = Some(Instant::now());
                emit_downloads_locked(shared, &mut inner);
                true
            }
            None => false,
        }
    };
    if !still_active {
        return Err(TransferError::Cancelled);
    }
    shared
        .dirty
        .store(true, std::sync::atomic::Ordering::Release);
    let _ = persist_downloads(shared).await;

    file.seek(SeekFrom::Start(offset))
        .await
        .map_err(io_write_error)?;
    let mut stream = response.bytes_stream();
    let mut position = offset;
    let mut received = 0u64;

    loop {
        let Some(chunk) = next_chunk(&mut stream, cancel).await? else {
            break;
        };
        if chunk.is_empty() {
            continue;
        }
        let len = chunk.len() as u64;
        if let Some(expected) = expected_len {
            if received.saturating_add(len) > expected {
                return Err(TransferError::Message(
                    "The server sent more data than expected.".to_string(),
                ));
            }
        }
        if !shared.limiter.acquire(len, cancel).await {
            return Err(TransferError::Cancelled);
        }
        if cancel.is_cancelled() || !is_active(shared, id, generation) {
            return Err(TransferError::Cancelled);
        }
        file.write_all(&chunk).await.map_err(io_write_error)?;
        position = position.saturating_add(len);
        received = received.saturating_add(len);
        if !update_single_progress(shared, id, generation, position) {
            return Err(TransferError::Cancelled);
        }
    }

    if let Some(expected) = expected_len {
        if received < expected {
            return Err(TransferError::Message(
                "The connection closed before the download finished.".to_string(),
            ));
        }
    }
    file.flush().await.map_err(io_write_error)?;
    file.set_len(position).await.map_err(io_write_error)?;
    Ok(position)
}

#[allow(clippy::too_many_arguments)]
async fn range_segment_worker(
    shared: Arc<Shared>,
    id: String,
    generation: u64,
    file: Arc<tokio::sync::Mutex<tokio::fs::File>>,
    url: String,
    total: u64,
    validator: Option<Validator>,
    segment_index: usize,
    segment: Segment,
    cancel: CancellationToken,
) -> Result<(), TransferError> {
    let start = segment.next_offset();
    let end = segment.end;
    if start > end {
        return Ok(());
    }

    let client = active_entry(&shared, &id, generation).ok_or(TransferError::Cancelled)?.browser_client
        .unwrap_or_else(|| shared.client.clone());
    let mut request = client.get(&url)
        .header(ACCEPT_ENCODING, "identity")
        .header(RANGE, format!("bytes={start}-{end}"));
    if let Some(if_range) = validator.as_ref().and_then(Validator::if_range) {
        request = request.header(IF_RANGE, if_range);
    }
    let response = send_request(request, &cancel).await?;
    http::validate_range_response(
        response.status(),
        response.headers(),
        start,
        end,
        total,
        validator.as_ref(),
    )?;

    let mut stream = response.bytes_stream();
    let expected_len = end.saturating_sub(start).saturating_add(1);
    let mut position = start;
    let mut received = 0u64;

    loop {
        let Some(chunk) = next_chunk(&mut stream, &cancel).await? else {
            break;
        };
        if chunk.is_empty() {
            continue;
        }
        let len = chunk.len() as u64;
        if received.saturating_add(len) > expected_len {
            return Err(TransferError::Restart(
                "The server sent more data than requested.".to_string(),
            ));
        }
        if !shared.limiter.acquire(len, &cancel).await {
            return Err(TransferError::Cancelled);
        }
        if cancel.is_cancelled() || !is_active(&shared, &id, generation) {
            return Err(TransferError::Cancelled);
        }
        {
            let mut guard = file.lock().await;
            if cancel.is_cancelled() || !is_active(&shared, &id, generation) {
                return Err(TransferError::Cancelled);
            }
            guard
                .seek(SeekFrom::Start(position))
                .await
                .map_err(io_write_error)?;
            guard.write_all(&chunk).await.map_err(io_write_error)?;
        }
        position = position.saturating_add(len);
        received = received.saturating_add(len);
        let segment_downloaded = position.saturating_sub(segment.start);
        if !update_segment_progress(&shared, &id, generation, segment_index, segment_downloaded) {
            return Err(TransferError::Cancelled);
        }
    }

    if received < expected_len {
        return Err(TransferError::Message(
            "The connection closed before this part of the download finished.".to_string(),
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_multi(
    shared: &Arc<Shared>,
    id: &str,
    generation: u64,
    file: Arc<tokio::sync::Mutex<tokio::fs::File>>,
    url: String,
    total: u64,
    validator: Option<Validator>,
    segments: Vec<Segment>,
    cancel: &CancellationToken,
) -> Result<(), TransferError> {
    if !is_active(shared, id, generation) {
        return Err(TransferError::Cancelled);
    }
    let pending: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| !segment.complete())
        .map(|(index, _)| index)
        .collect();
    if pending.is_empty() {
        return Ok(());
    }

    {
        let mut inner = shared.inner.lock().unwrap();
        if let Some(entry) = inner.downloads.iter_mut().find(|entry| {
            entry.id == id
                && entry.run_id == generation
                && entry.status == DownloadStatus::Downloading
        }) {
            entry.connections = pending.len() as u32;
        }
    }

    let group_cancel = cancel.child_token();
    let mut set: JoinSet<Result<(), TransferError>> = JoinSet::new();
    for index in pending {
        let segment = segments[index].clone();
        let task_shared = Arc::clone(shared);
        let task_id = id.to_string();
        let task_file = Arc::clone(&file);
        let task_url = url.clone();
        let task_validator = validator.clone();
        let task_cancel = group_cancel.clone();
        set.spawn(async move {
            range_segment_worker(
                task_shared,
                task_id,
                generation,
                task_file,
                task_url,
                total,
                task_validator,
                index,
                segment,
                task_cancel,
            )
            .await
        });
    }

    let mut failure: Option<TransferError> = None;
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                failure = Some(TransferError::Cancelled);
                break;
            }
            joined = set.join_next() => {
                match joined {
                    None => break,
                    Some(Ok(Ok(()))) => continue,
                    Some(Ok(Err(error))) => {
                        failure = Some(error);
                        break;
                    }
                    Some(Err(error)) => {
                        failure = Some(TransferError::Message(format!(
                            "A download connection stopped unexpectedly: {error}"
                        )));
                        break;
                    }
                }
            }
        }
    }

    if failure.is_some() {
        group_cancel.cancel();
        set.abort_all();
        while set.join_next().await.is_some() {}
    }
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validator(etag: Option<&str>, last_modified: Option<&str>) -> Validator {
        Validator {
            etag: etag.map(str::to_string),
            last_modified: last_modified.map(str::to_string),
        }
    }

    #[test]
    fn validator_compatibility_is_conservative() {
        let etag = validator(Some("\"a\""), None);
        assert!(validators_compatible(&etag, &etag));
        assert!(!validators_compatible(
            &etag,
            &validator(Some("\"b\""), None)
        ));
        assert!(!validators_compatible(
            &etag,
            &validator(None, Some("Wed, 21 Oct 2015 07:28:00 GMT"))
        ));
        assert!(validators_compatible(
            &validator(None, None),
            &validator(Some("\"a\""), None)
        ));
        let modified = validator(None, Some("date-a"));
        assert!(validators_compatible(
            &modified,
            &validator(None, Some("date-a"))
        ));
        assert!(!validators_compatible(
            &modified,
            &validator(None, Some("date-b"))
        ));
        assert!(validators_compatible(
            &etag,
            &validator(Some("\"a\""), Some("anything"))
        ));
    }
}
