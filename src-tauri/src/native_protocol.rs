use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

pub const MAX_FRAME: usize = 64 * 1024;
pub const EXTENSION_ID: &str = "jmkikibijlpcmekananblcbclolgnmli";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<BrowserContext>,
    pub version: u8,
    pub kind: String,
    pub request_id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_type: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserContext {
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub cookie: Option<String>,
}
impl std::fmt::Debug for BrowserContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("BrowserContext [redacted]") }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_types: Option<Vec<String>>,
    pub version: u8,
    pub status: String,
}

pub fn reply(status: &str) -> Reply {
    Reply { version: 1, status: status.to_owned(), capture_types: None }
}

pub fn valid_request(request: &DownloadRequest) -> bool {
    if request.context.as_ref().is_some_and(|c| {
        [&c.referer, &c.user_agent, &c.cookie].iter().any(|v| v.as_ref().is_some_and(|s| s.len() > 16_384 || reqwest::header::HeaderValue::from_str(s).is_err()))
            || c.referer.as_ref().is_some_and(|r| !reqwest::Url::parse(r).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none()))
    }) { return false; }
    if request.version != 1 || !matches!(request.kind.as_str(), "download" | "capture" | "focus") || request.url.len() > 16_384
        || !uuid::Uuid::parse_str(&request.request_id).is_ok_and(|id| id.get_version_num() == 4) {
        return false;
    }
    if request.kind == "capture" && (request.expected_size.is_some_and(|n| n == 0)
        || !request.file_type.as_deref().is_some_and(|t| matches!(t, "pdf" | "zip" | "rar" | "7z" | "png" | "jpg" | "jpeg" | "mp4" | "mp3" | "webm" | "wav" | "flac"))) {
        return false;
    }
    match reqwest::Url::parse(&request.url) {
        Ok(url) => matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        Err(_) => false,
    }
}

pub fn read_frame(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut prefix = [0u8; 4];
    input.read_exact(&mut prefix)?;
    let size = u32::from_ne_bytes(prefix) as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid frame size"));
    }
    let mut data = vec![0; size];
    input.read_exact(&mut data)?;
    Ok(data)
}

pub fn write_frame(output: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    if data.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Frame too large"));
    }
    output.write_all(&(data.len() as u32).to_ne_bytes())?;
    output.write_all(&data)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_urls_and_frames() {
        for (url, valid) in [
            ("https://example.com/file.zip", true),
            ("http://example.com/file", true),
            ("file:///tmp/file", false),
            ("javascript:alert(1)", false),
            ("https://user:pass@example.com/", false),
        ] {
            assert_eq!(valid_request(&DownloadRequest { context: None, version: 1, kind: "download".into(), request_id: uuid::Uuid::new_v4().to_string(), url: url.into(), expected_size: None, file_type: None }), valid);
        }
        let mut data = Vec::new();
        write_frame(&mut data, &reply("accepted")).unwrap();
        let decoded: Reply = serde_json::from_slice(&read_frame(&mut data.as_slice()).unwrap()).unwrap();
        assert_eq!(decoded.status, "accepted");
        assert!(read_frame(&mut u32::MAX.to_ne_bytes().as_slice()).is_err());
    }
}
