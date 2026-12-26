use std::{io, mem::{size_of, zeroed}, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
        OpenProcess, UpdateProcThreadAttribute, PROCESS_INFORMATION, PROCESS_CREATE_PROCESS,
        PROCESS_QUERY_LIMITED_INFORMATION, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
        STARTUPINFOEXW, EXTENDED_STARTUPINFO_PRESENT, CREATE_UNICODE_ENVIRONMENT,
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};

// The shell is the parent of the new process, so the browser's job is not inherited.
// Refuse to use a shell belonging to another Windows user.
pub fn launch(exe: &Path) -> io::Result<()> {
    unsafe {
        let window = GetShellWindow();
        if window.is_null() { return Err(io::Error::other("Desktop shell unavailable")); }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let parent = OpenProcess(PROCESS_CREATE_PROCESS | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if parent.is_null() { return Err(io::Error::last_os_error()); }
        let result = launch_with_parent(exe, parent);
        CloseHandle(parent);
        result
    }
}

unsafe fn launch_with_parent(exe: &Path, parent: HANDLE) -> io::Result<()> {
    if !crate::native_pipe::is_current_user_process(parent)? {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Desktop shell belongs to another user"));
    }
    let mut size = 0usize;
    InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut size);
    let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
    let attributes = storage.as_mut_ptr().cast();
    if InitializeProcThreadAttributeList(attributes, 1, 0, &mut size) == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = (|| {
        if UpdateProcThreadAttribute(attributes, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
            (&parent as *const HANDLE).cast(), size_of::<HANDLE>(), ptr::null_mut(), ptr::null()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let app: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut command: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
        let directory: Vec<u16> = exe.parent().ok_or_else(|| io::Error::other("Missing app directory"))?
            .as_os_str().encode_wide().chain(Some(0)).collect();
        let mut startup: STARTUPINFOEXW = zeroed();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes;
        let mut process: PROCESS_INFORMATION = zeroed();
        if CreateProcessW(app.as_ptr(), command.as_mut_ptr(), ptr::null(), ptr::null(), 0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT, ptr::null(), directory.as_ptr(),
            &startup.StartupInfo, &mut process) == 0 {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
        Ok(())
    })();
    DeleteProcThreadAttributeList(attributes);
    result
}
