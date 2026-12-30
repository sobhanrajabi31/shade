<div align="center">

# S·H·A·D·E `v0.1.0`

**Stealth Hardened Anti-Detect Engine**

Zero-trace, fail-closed, IP-matched privacy browser built with Rust and stripped Gecko.

**English** · [فارسی](README.fa.md)

![Rust](https://img.shields.io/badge/Rust-2021-orange?style=flat-square)
![Gecko](https://img.shields.io/badge/Engine-Gecko%20%2F%20Firefox%20ESR-2563EB?style=flat-square)
![Zero-Trace](https://img.shields.io/badge/Mode-Zero--Trace-10B981?style=flat-square)
![License](https://img.shields.io/badge/License-MPL--2.0-475569?style=flat-square)

</div>

## Overview

Browsers leak hardware, locale, timezone, DNS, and WebRTC signals that link sessions even behind a VPN. S·H·A·D·E forces all traffic through a fail-closed Rust gateway proxy, aligns identity to the active egress IP using offline GeoIP, and isolates each session in a disposable profile that leaves no disk trace on exit.

## Key Features

- **Fail-closed local SOCKS5 gateway:** Blocks traffic while `Armed` or `Tripped`, rejects `BIND`/`UDP ASSOCIATE` (`0x07`), and severs live TCP sockets immediately on VPN drop or IP drift.
- **Encrypted tunnel DNS (zero OS DNS, zero ECS):** Built-in RFC 8484 DoH resolver using IP-literal endpoints (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`) with `ARCOUNT = 0` and RAM-only TTL cache (`30–300s`).
- **Anti-leak destination policy:** Blocks loopback, RFC1918, CGNAT, link-local, multicast, IPv6 dual-stack, and DNS-rebinding addresses (`REP=0x02`).
- **Offline GeoIP with auto-sync:** Pure-Rust MMDB v2 reader (`shade-geo`) with SHA-256-verified download/update beside the executable and live TrueColor progress bar.
- **Interactive tactical console (`v0.1.1-test`):** 3D TrueColor banner, dedicated full-screen views, automatic terminal launch on Linux desktop double-click, and aligned status output.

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
| Offline GeoIP DB | `shade-geoip.mmdb.gz` + `.sha256` | Auto-downloaded beside the binary on first launch |

CLI commands:

```bash
shade status
shade probe [--proxy <url>] [--geoip <path.mmdb>]
shade geoip-sync [--proxy <url>] [--force]
shade gateway [--port <u16>] [--proxy <url>] [--geoip <path.mmdb>] [--interval <secs>] [--doh-url <https://...>] [--system-dns] [--allow-ipv6-leak]
```

## Releases & Versioning

`Cargo.toml` (`[workspace.package].version`) is the single source of truth ([Semantic Versioning](https://semver.org/)).

- `main` / `master` pushes publish official `v<version>` releases (deleting matching `v<version>-*` pre-releases first).
- `feat/**`, `fix/**`, `hotfix/**`, and `stage/**` pushes publish `v<version>-test` pre-releases.
- `scripts/render_release_notes.py` renders `## 🚀 Highlights`, the platform Download table, `Rollback-Lock` metadata, and annotated git tags from [CHANGELOG.md](CHANGELOG.md).
- `.github/workflows/build.yml` publishes Windows x64, Linux x64, macOS ARM64/Intel, Source archive, `shade-geoip.mmdb.gz` + `.sha256`, and `SHA256SUMS.txt`.

## Build from Source

Official builds run on GitHub Actions. Optional local build:

```bash
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

## Limitations

- Current releases (`v0.1.x`) ship the Rust network core and interactive console only; the Gecko/Camoufox browser window launches in Phase 2 (`v0.2.0`).
- macOS bundles are ad-hoc signed and not notarized.
- A client browser cannot change the ASN/datacenter reputation of an upstream VPN server IP.

## License

[MPL-2.0](LICENSE)
