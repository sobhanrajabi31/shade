//! Tunnel-safe encrypted DNS-over-HTTPS (RFC 8484) resolver.
//!
//! Uses IP-literal DoH endpoints by default so even bootstrapping DNS never
//! touches the OS resolver, and sets `ARCOUNT = 0` so zero EDNS Client Subnet
//! (ECS) information is transmitted.

use std::collections::HashMap;
use std::io::Read;
use std::net::{Ipv4Addr, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use shade_core::NetworkMode;

use crate::error::NetError;

const DEFAULT_DOH_ENDPOINTS: &[&str] = &[
    "https://1.1.1.1/dns-query",
    "https://8.8.8.8/dns-query",
    "https://9.9.9.9/dns-query",
];
const MAX_DNS_RESPONSE_BYTES: u64 = 4096;
const MIN_CACHE_TTL_SECS: u64 = 30;
const MAX_CACHE_TTL_SECS: u64 = 300;
const MAX_CACHE_ENTRIES: usize = 1024;
const MAX_COMPRESSION_JUMPS: usize = 16;

type InflightSlot = Arc<(Mutex<Option<Result<Vec<Ipv4Addr>, String>>>, Condvar)>;

/// Abstract IPv4 DNS resolver used by the local gateway in `SystemVpnTunnel` mode.
pub trait DnsResolver: Send + Sync + std::fmt::Debug {
    fn resolve_ipv4(&self, host: &str) -> Result<Vec<Ipv4Addr>, NetError>;
    /// Clear any cached DNS entries (e.g. on Kill-Switch trip or VPN switch).
    fn clear_cache(&self) {}
}

/// Fallback resolver delegating to the OS resolver (IPv4 only).
#[derive(Debug, Default)]
pub struct SystemResolver;

impl DnsResolver for SystemResolver {
    fn resolve_ipv4(&self, host: &str) -> Result<Vec<Ipv4Addr>, NetError> {
        let ips: Vec<Ipv4Addr> = (host, 443)
            .to_socket_addrs()
            .map_err(|err| NetError::Upstream(format!("system DNS failed for {host}: {err}")))?
            .filter_map(|addr| match addr.ip() {
                std::net::IpAddr::V4(v4) => Some(v4),
                std::net::IpAddr::V6(_) => None,
            })
            .collect();
        if ips.is_empty() {
            return Err(NetError::Upstream(format!(
                "system DNS returned no IPv4 records for {host}"
            )));
        }
        Ok(ips)
    }
}

/// RAM-only RFC 8484 DNS-over-HTTPS resolver with zero OS DNS and zero ECS.
pub struct DohResolver {
    endpoints: Vec<String>,
    agent: ureq::Agent,
    cache: Mutex<HashMap<String, (Vec<Ipv4Addr>, Instant)>>,
    inflight: Mutex<HashMap<String, InflightSlot>>,
}

impl std::fmt::Debug for DohResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DohResolver")
            .field("endpoints", &self.endpoints)
            .finish()
    }
}

impl DohResolver {
    /// Create a DoH resolver using IP-literal defaults for `SystemVpnTunnel` mode.
    pub fn default_tunnel(timeout: Duration) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .max_idle_connections(8)
            .max_idle_connections_per_host(4)
            .redirects(0)
            .build();
        Self {
            endpoints: DEFAULT_DOH_ENDPOINTS.iter().map(|s| s.to_string()).collect(),
            agent,
            cache: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
        }
    }

    /// Create a DoH resolver with explicit endpoints and optional upstream proxy.
    pub fn new(
        endpoints: Vec<String>,
        mode: &NetworkMode,
        timeout: Duration,
    ) -> Result<Self, NetError> {
        if endpoints.is_empty() {
            return Err(NetError::Upstream("DoH endpoint list is empty".to_string()));
        }
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .max_idle_connections(8)
            .max_idle_connections_per_host(4)
            .redirects(0);
        if let NetworkMode::UpstreamProxy(url) = mode {
            let proxy = ureq::Proxy::new(url)
                .map_err(|err| NetError::Upstream(format!("invalid DoH proxy URL: {err}")))?;
            builder = builder.proxy(proxy);
        }
        Ok(Self {
            endpoints,
            agent: builder.build(),
            cache: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
        })
    }

    /// Clear the in-memory DNS cache (call on Kill-Switch trip or session burn).
    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    fn lookup_cache(&self, key: &str) -> Option<Vec<Ipv4Addr>> {
        let mut cache = self.cache.lock().ok()?;
        let (ips, expires_at) = cache.get(key)?;
        if Instant::now() < *expires_at {
            return Some(ips.clone());
        }
        cache.remove(key);
        None
    }

    fn insert_cache(&self, key: String, ips: Vec<Ipv4Addr>, ttl_secs: u64) {
        let clamped = ttl_secs.clamp(MIN_CACHE_TTL_SECS, MAX_CACHE_TTL_SECS);
        let now = Instant::now();
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.retain(|_, (_, exp)| now < *exp);
                if cache.len() >= MAX_CACHE_ENTRIES {
                    cache.clear();
                }
            }
            cache.insert(key, (ips, now + Duration::from_secs(clamped)));
        }
    }

    fn query_endpoint(&self, endpoint: &str, wire_query: &[u8]) -> Result<(Vec<Ipv4Addr>, u64), NetError> {
        let first = self
            .agent
            .post(endpoint)
            .set("Content-Type", "application/dns-message")
            .set("Accept", "application/dns-message")
            .send_bytes(wire_query);
        let resp = match first {
            Ok(r) => r,
            // Retry once with Connection: close to recover transparently from a stale keep-alive socket.
            Err(_) => self
                .agent
                .post(endpoint)
                .set("Connection", "close")
                .set("Content-Type", "application/dns-message")
                .set("Accept", "application/dns-message")
                .send_bytes(wire_query)
                .map_err(|err| NetError::Upstream(format!("DoH request to {endpoint} failed: {err}")))?,
        };

        let mut buf = Vec::with_capacity(512);
        resp.into_reader()
            .take(MAX_DNS_RESPONSE_BYTES)
            .read_to_end(&mut buf)
            .map_err(|err| NetError::Upstream(format!("DoH read from {endpoint} failed: {err}")))?;

        parse_rfc1035_a_response(&buf)
    }
}

impl DnsResolver for DohResolver {
    fn clear_cache(&self) {
        DohResolver::clear_cache(self);
    }

    fn resolve_ipv4(&self, host: &str) -> Result<Vec<Ipv4Addr>, NetError> {
        let key = host.trim_end_matches('.').to_ascii_lowercase();
        if let Ok(v4) = key.parse::<Ipv4Addr>() {
            return Ok(vec![v4]);
        }
        if let Some(cached) = self.lookup_cache(&key) {
            return Ok(cached);
        }

        // Singleflight: coalesce concurrent queries for the same domain into one DoH request.
        let (slot, is_leader) = {
            let mut map = self
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(&key) {
                (Arc::clone(existing), false)
            } else {
                let fresh = Arc::new((Mutex::new(None), Condvar::new()));
                map.insert(key.clone(), Arc::clone(&fresh));
                (fresh, true)
            }
        };

        if !is_leader {
            let (lock, cvar) = &*slot;
            let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let guard = cvar
                .wait_while(guard, |res| res.is_none())
                .unwrap_or_else(|e| e.into_inner());
            return match guard.as_ref() {
                Some(Ok(ips)) => Ok(ips.clone()),
                Some(Err(msg)) => Err(NetError::Upstream(msg.clone())),
                None => Err(NetError::Upstream(format!("DoH singleflight aborted for {key}"))),
            };
        }

        let outcome = (|| -> Result<Vec<Ipv4Addr>, NetError> {
            let query = build_rfc1035_a_query(&key)?;
            let mut last_err = None;
            for endpoint in &self.endpoints {
                match self.query_endpoint(endpoint, &query) {
                    Ok((ips, ttl)) if !ips.is_empty() => {
                        self.insert_cache(key.clone(), ips.clone(), ttl);
                        return Ok(ips);
                    }
                    Ok(_) => {
                        last_err = Some(NetError::Upstream(format!(
                            "DoH {endpoint} returned no IPv4 A records for {key}"
                        )));
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            Err(last_err.unwrap_or_else(|| NetError::Upstream(format!("DoH lookup failed for {key}"))))
        })();

        if let Ok(mut map) = self.inflight.lock() {
            map.remove(&key);
        }
        let (lock, cvar) = &*slot;
        if let Ok(mut res) = lock.lock() {
            *res = Some(match &outcome {
                Ok(ips) => Ok(ips.clone()),
                Err(err) => Err(err.to_string()),
            });
            cvar.notify_all();
        }
        outcome
    }
}

/// Build an RFC 1035 wire-format `A` query with `RD = 1` and `ARCOUNT = 0` (no ECS).
pub fn build_rfc1035_a_query(host: &str) -> Result<Vec<u8>, NetError> {
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(NetError::Protocol(format!("invalid DNS name: {host}")));
    }

    let mut out = Vec::with_capacity(12 + trimmed.len() + 6);
    // Header: ID=0 (per RFC 8484), FLAGS=0x0100 (RD=1), QDCOUNT=1, AN/NS/AR=0.
    out.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);

    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(NetError::Protocol(format!("invalid DNS label in {host}")));
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0x00); // root terminator
    out.extend_from_slice(&[0x00, 0x01]); // QTYPE = A (1)
    out.extend_from_slice(&[0x00, 0x01]); // QCLASS = IN (1)
    Ok(out)
}

/// Parse IPv4 `A` records and minimum TTL from an RFC 1035 wire-format DNS response.
pub fn parse_rfc1035_a_response(msg: &[u8]) -> Result<(Vec<Ipv4Addr>, u64), NetError> {
    if msg.len() < 12 {
        return Err(NetError::Protocol("DNS response shorter than 12 bytes".to_string()));
    }

    let flags = u16::from_be_bytes([msg[2], msg[3]]);
    let rcode = flags & 0x000f;
    if rcode != 0 {
        return Err(NetError::Upstream(format!("DNS response RCODE={rcode}")));
    }

    let qdcount = u16::from_be_bytes([msg[4], msg[5]]) as usize;
    let ancount = u16::from_be_bytes([msg[6], msg[7]]) as usize;

    let mut offset = 12usize;
    for _ in 0..qdcount {
        offset = skip_dns_name(msg, offset)?;
        if offset + 4 > msg.len() {
            return Err(NetError::Protocol("truncated DNS question section".to_string()));
        }
        offset += 4; // QTYPE + QCLASS
    }

    let mut ips = Vec::new();
    let mut min_ttl: Option<u64> = None;

    for _ in 0..ancount {
        offset = skip_dns_name(msg, offset)?;
        if offset + 10 > msg.len() {
            return Err(NetError::Protocol("truncated DNS answer header".to_string()));
        }
        let rtype = u16::from_be_bytes([msg[offset], msg[offset + 1]]);
        let rclass = u16::from_be_bytes([msg[offset + 2], msg[offset + 3]]);
        let ttl = u32::from_be_bytes([msg[offset + 4], msg[offset + 5], msg[offset + 6], msg[offset + 7]]) as u64;
        let rdlength = u16::from_be_bytes([msg[offset + 8], msg[offset + 9]]) as usize;
        offset += 10;

        if offset + rdlength > msg.len() {
            return Err(NetError::Protocol("truncated DNS answer rdata".to_string()));
        }

        if rtype == 1 && rclass == 1 && rdlength == 4 {
            let ip = Ipv4Addr::new(msg[offset], msg[offset + 1], msg[offset + 2], msg[offset + 3]);
            ips.push(ip);
            min_ttl = Some(match min_ttl {
                Some(prev) => prev.min(ttl),
                None => ttl,
            });
        }
        offset += rdlength;
    }

    Ok((ips, min_ttl.unwrap_or(MIN_CACHE_TTL_SECS)))
}

fn skip_dns_name(msg: &[u8], start: usize) -> Result<usize, NetError> {
    let mut offset = start;
    let mut jumps = 0usize;
    loop {
        if offset >= msg.len() {
            return Err(NetError::Protocol("truncated DNS name".to_string()));
        }
        let len = msg[offset];
        if len == 0 {
            return Ok(offset + 1);
        }
        if (len & 0xc0) == 0xc0 {
            if offset + 1 >= msg.len() {
                return Err(NetError::Protocol("truncated DNS compression pointer".to_string()));
            }
            jumps += 1;
            if jumps > MAX_COMPRESSION_JUMPS {
                return Err(NetError::Protocol("DNS compression pointer loop".to_string()));
            }
            // The original wire position advances past the 2-byte pointer.
            return Ok(offset + 2);
        }
        if (len & 0xc0) != 0 {
            return Err(NetError::Protocol("invalid DNS label length byte".to_string()));
        }
        offset += 1 + (len as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_rfc1035_a_query_without_ecs() {
        let q = build_rfc1035_a_query("example.com").unwrap();
        assert_eq!(&q[0..2], &[0x00, 0x00]); // ID
        assert_eq!(&q[2..4], &[0x01, 0x00]); // RD=1
        assert_eq!(&q[4..6], &[0x00, 0x01]); // QDCOUNT=1
        assert_eq!(&q[10..12], &[0x00, 0x00]); // ARCOUNT=0 (no ECS)
        assert_eq!(q[12], 7);
        assert_eq!(&q[13..20], b"example");
        assert_eq!(q[20], 3);
        assert_eq!(&q[21..24], b"com");
        assert_eq!(&q[24..], &[0x00, 0x00, 0x01, 0x00, 0x01]);
    }

    #[test]
    fn parses_rfc1035_response_with_compression_and_cname() {
        let mut msg = vec![
            0x00, 0x00, 0x81, 0x80, // flags: response, recursion, NOERROR
            0x00, 0x01, // QDCOUNT = 1
            0x00, 0x03, // ANCOUNT = 3 (1 CNAME + 2 A)
            0x00, 0x00, // NSCOUNT = 0
            0x00, 0x00, // ARCOUNT = 0
            // Question: example.com A IN
            7, b'e', b'x', b'a', b'm', b'p', b'l', b'e',
            3, b'c', b'o', b'm', 0,
            0x00, 0x01, 0x00, 0x01,
        ];
        // Answer 1: pointer to 0x0c, CNAME (5), IN (1), TTL=120, RDATA=0x0c
        msg.extend_from_slice(&[
            0xc0, 0x0c,
            0x00, 0x05, 0x00, 0x01,
            0x00, 0x00, 0x00, 120,
            0x00, 0x02, 0xc0, 0x0c,
        ]);
        // Answer 2: pointer to 0x0c, A (1), IN (1), TTL=90, 93.184.216.34
        msg.extend_from_slice(&[
            0xc0, 0x0c,
            0x00, 0x01, 0x00, 0x01,
            0x00, 0x00, 0x00, 90,
            0x00, 0x04, 93, 184, 216, 34,
        ]);
        // Answer 3: pointer to 0x0c, A (1), IN (1), TTL=60, 1.1.1.1
        msg.extend_from_slice(&[
            0xc0, 0x0c,
            0x00, 0x01, 0x00, 0x01,
            0x00, 0x00, 0x00, 60,
            0x00, 0x04, 1, 1, 1, 1,
        ]);

        let (ips, ttl) = parse_rfc1035_a_response(&msg).unwrap();
        assert_eq!(ips, vec![Ipv4Addr::new(93, 184, 216, 34), Ipv4Addr::new(1, 1, 1, 1)]);
        assert_eq!(ttl, 60);
    }

    #[test]
    fn rejects_nxdomain_and_truncated_responses() {
        let nxdomain = [0x00, 0x00, 0x81, 0x83, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(parse_rfc1035_a_response(&nxdomain).is_err());
        assert!(parse_rfc1035_a_response(&[0u8; 5]).is_err());
    }

    #[test]
    fn rejects_invalid_domain_labels() {
        assert!(build_rfc1035_a_query("").is_err());
        assert!(build_rfc1035_a_query("a..b").is_err());
        let long_label = "a".repeat(64);
        assert!(build_rfc1035_a_query(&long_label).is_err());
    }
}
