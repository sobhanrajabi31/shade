//! Localhost fail-closed SOCKS5 gateway server (CONNECT only; UDP ASSOCIATE blocked).

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use shade_core::NetworkMode;

use crate::dns::{DnsResolver, DohResolver};
use crate::error::NetError;
use crate::killswitch::KillSwitch;
use crate::policy::DestinationPolicy;
use crate::upstream::{connect_target, SocksTarget};
use crate::watchdog::WatchdogTrigger;

/// Optional RFC 1929 username/password authentication for the local gateway.
#[derive(Debug, Clone)]
pub struct GatewayAuth {
    pub username: String,
    pub password: String,
}

/// Configuration for `GatewayServer`.
#[derive(Debug, Clone)]
pub struct GatewayConfig {
    /// Port on `127.0.0.1`. Use `0` to let the OS assign an ephemeral port.
    pub bind_port: u16,
    pub network_mode: NetworkMode,
    pub policy: DestinationPolicy,
    pub resolver: Arc<dyn DnsResolver>,
    pub auth: Option<GatewayAuth>,
    pub connect_timeout: Duration,
    /// Optional watchdog trigger woken immediately on upstream proxy failures.
    pub on_upstream_error: Option<WatchdogTrigger>,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            bind_port: 0,
            network_mode: NetworkMode::SystemVpnTunnel,
            policy: DestinationPolicy::strict(),
            resolver: Arc::new(DohResolver::default_tunnel(Duration::from_secs(5))),
            auth: None,
            connect_timeout: Duration::from_secs(10),
            on_upstream_error: None,
        }
    }
}

/// Running local SOCKS5 gateway server.
pub struct GatewayServer;

impl GatewayServer {
    pub fn start(config: GatewayConfig, kill_switch: KillSwitch) -> Result<GatewayHandle, NetError> {
        let listener = TcpListener::bind(("127.0.0.1", config.bind_port))?;
        let local_addr = listener.local_addr()?;
        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_bg = Arc::clone(&stopped);
        let ks_bg = kill_switch.clone();
        let cfg = Arc::new(config);

        let thread = thread::spawn(move || {
            for incoming in listener.incoming() {
                if stopped_bg.load(Ordering::Acquire) {
                    break;
                }
                let stream = match incoming {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let _ = stream.set_nodelay(true);
                if !ks_bg.is_open() {
                    let ks_rej = ks_bg.clone();
                    let cfg_rej = Arc::clone(&cfg);
                    let _ = thread::Builder::new()
                        .stack_size(128 * 1024)
                        .spawn(move || {
                            let _ = reject_frozen_client(stream, &cfg_rej, &ks_rej);
                        });
                    continue;
                }
                let ks = ks_bg.clone();
                let cfg_conn = Arc::clone(&cfg);
                let _ = thread::Builder::new()
                    .stack_size(256 * 1024)
                    .spawn(move || {
                        let _ = handle_client(stream, &cfg_conn, &ks);
                    });
            }
        });

        Ok(GatewayHandle {
            local_addr,
            kill_switch,
            stopped,
            thread: Some(thread),
        })
    }
}

/// Handle controlling a running `GatewayServer`.
pub struct GatewayHandle {
    local_addr: SocketAddr,
    kill_switch: KillSwitch,
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl GatewayHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn kill_switch(&self) -> &KillSwitch {
        &self.kill_switch
    }

    /// Stop accepting connections, sever active tunnels, and join the accept thread.
    pub fn shutdown(mut self) {
        self.stopped.store(true, Ordering::Release);
        self.kill_switch.trip("gateway shutdown");
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(250));
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for GatewayHandle {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.kill_switch.trip("gateway dropped");
        let _ = TcpStream::connect_timeout(&self.local_addr, Duration::from_millis(100));
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn handle_client(
    mut client: TcpStream,
    config: &GatewayConfig,
    kill_switch: &KillSwitch,
) -> Result<(), NetError> {
    client.set_read_timeout(Some(config.connect_timeout))?;
    client.set_write_timeout(Some(config.connect_timeout))?;

    // RFC 1928 method negotiation.
    let mut header = [0u8; 2];
    client.read_exact(&mut header)?;
    if header[0] != 0x05 {
        return Err(NetError::Protocol("unsupported SOCKS version".to_string()));
    }
    let nmethods = header[1] as usize;
    let mut methods = vec![0u8; nmethods];
    client.read_exact(&mut methods)?;

    if let Some(auth) = &config.auth {
        if !methods.contains(&0x02) {
            client.write_all(&[0x05, 0xff])?;
            return Err(NetError::Protocol("client did not offer user/pass auth".to_string()));
        }
        client.write_all(&[0x05, 0x02])?;
        client.flush()?;
        verify_rfc1929_auth(&mut client, auth)?;
    } else {
        if !methods.contains(&0x00) {
            client.write_all(&[0x05, 0xff])?;
            return Err(NetError::Protocol("client did not offer no-auth".to_string()));
        }
        client.write_all(&[0x05, 0x00])?;
        client.flush()?;
    }

    // Request header: VER, CMD, RSV, ATYP.
    let mut req_head = [0u8; 4];
    client.read_exact(&mut req_head)?;
    if req_head[0] != 0x05 {
        return Err(NetError::Protocol("invalid request SOCKS version".to_string()));
    }

    let target = read_target(&mut client, req_head[3])?;

    // Reject BIND (0x02) and UDP ASSOCIATE (0x03) after draining the request so
    // Winsock sends a graceful FIN instead of TCP RST (10054).
    if req_head[1] != 0x01 {
        let _ = send_reply(&mut client, 0x07);
        let _ = client.shutdown(Shutdown::Write);
        return Err(NetError::PolicyDenied(format!(
            "SOCKS5 command {} rejected (CONNECT only)",
            req_head[1]
        )));
    }

    // Sinkhole hardcoded browser background hosts without counting them as user blocks.
    if let SocksTarget::Domain(host, _) = &target {
        if DestinationPolicy::is_browser_noise_host(host) {
            let _ = send_reply(&mut client, 0x02);
            let _ = client.shutdown(Shutdown::Write);
            return Err(NetError::PolicyDenied(format!(
                "blocked browser background host {host}"
            )));
        }
    }

    // Check Kill-Switch before touching the network.
    if !kill_switch.is_open() {
        kill_switch.record_blocked();
        let _ = send_reply(&mut client, 0x02);
        let _ = client.shutdown(Shutdown::Write);
        return Err(NetError::KillSwitchBlocked("gateway closed".to_string()));
    }

    // Connect upstream after policy enforcement.
    let upstream = match connect_target(
        &target,
        &config.network_mode,
        &config.policy,
        config.resolver.as_ref(),
        config.connect_timeout,
    ) {
        Ok(s) => s,
        Err(NetError::PolicyDenied(msg)) => {
            let _ = send_reply(&mut client, 0x02);
            let _ = client.shutdown(Shutdown::Write);
            return Err(NetError::PolicyDenied(msg));
        }
        Err(err) => {
            if matches!(err, NetError::Upstream(_)) {
                if let Some(trigger) = &config.on_upstream_error {
                    trigger.notify_upstream_failure();
                }
            }
            let _ = send_reply(&mut client, 0x05);
            let _ = client.shutdown(Shutdown::Write);
            return Err(err);
        }
    };

    // Atomically register tunnel sockets against the Kill-Switch.
    let guard = kill_switch.register_connection(client.try_clone()?, upstream.try_clone()?)?;

    // Clear handshake timeouts before bidirectional tunnel forwarding.
    client.set_read_timeout(None)?;
    client.set_write_timeout(None)?;
    upstream.set_read_timeout(None)?;
    upstream.set_write_timeout(None)?;

    send_reply(&mut client, 0x00)?;

    let client_r = client.try_clone()?;
    let upstream_w = upstream.try_clone()?;
    let c2u = thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            relay_stream(client_r, upstream_w);
        })?;

    relay_stream(upstream, client);
    let _ = c2u.join();

    drop(guard);
    Ok(())
}

/// Relay bytes between TCP streams using a 64 KiB buffer to cut syscall overhead.
fn relay_stream(mut reader: TcpStream, mut writer: TcpStream) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if writer.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = writer.shutdown(Shutdown::Both);
    let _ = reader.shutdown(Shutdown::Both);
}

fn verify_rfc1929_auth(client: &mut TcpStream, expected: &GatewayAuth) -> Result<(), NetError> {
    let mut ver_ulen = [0u8; 2];
    client.read_exact(&mut ver_ulen)?;
    if ver_ulen[0] != 0x01 {
        let _ = client.write_all(&[0x01, 0x01]);
        return Err(NetError::Protocol("invalid RFC1929 version".to_string()));
    }
    let mut user = vec![0u8; ver_ulen[1] as usize];
    client.read_exact(&mut user)?;

    let mut plen = [0u8; 1];
    client.read_exact(&mut plen)?;
    let mut pass = vec![0u8; plen[0] as usize];
    client.read_exact(&mut pass)?;

    let ok = user == expected.username.as_bytes() && pass == expected.password.as_bytes();
    if ok {
        client.write_all(&[0x01, 0x00])?;
        client.flush()?;
        Ok(())
    } else {
        let _ = client.write_all(&[0x01, 0x01]);
        let _ = client.flush();
        Err(NetError::Protocol("invalid gateway credentials".to_string()))
    }
}

fn read_target(client: &mut TcpStream, atyp: u8) -> Result<SocksTarget, NetError> {
    match atyp {
        0x01 => {
            let mut buf = [0u8; 6];
            client.read_exact(&mut buf)?;
            let ip = IpAddr::V4(Ipv4Addr::new(buf[0], buf[1], buf[2], buf[3]));
            let port = u16::from_be_bytes([buf[4], buf[5]]);
            Ok(SocksTarget::Ip(ip, port))
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len)?;
            let mut host_bytes = vec![0u8; len[0] as usize];
            client.read_exact(&mut host_bytes)?;
            let host = String::from_utf8(host_bytes)
                .map_err(|_| NetError::Protocol("invalid UTF-8 domain".to_string()))?;
            let mut port_buf = [0u8; 2];
            client.read_exact(&mut port_buf)?;
            let port = u16::from_be_bytes(port_buf);
            Ok(SocksTarget::Domain(host, port))
        }
        0x04 => {
            let mut buf = [0u8; 18];
            client.read_exact(&mut buf)?;
            let mut addr = [0u8; 16];
            addr.copy_from_slice(&buf[..16]);
            let ip = IpAddr::V6(Ipv6Addr::from(addr));
            let port = u16::from_be_bytes([buf[16], buf[17]]);
            Ok(SocksTarget::Ip(ip, port))
        }
        other => {
            let _ = send_reply(client, 0x08);
            Err(NetError::Protocol(format!("unsupported SOCKS5 ATYP {other}")))
        }
    }
}

fn reject_frozen_client(
    mut client: TcpStream,
    config: &GatewayConfig,
    ks: &KillSwitch,
) -> Result<(), NetError> {
    let short = Duration::from_millis(500);
    client.set_read_timeout(Some(short))?;
    client.set_write_timeout(Some(short))?;

    let mut is_noise = false;
    let mut header = [0u8; 2];
    if client.read_exact(&mut header).is_ok() && header[0] == 0x05 {
        let mut methods = vec![0u8; header[1] as usize];
        let _ = client.read_exact(&mut methods);
        if let Some(auth) = &config.auth {
            let _ = client.write_all(&[0x05, 0x02]);
            let _ = client.flush();
            if verify_rfc1929_auth(&mut client, auth).is_err() {
                let _ = client.shutdown(Shutdown::Write);
                return Ok(());
            }
        } else {
            let _ = client.write_all(&[0x05, 0x00]);
            let _ = client.flush();
        }

        let mut req_head = [0u8; 4];
        if client.read_exact(&mut req_head).is_ok() && req_head[0] == 0x05 {
            let target = read_target(&mut client, req_head[3]);
            is_noise = matches!(
                target,
                Ok(SocksTarget::Domain(ref h, _)) if DestinationPolicy::is_browser_noise_host(h)
            );
            let _ = send_reply(&mut client, 0x02);
        }
    }
    if !is_noise {
        ks.record_blocked();
    }
    let _ = client.shutdown(Shutdown::Write);
    Ok(())
}

fn send_reply(client: &mut TcpStream, rep: u8) -> io::Result<()> {
    client.write_all(&[0x05, rep, 0x00, 0x01, 0, 0, 0, 0, 0, 0])?;
    client.flush()
}
