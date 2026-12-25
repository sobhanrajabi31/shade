# S·H·A·D·E `v0.1.0`

**Stealth Hardened Anti-Detect Engine.**

Minimal, zero-trace, IP-matched privacy browser built with a Rust control core and a stripped Gecko engine.

`Rust` · `Gecko / Firefox ESR` · `Zero-Trace` · `Fail-Closed` · `MPL-2.0`

## Overview

Standard browsers expose stable hardware, locale, timezone, and WebRTC fingerprints that track users across sessions even behind a VPN. S·H·A·D·E keeps every outbound packet behind a fail-closed Rust gateway proxy, aligns browser identity to the active egress IP via offline GeoIP, and runs every session in a disposable profile that leaves zero trace on exit.

## Architecture

Two decoupled layers — full spec in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md):

- **Layer 1 (`shade-core` / Rust):** local gateway proxy (`127.0.0.1:<rand_port>`) with fail-closed Kill-Switch, `SystemVpnTunnel` watchdog (plus explicit `UpstreamProxy`), offline MMDB GeoIP, consistent persona synthesis, ephemeral profile shredder, and token-protected HUD WebSocket.
- **Layer 2 (Hardened Gecko Engine):** C++-level fingerprint alignment (Phase 2: Camoufox backend; Phase 6: custom stripped Firefox ESR), HTTP/3 disabled, WebRTC locked, minimal Ghost UI.

## Roadmap

Full checklist in [docs/ROADMAP.md](docs/ROADMAP.md):

- **Phase 0:** Repository infrastructure, cross-platform GitHub Actions CI/release, `std`-only Rust workspace (`v0.1.0`)
- **Phase 1:** `shade-net` gateway proxy, `SystemVpnTunnel` Kill-Switch, `shade-geo` offline MMDB
- **Phase 2:** `shade-identity` (`CAMOU_CONFIG_*`), `shade-ephemeral` RAM/temp profile + `Burn`, Camoufox MVP
- **Phase 3:** `tools/stealth-harness/` + Python `tools/shade-qa-mcp/` automated audit and screenshot QA
- **Phase 4:** Minimal Ghost UI (`userChrome.css`, live HUD pill, Kill-Switch interstitial)
- **Phase 5:** Worker/ServiceWorker parity, font allowlist, WebGL/Audio consistency hardening
- **Phase 6:** Monthly custom Firefox ESR build (`mozconfig` + C++ patch queue + `SHADE_CONFIG`)

## Platform Support

| Platform | Artifact | Notes |
| --- | --- | --- |
| Windows x64 | `SHADE-Windows-x64.zip` | `shade.exe`, `README.md`, `LICENSE` |
| Linux x64 | `SHADE-Linux-x64.tar.gz` | `shade` binary, `README.md`, `LICENSE` |
| macOS ARM64 | `SHADE-macOS-ARM64.zip` | `SHADE.app` (ad-hoc signed, not notarized) |
| macOS Intel | `SHADE-macOS-Intel.zip` | `SHADE.app` (ad-hoc signed, not notarized) |
| Source | `SHADE-Source.zip` | Generated via `git archive` |

## Releases & Versioning

S·H·A·D·E uses [Semantic Versioning](https://semver.org/). `Cargo.toml` (`[workspace.package].version`) is the single source of truth.

On every push to `main`/`master` or `feat/**`, `fix/**`, `hotfix/**`, `stage/**` (or manual dispatch), `.github/workflows/build.yml`:

1. Verifies `version` from `Cargo.toml`.
2. Builds, tests, and packages Windows x64, Linux x64, and Source archive.
3. Publishes `v<version>` on `main`/`master` (deleting any matching `v<version>-*` pre-releases first) or `v<version>-test` pre-releases on topic branches, with `SHA256SUMS.txt` and extracted notes from [CHANGELOG.md](CHANGELOG.md).
4. Builds and attaches macOS ARM64 and Intel bundles automatically (or manually via `.github/workflows/build-macos-attach.yml`).
5. Syncs the latest official release tag into this README heading; `.github/workflows/sync-release-notes.yml` keeps release descriptions synced with `CHANGELOG.md`.

## Build from Source

All official builds run on GitHub Actions. Local build (optional):

```bash
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

## License

[MPL-2.0](LICENSE)
