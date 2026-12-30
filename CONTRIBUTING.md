# Contributing to S·H·A·D·E

Thanks for contributing to S·H·A·D·E. Keep pull requests focused, small, and tested on the platforms you touch.

## Prerequisites

- **Rust** stable toolchain (`cargo` and `rustc`)
- **Windows:** MSVC Build Tools
- **Linux:** `build-essential`, `pkg-config`, `libssl-dev`
- **macOS:** Xcode Command Line Tools

## Development Commands

```bash
# Type-check all workspace crates
cargo check --workspace

# Run unit and integration tests
cargo test --workspace

# Build release binaries
cargo build --release --workspace
```

## Branches, Versioning & Commits

- Create feature or fix branches using `feat/<topic>` or `fix/<topic>`.
- Never push new changes directly onto an already-published official version on `main`; bump `Cargo.toml` and iterate on a `v<version>-test` pre-release branch first.
- Use concise imperative commit messages: `<type>(<scope>): <summary>` (for example, `fix(net): reject mapped loopback IPv6`).
- Follow `.agents/skills/concise-release-docs/SKILL.md` for all repository docs.

## Changelog Convention

Under each `## [X.Y.Z] - YYYY-MM-DD` heading in `CHANGELOG.md`:
- **`### Highlights`**: short, plain-language bullets for end users (rendered into GitHub Releases by `scripts/render_release_notes.py`). No file paths or code identifiers.
- **`### Technical Changes`**: concise engineering bullets with file paths, identifiers, thresholds, and root cause -> fix.

## Security & Anti-Leak Rules

- Use stable Rust 2021 only; keep offline unit/integration tests for every policy, proxy, DNS, or Kill-Switch change.
- Never silently fall back to OS DNS or allow private/loopback/IPv6 bypasses by default.
- Never commit secrets, tokens, or private keys.
- Keep workflow files and developer docs clean UTF-8 (ASCII-only in YAML keys and scripts where possible).
