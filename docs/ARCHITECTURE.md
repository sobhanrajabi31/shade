# S·H·A·D·E Architecture

**S**tealth **H**ardened **A**nti-**D**etect **E**ngine — two-layer, zero-trace privacy browser with IP-matched identity and fail-closed networking.

## Core Invariant

No packet leaves the browser engine until `shade-core` verifies egress IP, resolves offline GeoIP, synthesizes a consistent persona, and opens the local gateway proxy. On tunnel drop or IP drift, the Kill-Switch trips fail-closed and drops active sockets.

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
|  | VPN/TUN Watchdog  |   | Offline MMDB     |   | Persona Generator  |  |
|  +---------+---------+   +------------------+   +---------+----------+  |
|            | Egress / Kill                                | JSON Config |
|            v                                              |             |
|  +-------------------------------+  +---------------------v----------+  |
|  | Local Gateway Proxy           |  | shade-ephemeral                |  |
|  | 127.0.0.1:<rand_port>         |  | RAM/Temp Profile + Shredder    |  |
|  | Fail-Closed + Remote DNS      |  | Locked policies.json / prefs   |  |
|  +---------------+---------------+  +---------------------+----------+  |
|                  |                                        |             |
|                  | Mandatory Proxy  +------------------+  | Launch/Env  |
|                  |                  | Local HUD WS API |  |             |
|                  |                  | 127.0.0.1+Token  |  |             |
+------------------+------------------+---------+--------+--+-------------+
                   |                            |           |
                   v                            v           v
+-------------------------------------------------------------------------+
|        LAYER 2: HARDENED GECKO ENGINE                                   |
|        Phase 2: Camoufox backend  |  Phase 6: Custom Firefox ESR        |
|                                                                         |
|  - C++-level fingerprint spoofing (no JS prototype overrides)           |
|  - Ghost UI skin (userChrome + minimal HUD pill, zero bloat)            |
|  - HTTP/3 disabled, WebRTC proxy-only/blocked, private mode enforced    |
+-------------------------------------------------------------------------+
```

## Subsystems

### `shade-net` (Local Gateway Proxy & Kill-Switch)
- Binds `127.0.0.1:<random_port>` (SOCKS5/HTTP); avoids OS firewall edits and admin/root elevation.
- **Fail-Closed:** drops all traffic while `KillSwitchState` is `Armed` or `Tripped`.
- **Two egress modes:**
  - `SystemVpnTunnel` (default): watches OS route/interface changes and egress IP drift against the initial baseline IP.
  - `UpstreamProxy(url)`: chains local gateway to an explicit `socks5://` or `http://` proxy.
- **Single-Tunnel Parity (No Second Browser VPN Needed):**
  - Built-in RFC 8484 DoH resolver (`crates/shade-net/src/dns.rs`) using IP-literal endpoints (`https://1.1.1.1/dns-query`, `8.8.8.8`, `9.9.9.9`) with `ARCOUNT = 0` (zero EDNS Client Subnet / ECS) and RAM-only TTL cache (`30–300s`). Even DNS bootstrapping never touches the OS resolver.
  - Engine-side leak locks (Phase 2+): HTTP/3 (QUIC) disabled, `socks_remote_dns = true`, WebRTC disabled or proxy-only, OS Location / Wi-Fi BSSID disabled (`geo.provider.ms-windows-location = false`), prefetch/telemetry/captive-portal disabled.
  - Planned ASN/Hosting reputation awareness in `shade-geo` to flag datacenter/VPN ASNs that strict services reject regardless of client hardening.

### `shade-geo` (Offline GeoIP)
- Reads local MMDB (`DB-IP City Lite` bundled/updated in CI without API keys; drop-in MaxMind GeoLite2 support).
- Maps egress IP to `country_code`, `city`, `timezone` (IANA), `latitude`/`longitude`, and `locale` / `Accept-Language`.

### `shade-identity` (Consistent Persona Engine)
- Keeps `Intl` / `Date` timezone, `navigator.languages`, `Accept-Language`, and jittered Geolocation aligned with the egress IP.
- Selects realistic Gecko-native hardware traits (`hardwareConcurrency`, screen geometry, OS font allowlist); omits non-Gecko APIs.
- **Engine Contract:** emits `CAMOU_CONFIG_*` JSON in Phase 2 (Camoufox) and switches to `SHADE_CONFIG` in Phase 6 (custom Firefox ESR) with minimal Rust changes.

### `shade-ephemeral` (Zero-Trace Session Manager)
- Creates a disposable profile per launch (`/dev/shm` on Linux; isolated temp directory on Windows/macOS with disk cache, history, and persistent cookies disabled).
- **Burn / New Identity:** kills engine process tree, shreds/removes profile dir, rotates proxy port, re-checks IP/GeoIP, generates a new persona, relaunches.

### `shade-ui` (Ghost UI)
- Native Gecko chrome skin (`userChrome.css`, `policies.json`, minimal start page and Kill-Switch interstitial).
- Top HUD pill powered by a token-authenticated localhost WebSocket from `shade-core`: status, country/city, timezone, masked IP, Burn action.

### `shade-qa-mcp` & `stealth-harness`
- Local Python MCP (`tools/shade-qa-mcp/`) downloads CI builds from GitHub Actions, runs the browser against `tools/stealth-harness/` (zero internet, zero CAPTCHA), captures screenshots, simulates tunnel drops, and verifies zero disk residue.

## Repository Layout

```text
shade/
├── .github/workflows/
│   ├── build.yml                 # Cross-platform Rust CI + release pipeline
│   ├── build-macos-attach.yml    # Manual macOS build & attach fallback
│   └── sync-release-notes.yml    # CHANGELOG.md -> Release Notes & README sync
├── crates/
│   ├── shade-core/               # Core types, orchestration, contracts
│   └── shade-cli/                # CLI entry point (`shade` binary)
├── docs/
│   ├── ARCHITECTURE.md
│   └── ROADMAP.md
├── CHANGELOG.md
└── README.md
```

Planned additions in later phases: `crates/shade-net/`, `crates/shade-geo/`, `crates/shade-identity/`, `crates/shade-ephemeral/`, `ui/`, `engine/`, `tools/stealth-harness/`, `tools/shade-qa-mcp/`.

## CI/CD Split

- **Fast Rust pipeline (every push, <5 min):** `build.yml` builds Windows x64, Linux x64, macOS ARM64, macOS Intel, and Source archive on GitHub Actions.
- **Engine pipeline (Phase 6, monthly):** dedicated Firefox ESR + stripped `mozconfig` + `sccache` workflow so routine Rust commits never recompile C++.
