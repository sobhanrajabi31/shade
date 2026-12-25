//! Egress IPv4/IPv6 leak probing over HTTPS.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use shade_core::NetworkMode;

use crate::error::NetError;
use crate::policy::DestinationPolicy;

const IPV4_ENDPOINTS: &[&str] = &["https://api4.ipify.org", "https://ipv4.icanhazip.com"];
const IPV6_ENDPOINTS: &[&str] = &["https://api6.ipify.org"];

/// Snapshot of observed egress addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressSnapshot {
    pub ipv4: Ipv4Addr,
    pub ipv6_leak: Option<Ipv6Addr>,
}

/// Abstract probe trait allowing deterministic offline tests for the watchdog.
pub trait EgressProbe: Send + Sync {
    fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError>;
    fn probe_ipv6(&self) -> Result<Option<Ipv6Addr>, NetError>;
}

/// Production HTTPS egress probe with strict timeouts and zero redirects.
pub struct HttpsEgressProbe {
    agent: ureq::Agent,
}

impl HttpsEgressProbe {
    pub fn new(mode: &NetworkMode, timeout: Duration) -> Result<Self, NetError> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .redirects(0);

        if let NetworkMode::UpstreamProxy(url) = mode {
            let proxy = ureq::Proxy::new(url)
                .map_err(|err| NetError::Upstream(format!("invalid probe proxy URL: {err}")))?;
            builder = builder.proxy(proxy);
        }

        Ok(Self {
            agent: builder.build(),
        })
    }

    fn fetch_ip(&self, url: &str) -> Result<IpAddr, NetError> {
        let resp = self
            .agent
            .get(url)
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

    fn probe_ipv6(&self) -> Result<Option<Ipv6Addr>, NetError> {
        for url in IPV6_ENDPOINTS {
            if let Ok(IpAddr::V6(v6)) = self.fetch_ip(url) {
                return Ok(Some(v6));
            }
        }
        Ok(None)
    }
}
