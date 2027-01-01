<div align="center">

# S·H·A·D·E `v0.4.1`

**Stealth Hardened Anti-Detect Engine**

Zero-trace, fail-closed, IP-matched privacy browser built with Rust and runtime-hardened Gecko.

**English** · [فارسی](README.fa.md)

![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square)
![Gecko](https://img.shields.io/badge/Engine-Firefox%20ESR%20%2F%20Gecko-2563EB?style=flat-square)
![Zero-Trace](https://img.shields.io/badge/Mode-Zero--Trace-10B981?style=flat-square)
![License](https://img.shields.io/badge/License-MPL--2.0-475569?style=flat-square)

</div>

## Overview

Browsers leak hardware, locale, timezone, DNS, and WebRTC signals that link sessions even behind a VPN. S·H·A·D·E forces all traffic through a fail-closed Rust gateway proxy, aligns identity to the active egress IP using RAM-only online GeoIP, and isolates each session in a disposable profile that leaves no disk trace on exit.

## Key Features

- **Fail-closed SOCKS5 gateway & Soft-Freeze Kill-Switch:** Blocks traffic while `Armed` or `Tripped`, rejects `BIND`/`UDP ASSOCIATE` (`0x07`), replies `REP=0x02` while frozen, and recovers automatically under `StrictIp` or `--block-countries` policy (optional `--kill-on-trip`).
- **Event-driven VPN & proxy monitoring:** Detects OS System Proxy or TUN mode automatically, reacts instantly to Windows `NotifyRouteChange` / `RegNotifyChangeKeyValue` events and gateway errors, and runs calm 30s multi-endpoint checks.
- **Encrypted tunnel DNS (zero OS DNS, zero ECS):** Built-in RFC 8484 DoH resolver using IP-literal endpoints (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`) with `ARCOUNT = 0` and RAM-only TTL cache (`30–300s`).
- **Smart IPv6 & anti-leak policy:** Distinguishes tunneled dual-stack IPv6 from real country-mismatch leaks, while blocking loopback, RFC1918, CGNAT, link-local, multicast, IPv6 inside the gateway, and DNS rebinding (`REP=0x02`).
- **Online RAM-only GeoIP & ASN lookup:** Queries `api.ip.sb` (with `ipwho.is` fallback) in memory for country, city, timezone, locale, and ASN/organization — zero `.mmdb` files written to disk.
- **Zero-trace Ghost Browser (`shade launch`):** Launches portable Firefox ESR inside a wiped ephemeral profile with dark minimal Ghost UI, Gecko C++ Fingerprinting Protection (`FPP`), and runtime stripping of unnecessary Mozilla/cloud features.
- **Live Ghost HUD & one-click Burn:** Token-authenticated localhost dashboard showing real-time Kill-Switch status and blocked request count, with one-click `Burn & New Session` relaunch and silent Mozilla background noise sinkhole.
- **Deep anti-detect hardening & offline QA suite:** Seals the Windows real-timezone leak via native C++ FPP, aligns HTTP/JS/Worker/Intl locale parity, restricts non-base OS fonts, scrubs WebGL debug GPU info, enables Total Cookie Protection & network partitioning, and ships `tools/stealth-harness/` + `tools/shade-qa-mcp/`.

## Architecture & Roadmap

- System design and subsystem specs: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Phase 0–6 delivery plan and checklists: [docs/ROADMAP.md](docs/ROADMAP.md)

## Installation & Quick Start

Download the latest archive for your platform from [Releases](https://github.com/sobhanrajabi31/shade/releases). No installer is required.

| Platform | Artifact | Launch |
| --- | --- | --- |
| Windows x64 | `SHADE-Windows-x64.zip` | Extract and double-click `shade.exe` |
| Linux x64 | `SHADE-Linux-x64.tar.gz` | Extract, `chmod +x shade`, double-click or run `./shade` |
| macOS ARM64 | `SHADE-macOS-ARM64.zip` | Extract `SHADE.app` (ad-hoc signed, not notarized) |
| macOS Intel | `SHADE-macOS-Intel.zip` | Extract `SHADE.app` (ad-hoc signed, not notarized) |

For Ghost Browser mode (`shade launch`), extract official portable Firefox ESR into `engine/` (e.g., `engine/core/firefox.exe`) next to `shade`, or install Firefox normally. S·H·A·D·E never modifies the `core/` folder on disk.

CLI commands:

```bash
shade launch [--url <url>] [--block-countries <CSV>] [--kill-on-trip] [--webrtc off|proxy] [--proxy <url>] [--direct-tunnel] [--engine <path>]
shade status
shade probe [--proxy <url>] [--direct-tunnel]
shade lookup <ip> [--proxy <url>] [--direct-tunnel]
shade gateway [--port <u16>] [--proxy <url>] [--direct-tunnel] [--interval <secs>] [--block-countries <CSV>] [--doh-url <https://...>] [--system-dns] [--allow-ipv6-leak]
```

## Releases & Versioning

`Cargo.toml` (`[workspace.package].version`) is the single source of truth using strict **SemVer 2.0.0** (`MAJOR.MINOR.PATCH[-channel][+sha]`).

- `main` / `master` pushes publish official `vMAJOR.MINOR.PATCH` releases (deleting matching pre-releases first).
- `stage/**` pushes publish release candidates (`vMAJOR.MINOR.PATCH-rc`).
- `feat/**`, `fix/**`, and `hotfix/**` pushes publish test pre-releases (`vMAJOR.MINOR.PATCH-test`).
- `scripts/version.py` validates strict SemVer 2.0.0 syntax, checks `CHANGELOG.md`, embeds `+SHA` build metadata in the binary, and blocks pre-release pushes if the official `vMAJOR.MINOR.PATCH` tag already exists.
- `scripts/render_release_notes.py` renders `## 🚀 Highlights`, the platform Download table, `Rollback-Lock` metadata, and annotated git tags from [CHANGELOG.md](CHANGELOG.md).
- `.github/workflows/build.yml` publishes Windows x64, Linux x64, macOS ARM64/Intel, Source archive, and `SHA256SUMS.txt`.

## Build from Source

Official builds run on GitHub Actions. Optional local build:

```bash
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

## Limitations

- `v0.4.1` runs the Ghost Browser on top of unmodified portable Firefox ESR / Gecko (`user.js` + `userChrome.css` + native C++ FPP + live Ghost HUD); custom C++ engine patches remain planned for Phase 6.
- macOS bundles are ad-hoc signed and not notarized.
- A client browser cannot change the ASN/datacenter reputation of an upstream VPN server IP.

## License

[MPL-2.0](LICENSE)
