# Changelog

All notable changes to S·H·A·D·E follow [Semantic Versioning](https://semver.org/).

## [0.5.0] - 2027-01-01

### Highlights

- **Built-In Auto-Updater (Signed & Rollback-Safe):** Adds a standalone updater paired with S·H·A·D·E that verifies Ed25519 signatures and SHA-256 checksums before replacing binaries, keeps your portable `core/` engine untouched, and automatically rolls back if a new build fails startup health checks.
- **Modern About & Updates Page:** Adds a sleek dark `/about` page inside the Ghost HUD with an Official / Pre-release channel switch, active rollback floor indicator, engine status, and one-click update check.
- **Multi-Channel Pre-Releases:** Uses strict SemVer 2.0 `vX.Y.Z-test.<N>` numbering with ETag caching and VPN/proxy-aware update checks.

### Technical Changes

- **Shared updater core (`crates/shade-updater-core/`):** Implement `AppVersion` 5-tuple ordering, 4-rule decision matrix, tamper-proof `Rollback-Lock` floor (`MIN_ROLLBACK_VERSION = "0.5.0"`), HTTPS/host-allowlist/redirect validation, Ed25519 verify-before-parse (`UPDATER_PUBKEY_HEX`), 64 KiB streaming constant-time SHA-256, Option A IPC (Windows Named Pipe SDDL / Unix socket `0600`), PID-reuse-safe exit wait, and `core/`-preserving binary extraction.
- **Standalone updater (`crates/shade-updater/`):** Add dual-mode `shade-updater` binary (`--silent` with `--token-stdin` and 10s/1.5s `PING`/`PONG` health-check auto-rollback; interactive recovery mode without auto-relaunch).
- **About & Updates HUD (`crates/shade-hud/src/lib.rs`, `crates/shade-cli/`):** Add `/about` (Obsidian palette, inline SVG emblem, `Official | Pre-release` segmented switch, `/api/update/status`), startup hygiene, `version.txt` sync, and `shade-updater-core` integration.
- **CI signing & `test.<N>` tags (`scripts/sign_checksums.py`, `scripts/version.py`, `scripts/render_release_notes.py`, `.github/workflows/build.yml`):** Add Ed25519 signing for `SHA256SUMS.txt.sig` with derived-pubkey check and `test.<N>` auto-numbering.

## [0.4.1] - 2027-01-01

### Highlights

- **Faster Page Loads & DNS:** Reuses encrypted DNS connections, merges duplicate lookups, and keeps a small RAM-only asset cache so repeat page visits skip re-downloading scripts and styles without touching disk.
- **Lower CPU & Memory Overhead:** Cuts proxy thread stack usage, optimizes data relay buffers, caps background content processes, and pauses HUD status polling while the tab is hidden.
- **Faster Session Startup:** Reuses the GeoIP result from the initial leak probe instead of fetching it twice on launch or Burn relaunch.

### Technical Changes

- **Release profile (`Cargo.toml`):** Enable `lto = "thin"`, `codegen-units = 1`, `opt-level = 3`, `strip = "symbols"`, and `panic = "abort"`.
- **DoH pooling & singleflight (`crates/shade-net/src/dns.rs`):** Add HTTPS keep-alive pool (`max_idle_connections(8)`, `max_idle_connections_per_host(4)`), transparent `Connection: close` retry on stale sockets, `Condvar`-based singleflight coalescing, bounded cache (`MAX_CACHE_ENTRIES = 1024`), and `clear_cache()` on `DnsResolver` invoked on `KillSwitchState::Tripped`.
- **SOCKS5 relay hot path (`crates/shade-net/src/{socks5,upstream}.rs`):** Set `TCP_NODELAY` on accepted/upstream sockets, use `256 KiB` / `128 KiB` thread stacks instead of default `2 MiB`, and replace `io::copy` with a `64 KiB` `relay_stream` buffer.
- **GeoIP probe caching (`crates/shade-net/src/{probe,watchdog}.rs`, `crates/shade-cli/src/main.rs`):** Cache `GeoProfile` inside `HttpsEgressProbe` and attach it to `EgressSnapshot.geo` to eliminate the duplicate startup `api.ip.sb` call.
- **HUD & Gecko low-RAM tuning (`crates/shade-hud/src/lib.rs`, `crates/shade-ephemeral/src/{prefs,lib}.rs`):** Set `TCP_NODELAY` and `document.hidden`-aware polling in `HudServer`; enable capped RAM-only cache (`65536 KiB`, `disk.enable = false`, `check_doc_frequency = 1`), proxy concurrency (`96` per proxy), `dom.ipc.processCount = 4`, discardable images, and `accessibility.force_disabled = 1`. Repeat-visit asset fetches dropped `8 -> 0` and single-tab RAM dropped `642.8 -> 634.9 MB` while holding `13/13 PASS` on the stealth audit.

## [0.4.0] - 2027-01-01

### Highlights

- **Offline Stealth Audit Harness:** Adds a local dark diagnostic page that checks WebRTC, timezone and language parity between main thread and workers, stripped APIs, and fingerprint baseline without contacting external sites.
- **Automated QA MCP Server:** Adds a zero-dependency local QA toolset to audit the binary, SOCKS5 anti-leak rules, headless browser stealth posture, and zero-trace cleanup.
- **Deep Anti-Detect Hardening:** Seals the Windows real-timezone leak, aligns language and Intl settings across tabs, workers, and HTTP headers, hides non-base OS fonts, scrubs hardware GPU info, and enables full network/cookie partitioning.

### Technical Changes

- **Offline stealth harness (`tools/stealth-harness/`):** Add token-locked `ThreadingHTTPServer` (`server.py`, `127.0.0.1:0`, `Host`/`Origin`/constant-time token checks, `worker-src blob:` CSP) and self-contained `index.html` auditing WebRTC, Main vs Worker TZ/locale parity, Gecko traits, surface reduction, Canvas/WebGL/Audio/ClientRects baseline, and storage.
- **QA audit engine & MCP server (`tools/shade-qa-mcp/`):** Add `std`-only `audit.py` (`extract_user_js_from_prefs_rs`, `inspect_binary`, `audit_socks5_gateway`, `run_stealth_audit`, `verify_zero_trace`, `run_full_audit`), stdio JSON-RPC 2.0 `server.py`, `README.md`, and offline `unittest` suite wired into `.github/workflows/build.yml`.
- **Deep anti-detect hardening (`crates/shade-ephemeral/src/{prefs,lib}.rs`, `tools/stealth-harness/`):** Make `privacy.fingerprintingProtection.overrides` OS-aware (drop `-JSDateTimeUTC` on Windows to stop leaking OS timezone), enforce uniform `en-US` locale/`Intl` with `privacy.spoof_english = 2`, enable strict font visibility (`1`), disable `webgl.enable-debug-renderer-info` and `dom.network.enabled`, enable Total Cookie Protection (`cookieBehavior = 5`) and network partitioning, and expand `stealth-harness` with `worker_full_parity`, `header_js_parity`, `webgl_spoof`, and `font_visibility` (`13/13 PASS` live on Firefox 153 ESR).

## [0.3.0] - 2027-01-01

### Highlights

- **Live Ghost HUD:** Opens a dark session dashboard that updates Kill-Switch status and blocked request counts in real time even while traffic is frozen.
- **One-Click Burn & New Session:** Wipes the current identity and profile, then launches a fresh Ghost session directly from the browser start page or Kill-Switch screen.
- **Dedicated Kill-Switch Page:** Displays a clean dark freeze screen with the active reason and automatic return once your VPN recovers.
- **Quieter Idle Sessions:** Silences Firefox telemetry, region lookups, OpenH264 downloads, and update pings to cut idle background requests.

### Technical Changes

- **Token-locked localhost HUD (`crates/shade-hud/`):** Add `std`-only `HudServer` bound to `127.0.0.1:0` with 128-bit RAM token, constant-time `ct_eq`, strict `Host`/`Origin` anti-CSRF checks, CSP headers, `GET /`, `GET /killswitch`, `GET /api/status`, `POST /api/burn`, and `POST /api/close`.
- **Scoped proxy bypass & relaunch loop (`crates/shade-ephemeral/src/{prefs,lib}.rs`, `crates/shade-cli/`):** Add `render_user_js_with_hud` setting `network.proxy.no_proxies_on` strictly to `127.0.0.1:<hud_port>`, and wrap `run_launch` in `'session: loop` handling `HudAction::BurnAndRelaunch` and `HudAction::ShutdownSession`.
- **Windows Zero-Trace burn reliability (`crates/shade-engine/src/lib.rs`, `crates/shade-ephemeral/src/lib.rs`, `crates/shade-cli/src/main.rs`):** Wait for Win32 Job Object `active_processes == 0` in `RunningEngine::terminate`, retry `EphemeralProfile::burn` with readonly-flag clearing and backoff before marking burned, and surface partial-wipe warnings instead of discarding `burn()` errors.
- **Radio-silence Gecko profile (`crates/shade-ephemeral/src/prefs.rs`):** Disable `datareporting.usage.uploadEnabled`, `browser.region.network.url`, `media.gmp-manager.url`, `extensions.systemAddon.update.enabled`, Safe Browsing provider URLs, Nimbus/telemetry pings, and `security.OCSP.enabled`; set `services.settings.server` to `data:,`. Empirically eliminates `incoming.telemetry.mozilla.org` and `location.services.mozilla.com` on idle Firefox 153 ESR.
- **Gateway noise sinkhole & calm freeze logs (`crates/shade-net/src/{policy,socks5,watchdog}.rs`, `crates/shade-cli/src/main.rs`):** Sinkhole hardcoded Firefox Remote Settings/telemetry hosts in `DestinationPolicy::is_browser_noise_host` in all states without incrementing `blocked_count`, prevent Windows route/proxy watchers from overwriting an already-frozen Kill-Switch reason, and throttle frozen `gateway:` console warnings to once per 10s.

## [0.2.0] - 2026-12-30

### Highlights

- **Ghost Browser Launch (`shade launch`):** Launches Camoufox or Firefox inside a fresh zero-trace profile matched automatically to your VPN IP, timezone, language, and location.
- **Zero-Trace Profile Burn:** Stores session state in RAM (`/dev/shm` on Linux when available) or temp space, wipes sensitive files on exit, and cleans up leftover sessions on startup.
- **Minimal Dark Ghost UI & Native FPP:** Hides the Firefox Welcome/Terms modal, strips AI/ML, cloud pings, DRM, and unused hardware APIs at runtime without modifying `core/`, applies a minimal dark `S·H·A·D·E · GHOST` chrome, and enables Gecko C++ Fingerprinting Protection while keeping your IP-matched timezone.
- **Strict SemVer 2.0.0 Versioning:** Validates versions, release channels (`-test`, `-rc`), `+SHA` build metadata, and blocks pre-release pushes onto already-released official tags.
- **Soft-Freeze Kill-Switch & Recovery Modes:** Freezes traffic without closing your browser tabs when the VPN drops, then auto-resumes when the same IP returns (`StrictIp`) or any non-blocked country connects (`--block-countries IR`). Use `--kill-on-trip` for immediate browser termination.
- **Event-Driven Hybrid Watchdog:** Reacts instantly to Windows System Proxy changes and gateway upstream errors with calm 30s multi-endpoint background checks (no 5s ping spam).
- **Anti-Leak Browser Defaults:** Locks browser traffic to the local SOCKS5 gateway while disabling WebRTC (or proxy-only), HTTP/3, IPv6, OS location, telemetry, and disk cache.

### Technical Changes

- **Identity synthesizer (`crates/shade-identity/`):** Add `std`-only `Persona` generator (`OsFamily`, `WebRtcMode::{Off, ProxyOnly}`, `ScreenGeometry`, `generate_session_seed`, `synthesize_persona`) with ±0.008° city-radius jitter, Gecko-native traits only (no `deviceMemory`), and chunked `CAMOU_CONFIG_*` serialization (`1800` chars Windows / `16000` Unix).
- **Ephemeral profile manager (`crates/shade-ephemeral/`):** Add `prefs::render_user_js` (SOCKS5 remote DNS, `allow_hijacking_localhost = true`, HTTP/3 off, IPv6 off, TRR mode 5, WebRTC off/proxy-only, OS geo/BSSID off, hardware FP APIs off, zero-trace storage, locale prefs, `toolkit.legacyUserProfileCustomizations.stylesheets = true`), `ephemeral_root()` (`/dev/shm` on Linux), `cleanup_stale_sessions()`, and `EphemeralProfile::{create, burn}` with zero-overwrite and `Drop` cleanup.
- **Engine launcher (`crates/shade-engine/`):** Add `discover_engine` (`--engine` -> `SHADE_ENGINE_PATH` -> `<exe_dir>/engine/` -> Camoufox cache -> system Firefox) and `RunningEngine::{spawn, try_exited, terminate}` injecting `TZ`, `MOZ_CRASHREPORTER_DISABLE=1`, `SHADE_SESSION_ID`, and `CAMOU_CONFIG_*` chunks with reap-on-`Drop`.
- **CLI integration (`crates/shade-cli/`):** Add `cleanup_stale_sessions()` on startup, `shade launch [--url] [--proxy] [--direct-tunnel] [--engine] [--webrtc off|proxy] [--allow-ipv6-leak]`, live `Browser Engine` posture indicator, and interactive menu `[1] Launch Ghost Browser`.
- **Engine discovery & URL normalization (`crates/shade-engine/src/lib.rs`):** Add `EngineKind::ShadeEngine` (highest priority) alongside `Camoufox`/`Firefox`, adjacent/nested/parent/`PATH` and portable `core/firefox.exe` / `firefox/firefox*` discovery, `SHADE_CONFIG_PATH` injection, Windows `-wait-for-browser` + Win32 Job Object process-tree tracking/termination, and bare-domain URL normalization (`google.com` -> `https://google.com`).
- **Ghost UI & runtime engine stripping (`crates/shade-ephemeral/src/{startpage,prefs,chrome,lib}.rs`, `crates/shade-engine/src/lib.rs`, `crates/shade-cli/src/main.rs`):** Add offline `shade-start.html` session dashboard (HTML-escaped, percent-encoded `file:///`, zero-wiped on `burn()`), remove the interactive `Start URL:` prompt (CLI `--url` kept), strip `about:preferences` categories/sections (`#category-sync`, `#connectionGroup`, telemetry, updates, passwords, history), hide remaining toolbar/menu bloat, and enable Gecko C++ FPP (`+AllTargets,-JSDateTimeUTC,-CSSPrefersColorScheme`).
- **Strict SemVer 2.0.0 (`crates/shade-core/src/{semver,lib}.rs`, `scripts/version.py`, `.github/workflows/build.yml`):** Add `std`-only `SemVer` parser/comparator (§11 precedence), `format_version_channel` with `+sha` build metadata, CI channel resolution (`main` stable, `stage/*` `-rc`, feature/fix `-test`), and official-tag guard.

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
