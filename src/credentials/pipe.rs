use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

#[cfg(unix)]
pub(super) fn reader(dir: &Path, publish: impl FnOnce() -> io::Result<()>) -> io::Result<File> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = dir.join("reply");
    let name = CString::new(path.as_os_str().as_bytes())?;
    // The FIFO lives inside the app's private session directory.
    if unsafe { libc::mkfifo(name.as_ptr(), 0o600) } != 0 {
        return Err(io::Error::last_os_error());
    }
    publish()?;
    File::open(path)
}

#[cfg(unix)]
pub(super) fn writer(dir: &Path, _pid: u32) -> io::Result<File> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    // A helper that has already exited must never block the UI in open().
    let file = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(dir.join("reply"))?;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

#[cfg(windows)]
fn name(dir: &Path) -> std::path::PathBuf {
    Path::new(r"\\.\pipe").join(dir.file_name().unwrap())
}

#[cfg(windows)]
pub(super) fn reader(dir: &Path, publish: impl FnOnce() -> io::Result<()>) -> io::Result<File> {
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
    };
    let name: Vec<_> = name(dir).as_os_str().encode_wide().chain([0]).collect();
    // The credential helper owns the only inbound instance before the UI learns its name.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            4096,
            0,
            std::ptr::null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let pipe = unsafe { File::from_raw_handle(handle as _) };
    publish()?;
    if unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
            return Err(error);
        }
    }
    Ok(pipe)
}

#[cfg(windows)]
pub(super) fn writer(dir: &Path, pid: u32) -> io::Result<File> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    // Anonymous impersonation level, and the same helper that registered in the private directory.
    let file = OpenOptions::new()
        .write(true)
        .security_qos_flags(0)
        .open(name(dir))?;
    let mut server = 0;
    if unsafe { GetNamedPipeServerProcessId(file.as_raw_handle() as _, &mut server) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if server != pid {
        return Err(io::Error::other("The sign-in helper has exited."));
    }
    Ok(file)
}
