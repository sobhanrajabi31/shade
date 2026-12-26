mod ui;

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use shade_core::{format_version, NetworkMode, SessionConfig};
use shade_geo::sha256::sha256_file;
use shade_geo::sync::{default_geoip_path, sync_geoip, SyncConfig, SyncOutcome};
use shade_geo::GeoDatabase;
use shade_net::{
    DestinationPolicy, DnsResolver, DohResolver, EgressProbe, GatewayConfig, GatewayServer,
    HttpsEgressProbe, KillSwitch, SystemResolver, VpnWatchdog, WatchdogConfig,
};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Interactive,
    Version,
    Help,
    Status,
    Probe {
        proxy: Option<String>,
        geoip: Option<PathBuf>,
    },
    GeoipSync {
        proxy: Option<String>,
        force: bool,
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
        return Ok(CliAction::Interactive);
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
        "geoip-sync" => {
            let mut proxy = None;
            let mut force = false;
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
                    "--force" => force = true,
                    other => return Err(format!("Unknown geoip-sync option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::GeoipSync { proxy, force })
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

fn current_release_tag() -> String {
    let base = env!("CARGO_PKG_VERSION");
    let prerelease = option_env!("SHADE_PRERELEASE")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if prerelease {
        format!("v{base}-test")
    } else {
        format!("v{base}")
    }
}

fn auto_geoip_path(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if explicit.is_some() {
        return explicit;
    }
    let default = default_geoip_path();
    if default.exists() {
        Some(default)
    } else {
        None
    }
}

fn geoip_status_label() -> String {
    let path = default_geoip_path();
    if !path.exists() {
        return "missing (will download on sync)".to_string();
    }
    match sha256_file(&path) {
        Ok(hash) => format!("ready ({})", &hash[..8]),
        Err(_) => "present (unreadable)".to_string(),
    }
}

fn run_geoip_sync(proxy: Option<String>, force: bool) -> bool {
    let config = SyncConfig {
        target_path: default_geoip_path(),
        release_tag: Some(current_release_tag()),
        network_mode: network_mode_from(proxy),
        timeout: Duration::from_secs(30),
        force,
    };
    let result = sync_geoip(&config, |progress| {
        ui::print_progress_bar(&progress);
    });
    println!();
    match result {
        Ok(SyncOutcome::UpToDate { path, sha256 }) => {
            ui::print_ok(
                "geoip:",
                &format!("up to date ({}) at {}", &sha256[..8], path.display()),
            );
            true
        }
        Ok(SyncOutcome::Downloaded {
            path,
            sha256,
            bytes,
        }) => {
            let mb = (bytes as f64) / (1024.0 * 1024.0);
            ui::print_ok(
                "geoip:",
                &format!(
                    "downloaded {mb:.1} MB ({}) -> {}",
                    &sha256[..8],
                    path.display()
                ),
            );
            true
        }
        Ok(SyncOutcome::Updated {
            path,
            sha256,
            bytes,
        }) => {
            let mb = (bytes as f64) / (1024.0 * 1024.0);
            ui::print_ok(
                "geoip:",
                &format!(
                    "updated to {mb:.1} MB ({}) -> {}",
                    &sha256[..8],
                    path.display()
                ),
            );
            true
        }
        Err(err) => {
            ui::print_warn("geoip sync:", &err.to_string());
            false
        }
    }
}

fn print_geoip(path: Option<&PathBuf>, ip: IpAddr) {
    let Some(db_path) = path else {
        return;
    };
    match GeoDatabase::from_file(db_path) {
        Ok(db) => match db.lookup(ip) {
            Ok(Some(geo)) => {
                ui::print_ok(
                    "geoip:",
                    &format!(
                        "{} / {} | tz={} | locale={} | accept={}",
                        geo.country_code, geo.city, geo.timezone, geo.locale, geo.accept_language
                    ),
                );
            }
            Ok(None) => ui::print_warn("geoip:", &format!("no record for {ip}")),
            Err(err) => ui::print_fail("geoip:", &format!("lookup failed ({err})")),
        },
        Err(err) => ui::print_fail("geoip:", &format!("open failed ({err})")),
    }
}

fn print_help() {
    println!("S·H·A·D·E {} — Stealth Hardened Anti-Detect Engine", version_string());
    println!();
    println!("Usage: shade [COMMAND]");
    println!();
    println!("Commands:");
    println!("  (no args)       Launch interactive tactical console");
    println!("  status          Show session defaults and Kill-Switch state");
    println!("  probe           Probe egress IPv4/IPv6 leak status and optional MMDB GeoIP");
    println!("                  [--proxy <url>] [--geoip <path.mmdb>]");
    println!("  geoip-sync      Download/update shade-geoip.mmdb with SHA-256 verification");
    println!("                  [--proxy <url>] [--force]");
    println!("  gateway         Start fail-closed local SOCKS5 gateway + VPN drift watchdog");
    println!("                  [--port <u16>] [--proxy <url>] [--geoip <path.mmdb>]");
    println!("                  [--interval <secs>] [--allow-ipv6-leak]");
    println!("                  [--doh-url <https://...>] [--system-dns]");
    println!("  -V, --version   Print version");
    println!("  -h, --help      Print help");
}

fn run_probe(proxy: Option<String>, geoip: Option<PathBuf>) -> bool {
    let mode = network_mode_from(proxy);
    let probe = match HttpsEgressProbe::new(&mode, Duration::from_secs(5)) {
        Ok(p) => p,
        Err(err) => {
            ui::print_err(&err.to_string());
            return false;
        }
    };
    match probe.probe_ipv4() {
        Ok(v4) => {
            ui::print_ok("egress_ipv4:", &v4.to_string());
            match probe.probe_ipv6() {
                Ok(Some(v6)) => ui::print_fail("ipv6_leak:", &format!("DETECTED ({v6})")),
                Ok(None) => ui::print_ok("ipv6_leak:", "none (safe)"),
                Err(err) => ui::print_warn("ipv6_check:", &format!("error ({err})")),
            }
            print_geoip(auto_geoip_path(geoip).as_ref(), IpAddr::V4(v4));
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
    geoip: Option<PathBuf>,
    interval_secs: u64,
    allow_ipv6_leak: bool,
    doh_url: Option<String>,
    system_dns: bool,
) -> i32 {
    let mode = network_mode_from(proxy);
    let resolver: Arc<dyn DnsResolver> = if system_dns {
        Arc::new(SystemResolver)
    } else if let Some(url) = doh_url {
        match DohResolver::new(vec![url], &mode, Duration::from_secs(5)) {
            Ok(r) => Arc::new(r),
            Err(err) => {
                ui::print_err(&err.to_string());
                return 1;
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
            ui::print_err(&err.to_string());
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
            ui::print_err(&format!("Failed to start gateway: {err}"));
            return 1;
        }
    };

    ui::print_ok("listening:", &format!("socks5h://{}", gw.local_addr()));
    ui::print_ok("dns_mode:", dns_label);
    ui::print_ok("egress_ipv4:", &baseline.ipv4.to_string());
    print_geoip(auto_geoip_path(geoip).as_ref(), IpAddr::V4(baseline.ipv4));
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

    // Auto-sync GeoIP on first launch (download if missing, update only if hash differs).
    ui::enter_screen(&ver, "Offline GeoIP Auto-Sync");
    let sync_ok = run_geoip_sync(None, false);
    thread::sleep(Duration::from_millis(if sync_ok { 700 } else { 1500 }));

    let mut redraw = true;

    loop {
        if redraw {
            ui::clear_screen();
            ui::print_banner(&ver);
            ui::print_posture_panel(&cfg, &geoip_status_label());
            ui::print_menu();
            redraw = false;
        }
        let Some(choice) = ui::prompt("Select option [0-4]: ") else {
            break;
        };
        match choice.to_ascii_lowercase().as_str() {
            "" | "0" | "q" | "exit" => break,
            "1" => {
                ui::enter_screen(&ver, "Egress IP & IPv6 Leak Probe");
                run_probe(None, None);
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
                            ui::print_err("Invalid port number.");
                            ui::pause_for_enter();
                            redraw = true;
                            continue;
                        }
                    }
                };
                let proxy_in = ui::prompt("Upstream proxy (blank = System VPN Tunnel): ")
                    .unwrap_or_default();
                let proxy = if proxy_in.is_empty() {
                    None
                } else {
                    Some(proxy_in)
                };
                let _ = run_gateway(port, proxy, None, 5, false, None, false);
                ui::pause_for_enter();
                redraw = true;
            }
            "3" => {
                ui::enter_screen(&ver, "Sync / Update Offline GeoIP Database");
                let path_in = ui::prompt("Custom .mmdb path (blank = auto-sync from GitHub Release): ")
                    .unwrap_or_default();
                let path_clean = path_in.trim_matches(|c| c == '"' || c == '\'');
                if path_clean.is_empty() {
                    let _ = run_geoip_sync(None, false);
                } else {
                    run_probe(None, Some(PathBuf::from(path_clean)));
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
            ui::print_banner(&version_string());
            ui::print_posture_panel(&cfg, &geoip_status_label());
        }
        Ok(CliAction::GeoipSync { proxy, force }) => {
            if !run_geoip_sync(proxy, force) {
                std::process::exit(1);
            }
        }
        Ok(CliAction::Probe { proxy, geoip }) => {
            if !run_probe(proxy, geoip) {
                std::process::exit(1);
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
            let code = run_gateway(
                port,
                proxy,
                geoip,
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
    fn parses_probe_and_gateway_commands() {
        assert_eq!(
            parse_args(&vec_args(&["probe", "--proxy", "socks5://127.0.0.1:10808"])),
            Ok(CliAction::Probe {
                proxy: Some("socks5://127.0.0.1:10808".to_string()),
                geoip: None,
            })
        );
        assert_eq!(
            parse_args(&vec_args(&["geoip-sync", "--force", "--proxy", "socks5://127.0.0.1:10808"])),
            Ok(CliAction::GeoipSync {
                proxy: Some("socks5://127.0.0.1:10808".to_string()),
                force: true,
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
