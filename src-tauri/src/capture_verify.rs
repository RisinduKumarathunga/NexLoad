use crate::native_protocol::DownloadRequest;
use futures_util::StreamExt;

#[derive(Debug, serde::Serialize)]
pub struct VerificationTrace {
    pub accepted: bool,
    pub reason: &'static str,
    pub final_host: Option<String>,
    pub status: Option<u16>,
    pub content_type: Option<String>,
    pub content_disposition: Option<String>,
    pub redirects: Vec<String>,
    pub request_headers: Vec<String>,
    pub cookie_names: Vec<String>,
}

pub async fn verify(client: &reqwest::Client, request: &DownloadRequest) -> bool {
    let trace = verify_with_trace(client, request).await;
    if std::env::var_os("NEXLOAD_CAPTURE_TRACE").is_some() {
        if let Ok(line) = serde_json::to_string(&trace) { eprintln!("NexLoad verification: {line}"); }
    }
    trace.accepted
}

pub async fn verify_with_trace(client: &reqwest::Client, request: &DownloadRequest) -> VerificationTrace {
    let mut trace = VerificationTrace {
        accepted: false, reason: "missing file type", final_host: None, status: None,
        content_type: None, content_disposition: None, redirects: Vec::new(),
        request_headers: vec!["accept-encoding".into()], cookie_names: Vec::new(),
    };
    if let Some(context) = &request.context {
        if context.referer.is_some() { trace.request_headers.push("referer".into()); }
        if context.user_agent.is_some() { trace.request_headers.push("user-agent".into()); }
        if let Some(cookie) = &context.cookie {
            trace.request_headers.push("cookie".into());
            trace.cookie_names = cookie.split(';').filter_map(|pair| pair.trim().split_once('=').map(|(name, _)| name.to_owned())).collect();
        }
    }
    let Some(kind) = request.file_type.as_deref() else { return trace; };
    let response = match client.get(&request.url).header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(std::time::Duration::from_secs(12)).send().await {
        Ok(response) => response,
        Err(_) => { trace.reason = "request failed"; return trace; }
    };
    trace.final_host = response.url().host_str().map(str::to_owned);
    trace.status = Some(response.status().as_u16());
    let header = |name: reqwest::header::HeaderName| response.headers().get(name)
        .and_then(|v| v.to_str().ok()).map(str::to_owned);
    trace.content_type = header(reqwest::header::CONTENT_TYPE);
    trace.content_disposition = header(reqwest::header::CONTENT_DISPOSITION);
    if response.status().is_redirection() {
        if let Some(location) = header(reqwest::header::LOCATION) {
            if let Ok(url) = response.url().join(&location) {
                if let Some(host) = url.host_str() { trace.redirects.push(host.to_owned()); }
            }
        }
    }
    if response.status() != reqwest::StatusCode::OK { trace.reason = "unexpected status"; return trace; }
    if !response.content_length().is_some_and(|size| size > 0 && request.expected_size.map_or(true, |expected| expected == size)) { trace.reason = "missing or mismatched length"; return trace; }
    let mime = response.headers().get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok()).unwrap_or("")
        .split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mime_ok = match kind {
        "pdf" => mime == "application/pdf",
        "zip" => matches!(mime.as_str(), "application/zip" | "application/x-zip-compressed"),
        "rar" => matches!(mime.as_str(), "application/vnd.rar" | "application/x-rar-compressed" | "application/x-rar" | "application/rar"),
        "7z" => mime == "application/x-7z-compressed",
        "webm" => matches!(mime.as_str(), "video/webm" | "audio/webm"),
        "wav" => matches!(mime.as_str(), "audio/wav" | "audio/x-wav" | "audio/vnd.wave"),
        "flac" => matches!(mime.as_str(), "audio/flac" | "audio/x-flac"),
        "png" => mime == "image/png",
        "jpg" | "jpeg" => mime == "image/jpeg",
        "mp4" => mime == "video/mp4",
        "mp3" => mime == "audio/mpeg",
        _ => false,
    };
    // Generic binary downloads still have to pass the format signature check below.
    let generic_binary = matches!(mime.as_str(), "application/octet-stream" | "binary/octet-stream" | "application/x-download");
    if !mime_ok && !generic_binary { trace.reason = "content type rejected"; return trace; }
    let mut stream = response.bytes_stream();
    let mut prefix = Vec::new();
    while prefix.len() < 12 {
        match stream.next().await {
            Some(Ok(chunk)) if !chunk.is_empty() => {
                prefix.extend_from_slice(&chunk[..chunk.len().min(12 - prefix.len())]);
            }
            _ => { trace.reason = "short or unreadable body"; return trace; },
        }
    }
    let signature_ok = match kind {
        "pdf" => prefix.starts_with(b"%PDF-"),
        "zip" => prefix.starts_with(b"PK\x03\x04") || prefix.starts_with(b"PK\x05\x06"),
        "rar" => prefix.starts_with(b"Rar!\x1a\x07"),
        "7z" => prefix.starts_with(b"7z\xbc\xaf\x27\x1c"),
        "webm" => prefix.starts_with(b"\x1a\x45\xdf\xa3"),
        "wav" => prefix.starts_with(b"RIFF") && &prefix[8..12] == b"WAVE",
        "flac" => prefix.starts_with(b"fLaC"),
        "png" => prefix.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => prefix.starts_with(b"\xff\xd8\xff"),
        "mp4" => &prefix[4..8] == b"ftyp",
        "mp3" => prefix.starts_with(b"ID3") || (prefix[0] == 0xff && prefix[1] & 0xe0 == 0xe0),
        _ => false,
    };
    trace.accepted = signature_ok;
    trace.reason = if signature_ok { "verified" } else { "signature rejected" };
    trace
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn check(body: &'static [u8], mime: &'static str, size: u64) -> bool {
        check_kind(body, mime, size, "pdf").await
    }

    async fn check_kind(body: &'static [u8], mime: &'static str, size: u64, kind: &str) -> bool {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            let _ = socket.read(&mut buf).await;
            let header = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            socket.write_all(header.as_bytes()).await.unwrap();
            socket.write_all(body).await.unwrap();
        });
        let request = DownloadRequest {
            context: None,
            version: 1, kind: "capture".into(), request_id: uuid::Uuid::new_v4().to_string(),
            url: format!("http://{address}/file.pdf"), expected_size: Some(size), file_type: Some(kind.into()),
        };
        verify(&reqwest::Client::new(), &request).await
    }

    #[tokio::test]
    async fn accepts_archive_mime_aliases_only_with_matching_signature() {
        let rar = b"Rar!\x1a\x07\x01\x00test archive data";
        let html = b"<!doctype html> login page";
        for mime in ["application/x-rar", "application/vnd.rar", "application/x-rar-compressed", "application/octet-stream"] {
            assert!(check_kind(rar, mime, rar.len() as u64, "rar").await);
            assert!(!check_kind(html, mime, html.len() as u64, "rar").await);
        }
        assert!(!check_kind(rar, "text/html", rar.len() as u64, "rar").await);
    }

    #[tokio::test]
    async fn accepts_pdf_and_rejects_login_or_wrong_size() {
        let pdf = b"%PDF-1.7 test document";
        let html = b"<!doctype html> login page";
        assert!(check(pdf, "application/pdf", pdf.len() as u64).await);
        assert!(!check(html, "text/html", html.len() as u64).await);
        assert!(!check(html, "application/pdf", html.len() as u64).await);
        assert!(!check(pdf, "application/pdf", 999).await);
    }
}
