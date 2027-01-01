//! Gecko / Camoufox engine discovery and supervised process launcher for S·H·A·D·E.

use shade_ephemeral::EphemeralProfile;
use shade_identity::Persona;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Detected Gecko-compatible browser engine backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// Custom stripped S·H·A·D·E Firefox ESR build (preferred).
    ShadeEngine,
    /// Patched Camoufox anti-detect Firefox build (optional fallback).
    Camoufox,
    /// Standard system Firefox binary (fallback with hardened `user.js`).
    Firefox,
}

impl EngineKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ShadeEngine => "S·H·A·D·E Engine",
            Self::Camoufox => "Camoufox",
            Self::Firefox => "Firefox",
        }
    }
}

/// Discovered engine binary ready to launch with an ephemeral profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedEngine {
    pub kind: EngineKind,
    pub path: PathBuf,
}

fn classify_kind(path: &Path) -> EngineKind {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("shade-engine") || lower.contains("shade_engine") {
        EngineKind::ShadeEngine
    } else if lower.contains("camoufox") || lower.contains("camoucat") {
        EngineKind::Camoufox
    } else {
        EngineKind::Firefox
    }
}

/// Normalize a user-supplied start URL (prepends `https://` for bare domains).
pub fn normalize_start_url(raw: Option<&str>) -> String {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.is_empty() {
        return "about:blank".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("about:")
        || lower.starts_with("file://")
        || lower.starts_with("view-source:")
    {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

fn scan_dir_for_engine(base: &Path, out: &mut Vec<(EngineKind, PathBuf)>) {
    const DIRECT_RELS: &[&str] = &[
        "shade-engine.exe",
        "shade-engine",
        "SHADE-Engine.app/Contents/MacOS/shade-engine",
        "camoufox.exe",
        "camoufox",
        "camoufox/camoufox.exe",
        "camoufox/camoufox",
        "Camoufox.app/Contents/MacOS/camoufox",
        "core/firefox.exe",
        "firefox/firefox.exe",
        "firefox/firefox",
    ];
    for rel in DIRECT_RELS {
        out.push((classify_kind(Path::new(rel)), base.join(rel)));
    }

    let engine_dir = base.join("engine");
    const ENGINE_RELS: &[&str] = &[
        "shade-engine.exe",
        "shade-engine",
        "SHADE-Engine.app/Contents/MacOS/shade-engine",
        "camoufox.exe",
        "camoufox",
        "camoufox/camoufox.exe",
        "camoufox/camoufox",
        "Camoufox.app/Contents/MacOS/camoufox",
        "core/firefox.exe",
        "firefox/firefox.exe",
        "firefox/firefox",
        "firefox.exe",
        "firefox",
    ];
    for rel in ENGINE_RELS {
        out.push((classify_kind(Path::new(rel)), engine_dir.join(rel)));
    }

    // Also scan immediate subdirectories (e.g., extracted archive folder).
    if let Ok(entries) = std::fs::read_dir(base) {
        for entry in entries.flatten() {
            let sub = entry.path();
            if !sub.is_dir() {
                continue;
            }
            for rel in [
                "engine/shade-engine.exe",
                "engine/shade-engine",
                "engine/SHADE-Engine.app/Contents/MacOS/shade-engine",
                "shade-engine.exe",
                "shade-engine",
                "SHADE-Engine.app/Contents/MacOS/shade-engine",
                "engine/camoufox.exe",
                "engine/camoufox",
                "engine/camoufox/camoufox.exe",
                "engine/camoufox/camoufox",
                "engine/Camoufox.app/Contents/MacOS/camoufox",
                "camoufox.exe",
                "camoufox",
                "Camoufox.app/Contents/MacOS/camoufox",
                "engine/core/firefox.exe",
                "engine/firefox/firefox.exe",
                "engine/firefox/firefox",
                "core/firefox.exe",
                "firefox/firefox.exe",
                "firefox/firefox",
            ] {
                out.push((classify_kind(Path::new(rel)), sub.join(rel)));
            }
        }
    }
}

fn candidate_paths() -> Vec<(EngineKind, PathBuf)> {
    let mut list = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            scan_dir_for_engine(dir, &mut list);
            if let Some(parent) = dir.parent() {
                for rel in [
                    "engine/shade-engine.exe",
                    "engine/shade-engine",
                    "engine/SHADE-Engine.app/Contents/MacOS/shade-engine",
                    "engine/camoufox.exe",
                    "engine/camoufox",
                    "engine/Camoufox.app/Contents/MacOS/camoufox",
                    "camoufox/camoufox.exe",
                    "camoufox/camoufox",
                    "engine/core/firefox.exe",
                    "engine/firefox.exe",
                    "engine/firefox",
                    "firefox/firefox.exe",
                    "firefox/firefox",
                ] {
                    list.push((classify_kind(Path::new(rel)), parent.join(rel)));
                }
            }
        }
    }

    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        let h = PathBuf::from(home);
        list.push((
            EngineKind::Camoufox,
            h.join(".cache").join("camoufox").join("camoufox"),
        ));
        list.push((
            EngineKind::Camoufox,
            h.join("AppData")
                .join("Local")
                .join("camoufox")
                .join("camoufox")
                .join("Cache")
                .join("camoufox.exe"),
        ));
        list.push((
            EngineKind::Camoufox,
            h.join("Library")
                .join("Caches")
                .join("camoufox")
                .join("Camoufox.app")
                .join("Contents")
                .join("MacOS")
                .join("camoufox"),
        ));
    }

    // Search PATH: prefer S·H·A·D·E Engine, then Camoufox, then Firefox.
    if let Some(path_var) = std::env::var_os("PATH") {
        let path_dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
        for dir in &path_dirs {
            list.push((EngineKind::ShadeEngine, dir.join("shade-engine.exe")));
            list.push((EngineKind::ShadeEngine, dir.join("shade-engine")));
        }
        for dir in &path_dirs {
            list.push((EngineKind::Camoufox, dir.join("camoufox.exe")));
            list.push((EngineKind::Camoufox, dir.join("camoufox")));
        }
        for dir in &path_dirs {
            list.push((EngineKind::Firefox, dir.join("firefox.exe")));
            list.push((EngineKind::Firefox, dir.join("firefox")));
            list.push((EngineKind::Firefox, dir.join("firefox-esr")));
        }
    }

    // Standard system Firefox fallback paths.
    #[cfg(target_os = "windows")]
    {
        list.push((
            EngineKind::Firefox,
            PathBuf::from(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
        ));
        list.push((
            EngineKind::Firefox,
            PathBuf::from(r"C:\Program Files (x86)\Mozilla Firefox\firefox.exe"),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        list.push((
            EngineKind::Firefox,
            PathBuf::from("/Applications/Firefox.app/Contents/MacOS/firefox"),
        ));
    }
    #[cfg(target_os = "linux")]
    {
        list.push((EngineKind::Firefox, PathBuf::from("/usr/bin/firefox")));
        list.push((EngineKind::Firefox, PathBuf::from("/usr/bin/firefox-esr")));
        list.push((EngineKind::Firefox, PathBuf::from("/usr/local/bin/firefox")));
        list.push((EngineKind::Firefox, PathBuf::from("/snap/bin/firefox")));
    }
    list
}

/// Discover a usable browser engine in priority order:
/// explicit path -> `SHADE_ENGINE_PATH` -> `<exe_dir>/engine/` -> Camoufox cache -> system Firefox.
pub fn discover_engine(explicit: Option<&Path>) -> Option<DetectedEngine> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Some(DetectedEngine {
                kind: classify_kind(path),
                path: path.to_path_buf(),
            });
        }
        return None;
    }

    if let Ok(env_path) = std::env::var("SHADE_ENGINE_PATH") {
        let p = PathBuf::from(env_path.trim());
        if !env_path.trim().is_empty() && p.is_file() {
            return Some(DetectedEngine {
                kind: classify_kind(&p),
                path: p,
            });
        }
    }

    for (kind, path) in candidate_paths() {
        if path.is_file() {
            return Some(DetectedEngine { kind, path });
        }
    }
    None
}

/// Parameters for launching an isolated Ghost Browser session.
pub struct LaunchSpec<'a> {
    pub engine: &'a DetectedEngine,
    pub profile: &'a EphemeralProfile,
    pub persona: &'a Persona,
    pub start_url: Option<&'a str>,
}

/// Supervised browser child process that terminates and reaps on `Drop`.
pub struct RunningEngine {
    child: Child,
    exited: bool,
    #[cfg(target_os = "windows")]
    job_handle: isize,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct JobObjectBasicAccountingInformation {
    total_user_time: i64,
    total_kernel_time: i64,
    this_period_total_user_time: i64,
    this_period_total_kernel_time: i64,
    total_page_fault_count: u32,
    total_processes: u32,
    active_processes: u32,
    total_terminated_processes: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(lp_job_attributes: *const std::ffi::c_void, lp_name: *const u16) -> isize;
    fn AssignProcessToJobObject(h_job: isize, h_process: isize) -> i32;
    fn QueryInformationJobObject(
        h_job: isize,
        job_object_information_class: u32,
        lp_job_object_information: *mut std::ffi::c_void,
        cb_job_object_information_length: u32,
        lp_return_length: *mut u32,
    ) -> i32;
    fn TerminateJobObject(h_job: isize, u_exit_code: u32) -> i32;
    fn CloseHandle(h_object: isize) -> i32;
}

impl RunningEngine {
    /// Spawn the engine with zero-trace env vars, timezone lock, and optional `CAMOU_CONFIG_*`.
    pub fn spawn(spec: LaunchSpec<'_>) -> std::io::Result<Self> {
        let mut cmd = Command::new(&spec.engine.path);
        #[cfg(target_os = "windows")]
        {
            cmd.arg("-wait-for-browser");
        }
        cmd.arg("-no-remote")
            .arg("-profile")
            .arg(spec.profile.path())
            .env("TZ", &spec.persona.timezone)
            .env("MOZ_CRASHREPORTER_DISABLE", "1")
            .env("MOZ_NO_REMOTE", "1")
            .env("SHADE_SESSION_ID", &spec.persona.session_id)
            .env("SHADE_CONFIG_PATH", spec.profile.shade_config_path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if spec.engine.kind == EngineKind::Camoufox {
            for (key, val) in spec.persona.camoufox_env_chunks(cfg!(target_os = "windows")) {
                cmd.env(key, val);
            }
        }

        let launch_target = if spec.start_url.map(|u| !u.trim().is_empty()).unwrap_or(false) {
            normalize_start_url(spec.start_url)
        } else {
            spec.profile
                .start_page_url()
                .unwrap_or_else(|| "about:blank".to_string())
        };
        cmd.arg(launch_target);

        let child = cmd.spawn()?;
        #[cfg(target_os = "windows")]
        let job_handle = {
            use std::os::windows::io::AsRawHandle;
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job != 0 {
                    if AssignProcessToJobObject(job, child.as_raw_handle() as isize) == 0 {
                        CloseHandle(job);
                        0
                    } else {
                        job
                    }
                } else {
                    0
                }
            }
        };

        Ok(Self {
            child,
            exited: false,
            #[cfg(target_os = "windows")]
            job_handle,
        })
    }

    /// Return `Some(exit_code)` if the browser (entire process tree on Windows) has exited.
    pub fn try_exited(&mut self) -> std::io::Result<Option<Option<i32>>> {
        if self.exited {
            return Ok(Some(None));
        }
        #[cfg(target_os = "windows")]
        if self.job_handle != 0 {
            let mut info = std::mem::MaybeUninit::<JobObjectBasicAccountingInformation>::zeroed();
            let mut ret_len = 0u32;
            let ok = unsafe {
                QueryInformationJobObject(
                    self.job_handle,
                    1,
                    info.as_mut_ptr() as *mut std::ffi::c_void,
                    std::mem::size_of::<JobObjectBasicAccountingInformation>() as u32,
                    &mut ret_len,
                )
            };
            if ok != 0 {
                let active = unsafe { info.assume_init().active_processes };
                if active > 0 {
                    return Ok(None);
                }
                self.exited = true;
                let _ = self.child.try_wait();
                return Ok(Some(None));
            }
        }
        match self.child.try_wait()? {
            Some(status) => {
                self.exited = true;
                Ok(Some(status.code()))
            }
            None => Ok(None),
        }
    }

    /// Forcefully terminate and reap the browser process (entire tree on Windows).
    pub fn terminate(&mut self) {
        if self.exited {
            return;
        }
        #[cfg(target_os = "windows")]
        if self.job_handle != 0 {
            unsafe {
                TerminateJobObject(self.job_handle, 1);
            }
            for _ in 0..80 {
                let mut info =
                    std::mem::MaybeUninit::<JobObjectBasicAccountingInformation>::zeroed();
                let mut ret_len = 0u32;
                let ok = unsafe {
                    QueryInformationJobObject(
                        self.job_handle,
                        1,
                        info.as_mut_ptr() as *mut std::ffi::c_void,
                        std::mem::size_of::<JobObjectBasicAccountingInformation>() as u32,
                        &mut ret_len,
                    )
                };
                if ok == 0 || unsafe { info.assume_init().active_processes } == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.exited = true;
    }
}

impl Drop for RunningEngine {
    fn drop(&mut self) {
        self.terminate();
        #[cfg(target_os = "windows")]
        if self.job_handle != 0 {
            unsafe {
                CloseHandle(self.job_handle);
            }
            self.job_handle = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_kind_distinguishes_engines() {
        assert_eq!(
            classify_kind(Path::new("/opt/engine/shade-engine")),
            EngineKind::ShadeEngine
        );
        assert_eq!(
            classify_kind(Path::new("/opt/camoufox/camoufox")),
            EngineKind::Camoufox
        );
        assert_eq!(
            classify_kind(Path::new("/opt/camoucat/camoucat")),
            EngineKind::Camoufox
        );
        assert_eq!(
            classify_kind(Path::new("/usr/bin/firefox-esr")),
            EngineKind::Firefox
        );
    }

    #[test]
    fn scan_dir_prioritizes_shade_engine_before_fallback() {
        let mut found = Vec::new();
        scan_dir_for_engine(Path::new("/fake/root"), &mut found);
        let first_shade = found.iter().position(|(k, _)| *k == EngineKind::ShadeEngine).unwrap();
        let first_camou = found.iter().position(|(k, _)| *k == EngineKind::Camoufox).unwrap();
        let first_ff = found.iter().position(|(k, _)| *k == EngineKind::Firefox).unwrap();
        assert!(first_shade < first_camou);
        assert!(first_camou < first_ff);
    }

    #[test]
    fn discover_engine_returns_none_for_missing_explicit_path() {
        let missing = Path::new("/nonexistent/shade-missing-engine-binary");
        assert!(discover_engine(Some(missing)).is_none());
    }

    #[test]
    fn normalizes_bare_domains_and_keeps_explicit_schemes() {
        assert_eq!(normalize_start_url(None), "about:blank");
        assert_eq!(normalize_start_url(Some("   ")), "about:blank");
        assert_eq!(normalize_start_url(Some("google.com")), "https://google.com");
        assert_eq!(
            normalize_start_url(Some("https://example.com")),
            "https://example.com"
        );
        assert_eq!(normalize_start_url(Some("about:config")), "about:config");
    }

    #[test]
    fn scan_dir_finds_nested_engine_folder() {
        let root = std::env::temp_dir().join(format!("shade-engine-test-{}", std::process::id()));
        let nested = root.join("SHADE-Engine-Windows-x64").join("engine");
        let direct = root.join("engine");
        let _ = std::fs::create_dir_all(&nested);
        let _ = std::fs::create_dir_all(&direct);
        let nested_bin = nested.join("camoufox.exe");
        let direct_bin = direct.join("camoufox.exe");
        let _ = std::fs::write(&nested_bin, b"");
        let _ = std::fs::write(&direct_bin, b"");

        let mut found = Vec::new();
        scan_dir_for_engine(&root, &mut found);
        assert!(found.iter().any(|(k, p)| *k == EngineKind::Camoufox && p == &direct_bin));
        assert!(found.iter().any(|(k, p)| *k == EngineKind::Camoufox && p == &nested_bin));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win32_job_accounting_struct_is_48_bytes() {
        assert_eq!(std::mem::size_of::<JobObjectBasicAccountingInformation>(), 48);
    }
}
