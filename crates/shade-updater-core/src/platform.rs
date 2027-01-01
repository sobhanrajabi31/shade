//! Cross-platform install helpers: data dir, startup hygiene, retry loop, archive extraction,
//! PID-reuse-safe exit wait, and `--token-stdin` silent updater launch.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use crate::ipc::ipc_ping;

/// Per-user writable data directory for S·H·A·D·E updater cache & `version.txt`.
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("SHADE");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("SHADE");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("shade");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("shade");
        }
    }
    std::env::temp_dir().join("shade")
}

/// Write `<data_dir>/version.txt` only when content changed.
pub fn sync_version_file(data_dir: &Path, version_str: &str) {
    let path = data_dir.join("version.txt");
    if let Ok(existing) = fs::read_to_string(&path) {
        if existing.trim() == version_str.trim() {
            return;
        }
    }
    let _ = fs::create_dir_all(data_dir);
    let _ = fs::write(path, format!("{version_str}\n"));
}

/// Clean up `.old` binaries and `update-staging-*` directories older than 1 hour.
pub fn startup_hygiene(install_dir: &Path, data_dir: &Path) {
    for name in [
        "shade.exe.old",
        "shade.old",
        "shade-updater.exe.old",
        "shade-updater.old",
        ".shade-updater.exe.old",
        ".SHADE.app.old",
    ] {
        let p = install_dir.join(name);
        if p.exists() {
            let _ = if p.is_dir() {
                fs::remove_dir_all(&p)
            } else {
                fs::remove_file(&p)
            };
        }
    }
    if let Ok(entries) = fs::read_dir(data_dir) {
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_staging = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("update-staging"))
                .unwrap_or(false);
            if !is_staging {
                continue;
            }
            let too_old = fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .map(|age| age > Duration::from_secs(3600))
                .unwrap_or(false);
            if too_old {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }
}

/// Retry transient filesystem operations (Windows Defender / indexer locks) with 150ms backoff.
pub fn retry_fs_op<F, T>(mut op: F) -> io::Result<T>
where
    F: FnMut() -> io::Result<T>,
{
    let mut last_err = None;
    for _ in 0..15 {
        match op() {
            Ok(val) => return Ok(val),
            Err(err) => {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("filesystem retry exhausted")))
}

fn is_allowed_binary(file_name: &str) -> bool {
    matches!(
        file_name,
        "shade" | "shade.exe" | "shade-updater" | "shade-updater.exe"
    )
}

/// Extract ONLY `shade` and `shade-updater` binaries from a `.zip` or `.tar.gz` archive.
/// Never modifies or overwrites the portable `core/` browser engine directory.
pub fn extract_update_binaries(archive_path: &Path, dest_dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("failed to create extract dir: {err}"))?;
    let name = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut extracted = Vec::new();

    if name.ends_with(".zip") {
        let file = File::open(archive_path).map_err(|err| format!("open zip failed: {err}"))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|err| format!("invalid zip archive: {err}"))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|err| format!("zip entry error: {err}"))?;
            let Some(enclosed) = entry.enclosed_name() else {
                continue;
            };
            let Some(fname) = enclosed.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_allowed_binary(fname) || entry.is_dir() {
                continue;
            }
            let out_path = dest_dir.join(fname);
            let mut out =
                File::create(&out_path).map_err(|err| format!("create {fname} failed: {err}"))?;
            io::copy(&mut entry, &mut out).map_err(|err| format!("extract {fname} failed: {err}"))?;
            set_executable_if_unix(&out_path);
            extracted.push(out_path);
        }
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let file = File::open(archive_path).map_err(|err| format!("open tar.gz failed: {err}"))?;
        let dec = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(dec);
        let entries = archive.entries().map_err(|err| format!("invalid tar archive: {err}"))?;
        for item in entries {
            let mut entry = item.map_err(|err| format!("tar entry error: {err}"))?;
            let path = entry.path().map_err(|err| format!("tar path error: {err}"))?;
            if path.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir)) {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) else {
                continue;
            };
            drop(path);
            if !is_allowed_binary(&fname) {
                continue;
            }
            let out_path = dest_dir.join(&fname);
            entry
                .unpack(&out_path)
                .map_err(|err| format!("unpack {fname} failed: {err}"))?;
            set_executable_if_unix(&out_path);
            extracted.push(out_path);
        }
    } else {
        return Err(format!("unsupported archive format: {name}"));
    }

    if extracted.is_empty() {
        return Err("no shade binaries found inside archive".to_string());
    }
    Ok(extracted)
}

fn set_executable_if_unix(_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(_path, perms);
        }
    }
}

/// PID-reuse-safe exit wait combining OS process handle/exe identity with IPC `PING`/`PONG`.
pub fn wait_for_exit_safe(pid: u32, expected_exe: &Path, ipc_endpoint: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;

    #[cfg(target_os = "windows")]
    {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const WAIT_OBJECT_0: u32 = 0;
        #[link(name = "kernel32")]
        extern "system" {
            fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
            fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
            fn CloseHandle(handle: isize) -> i32;
        }
        let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if handle != 0 {
            let wait_ms = timeout.as_millis().min(u32::MAX as u128) as u32;
            let rc = unsafe { WaitForSingleObject(handle, wait_ms) };
            unsafe {
                CloseHandle(handle);
            }
            if rc == WAIT_OBJECT_0 {
                return true;
            }
        }
        let _ = expected_exe;
    }

    #[cfg(target_os = "linux")]
    {
        while Instant::now() < deadline {
            if !ipc_ping(ipc_endpoint) {
                let proc_exe = PathBuf::from(format!("/proc/{pid}/exe"));
                match fs::read_link(&proc_exe) {
                    Err(_) => return true,
                    Ok(link) => {
                        let s = link.to_string_lossy();
                        let cleaned = s.strip_suffix(" (deleted)").unwrap_or(&s);
                        if Path::new(cleaned) != expected_exe {
                            return true;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        return false;
    }

    #[cfg(not(target_os = "linux"))]
    {
        while Instant::now() < deadline {
            if !ipc_ping(ipc_endpoint) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        false
    }
}

/// Launch `shade-updater --silent` passing the 128-bit exit token strictly over piped `stdin`.
#[allow(clippy::too_many_arguments)]
pub fn launch_updater_silent(
    install_dir: &Path,
    data_dir: &Path,
    target_filename: &str,
    staged_archive: &Path,
    staging_dir: &Path,
    sha256_hex: &str,
    ipc_endpoint: &str,
    exit_token: &str,
) -> Result<(), String> {
    let bin_name = if cfg!(target_os = "windows") {
        "shade-updater.exe"
    } else {
        "shade-updater"
    };
    let sibling = install_dir.join(bin_name);
    if !sibling.is_file() {
        return Err(format!("updater binary not found at {}", sibling.display()));
    }

    // Unix: launch sibling directly (avoid `noexec` mounts). Windows: copy to data_dir/updater/.
    let launch_path = if cfg!(target_os = "windows") {
        let copy_dir = data_dir.join("updater");
        let dest = copy_dir.join(bin_name);
        let should_copy = match (fs::metadata(&sibling), fs::metadata(&dest)) {
            (Ok(src_m), Ok(dst_m)) => src_m.len() != dst_m.len(),
            _ => true,
        };
        if should_copy {
            let _ = fs::create_dir_all(&copy_dir);
            let _ = retry_fs_op(|| fs::copy(&sibling, &dest));
        }
        if dest.is_file() { dest } else { sibling }
    } else {
        sibling
    };

    let pid = std::process::id();
    let mut child = Command::new(&launch_path)
        .arg("--silent")
        .arg("--pid")
        .arg(pid.to_string())
        .arg("--install-dir")
        .arg(install_dir)
        .arg("--target")
        .arg(target_filename)
        .arg("--staged")
        .arg(staged_archive)
        .arg("--staging-dir")
        .arg(staging_dir)
        .arg("--sha256")
        .arg(sha256_hex)
        .arg("--ipc")
        .arg(ipc_endpoint)
        .arg("--token-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("failed to launch updater: {err}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{exit_token}\n").as_bytes())
            .map_err(|err| format!("failed to write token to updater stdin: {err}"))?;
        let _ = stdin.flush();
    }
    Ok(())
}
