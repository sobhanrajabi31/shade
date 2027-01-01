# S·H·A·D·E Architecture

**S**tealth **H**ardened **A**nti-**D**etect **E**ngine — two-layer, zero-trace privacy browser with IP-matched identity and fail-closed networking.

## Core Invariant

No packet leaves the engine until `shade-core` verifies egress IP, resolves RAM-only online GeoIP, synthesizes a consistent persona, and opens the local gateway proxy. On tunnel drop or IP drift, the Kill-Switch freezes traffic fail-closed (RFC 1928 `REP=0x02`) and severs active sockets.

## System Diagram

```text
+-------------------------------------------------------------------------+
|                       USER / SHADE CLI & LAUNCHER                       |
+------------------------------------+------------------------------------+
                                     | Start Session / Burn Identity
                                     v
+-------------------------------------------------------------------------+
|                     LAYER 1: SHADE CORE (Rust)                          |
|                                                                         |
|  +-------------------+   +------------------+   +--------------------+  |
|  | shade-net         |-->| shade-geo        |-->| shade-identity     |  |
|  | VPN/TUN Watchdog  |   | Online RAM-Only  |   | Persona Generator  |  |
|  +---------+---------+   +------------------+   +---------+----------+  |
|            | Egress / Kill                                | JSON Config |
|            v                                              |             |
|  +-------------------------------+  +---------------------v----------+  |
|  | Local Gateway Proxy           |  | shade-ephemeral                |  |
|  | 127.0.0.1:<rand_port>         |  | RAM/Temp Profile + Shredder    |  |
|  | Fail-Closed + DoH (zero ECS)  |  | Locked policies.json / prefs   |  |
|  +---------------+---------------+  +---------------------+----------+  |
|                  |                                        |             |
|                  | Mandatory Proxy  +------------------+  | Launch/Env  |
|                  |                  | Local HUD WS API |  |             |
|                  |                  | 127.0.0.1+Token  |  |             |
+------------------+------------------+---------+--------+--+-------------+
                   |                            |           |
                   v                            v           v
+-------------------------------------------------------------------------+
|        LAYER 2: PORTABLE FIREFOX ESR / GECKO                            |
|        Runtime-hardened profile + dark Ghost UI + native C++ FPP        |
|                                                                         |
|  - C++-level fingerprint spoofing (no JS prototype overrides)           |
|  - Ghost UI skin (userChrome + minimal HUD pill)                        |
|  - HTTP/3 disabled, WebRTC proxy-only/blocked, private mode enforced    |
+-------------------------------------------------------------------------+
```

## Subsystems

### `shade-net` (Local Gateway Proxy, DoH & Kill-Switch)
- Binds `127.0.0.1:<port>` (SOCKS5 `CONNECT` only; `BIND`/`UDP ASSOCIATE` rejected with `0x07`, optional RFC 1929 auth).
- **Fail-Closed & Soft-Freeze:** drops traffic while `KillSwitchState` is `Armed` or `Tripped`, replies RFC 1928 `REP=0x02` while frozen, tracks blocked request count, and recovers automatically under `StrictIp` or `Blocklist` policy.
- **Event-driven watchdog (`watchdog.rs`):** reacts immediately to Windows `NotifyRouteChange` (TUN) and `RegNotifyChangeKeyValue` (System Proxy) plus passive gateway upstream errors, backed by calm 30s multi-endpoint IPv4 probes (`api.ip.sb`, `api4.ipify.org`, `ipv4.icanhazip.com`, `ifconfig.me`).
- **Two egress modes:** `SystemVpnTunnel` (default) and `UpstreamProxy(url)` (`socks5://`, `socks5h://`, `http://`).
- **Zero-OS-DNS, Zero-ECS DoH (`crates/shade-net/src/dns.rs`):** RFC 8484 resolver with IP-literal defaults (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`), `ARCOUNT = 0`, RAM-only TTL cache (`30–300s`), and `validate_resolved_ipv4` anti-DNS-rebinding gate (`REP=0x02`).
- **Anti-leak policy (`policy.rs`):** blocks loopback, RFC1918, CGNAT, link-local, multicast, IPv6 dual-stack (by default), and internal hostnames.

### `shade-identity` (Persona Synthesizer)
- Deterministic, Gecko-native persona synthesis (`OsFamily`, `WebRtcMode`, `ScreenGeometry`, ±0.008° city-radius jitter, no Chromium-only `deviceMemory`).
- Serializes chunked `CAMOU_CONFIG_*` env vars (`1800` chars Windows / `16000` Unix) for Camoufox.

### `shade-ephemeral` (Zero-Trace Profile Manager)
- Generates hardened `user.js` locking all egress to the local SOCKS5 gateway (`127.0.0.1:<port>`, `socks_remote_dns = true`), disabling HTTP/3, IPv6, TRR, WebRTC (or proxy-only), OS geo, telemetry, and disk cache.
- Uses `/dev/shm` on Linux when writable (else temp dir), zero-overwrites sensitive files on `burn()` / `Drop`, and cleans stale `shade-session-*` dirs on startup.

### `shade-engine` (Engine Discovery & Supervisor)
- Discovers `S·H·A·D·E Engine` (preferred), Camoufox (optional fallback), or portable/system Firefox (`core/firefox.exe`, `firefox/firefox*`) via `--engine` -> `SHADE_ENGINE_PATH` -> `<exe_dir>/engine/` -> `<exe_dir>/../engine/` -> `PATH` -> system Firefox.
- Spawns isolated `-no-remote -profile <dir>` process (`-wait-for-browser` + Win32 Job Object tree tracking on Windows) with `TZ`, `MOZ_CRASHREPORTER_DISABLE=1`, `SHADE_SESSION_ID`, `SHADE_CONFIG_PATH` (`shade.config.json`), and optional `CAMOU_CONFIG_*`; terminates the entire tree on `--kill-on-trip`.

### `shade-geo` (RAM-Only Online GeoIP & ASN)
- Queries `https://api.ip.sb/geoip/<ip>` with `https://ipwho.is/<ip>` fallback over HTTPS (`redirects(0)`, `16 KiB` cap, strict host allowlist, `std`-only JSON parser in `json.rs`).
- Maps egress IP to `country_code`, `city`, `timezone`, `locale`, `accept_language`, `latitude`/`longitude`, `asn`, and `organization` purely in RAM (zero `.mmdb` disk trace).

### `shade-cli` (Interactive Console & CLI)
- Win32 UTF-8 + VT100 TrueColor init (`SetConsoleOutputCP(65001)`, `ENABLE_VIRTUAL_TERMINAL_PROCESSING`), 3D banner, dedicated sub-screens (`ui::enter_screen`), live progress bar, aligned `SLATE` labels (`ui::print_fail`), and Linux GUI double-click terminal auto-launch (`SHADE_IN_TERMINAL=1`).

### `shade-qa-mcp` & `stealth-harness` (`tools/`)
- Zero-dependency Python 3 offline stealth audit server (`tools/stealth-harness/`) measuring WebRTC, Main vs Worker timezone/locale parity, Gecko traits, API surface reduction, and Canvas/WebGL/Audio/ClientRects baselines.
- Stdio JSON-RPC 2.0 MCP server (`tools/shade-qa-mcp/server.py`) and CLI engine (`audit.py`) exposing `inspect_binary`, `audit_socks5_gateway`, `run_stealth_audit`, `verify_zero_trace`, `extract_user_js`, and `run_full_audit`.

### Planned Subsystems (Phase 5–6)
- Deep anti-detect hardening (Worker/ServiceWorker parity, `ClientRects`, WebGL/Audio consistency, font allowlist).
- Custom Firefox ESR Engine build pipeline (Phase 6).

## Repository Layout

```text
shade/
├── .agents/skills/               # concise-release-docs, frontend-design
├── .github/
│   ├── ISSUE_TEMPLATE/           # bug_report.yml, feature_request.yml, config.yml
│   └── workflows/
│       ├── build.yml             # Cross-platform build, GeoIP asset, release pipeline
│       ├── build-macos-attach.yml # Manual macOS build & attach fallback
│       ├── pages.yml             # GitHub Pages build & deploy
│       └── sync-release-notes.yml # CHANGELOG.md -> Release Notes & README sync
├── crates/
│   ├── shade-core/               # Core types, SemVer 2.0.0 parser & formatting
│   ├── shade-geo/                # RAM-only online GeoIP (api.ip.sb / ipwho.is)
│   ├── shade-net/                # SOCKS5 gateway, DoH, policy, watchdog, Kill-Switch
│   ├── shade-identity/           # IP-matched persona synthesizer & config JSON
│   ├── shade-ephemeral/          # Disposable profile, user.js, dark Ghost UI CSS
│   ├── shade-engine/             # Engine discovery & Win32 Job Object supervisor
│   ├── shade-hud/                # Token-locked localhost live HUD & Burn control
│   └── shade-cli/                # Interactive console & CLI (`shade` binary)
├── docs/
│   ├── ARCHITECTURE.md
│   └── ROADMAP.md
├── tools/
│   ├── stealth-harness/          # Offline token-locked browser stealth audit
│   └── shade-qa-mcp/             # Zero-dep stdio MCP server & QA engine
├── scripts/
│   ├── build_pages.py            # Zero-dep GitHub Pages builder
│   └── render_release_notes.py   # Two-Audience Release notes & tag generator
├── site/
│   └── index.html                # Minimal GitHub Pages placeholder
├── CHANGELOG.md
├── CODE_OF_CONDUCT.md
├── CONTRIBUTING.md
├── README.md
├── README.fa.md
└── SECURITY.md
```

## CI/CD Split

- **Fast Rust pipeline (every push, <5 min):** `build.yml` builds Windows x64, Linux x64, macOS ARM64/Intel, Source archive, and `SHA256SUMS.txt`.
- **Engine pipeline (Phase 6, monthly):** dedicated Firefox ESR + stripped `mozconfig` + `sccache` workflow so routine Rust commits never recompile C++.
