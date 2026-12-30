# Changelog

All notable changes to S·H·A·D·E follow [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Highlights

- **Ghost Browser Launch (`shade launch`):** Launches Camoufox or Firefox inside a fresh zero-trace profile matched automatically to your VPN IP, timezone, language, and location.
- **Zero-Trace Profile Burn:** Stores session state in RAM (`/dev/shm` on Linux when available) or temp space, wipes sensitive files on exit, and cleans up leftover sessions on startup.
- **Live Kill-Switch Termination:** Closes the browser immediately and burns the profile if your VPN drops or changes IP while browsing.
- **Anti-Leak Browser Defaults:** Locks browser traffic to the local SOCKS5 gateway while disabling WebRTC (or proxy-only), HTTP/3, IPv6, OS location, telemetry, and disk cache.
- **Custom Stripped Firefox ESR Pipeline (`engine/`):** Adds a dedicated GitHub Actions workflow to build a lightweight `S·H·A·D·E Engine` (`153.9.0esr`, ~55–75 MB target) without telemetry, updater, crashreporter, or bundled font bloat.

### Technical Changes

- **Identity synthesizer (`crates/shade-identity/`):** Add `std`-only `Persona` generator (`OsFamily`, `WebRtcMode::{Off, ProxyOnly}`, `ScreenGeometry`, `generate_session_seed`, `synthesize_persona`) with ±0.008° city-radius jitter, Gecko-native traits only (no `deviceMemory`), and chunked `CAMOU_CONFIG_*` serialization (`1800` chars Windows / `16000` Unix).
- **Ephemeral profile manager (`crates/shade-ephemeral/`):** Add `prefs::render_user_js` (SOCKS5 remote DNS, `allow_hijacking_localhost = true`, HTTP/3 off, IPv6 off, TRR mode 5, WebRTC off/proxy-only, OS geo/BSSID off, hardware FP APIs off, zero-trace storage, locale prefs, `toolkit.legacyUserProfileCustomizations.stylesheets = true`), `ephemeral_root()` (`/dev/shm` on Linux), `cleanup_stale_sessions()`, and `EphemeralProfile::{create, burn}` with zero-overwrite and `Drop` cleanup.
- **Engine launcher (`crates/shade-engine/`):** Add `discover_engine` (`--engine` -> `SHADE_ENGINE_PATH` -> `<exe_dir>/engine/` -> Camoufox cache -> system Firefox) and `RunningEngine::{spawn, try_exited, terminate}` injecting `TZ`, `MOZ_CRASHREPORTER_DISABLE=1`, `SHADE_SESSION_ID`, and `CAMOU_CONFIG_*` chunks with reap-on-`Drop`.
- **CLI integration (`crates/shade-cli/`):** Add `cleanup_stale_sessions()` on startup, `shade launch [--url] [--proxy] [--direct-tunnel] [--engine] [--webrtc off|proxy] [--allow-ipv6-leak]`, live `Browser Engine` posture indicator, and interactive menu `[1] Launch Ghost Browser`.
- **Engine discovery & URL normalization (`crates/shade-engine/src/lib.rs`):** Add `EngineKind::ShadeEngine` (highest priority) alongside `Camoufox`/`Firefox`, adjacent/nested/parent/`PATH` engine discovery, `SHADE_CONFIG_PATH` injection, and bare-domain URL normalization (`google.com` -> `https://google.com`).
- **Custom Firefox ESR build tree (`engine/`, `.github/workflows/engine-build.yml`, `crates/shade-identity/`, `crates/shade-ephemeral/`):** Add `Persona::to_shade_config_json()` written & zero-wiped as `shade.config.json`, `engine/version.json` (`153.9.0esr`), stripped `mozconfig.*`, locked `policies.json` + AutoConfig (`shade.cfg`), `apply_patches.py`, `strip_package.py`, and manual/monthly `engine-build.yml` with `sccache` and SHA-256 verification.

## [0.1.1] - 2026-12-30

### Highlights

- **Automatic Tunnel & System Proxy Detection:** Detects whether your VPN uses TUN mode or OS System Proxy automatically on Windows, Linux, and macOS without manual proxy setup.
- **Smart IPv6 Leak Detection:** Compares IPv6 and IPv4 locations so dual-stack VPN tunnels are recognized as safe instead of triggering false leak alerts.
- **Reliable Gateway Startup on Dual-Stack VPNs:** Allows the local privacy gateway to open when IPv6 shares your VPN region while still blocking IPv6 traffic inside the gateway.

### Technical Changes

- **Automatic OS System Proxy detection (`crates/shade-net/src/sysproxy.rs`, `lib.rs`, `crates/shade-cli/src/{ui,main}.rs`):** Detect active System Proxy via Win32 Registry (`HKCU\...\Internet Settings`), proxy env vars, Linux `gsettings`, or macOS `scutil --proxy` (preferring `socks5://` remote DNS over `http://`); add `resolve_network_mode()`, loopback self-port guard (`is_same_loopback_port`), live posture panel display, and `--direct-tunnel` override.
- **Region-aware IPv6 classification (`crates/shade-net/Cargo.toml`, `src/{probe,watchdog,lib}.rs`, `crates/shade-cli/src/main.rs`):** Add `Ipv6Status` (`None` / `Tunneled` / `Leaked`) and `classify_ipv6()` comparing IPv4 and IPv6 country codes via `OnlineGeoClient` (fail-closed `Leaked` on mismatch or lookup failure); allow `VpnWatchdog` to open on `Tunneled` dual-stack VPNs while `DestinationPolicy::strict()` continues blocking IPv6 inside the gateway; update `probe` and `gateway` output to `ipv6_status:`.

## [0.1.0] - 2026-12-30

### Highlights

- **Fail-Closed Proxy & Kill-Switch:** Routes traffic through a local privacy gateway that cuts active connections immediately if your VPN drops or changes IP.
- **Encrypted Tunnel DNS:** Resolves domain names over encrypted HTTPS inside your tunnel without touching system DNS or leaking your network region.
- **Live IP, Location & ASN Lookup:** Checks your VPN IP, country, city, timezone, language, and ISP/ASN in memory with zero database files saved to disk.
- **Interactive Console & Linux Launch:** Opens a colorful menu that stays open with full-screen tool views, aligned status alerts, and automatic terminal launch on Linux desktop.
- **Leak Protection:** Blocks local network scanning, private IP ranges, UDP bypasses, and dual-stack IPv6 leaks by default.

### Technical Changes

- **Online RAM-only GeoIP (`crates/shade-geo/`):** Remove offline MMDB reader, `sha256.rs`, `sync.rs`, `flate2`, and CI `geoip` job; add `std`-only JSON parser (`json.rs`, `MAX_JSON_DEPTH = 16`, handles `\/` escapes) and `OnlineGeoClient` (`online.rs`: `https://api.ip.sb/geoip/<ip>` primary + `https://ipwho.is/<ip>` fallback, `16 KiB` cap, `redirects(0)`, HTTPS host allowlist, timezone/coord sanitization) populating `asn`, `organization`, and `provider` on `GeoProfile`.
- **Tunnel-safe DoH resolver (`crates/shade-net/src/dns.rs`, `policy.rs`, `upstream.rs`, `socks5.rs`):** Add RFC 8484 encrypted DoH resolver using IP-literal defaults (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`), `ARCOUNT = 0` (zero ECS), RAM-only TTL cache (`30–300s`), and `validate_resolved_ipv4` anti-DNS-rebinding gate (`REP=0x02`).
- **Fail-closed gateway & Kill-Switch (`crates/shade-net/`):** Add localhost SOCKS5 gateway (`127.0.0.1:<port>`, `CONNECT` only; `BIND`/`UDP ASSOCIATE` rejected with `0x07`, optional RFC 1929 auth), atomic active-socket `KillSwitch`, strict `DestinationPolicy` (blocks loopback, RFC1918, CGNAT, link-local, multicast, IPv6 dual-stack, DNS rebinding), SOCKS5/HTTP `CONNECT` upstream chaining, HTTPS egress probe (`ureq`), and `VpnWatchdog` drift monitor.
- **Interactive TrueColor console & CLI (`crates/shade-cli/src/{ui,main}.rs`):** Add Win32 UTF-8 + VT100 init (`SetConsoleOutputCP(65001)`, `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, `SetConsoleTitleW`), 6-step cyan-to-indigo 3D banner, dedicated sub-screens (`ui::enter_screen`), viewport clear on `Enter` (`\x1b[2J\x1b[3J\x1b[H`), neutral aligned error rows (`ui::print_fail`, no `✖`), Linux GUI double-click terminal auto-launch (`SHADE_IN_TERMINAL=1`), and `status`, `probe`, `lookup <ip>`, `gateway` commands.
- **CI, release renderer, governance & Pages (`.github/`, `scripts/`, `site/`, `docs/`, `README*.md`):** Add cross-platform build/release matrix (Windows x64, Linux x64, macOS ARM64/Intel, Source archive, `SHA256SUMS.txt`), `render_release_notes.py` (Two-Audience format + annotated tags + auto-cleanup of stale pre-releases on official release), issue templates, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, and minimal GitHub Pages scaffold.
