//! Core contracts for S·H·A·D·E (Stealth Hardened Anti-Detect Engine).

pub mod semver;
pub use semver::{PreId, SemVer};

/// Egress routing mode used by the local fail-closed gateway proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkMode {
    /// Route through the OS VPN tunnel (TUN / WireGuard / OpenVPN / V2Ray).
    SystemVpnTunnel,
    /// Chain the local gateway proxy to an explicit upstream proxy URL.
    UpstreamProxy(String),
}

impl Default for NetworkMode {
    fn default() -> Self {
        Self::SystemVpnTunnel
    }
}

/// Fail-closed state of the local gateway Kill-Switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillSwitchState {
    /// Default startup state: all outbound traffic is blocked until checks pass.
    Armed,
    /// Egress IP and online GeoIP verified; gateway accepts engine traffic.
    Open,
    /// Tunnel drop or IP drift detected; active sockets dropped.
    Tripped { reason: String },
}

impl Default for KillSwitchState {
    fn default() -> Self {
        Self::Armed
    }
}

/// GeoIP metadata resolved for the active egress IP (RAM-only).
#[derive(Debug, Clone, PartialEq)]
pub struct GeoProfile {
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub locale: String,
    pub accept_language: String,
    pub latitude: f64,
    pub longitude: f64,
    pub asn: Option<u32>,
    pub organization: Option<String>,
    pub provider: String,
}

/// Runtime configuration for a single ephemeral S·H·A·D·E session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionConfig {
    pub network_mode: NetworkMode,
    pub kill_switch: KillSwitchState,
    pub geo: Option<GeoProfile>,
    pub zero_trace: bool,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            network_mode: NetworkMode::default(),
            kill_switch: KillSwitchState::default(),
            geo: None,
            zero_trace: true,
        }
    }
}

/// Format a SemVer 2.0.0 display string with optional pre-release channel and `+sha` metadata.
pub fn format_version_channel(base: &str, channel: Option<&str>, git_sha: Option<&str>) -> String {
    let mut out = format!("v{base}");
    if let Some(ch) = channel.map(str::trim).filter(|s| !s.is_empty()) {
        out.push('-');
        out.push_str(ch);
    }
    if let Some(sha) = git_sha.map(str::trim).filter(|s| !s.is_empty()) {
        out.push('+');
        out.push_str(sha);
    }
    out
}

/// Format the display version string for official and `-test` pre-release builds.
pub fn format_version(base: &str, prerelease: bool, git_sha: Option<&str>) -> String {
    format_version_channel(base, if prerelease { Some("test") } else { None }, git_sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_session_is_fail_closed_and_zero_trace() {
        let cfg = SessionConfig::default();
        assert_eq!(cfg.network_mode, NetworkMode::SystemVpnTunnel);
        assert_eq!(cfg.kill_switch, KillSwitchState::Armed);
        assert!(cfg.zero_trace);
        assert!(cfg.geo.is_none());
    }

    #[test]
    fn format_version_handles_official_and_prerelease() {
        assert_eq!(format_version("0.2.0", false, None), "v0.2.0");
        assert_eq!(format_version("0.2.0", false, Some("abc1234")), "v0.2.0+abc1234");
        assert_eq!(format_version("0.2.0", true, Some("abc1234")), "v0.2.0-test+abc1234");
        assert_eq!(format_version("0.2.0", true, Some("")), "v0.2.0-test");
        assert_eq!(
            format_version_channel("0.2.0", Some("rc"), Some("def5678")),
            "v0.2.0-rc+def5678"
        );
    }
}
