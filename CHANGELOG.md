# Changelog

All notable changes to S·H·A·D·E follow [Semantic Versioning](https://semver.org/).

## [0.1.1] - 2026-12-25

- **Interactive TrueColor console (`crates/shade-cli/src/ui.rs`, `main.rs`):** Add Win32 UTF-8 + VT100 TrueColor initialization (`SetConsoleOutputCP(65001)`, `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, `SetConsoleTitleW`), multi-tone 3D gradient `S·H·A·D·E` block banner, security posture panel, screen-clear + full menu redraw after `Press Enter to continue...` (`\x1b[2J\x1b[3J\x1b[H`), and interactive no-arg menu (`[1]` probe, `[2]` gateway, `[3]` offline GeoIP, `[4]` CLI help, `[0]`/`Enter` exit).

## [0.1.0] - 2026-12-25

- **Tunnel-safe DoH resolver (`crates/shade-net/src/dns.rs`, `policy.rs`, `upstream.rs`, `socks5.rs`, `crates/shade-cli/src/main.rs`):** Add RFC 8484 encrypted DoH resolver using IP-literal defaults (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`), `ARCOUNT = 0` (zero ECS), RAM-only TTL cache (`30–300s`), anti-DNS-rebinding validation (`validate_resolved_ipv4`), CLI `--doh-url`/`--system-dns` flags, and offline unit/integration tests.
- **Offline GeoIP (`crates/shade-geo/`):** Add zero-dependency MMDB v2 binary reader (`24`/`28`/`32`-bit records, IPv4/IPv6 trees, pointer decoding with `MAX_DECODE_DEPTH = 32`) plus `tz_locale` mapping (60+ country locales/`Accept-Language` and multi-zone fallback timezones) and unit tests.
- **Fail-closed gateway & Kill-Switch (`crates/shade-net/`):** Add localhost SOCKS5 gateway (`127.0.0.1:<port>`, `CONNECT` only; `BIND`/`UDP ASSOCIATE` rejected with `0x07`, optional RFC 1929 auth), atomic active-socket `KillSwitch` severing live TCP pairs on `trip()`, strict `DestinationPolicy` (blocks loopback, RFC1918, CGNAT, link-local, multicast, IPv6 dual-stack, and DNS-rebinding candidates), SOCKS5/HTTP `CONNECT` upstream chaining, HTTPS egress IPv4/IPv6 leak probe (`ureq`), and `VpnWatchdog` drift monitor with offline integration tests.
- **CLI Phase 1 commands (`crates/shade-cli/src/main.rs`):** Add `probe` (`--proxy`, `--geoip`) and `gateway` (`--port`, `--proxy`, `--geoip`, `--interval`, `--allow-ipv6-leak`) commands with unit tests.
- **Core contract (`crates/shade-core/src/lib.rs`):** Add `accept_language` field to `GeoProfile`.
- **Workspace scaffold (`Cargo.toml`, `crates/shade-core/`, `crates/shade-cli/`):** Add Rust workspace (`version = "0.1.0"`, `MPL-2.0`) with core contracts (`NetworkMode`, `KillSwitchState::Armed` default, `GeoProfile`, `SessionConfig`, `format_version`), `build.rs` git SHA/pre-release injection (`SHADE_PRERELEASE`, `SHADE_GIT_SHA`), and `shade` CLI (`status`, `--version`, `--help`) with unit tests.
- **Cross-platform CI & release workflows (`.github/workflows/build.yml`, `build-macos-attach.yml`, `sync-release-notes.yml`):** Add GitHub Actions matrix for Windows x64, Linux x64, macOS ARM64, macOS Intel, and Source archive with `Cargo.toml` version verification, `v<version>-test` pre-releases for feature/fix branches, automatic `CHANGELOG.md` release notes extraction, `SHA256SUMS.txt`, README version sync (`LC_ALL=C.UTF-8`), conditional icon packaging, and old workflow run pruning.
- **Architecture & roadmap (`docs/ARCHITECTURE.md`, `docs/ROADMAP.md`):** Document the two-layer Rust + hardened Gecko architecture, fail-closed `127.0.0.1` gateway proxy, `SystemVpnTunnel` default mode, offline GeoIP, ephemeral zero-trace lifecycle, and Phase 0–6 delivery plan.
- **Repository hygiene & skills (`.gitignore`, `.agents/skills/`):** Ignore local reference and build output paths (`mytools/`, `dist/`, `engine/runtime/`, `.venv/`), and add `concise-release-docs` and `frontend-design` repository skills.
