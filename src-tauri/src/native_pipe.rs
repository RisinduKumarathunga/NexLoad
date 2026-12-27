use std::{io, mem::{size_of, zeroed}, ptr};
use std::os::windows::ffi::OsStrExt;
use std::ffi::OsStr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    Security::{
        GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER, SECURITY_ATTRIBUTES,
        Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW},
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn process_sid(process: HANDLE) -> io::Result<String> {
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut size = 0;
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size);
        let mut buffer = vec![0usize; (size as usize + size_of::<usize>() - 1) / size_of::<usize>()];
        let ok = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(), size, &mut size);
        if ok == 0 {
            let error = io::Error::last_os_error();
            CloseHandle(token);
            return Err(error);
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = ptr::null_mut();
        let ok = ConvertSidToStringSidW(user.User.Sid, &mut text);
        if ok == 0 {
            let error = io::Error::last_os_error();
            CloseHandle(token);
            return Err(error);
        }
        let mut len = 0;
        while *text.add(len) != 0 { len += 1; }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        CloseHandle(token);
        Ok(sid)
    }
}

pub fn is_current_user_process(process: HANDLE) -> io::Result<bool> {
    Ok(process_sid(process)? == current_sid()?)
}

fn current_sid() -> io::Result<String> {
    process_sid(unsafe { GetCurrentProcess() })
}

pub fn verify_server(client: &tokio::net::windows::named_pipe::NamedPipeClient) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() { return Err(io::Error::last_os_error()); }
        let sid = process_sid(process);
        CloseHandle(process);
        if sid? != current_sid()? {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Pipe owner does not match"));
        }
        Ok(pid)
    }
}

pub fn pipe_name() -> io::Result<String> {
    Ok(format!(r"\\.\pipe\NexLoad.Native.{}", current_sid()?))
}

pub fn create_server() -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {

    let sid = current_sid()?;
    let name = format!(r"\\.\pipe\NexLoad.Native.{sid}");
    create_server_at(&name, &sid)
}

fn create_server_at(name: &str, sid: &str) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
    unsafe {
        let mut descriptor = ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, ptr::null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut attrs: SECURITY_ATTRIBUTES = zeroed();
        attrs.nLength = size_of::<SECURITY_ATTRIBUTES>() as u32;
        attrs.lpSecurityDescriptor = descriptor;
        let result = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&mut attrs as *mut SECURITY_ATTRIBUTES).cast());
        LocalFree(descriptor);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ClientOptions;

    #[tokio::test]
    async fn current_user_pipe_connects_and_rejects_second_server() {
        let sid = current_sid().unwrap();
        let name = format!(r"\\.\pipe\NexLoad.Test.{}", uuid::Uuid::new_v4());
        let mut server = create_server_at(&name, &sid).unwrap();
        assert!(create_server_at(&name, &sid).is_err());
        let mut client = ClientOptions::new().open(&name).unwrap();
        verify_server(&client).unwrap();
        server.connect().await.unwrap();
        client.write_all(b"test").await.unwrap();
        let mut data = [0; 4];
        server.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"test");
    }
}