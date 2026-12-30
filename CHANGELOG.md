# Changelog

All notable changes to S·H·A·D·E follow [Semantic Versioning](https://semver.org/).

## [0.1.1] - 2026-12-26

### Highlights

- **Interactive Console:** Launching SHADE opens a colorful interactive menu that stays open until you exit, with dedicated full-screen views for each tool.
- **Automatic Offline GeoIP:** Downloads and updates the offline IP-to-location database automatically with a live progress bar and integrity verification while keeping app archives small.
- **Linux Double-Click Launch:** Clicking SHADE on a Linux desktop opens a terminal window automatically without manual command-line launch.
- **Clearer Status Output:** Aligned status rows highlight only alert values such as IPv6 leaks for quick scanning.

### Technical Changes

- **GeoIP CI asset & SHA-256 auto-sync (`.github/workflows/build.yml`, `crates/shade-geo/src/{sha256,sync}.rs`, `crates/shade-cli/src/{ui,main}.rs`):** Publish `shade-geoip.mmdb.gz` + `shade-geoip.mmdb.sha256` (DB-IP City Lite) as separate Release assets; add pure-`std` FIPS 180-4 SHA-256 (NIST vectors), GitHub HTTPS host-allowlisted streaming downloader (`flate2` rust backend) with dual checksum verification, MMDB v2 validation, atomic replace beside the executable, TrueColor progress bar, startup auto-sync, `geoip-sync` CLI command, and automatic local `.mmdb` detection in `probe`/`gateway`.
- **Interactive TrueColor console (`crates/shade-cli/src/ui.rs`, `main.rs`):** Add Win32 UTF-8 + VT100 init (`SetConsoleOutputCP(65001)`, `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, `SetConsoleTitleW`), 6-step cyan-to-indigo 3D `S·H·A·D·E` banner, posture panel, dedicated sub-screens (`ui::enter_screen`) keeping the top banner pinned, viewport/scrollback clear on `Enter` (`\x1b[2J\x1b[3J\x1b[H`), and interactive no-arg menu (`[1]` probe, `[2]` gateway, `[3]` GeoIP sync/custom path, `[4]` CLI help, `[0]`/`Enter` exit).
- **Linux GUI double-click terminal launch (`crates/shade-cli/src/ui.rs`, `main.rs`):** Spawn `$TERMINAL` or standard Linux emulators (`x-terminal-emulator`, `gnome-terminal`, `kgx`, `ptyxis`, `konsole`, `xfce4-terminal`, `mate-terminal`, `tilix`, `alacritty`, `kitty`, `wezterm`, `foot`, `terminator`, `lxterminal`, `xterm`) via raw `OsStr` argv when launched without a TTY in `DISPLAY`/`WAYLAND_DISPLAY`, guarded by `SHADE_IN_TERMINAL=1`; trim surrounding quotes on dragged `.mmdb` paths.
- **Neutral aligned error rows (`crates/shade-cli/src/ui.rs`, `main.rs`):** Remove `✖` from `ui::print_err()`; add `ui::print_fail(label, value)` keeping labels neutral `SLATE` (14-char column) and coloring only values crimson for `ipv6_leak`, `probe`, `geoip`, and `kill_switch`.
- **Release docs & renderer (`scripts/render_release_notes.py`, `.github/workflows/*.yml`, `README.md`, `README.fa.md`, `docs/`):** Adopt Two-Audience release format (`### Highlights` -> end-user GitHub Releases with Download badge table and `Rollback-Lock`/`Commit` footer; `### Technical Changes` for developers) plus annotated git tag generation and bilingual README sync.
- **Community, security & GitHub Pages scaffold (`.github/ISSUE_TEMPLATE/`, `.github/workflows/pages.yml`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `scripts/build_pages.py`, `site/index.html`, `.gitignore`):** Add structured bug/feature issue forms, private security reporting policy, contributor/CoC guides, and minimal placeholder GitHub Pages pipeline (`_site/` ignored).

## [0.1.0] - 2026-12-25

### Highlights

- **Fail-Closed Proxy & Kill-Switch:** Routes traffic through a local privacy gateway that cuts active connections immediately if your VPN drops or changes IP.
- **Encrypted Tunnel DNS:** Resolves domain names over encrypted HTTPS inside your tunnel without touching system DNS or leaking your network region.
- **Leak Protection:** Blocks local network scanning, private IP ranges, UDP bypasses, and dual-stack IPv6 leaks by default.
- **Offline Location Lookup:** Maps your VPN IP to country, city, timezone, and language locally without external tracking APIs.

### Technical Changes

- **Tunnel-safe DoH resolver (`crates/shade-net/src/dns.rs`, `policy.rs`, `upstream.rs`, `socks5.rs`, `crates/shade-cli/src/main.rs`):** Add RFC 8484 encrypted DoH resolver with IP-literal defaults (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`), `ARCOUNT = 0` (zero ECS), RAM-only TTL cache (`30–300s`), `validate_resolved_ipv4` anti-DNS-rebinding gate (`REP=0x02`), `--doh-url`/`--system-dns` CLI flags, and offline tests.
- **Offline GeoIP (`crates/shade-geo/`):** Add zero-dependency MMDB v2 binary reader (`24`/`28`/`32`-bit records, IPv4/IPv6 trees, pointer decoding with `MAX_DECODE_DEPTH = 32`) plus `tz_locale` mapping (60+ countries) and fallback timezones.
- **Fail-closed gateway & Kill-Switch (`crates/shade-net/`):** Add localhost SOCKS5 gateway (`127.0.0.1:<port>`, `CONNECT` only; `BIND`/`UDP ASSOCIATE` rejected with `0x07`, optional RFC 1929 auth), atomic active-socket `KillSwitch`, strict `DestinationPolicy` (blocks loopback, RFC1918, CGNAT, link-local, multicast, IPv6 dual-stack, DNS rebinding), SOCKS5/HTTP `CONNECT` upstream chaining, HTTPS egress probe (`ureq`), and `VpnWatchdog` drift monitor.
- **Workspace & CLI (`Cargo.toml`, `crates/shade-core/`, `crates/shade-cli/`):** Add Rust workspace (`version = "0.1.0"`, `MPL-2.0`), core contracts (`NetworkMode`, `KillSwitchState::Armed` default, `GeoProfile` with `accept_language`, `SessionConfig`, `format_version`), `build.rs` SHA/pre-release injection (`SHADE_PRERELEASE`, `SHADE_GIT_SHA`), and `status`, `probe`, `gateway`, `--version`, `--help` commands.
- **Cross-platform CI & docs (`.github/workflows/`, `docs/`, `.agents/skills/`):** Add GitHub Actions matrix (Windows x64, Linux x64, macOS ARM64, macOS Intel, Source archive), `SHA256SUMS.txt`, pre-release/official release sync, `ARCHITECTURE.md`, `ROADMAP.md`, and repository agent skills.
