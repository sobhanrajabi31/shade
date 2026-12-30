#!/usr/bin/env python3
"""Render end-user GitHub Release notes and annotated tag text from CHANGELOG.md."""

from __future__ import annotations

import argparse
import pathlib
import sys


def extract_section(changelog_text: str, version: str) -> str:
    """Extract the raw body under `## [<version>]`."""
    header_prefix = f"## [{version}]"
    lines: list[str] = []
    in_section = False
    for line in changelog_text.splitlines():
        if line.startswith(header_prefix):
            in_section = True
            continue
        if in_section and line.startswith("## ["):
            break
        if in_section:
            lines.append(line)
    return "\n".join(lines).strip()


def extract_highlights(section_text: str) -> list[str]:
    """Extract plain bullets from `### Highlights`, falling back to top-level bullets."""
    if not section_text:
        return []

    highlights: list[str] = []
    in_highlights = False
    has_highlights = False

    for raw in section_text.splitlines():
        stripped = raw.strip()
        if stripped.startswith("### Highlights"):
            in_highlights = True
            has_highlights = True
            continue
        if in_highlights and stripped.startswith("### "):
            break
        if in_highlights and stripped.startswith("- "):
            highlights.append(stripped)

    if has_highlights and highlights:
        return highlights

    return [
        raw.strip()
        for raw in section_text.splitlines()
        if raw.strip().startswith("- ")
    ]


def badge_link(label: str, color: str, url: str, alt: str) -> str:
    encoded = label.replace("-", "--").replace(" ", "%20")
    img = f"https://img.shields.io/badge/{encoded}-{color}?style=for-the-badge"
    return f"[![{alt}]({img})]({url})"


def badge_static(label: str, color: str, alt: str) -> str:
    encoded = label.replace("-", "--").replace(" ", "%20")
    return f"![{alt}](https://img.shields.io/badge/{encoded}-{color}?style=for-the-badge)"


def render_download_table(
    repo: str,
    tag: str,
    macos_ready: bool,
    engines_ready: bool = False,
) -> str:
    base = f"https://github.com/{repo}/releases/download/{tag}"

    win = badge_link("Download ZIP", "0078D4", f"{base}/SHADE-Windows-x64.zip", "Windows x64")
    linux = badge_link("Download tar.gz", "FCC624", f"{base}/SHADE-Linux-x64.tar.gz", "Linux x64")

    if macos_ready:
        mac_arm = badge_link("Download ZIP", "111827", f"{base}/SHADE-macOS-ARM64.zip", "macOS ARM64")
        mac_intel = badge_link("Download ZIP", "374151", f"{base}/SHADE-macOS-Intel.zip", "macOS Intel")
    else:
        mac_arm = badge_static("Building...", "6B7280", "macOS ARM64 building")
        mac_intel = badge_static("Building...", "6B7280", "macOS Intel building")

    src = badge_link("Source ZIP", "10B981", f"{base}/SHADE-Source.zip", "Source Archive")
    sums = badge_link("SHA256SUMS", "475569", f"{base}/SHA256SUMS.txt", "SHA256SUMS")

    if not engines_ready:
        rows = [
            "| Platform | Download |",
            "| :--- | :--- |",
            f"| **Windows** (x64) | {win} |",
            f"| **Linux** (x64) | {linux} |",
            f"| **macOS** (Apple Silicon) | {mac_arm} |",
            f"| **macOS** (Intel) | {mac_intel} |",
            f"| **Source & Checksums** | {src} {sums} |",
        ]
        return "\n".join(rows)

    eng_win = badge_link("Engine ZIP", "0369A1", f"{base}/SHADE-Engine-Windows-x64.zip", "Engine Windows x64")
    eng_lin = badge_link("Engine tar.gz", "CA8A04", f"{base}/SHADE-Engine-Linux-x64.tar.gz", "Engine Linux x64")
    eng_arm = badge_link("Engine ZIP", "1F2937", f"{base}/SHADE-Engine-macOS-ARM64.zip", "Engine macOS ARM64")
    eng_int = badge_link("Engine ZIP", "4B5563", f"{base}/SHADE-Engine-macOS-Intel.zip", "Engine macOS Intel")

    rows = [
        "| Platform | App (~3 MB) | Engine (One-Time · Temporary) |",
        "| :--- | :--- | :--- |",
        f"| **Windows** (x64) | {win} | {eng_win} |",
        f"| **Linux** (x64) | {linux} | {eng_lin} |",
        f"| **macOS** (Apple Silicon) | {mac_arm} | {eng_arm} |",
        f"| **macOS** (Intel) | {mac_intel} | {eng_int} |",
        f"| **Source & Checksums** | {src} {sums} | Extract `engine/` next to `shade` once |",
    ]
    return "\n".join(rows)


def render_release_notes(
    tag: str,
    version: str,
    repo: str,
    highlights: list[str],
    prerelease: bool,
    branch: str | None,
    commit: str | None,
    macos_ready: bool,
    engines_ready: bool = False,
) -> str:
    bullet_block = "\n".join(highlights) if highlights else f"- **Maintenance:** Release {tag}."
    table = render_download_table(repo, tag, macos_ready=macos_ready, engines_ready=engines_ready)

    if prerelease:
        ref = branch or tag
        changelog_url = f"https://github.com/{repo}/blob/{ref}/CHANGELOG.md"
        meta = [
            "Test Pre-Release",
            f"Full technical details in [CHANGELOG.md]({changelog_url})",
            f"Rollback-Lock: `v{version}`",
        ]
        if branch:
            meta.append(f"Branch: `{branch}`")
        if commit:
            meta.append(f"Commit: `{commit}`")
        footer = f"<sub>{' · '.join(meta)}</sub>"
    else:
        changelog_url = f"https://github.com/{repo}/blob/{tag}/CHANGELOG.md"
        footer = (
            f"<sub>Full technical details in [CHANGELOG.md]({changelog_url})"
            f" · Rollback-Lock: `v{version}`</sub>"
        )

    return "\n".join(
        [
            "## 🚀 Highlights",
            "",
            bullet_block,
            "",
            "## 📦 Download",
            "",
            table,
            "",
            footer,
            "",
        ]
    )


def render_tag_annotation(tag: str, highlights: list[str], prerelease: bool) -> str:
    title = f"S·H·A·D·E {tag}" + (" (Test Pre-Release)" if prerelease else "")
    if not highlights:
        return f"{title}\n"
    return f"{title}\n\n" + "\n".join(highlights) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description="Render GitHub release notes from CHANGELOG.md")
    parser.add_argument("--tag", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--repo", default="sobhanrajabi31/shade")
    parser.add_argument("--changelog", default="CHANGELOG.md")
    parser.add_argument("--prerelease", action="store_true")
    parser.add_argument("--branch", default=None)
    parser.add_argument("--commit", default=None)
    parser.add_argument("--macos-ready", action="store_true")
    parser.add_argument("--engines-ready", action="store_true")
    parser.add_argument("--tag-annotation", default=None)
    parser.add_argument("--output", default=None)
    args = parser.parse_args()

    changelog_path = pathlib.Path(args.changelog)
    if not changelog_path.is_file():
        print(f"Changelog not found: {changelog_path}", file=sys.stderr)
        return 1

    section = extract_section(changelog_path.read_text(encoding="utf-8"), args.version)
    highlights = extract_highlights(section)

    notes = render_release_notes(
        tag=args.tag,
        version=args.version,
        repo=args.repo,
        highlights=highlights,
        prerelease=args.prerelease,
        branch=args.branch,
        commit=args.commit,
        macos_ready=args.macos_ready,
        engines_ready=args.engines_ready,
    )

    if args.output:
        pathlib.Path(args.output).write_text(notes, encoding="utf-8")
    else:
        sys.stdout.write(notes)

    if args.tag_annotation:
        tag_text = render_tag_annotation(args.tag, highlights, prerelease=args.prerelease)
        pathlib.Path(args.tag_annotation).write_text(tag_text, encoding="utf-8")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
