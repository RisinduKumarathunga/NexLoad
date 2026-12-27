use sha2::{Digest, Sha256};
use std::{fs::File, io::{self, Read}, path::Path};

fn hash_reader(mut reader: impl Read) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 { break; }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn sha256(path: &Path) -> io::Result<String> {
    hash_reader(File::open(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes_known_vectors() {
        assert_eq!(hash_reader(&b"abc"[..]).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hash_reader(&b""[..]).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }
    #[test]
    fn read_errors_are_not_hashes() {
        struct Broken;
        impl Read for Broken { fn read(&mut self, _: &mut [u8]) -> io::Result<usize> { Err(io::Error::other("read failed")) } }
        assert!(hash_reader(Broken).is_err());
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub status: &'static str,
    pub message: String,
}

fn scan_outcome(code: Option<i32>, output: &str) -> ScanResult {
    let text = output.to_ascii_lowercase();
    let result = |status, message: &str| ScanResult { status, message: message.into() };
    // Defender uses exit 2 for both detections and errors. Require explicit evidence.
    if text.contains("failed") || text.contains("error") || text.contains("0x800") {
        return result("couldNotScan", "Defender could not complete the scan.");
    }
    if text.contains("threat detected") || text.contains("threats detected") ||
       text.contains("found a threat") || text.contains("found threats") {
        return result("threat", "Defender reported a threat. Review it in Windows Security.");
    }
    if code == Some(0) && text.contains("scan finished") && text.contains("found no threats") {
        return result("clean", "Defender completed the scan and found no threats.");
    }
    result("couldNotScan", "Defender did not confirm a completed scan.")
}

#[cfg(windows)]
pub fn scan_defender(path: &Path) -> ScanResult {
    use std::{env, process::Command, os::windows::process::CommandExt};
    let unavailable = || ScanResult { status: "couldNotScan", message: "Microsoft Defender is unavailable or could not be started.".into() };
    let Some(root) = env::var_os("ProgramFiles") else { return unavailable(); };
    let executable = Path::new(&root).join("Windows Defender").join("MpCmdRun.exe");
    let output = Command::new(executable)
        .args(["-Scan", "-ScanType", "3", "-File"]).arg(path)
        .arg("-DisableRemediation")
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output();
    match output {
        Ok(out) => {
            let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            scan_outcome(out.status.code(), &text)
        }
        Err(_) => unavailable(),
    }
}

#[cfg(not(windows))]
pub fn scan_defender(_: &Path) -> ScanResult {
    ScanResult { status: "couldNotScan", message: "Microsoft Defender scanning is available on Windows.".into() }
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[test]
    fn only_confirmed_success_is_clean() {
        assert_eq!(scan_outcome(Some(0), "Scan finished. Scanning file found no threats.").status, "clean");
        for (code, text) in [(Some(2), "Scan starting. Failed with hr = 0x800106ba"), (Some(0), "Scan starting"), (None, ""), (Some(2), "Scan finished. found no threats")] {
            assert_eq!(scan_outcome(code, text).status, "couldNotScan");
        }
        assert_eq!(scan_outcome(Some(2), "Threat detected").status, "threat");
    }
}
