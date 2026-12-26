use reqwest::Url;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn temp_sibling(path: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "state".to_string());
    let tmp_name = format!("{}.{}.{}.tmp", file_name, std::process::id(), counter);
    match path.parent() {
        Some(parent) => parent.join(tmp_name),
        None => PathBuf::from(tmp_name),
    }
}

fn replace_file(tmp: &Path, path: &Path) -> io::Result<()> {
    match fs::rename(tmp, path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            // MoveFileEx on Windows replaces existing files, but keep a conservative
            // fallback in case a filesystem does not support replacing renames.
            if path.exists() {
                fs::remove_file(path)?;
                fs::rename(tmp, path)
            } else {
                Err(first_error)
            }
        }
    }
}

/// Atomically replace an application-owned state file. Never used for download files.
pub fn atomic_write_sync(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = temp_sibling(path);
    let result = (|| -> io::Result<()> {
        fs::write(&tmp, data)?;
        replace_file(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Async counterpart for the JSON state files.
pub async fn atomic_write_async(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = temp_sibling(path);
    let result = (|| async {
        tokio::fs::write(&tmp, data).await?;
        match tokio::fs::rename(&tmp, path).await {
            Ok(()) => Ok(()),
            Err(first_error) => {
                if tokio::fs::try_exists(path).await.unwrap_or(false) {
                    tokio::fs::remove_file(path).await?;
                    tokio::fs::rename(&tmp, path).await
                } else {
                    Err(first_error)
                }
            }
        }
    })()
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    result
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                output.push(((high << 4) | low) as u8);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    output
}

fn percent_decode_utf8(input: &str) -> String {
    String::from_utf8_lossy(&percent_decode(input)).into_owned()
}

fn split_header_parts(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            current.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
            continue;
        }
        if ch == ';' && !in_quotes {
            parts.push(std::mem::take(&mut current));
            continue;
        }
        current.push(ch);
    }
    parts.push(current);
    parts
}

fn unquote_header_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut escaped = false;
        for ch in inner.chars() {
            if escaped {
                out.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        trimmed.to_string()
    }
}

fn decode_extended_value(raw: &str) -> Option<String> {
    let value = unquote_header_value(raw);
    // RFC 5987: charset'language'value
    let mut pieces = value.splitn(3, '\'');
    let charset = pieces.next()?.trim().to_ascii_lowercase();
    let _language = pieces.next()?;
    let encoded = pieces.next()?;
    let bytes = percent_decode(encoded);
    if charset == "iso-8859-1" || charset == "latin1" {
        Some(bytes.into_iter().map(char::from).collect())
    } else {
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

pub fn content_disposition_filename(value: &str) -> Option<String> {
    let mut plain: Option<String> = None;
    let mut extended: Option<String> = None;
    for part in split_header_parts(value) {
        let Some((raw_key, raw_value)) = part.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        if key == "filename*" {
            if let Some(decoded) = decode_extended_value(raw_value) {
                let cleaned = decoded.trim().to_string();
                if !cleaned.is_empty() {
                    extended = Some(cleaned);
                }
            }
        } else if key == "filename" && plain.is_none() {
            let cleaned = unquote_header_value(raw_value).trim().to_string();
            if !cleaned.is_empty() {
                plain = Some(cleaned);
            }
        }
    }
    extended.or(plain)
}

pub fn derive_file_name_from_url(raw_url: &str) -> String {
    let parsed = match Url::parse(raw_url) {
        Ok(url) => url,
        Err(_) => return "download".to_string(),
    };
    let candidate = parsed
        .path_segments()
        .and_then(|segments| segments.filter(|segment| !segment.is_empty()).next_back())
        .map(percent_decode_utf8);
    match candidate {
        Some(name) if !name.trim().is_empty() => sanitize_file_name(&name),
        _ => "download".to_string(),
    }
}

fn is_reserved_windows_name(stem: &str) -> bool {
    let upper = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let bytes = upper.as_bytes();
    if bytes.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && bytes[3].is_ascii_digit()
        && bytes[3] != b'0'
    {
        return true;
    }
    false
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

pub fn sanitize_file_name(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let invalid = ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        cleaned.push(if invalid { '_' } else { ch });
    }
    let mut trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "download".to_string();
    }

    // Keep names comfortably below common Windows path limits while retaining the extension.
    if trimmed.chars().count() > 200 {
        let extension = trimmed
            .rsplit_once('.')
            .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty() && ext.chars().count() <= 20)
            .map(|(_, ext)| format!(".{ext}"))
            .unwrap_or_default();
        let stem_chars = 200usize.saturating_sub(extension.chars().count());
        let stem = trimmed
            .strip_suffix(&extension)
            .unwrap_or(&trimmed)
            .trim_end_matches(['.', ' ']);
        trimmed = format!("{}{}", truncate_chars(stem, stem_chars.max(1)), extension);
        trimmed = trimmed.trim_end_matches(['.', ' ']).to_string();
        if trimmed.is_empty() {
            return "download".to_string();
        }
    }

    let stem = trimmed.split('.').next().unwrap_or("").to_string();
    if is_reserved_windows_name(&stem) {
        trimmed.insert(0, '_');
    }
    trimmed
}

pub fn suffixed_file_name(name: &str, index: u64) -> String {
    match name.rfind('.') {
        Some(dot) if dot > 0 => {
            format!("{} ({}){}", &name[..dot], index, &name[dot..])
        }
        _ => format!("{} ({})", name, index),
    }
}

/// Atomically reserve a file name in `dir` without ever overwriting an existing entry.
/// The file is created with `create_new`, so concurrent downloads and other programs
/// cannot lose data to a time-of-check/time-of-use race.
pub fn reserve_unique_file(dir: &Path, desired_name: &str) -> io::Result<(PathBuf, String, File)> {
    fs::create_dir_all(dir)?;
    let desired = sanitize_file_name(desired_name);
    for index in 0..100_000u64 {
        let candidate = if index == 0 {
            desired.clone()
        } else {
            suffixed_file_name(&desired, index)
        };
        let path = dir.join(&candidate);
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not find an unused file name.",
    ))
}

pub fn open_reserved_file(path: &Path) -> io::Result<File> {
    // Deliberately no create/truncate flags: this only opens the file this app reserved.
    OpenOptions::new().read(true).write(true).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nexload-test-{}-{}-{}",
            label,
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sanitizes_unsafe_names() {
        assert_eq!(sanitize_file_name(" ..\\evil/name.zip "), ".._evil_name.zip");
        assert_eq!(sanitize_file_name(".."), "download");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("bad<>:\"|?*name.txt"), "bad_______name.txt");
        assert_eq!(sanitize_file_name("trailing dots... "), "trailing dots");
        assert_eq!(sanitize_file_name("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_file_name("com1"), "_com1");
        assert_eq!(sanitize_file_name("console.txt"), "console.txt");
    }

    #[test]
    fn suffix_keeps_extension() {
        assert_eq!(suffixed_file_name("file.zip", 1), "file (1).zip");
        assert_eq!(suffixed_file_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(suffixed_file_name("README", 1), "README (1)");
        assert_eq!(suffixed_file_name(".env", 1), ".env (1)");
    }

    #[test]
    fn derives_names_from_urls() {
        assert_eq!(
            derive_file_name_from_url("https://example.com/files/My%20File.zip?token=1"),
            "My File.zip"
        );
        assert_eq!(derive_file_name_from_url("https://example.com/"), "download");
        assert_eq!(
            derive_file_name_from_url("https://example.com/a%2Fb.txt"),
            "a_b.txt"
        );
    }

    #[test]
    fn parses_content_disposition() {
        assert_eq!(
            content_disposition_filename("attachment; filename=\"report final.pdf\""),
            Some("report final.pdf".into())
        );
        assert_eq!(
            content_disposition_filename(
                "attachment; filename=\"fallback.txt\"; filename*=UTF-8''na%C3%AFve%20file.txt"
            ),
            Some("naïve file.txt".into())
        );
        assert_eq!(
            content_disposition_filename("inline; filename=plain.txt; size=42"),
            Some("plain.txt".into())
        );
    }

    #[test]
    fn reservation_never_overwrites() {
        let dir = temp_dir("reserve");
        let existing = dir.join("file.txt");
        fs::write(&existing, b"keep me").unwrap();

        let (path, name, mut file) = reserve_unique_file(&dir, "file.txt").unwrap();
        assert_eq!(name, "file (1).txt");
        assert_eq!(path, dir.join("file (1).txt"));
        use std::io::Write;
        writeln!(file, "new").unwrap();
        drop(file);

        let (_, name2, _) = reserve_unique_file(&dir, "file.txt").unwrap();
        assert_eq!(name2, "file (2).txt");
        assert_eq!(fs::read(&existing).unwrap(), b"keep me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_replaces_state_file() {
        let dir = temp_dir("state");
        let path = dir.join("state.json");
        atomic_write_sync(&path, b"one").unwrap();
        atomic_write_sync(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        let _ = fs::remove_dir_all(&dir);
    }
}
