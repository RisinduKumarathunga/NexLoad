use crate::models::Drive;

#[cfg(windows)]
pub fn list_drives() -> Vec<Drive> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW,
    };

    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for index in 0..26u32 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = (b'A' + index as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = OsStr::new(&root)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut available = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                &mut total,
                &mut free,
            )
        };
        // Empty optical drives/floppy drives fail here; they are not useful targets.
        if ok == 0 || total == 0 {
            continue;
        }

        let mut label_buffer = [0u16; 128];
        let label_ok = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                label_buffer.as_mut_ptr(),
                label_buffer.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let label = if label_ok != 0 {
            let len = label_buffer
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(label_buffer.len());
            String::from_utf16_lossy(&label_buffer[..len])
        } else {
            String::new()
        };

        let name = if label.trim().is_empty() {
            format!("Local Disk ({letter}:)")
        } else {
            format!("{} ({letter}:)", label.trim())
        };
        drives.push(Drive {
            name,
            mount_point: root,
            total_bytes: total,
            available_bytes: available,
        });
    }
    drives
}

#[cfg(not(windows))]
pub fn list_drives() -> Vec<Drive> {
    Vec::new()
}
