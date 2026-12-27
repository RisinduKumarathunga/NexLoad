use serde::{Deserialize, Serialize};
use std::time::Instant;

pub const MAX_CONNECTIONS: usize = 8;
/// Smallest amount of data worth giving its own connection.
pub const SEGMENT_UNIT: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Videos,
    Music,
    Documents,
    Programs,
    Compressed,
    Images,
    Other,
}

impl Category {
    pub fn for_file_name(file_name: &str) -> Self {
        let lower = file_name.to_lowercase();
        if lower.ends_with(".tar.gz")
            || lower.ends_with(".tar.bz2")
            || lower.ends_with(".tar.xz")
            || lower.ends_with(".tar.zst")
        {
            return Self::Compressed;
        }
        let ext = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
        let groups: &[(&[&str], Category)] = &[
            (
                &[
                    "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg",
                ],
                Self::Videos,
            ),
            (
                &["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma"],
                Self::Music,
            ),
            (
                &[
                    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "odt",
                    "epub", "csv", "md",
                ],
                Self::Documents,
            ),
            (
                &[
                    "exe", "msi", "iso", "dmg", "pkg", "deb", "rpm", "appimage", "apk",
                ],
                Self::Programs,
            ),
            (
                &[
                    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst",
                ],
                Self::Compressed,
            ),
            (
                &[
                    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tiff", "heic", "avif",
                ],
                Self::Images,
            ),
        ];
        for (extensions, category) in groups {
            if extensions.contains(&ext) {
                return *category;
            }
        }
        Self::Other
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub url: String,
    pub file_name: String,
    pub save_dir: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub status: DownloadStatus,
    pub speed: u64,
    pub category: Category,
    pub connections: u32,
    pub resumable: bool,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed: u64,
    pub status: DownloadStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_capture_types")]
    pub capture_types: Vec<String>,
    #[serde(default)]
    pub capture_types_version: u8,
    pub start_with_system: bool,
    #[serde(default)]
    pub clipboard_monitor: bool,
    #[serde(default)]
    pub autostart_initialized: bool,
    pub notify_on_complete: bool,
    pub theme: String,
    pub language: String,
    pub save_dir: String,
    pub max_concurrent: u32,
    pub auto_sort: bool,
    pub download_limit: u64,
    pub upload_limit: u64,
    pub proxy_mode: String,
    pub proxy_url: String,
}

pub const CAPTURE_TYPES: &[&str] = &["pdf", "zip", "rar", "7z", "png", "jpg", "jpeg", "mp4", "mp3", "webm", "wav", "flac"];
fn default_capture_types() -> Vec<String> { ["pdf", "zip", "rar", "7z", "mp4"].map(str::to_owned).to_vec() }

impl Settings {
    pub fn with_defaults(save_dir: String) -> Self {
        Self {
            capture_types: default_capture_types(),
            capture_types_version: 1,
            start_with_system: false,
            clipboard_monitor: false,
            autostart_initialized: true,
            notify_on_complete: true,
            theme: "dark".into(),
            language: "en".into(),
            save_dir,
            max_concurrent: 3,
            auto_sort: true,
            download_limit: 15 * 1024 * 1024,
            upload_limit: 2 * 1024 * 1024,
            proxy_mode: "none".into(),
            proxy_url: String::new(),
        }
    }

    pub fn normalized(mut self) -> Self {
        // Upgrade the previous untouched default selection. Preserve customized lists.
        if self.capture_types_version == 0 {
            if self.capture_types == ["pdf", "zip", "mp4"] { self.capture_types = default_capture_types(); }
            self.capture_types_version = 1;
        }
        self.capture_types = CAPTURE_TYPES.iter().filter(|t| self.capture_types.iter().any(|v| v.trim().trim_start_matches('.').eq_ignore_ascii_case(t))).map(|t| t.to_string()).collect();
        self.save_dir = self.save_dir.trim().to_string();
        self.proxy_url = self.proxy_url.trim().to_string();
        self.max_concurrent = self.max_concurrent.clamp(1, 10);
        self.theme = "dark".into();
        self.language = "en".into();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub name: String,
    pub mount_point: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSnapshot {
    pub revision: u64,
    pub downloads: Vec<Download>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadsPayload {
    pub revision: u64,
    pub downloads: Vec<Download>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressPayload {
    pub revision: u64,
    pub items: Vec<ProgressEvent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoticePayload {
    pub kind: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Validator {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Validator {
    pub fn is_empty(&self) -> bool {
        self.etag.is_none() && self.last_modified.is_none()
    }

    /// The value suitable for an `If-Range` header. Weak ETags cannot be used.
    pub fn if_range(&self) -> Option<&str> {
        if let Some(etag) = &self.etag {
            if !etag.starts_with("W/") && !etag.starts_with("w/") {
                return Some(etag);
            }
        }
        self.last_modified.as_deref()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Segment {
    pub start: u64,
    /// Inclusive end offset.
    pub end: u64,
    pub downloaded: u64,
}

impl Segment {
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    pub fn remaining(&self) -> u64 {
        self.len().saturating_sub(self.downloaded)
    }

    pub fn complete(&self) -> bool {
        self.remaining() == 0
    }

    pub fn next_offset(&self) -> u64 {
        self.start + self.downloaded
    }
}

pub fn segment_count(total: u64) -> usize {
    if total == 0 {
        return 0;
    }
    let wanted = total.div_ceil(SEGMENT_UNIT).max(1);
    wanted.min(MAX_CONNECTIONS as u64) as usize
}

pub fn build_segments(total: u64) -> Vec<Segment> {
    let count = segment_count(total) as u64;
    if count == 0 {
        return Vec::new();
    }
    let base = total / count;
    let extra = total % count;
    let mut cursor = 0u64;
    let mut segments = Vec::with_capacity(count as usize);
    for index in 0..count {
        let len = base + u64::from(index < extra);
        let start = cursor;
        let end = start + len - 1;
        segments.push(Segment {
            start,
            end,
            downloaded: 0,
        });
        cursor = end + 1;
    }
    segments
}

/// Segments must be contiguous, cover the whole file and have valid progress.
pub fn segments_are_valid(segments: &[Segment], total: u64) -> bool {
    if segments.is_empty() || total == 0 {
        return false;
    }
    let mut cursor = 0u64;
    for segment in segments {
        if segment.start != cursor || segment.end < segment.start {
            return false;
        }
        let len = segment.len();
        if segment.downloaded > len {
            return false;
        }
        cursor = match segment.end.checked_add(1) {
            Some(next) => next,
            None => return false,
        };
    }
    cursor == total
}

pub fn downloaded_from_segments(segments: &[Segment]) -> u64 {
    segments.iter().map(|segment| segment.downloaded).sum()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadEntry {
    #[serde(skip)]
    pub browser_client: Option<reqwest::Client>,
    pub id: String,
    pub url: String,
    pub file_name: String,
    pub save_dir: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub status: DownloadStatus,
    #[serde(default)]
    pub speed: u64,
    pub category: Category,
    #[serde(default)]
    pub connections: u32,
    pub resumable: bool,
    pub error: Option<String>,
    pub created_at: i64,

    // Engine-private fields persisted alongside the public record.
    #[serde(default)]
    pub custom_file_name: bool,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub validator: Option<Validator>,
    #[serde(default)]
    pub segments: Vec<Segment>,

    #[serde(skip)]
    pub run_id: u64,
    #[serde(skip)]
    pub sample_bytes: u64,
    #[serde(skip)]
    pub sample_at: Option<Instant>,
}

impl DownloadEntry {
    pub fn to_public(&self) -> Download {
        Download {
            id: self.id.clone(),
            url: self.url.clone(),
            file_name: self.file_name.clone(),
            save_dir: self.save_dir.clone(),
            total_bytes: self.total_bytes,
            downloaded_bytes: self.downloaded_bytes,
            status: self.status,
            speed: if self.status == DownloadStatus::Downloading {
                self.speed
            } else {
                0
            },
            category: self.category,
            connections: self.connections,
            resumable: self.resumable,
            error: self.error.clone(),
            created_at: self.created_at,
        }
    }

    pub fn to_progress(&self) -> ProgressEvent {
        ProgressEvent {
            id: self.id.clone(),
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            speed: if self.status == DownloadStatus::Downloading {
                self.speed
            } else {
                0
            },
            status: self.status,
            error: self.error.clone(),
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_builder_covers_file_exactly() {
        for total in [1u64, 2, 1_048_575, 1_048_576, 1_048_577, 10_000_003, 100_000_000] {
            let segments = build_segments(total);
            assert!(segments_are_valid(&segments, total), "total {total}");
            assert_eq!(downloaded_from_segments(&segments), 0);
            let covered: u64 = segments.iter().map(Segment::len).sum();
            assert_eq!(covered, total);
            assert!(segments.len() <= MAX_CONNECTIONS);
        }
    }

    #[test]
    fn segment_validation_rejects_gaps_and_overlaps() {
        let mut segments = build_segments(3 * 1_048_576);
        assert!(segments_are_valid(&segments, 3 * 1_048_576));
        segments[1].start += 1;
        assert!(!segments_are_valid(&segments, 3 * 1_048_576));
        let mut segments = build_segments(2 * 1_048_576);
        segments[0].downloaded = segments[0].len() + 1;
        assert!(!segments_are_valid(&segments, 2 * 1_048_576));
    }

    #[test]
    fn upgrades_legacy_capture_defaults_and_preserves_custom_lists() {
        let mut defaults = Settings::with_defaults("downloads".into());
        defaults.capture_types_version = 0;
        defaults.capture_types = ["pdf", "zip", "mp4"].map(str::to_owned).to_vec();
        assert!(defaults.normalized().capture_types.contains(&"rar".to_string()));
        let mut custom = Settings::with_defaults("downloads".into());
        custom.capture_types_version = 0;
        custom.capture_types = vec!["pdf".into()];
        assert_eq!(custom.normalized().capture_types, vec!["pdf"]);
    }

    #[test]
    fn categories_match_frontend_rules() {
        assert_eq!(Category::for_file_name("archive.tar.gz"), Category::Compressed);
        assert_eq!(Category::for_file_name("movie.MP4"), Category::Videos);
        assert_eq!(Category::for_file_name("song.flac"), Category::Music);
        assert_eq!(Category::for_file_name("manual.pdf"), Category::Documents);
        assert_eq!(Category::for_file_name("setup.exe"), Category::Programs);
        assert_eq!(Category::for_file_name("photo.webp"), Category::Images);
        assert_eq!(Category::for_file_name("README"), Category::Other);
    }

    #[test]
    fn weak_etags_are_not_sent_in_if_range() {
        let weak = Validator {
            etag: Some("W/\"abc\"".into()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
        };
        assert_eq!(weak.if_range(), Some("Wed, 21 Oct 2015 07:28:00 GMT"));
        let strong = Validator {
            etag: Some("\"abc\"".into()),
            last_modified: None,
        };
        assert_eq!(strong.if_range(), Some("\"abc\""));
    }
}
