//! Anti-leak destination validation (LAN/loopback/IPv6/DNS-rebinding defense).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

use crate::error::NetError;

const BROWSER_NOISE_HOSTS: &[&str] = &[
    "firefox.settings.services.mozilla.com",
    "content-signature-2.cdn.mozilla.net",
    "firefox-settings-attachments.cdn.mozilla.net",
    "incoming.telemetry.mozilla.org",
    "location.services.mozilla.com",
    "aus5.mozilla.org",
    "shavar.services.mozilla.com",
    "classify-client.services.mozilla.com",
    "contile.services.mozilla.com",
    "merino.services.mozilla.com",
    "normandy.cdn.mozilla.net",
    "detectportal.firefox.com",
    "push.services.mozilla.com",
    "ciscobinary.openh264.org",
];

/// Policy governing which destinations the local gateway proxy may reach.
#[derive(Debug, Clone)]
pub struct DestinationPolicy {
    /// Disable IPv6 by default to prevent dual-stack leaks past IPv4-only tunnels.
    pub allow_ipv6: bool,
    /// Block RFC1918/link-local/CGNAT/loopback/reserved ranges by default.
    pub allow_private_ips: bool,
    /// Explicit loopback ports allowed for local test harnesses only.
    pub allowed_loopback_ports: Vec<u16>,
}

impl DestinationPolicy {
    /// Production strict policy: public IPv4 only.
    pub fn strict() -> Self {
        Self {
            allow_ipv6: false,
            allow_private_ips: false,
            allowed_loopback_ports: Vec::new(),
        }
    }

    /// Strict policy with explicit loopback ports allowed (for local test harness).
    pub fn with_allowed_loopback_ports(ports: Vec<u16>) -> Self {
        Self {
            allow_ipv6: false,
            allow_private_ips: false,
            allowed_loopback_ports: ports,
        }
    }

    /// Returns true for hardcoded Firefox/Mozilla background telemetry & Remote Settings hosts.
    pub fn is_browser_noise_host(host: &str) -> bool {
        let lower = host.trim_end_matches('.').to_ascii_lowercase();
        BROWSER_NOISE_HOSTS.contains(&lower.as_str())
    }

    pub fn validate_hostname(&self, host: &str, port: u16) -> Result<(), NetError> {
        if host.is_empty()
            || host.chars().any(|c| c.is_whitespace() || c.is_control())
            || host.len() > 253
        {
            return Err(NetError::PolicyDenied("invalid destination hostname".to_string()));
        }

        if let Ok(ip) = host.parse::<IpAddr>() {
            return self.validate_ip(ip, port);
        }

        if self.allow_private_ips {
            return Ok(());
        }

        let lower = host.trim_end_matches('.').to_ascii_lowercase();
        if lower == "localhost" {
            if self.allowed_loopback_ports.contains(&port) {
                return Ok(());
            }
            return Err(NetError::PolicyDenied(format!(
                "blocked loopback host localhost:{port}"
            )));
        }

        for suffix in [".localhost", ".local", ".internal", ".lan", ".home.arpa"] {
            if lower.ends_with(suffix) {
                return Err(NetError::PolicyDenied(format!(
                    "blocked local/internal hostname {host}"
                )));
            }
        }

        if Self::is_browser_noise_host(&lower) {
            return Err(NetError::PolicyDenied(format!(
                "blocked browser background host {host}"
            )));
        }

        Ok(())
    }

    pub fn validate_ip(&self, ip: IpAddr, port: u16) -> Result<(), NetError> {
        match ip {
            IpAddr::V4(v4) => self.validate_ipv4(v4, port),
            IpAddr::V6(v6) => self.validate_ipv6(v6, port),
        }
    }

    fn validate_ipv4(&self, ip: Ipv4Addr, port: u16) -> Result<(), NetError> {
        if self.allow_private_ips {
            return Ok(());
        }
        let o = ip.octets();
        let is_loopback = o[0] == 127;
        if is_loopback {
            if self.allowed_loopback_ports.contains(&port) {
                return Ok(());
            }
            return Err(NetError::PolicyDenied(format!("blocked loopback IP {ip}:{port}")));
        }

        let blocked = o[0] == 0 // 0.0.0.0/8
            || o[0] == 10 // 10.0.0.0/8
            || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 (CGNAT)
            || (o[0] == 169 && o[1] == 254) // 169.254.0.0/16 (link-local / cloud metadata)
            || (o[0] == 172 && (16..=31).contains(&o[1])) // 172.16.0.0/12
            || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2)) // 192.0.0.0/24, 192.0.2.0/24
            || (o[0] == 192 && o[1] == 168) // 192.168.0.0/16
            || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // 198.18.0.0/15
            || (o[0] == 198 && o[1] == 51 && o[2] == 100) // 198.51.100.0/24
            || (o[0] == 203 && o[1] == 0 && o[2] == 113) // 203.0.113.0/24
            || o[0] >= 224; // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved/broadcast

        if blocked {
            return Err(NetError::PolicyDenied(format!("blocked non-public IPv4 {ip}")));
        }

        Ok(())
    }

    fn validate_ipv6(&self, ip: Ipv6Addr, port: u16) -> Result<(), NetError> {
        if !self.allow_ipv6 {
            return Err(NetError::PolicyDenied(
                "IPv6 disabled to prevent dual-stack leak".to_string(),
            ));
        }

        if let Some(mapped_v4) = ip.to_ipv4_mapped() {
            return self.validate_ipv4(mapped_v4, port);
        }

        if self.allow_private_ips {
            return Ok(());
        }

        let s = ip.segments();
        let is_unspecified = s == [0; 8];
        let is_loopback = s == [0, 0, 0, 0, 0, 0, 0, 1];
        if is_loopback {
            if self.allowed_loopback_ports.contains(&port) {
                return Ok(());
            }
            return Err(NetError::PolicyDenied(format!(
                "blocked IPv6 loopback [{ip}]:{port}"
            )));
        }

        let is_ula = (s[0] & 0xfe00) == 0xfc00; // fc00::/7
        let is_link_local = (s[0] & 0xffc0) == 0xfe80; // fe80::/10
        let is_multicast = (s[0] & 0xff00) == 0xff00; // ff00::/8
        let is_doc = s[0] == 0x2001 && s[1] == 0x0db8; // 2001:db8::/32

        if is_unspecified || is_ula || is_link_local || is_multicast || is_doc {
            return Err(NetError::PolicyDenied(format!(
                "blocked non-public IPv6 {ip}"
            )));
        }

        Ok(())
    }

    /// Validate pre-resolved IPv4 addresses (e.g. from DoH) and reject the entire
    /// lookup if ANY candidate violates policy (anti-DNS-rebinding).
    pub fn validate_resolved_ipv4(
        &self,
        host: &str,
        ips: &[Ipv4Addr],
        port: u16,
    ) -> Result<Vec<SocketAddr>, NetError> {
        if ips.is_empty() {
            return Err(NetError::PolicyDenied(format!(
                "no allowed addresses resolved for {host}:{port}"
            )));
        }
        let mut out = Vec::with_capacity(ips.len());
        for ip in ips {
            self.validate_ip(IpAddr::V4(*ip), port)?;
            out.push(SocketAddr::new(IpAddr::V4(*ip), port));
        }
        Ok(out)
    }

    /// Resolve a hostname and reject the entire lookup if ANY candidate IP violates policy
    /// (prevents DNS rebinding attacks).
    pub fn resolve_and_validate(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, NetError> {
        self.validate_hostname(host, port)?;

        if let Ok(ip) = host.parse::<IpAddr>() {
            self.validate_ip(ip, port)?;
            return Ok(vec![SocketAddr::new(ip, port)]);
        }

        let resolved: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|err| NetError::Upstream(format!("DNS resolution failed for {host}: {err}")))?
            .collect();

        let filtered: Vec<SocketAddr> = if self.allow_ipv6 {
            resolved
        } else {
            resolved.into_iter().filter(|addr| addr.is_ipv4()).collect()
        };

        if filtered.is_empty() {
            return Err(NetError::PolicyDenied(format!(
                "no allowed addresses resolved for {host}:{port}"
            )));
        }

        for addr in &filtered {
            self.validate_ip(addr.ip(), addr.port())?;
        }

        Ok(filtered)
    }
}

impl Default for DestinationPolicy {
    fn default() -> Self {
        Self::strict()
    }
}
