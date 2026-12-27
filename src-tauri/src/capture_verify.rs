use crate::native_protocol::DownloadRequest;
use futures_util::StreamExt;

pub async fn verify(client: &reqwest::Client, request: &DownloadRequest) -> bool {
    let Some(kind) = request.file_type.as_deref() else { return false; };
    let response = match client.get(&request.url).header(reqwest::header::ACCEPT_ENCODING, "identity")
        .timeout(std::time::Duration::from_secs(12)).send().await {
        Ok(response) if response.status() == reqwest::StatusCode::OK => response,
        _ => return false,
    };
    if !response.content_length().is_some_and(|size| size > 0 && request.expected_size.map_or(true, |expected| expected == size)) { return false; }
    let mime = response.headers().get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok()).unwrap_or("")
        .split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mime_ok = match kind {
        "pdf" => mime == "application/pdf",
        "zip" => matches!(mime.as_str(), "application/zip" | "application/x-zip-compressed"),
        "rar" => matches!(mime.as_str(), "application/vnd.rar" | "application/x-rar-compressed"),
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
    if !mime_ok { return false; }
    let mut stream = response.bytes_stream();
    let mut prefix = Vec::new();
    while prefix.len() < 12 {
        match stream.next().await {
            Some(Ok(chunk)) if !chunk.is_empty() => {
                prefix.extend_from_slice(&chunk[..chunk.len().min(12 - prefix.len())]);
            }
            _ => return false,
        }
    }
    match kind {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn check(body: &'static [u8], mime: &'static str, size: u64) -> bool {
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
            url: format!("http://{address}/file.pdf"), expected_size: Some(size), file_type: Some("pdf".into()),
        };
        verify(&reqwest::Client::new(), &request).await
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
