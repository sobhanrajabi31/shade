mod ui;

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use shade_core::{format_version, format_version_channel, KillSwitchState, NetworkMode, SessionConfig};
use shade_engine::{discover_engine, LaunchSpec, RunningEngine};
use shade_ephemeral::{cleanup_stale_sessions, EphemeralProfile, StartPageInfo};
use shade_geo::OnlineGeoClient;
use shade_hud::{HudAction, HudServer, HudSessionInfo};
use shade_updater_core::{
    check_for_updates, data_dir, default_ipc_endpoint, generate_exit_token, launch_updater_silent,
    stage_release, startup_hygiene, sync_version_file, AppVersion, IpcServer, UpdateDecision,
};
use shade_identity::{generate_session_seed, synthesize_persona, OsFamily, WebRtcMode};
use shade_net::{
    is_same_loopback_port, resolve_network_mode, DestinationPolicy, DnsResolver, DohResolver,
    EgressProbe, GatewayConfig, GatewayServer, HttpsEgressProbe, Ipv6Status, KillSwitch,
    NetworkSource, RecoveryPolicy, SystemResolver, VpnWatchdog, WatchdogConfig,
};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Interactive,
    Version,
    Help,
    Status,
    Launch {
        url: Option<String>,
        proxy: Option<String>,
        direct_tunnel: bool,
        engine: Option<PathBuf>,
        webrtc: WebRtcMode,
        allow_ipv6_leak: bool,
        interval_secs: u64,
        recovery_policy: RecoveryPolicy,
        kill_on_trip: bool,
    },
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
        recovery_policy: RecoveryPolicy,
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
        "launch" => {
            let mut url = None;
            let mut proxy = None;
            let mut direct_tunnel = false;
            let mut engine = None;
            let mut webrtc = WebRtcMode::Off;
            let mut allow_ipv6_leak = false;
            let mut interval_secs = 30u64;
            let mut recovery_policy = RecoveryPolicy::StrictIp;
            let mut kill_on_trip = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--url" => {
                        i += 1;
                        url = Some(
                            args.get(i)
                                .cloned()
                                .ok_or_else(|| "Missing value for --url".to_string())?,
                        );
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
                    "--engine" => {
                        i += 1;
                        engine = Some(PathBuf::from(
                            args.get(i)
                                .ok_or_else(|| "Missing value for --engine".to_string())?,
                        ));
                    }
                    "--webrtc" => {
                        i += 1;
                        let mode = args
                            .get(i)
                            .ok_or_else(|| "Missing value for --webrtc".to_string())?;
                        webrtc = match mode.to_ascii_lowercase().as_str() {
                            "off" => WebRtcMode::Off,
                            "proxy" => WebRtcMode::ProxyOnly,
                            other => {
                                return Err(format!(
                                    "Invalid --webrtc mode '{other}' (expected off|proxy)"
                                ))
                            }
                        };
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
                    "--block-countries" => {
                        i += 1;
                        let csv = args
                            .get(i)
                            .ok_or_else(|| "Missing value for --block-countries".to_string())?;
                        recovery_policy = RecoveryPolicy::from_blocklist(
                            csv.split(',').map(|s| s.to_string()).collect(),
                        );
                    }
                    "--kill-on-trip" => kill_on_trip = true,
                    "--allow-ipv6-leak" => allow_ipv6_leak = true,
                    other => return Err(format!("Unknown launch option: {other}")),
                }
                i += 1;
            }
            Ok(CliAction::Launch {
                url,
                proxy,
                direct_tunnel,
                engine,
                webrtc,
                allow_ipv6_leak,
                interval_secs: interval_secs.max(5),
                recovery_policy,
                kill_on_trip,
            })
        }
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
            let mut interval_secs = 30u64;
            let mut allow_ipv6_leak = false;
            let mut doh_url = None;
            let mut system_dns = false;
            let mut recovery_policy = RecoveryPolicy::StrictIp;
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
                    "--block-countries" => {
                        i += 1;
                        let csv = args
                            .get(i)
                            .ok_or_else(|| "Missing value for --block-countries".to_string())?;
                        recovery_policy = RecoveryPolicy::from_blocklist(
                            csv.split(',').map(|s| s.to_string()).collect(),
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
                interval_secs: interval_secs.max(5),
                allow_ipv6_leak,
                doh_url,
                system_dns,
                recovery_policy,
            })
        }
        other => Err(format!("Unknown argument: {other}")),
    }
}

fn version_string() -> String {
    let base = env!("CARGO_PKG_VERSION");
    let sha = option_env!("SHADE_GIT_SHA");
    if let Some(ch) = option_env!("SHADE_CHANNEL") {
        return format_version_channel(base, if ch.is_empty() { None } else { Some(ch) }, sha);
    }
    let prerelease = option_env!("SHADE_PRERELEASE")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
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
    println!("  launch          Launch ephemeral zero-trace Ghost Browser (Camoufox / Firefox)");
    println!("                  [--url <url>] [--proxy <url>] [--direct-tunnel]");
    println!("                  [--engine <path>] [--webrtc off|proxy] [--allow-ipv6-leak]");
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
    println!();
    println!("Engine lookup order: --engine -> SHADE_ENGINE_PATH -> <exe_dir>/engine/ (S·H·A·D·E Engine) -> <exe_dir>/../engine/ -> PATH -> system Firefox");
}

fn run_launch(
    url: Option<String>,
    proxy: Option<String>,
    direct_tunnel: bool,
    engine_path: Option<PathBuf>,
    webrtc: WebRtcMode,
    allow_ipv6_leak: bool,
    interval_secs: u64,
    recovery_policy: RecoveryPolicy,
    kill_on_trip: bool,
) -> i32 {
    let Some(engine) = discover_engine(engine_path.as_deref()) else {
        ui::print_fail(
            "engine:",
            "not found (extract Firefox ESR / Firefox into ./engine/ next to shade, set SHADE_ENGINE_PATH, or pass --engine <path>)",
        );
        return 1;
    };
    let mut relaunch_url = url;
    let exit_code = 'session: loop {
        let resolved = resolve_network_mode(proxy.clone(), direct_tunnel);
        let watch_system_proxy = match (&resolved.source, &resolved.mode) {
            (NetworkSource::AutoSystemProxy, NetworkMode::UpstreamProxy(url)) => Some(url.clone()),
            _ => None,
        };
        ui::print_ok("engine:", &format!("{} ({})", engine.kind.label(), engine.path.display()));
        ui::print_ok("network_mode:", &resolved.display_label());
        ui::print_ok(
            "ks_policy:",
            &format!(
                "{} · {}",
                recovery_policy.display_label(),
                if kill_on_trip { "Hard-Kill" } else { "Soft-Freeze" }
            ),
        );

        let probe = match HttpsEgressProbe::new(&resolved.mode, Duration::from_secs(6)) {
            Ok(p) => Arc::new(p),
            Err(err) => {
                ui::print_fail("probe:", &err.to_string());
                break 'session 1;
            }
        };
        let ks = KillSwitch::new_armed();
        let (baseline, watchdog) = match VpnWatchdog::start(
            probe,
            ks.clone(),
            WatchdogConfig {
                interval: Duration::from_secs(interval_secs),
                recovery_interval: Duration::from_secs(4),
                max_consecutive_failures: 3,
                fail_on_ipv6_leak: !allow_ipv6_leak,
                recovery_policy: recovery_policy.clone(),
                watch_system_proxy,
            },
        ) {
            Ok(res) => res,
            Err(err) => {
                ui::print_fail("kill_switch:", &format!("Armed ({err})"));
                break 'session 1;
            }
        };
        ui::print_ok("egress_ipv4:", &baseline.ipv4.to_string());
        print_ipv6_status(&baseline.ipv6_status);

        let geo = if let Some(cached) = baseline.geo.clone() {
            cached
        } else {
            let geo_client = match OnlineGeoClient::new(&resolved.mode, Duration::from_secs(6)) {
                Ok(c) => c,
                Err(err) => {
                    ui::print_fail("geoip:", &err.to_string());
                    watchdog.stop();
                    break 'session 1;
                }
            };
            match geo_client.lookup_ip(IpAddr::V4(baseline.ipv4)) {
                Ok(g) => g,
                Err(err) => {
                    ui::print_fail("geoip:", &err.to_string());
                    watchdog.stop();
                    break 'session 1;
                }
            }
        };
        ui::print_ok("timezone:", &geo.timezone);
        ui::print_ok("locale:", &format!("{} | {}", geo.locale, geo.accept_language));

        let resolver: Arc<dyn DnsResolver> =
            Arc::new(DohResolver::default_tunnel(Duration::from_secs(5)));
        let resolver_ctrl = Arc::clone(&resolver);
        let gw = match GatewayServer::start(
            GatewayConfig {
                bind_port: 0,
                network_mode: resolved.mode.clone(),
                policy: DestinationPolicy::strict(),
                resolver,
                auth: None,
                connect_timeout: Duration::from_secs(10),
                on_upstream_error: Some(watchdog.trigger()),
            },
            ks.clone(),
        ) {
            Ok(h) => h,
            Err(err) => {
                ui::print_fail("gateway:", &format!("failed to start ({err})"));
                watchdog.stop();
                break 'session 1;
            }
        };
        ui::print_ok("gateway:", &format!("socks5h://{}", gw.local_addr()));

        let persona = synthesize_persona(&geo, OsFamily::current(), webrtc, generate_session_seed());
        let webrtc_label = match webrtc {
            WebRtcMode::Off => "off (disabled)",
            WebRtcMode::ProxyOnly => "proxy-only (no host candidates)",
        };
        let location = if geo.city.is_empty() {
            geo.country_code.clone()
        } else {
            format!("{} / {}", geo.country_code, geo.city)
        };
        let ks_label = format!(
            "{} · {}",
            recovery_policy.display_label(),
            if kill_on_trip { "Hard-Kill" } else { "Soft-Freeze" }
        );

        let hud = match HudServer::start(
            HudSessionInfo {
                egress_ip: baseline.ipv4.to_string(),
                location: location.clone(),
                timezone: geo.timezone.clone(),
                locale: geo.locale.clone(),
                ks_policy: ks_label.clone(),
                webrtc_label: webrtc_label.to_string(),
                gateway_port: gw.local_addr().port(),
                session_id: persona.session_id.clone(),
                version: version_string(),
            },
            ks.clone(),
        ) {
            Ok(h) => h,
            Err(err) => {
                ui::print_fail("hud:", &format!("failed to start ({err})"));
                watchdog.stop();
                gw.shutdown();
                break 'session 1;
            }
        };
        ui::print_ok(
            "hud:",
            &format!("http://127.0.0.1:{} (token-locked · live)", hud.port()),
        );

        let mut profile = match EphemeralProfile::create_with_hud(
            gw.local_addr().port(),
            Some(hud.port()),
            &persona,
        ) {
            Ok(p) => p,
            Err(err) => {
                ui::print_fail("profile:", &format!("failed to create ({err})"));
                hud.shutdown();
                watchdog.stop();
                gw.shutdown();
                break 'session 1;
            }
        };
        ui::print_ok("session:", &persona.session_id);
        ui::print_ok("webrtc:", webrtc_label);

        let start_info = StartPageInfo {
            egress_ip: baseline.ipv4.to_string(),
            location,
            timezone: geo.timezone.clone(),
            locale: geo.locale.clone(),
            ks_policy: ks_label,
            webrtc_label: webrtc_label.to_string(),
            gateway_port: gw.local_addr().port(),
            session_id: persona.session_id.clone(),
            version: version_string(),
        };
        let _ = profile.write_start_page(&start_info);

        let hud_start = hud.start_url();
        let effective_url = relaunch_url.as_deref().or(Some(hud_start.as_str()));
        let mut running = match RunningEngine::spawn(LaunchSpec {
            engine: &engine,
            profile: &profile,
            persona: &persona,
            start_url: effective_url,
        }) {
            Ok(r) => r,
            Err(err) => {
                ui::print_fail("launch:", &format!("failed to spawn browser ({err})"));
                let _ = profile.burn();
                hud.shutdown();
                watchdog.stop();
                gw.shutdown();
                break 'session 1;
            }
        };

        ui::print_ok("status:", "Ghost Browser running (zero-trace · Kill-Switch active)");
        let mut session_exit = 0;
        let mut should_burn = false;
        let mut last_state = KillSwitchState::Open;
        let mut last_country = geo.country_code.clone();
        let mut last_blocked = 0u64;
        let mut last_block_log: Option<Instant> = None;
        loop {
            if let Some(action) = hud.take_action() {
                match action {
                    HudAction::BurnAndRelaunch => {
                        ui::print_warn(
                            "burn:",
                            "Burn & New Session requested — wiping identity and relaunching...",
                        );
                        should_burn = true;
                    }
                    HudAction::ShutdownSession => {
                        ui::print_ok(
                            "session:",
                            "closed from Ghost UI — burning ephemeral profile",
                        );
                    }
                }
                running.terminate();
                break;
            }

            let cur_state = ks.state();
            if cur_state != last_state {
                match &cur_state {
                    KillSwitchState::Tripped { reason } => {
                        resolver_ctrl.clear_cache();
                        if kill_on_trip {
                            ui::print_fail("kill_switch:", &format!("{reason} — terminating browser"));
                            running.terminate();
                            session_exit = 3;
                            break;
                        }
                        ui::print_fail(
                            "kill_switch:",
                            &format!("FROZEN ({reason}) — all browser traffic blocked, waiting for recovery..."),
                        );
                    }
                    KillSwitchState::Open => {
                        last_block_log = None;
                        ui::print_ok("kill_switch:", "RECOVERED — traffic resumed");
                        if let Some(cc) = watchdog.current_country() {
                            if !cc.eq_ignore_ascii_case(&last_country) {
                                ui::print_warn(
                                    "country:",
                                    &format!("active IP moved to {cc} (browser TZ/locale still matches {last_country})"),
                                );
                                last_country = cc;
                            }
                        }
                    }
                    KillSwitchState::Armed => {}
                }
                last_state = cur_state;
            }

            if !ks.is_open() {
                let blocked_now = ks.blocked_count();
                if blocked_now > last_blocked {
                    let should_log = last_block_log
                        .map(|t| t.elapsed() >= Duration::from_secs(10))
                        .unwrap_or(true);
                    if should_log {
                        last_blocked = blocked_now;
                        last_block_log = Some(Instant::now());
                        ui::print_warn(
                            "gateway:",
                            &format!("blocked browser request(s) while frozen (total: {last_blocked})"),
                        );
                    }
                }
            }

            match running.try_exited() {
                Ok(Some(_)) => {
                    ui::print_ok("session:", "browser closed — burning ephemeral profile");
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(200)),
                Err(err) => {
                    ui::print_warn("monitor:", &format!("process check error ({err})"));
                    break;
                }
            }
        }

        hud.shutdown();
        watchdog.stop();
        gw.shutdown();
        match profile.burn() {
            Ok(()) => ui::print_ok("cleanup:", "ephemeral profile wiped"),
            Err(err) => ui::print_warn(
                "cleanup:",
                &format!(
                    "ephemeral profile wipe incomplete ({err}); path: {}",
                    profile.path().display()
                ),
            ),
        }

        if should_burn {
            relaunch_url = None;
            continue 'session;
        }
        break 'session session_exit;
    };
    exit_code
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
    recovery_policy: RecoveryPolicy,
) -> i32 {
    let resolved = resolve_network_mode(proxy, direct_tunnel);
    let watch_system_proxy = match (&resolved.source, &resolved.mode) {
        (NetworkSource::AutoSystemProxy, NetworkMode::UpstreamProxy(url)) => Some(url.clone()),
        _ => None,
    };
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
    let probe = match HttpsEgressProbe::new(&resolved.mode, Duration::from_secs(6)) {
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
            recovery_interval: Duration::from_secs(4),
            max_consecutive_failures: 3,
            fail_on_ipv6_leak: !allow_ipv6_leak,
            recovery_policy: recovery_policy.clone(),
            watch_system_proxy,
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
            on_upstream_error: Some(watchdog.trigger()),
        },
        ks.clone(),
    ) {
        Ok(h) => h,
        Err(err) => {
            ui::print_fail("gateway:", &format!("failed to start ({err})"));
            watchdog.stop();
            return 1;
        }
    };

    ui::print_ok("network_mode:", &resolved.display_label());
    ui::print_ok("listening:", &format!("socks5h://{}", gw.local_addr()));
    ui::print_ok("dns_mode:", dns_label);
    ui::print_ok("ks_policy:", &recovery_policy.display_label());
    ui::print_ok("egress_ipv4:", &baseline.ipv4.to_string());
    print_ipv6_status(&baseline.ipv6_status);
    print_online_geoip(&resolved.mode, IpAddr::V4(baseline.ipv4));
    ui::print_ok("kill_switch:", &format!("{:?}", ks.state()));

    let mut was_open = true;
    loop {
        let open_now = ks.is_open();
        if was_open && !open_now {
            let reason = match ks.state() {
                KillSwitchState::Tripped { reason } => reason,
                other => format!("{other:?}"),
            };
            ui::print_fail(
                "kill_switch:",
                &format!("FROZEN ({reason}) — waiting for recovery..."),
            );
            was_open = false;
        } else if !was_open && open_now {
            ui::print_ok("kill_switch:", "RECOVERED — traffic resumed");
            was_open = true;
        }
        thread::sleep(Duration::from_millis(250));
    }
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
            let engine = discover_engine(None);
            ui::clear_screen();
            ui::print_banner(&ver);
            ui::print_posture_panel(&cfg, &net, engine.as_ref());
            ui::print_menu();
            redraw = false;
        }
        let Some(choice) = ui::prompt("Select option [0-5]: ") else {
            break;
        };
        match choice.to_ascii_lowercase().as_str() {
            "" | "0" | "q" | "exit" => break,
            "1" => {
                ui::enter_screen(&ver, "Launch Ghost Browser (Zero-Trace)");
                let mode_in = ui::prompt("Kill-Switch recovery [1=Strict IP (default), 2=Country Blocklist]: ")
                    .unwrap_or_default();
                let recovery_policy = if mode_in == "2" {
                    let cc_in = ui::prompt("Blocked countries [IR]: ").unwrap_or_default();
                    let csv = if cc_in.trim().is_empty() { "IR" } else { cc_in.trim() };
                    RecoveryPolicy::from_blocklist(csv.split(',').map(|s| s.to_string()).collect())
                } else {
                    RecoveryPolicy::StrictIp
                };
                let _ = run_launch(None, None, false, None, WebRtcMode::Off, false, 30, recovery_policy, false);
                ui::pause_for_enter();
                redraw = true;
            }
            "2" => {
                ui::enter_screen(&ver, "Egress IP, IPv6 Leak & GeoIP / ASN Probe");
                run_probe(None, false);
                ui::pause_for_enter();
                redraw = true;
            }
            "3" => {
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
                let _ = run_gateway(port, proxy, false, 30, false, None, false, RecoveryPolicy::StrictIp);
                ui::pause_for_enter();
                redraw = true;
            }
            "4" => {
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
            "5" => {
                ui::enter_screen(&ver, "CLI Usage & Engine Paths");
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
    let _ = cleanup_stale_sessions();
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let ddir = data_dir();
    startup_hygiene(&install_dir, &ddir);
    let ver_str = version_string();
    sync_version_file(&ddir, &ver_str);
    let _ = (&check_for_updates, &default_ipc_endpoint, &generate_exit_token, &launch_updater_silent, &stage_release, &AppVersion::parse, &IpcServer::start);
    let _ = UpdateDecision::UpToDate;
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
            let engine = discover_engine(None);
            ui::print_banner(&version_string());
            ui::print_posture_panel(&cfg, &net, engine.as_ref());
        }
        Ok(CliAction::Launch {
            url,
            proxy,
            direct_tunnel,
            engine,
            webrtc,
            allow_ipv6_leak,
            interval_secs,
            recovery_policy,
            kill_on_trip,
        }) => {
            let code = run_launch(
                url,
                proxy,
                direct_tunnel,
                engine,
                webrtc,
                allow_ipv6_leak,
                interval_secs,
                recovery_policy,
                kill_on_trip,
            );
            std::process::exit(code);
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
            recovery_policy,
        }) => {
            let code = run_gateway(
                port,
                proxy,
                direct_tunnel,
                interval_secs,
                allow_ipv6_leak,
                doh_url,
                system_dns,
                recovery_policy,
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
            parse_args(&vec_args(&["gateway", "--port", "9055", "--interval", "10", "--allow-ipv6-leak", "--doh-url", "https://1.1.1.1/dns-query"])),
            Ok(CliAction::Gateway {
                port: 9055,
                proxy: None,
                direct_tunnel: false,
                interval_secs: 10,
                allow_ipv6_leak: true,
                doh_url: Some("https://1.1.1.1/dns-query".to_string()),
                system_dns: false,
                recovery_policy: RecoveryPolicy::StrictIp,
            })
        );
    }

    #[test]
    fn parses_launch_command() {
        assert_eq!(
            parse_args(&vec_args(&[
                "launch",
                "--url",
                "https://example.com",
                "--webrtc",
                "proxy",
                "--block-countries",
                "ir,ru",
                "--kill-on-trip",
                "--allow-ipv6-leak"
            ])),
            Ok(CliAction::Launch {
                url: Some("https://example.com".to_string()),
                proxy: None,
                direct_tunnel: false,
                engine: None,
                webrtc: WebRtcMode::ProxyOnly,
                allow_ipv6_leak: true,
                interval_secs: 30,
                recovery_policy: RecoveryPolicy::from_blocklist(vec![
                    "IR".to_string(),
                    "RU".to_string()
                ]),
                kill_on_trip: true,
            })
        );
    }

    #[test]
    fn rejects_unknown_cli_flag() {
        assert!(parse_args(&vec_args(&["--nope"])).is_err());
    }
}
