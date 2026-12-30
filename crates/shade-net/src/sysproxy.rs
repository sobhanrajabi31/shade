//! Automatic OS System Proxy detection across Windows, Linux, and macOS.

use shade_core::NetworkMode;

/// How the active `NetworkMode` was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkSource {
    ManualProxy,
    AutoSystemProxy,
    AutoVpnTunnel,
}

/// Effective network mode paired with its selection source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNetwork {
    pub mode: NetworkMode,
    pub source: NetworkSource,
}

impl ResolvedNetwork {
    pub fn display_label(&self) -> String {
        match (&self.mode, self.source) {
            (NetworkMode::UpstreamProxy(url), NetworkSource::AutoSystemProxy) => {
                format!("SystemProxy (auto: {url})")
            }
            (NetworkMode::UpstreamProxy(url), NetworkSource::ManualProxy) => {
                format!("UpstreamProxy (manual: {url})")
            }
            (NetworkMode::SystemVpnTunnel, _) => "SystemVpnTunnel (auto)".to_string(),
            (NetworkMode::UpstreamProxy(url), NetworkSource::AutoVpnTunnel) => {
                format!("UpstreamProxy ({url})")
            }
        }
    }
}

/// Resolve effective network mode: manual `--proxy` > `--direct-tunnel` > OS System Proxy > TUN.
pub fn resolve_network_mode(explicit_proxy: Option<String>, force_tunnel: bool) -> ResolvedNetwork {
    if let Some(raw) = explicit_proxy {
        let url = normalize_proxy_url(&raw).unwrap_or(raw);
        return ResolvedNetwork {
            mode: NetworkMode::UpstreamProxy(url),
            source: NetworkSource::ManualProxy,
        };
    }

    if !force_tunnel {
        if let Some(url) = detect_system_proxy() {
            return ResolvedNetwork {
                mode: NetworkMode::UpstreamProxy(url),
                source: NetworkSource::AutoSystemProxy,
            };
        }
    }

    ResolvedNetwork {
        mode: NetworkMode::SystemVpnTunnel,
        source: NetworkSource::AutoVpnTunnel,
    }
}

/// Normalize proxy URLs to `socks5://` or `http://` (compatible with both `ureq` and `upstream`).
pub fn normalize_proxy_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix("socks5h://") {
        if rest.contains(':') && !rest.ends_with(':') {
            return Some(format!("socks5://{rest}"));
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("socks://") {
        if rest.contains(':') && !rest.ends_with(':') {
            return Some(format!("socks5://{rest}"));
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("socks5://") {
        if rest.contains(':') && !rest.ends_with(':') {
            return Some(format!("socks5://{rest}"));
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        if rest.contains(':') && !rest.ends_with(':') {
            return Some(format!("http://{rest}"));
        }
        return None;
    }
    if trimmed.contains("://") {
        return None;
    }
    // Bare host:port defaults to HTTP CONNECT proxy.
    if trimmed.contains(':') && !trimmed.ends_with(':') {
        return Some(format!("http://{trimmed}"));
    }
    None
}

/// Parse Windows `HKCU\...\Internet Settings\ProxyServer` (single or `proto=host:port;...`).
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_proxy_url(trimmed);
    }

    let mut socks = None;
    let mut https = None;
    let mut http = None;

    for part in trimmed.split(';') {
        let Some((scheme, val)) = part.split_once('=') else {
            continue;
        };
        let v = val.trim();
        if v.is_empty() {
            continue;
        }
        match scheme.trim().to_ascii_lowercase().as_str() {
            "socks" | "socks5" | "socks5h" => {
                socks = normalize_proxy_url(&format!("socks5://{v}"));
            }
            "https" => {
                https = normalize_proxy_url(v);
            }
            "http" => {
                http = normalize_proxy_url(v);
            }
            _ => {}
        }
    }

    socks.or(https).or(http)
}

/// Parse macOS `scutil --proxy` output, preferring SOCKS5 over HTTPS/HTTP.
pub fn parse_scutil_proxy(output: &str) -> Option<String> {
    let mut socks_en = false;
    let mut socks_host = None;
    let mut socks_port = None;
    let mut https_en = false;
    let mut https_host = None;
    let mut https_port = None;
    let mut http_en = false;
    let mut http_host = None;
    let mut http_port = None;

    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "SOCKSEnable" => socks_en = val == "1",
            "SOCKSProxy" => socks_host = Some(val.to_string()),
            "SOCKSPort" => socks_port = Some(val.to_string()),
            "HTTPSEnable" => https_en = val == "1",
            "HTTPSProxy" => https_host = Some(val.to_string()),
            "HTTPSPort" => https_port = Some(val.to_string()),
            "HTTPEnable" => http_en = val == "1",
            "HTTPProxy" => http_host = Some(val.to_string()),
            "HTTPPort" => http_port = Some(val.to_string()),
            _ => {}
        }
    }

    if socks_en {
        if let (Some(h), Some(p)) = (socks_host, socks_port) {
            return normalize_proxy_url(&format!("socks5://{h}:{p}"));
        }
    }
    if https_en {
        if let (Some(h), Some(p)) = (https_host, https_port) {
            return normalize_proxy_url(&format!("http://{h}:{p}"));
        }
    }
    if http_en {
        if let (Some(h), Some(p)) = (http_host, http_port) {
            return normalize_proxy_url(&format!("http://{h}:{p}"));
        }
    }
    None
}

/// Guard against chaining SHADE's gateway to its own loopback port.
pub fn is_same_loopback_port(proxy_url: &str, local_port: u16) -> bool {
    let without_scheme = proxy_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(proxy_url);
    let host_port = without_scheme
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(without_scheme);
    let host_port = host_port.split('/').next().unwrap_or(host_port);
    let Some((host, port_str)) = host_port.rsplit_once(':') else {
        return false;
    };
    let Ok(port) = port_str.parse::<u16>() else {
        return false;
    };
    let h = host.trim_matches(['[', ']']).to_ascii_lowercase();
    port == local_port && matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1")
}

/// Detect the active OS System Proxy URL if enabled.
pub fn detect_system_proxy() -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(p) = detect_windows_registry_proxy() {
            return Some(p);
        }
    }

    if let Some(p) = detect_env_proxy() {
        return Some(p);
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(p) = detect_gnome_proxy() {
            return Some(p);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(p) = detect_macos_scutil_proxy() {
            return Some(p);
        }
    }

    None
}

fn detect_env_proxy() -> Option<String> {
    for key in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(url) = normalize_proxy_url(&val) {
                return Some(url);
            }
        }
    }
    None
}

#[cfg(windows)]
fn detect_windows_registry_proxy() -> Option<String> {
    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    const KEY_READ: u32 = 0x20019;
    const REG_DWORD: u32 = 4;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            h_key: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: isize,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(h_key: isize) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let mut hkey: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != 0 || hkey == 0 {
        return None;
    }

    let enable_name = to_wide("ProxyEnable");
    let mut val_type: u32 = 0;
    let mut enable_val: u32 = 0;
    let mut enable_len: u32 = std::mem::size_of::<u32>() as u32;
    let rc_en = unsafe {
        RegQueryValueExW(
            hkey,
            enable_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            (&mut enable_val as *mut u32).cast::<u8>(),
            &mut enable_len,
        )
    };
    if rc_en != 0 || val_type != REG_DWORD || enable_val != 1 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }

    let server_name = to_wide("ProxyServer");
    let mut buf = vec![0u8; 2048];
    let mut buf_len: u32 = buf.len() as u32;
    let mut srv_type: u32 = 0;
    let rc_srv = unsafe {
        RegQueryValueExW(
            hkey,
            server_name.as_ptr(),
            std::ptr::null_mut(),
            &mut srv_type,
            buf.as_mut_ptr(),
            &mut buf_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }

    if rc_srv != 0 || (srv_type != REG_SZ && srv_type != REG_EXPAND_SZ) {
        return None;
    }
    let byte_len = (buf_len as usize).min(buf.len());
    let u16_slice: Vec<u16> = buf[..byte_len]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&w| w != 0)
        .collect();
    let raw = String::from_utf16_lossy(&u16_slice);
    parse_windows_proxy_server(&raw)
}

#[cfg(target_os = "linux")]
fn detect_gnome_proxy() -> Option<String> {
    use std::process::Command;

    fn gsettings_get(schema: &str, key: &str) -> Option<String> {
        let out = Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8(out.stdout).ok()?;
        Some(s.trim().trim_matches('\'').to_string())
    }

    let mode = gsettings_get("org.gnome.system.proxy", "mode")?;
    if mode != "manual" {
        return None;
    }

    for (sub, scheme) in [("socks", "socks5"), ("https", "http"), ("http", "http")] {
        let schema = format!("org.gnome.system.proxy.{sub}");
        let host = gsettings_get(&schema, "host").unwrap_or_default();
        let port = gsettings_get(&schema, "port").unwrap_or_default();
        if !host.is_empty() && port != "0" && !port.is_empty() {
            if let Some(url) = normalize_proxy_url(&format!("{scheme}://{host}:{port}")) {
                return Some(url);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn detect_macos_scutil_proxy() -> Option<String> {
    use std::process::Command;
    let out = Command::new("scutil").arg("--proxy").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    parse_scutil_proxy(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_single_and_multi_protocol_proxy() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:10809"),
            Some("http://127.0.0.1:10809".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:10809;https=127.0.0.1:10809;socks=127.0.0.1:10808"),
            Some("socks5://127.0.0.1:10808".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:8443"),
            Some("http://127.0.0.1:8443".to_string())
        );
        assert_eq!(parse_windows_proxy_server(""), None);
    }

    #[test]
    fn normalizes_proxy_schemes_and_rejects_invalid() {
        assert_eq!(
            normalize_proxy_url("socks5h://127.0.0.1:10808/"),
            Some("socks5://127.0.0.1:10808".to_string())
        );
        assert_eq!(
            normalize_proxy_url("socks://127.0.0.1:10808"),
            Some("socks5://127.0.0.1:10808".to_string())
        );
        assert_eq!(normalize_proxy_url("ftp://127.0.0.1:21"), None);
        assert_eq!(normalize_proxy_url("http://127.0.0.1"), None);
    }

    #[test]
    fn parses_macos_scutil_proxy_output() {
        let sample = r#"
<dictionary> {
  HTTPEnable : 1
  HTTPProxy : 127.0.0.1
  HTTPPort : 8080
  SOCKSEnable : 1
  SOCKSProxy : 127.0.0.1
  SOCKSPort : 10808
}
"#;
        assert_eq!(
            parse_scutil_proxy(sample),
            Some("socks5://127.0.0.1:10808".to_string())
        );
    }

    #[test]
    fn detects_loopback_self_port() {
        assert!(is_same_loopback_port("socks5://127.0.0.1:9055", 9055));
        assert!(is_same_loopback_port("http://localhost:9055/", 9055));
        assert!(!is_same_loopback_port("http://127.0.0.1:10809", 9055));
    }
}
