//! Egress IPv4/IPv6 leak probing over HTTPS with region-aware IPv6 classification.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use shade_core::{GeoProfile, NetworkMode};
use shade_geo::OnlineGeoClient;

use crate::error::NetError;
use crate::policy::DestinationPolicy;

const IPV4_ENDPOINTS: &[&str] = &[
    "https://api.ip.sb/ip",
    "https://api4.ipify.org",
    "https://ipv4.icanhazip.com",
    "https://ifconfig.me/ip",
];
const IPV6_ENDPOINTS: &[&str] = &["https://api6.ipify.org"];

/// Result of comparing observed IPv6 egress against the IPv4 tunnel region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ipv6Status {
    /// No IPv6 egress reachable (IPv4-only).
    None,
    /// IPv6 shares the IPv4 tunnel country (dual-stack VPN, still blocked in gateway).
    Tunneled {
        ip: Ipv6Addr,
        country_code: String,
        asn: Option<u32>,
    },
    /// IPv6 diverges from the IPv4 tunnel region or could not be verified (fail-closed).
    Leaked { ip: Ipv6Addr, reason: String },
}

/// Snapshot of observed egress addresses and cached GeoIP profile.
#[derive(Debug, Clone, PartialEq)]
pub struct EgressSnapshot {
    pub ipv4: Ipv4Addr,
    pub ipv6_status: Ipv6Status,
    pub geo: Option<GeoProfile>,
}

/// Compare IPv4 and IPv6 GeoIP profiles to distinguish dual-stack VPN from a real leak.
pub fn classify_ipv6(v4_geo: &GeoProfile, v6: Ipv6Addr, v6_geo: &GeoProfile) -> Ipv6Status {
    if v4_geo.country_code.eq_ignore_ascii_case(&v6_geo.country_code) {
        Ipv6Status::Tunneled {
            ip: v6,
            country_code: v6_geo.country_code.clone(),
            asn: v6_geo.asn,
        }
    } else {
        Ipv6Status::Leaked {
            ip: v6,
            reason: format!(
                "country mismatch (IPv4={} vs IPv6={})",
                v4_geo.country_code, v6_geo.country_code
            ),
        }
    }
}

/// Abstract probe trait allowing deterministic offline tests for the watchdog.
pub trait EgressProbe: Send + Sync {
    fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError>;
    fn probe_ipv6(&self, ipv4: Ipv4Addr) -> Result<Ipv6Status, NetError>;
    fn lookup_country(&self, _ipv4: Ipv4Addr) -> Result<String, NetError> {
        Err(NetError::Probe("country lookup unavailable".to_string()))
    }
    fn cached_geo(&self, _ipv4: Ipv4Addr) -> Option<GeoProfile> {
        None
    }
}

/// Production HTTPS egress probe with strict timeouts, zero redirects, and region checks.
pub struct HttpsEgressProbe {
    agent: ureq::Agent,
    geo: OnlineGeoClient,
    last_geo: std::sync::Mutex<Option<(Ipv4Addr, GeoProfile)>>,
}

impl HttpsEgressProbe {
    pub fn new(mode: &NetworkMode, timeout: Duration) -> Result<Self, NetError> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .max_idle_connections(0)
            .max_idle_connections_per_host(0)
            .redirects(0);

        if let NetworkMode::UpstreamProxy(url) = mode {
            let proxy = ureq::Proxy::new(url)
                .map_err(|err| NetError::Upstream(format!("invalid probe proxy URL: {err}")))?;
            builder = builder.proxy(proxy);
        }

        let geo = OnlineGeoClient::new(mode, timeout)
            .map_err(|err| NetError::Probe(format!("failed to init GeoIP client: {err}")))?;

        Ok(Self {
            agent: builder.build(),
            geo,
            last_geo: std::sync::Mutex::new(None),
        })
    }

    fn fetch_ip(&self, url: &str) -> Result<IpAddr, NetError> {
        let resp = self
            .agent
            .get(url)
            .set("Connection", "close")
            .call()
            .map_err(|err| NetError::Probe(format!("probe {url} failed: {err}")))?;
        let body = resp
            .into_string()
            .map_err(|err| NetError::Probe(format!("probe {url} body read failed: {err}")))?;
        body.trim()
            .parse::<IpAddr>()
            .map_err(|_| NetError::Probe(format!("probe {url} returned non-IP payload")))
    }
}

impl EgressProbe for HttpsEgressProbe {
    fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError> {
        let policy = DestinationPolicy::strict();
        let mut last_err = None;
        for url in IPV4_ENDPOINTS {
            match self.fetch_ip(url) {
                Ok(IpAddr::V4(v4)) => {
                    policy.validate_ip(IpAddr::V4(v4), 443)?;
                    return Ok(v4);
                }
                Ok(IpAddr::V6(_)) => {
                    last_err = Some(NetError::Probe(format!("{url} returned IPv6")));
                }
                Err(err) => last_err = Some(err),
            }
        }
        Err(last_err.unwrap_or_else(|| NetError::Probe("all IPv4 probes failed".to_string())))
    }

    fn probe_ipv6(&self, ipv4: Ipv4Addr) -> Result<Ipv6Status, NetError> {
        let mut observed_v6 = None;
        for url in IPV6_ENDPOINTS {
            if let Ok(IpAddr::V6(v6)) = self.fetch_ip(url) {
                observed_v6 = Some(v6);
                break;
            }
        }
        let Some(v6) = observed_v6 else {
            return Ok(Ipv6Status::None);
        };

        let v4_geo = match self.geo.lookup_ip(IpAddr::V4(ipv4)) {
            Ok(g) => {
                if let Ok(mut cached) = self.last_geo.lock() {
                    *cached = Some((ipv4, g.clone()));
                }
                g
            }
            Err(_) => {
                return Ok(Ipv6Status::Leaked {
                    ip: v6,
                    reason: "unable to verify IPv4 region".to_string(),
                });
            }
        };
        let v6_geo = match self.geo.lookup_ip(IpAddr::V6(v6)) {
            Ok(g) => g,
            Err(_) => {
                return Ok(Ipv6Status::Leaked {
                    ip: v6,
                    reason: "unable to verify IPv6 region".to_string(),
                });
            }
        };

        Ok(classify_ipv6(&v4_geo, v6, &v6_geo))
    }

    fn cached_geo(&self, ipv4: Ipv4Addr) -> Option<GeoProfile> {
        self.last_geo
            .lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|(ip, _)| *ip == ipv4).map(|(_, p)| p.clone()))
    }

    fn lookup_country(&self, ipv4: Ipv4Addr) -> Result<String, NetError> {
        if let Some(g) = self.cached_geo(ipv4) {
            return Ok(g.country_code.to_ascii_uppercase());
        }
        let g = self
            .geo
            .lookup_ip(IpAddr::V4(ipv4))
            .map_err(|err| NetError::Probe(format!("country lookup failed: {err}")))?;
        let cc = g.country_code.to_ascii_uppercase();
        if let Ok(mut cached) = self.last_geo.lock() {
            *cached = Some((ipv4, g));
        }
        Ok(cc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(cc: &str, asn: Option<u32>) -> GeoProfile {
        GeoProfile {
            country_code: cc.to_string(),
            city: String::new(),
            timezone: "UTC".to_string(),
            locale: "en-US".to_string(),
            accept_language: "en-US,en;q=0.9".to_string(),
            latitude: 0.0,
            longitude: 0.0,
            asn,
            organization: None,
            provider: "test".to_string(),
        }
    }

    #[test]
    fn classify_ipv6_distinguishes_tunneled_from_leak() {
        let v6 = Ipv6Addr::new(0x2a00, 0x8c40, 0xf03f, 0xa2bd, 0, 0, 0x3a3f, 0xa2bd);
        let tunneled = classify_ipv6(&profile("DE", Some(1)), v6, &profile("de", Some(1)));
        assert_eq!(
            tunneled,
            Ipv6Status::Tunneled {
                ip: v6,
                country_code: "de".to_string(),
                asn: Some(1),
            }
        );

        let leaked = classify_ipv6(&profile("DE", Some(1)), v6, &profile("US", Some(2)));
        assert!(matches!(leaked, Ipv6Status::Leaked { .. }));
    }
}
