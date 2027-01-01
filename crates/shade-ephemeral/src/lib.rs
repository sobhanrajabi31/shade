//! Ephemeral zero-trace browser profile manager for S·H·A·D·E.

pub mod chrome;
pub mod prefs;

use shade_identity::Persona;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const SESSION_PREFIX: &str = "shade-session-";
const SENSITIVE_FILES: &[&str] = &[
    "user.js",
    "shade.config.json",
    "chrome/userChrome.css",
    "chrome/userContent.css",
    "prefs.js",
    "cookies.sqlite",
    "places.sqlite",
    "formhistory.sqlite",
    "logins.json",
    "key4.db",
    "sessionstore.jsonlz4",
];

/// Return the base directory for ephemeral profiles (`/dev/shm` on Linux when writable).
pub fn ephemeral_root() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let shm = PathBuf::from("/dev/shm");
        if shm.is_dir() && fs::metadata(&shm).map(|m| !m.permissions().readonly()).unwrap_or(false) {
            return shm;
        }
    }
    std::env::temp_dir()
}

/// Remove any leftover `shade-session-*` directories from crashed previous runs.
pub fn cleanup_stale_sessions() -> usize {
    let root = ephemeral_root();
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_shade = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with(SESSION_PREFIX))
            .unwrap_or(false);
        if is_shade && path.is_dir() && fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Overwrite a file with zeros before unlinking (best-effort zero-trace hygiene).
fn wipe_file(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    let len = meta.len().min(4 * 1024 * 1024) as usize;
    if let Ok(mut file) = OpenOptions::new().write(true).open(path) {
        let zeros = vec![0u8; 4096];
        let mut remaining = len;
        while remaining > 0 {
            let chunk = remaining.min(zeros.len());
            if file.write_all(&zeros[..chunk]).is_err() {
                break;
            }
            remaining -= chunk;
        }
        let _ = file.flush();
    }
}

/// An isolated, zero-trace Firefox/Camoufox profile directory destroyed on `burn()` / `Drop`.
#[derive(Debug)]
pub struct EphemeralProfile {
    path: PathBuf,
    burned: bool,
}

impl EphemeralProfile {
    /// Create a fresh ephemeral profile directory populated with hardened `user.js`.
    pub fn create(gateway_port: u16, persona: &Persona) -> std::io::Result<Self> {
        let root = ephemeral_root();
        let dir = root.join(format!("{SESSION_PREFIX}{}", persona.session_id));
        fs::create_dir_all(&dir)?;
        let user_js = prefs::render_user_js(gateway_port, persona);
        fs::write(dir.join("user.js"), user_js)?;
        fs::write(dir.join("shade.config.json"), persona.to_shade_config_json())?;
        let chrome_dir = dir.join("chrome");
        fs::create_dir_all(&chrome_dir)?;
        fs::write(chrome_dir.join("userChrome.css"), chrome::render_user_chrome_css())?;
        fs::write(chrome_dir.join("userContent.css"), chrome::render_user_content_css())?;
        Ok(Self {
            path: dir,
            burned: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn shade_config_path(&self) -> PathBuf {
        self.path.join("shade.config.json")
    }

    /// Zero-overwrite sensitive files and delete the entire ephemeral profile directory.
    pub fn burn(&mut self) -> std::io::Result<()> {
        if self.burned {
            return Ok(());
        }
        self.burned = true;
        if self.path.exists() {
            for name in SENSITIVE_FILES {
                wipe_file(&self.path.join(name));
            }
            fs::remove_dir_all(&self.path)?;
        }
        Ok(())
    }
}

impl Drop for EphemeralProfile {
    fn drop(&mut self) {
        let _ = self.burn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::GeoProfile;
    use shade_identity::{synthesize_persona, OsFamily, WebRtcMode};

    fn sample_persona(webrtc: WebRtcMode) -> Persona {
        let geo = GeoProfile {
            country_code: "US".to_string(),
            city: "New York".to_string(),
            timezone: "America/New_York".to_string(),
            locale: "en-US".to_string(),
            accept_language: "en-US,en;q=0.9".to_string(),
            latitude: 40.7128,
            longitude: -74.0060,
            asn: None,
            organization: None,
            provider: "ip.sb".to_string(),
        };
        synthesize_persona(&geo, OsFamily::Windows, webrtc, 12345)
    }

    #[test]
    fn user_js_locks_socks5_disables_http3_ipv6_trr_and_webrtc() {
        let p = sample_persona(WebRtcMode::Off);
        let js = prefs::render_user_js(19080, &p);
        assert!(js.contains("network.proxy.socks_port\", 19080"));
        assert!(js.contains("network.proxy.socks_remote_dns\", true"));
        assert!(js.contains("network.http.http3.enabled\", false"));
        assert!(js.contains("network.dns.disableIPv6\", true"));
        assert!(js.contains("network.trr.mode\", 5"));
        assert!(js.contains("media.peerconnection.enabled\", false"));
        assert!(js.contains("browser.privatebrowsing.autostart\", true"));
        assert!(js.contains("termsofuse.bypassNotification\", true"));
        assert!(js.contains("privacy.fingerprintingProtection\", true"));
        assert!(js.contains("browser.cache.memory.enable\", false"));
        assert!(js.contains("network.http.altsvc.enabled\", false"));
        assert!(js.contains("browser.ml.enable\", false"));
        assert!(js.contains("browser.safebrowsing.malware.enabled\", false"));
        assert!(js.contains("dom.push.enabled\", false"));
        assert!(js.contains("media.navigator.enabled\", false"));
        assert!(js.contains("dom.gamepad.enabled\", false"));
        assert!(js.contains("media.eme.enabled\", false"));
        assert!(js.contains("browser.download.useDownloadDir\", false"));
        assert!(js.contains("pdfjs.disabled\", false"));
        let css = chrome::render_user_chrome_css();
        assert!(css.contains("#reader-mode-button"));
        assert!(css.contains("#context-take-screenshot"));
        assert!(css.contains("#appMenu-fxa-status2"));
    }

    #[test]
    fn user_js_proxy_only_webrtc_mode_enforces_no_host() {
        let p = sample_persona(WebRtcMode::ProxyOnly);
        let js = prefs::render_user_js(19081, &p);
        assert!(js.contains("media.peerconnection.enabled\", true"));
        assert!(js.contains("media.peerconnection.ice.no_host\", true"));
        assert!(js.contains("media.peerconnection.ice.proxy_only_if_behind_proxy\", true"));
    }

    #[test]
    fn ephemeral_profile_creates_and_burns_cleanly() {
        let p = sample_persona(WebRtcMode::Off);
        let mut prof = EphemeralProfile::create(19082, &p).unwrap();
        let path = prof.path().to_path_buf();
        assert!(path.join("user.js").is_file());
        assert!(prof.shade_config_path().is_file());
        assert!(path.join("chrome").join("userChrome.css").is_file());
        assert!(path.join("chrome").join("userContent.css").is_file());
        prof.burn().unwrap();
        assert!(!path.exists());
    }
}
