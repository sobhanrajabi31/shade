//! Target resolution and upstream proxy chaining (SOCKS5 / HTTP CONNECT).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use shade_core::NetworkMode;

use crate::dns::DnsResolver;
use crate::error::NetError;
use crate::policy::DestinationPolicy;

/// Parsed destination requested by a SOCKS5 client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocksTarget {
    Ip(IpAddr, u16),
    Domain(String, u16),
}

impl SocksTarget {
    pub fn port(&self) -> u16 {
        match self {
            Self::Ip(_, port) | Self::Domain(_, port) => *port,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UpstreamScheme {
    Socks5,
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UpstreamProxy {
    scheme: UpstreamScheme,
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
}

impl UpstreamProxy {
    fn parse(raw: &str) -> Result<Self, NetError> {
        let (scheme, rest) = if let Some(r) = raw.strip_prefix("socks5h://") {
            (UpstreamScheme::Socks5, r)
        } else if let Some(r) = raw.strip_prefix("socks5://") {
            (UpstreamScheme::Socks5, r)
        } else if let Some(r) = raw.strip_prefix("http://") {
            (UpstreamScheme::Http, r)
        } else {
            return Err(NetError::Upstream(format!(
                "unsupported upstream proxy scheme: {raw}"
            )));
        };

        let rest = rest.split('/').next().unwrap_or(rest);
        let (creds, host_port) = match rest.rsplit_once('@') {
            Some((c, hp)) => (Some(c), hp),
            None => (None, rest),
        };

        let (username, password) = match creds {
            Some(c) => match c.split_once(':') {
                Some((u, p)) => (Some(u.to_string()), Some(p.to_string())),
                None => (Some(c.to_string()), Some(String::new())),
            },
            None => (None, None),
        };

        let (host, port_str) = host_port
            .rsplit_once(':')
            .ok_or_else(|| NetError::Upstream(format!("missing port in proxy URL: {raw}")))?;
        let host = host.trim_matches(['[', ']']).to_string();
        if host.is_empty() {
            return Err(NetError::Upstream(format!("empty host in proxy URL: {raw}")));
        }
        let port: u16 = port_str
            .parse()
            .map_err(|_| NetError::Upstream(format!("invalid port in proxy URL: {raw}")))?;

        Ok(Self {
            scheme,
            host,
            port,
            username,
            password,
        })
    }
}

/// Validate `target` against `policy` and open a raw TCP stream through `mode`.
pub fn connect_target(
    target: &SocksTarget,
    mode: &NetworkMode,
    policy: &DestinationPolicy,
    resolver: &dyn DnsResolver,
    timeout: Duration,
) -> Result<TcpStream, NetError> {
    match target {
        SocksTarget::Ip(ip, port) => policy.validate_ip(*ip, *port)?,
        SocksTarget::Domain(host, port) => policy.validate_hostname(host, *port)?,
    }

    match mode {
        NetworkMode::SystemVpnTunnel => {
            let addrs = match target {
                SocksTarget::Ip(ip, port) => vec![SocketAddr::new(*ip, *port)],
                SocksTarget::Domain(host, port) => {
                    let ips = resolver.resolve_ipv4(host)?;
                    policy.validate_resolved_ipv4(host, &ips, *port)?
                }
            };
            connect_any(&addrs, timeout)
        }
        NetworkMode::UpstreamProxy(url) => {
            let proxy = UpstreamProxy::parse(url)?;
            let proxy_addrs: Vec<SocketAddr> = (proxy.host.as_str(), proxy.port)
                .to_socket_addrs()
                .map_err(|err| {
                    NetError::Upstream(format!(
                        "failed to resolve upstream proxy {}:{}: {err}",
                        proxy.host, proxy.port
                    ))
                })?
                .collect();
            let mut stream = connect_any(&proxy_addrs, timeout)?;
            stream.set_read_timeout(Some(timeout))?;
            stream.set_write_timeout(Some(timeout))?;

            match proxy.scheme {
                UpstreamScheme::Socks5 => {
                    socks5_client_handshake(&mut stream, target, &proxy)?;
                }
                UpstreamScheme::Http => {
                    http_connect_handshake(&mut stream, target, &proxy)?;
                }
            }

            stream.set_read_timeout(None)?;
            stream.set_write_timeout(None)?;
            Ok(stream)
        }
    }
}

fn connect_any(addrs: &[SocketAddr], timeout: Duration) -> Result<TcpStream, NetError> {
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(NetError::Upstream(format!(
        "connection failed: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "no addresses".to_string())
    )))
}

fn socks5_client_handshake(
    stream: &mut TcpStream,
    target: &SocksTarget,
    proxy: &UpstreamProxy,
) -> Result<(), NetError> {
    let has_auth = proxy.username.is_some();
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02])?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00])?;
    }
    stream.flush()?;

    let mut greeting_reply = [0u8; 2];
    stream.read_exact(&mut greeting_reply)?;
    if greeting_reply[0] != 0x05 {
        return Err(NetError::Upstream("upstream SOCKS5 invalid version".to_string()));
    }

    match greeting_reply[1] {
        0x00 => {}
        0x02 => {
            let user = proxy.username.as_deref().unwrap_or_default().as_bytes();
            let pass = proxy.password.as_deref().unwrap_or_default().as_bytes();
            if user.len() > 255 || pass.len() > 255 {
                return Err(NetError::Upstream("SOCKS5 credentials too long".to_string()));
            }
            let mut auth_req = Vec::with_capacity(3 + user.len() + pass.len());
            auth_req.push(0x01);
            auth_req.push(user.len() as u8);
            auth_req.extend_from_slice(user);
            auth_req.push(pass.len() as u8);
            auth_req.extend_from_slice(pass);
            stream.write_all(&auth_req)?;
            stream.flush()?;

            let mut auth_reply = [0u8; 2];
            stream.read_exact(&mut auth_reply)?;
            if auth_reply[1] != 0x00 {
                return Err(NetError::Upstream("upstream SOCKS5 authentication failed".to_string()));
            }
        }
        other => {
            return Err(NetError::Upstream(format!(
                "upstream SOCKS5 unsupported auth method: {other}"
            )));
        }
    }

    // Send CONNECT request passing domain names directly (remote DNS).
    let mut req = Vec::with_capacity(32);
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    match target {
        SocksTarget::Ip(IpAddr::V4(v4), port) => {
            req.push(0x01);
            req.extend_from_slice(&v4.octets());
            req.extend_from_slice(&port.to_be_bytes());
        }
        SocksTarget::Ip(IpAddr::V6(v6), port) => {
            req.push(0x04);
            req.extend_from_slice(&v6.octets());
            req.extend_from_slice(&port.to_be_bytes());
        }
        SocksTarget::Domain(host, port) => {
            let hb = host.as_bytes();
            if hb.len() > 255 {
                return Err(NetError::PolicyDenied("domain name too long".to_string()));
            }
            req.push(0x03);
            req.push(hb.len() as u8);
            req.extend_from_slice(hb);
            req.extend_from_slice(&port.to_be_bytes());
        }
    }
    stream.write_all(&req)?;
    stream.flush()?;

    let mut reply_head = [0u8; 4];
    stream.read_exact(&mut reply_head)?;
    if reply_head[0] != 0x05 || reply_head[1] != 0x00 {
        return Err(NetError::Upstream(format!(
            "upstream SOCKS5 CONNECT failed with code {}",
            reply_head[1]
        )));
    }

    // Consume BND.ADDR + BND.PORT.
    let drain_len = match reply_head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len)?;
            (len[0] as usize) + 2
        }
        other => {
            return Err(NetError::Upstream(format!(
                "upstream SOCKS5 unknown ATYP {other}"
            )));
        }
    };
    let mut discard = vec![0u8; drain_len];
    stream.read_exact(&mut discard)?;
    Ok(())
}

fn http_connect_handshake(
    stream: &mut TcpStream,
    target: &SocksTarget,
    proxy: &UpstreamProxy,
) -> Result<(), NetError> {
    let authority = match target {
        SocksTarget::Ip(IpAddr::V4(v4), port) => format!("{v4}:{port}"),
        SocksTarget::Ip(IpAddr::V6(v6), port) => format!("[{v6}]:{port}"),
        SocksTarget::Domain(host, port) => format!("{host}:{port}"),
    };

    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(user) = &proxy.username {
        let pass = proxy.password.as_deref().unwrap_or_default();
        let encoded = base64_encode(format!("{user}:{pass}").as_bytes());
        req.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status_ok = status_line
        .split_whitespace()
        .nth(1)
        .map(|code| code == "200")
        .unwrap_or(false);
    if !status_ok {
        return Err(NetError::Upstream(format!(
            "upstream HTTP CONNECT rejected: {}",
            status_line.trim()
        )));
    }

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    Ok(())
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 { chunk[1] as usize } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as usize } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) & 0x3f] as char);
        out.push(TABLE[(n >> 12) & 0x3f] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(n >> 6) & 0x3f] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[n & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upstream_proxy_urls() {
        let p = UpstreamProxy::parse("socks5h://user:pass@127.0.0.1:10808").unwrap();
        assert_eq!(p.scheme, UpstreamScheme::Socks5);
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 10808);
        assert_eq!(p.username.as_deref(), Some("user"));
        assert_eq!(p.password.as_deref(), Some("pass"));

        let h = UpstreamProxy::parse("http://127.0.0.1:8080").unwrap();
        assert_eq!(h.scheme, UpstreamScheme::Http);
        assert_eq!(h.port, 8080);
        assert!(h.username.is_none());

        assert!(UpstreamProxy::parse("ftp://127.0.0.1:21").is_err());
    }

    #[test]
    fn base64_encodes_correctly() {
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    }
}
