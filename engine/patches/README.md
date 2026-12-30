# S·H·A·D·E Engine Patch Queue

Custom stripped **Firefox ESR** (`engine/version.json`) built 100% on GitHub Actions via `.github/workflows/engine-build.yml`.

## Goals

- Target compressed size: **~55–75 MiB** (vs. 1.67 GiB Camoufox/camoucat).
- Zero telemetry, updater, crashreporter, Wi-Fi BSSID geolocation, EME, speech, or bundled font bloat.
- Reads per-session identity from `SHADE_CONFIG_PATH` (`shade.config.json`, schema v1) written inside the ephemeral profile and zero-wiped on `burn()`.

## Adding Patches (Phase 6B)

1. Place your unified diff (`-p1`) in `engine/patches/<name>.patch`.
2. Append `<name>.patch` to `engine/patches/series`.
3. Trigger `Build S·H·A·D·E Engine` manually in GitHub Actions.
