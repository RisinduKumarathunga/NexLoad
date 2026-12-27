//! End-to-end tests for the download worker against a small local HTTP server.
//! These exercise real sockets, Range requests, restarts, cancellation and files.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::engine::{persist_downloads, Inner, Shared, UiEvent};
use crate::http;
use crate::limiter::SpeedLimiter;
use crate::models::{
    build_segments, downloaded_from_segments, Category, DownloadEntry, DownloadStatus, Settings,
    Validator,
};
use crate::transfer::run_task;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn test_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nexload-transfer-{}-{}-{}",
        label,
        std::process::id(),
        TEST_COUNTER.fetch_add(1, AtomicOrdering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) fn make_body(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut value = 0x1234_5678u32;
    for _ in 0..len {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        out.push((value >> 24) as u8);
    }
    out
}

pub(crate) fn test_shared(dir: &Path) -> (Arc<Shared>, mpsc::UnboundedReceiver<UiEvent>) {
    let settings = Settings::with_defaults(dir.to_string_lossy().into_owned());
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let client = reqwest::Client::builder()
        .user_agent(http::USER_AGENT)
        .connect_timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let shared = Arc::new(Shared {
        inner: Mutex::new(Inner {
            update_installing: false,
            revision: 0,
            next_run_id: 0,
            settings,
            downloads: Vec::new(),
            tasks: HashMap::new(),
            worker_locks: HashMap::new(),
        }),
        limiter: Arc::new(SpeedLimiter::new(0)),
        client,
        event_tx,
        persist_lock: tokio::sync::Mutex::new(()),
        dirty: AtomicBool::new(false),
        downloads_path: dir.join("downloads.json"),
        settings_path: dir.join("settings.json"),
    });
    (shared, event_rx)
}

pub(crate) fn queued_entry(id: &str, url: &str, dir: &Path, file_name: &str) -> DownloadEntry {
    DownloadEntry {
        browser_client: None,
        id: id.to_string(),
        url: url.to_string(),
        file_name: file_name.to_string(),
        save_dir: dir.to_string_lossy().into_owned(),
        total_bytes: None,
        downloaded_bytes: 0,
        status: DownloadStatus::Queued,
        speed: 0,
        category: Category::for_file_name(file_name),
        connections: 0,
        resumable: false,
        error: None,
        created_at: 1,
        custom_file_name: false,
        file_path: None,
        validator: None,
        segments: Vec::new(),
        run_id: 0,
        sample_bytes: 0,
        sample_at: None,
    }
}

pub(crate) fn get_entry(shared: &Arc<Shared>, id: &str) -> DownloadEntry {
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .iter()
        .find(|entry| entry.id == id)
        .cloned()
        .unwrap()
}

fn begin_generation(shared: &Arc<Shared>, id: &str, generation: u64) {
    let mut inner = shared.inner.lock().unwrap();
    let entry = inner
        .downloads
        .iter_mut()
        .find(|entry| entry.id == id)
        .unwrap();
    entry.status = DownloadStatus::Downloading;
    entry.run_id = generation;
    entry.error = None;
    entry.speed = 0;
    entry.connections = 0;
    entry.sample_bytes = entry.downloaded_bytes;
    entry.sample_at = Some(Instant::now());
}

async fn run_one(shared: &Arc<Shared>, id: &str, generation: u64) {
    // Mirrors what the scheduler does before spawning a worker.
    begin_generation(shared, id, generation);
    run_task(
        Arc::clone(shared),
        id.to_string(),
        generation,
        CancellationToken::new(),
        Arc::new(tokio::sync::Mutex::new(())),
    )
    .await;
}

// ---------------------------------------------------------------------------
// Local HTTP test server
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RangeBehavior {
    /// Full RFC-like Range support.
    Honor,
    /// Always ignore Range and return 200 with the full body.
    Ignore,
    /// Answer the first Range request (the probe) with 206, later ones with 200.
    ProbeOnly,
    /// Answer the first Range request with a valid 206, later ones with a bad Content-Range.
    BadContentRange,
    /// Reject Range requests with 400 (so the probe fails), but serve plain GETs.
    RejectProbe,
}

pub(crate) struct ServerState {
    pub(crate) body: Arc<Vec<u8>>,
    pub(crate) etag: Option<String>,
    pub(crate) last_modified: Option<String>,
    pub(crate) disposition: Option<String>,
    pub(crate) behavior: RangeBehavior,
    pub(crate) force_status: Option<u16>,
    pub(crate) range_requests: u32,
    pub(crate) plain_gets: u32,
    pub(crate) requested_ranges: Vec<String>,
    pub(crate) chunk_delay_ms: u64,
    pub(crate) chunk_size: usize,
}

impl ServerState {
    pub(crate) fn new(body: Vec<u8>, behavior: RangeBehavior, etag: Option<&str>) -> Self {
        Self {
            body: Arc::new(body),
            etag: etag.map(str::to_string),
            last_modified: None,
            disposition: None,
            behavior,
            force_status: None,
            range_requests: 0,
            plain_gets: 0,
            requested_ranges: Vec::new(),
            chunk_delay_ms: 0,
            chunk_size: 64 * 1024,
        }
    }
}

pub(crate) struct TestServer {
    pub(crate) addr: SocketAddr,
    pub(crate) state: Arc<Mutex<ServerState>>,
    stop: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl TestServer {
    pub(crate) fn start(state: ServerState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(state));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let accept_thread = thread::spawn(move || {
            while !thread_stop.load(AtomicOrdering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let state = Arc::clone(&thread_state);
                        thread::spawn(move || handle_connection(stream, state));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            state,
            stop,
            accept_thread: Some(accept_thread),
        }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, AtomicOrdering::SeqCst);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

enum Reply {
    Full,
    Partial {
        start: u64,
        end: u64,
        bad_header: bool,
    },
    Unsatisfiable,
    Status(u16),
}

fn resolve_range(raw: &str, total: u64, bad_header: bool) -> Reply {
    let Some(spec) = raw.trim().strip_prefix("bytes=") else {
        return Reply::Status(400);
    };
    let Some((start_raw, end_raw)) = spec.split_once('-') else {
        return Reply::Status(400);
    };
    let Ok(start) = start_raw.trim().parse::<u64>() else {
        return Reply::Status(400);
    };
    if total == 0 || start >= total {
        return Reply::Unsatisfiable;
    }
    let end = if end_raw.trim().is_empty() {
        total - 1
    } else {
        match end_raw.trim().parse::<u64>() {
            Ok(value) => value.min(total - 1),
            Err(_) => return Reply::Status(400),
        }
    };
    if end < start {
        return Reply::Unsatisfiable;
    }
    Reply::Partial {
        start,
        end,
        bad_header,
    }
}

fn read_request_headers(stream: &mut TcpStream) -> Option<HashMap<String, String>> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..position]);
            let mut lines = head.split("\r\n");
            if !lines.next()?.starts_with("GET ") {
                return None;
            }
            let mut headers = HashMap::new();
            for line in lines {
                if let Some((name, value)) = line.split_once(':') {
                    headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                }
            }
            return Some(headers);
        }
        if buffer.len() > 64 * 1024 {
            return None;
        }
    }
}

fn validator_headers(
    etag: &Option<String>,
    last_modified: &Option<String>,
    disposition: &Option<String>,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![("Accept-Ranges", "bytes".to_string())];
    if let Some(etag) = etag {
        headers.push(("ETag", etag.clone()));
    }
    if let Some(last_modified) = last_modified {
        headers.push(("Last-Modified", last_modified.clone()));
    }
    if let Some(disposition) = disposition {
        headers.push(("Content-Disposition", disposition.clone()));
    }
    headers
}

fn send_response(
    stream: &mut TcpStream,
    status_line: &str,
    headers: &[(&'static str, String)],
    body: &[u8],
    chunk_delay_ms: u64,
    chunk_size: usize,
) {
    let mut head = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if body.is_empty() {
        return;
    }
    if chunk_delay_ms == 0 {
        let _ = stream.write_all(body);
        let _ = stream.flush();
        return;
    }
    for chunk in body.chunks(chunk_size.max(1)) {
        if stream.write_all(chunk).is_err() {
            return;
        }
        let _ = stream.flush();
        thread::sleep(Duration::from_millis(chunk_delay_ms));
    }
}

fn status_line(code: u16) -> &'static str {
    match code {
        400 => "400 Bad Request",
        404 => "404 Not Found",
        500 => "500 Internal Server Error",
        _ => "400 Bad Request",
    }
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<ServerState>>) {
    // On Windows an accepted socket can inherit non-blocking mode from the listener.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Some(headers) = read_request_headers(&mut stream) else {
        return;
    };
    let range_header = headers.get("range").cloned();
    let if_range = headers.get("if-range").cloned();

    let reply;
    let body;
    let etag;
    let last_modified;
    let disposition;
    let chunk_delay_ms;
    let chunk_size;
    {
        let mut st = state.lock().unwrap();
        if let Some(code) = st.force_status {
            let delay = st.chunk_delay_ms;
            drop(st);
            let line = status_line(code);
            let payload = b"error".to_vec();
            send_response(
                &mut stream,
                line,
                &[],
                &payload,
                delay,
                64 * 1024,
            );
            return;
        }
        body = Arc::clone(&st.body);
        let total = body.len() as u64;
        let behavior = st.behavior;
        reply = match range_header.as_deref() {
            None => {
                st.plain_gets += 1;
                Reply::Full
            }
            Some(raw) => {
                st.range_requests += 1;
                st.requested_ranges.push(raw.to_string());
                let request_no = st.range_requests;
                match behavior {
                    RangeBehavior::Ignore => Reply::Full,
                    RangeBehavior::RejectProbe => Reply::Status(400),
                    RangeBehavior::ProbeOnly => {
                        if request_no == 1 {
                            resolve_range(raw, total, false)
                        } else {
                            Reply::Full
                        }
                    }
                    RangeBehavior::BadContentRange => {
                        resolve_range(raw, total, request_no > 1)
                    }
                    RangeBehavior::Honor => {
                        let if_range_ok = match if_range.as_deref() {
                            None => true,
                            Some(value) => {
                                st.etag.as_deref() == Some(value)
                                    || st.last_modified.as_deref() == Some(value)
                            }
                        };
                        if if_range_ok {
                            resolve_range(raw, total, false)
                        } else {
                            Reply::Full
                        }
                    }
                }
            }
        };
        etag = st.etag.clone();
        last_modified = st.last_modified.clone();
        disposition = st.disposition.clone();
        chunk_delay_ms = st.chunk_delay_ms;
        chunk_size = st.chunk_size;
    }

    match reply {
        Reply::Status(code) => {
            let payload = b"error".to_vec();
            send_response(&mut stream, status_line(code), &[], &payload, 0, 64 * 1024);
        }
        Reply::Unsatisfiable => {
            let headers = vec![("Content-Range", format!("bytes */{}", body.len()))];
            send_response(
                &mut stream,
                "416 Range Not Satisfiable",
                &headers,
                &[],
                chunk_delay_ms,
                chunk_size,
            );
        }
        Reply::Full => {
            let headers = validator_headers(&etag, &last_modified, &disposition);
            send_response(
                &mut stream,
                "200 OK",
                &headers,
                &body,
                chunk_delay_ms,
                chunk_size,
            );
        }
        Reply::Partial {
            start,
            end,
            bad_header,
        } => {
            let slice = &body[start as usize..=end as usize];
            let mut headers = validator_headers(&etag, &last_modified, &disposition);
            let content_range = if bad_header {
                format!("bytes 0-0/{}", body.len())
            } else {
                format!("bytes {start}-{end}/{}", body.len())
            };
            headers.push(("Content-Range", content_range));
            send_response(
                &mut stream,
                "206 Partial Content",
                &headers,
                slice,
                chunk_delay_ms,
                chunk_size,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn multi_connection_download_writes_exact_file() {
    let dir = test_dir("multi");
    let body = make_body(2 * 1024 * 1024 + 12_345);
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::Honor,
        Some("\"v1\""),
    ));
    let (shared, mut events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("multi", &server.url("/files/report.bin"), &dir, "report.bin"));

    run_one(&shared, "multi", 1).await;

    let saved = get_entry(&shared, "multi");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(body.len() as u64));
    assert_eq!(saved.downloaded_bytes, body.len() as u64);
    assert_eq!(saved.speed, 0);
    assert_eq!(saved.connections, 0);
    assert_eq!(saved.segments.len(), 3);
    assert!(saved.segments.iter().all(|segment| segment.complete()));
    assert_eq!(saved.file_name, "report.bin");
    assert_eq!(saved.category, Category::Other);
    assert!(saved.resumable);
    let path = PathBuf::from(saved.file_path.as_ref().unwrap());
    assert_eq!(path, dir.join("report.bin"));
    assert_eq!(fs::read(&path).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert_eq!(st.plain_gets, 0);
    assert_eq!(st.range_requests, 4); // probe + 3 concurrent segments
    assert_eq!(st.requested_ranges[0], "bytes=0-0");
    drop(st);

    let mut last_revision = 0;
    let mut completed_snapshot = false;
    while let Ok(event) = events.try_recv() {
        match event {
            UiEvent::Downloads(payload) => {
                assert!(payload.revision > last_revision);
                last_revision = payload.revision;
                if payload
                    .downloads
                    .iter()
                    .any(|item| item.id == "multi" && item.status == DownloadStatus::Completed)
                {
                    completed_snapshot = true;
                }
            }
            UiEvent::Progress(payload) => {
                assert!(payload.revision > last_revision);
                last_revision = payload.revision;
            }
            UiEvent::Notice(_) | UiEvent::CompletionNotification(_) => {}
        }
    }
    assert!(completed_snapshot);
    let persisted = fs::read_to_string(dir.join("downloads.json")).unwrap();
    assert!(persisted.contains("\"completed\""));
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn range_requests_ignored_after_probe_fall_back_to_single_connection() {
    let dir = test_dir("probe-only");
    let body = make_body(2 * 1024 * 1024 + 777);
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::ProbeOnly,
        Some("\"v1\""),
    ));
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("fallback", &server.url("/fallback.bin"), &dir, "fallback.bin"));

    run_one(&shared, "fallback", 1).await;

    let saved = get_entry(&shared, "fallback");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(body.len() as u64));
    assert_eq!(saved.downloaded_bytes, body.len() as u64);
    assert!(saved.segments.is_empty());
    assert_eq!(fs::read(dir.join("fallback.bin")).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert!(st.range_requests >= 2, "ranges: {:?}", st.requested_ranges);
    assert!(st.plain_gets >= 1);
    assert_eq!(st.requested_ranges[0], "bytes=0-0");
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn invalid_content_range_falls_back_to_single_connection() {
    let dir = test_dir("bad-range");
    let body = make_body(2 * 1024 * 1024 + 100);
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::BadContentRange,
        Some("\"v1\""),
    ));
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("badrange", &server.url("/bad.bin"), &dir, "bad.bin"));

    run_one(&shared, "badrange", 1).await;

    let saved = get_entry(&shared, "badrange");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.downloaded_bytes, body.len() as u64);
    assert!(saved.segments.is_empty());
    assert_eq!(fs::read(dir.join("bad.bin")).unwrap(), body);
    let st = server.state.lock().unwrap();
    assert!(st.range_requests >= 2);
    assert!(st.plain_gets >= 1);
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rejected_range_probe_falls_back_to_plain_get() {
    let dir = test_dir("reject-probe");
    let body = make_body(150_000);
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::RejectProbe,
        Some("\"v1\""),
    ));
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("plain", &server.url("/plain.bin"), &dir, "plain.bin"));

    run_one(&shared, "plain", 1).await;

    let saved = get_entry(&shared, "plain");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(body.len() as u64));
    assert_eq!(saved.downloaded_bytes, body.len() as u64);
    assert!(saved.segments.is_empty());
    assert_eq!(fs::read(dir.join("plain.bin")).unwrap(), body);
    let st = server.state.lock().unwrap();
    assert_eq!(st.range_requests, 1);
    assert_eq!(st.plain_gets, 1);
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn no_range_server_uses_content_disposition_and_never_overwrites() {
    let dir = test_dir("disposition");
    let body = b"hello from the server".to_vec();
    let existing = dir.join("nice name.txt");
    fs::write(&existing, b"keep me intact").unwrap();

    let mut state = ServerState::new(body.clone(), RangeBehavior::Ignore, Some("\"v1\""));
    state.disposition = Some("attachment; filename=\"nice name.txt\"".to_string());
    let server = TestServer::start(state);
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("disp", &server.url("/original.bin"), &dir, "original.bin"));

    run_one(&shared, "disp", 1).await;

    let saved = get_entry(&shared, "disp");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.file_name, "nice name (1).txt");
    assert_eq!(saved.category, Category::Documents);
    assert_eq!(saved.total_bytes, Some(body.len() as u64));
    assert_eq!(saved.downloaded_bytes, body.len() as u64);
    assert!(saved.segments.is_empty());
    assert!(!saved.resumable);
    assert_eq!(
        saved.file_path.as_deref(),
        Some(dir.join("nice name (1).txt").to_string_lossy().as_ref())
    );
    assert_eq!(fs::read(&existing).unwrap(), b"keep me intact");
    assert_eq!(fs::read(dir.join("nice name (1).txt")).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert_eq!(st.range_requests, 1); // only the probe carried Range
    assert_eq!(st.plain_gets, 1); // the actual download used a plain GET
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn resumes_multi_segment_progress_after_restart() {
    let dir = test_dir("resume-multi");
    let body = make_body(3_000_000);
    let total = body.len() as u64;
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::Honor,
        Some("\"v1\""),
    ));

    let path = dir.join("resume.bin");
    let mut segments = build_segments(total);
    assert_eq!(segments.len(), 3);
    let partial = 250_000u64;
    let mut file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    for segment in &mut segments {
        segment.downloaded = partial.min(segment.len());
        file.seek(SeekFrom::Start(segment.start)).unwrap();
        file.write_all(&body[segment.start as usize..(segment.start + segment.downloaded) as usize])
            .unwrap();
    }
    file.flush().unwrap();
    drop(file);
    let downloaded = downloaded_from_segments(&segments);
    assert_eq!(downloaded, partial * 3);

    let (shared, _events) = test_shared(&dir);
    let mut entry = queued_entry("resume", &server.url("/resume.bin"), &dir, "resume.bin");
    entry.total_bytes = Some(total);
    entry.downloaded_bytes = downloaded;
    entry.validator = Some(Validator {
        etag: Some("\"v1\"".into()),
        last_modified: None,
    });
    entry.segments = segments;
    entry.resumable = true;
    entry.file_path = Some(path.to_string_lossy().into_owned());
    shared.inner.lock().unwrap().downloads.push(entry);

    run_one(&shared, "resume", 1).await;

    let saved = get_entry(&shared, "resume");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(total));
    assert_eq!(saved.downloaded_bytes, total);
    assert_eq!(saved.segments.len(), 3);
    assert!(saved.segments.iter().all(|segment| segment.complete()));
    assert_eq!(saved.file_path.as_deref(), Some(path.to_string_lossy().as_ref()));
    assert_eq!(fs::read(&path).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert_eq!(st.range_requests, 4, "ranges: {:?}", st.requested_ranges);
    let resumed: Vec<&String> = st
        .requested_ranges
        .iter()
        .filter(|range| range.as_str() != "bytes=0-0")
        .collect();
    assert_eq!(resumed.len(), 3);
    for range in resumed {
        let start: u64 = range
            .strip_prefix("bytes=")
            .unwrap()
            .split('-')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(start >= partial, "resume range restarted from zero: {range}");
    }
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn remote_file_change_discards_partial_data() {
    let dir = test_dir("changed");
    let old_body = make_body(2_500_000);
    let new_body: Vec<u8> = make_body(2_500_000)
        .into_iter()
        .map(|byte| byte ^ 0xA5)
        .collect();
    let total = new_body.len() as u64;
    let server = TestServer::start(ServerState::new(
        new_body.clone(),
        RangeBehavior::Honor,
        Some("\"new\""),
    ));

    let path = dir.join("changed.bin");
    let mut segments = build_segments(total);
    assert_eq!(segments.len(), 3);
    let partial = 300_000u64;
    let mut file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    for segment in &mut segments {
        segment.downloaded = partial.min(segment.len());
        file.seek(SeekFrom::Start(segment.start)).unwrap();
        file.write_all(&old_body[segment.start as usize..(segment.start + segment.downloaded) as usize])
            .unwrap();
    }
    file.flush().unwrap();
    drop(file);

    let (shared, _events) = test_shared(&dir);
    let mut entry = queued_entry("changed", &server.url("/changed.bin"), &dir, "changed.bin");
    entry.total_bytes = Some(total);
    entry.downloaded_bytes = downloaded_from_segments(&segments);
    entry.validator = Some(Validator {
        etag: Some("\"old\"".into()),
        last_modified: None,
    });
    entry.segments = segments;
    entry.resumable = true;
    entry.file_path = Some(path.to_string_lossy().into_owned());
    shared.inner.lock().unwrap().downloads.push(entry);

    run_one(&shared, "changed", 1).await;

    let saved = get_entry(&shared, "changed");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.downloaded_bytes, total);
    assert_eq!(saved.validator.as_ref().and_then(|v| v.etag.as_deref()), Some("\"new\""));
    assert_eq!(fs::read(&path).unwrap(), new_body);

    // Every segment restarted from its original boundary, not from the old partial offsets.
    let fresh_segments = build_segments(total);
    let st = server.state.lock().unwrap();
    for segment in &fresh_segments {
        let expected = format!("bytes={}-{}", segment.start, segment.end);
        assert!(
            st.requested_ranges.contains(&expected),
            "missing fresh range {expected} in {:?}",
            st.requested_ranges
        );
    }
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn single_connection_resumes_from_offset() {
    let dir = test_dir("resume-single");
    let body = make_body(200_000);
    let total = body.len() as u64;
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::Honor,
        Some("\"v1\""),
    ));

    let path = dir.join("single.bin");
    fs::write(&path, &body[..50_000]).unwrap();
    let (shared, _events) = test_shared(&dir);
    let mut entry = queued_entry("single", &server.url("/single.bin"), &dir, "single.bin");
    entry.total_bytes = Some(total);
    entry.downloaded_bytes = 50_000;
    entry.validator = Some(Validator {
        etag: Some("\"v1\"".into()),
        last_modified: None,
    });
    entry.resumable = true;
    entry.file_path = Some(path.to_string_lossy().into_owned());
    shared.inner.lock().unwrap().downloads.push(entry);

    run_one(&shared, "single", 1).await;

    let saved = get_entry(&shared, "single");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(total));
    assert_eq!(saved.downloaded_bytes, total);
    assert!(saved.segments.is_empty());
    assert!(saved.resumable);
    assert_eq!(fs::read(&path).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert_eq!(st.plain_gets, 0);
    assert_eq!(st.requested_ranges, vec!["bytes=0-0".to_string(), "bytes=50000-".to_string()]);
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn single_resume_restarts_when_server_ignores_range() {
    let dir = test_dir("resume-single-restart");
    let body = make_body(200_000);
    let total = body.len() as u64;
    let server = TestServer::start(ServerState::new(
        body.clone(),
        RangeBehavior::ProbeOnly,
        Some("\"v1\""),
    ));

    let path = dir.join("single.bin");
    fs::write(&path, &body[..50_000]).unwrap();
    let (shared, _events) = test_shared(&dir);
    let mut entry = queued_entry("single", &server.url("/single.bin"), &dir, "single.bin");
    entry.total_bytes = Some(total);
    entry.downloaded_bytes = 50_000;
    entry.validator = Some(Validator {
        etag: Some("\"v1\"".into()),
        last_modified: None,
    });
    entry.resumable = true;
    entry.file_path = Some(path.to_string_lossy().into_owned());
    shared.inner.lock().unwrap().downloads.push(entry);

    run_one(&shared, "single", 1).await;

    let saved = get_entry(&shared, "single");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.downloaded_bytes, total);
    assert_eq!(
        saved.validator.as_ref().and_then(|v| v.etag.as_deref()),
        Some("\"v1\"")
    );
    assert_eq!(fs::read(&path).unwrap(), body);

    let st = server.state.lock().unwrap();
    assert_eq!(st.requested_ranges, vec!["bytes=0-0".to_string(), "bytes=50000-".to_string()]);
    assert_eq!(st.plain_gets, 1);
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn pause_cancels_worker_and_resume_continues_from_partial() {
    let dir = test_dir("pause-resume");
    let body = make_body(2_100_000);
    let total = body.len() as u64;
    let mut state = ServerState::new(body.clone(), RangeBehavior::Honor, Some("\"v1\""));
    state.chunk_delay_ms = 15;
    state.chunk_size = 16 * 1024;
    let server = TestServer::start(state);
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("pausable", &server.url("/pausable.bin"), &dir, "pausable.bin"));

    begin_generation(&shared, "pausable", 1);
    let token = CancellationToken::new();
    let handle = tokio::spawn(run_task(
        Arc::clone(&shared),
        "pausable".to_string(),
        1,
        token.clone(),
        Arc::new(tokio::sync::Mutex::new(())),
    ));

    let mut saw_progress = false;
    for _ in 0..500 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let entry = get_entry(&shared, "pausable");
        if entry.status == DownloadStatus::Downloading
            && entry.downloaded_bytes >= 150_000
            && entry.downloaded_bytes + 150_000 < total
        {
            saw_progress = true;
            break;
        }
        if entry.status != DownloadStatus::Downloading {
            break;
        }
    }
    assert!(saw_progress, "download did not reach a pausable state in time");

    {
        let mut inner = shared.inner.lock().unwrap();
        let entry = inner
            .downloads
            .iter_mut()
            .find(|entry| entry.id == "pausable")
            .unwrap();
        entry.status = DownloadStatus::Paused;
        entry.run_id = 0;
        entry.speed = 0;
        entry.connections = 0;
        entry.sample_at = None;
        entry.error = None;
    }
    token.cancel();
    handle.await.unwrap();

    let paused = get_entry(&shared, "pausable");
    assert_eq!(paused.status, DownloadStatus::Paused);
    let paused_bytes = paused.downloaded_bytes;
    assert!(
        paused_bytes >= 150_000 && paused_bytes < total,
        "paused at {paused_bytes}/{total}"
    );
    assert_eq!(paused.connections, 0);
    assert_eq!(paused.speed, 0);
    assert_eq!(downloaded_from_segments(&paused.segments), paused_bytes);

    persist_downloads(&shared).await.unwrap();
    let persisted: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("downloads.json")).unwrap()).unwrap();
    assert_eq!(persisted[0]["status"], "paused");
    assert_eq!(
        persisted[0]["downloadedBytes"].as_u64(),
        Some(paused_bytes)
    );

    // Simulate the user pressing Resume: a new generation starts from the checkpoint.
    {
        let mut inner = shared.inner.lock().unwrap();
        let entry = inner
            .downloads
            .iter_mut()
            .find(|entry| entry.id == "pausable")
            .unwrap();
        entry.status = DownloadStatus::Downloading;
        entry.run_id = 2;
        entry.error = None;
        entry.speed = 0;
        entry.connections = 0;
        entry.sample_bytes = entry.downloaded_bytes;
        entry.sample_at = Some(Instant::now());
    }
    run_one(&shared, "pausable", 2).await;

    let completed = get_entry(&shared, "pausable");
    assert_eq!(completed.status, DownloadStatus::Completed, "error: {:?}", completed.error);
    assert_eq!(completed.total_bytes, Some(total));
    assert_eq!(completed.downloaded_bytes, total);
    assert!(completed.segments.iter().all(|segment| segment.complete()));
    assert_eq!(fs::read(dir.join("pausable.bin")).unwrap(), body);

    let st = server.state.lock().unwrap();
    // 2 probes + 3 segments before the pause + 3 segments after resuming.
    assert!(st.range_requests >= 8, "ranges: {:?}", st.requested_ranges);
    let resumed_ranges = &st.requested_ranges[st.requested_ranges.len() - 3..];
    for range in resumed_ranges {
        assert_ne!(range, "bytes=0-0");
        let start: u64 = range
            .strip_prefix("bytes=")
            .unwrap()
            .split('-')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(start > 0, "resumed segment restarted from zero: {range}");
    }
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn zero_byte_file_completes_without_a_get() {
    let dir = test_dir("empty");
    let server = TestServer::start(ServerState::new(Vec::new(), RangeBehavior::Honor, None));
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("empty", &server.url("/empty.bin"), &dir, "empty.bin"));

    run_one(&shared, "empty", 1).await;

    let saved = get_entry(&shared, "empty");
    assert_eq!(saved.status, DownloadStatus::Completed, "error: {:?}", saved.error);
    assert_eq!(saved.total_bytes, Some(0));
    assert_eq!(saved.downloaded_bytes, 0);
    assert!(!saved.resumable);
    let path = dir.join("empty.bin");
    assert_eq!(saved.file_path.as_deref(), Some(path.to_string_lossy().as_ref()));
    assert!(path.exists());
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    let st = server.state.lock().unwrap();
    assert_eq!(st.range_requests, 1);
    assert_eq!(st.plain_gets, 0);
    drop(st);
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn http_error_marks_download_failed_without_creating_file() {
    let dir = test_dir("missing");
    let mut state = ServerState::new(b"missing".to_vec(), RangeBehavior::Honor, None);
    state.force_status = Some(404);
    let server = TestServer::start(state);
    let (shared, _events) = test_shared(&dir);
    shared
        .inner
        .lock()
        .unwrap()
        .downloads
        .push(queued_entry("missing", &server.url("/missing.bin"), &dir, "missing.bin"));

    run_one(&shared, "missing", 1).await;

    let saved = get_entry(&shared, "missing");
    assert_eq!(saved.status, DownloadStatus::Error);
    let error = saved.error.as_deref().unwrap_or("");
    assert!(error.contains("404"), "unexpected error: {error}");
    assert_eq!(saved.speed, 0);
    assert_eq!(saved.connections, 0);
    assert_eq!(saved.file_path, None);
    assert_eq!(saved.downloaded_bytes, 0);
    assert!(!dir.join("missing.bin").exists());
    drop(server);
    let _ = fs::remove_dir_all(&dir);
}


#[tokio::test]
async fn update_gate_preserves_queue_and_rejects_new_work() {
    let (shared, _) = test_shared(std::path::Path::new("unused-update-test"));
    let engine = crate::engine::Engine { shared: shared.clone() };
    {
        let mut inner = shared.inner.lock().unwrap();
        inner.downloads.push(queued_entry("queued", "https://example.com/a", std::path::Path::new("unused-update-test"), "a"));
    }
    assert!(engine.begin_update().is_err());
    shared.inner.lock().unwrap().downloads[0].status = crate::models::DownloadStatus::Downloading;
    assert!(engine.begin_update().is_err());
    shared.inner.lock().unwrap().downloads[0].status = crate::models::DownloadStatus::Paused;
    assert!(engine.begin_update().is_ok());
    assert!(engine.add_download("https://example.com/b".into(), None).await.is_err());
    assert!(engine.resume(vec!["queued".into()]).await.is_err());
    assert_eq!(shared.inner.lock().unwrap().downloads.len(), 1);
    engine.end_update();
    assert!(engine.begin_update().is_ok());
    engine.end_update();
}
