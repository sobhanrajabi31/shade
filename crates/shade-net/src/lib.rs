//! Fail-closed local gateway proxy, Kill-Switch, anti-leak policy, and VPN drift watchdog.

pub mod dns;
pub mod error;
pub mod killswitch;
pub mod policy;
pub mod probe;
pub mod socks5;
pub mod sysproxy;
pub mod upstream;
pub mod watchdog;

pub use dns::{DnsResolver, DohResolver, SystemResolver};
pub use error::NetError;
pub use killswitch::{ConnectionGuard, KillSwitch};
pub use policy::DestinationPolicy;
pub use probe::{EgressProbe, EgressSnapshot, HttpsEgressProbe, Ipv6Status};
pub use socks5::{GatewayAuth, GatewayConfig, GatewayHandle, GatewayServer};
pub use sysproxy::{
    detect_system_proxy, is_same_loopback_port, resolve_network_mode, NetworkSource,
    ResolvedNetwork,
};
pub use upstream::{connect_target, SocksTarget};
pub use watchdog::{RecoveryPolicy, VpnWatchdog, WatchdogConfig, WatchdogHandle, WatchdogTrigger};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use shade_core::{KillSwitchState, NetworkMode};

    fn start_echo_server() -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 256];
                while let Ok(n) = stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    if stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        });
        addr
    }

    fn socks5_connect_ipv4(
        gateway: SocketAddr,
        dest: SocketAddr,
        auth: Option<(&str, &str)>,
    ) -> Result<TcpStream, u8> {
        let mut s = TcpStream::connect(gateway).map_err(|_| 0xff)?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok();
        if let Some((user, pass)) = auth {
            s.write_all(&[0x05, 0x01, 0x02]).unwrap();
            let mut m = [0u8; 2];
            s.read_exact(&mut m).map_err(|_| 0xff)?;
            if m != [0x05, 0x02] {
                return Err(0xfe);
            }
            let mut areq = vec![0x01, user.len() as u8];
            areq.extend_from_slice(user.as_bytes());
            areq.push(pass.len() as u8);
            areq.extend_from_slice(pass.as_bytes());
            s.write_all(&areq).unwrap();
            let mut ar = [0u8; 2];
            s.read_exact(&mut ar).map_err(|_| 0xff)?;
            if ar[1] != 0x00 {
                return Err(0xfe);
            }
        } else {
            s.write_all(&[0x05, 0x01, 0x00]).unwrap();
            let mut m = [0u8; 2];
            s.read_exact(&mut m).map_err(|_| 0xff)?;
            if m != [0x05, 0x00] {
                return Err(0xfe);
            }
        }

        let ip = match dest.ip() {
            IpAddr::V4(v4) => v4.octets(),
            _ => panic!("expected ipv4"),
        };
        let port = dest.port().to_be_bytes();
        s.write_all(&[0x05, 0x01, 0x00, 0x01, ip[0], ip[1], ip[2], ip[3], port[0], port[1]])
            .unwrap();
        let mut rep = [0u8; 10];
        s.read_exact(&mut rep).map_err(|_| 0xff)?;
        if rep[1] != 0x00 {
            return Err(rep[1]);
        }
        Ok(s)
    }

    #[test]
    fn policy_blocks_private_loopback_and_ipv6_leaks() {
        let strict = DestinationPolicy::strict();
        for blocked in [
            "127.0.0.1",
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            let ip: IpAddr = blocked.parse().unwrap();
            assert!(strict.validate_ip(ip, 443).is_err(), "should block {blocked}");
        }

        assert!(strict
            .validate_ip(IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 0x1111)), 443)
            .is_err());
        assert!(strict.validate_hostname("localhost", 8080).is_err());
        assert!(strict.validate_hostname("printer.local", 80).is_err());
        assert!(strict.validate_hostname("api.internal", 443).is_err());

        assert!(strict.validate_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443).is_ok());
        assert!(strict.validate_ip(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), 443).is_ok());

        let mut allow_v6 = DestinationPolicy::strict();
        allow_v6.allow_ipv6 = true;
        let mapped_loopback: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        let mapped_lan: IpAddr = "::ffff:192.168.1.1".parse().unwrap();
        assert!(allow_v6.validate_ip(mapped_loopback, 443).is_err());
        assert!(allow_v6.validate_ip(mapped_lan, 443).is_err());
    }

    #[test]
    fn gateway_is_fail_closed_when_armed() {
        let echo = start_echo_server();
        let ks = KillSwitch::new_armed();
        let gw = GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: NetworkMode::SystemVpnTunnel,
                policy: DestinationPolicy::with_allowed_loopback_ports(vec![echo.port()]),
                resolver: Arc::new(SystemResolver),
                auth: None,
                connect_timeout: Duration::from_secs(2),
                on_upstream_error: None,
            },
            ks,
        )
        .unwrap();

        assert!(socks5_connect_ipv4(gw.local_addr(), echo, None).is_err());
        gw.shutdown();
    }

    #[test]
    fn gateway_forwards_and_severs_active_socket_on_trip() {
        let echo = start_echo_server();
        let ks = KillSwitch::new_armed();
        ks.open();

        let gw = GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: NetworkMode::SystemVpnTunnel,
                policy: DestinationPolicy::with_allowed_loopback_ports(vec![echo.port()]),
                resolver: Arc::new(SystemResolver),
                auth: None,
                connect_timeout: Duration::from_secs(2),
                on_upstream_error: None,
            },
            ks.clone(),
        )
        .unwrap();

        let mut client = socks5_connect_ipv4(gw.local_addr(), echo, None).unwrap();
        client.write_all(b"ping").unwrap();
        let mut buf = [0u8; 4];
        client.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping");

        let severed = ks.trip("vpn dropped");
        assert!(severed >= 1);
        assert!(matches!(ks.state(), KillSwitchState::Tripped { .. }));

        let mut after = [0u8; 4];
        let n = client.read(&mut after).unwrap_or(0);
        assert_eq!(n, 0);

        assert!(socks5_connect_ipv4(gw.local_addr(), echo, None).is_err());
        gw.shutdown();
    }

    #[test]
    fn frozen_gateway_sinkholes_browser_noise_without_incrementing_blocked_count() {
        assert!(DestinationPolicy::is_browser_noise_host("firefox.settings.services.mozilla.com"));
        assert!(DestinationPolicy::is_browser_noise_host("content-signature-2.cdn.mozilla.net"));
        assert!(!DestinationPolicy::is_browser_noise_host("mozilla.org"));
        assert!(!DestinationPolicy::is_browser_noise_host("example.com"));
        assert!(DestinationPolicy::strict()
            .validate_hostname("firefox.settings.services.mozilla.com", 443)
            .is_err());
        assert!(DestinationPolicy::strict()
            .validate_hostname("mozilla.org", 443)
            .is_ok());

        let ks = KillSwitch::new_armed();
        let gw = GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: NetworkMode::SystemVpnTunnel,
                policy: DestinationPolicy::strict(),
                resolver: Arc::new(SystemResolver),
                auth: None,
                connect_timeout: Duration::from_secs(2),
                on_upstream_error: None,
            },
            ks.clone(),
        )
        .unwrap();

        let connect_domain = |domain: &str| -> u8 {
            let mut s = TcpStream::connect(gw.local_addr()).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(2))).ok();
            s.write_all(&[0x05, 0x01, 0x00]).unwrap();
            let mut m = [0u8; 2];
            s.read_exact(&mut m).unwrap();
            let mut req = vec![0x05, 0x01, 0x00, 0x03, domain.len() as u8];
            req.extend_from_slice(domain.as_bytes());
            req.extend_from_slice(&443u16.to_be_bytes());
            s.write_all(&req).unwrap();
            let mut rep = [0u8; 10];
            s.read_exact(&mut rep).unwrap();
            rep[1]
        };

        assert_eq!(connect_domain("firefox.settings.services.mozilla.com"), 0x02);
        assert_eq!(ks.blocked_count(), 0);
        assert_eq!(connect_domain("example.com"), 0x02);
        assert_eq!(ks.blocked_count(), 1);
        gw.shutdown();
    }

    #[test]
    fn gateway_rejects_udp_associate_and_bind() {
        let ks = KillSwitch::new_armed();
        ks.open();
        let gw = GatewayServer::start(GatewayConfig::default(), ks).unwrap();

        for cmd in [0x02u8, 0x03u8] {
            let mut s = TcpStream::connect(gw.local_addr()).unwrap();
            s.write_all(&[0x05, 0x01, 0x00]).unwrap();
            let mut m = [0u8; 2];
            s.read_exact(&mut m).unwrap();
            s.write_all(&[0x05, cmd, 0x00, 0x01, 1, 1, 1, 1, 0x00, 0x50])
                .unwrap();
            let mut rep = [0u8; 10];
            s.read_exact(&mut rep).unwrap();
            assert_eq!(rep[1], 0x07, "cmd {cmd} must be rejected");
        }
        gw.shutdown();
    }

    #[test]
    fn gateway_enforces_optional_rfc1929_auth() {
        let echo = start_echo_server();
        let ks = KillSwitch::new_armed();
        ks.open();
        let gw = GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: NetworkMode::SystemVpnTunnel,
                policy: DestinationPolicy::with_allowed_loopback_ports(vec![echo.port()]),
                resolver: Arc::new(SystemResolver),
                auth: Some(GatewayAuth {
                    username: "shade".to_string(),
                    password: "secret".to_string(),
                }),
                connect_timeout: Duration::from_secs(2),
                on_upstream_error: None,
            },
            ks,
        )
        .unwrap();

        assert!(socks5_connect_ipv4(gw.local_addr(), echo, Some(("shade", "wrong"))).is_err());
        assert!(socks5_connect_ipv4(gw.local_addr(), echo, Some(("shade", "secret"))).is_ok());
        gw.shutdown();
    }

    struct MockProbe {
        results: Mutex<VecDeque<Result<Ipv4Addr, NetError>>>,
        v6: Ipv6Status,
    }

    impl EgressProbe for MockProbe {
        fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError> {
            self.results
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(NetError::Probe("exhausted".to_string())))
        }

        fn probe_ipv6(&self, _ipv4: Ipv4Addr) -> Result<Ipv6Status, NetError> {
            Ok(self.v6.clone())
        }
    }

    #[test]
    fn watchdog_trips_on_ip_drift() {
        let probe = Arc::new(MockProbe {
            results: Mutex::new(VecDeque::from([
                Ok(Ipv4Addr::new(185, 10, 20, 30)),
                Ok(Ipv4Addr::new(203, 0, 113, 99)),
            ])),
            v6: Ipv6Status::None,
        });
        let ks = KillSwitch::new_armed();
        let (baseline, handle) = VpnWatchdog::start(
            probe,
            ks.clone(),
            WatchdogConfig {
                interval: Duration::from_millis(25),
                recovery_interval: Duration::from_millis(25),
                max_consecutive_failures: 2,
                fail_on_ipv6_leak: true,
                recovery_policy: RecoveryPolicy::StrictIp,
                watch_system_proxy: None,
            },
        )
        .unwrap();
        assert_eq!(baseline.ipv4, Ipv4Addr::new(185, 10, 20, 30));
        assert!(ks.is_open());

        thread::sleep(Duration::from_millis(120));
        assert!(!ks.is_open());
        assert!(matches!(ks.state(), KillSwitchState::Tripped { .. }));
        handle.stop();
    }

    struct StickyProbe {
        current_ip: Mutex<Ipv4Addr>,
    }

    impl EgressProbe for StickyProbe {
        fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError> {
            Ok(*self.current_ip.lock().unwrap())
        }
        fn probe_ipv6(&self, _ipv4: Ipv4Addr) -> Result<Ipv6Status, NetError> {
            Ok(Ipv6Status::None)
        }
    }

    #[test]
    fn watchdog_soft_freezes_and_auto_recovers_on_strict_ip() {
        let base_ip = Ipv4Addr::new(185, 10, 20, 30);
        let probe = Arc::new(StickyProbe {
            current_ip: Mutex::new(base_ip),
        });
        let ks = KillSwitch::new_armed();
        let (_baseline, handle) = VpnWatchdog::start(
            probe.clone(),
            ks.clone(),
            WatchdogConfig {
                interval: Duration::from_secs(60),
                recovery_interval: Duration::from_secs(60),
                max_consecutive_failures: 2,
                fail_on_ipv6_leak: true,
                recovery_policy: RecoveryPolicy::StrictIp,
                watch_system_proxy: None,
            },
        )
        .unwrap();
        assert!(ks.is_open());

        *probe.current_ip.lock().unwrap() = Ipv4Addr::new(203, 0, 113, 99);
        handle.trigger().notify_upstream_failure();
        thread::sleep(Duration::from_millis(60));
        assert!(!ks.is_open(), "StrictIp must freeze when IP drifts");

        *probe.current_ip.lock().unwrap() = base_ip;
        handle.trigger().notify_upstream_failure();
        thread::sleep(Duration::from_millis(60));
        assert!(ks.is_open(), "StrictIp must reopen when baseline IP returns");
        handle.stop();
    }

    struct StickyCountryProbe {
        current: Mutex<(Ipv4Addr, &'static str)>,
    }

    impl EgressProbe for StickyCountryProbe {
        fn probe_ipv4(&self) -> Result<Ipv4Addr, NetError> {
            Ok(self.current.lock().unwrap().0)
        }
        fn probe_ipv6(&self, _ipv4: Ipv4Addr) -> Result<Ipv6Status, NetError> {
            Ok(Ipv6Status::None)
        }
        fn lookup_country(&self, _ipv4: Ipv4Addr) -> Result<String, NetError> {
            Ok(self.current.lock().unwrap().1.to_string())
        }
    }

    #[test]
    fn watchdog_blocklist_blocks_blacklisted_country_and_allows_safe_country() {
        let probe = Arc::new(StickyCountryProbe {
            current: Mutex::new((Ipv4Addr::new(185, 10, 20, 30), "DE")),
        });
        let ks = KillSwitch::new_armed();
        let (_baseline, handle) = VpnWatchdog::start(
            probe.clone(),
            ks.clone(),
            WatchdogConfig {
                interval: Duration::from_secs(60),
                recovery_interval: Duration::from_secs(60),
                max_consecutive_failures: 2,
                fail_on_ipv6_leak: true,
                recovery_policy: RecoveryPolicy::from_blocklist(vec!["ir".to_string()]),
                watch_system_proxy: None,
            },
        )
        .unwrap();
        assert!(ks.is_open());

        *probe.current.lock().unwrap() = (Ipv4Addr::new(5, 10, 20, 30), "IR");
        handle.trigger().notify_upstream_failure();
        thread::sleep(Duration::from_millis(60));
        assert!(!ks.is_open(), "Blocklist must freeze on IR");

        *probe.current.lock().unwrap() = (Ipv4Addr::new(195, 10, 20, 30), "NL");
        handle.trigger().notify_upstream_failure();
        thread::sleep(Duration::from_millis(60));
        assert!(ks.is_open(), "Blocklist must reopen on safe country NL");
        assert_eq!(handle.current_country().as_deref(), Some("NL"));
        handle.stop();
    }

    #[test]
    fn watchdog_trigger_wakes_immediately_on_upstream_signal() {
        let probe = Arc::new(MockProbe {
            results: Mutex::new(VecDeque::from([
                Ok(Ipv4Addr::new(185, 10, 20, 30)),
                Ok(Ipv4Addr::new(203, 0, 113, 99)),
            ])),
            v6: Ipv6Status::None,
        });
        let ks = KillSwitch::new_armed();
        let (_baseline, handle) = VpnWatchdog::start(
            probe,
            ks.clone(),
            WatchdogConfig {
                interval: Duration::from_secs(60),
                recovery_interval: Duration::from_secs(60),
                max_consecutive_failures: 2,
                fail_on_ipv6_leak: true,
                recovery_policy: RecoveryPolicy::StrictIp,
                watch_system_proxy: None,
            },
        )
        .unwrap();
        assert!(ks.is_open());
        handle.trigger().notify_upstream_failure();
        thread::sleep(Duration::from_millis(80));
        assert!(!ks.is_open(), "trigger must wake watchdog immediately");
        handle.stop();
    }

    #[derive(Debug)]
    struct MockRebindResolver;

    impl DnsResolver for MockRebindResolver {
        fn resolve_ipv4(&self, _host: &str) -> Result<Vec<Ipv4Addr>, NetError> {
            Ok(vec![Ipv4Addr::new(127, 0, 0, 1)])
        }
    }

    #[test]
    fn gateway_blocks_dns_rebinding_from_resolver() {
        let ks = KillSwitch::new_armed();
        ks.open();
        let gw = GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: NetworkMode::SystemVpnTunnel,
                policy: DestinationPolicy::strict(),
                resolver: Arc::new(MockRebindResolver),
                auth: None,
                connect_timeout: Duration::from_secs(2),
                on_upstream_error: None,
            },
            ks,
        )
        .unwrap();

        let mut s = TcpStream::connect(gw.local_addr()).unwrap();
        s.write_all(&[0x05, 0x01, 0x00]).unwrap();
        let mut m = [0u8; 2];
        s.read_exact(&mut m).unwrap();

        let domain = b"rebind.example";
        let mut req = vec![0x05, 0x01, 0x00, 0x03, domain.len() as u8];
        req.extend_from_slice(domain);
        req.extend_from_slice(&443u16.to_be_bytes());
        s.write_all(&req).unwrap();

        let mut rep = [0u8; 10];
        s.read_exact(&mut rep).unwrap();
        assert_eq!(rep[1], 0x02, "DNS rebinding to 127.0.0.1 must be denied with REP=0x02");
        gw.shutdown();
    }

    #[test]
    fn watchdog_opens_on_tunneled_dual_stack_ipv6() {
        let probe = Arc::new(MockProbe {
            results: Mutex::new(VecDeque::from([Ok(Ipv4Addr::new(185, 10, 20, 30))])),
            v6: Ipv6Status::Tunneled {
                ip: Ipv6Addr::new(0x2a00, 0x8c40, 0xf03f, 0xa2bd, 0, 0, 0x3a3f, 0xa2bd),
                country_code: "DE".to_string(),
                asn: Some(13335),
            },
        });
        let ks = KillSwitch::new_armed();
        let (baseline, handle) =
            VpnWatchdog::start(probe, ks.clone(), WatchdogConfig::default()).unwrap();
        assert!(matches!(baseline.ipv6_status, Ipv6Status::Tunneled { .. }));
        assert!(ks.is_open());
        handle.stop();
    }

    #[test]
    fn watchdog_refuses_to_open_on_ipv6_leak() {
        let probe = Arc::new(MockProbe {
            results: Mutex::new(VecDeque::from([Ok(Ipv4Addr::new(185, 10, 20, 30))])),
            v6: Ipv6Status::Leaked {
                ip: Ipv6Addr::new(0x2606, 0x4700, 0, 0, 0, 0, 0, 0x1111),
                reason: "country mismatch (IPv4=DE vs IPv6=US)".to_string(),
            },
        });
        let ks = KillSwitch::new_armed();
        let res = VpnWatchdog::start(probe, ks.clone(), WatchdogConfig::default());
        assert!(res.is_err());
        assert_eq!(ks.state(), KillSwitchState::Armed);
    }
}
