//! Option A local IPC: Windows Named Pipe (SDDL-restricted) & Unix Domain Socket (`0600`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::security::ct_eq;

/// Generate a fresh per-process 128-bit random exit token (32 lowercase hex chars).
pub fn generate_exit_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    let pid = std::process::id() as u64;
    let marker = 0u8;
    let stack = &marker as *const u8 as usize as u64;
    let mut s1 = nanos ^ pid.rotate_left(17) ^ stack;
    let mut s2 = nanos.wrapping_mul(0x517c_c1b7_2722_0a95) ^ stack.rotate_right(11);
    let step = |s: &mut u64| -> u64 {
        let mut x = *s;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *s = x;
        x
    };
    let a = step(&mut s1);
    let b = step(&mut s2);
    format!("{a:016x}{b:016x}")
}

/// Platform-appropriate Option A IPC endpoint identifier.
pub fn default_ipc_endpoint(data_dir: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        let _ = data_dir;
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_string());
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for b in user.bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("shade-ipc-{hash:016x}")
    }
    #[cfg(unix)]
    {
        data_dir.join("shade-ipc.sock").to_string_lossy().to_string()
    }
}

pub struct IpcHandle {
    endpoint: String,
    stopped: Arc<AtomicBool>,
    exit_requested: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl IpcHandle {
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn exit_requested(&self) -> bool {
        self.exit_requested.load(Ordering::Acquire)
    }

    pub fn shutdown(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stopped.store(true, Ordering::Release);
        #[cfg(target_os = "windows")]
        {
            let _ = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!(r"\\.\pipe\{}", self.endpoint));
        }
        #[cfg(unix)]
        {
            let _ = ipc_ping(&self.endpoint);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.endpoint);
        }
    }
}

impl Drop for IpcHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

pub struct IpcServer;

impl IpcServer {
    pub fn start(endpoint: String, exit_token: String) -> Result<IpcHandle, String> {
        let stopped = Arc::new(AtomicBool::new(false));
        let exit_requested = Arc::new(AtomicBool::new(false));
        let thread = start_impl(&endpoint, exit_token, Arc::clone(&stopped), Arc::clone(&exit_requested))?;
        Ok(IpcHandle {
            endpoint,
            stopped,
            exit_requested,
            thread: Some(thread),
        })
    }
}

fn process_command(line: &str, expected_token: &str, exit_requested: &AtomicBool) -> &'static str {
    let cmd = line.trim();
    if cmd == "PING" {
        "PONG\n"
    } else if cmd == "SHOW" {
        "OK\n"
    } else if let Some(tok) = cmd.strip_prefix("exit_for_update ") {
        if ct_eq(tok.trim().as_bytes(), expected_token.as_bytes()) {
            exit_requested.store(true, Ordering::Release);
            "OK\n"
        } else {
            "DENIED\n"
        }
    } else {
        "ERR\n"
    }
}

#[cfg(unix)]
fn start_impl(
    endpoint: &str,
    exit_token: String,
    stopped: Arc<AtomicBool>,
    exit_requested: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    if let Some(parent) = Path::new(endpoint).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(endpoint);
    let listener = UnixListener::bind(endpoint)
        .map_err(|err| format!("failed to bind Unix IPC socket: {err}"))?;
    let _ = std::fs::set_permissions(endpoint, std::fs::Permissions::from_mode(0o600));

    Ok(std::thread::spawn(move || {
        for incoming in listener.incoming() {
            if stopped.load(Ordering::Acquire) {
                break;
            }
            let Ok(mut stream) = incoming else { continue };
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_ok() {
                let reply = process_command(&line, &exit_token, &exit_requested);
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        }
    }))
}

#[cfg(unix)]
pub fn ipc_send(endpoint: &str, msg: &str) -> Result<String, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let mut stream =
        UnixStream::connect(endpoint).map_err(|err| format!("IPC connect failed: {err}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    stream
        .write_all(format!("{msg}\n").as_bytes())
        .map_err(|err| format!("IPC write failed: {err}"))?;
    let _ = stream.flush();
    let mut reply = String::new();
    let mut reader = BufReader::new(stream);
    reader
        .read_line(&mut reply)
        .map_err(|err| format!("IPC read failed: {err}"))?;
    Ok(reply.trim().to_string())
}

#[cfg(target_os = "windows")]
fn start_impl(
    endpoint: &str,
    exit_token: String,
    stopped: Arc<AtomicBool>,
    exit_requested: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, String> {
    use std::ffi::c_void;

    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const INVALID_HANDLE_VALUE: isize = -1;
    const SDDL_REVISION_1: u32 = 1;

    #[repr(C)]
    struct SecurityAttributes {
        n_length: u32,
        lp_security_descriptor: *mut c_void,
        b_inherit_handle: i32,
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            string_sd: *const u16,
            string_sd_revision: u32,
            sd: *mut *mut c_void,
            sd_size: *mut u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *const SecurityAttributes,
        ) -> isize;
        fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: isize) -> i32;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            h_file: isize,
            lp_buffer: *const u8,
            n_number_of_bytes_to_write: u32,
            lp_number_of_bytes_written: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn FlushFileBuffers(h_file: isize) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    let pipe_path: Vec<u16> = format!(r"\\.\pipe\{endpoint}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SDDL: SYSTEM (SY), Built-in Administrators (BA), Interactive User (IU) only.
    let sddl: Vec<u16> = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    Ok(std::thread::spawn(move || {
        let mut sd: *mut c_void = std::ptr::null_mut();
        let sd_ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        let sa = SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            lp_security_descriptor: if sd_ok != 0 { sd } else { std::ptr::null_mut() },
            b_inherit_handle: 0,
        };

        while !stopped.load(Ordering::Acquire) {
            let pipe = unsafe {
                CreateNamedPipeW(
                    pipe_path.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    1024,
                    1024,
                    500,
                    if sd_ok != 0 { &sa } else { std::ptr::null() },
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                break;
            }
            let _ = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };
            if stopped.load(Ordering::Acquire) {
                unsafe {
                    DisconnectNamedPipe(pipe);
                    CloseHandle(pipe);
                }
                break;
            }
            let mut buf = [0u8; 512];
            let mut read_n = 0u32;
            let ok = unsafe {
                ReadFile(
                    pipe,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read_n,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 && read_n > 0 {
                let line = String::from_utf8_lossy(&buf[..read_n as usize]);
                let reply = process_command(&line, &exit_token, &exit_requested);
                let mut written = 0u32;
                unsafe {
                    WriteFile(
                        pipe,
                        reply.as_ptr(),
                        reply.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    FlushFileBuffers(pipe);
                }
            }
            unsafe {
                DisconnectNamedPipe(pipe);
                CloseHandle(pipe);
            }
        }
        if sd_ok != 0 && !sd.is_null() {
            unsafe {
                LocalFree(sd);
            }
        }
    }))
}

#[cfg(target_os = "windows")]
pub fn ipc_send(endpoint: &str, msg: &str) -> Result<String, String> {
    use std::fs::OpenOptions;
    use std::io::{Read, Write};

    let pipe_path = format!(r"\\.\pipe\{endpoint}");
    let mut last_err = None;
    let mut file_opt = None;
    for _ in 0..5 {
        match OpenOptions::new().read(true).write(true).open(&pipe_path) {
            Ok(f) => {
                file_opt = Some(f);
                break;
            }
            Err(err) => {
                last_err = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
    let mut file = file_opt.ok_or_else(|| {
        format!(
            "IPC pipe open failed: {}",
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown error".to_string())
        )
    })?;
    file.write_all(format!("{msg}\n").as_bytes())
        .map_err(|err| format!("IPC pipe write failed: {err}"))?;
    file.flush()
        .map_err(|err| format!("IPC pipe flush failed: {err}"))?;
    let mut buf = [0u8; 256];
    let n = file
        .read(&mut buf)
        .map_err(|err| format!("IPC pipe read failed: {err}"))?;
    Ok(String::from_utf8_lossy(&buf[..n]).trim().to_string())
}

pub fn ipc_ping(endpoint: &str) -> bool {
    ipc_send(endpoint, "PING").map(|r| r == "PONG").unwrap_or(false)
}

pub fn ipc_request_exit(endpoint: &str, token: &str) -> Result<bool, String> {
    let reply = ipc_send(endpoint, &format!("exit_for_update {token}"))?;
    Ok(reply == "OK")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_ping_and_exit_token_enforcement() {
        let dir = std::env::temp_dir().join(format!("shade-ipc-test-{}", std::process::id()));
        let endpoint = default_ipc_endpoint(&dir);
        let token = generate_exit_token();
        let srv = IpcServer::start(endpoint.clone(), token.clone()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(ipc_ping(&endpoint));
        assert!(!ipc_request_exit(&endpoint, "wrong-token").unwrap());
        assert!(!srv.exit_requested());
        assert!(ipc_request_exit(&endpoint, &token).unwrap());
        assert!(srv.exit_requested());
        srv.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
