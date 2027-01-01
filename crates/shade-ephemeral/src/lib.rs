//! Ephemeral zero-trace browser profile manager for S·H·A·D·E.

pub mod chrome;
pub mod prefs;
pub mod startpage;

pub use startpage::{path_to_file_url, StartPageInfo};

use shade_identity::Persona;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const SESSION_PREFIX: &str = "shade-session-";
const SENSITIVE_FILES: &[&str] = &[
    "user.js",
    "shade.config.json",
    "shade-start.html",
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

/// Clear read-only permissions recursively so Windows can delete locked/readonly profile files.
fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
        if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_recursive(&entry.path());
                }
            }
        }
    }
}

/// Remove a directory with short retries so transient OS file locks release cleanly.
fn remove_dir_with_retries(path: &Path) -> std::io::Result<()> {
    for attempt in 0..20 {
        if !path.exists() {
            return Ok(());
        }
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                if attempt == 19 {
                    return Err(err);
                }
                clear_readonly_recursive(path);
                let delay_ms = if attempt < 5 { 50 } else { 100 };
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
        }
    }
    Ok(())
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
        Self::create_with_hud(gateway_port, None, persona)
    }

    /// Create an ephemeral profile allowing direct access ONLY to `127.0.0.1:<hud_port>`.
    pub fn create_with_hud(
        gateway_port: u16,
        hud_port: Option<u16>,
        persona: &Persona,
    ) -> std::io::Result<Self> {
        let root = ephemeral_root();
        let dir = root.join(format!("{SESSION_PREFIX}{}", persona.session_id));
        fs::create_dir_all(&dir)?;
        let user_js = prefs::render_user_js_with_hud(gateway_port, hud_port, persona);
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

    /// Write the offline S·H·A·D·E Ghost start page inside the ephemeral profile.
    pub fn write_start_page(&self, info: &StartPageInfo) -> std::io::Result<PathBuf> {
        let html = startpage::render_start_page_html(info);
        let dest = self.path.join("shade-start.html");
        fs::write(&dest, html)?;
        Ok(dest)
    }

    /// Return the `file:///` URL of the ephemeral start page when present.
    pub fn start_page_url(&self) -> Option<String> {
        let dest = self.path.join("shade-start.html");
        if dest.is_file() {
            Some(path_to_file_url(&dest))
        } else {
            None
        }
    }

    /// Zero-overwrite sensitive files and delete the entire ephemeral profile directory.
    pub fn burn(&mut self) -> std::io::Result<()> {
        if self.burned {
            return Ok(());
        }
        if self.path.exists() {
            for name in SENSITIVE_FILES {
                wipe_file(&self.path.join(name));
            }
            remove_dir_with_retries(&self.path)?;
        }
        self.burned = true;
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

    fn sample_persona(webrtc: WebRtcMode, seed: u64) -> Persona {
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
        synthesize_persona(&geo, OsFamily::Windows, webrtc, seed)
    }

    #[test]
    fn user_js_locks_socks5_disables_http3_ipv6_trr_and_webrtc() {
        let p = sample_persona(WebRtcMode::Off, 12345);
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
        assert!(js.contains("browser.cache.disk.enable\", false"));
        assert!(js.contains("browser.cache.memory.capacity\", 65536"));
        assert!(js.contains("browser.cache.check_doc_frequency\", 1"));
        assert!(js.contains("network.http.max-persistent-connections-per-proxy\", 96"));
        assert!(js.contains("dom.ipc.processCount\", 4"));
        assert!(js.contains("image.mem.discardable\", true"));
        assert!(js.contains("accessibility.force_disabled\", 1"));
        assert!(js.contains("network.http.altsvc.enabled\", false"));
        assert!(js.contains("browser.ml.enable\", false"));
        assert!(js.contains("browser.safebrowsing.malware.enabled\", false"));
        assert!(js.contains("dom.push.enabled\", false"));
        assert!(js.contains("media.navigator.enabled\", false"));
        assert!(js.contains("dom.gamepad.enabled\", false"));
        assert!(js.contains("media.eme.enabled\", false"));
        assert!(js.contains("browser.download.useDownloadDir\", false"));
        assert!(js.contains("pdfjs.disabled\", false"));
        assert!(js.contains("services.settings.server\", \"data:,\""));
        assert!(js.contains("datareporting.usage.uploadEnabled\", false"));
        assert!(js.contains("media.gmp-manager.url\", \"\""));
        assert!(js.contains("browser.region.network.url\", \"\""));
        assert!(js.contains("extensions.systemAddon.update.enabled\", false"));
        assert!(js.contains("browser.safebrowsing.provider.mozilla.updateURL\", \"\""));
        assert!(js.contains("security.OCSP.enabled\", 0"));
        assert!(js.contains("privacy.spoof_english\", 2"));
        assert!(js.contains("intl.regional_prefs.use_os_locales\", false"));
        assert!(js.contains("layout.css.font-visibility.private\", 1"));
        assert!(js.contains("webgl.enable-debug-renderer-info\", false"));
        assert!(js.contains("dom.network.enabled\", false"));
        assert!(js.contains("network.cookie.cookieBehavior\", 5"));
        assert!(js.contains("privacy.partition.network_state\", true"));
        let css = chrome::render_user_chrome_css();
        assert!(css.contains("#reader-mode-button"));
        assert!(css.contains("#context-take-screenshot"));
        assert!(css.contains("#appMenu-fxa-status2"));
        let content_css = chrome::render_user_content_css();
        assert!(content_css.contains("#category-sync"));
        assert!(content_css.contains("#connectionGroup"));
    }

    #[test]
    fn fpp_overrides_locks_utc_on_windows_and_preserves_tz_on_linux() {
        let geo = GeoProfile {
            country_code: "DE".to_string(),
            city: "Berlin".to_string(),
            timezone: "Europe/Berlin".to_string(),
            locale: "de-DE".to_string(),
            accept_language: "de-DE,de;q=0.9".to_string(),
            latitude: 52.52,
            longitude: 13.405,
            asn: None,
            organization: None,
            provider: "ip.sb".to_string(),
        };
        let win_p = synthesize_persona(&geo, OsFamily::Windows, WebRtcMode::Off, 11111);
        let win_js = prefs::render_user_js(19080, &win_p);
        assert!(win_js.contains("+AllTargets,-CSSPrefersColorScheme\""));
        assert!(!win_js.contains("-JSDateTimeUTC"));

        let lin_p = synthesize_persona(&geo, OsFamily::Linux, WebRtcMode::Off, 22222);
        let lin_js = prefs::render_user_js(19080, &lin_p);
        assert!(lin_js.contains("+AllTargets,-JSDateTimeUTC,-CSSPrefersColorScheme\""));
    }

    #[test]
    fn burn_removes_readonly_files_and_directory() {
        let p = sample_persona(WebRtcMode::Off, 99887766);
        let mut profile = EphemeralProfile::create(19080, &p).unwrap();
        let nested = profile.path().join("readonly_dir");
        fs::create_dir_all(&nested).unwrap();
        let file = nested.join("locked.txt");
        fs::write(&file, b"temp").unwrap();
        let mut perms = fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&file, perms).unwrap();
        let dir = profile.path().to_path_buf();
        profile.burn().unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn path_to_file_url_encodes_windows_spaces() {
        let url = path_to_file_url(Path::new(r"C:\Users\Sobhan Rajabi\Temp\shade-start.html"));
        assert_eq!(
            url,
            "file:///C:/Users/Sobhan%20Rajabi/Temp/shade-start.html"
        );
    }

    #[test]
    fn start_page_escapes_html_and_burns_cleanly() {
        let p = sample_persona(WebRtcMode::Off, 12347);
        let mut prof = EphemeralProfile::create(19083, &p).unwrap();
        let info = StartPageInfo {
            egress_ip: "185.10.20.30".to_string(),
            location: "DE / <script>alert(1)</script>".to_string(),
            timezone: "Europe/Berlin".to_string(),
            locale: "de-DE".to_string(),
            ks_policy: "StrictIp · Soft-Freeze".to_string(),
            webrtc_label: "Disabled".to_string(),
            gateway_port: 19083,
            session_id: p.session_id.clone(),
            version: "v0.2.0-test".to_string(),
        };
        let sp = prof.write_start_page(&info).unwrap();
        let html = fs::read_to_string(&sp).unwrap();
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(prof.start_page_url().is_some());
        prof.burn().unwrap();
        assert!(!sp.exists());
    }

    #[test]
    fn user_js_proxy_only_webrtc_mode_enforces_no_host() {
        let p = sample_persona(WebRtcMode::ProxyOnly, 12346);
        let js = prefs::render_user_js(19081, &p);
        assert!(js.contains("media.peerconnection.enabled\", true"));
        assert!(js.contains("media.peerconnection.ice.no_host\", true"));
        assert!(js.contains("media.peerconnection.ice.proxy_only_if_behind_proxy\", true"));
    }

    #[test]
    fn user_js_scopes_hud_bypass_to_exact_port() {
        let p = sample_persona(WebRtcMode::Off, 12349);
        let js = prefs::render_user_js_with_hud(19080, Some(45123), &p);
        assert!(js.contains("network.proxy.no_proxies_on\", \"127.0.0.1:45123\""));
    }

    #[test]
    fn ephemeral_profile_creates_and_burns_cleanly() {
        let p = sample_persona(WebRtcMode::Off, 12348);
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
