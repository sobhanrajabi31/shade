use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use shade_core::{format_version, NetworkMode, SessionConfig};
use shade_geo::GeoDatabase;
use shade_net::{
    DestinationPolicy, DnsResolver, DohResolver, EgressProbe, GatewayConfig, GatewayServer,
    HttpsEgressProbe, KillSwitch, SystemResolver, VpnWatchdog, WatchdogConfig,
};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Version,
    Help,
    Status,
    Probe {
        proxy: Option<String>,
        geoip: Option<PathBuf>,
    },
    Gateway {
        port: u16,
        proxy: Option<String>,
        geoip: Option<PathBuf>,
        interval_secs: u64,
        allow_ipv6_leak: bool,
        doh_url: Option<String>,
        system_dns: bool,
    },
}

fn parse_args(args: &[String]) -> Result<CliAction, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Ok(CliAction::Status);
    };
    match cmd {
        "status" => Ok(CliAction::Status),
        "-V" | "--version" => Ok(CliAction::Version),
        "-h" | "--help" => Ok(CliAction::Help),
        "probe" => {
            let mut proxy = None;
            let mut geoip = None;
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
                    "--geoip" => {
                        i += 1;
                        geoip = Some(PathBuf::from(
                            args.get(i)
                                .ok_or_else(|| "Missing value for --geoip".to_string())?,
                        ));
                    }
                    other => return Err(format!("Unknown probe option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::Probe { proxy, geoip })
        }
        "gateway" => {
            let mut port = 0u16;
            let mut proxy = None;
            let mut geoip = None;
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
                    "--geoip" => {
                        i += 1;
                        geoip = Some(PathBuf::from(
                            args.get(i)
                                .ok_or_else(|| "Missing value for --geoip".to_string())?,
                        ));
                    }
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
                geoip,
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

fn network_mode_from(proxy: Option<String>) -> NetworkMode {
    match proxy {
        Some(url) => NetworkMode::UpstreamProxy(url),
        None => NetworkMode::SystemVpnTunnel,
    }
}

fn print_geoip(path: Option<&PathBuf>, ip: IpAddr) {
    let Some(db_path) = path else {
        return;
    };
    match GeoDatabase::from_file(db_path) {
        Ok(db) => match db.lookup(ip) {
            Ok(Some(geo)) => {
                println!(
                    "geoip:        {} / {} | tz={} | locale={} | accept={}",
                    geo.country_code, geo.city, geo.timezone, geo.locale, geo.accept_language
                );
            }
            Ok(None) => println!("geoip:        no record for {ip}"),
            Err(err) => eprintln!("geoip lookup failed: {err}"),
        },
        Err(err) => eprintln!("geoip open failed: {err}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(CliAction::Version) => {
            println!("S·H·A·D·E {}", version_string());
        }
        Ok(CliAction::Help) => {
            println!("S·H·A·D·E {} — Stealth Hardened Anti-Detect Engine", version_string());
            println!();
            println!("Usage: shade [COMMAND]");
            println!();
            println!("Commands:");
            println!("  status          Show session defaults and Kill-Switch state (default)");
            println!("  probe           Probe egress IPv4/IPv6 leak status and optional MMDB GeoIP");
            println!("                  [--proxy <url>] [--geoip <path.mmdb>]");
            println!("  gateway         Start fail-closed local SOCKS5 gateway + VPN drift watchdog");
            println!("                  [--port <u16>] [--proxy <url>] [--geoip <path.mmdb>]");
            println!("                  [--interval <secs>] [--allow-ipv6-leak]");
            println!("                  [--doh-url <https://...>] [--system-dns]");
            println!("  -V, --version   Print version");
            println!("  -h, --help      Print help");
        }
        Ok(CliAction::Status) => {
            let cfg = SessionConfig::default();
            println!("S·H·A·D·E {}", version_string());
            println!("network_mode: {:?}", cfg.network_mode);
            println!("kill_switch:  {:?}", cfg.kill_switch);
            println!("zero_trace:   {}", cfg.zero_trace);
        }
        Ok(CliAction::Probe { proxy, geoip }) => {
            let mode = network_mode_from(proxy);
            let probe = match HttpsEgressProbe::new(&mode, Duration::from_secs(5)) {
                Ok(p) => p,
                Err(err) => {
                    eprintln!("{err}");
                    std::process::exit(1);
                }
            };
            match probe.probe_ipv4() {
                Ok(v4) => {
                    println!("egress_ipv4:  {v4}");
                    match probe.probe_ipv6() {
                        Ok(Some(v6)) => println!("ipv6_leak:    DETECTED ({v6})"),
                        Ok(None) => println!("ipv6_leak:    none"),
                        Err(err) => eprintln!("ipv6_check:   error ({err})"),
                    }
                    print_geoip(geoip.as_ref(), IpAddr::V4(v4));
                }
                Err(err) => {
                    eprintln!("probe failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        Ok(CliAction::Gateway {
            port,
            proxy,
            geoip,
            interval_secs,
            allow_ipv6_leak,
            doh_url,
            system_dns,
        }) => {
            let mode = network_mode_from(proxy);
            let resolver: Arc<dyn DnsResolver> = if system_dns {
                Arc::new(SystemResolver)
            } else if let Some(url) = doh_url {
                match DohResolver::new(vec![url], &mode, Duration::from_secs(5)) {
                    Ok(r) => Arc::new(r),
                    Err(err) => {
                        eprintln!("{err}");
                        std::process::exit(1);
                    }
                }
            } else {
                Arc::new(DohResolver::default_tunnel(Duration::from_secs(5)))
            };
            let dns_label = if system_dns {
                "SystemResolver (OS DNS)"
            } else {
                "DoH (encrypted, zero OS DNS, zero ECS)"
            };
            let probe = match HttpsEgressProbe::new(&mode, Duration::from_secs(5)) {
                Ok(p) => Arc::new(p),
                Err(err) => {
                    eprintln!("{err}");
                    std::process::exit(1);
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
                    eprintln!("Kill-Switch stayed Armed: {err}");
                    std::process::exit(1);
                }
            };
            let gw = match GatewayServer::start(
                GatewayConfig {
                    bind_port: port,
                    network_mode: mode,
                    policy: DestinationPolicy::strict(),
                    resolver,
                    auth: None,
                    connect_timeout: Duration::from_secs(10),
                },
                ks.clone(),
            ) {
                Ok(h) => h,
                Err(err) => {
                    eprintln!("Failed to start gateway: {err}");
                    std::process::exit(1);
                }
            };

            println!("S·H·A·D·E {} gateway listening on socks5h://{}", version_string(), gw.local_addr());
            println!("dns_mode:     {dns_label}");
            println!("egress_ipv4:  {}", baseline.ipv4);
            print_geoip(geoip.as_ref(), IpAddr::V4(baseline.ipv4));
            println!("kill_switch:  {:?}", ks.state());

            while ks.is_open() {
                thread::sleep(Duration::from_millis(250));
            }
            eprintln!("Kill-Switch tripped: {:?}", ks.state());
            watchdog.stop();
            gw.shutdown();
            std::process::exit(3);
        }
        Err(msg) => {
            eprintln!("{msg}");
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
        assert_eq!(parse_args(&vec_args(&[])), Ok(CliAction::Status));
        assert_eq!(parse_args(&vec_args(&["status"])), Ok(CliAction::Status));
        assert_eq!(parse_args(&vec_args(&["-V"])), Ok(CliAction::Version));
        assert_eq!(parse_args(&vec_args(&["--version"])), Ok(CliAction::Version));
        assert_eq!(parse_args(&vec_args(&["-h"])), Ok(CliAction::Help));
        assert_eq!(parse_args(&vec_args(&["--help"])), Ok(CliAction::Help));
    }

    #[test]
    fn parses_probe_and_gateway_commands() {
        assert_eq!(
            parse_args(&vec_args(&["probe", "--proxy", "socks5://127.0.0.1:10808"])),
            Ok(CliAction::Probe {
                proxy: Some("socks5://127.0.0.1:10808".to_string()),
                geoip: None,
            })
        );
        assert_eq!(
            parse_args(&vec_args(&["gateway", "--port", "9055", "--interval", "3", "--allow-ipv6-leak", "--doh-url", "https://1.1.1.1/dns-query"])),
            Ok(CliAction::Gateway {
                port: 9055,
                proxy: None,
                geoip: None,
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
