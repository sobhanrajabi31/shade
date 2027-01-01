# S·H·A·D·E Roadmap

Public repository (`MPL-2.0`). 100% cloud builds on GitHub Actions. Primary egress mode: `SystemVpnTunnel` (with `UpstreamProxy` fallback).

## Phase Overview

| Phase | Title | Key Work | Definition of Done |
| --- | --- | --- | --- |
| 0 | Infrastructure & CI | `.gitignore`, agent skills, `build.yml`, `build-macos-attach.yml`, `sync-release-notes.yml`, workspace scaffold, `docs/`, `CHANGELOG.md`, `README.md` | `v0.1.0` published across GitHub Actions runners with green tests. |
| 1 | Networking, GeoIP & Kill-Switch | `shade-net` SOCKS5 gateway (`127.0.0.1:<port>`), `SystemVpnTunnel` watchdog, `UpstreamProxy` chaining, fail-closed Kill-Switch, `shade-geo` offline MMDB | Offline tests verify socket severance on trip and IP -> city/timezone/locale lookup. |
| 1.5 | Single-Tunnel Encrypted DoH | Zero-OS-DNS, zero-ECS RFC 8484 DoH resolver (`shade-net::dns`) with IP-literal endpoints, RAM TTL cache, anti-DNS-rebinding gate | Gateway resolves domains inside the tunnel without touching OS DNS or sending ECS. |
| 1.6 | Interactive Console & Online GeoIP | TrueColor 3D console, dedicated sub-screens, Linux desktop double-click launch, RAM-only `api.ip.sb` + `ipwho.is` GeoIP/ASN, Two-Audience release docs | Clean official `v0.1.0` published on `main` with stale pre-releases removed. |
| 1.7 | Smart IPv6 & Auto System Proxy (`v0.1.1`) | Region-aware `Ipv6Status` (`None` / `Tunneled` / `Leaked`) and automatic OS System Proxy / TUN detection | Dual-stack VPNs open cleanly without false leak alerts; zero manual proxy flags. |
| 2 | Ghost Browser MVP (`v0.2.0-test`) | `shade-identity`, `shade-ephemeral` (`user.js` + dark Ghost UI + C++ FPP + runtime stripping), `shade-engine` (Win32 Job Object), Soft-Freeze hybrid watchdog (`StrictIp` / `Blocklist`) | Single `shade launch` opens a dark zero-trace Firefox ESR session matched to VPN IP with instant TUN freeze. |
| 3 | `shade-qa-mcp` & Audit Harness | Local `tools/stealth-harness/` + Python `tools/shade-qa-mcp/` (`fetch_ci_build`, `launch_and_screenshot`, `run_stealth_audit`, `simulate_vpn_drop`, `verify_zero_trace`) | Automated audit captures screenshots, runs leak/FP checks, and verifies zero disk residue. |
| 4 | Minimal Ghost UI | `ui/` (`userChrome.css`, `policies.json`), stripped chrome, `S·H·A·D·E` start page, live HUD pill (token WS), Kill-Switch interstitial, `Burn` shortcut | UI verified across screenshots via `shade-qa-mcp`. |
| 5 | Deep Hardening | Worker/ServiceWorker parity, `ClientRects`, WebGL/Audio session consistency, font allowlist, TLS/HTTP2 checks | 100% pass rate on `stealth-harness` matrix with no main-thread vs worker mismatch. |
| 6 | Custom Firefox ESR Engine | Stripped `mozconfig`, `policies.json` + AutoConfig, monthly `engine-build.yml` with `sccache`, `SHADE_CONFIG_PATH` contract, C++ patch queue | Custom engine builds on GitHub Actions (~55–75 MB) replacing 1.67 GB Camoufox. |

## Completed Checklists

### Phase 0–1.6 (Consolidated into `v0.1.0`)
- [x] Ignore local scratch/build outputs in `.gitignore`
- [x] Add `build.yml`, `build-macos-attach.yml`, `pages.yml`, `sync-release-notes.yml`
- [x] Scaffold `shade-core`, `shade-geo`, `shade-net`, `shade-cli` (`MPL-2.0`)
- [x] Implement `DestinationPolicy`, `KillSwitch`, SOCKS5 gateway, `HttpsEgressProbe`, `VpnWatchdog`, and RFC 8484 DoH (`ARCOUNT = 0`)
- [x] Replace offline MMDB with RAM-only online GeoIP (`api.ip.sb` + `ipwho.is` fallback) and ASN/Org reporting
- [x] Win32 UTF-8/VT100 TrueColor init, 3D banner, dedicated sub-screens (`ui::enter_screen`), clear/redraw on `Enter`
- [x] Linux GUI double-click terminal auto-launch (`SHADE_IN_TERMINAL=1`) and neutral aligned labels (`ui::print_fail`)
- [x] Two-Audience `concise-release-docs` skill, `scripts/render_release_notes.py`, `README.fa.md`, issue templates, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`

### Phase 2 (Ghost Browser MVP — `v0.2.0`)
- [x] `shade-identity` (`Persona`, city-radius jitter, `shade.config.json` & `CAMOU_CONFIG_*` chunking)
- [x] `shade-ephemeral` (hardened `user.js`, dark Ghost UI CSS, C++ FPP, `/dev/shm` / temp root, zero-overwrite `burn()`, stale cleanup)
- [x] `shade-engine` (portable Firefox ESR / Camoufox discovery, `-wait-for-browser` + Win32 Job Object, `TZ` + `SHADE_CONFIG_PATH`)
- [x] Hybrid event-driven watchdog (`NotifyRouteChange` + `RegNotifyChangeKeyValue`) with Soft-Freeze (`StrictIp` / `Blocklist`) and RFC 1928 `REP=0x02`
- [x] `shade launch` CLI command and interactive menu `[1] Launch Ghost Browser`

### Phase 3 (`shade-qa-mcp` & Audit Harness — `v0.4.0-test`)
- [x] `tools/stealth-harness/` offline token-locked audit page (WebRTC, Main vs Worker TZ/locale parity, Gecko traits, surface reduction, fingerprint baseline)
- [x] `tools/shade-qa-mcp/audit.py` reusable CLI/audit engine and `server.py` zero-dependency stdio MCP server
- [x] Offline `unittest` suite wired into `.github/workflows/build.yml`

### Phase 5 (Deep Anti-Detect Hardening — `v0.4.0-test`)
- [x] OS-aware FPP timezone sealing on Windows (`Atlantic/Reykjavik` UTC+0, zero OS timezone leak)
- [x] Uniform `en-US` `navigator.language` / `Intl` / `Accept-Language` parity (`privacy.spoof_english = 2`)
- [x] Strict font visibility (`1`), `webgl.enable-debug-renderer-info = false`, Total Cookie Protection (`5`), and network partitioning
- [x] Expanded offline stealth harness verified `13/13 PASS` live on Firefox 153 ESR

### Phase 4 (Live Ghost UI & Burn Control — `v0.3.0`)
- [x] `shade-hud` token-locked localhost server (`GET /`, `/killswitch`, `/api/status`, `POST /api/burn`, `POST /api/close`)
- [x] Scoped `network.proxy.no_proxies_on` bypass strictly for `127.0.0.1:<hud_port>`
- [x] One-click `Burn & New Session` auto-relaunch loop in `shade launch`
- [x] Windows Zero-Trace burn reliability (Job Object drain wait + retry loop with readonly-flag clearing)
- [x] Radio-silence Gecko profile & gateway Mozilla background noise sinkhole (no `blocked_count` pollution)
