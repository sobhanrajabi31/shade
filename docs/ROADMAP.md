# S·H·A·D·E Roadmap

Public repository (`MPL-2.0`). 100% cloud builds on GitHub Actions. Primary egress mode: `SystemVpnTunnel` (with `UpstreamProxy` fallback).

## Phase Overview

| Phase | Title | Key Work | Definition of Done |
| --- | --- | --- | --- |
| 0 | Infrastructure & CI | `.gitignore`, agent skills, `build.yml`, `build-macos-attach.yml`, `sync-release-notes.yml`, `Cargo.toml` workspace (`shade-core`, `shade-cli`), `docs/`, `CHANGELOG.md`, `README.md` | Push to `main` builds and publishes `v0.1.0` across GitHub Actions runners with green tests. |
| 1 | Networking, GeoIP & Kill-Switch | `shade-net` local gateway proxy (`127.0.0.1:<port>`), `SystemVpnTunnel` watchdog, `UpstreamProxy` chaining, fail-closed Kill-Switch, `shade-geo` offline MMDB | Automated tests prove zero packet leak on tunnel drop and accurate IP -> city/timezone/locale lookup. |
| 1.5 | Single-Tunnel Encrypted DoH | Zero-OS-DNS, zero-ECS RFC 8484 DoH resolver (`shade-net::dns`) with IP-literal endpoints, RAM-only TTL cache, and DNS-rebinding gate | Gateway resolves domains inside the tunnel without touching OS DNS or sending ECS. |
| 2 | Ghost Browser MVP (Camoufox) | `shade-identity` persona generator (`CAMOU_CONFIG_*`), `shade-ephemeral` RAM/temp profile + `Burn`, OS Location/Wi-Fi BSSID lock, optional ASN/Hosting warning, Camoufox backend | Single `shade` command opens a browser matched to current VPN IP; closing/burning leaves zero disk trace. |
| 3 | `shade-qa-mcp` & Audit Harness | Local `tools/stealth-harness/` server + Python `tools/shade-qa-mcp/` (`fetch_ci_build`, `launch_and_screenshot`, `run_stealth_audit`, `simulate_vpn_drop`, `verify_zero_trace`) | Agent downloads CI build, inspects screenshots, runs leak/FP audits, and reports disk residue automatically. |
| 4 | Minimal Ghost UI | `ui/` (`userChrome.css`, `policies.json`), stripped chrome, `S·H·A·D·E` start page, live HUD pill (token WS), Kill-Switch interstitial, `Burn` shortcut | UI verified across screenshots via `shade-qa-mcp` with zero Firefox bloat. |
| 5 | Deep Hardening | Worker/ServiceWorker parity, `ClientRects`, WebGL/Audio session consistency, font allowlist, TLS/HTTP2 checks | 100% pass rate on `stealth-harness` matrix with no main-thread vs worker mismatch. |
| 6 | Custom Firefox ESR Engine | Stripped `mozconfig`, C++ patch queue, monthly `engine-build.yml` with `sccache`, `SHADE_CONFIG` contract | Custom S·H·A·D·E engine builds on GitHub Actions and replaces Camoufox behind the same Rust interface. |

## Phase 0 Checklist
- [x] Ignore local reference folder and build outputs in `.gitignore`
- [x] Port `concise-release-docs` and `frontend-design` skills
- [x] Add `build.yml`, `build-macos-attach.yml`, `sync-release-notes.yml`
- [x] Add `docs/ARCHITECTURE.md` and `docs/ROADMAP.md`
- [x] Scaffold `shade-core` and `shade-cli` (`std`-only, versioned `0.1.0`)
- [x] Create `CHANGELOG.md` and update `README.md`
- [ ] Push `main` and confirm first green GitHub Actions release (`v0.1.0`)

## Phase 1 Checklist
- [x] Add `accept_language` to `GeoProfile` in `shade-core`
- [x] Implement zero-dependency MMDB v2 reader and `tz_locale` resolver in `shade-geo`
- [x] Implement `DestinationPolicy`, `KillSwitch`, `socks5` gateway, `upstream` chaining, `HttpsEgressProbe`, and `VpnWatchdog` in `shade-net`
- [x] Add `probe` and `gateway` commands to `shade-cli`
## Phase 1.5 Checklist
- [x] Implement RFC 8484 DoH resolver (`crates/shade-net/src/dns.rs`) with IP-literal endpoints, `ARCOUNT = 0` (no ECS), and RAM TTL cache
- [x] Wire `DnsResolver` into `DestinationPolicy::validate_resolved_ipv4`, `connect_target`, `GatewayConfig`, and `shade gateway` (`--doh-url`, `--system-dns`)
- [x] Add offline unit & DNS-rebinding integration tests
- [x] Document single-tunnel parity architecture in `docs/ARCHITECTURE.md`
- [ ] Push and verify `cargo test --workspace` green on GitHub Actions
