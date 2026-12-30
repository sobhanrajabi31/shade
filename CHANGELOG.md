# Changelog

All notable changes to S·H·A·D·E follow [Semantic Versioning](https://semver.org/).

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
