mod ui;

use std::net::IpAddr;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use shade_core::{format_version, NetworkMode, SessionConfig};
use shade_geo::OnlineGeoClient;
use shade_net::{
    is_same_loopback_port, resolve_network_mode, DestinationPolicy, DnsResolver, DohResolver,
    EgressProbe, GatewayConfig, GatewayServer, HttpsEgressProbe, Ipv6Status, KillSwitch,
    SystemResolver, VpnWatchdog, WatchdogConfig,
};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Interactive,
    Version,
    Help,
    Status,
    Probe {
        proxy: Option<String>,
        direct_tunnel: bool,
    },
    Lookup {
        ip: IpAddr,
        proxy: Option<String>,
        direct_tunnel: bool,
    },
    Gateway {
        port: u16,
        proxy: Option<String>,
        direct_tunnel: bool,
        interval_secs: u64,
        allow_ipv6_leak: bool,
        doh_url: Option<String>,
        system_dns: bool,
    },
}

fn parse_args(args: &[String]) -> Result<CliAction, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Ok(CliAction::Interactive);
    };
    match cmd {
        "status" => Ok(CliAction::Status),
        "-V" | "--version" => Ok(CliAction::Version),
        "-h" | "--help" => Ok(CliAction::Help),
        "probe" => {
            let mut proxy = None;
            let mut direct_tunnel = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--proxy" => {
                        i += 1;
                        proxy = Some(
                            args.get(i)
                                .cloned()
                                .ok_or_else(|| "Missing value for --proxy".to_string())?,
                        );
                    }
                    "--direct-tunnel" => direct_tunnel = true,
                    other => return Err(format!("Unknown probe option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::Probe {
                proxy,
                direct_tunnel,
            })
        }
        "lookup" => {
            let ip_str = args
                .get(1)
                .ok_or_else(|| "Missing IP address for lookup".to_string())?;
            let ip = ip_str
                .parse::<IpAddr>()
                .map_err(|_| format!("Invalid IP address: {ip_str}"))?;
            let mut proxy = None;
            let mut direct_tunnel = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--proxy" => {
                        i += 1;
                        proxy = Some(
                            args.get(i)
                                .cloned()
                                .ok_or_else(|| "Missing value for --proxy".to_string())?,
                        );
                    }
                    "--direct-tunnel" => direct_tunnel = true,
                    other => return Err(format!("Unknown lookup option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::Lookup {
                ip,
                proxy,
                direct_tunnel,
            })
        }
        "gateway" => {
            let mut port = 0u16;
            let mut proxy = None;
            let mut direct_tunnel = false;
            let mut interval_secs = 5u64;
            let mut allow_ipv6_leak = false;
            let mut doh_url = None;
            let mut system_dns = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--port" => {
                        i += 1;
                        let val = args
                            .get(i)
                            .ok_or_else(|| "Missing value for --port".to_string())?;
                        port = val
                            .parse::<u16>()
                            .map_err(|_| format!("Invalid port: {val}"))?;
                    }
                    "--proxy" => {
                        i += 1;
                        proxy = Some(
                            args.get(i)
                                .cloned()
                                .ok_or_else(|| "Missing value for --proxy".to_string())?,
                        );
                    }
                    "--direct-tunnel" => direct_tunnel = true,
                    "--interval" => {
                        i += 1;
                        let val = args
                            .get(i)
                            .ok_or_else(|| "Missing value for --interval".to_string())?;
                        interval_secs = val
                            .parse::<u64>()
                            .map_err(|_| format!("Invalid interval: {val}"))?;
                    }
                    "--doh-url" => {
                        i += 1;
                        doh_url = Some(
                            args.get(i)
                                .cloned()
                                .ok_or_else(|| "Missing value for --doh-url".to_string())?,
                        );
                    }
                    "--system-dns" => system_dns = true,
                    "--allow-ipv6-leak" => allow_ipv6_leak = true,
                    other => return Err(format!("Unknown gateway option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::Gateway {
                port,
                proxy,
                direct_tunnel,
                interval_secs: interval_secs.max(1),
                allow_ipv6_leak,
                doh_url,
                system_dns,
            })
        }
        other => Err(format!("Unknown argument: {other}")),
    }
}

fn version_string() -> String {
    let base = env!("CARGO_PKG_VERSION");
    let prerelease = option_env!("SHADE_PRERELEASE")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let sha = option_env!("SHADE_GIT_SHA");
    format_version(base, prerelease, sha)
}

fn print_online_geoip(mode: &NetworkMode, ip: IpAddr) -> bool {
    let client = match OnlineGeoClient::new(mode, Duration::from_secs(5)) {
        Ok(c) => c,
        Err(err) => {
            ui::print_fail("geoip:", &err.to_string());
            return false;
        }
    };
    match client.lookup_ip(ip) {
        Ok(geo) => {
            let loc = if geo.city.is_empty() {
                geo.country_code.clone()
            } else {
                format!("{} / {}", geo.country_code, geo.city)
            };
            ui::print_ok("location:", &loc);
            ui::print_ok("timezone:", &geo.timezone);
            ui::print_ok("locale:", &format!("{} | {}", geo.locale, geo.accept_language));
            match (geo.asn, geo.organization.as_deref()) {
                (Some(asn), Some(org)) => ui::print_ok("asn / org:", &format!("AS{asn} · {org}")),
                (Some(asn), None) => ui::print_ok("asn / org:", &format!("AS{asn}")),
                (None, Some(org)) => ui::print_ok("asn / org:", org),
                (None, None) => {}
            }
            ui::print_ok("geoip_src:", &format!("{} (RAM-only)", geo.provider));
            true
        }
        Err(err) => {
            ui::print_fail("geoip:", &err.to_string());
            false
        }
    }
}

fn print_ipv6_status(status: &Ipv6Status) {
    match status {
        Ipv6Status::None => ui::print_ok("ipv6_status:", "none (IPv4-only · safe)"),
        Ipv6Status::Tunneled {
            ip, country_code, ..
        } => ui::print_ok(
            "ipv6_status:",
            &format!("tunneled ({country_code} · {ip} · blocked in gateway)"),
        ),
        Ipv6Status::Leaked { ip, reason } => {
            ui::print_fail("ipv6_status:", &format!("LEAK DETECTED ({ip} · {reason})"))
        }
    }
}

fn print_help() {
    println!("S·H·A·D·E {} — Stealth Hardened Anti-Detect Engine", version_string());
    println!();
    println!("Usage: shade [COMMAND]");
    println!();
    println!("Commands:");
    println!("  (no args)       Launch interactive tactical console");
    println!("  status          Show session defaults, detected network mode, and Kill-Switch");
    println!("  probe           Probe egress IPv4/IPv6 leak status and online GeoIP/ASN");
    println!("                  [--proxy <url>] [--direct-tunnel]");
    println!("  lookup <ip>     Lookup GeoIP, timezone, locale, and ASN for an IP (RAM-only)");
    println!("                  [--proxy <url>] [--direct-tunnel]");
    println!("  gateway         Start fail-closed local SOCKS5 gateway + VPN drift watchdog");
    println!("                  [--port <u16>] [--proxy <url>] [--direct-tunnel]");
    println!("                  [--interval <secs>] [--doh-url <https://...>]");
    println!("                  [--system-dns] [--allow-ipv6-leak]");
    println!("  -V, --version   Print version");
    println!("  -h, --help      Print help");
}

fn run_probe(proxy: Option<String>, direct_tunnel: bool) -> bool {
    let resolved = resolve_network_mode(proxy, direct_tunnel);
    ui::print_ok("network_mode:", &resolved.display_label());
    let probe = match HttpsEgressProbe::new(&resolved.mode, Duration::from_secs(5)) {
        Ok(p) => p,
        Err(err) => {
            ui::print_fail("probe:", &err.to_string());
            return false;
        }
    };
    match probe.probe_ipv4() {
        Ok(v4) => {
            ui::print_ok("egress_ipv4:", &v4.to_string());
            match probe.probe_ipv6(v4) {
                Ok(status) => print_ipv6_status(&status),
                Err(err) => ui::print_warn("ipv6_check:", &format!("error ({err})")),
            }
            print_online_geoip(&resolved.mode, IpAddr::V4(v4));
            true
        }
        Err(err) => {
            ui::print_fail("probe:", &format!("failed ({err})"));
            false
        }
    }
}

fn run_gateway(
    port: u16,
    proxy: Option<String>,
    direct_tunnel: bool,
    interval_secs: u64,
    allow_ipv6_leak: bool,
    doh_url: Option<String>,
    system_dns: bool,
) -> i32 {
    let resolved = resolve_network_mode(proxy, direct_tunnel);
    if let NetworkMode::UpstreamProxy(url) = &resolved.mode {
        if port != 0 && is_same_loopback_port(url, port) {
            ui::print_fail(
                "gateway:",
                "local port conflicts with detected system proxy (loop prevented)",
            );
            return 1;
        }
    }

    let resolver: Arc<dyn DnsResolver> = if system_dns {
        Arc::new(SystemResolver)
    } else if let Some(url) = doh_url {
        match DohResolver::new(vec![url], &resolved.mode, Duration::from_secs(5)) {
            Ok(r) => Arc::new(r),
            Err(err) => {
                ui::print_fail("dns:", &err.to_string());
                return 1;
            }
        }
    } else {
        Arc::new(DohResolver::default_tunnel(Duration::from_secs(5)))
    };
    let dns_label = if matches!(resolved.mode, NetworkMode::UpstreamProxy(_)) {
        "Remote DNS via upstream proxy (zero OS DNS)"
    } else if system_dns {
        "SystemResolver (OS DNS)"
    } else {
        "DoH (encrypted, zero OS DNS, zero ECS)"
    };
    let probe = match HttpsEgressProbe::new(&resolved.mode, Duration::from_secs(5)) {
        Ok(p) => Arc::new(p),
        Err(err) => {
            ui::print_fail("probe:", &err.to_string());
            return 1;
        }
    };
    let ks = KillSwitch::new_armed();
    let (baseline, watchdog) = match VpnWatchdog::start(
        probe,
        ks.clone(),
        WatchdogConfig {
            interval: Duration::from_secs(interval_secs),
            max_consecutive_failures: 2,
            fail_on_ipv6_leak: !allow_ipv6_leak,
        },
    ) {
        Ok(res) => res,
        Err(err) => {
            ui::print_fail("kill_switch:", &format!("Armed ({err})"));
            return 1;
        }
    };
    let gw = match GatewayServer::start(
        GatewayConfig {
            bind_port: port,
            network_mode: resolved.mode.clone(),
            policy: DestinationPolicy::strict(),
            resolver,
            auth: None,
            connect_timeout: Duration::from_secs(10),
        },
        ks.clone(),
    ) {
        Ok(h) => h,
        Err(err) => {
            ui::print_fail("gateway:", &format!("failed to start ({err})"));
            return 1;
        }
    };

    ui::print_ok("network_mode:", &resolved.display_label());
    ui::print_ok("listening:", &format!("socks5h://{}", gw.local_addr()));
    ui::print_ok("dns_mode:", dns_label);
    ui::print_ok("egress_ipv4:", &baseline.ipv4.to_string());
    print_ipv6_status(&baseline.ipv6_status);
    print_online_geoip(&resolved.mode, IpAddr::V4(baseline.ipv4));
    ui::print_ok("kill_switch:", &format!("{:?}", ks.state()));

    while ks.is_open() {
        thread::sleep(Duration::from_millis(250));
    }
    ui::print_fail("kill_switch:", &format!("tripped ({:?})", ks.state()));
    watchdog.stop();
    gw.shutdown();
    3
}

fn run_interactive() {
    if ui::relaunch_in_terminal_if_needed() {
        return;
    }
    let cfg = SessionConfig::default();
    let ver = version_string();
    let mut redraw = true;

    loop {
        if redraw {
            let net = resolve_network_mode(None, false);
            ui::clear_screen();
            ui::print_banner(&ver);
            ui::print_posture_panel(&cfg, &net);
            ui::print_menu();
            redraw = false;
        }
        let Some(choice) = ui::prompt("Select option [0-4]: ") else {
            break;
        };
        match choice.to_ascii_lowercase().as_str() {
            "" | "0" | "q" | "exit" => break,
            "1" => {
                ui::enter_screen(&ver, "Egress IP, IPv6 Leak & GeoIP / ASN Probe");
                run_probe(None, false);
                ui::pause_for_enter();
                redraw = true;
            }
            "2" => {
                ui::enter_screen(&ver, "Start Fail-Closed SOCKS5 Gateway");
                let port_str = ui::prompt("Local port [9055]: ").unwrap_or_default();
                let port = if port_str.is_empty() {
                    9055
                } else {
                    match port_str.parse::<u16>() {
                        Ok(p) => p,
                        Err(_) => {
                            ui::print_fail("port:", "invalid port number");
                            ui::pause_for_enter();
                            redraw = true;
                            continue;
                        }
                    }
                };
                let proxy_in = ui::prompt("Upstream proxy (blank = auto-detect OS / VPN): ")
                    .unwrap_or_default();
                let proxy = if proxy_in.is_empty() {
                    None
                } else {
                    Some(proxy_in)
                };
                let _ = run_gateway(port, proxy, false, 5, false, None, false);
                ui::pause_for_enter();
                redraw = true;
            }
            "3" => {
                ui::enter_screen(&ver, "Lookup Custom IP (GeoIP / ASN)");
                let Some(ip_in) = ui::prompt("Enter IP address: ") else {
                    break;
                };
                let resolved = resolve_network_mode(None, false);
                ui::print_ok("network_mode:", &resolved.display_label());
                match ip_in.trim().parse::<IpAddr>() {
                    Ok(ip) => {
                        print_online_geoip(&resolved.mode, ip);
                    }
                    Err(_) => {
                        ui::print_fail("ip:", &format!("invalid address '{ip_in}'"));
                    }
                }
                ui::pause_for_enter();
                redraw = true;
            }
            "4" => {
                ui::enter_screen(&ver, "CLI Usage & Commands");
                print_help();
                ui::pause_for_enter();
                redraw = true;
            }
            other => {
                ui::print_warn("input:", &format!("unknown option '{other}'"));
            }
        }
    }
}

fn main() {
    ui::init_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(CliAction::Interactive) => run_interactive(),
        Ok(CliAction::Version) => {
            println!("S·H·A·D·E {}", version_string());
        }
        Ok(CliAction::Help) => print_help(),
        Ok(CliAction::Status) => {
            let cfg = SessionConfig::default();
            let net = resolve_network_mode(None, false);
            ui::print_banner(&version_string());
            ui::print_posture_panel(&cfg, &net);
        }
        Ok(CliAction::Probe {
            proxy,
            direct_tunnel,
        }) => {
            if !run_probe(proxy, direct_tunnel) {
                std::process::exit(1);
            }
        }
        Ok(CliAction::Lookup {
            ip,
            proxy,
            direct_tunnel,
        }) => {
            let resolved = resolve_network_mode(proxy, direct_tunnel);
            ui::print_ok("network_mode:", &resolved.display_label());
            if !print_online_geoip(&resolved.mode, ip) {
                std::process::exit(1);
            }
        }
        Ok(CliAction::Gateway {
            port,
            proxy,
            direct_tunnel,
            interval_secs,
            allow_ipv6_leak,
            doh_url,
            system_dns,
        }) => {
            let code = run_gateway(
                port,
                proxy,
                direct_tunnel,
                interval_secs,
                allow_ipv6_leak,
                doh_url,
                system_dns,
            );
            std::process::exit(code);
        }
        Err(msg) => {
            ui::print_err(&msg);
            eprintln!("Run `shade --help` for usage.");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_known_cli_flags() {
        assert_eq!(parse_args(&vec_args(&[])), Ok(CliAction::Interactive));
        assert_eq!(parse_args(&vec_args(&["status"])), Ok(CliAction::Status));
        assert_eq!(parse_args(&vec_args(&["-V"])), Ok(CliAction::Version));
        assert_eq!(parse_args(&vec_args(&["--version"])), Ok(CliAction::Version));
        assert_eq!(parse_args(&vec_args(&["-h"])), Ok(CliAction::Help));
        assert_eq!(parse_args(&vec_args(&["--help"])), Ok(CliAction::Help));
    }

    #[test]
    fn parses_probe_lookup_and_gateway_commands() {
        assert_eq!(
            parse_args(&vec_args(&["probe", "--proxy", "socks5://127.0.0.1:10808"])),
            Ok(CliAction::Probe {
                proxy: Some("socks5://127.0.0.1:10808".to_string()),
                direct_tunnel: false,
            })
        );
        assert_eq!(
            parse_args(&vec_args(&["lookup", "1.1.1.1", "--direct-tunnel"])),
            Ok(CliAction::Lookup {
                ip: "1.1.1.1".parse().unwrap(),
                proxy: None,
                direct_tunnel: true,
            })
        );
        assert_eq!(
            parse_args(&vec_args(&["gateway", "--port", "9055", "--interval", "3", "--allow-ipv6-leak", "--doh-url", "https://1.1.1.1/dns-query"])),
            Ok(CliAction::Gateway {
                port: 9055,
                proxy: None,
                direct_tunnel: false,
                interval_secs: 3,
                allow_ipv6_leak: true,
                doh_url: Some("https://1.1.1.1/dns-query".to_string()),
                system_dns: false,
            })
        );
    }

    #[test]
    fn rejects_unknown_cli_flag() {
        assert!(parse_args(&vec_args(&["--nope"])).is_err());
    }
}
