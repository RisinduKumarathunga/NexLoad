// Only direct HTTP file URLs leave this module. Other clipboard data is discarded.
fn direct_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 8192 || text.chars().any(char::is_whitespace) { return None; }
    let url = reqwest::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() ||
        !url.username().is_empty() || url.password().is_some() { return None; }
    let name = url.path_segments()?.next_back()?;
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    const FILE_TYPES: &[&str] = &["zip","rar","7z","tar","gz","bz2","xz","zst","pdf","exe","msi","iso","dmg","apk","deb","rpm","mp4","mkv","webm","mov","avi","mp3","wav","flac","ogg","m4a","png","jpg","jpeg","gif","webp","doc","docx","xls","xlsx","ppt","pptx","epub","txt","csv"];
    FILE_TYPES.contains(&ext.as_str()).then(|| url.to_string())
}

#[cfg(windows)]
pub fn file_link() -> Option<String> {
    use windows_sys::Win32::System::{
        DataExchange::{OpenClipboard, CloseClipboard, GetClipboardData},
        Memory::{GlobalLock, GlobalUnlock, GlobalSize},
    };
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 { return None; }
        struct Close;
        impl Drop for Close { fn drop(&mut self) { unsafe { CloseClipboard(); } } }
        let _close = Close;
        let handle = GetClipboardData(13); // CF_UNICODETEXT
        if handle.is_null() { return None; }
        let bytes = GlobalSize(handle);
        if bytes == 0 || bytes > 16386 { return None; }
        let ptr = GlobalLock(handle) as *const u16;
        if ptr.is_null() { return None; }
        let units = std::slice::from_raw_parts(ptr, bytes / 2);
        let end = units.iter().position(|c| *c == 0).unwrap_or(units.len());
        let text = String::from_utf16(&units[..end]).ok();
        GlobalUnlock(handle);
        text.and_then(|s| direct_link(&s))
    }
}

#[cfg(not(windows))]
pub fn file_link() -> Option<String> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_direct_file_links_are_returned() {
        assert!(direct_link(" https://example.com/file.ZIP?token=x ").is_some());
        for text in ["private notes", "https://example.com/page", "https://example.com/file.html", "file:///tmp/a.zip", "https://user:pass@example.com/a.zip", "https://example.com/a.zip\nsecret"] {
            assert!(direct_link(text).is_none(), "{text}");
        }
    }
}
