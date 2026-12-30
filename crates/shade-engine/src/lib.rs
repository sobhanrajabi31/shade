//! Gecko / Camoufox engine discovery and supervised process launcher for S·H·A·D·E.

use shade_ephemeral::EphemeralProfile;
use shade_identity::Persona;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Detected Gecko-compatible browser engine backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// Patched Camoufox anti-detect Firefox build (preferred).
    Camoufox,
    /// Standard system Firefox binary (fallback with hardened `user.js`).
    Firefox,
}

impl EngineKind {
    pub fn label(self) -> &'static str {
        match self {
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
    if lower.contains("camoufox") {
        EngineKind::Camoufox
    } else {
        EngineKind::Firefox
    }
}

fn candidate_paths() -> Vec<(EngineKind, PathBuf)> {
    let mut list = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let engine_dir = dir.join("engine");
            for rel in [
                "camoufox.exe",
                "camoufox",
                "camoufox/camoufox.exe",
                "camoufox/camoufox",
                "Camoufox.app/Contents/MacOS/camoufox",
                "firefox.exe",
                "firefox",
            ] {
                list.push((classify_kind(Path::new(rel)), engine_dir.join(rel)));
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
}

impl RunningEngine {
    /// Spawn the engine with zero-trace env vars, timezone lock, and optional `CAMOU_CONFIG_*`.
    pub fn spawn(spec: LaunchSpec<'_>) -> std::io::Result<Self> {
        let mut cmd = Command::new(&spec.engine.path);
        cmd.arg("-no-remote")
            .arg("-profile")
            .arg(spec.profile.path())
            .env("TZ", &spec.persona.timezone)
            .env("MOZ_CRASHREPORTER_DISABLE", "1")
            .env("MOZ_NO_REMOTE", "1")
            .env("SHADE_SESSION_ID", &spec.persona.session_id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if spec.engine.kind == EngineKind::Camoufox {
            for (key, val) in spec.persona.camoufox_env_chunks(cfg!(target_os = "windows")) {
                cmd.env(key, val);
            }
        }

        if let Some(url) = spec.start_url.filter(|u| !u.trim().is_empty()) {
            cmd.arg(url.trim());
        } else {
            cmd.arg("about:blank");
        }

        let child = cmd.spawn()?;
        Ok(Self {
            child,
            exited: false,
        })
    }

    /// Return `Some(exit_code)` if the browser has exited, otherwise `None`.
    pub fn try_exited(&mut self) -> std::io::Result<Option<Option<i32>>> {
        if self.exited {
            return Ok(Some(None));
        }
        match self.child.try_wait()? {
            Some(status) => {
                self.exited = true;
                Ok(Some(status.code()))
            }
            None => Ok(None),
        }
    }

    /// Forcefully terminate and reap the browser process (used on Kill-Switch trip).
    pub fn terminate(&mut self) {
        if self.exited {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.exited = true;
    }
}

impl Drop for RunningEngine {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_kind_distinguishes_camoufox_and_firefox() {
        assert_eq!(classify_kind(Path::new("/opt/camoufox/camoufox")), EngineKind::Camoufox);
        assert_eq!(classify_kind(Path::new("/usr/bin/firefox-esr")), EngineKind::Firefox);
    }

    #[test]
    fn discover_engine_returns_none_for_missing_explicit_path() {
        let missing = Path::new("/nonexistent/shade-missing-engine-binary");
        assert!(discover_engine(Some(missing)).is_none());
    }
}
