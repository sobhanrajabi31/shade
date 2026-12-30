#!/usr/bin/env python3
"""Build the static S·H·A·D·E GitHub Pages site with zero external dependencies."""

from __future__ import annotations

import argparse
import pathlib
import re
import shutil
import sys


def read_cargo_version(cargo_path: pathlib.Path) -> str:
    text = cargo_path.read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
    if not m:
        raise RuntimeError(f"Could not read version from {cargo_path}")
    return m.group(1)


def read_latest_date(changelog_path: pathlib.Path, version: str) -> str:
    if not changelog_path.is_file():
        return "latest"
    text = changelog_path.read_text(encoding="utf-8")
    m = re.search(
        rf"^##\s*\[{re.escape(version)}\]\s*-\s*(\d{{4}}-\d{{2}}-\d{{2}})",
        text,
        re.MULTILINE,
    )
    if m:
        return m.group(1)
    fallback = re.search(r"^##\s*\[[^\]]+\]\s*-\s*(\d{4}-\d{2}-\d{2})", text, re.MULTILINE)
    return fallback.group(1) if fallback else "latest"


def build(out_dir: pathlib.Path) -> None:
    root = pathlib.Path(__file__).resolve().parent.parent
    site_src = root / "site"
    assets_src = root / "assets"

    version = read_cargo_version(root / "Cargo.toml")
    release_date = read_latest_date(root / "CHANGELOG.md", version)

    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    html = (site_src / "index.html").read_text(encoding="utf-8")
    html = html.replace("{{VERSION}}", version).replace("{{RELEASE_DATE}}", release_date)
    if "{{" in html or "}}" in html:
        raise RuntimeError("Unresolved template placeholder found in site/index.html")
    (out_dir / "index.html").write_text(html, encoding="utf-8")

    # Copy any additional files/subdirectories added to site/ in the future.
    for entry in site_src.iterdir():
        if entry.name == "index.html":
            continue
        dst = out_dir / entry.name
        if entry.is_dir():
            shutil.copytree(entry, dst)
        else:
            shutil.copy2(entry, dst)

    if assets_src.is_dir():
        shutil.copytree(assets_src, out_dir / "assets", dirs_exist_ok=True)

    (out_dir / ".nojekyll").write_text("", encoding="utf-8")

    for rel in ["index.html", ".nojekyll"]:
        if not (out_dir / rel).is_file():
            raise RuntimeError(f"Missing built artifact: {out_dir / rel}")

    print(f"Built S·H·A·D·E Pages site v{version} ({release_date}) -> {out_dir}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build S·H·A·D·E GitHub Pages site")
    parser.add_argument("--out", default="_site", help="Output directory (default: _site)")
    args = parser.parse_args()
    build(pathlib.Path(args.out).resolve())
    return 0


if __name__ == "__main__":
    sys.exit(main())
