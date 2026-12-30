#!/usr/bin/env python3
"""Fetch official Camoufox release archives and repackage them as SHADE-Engine-* assets."""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import urllib.request

RELEASES_API = "https://api.github.com/repos/daijro/camoufox/releases?per_page=10"
MIN_ARCHIVE_BYTES = 1_000_000

PLATFORM_SPECS: list[tuple[str, str]] = [
    ("windows-x64", "SHADE-Engine-Windows-x64.zip"),
    ("linux-x64", "SHADE-Engine-Linux-x64.tar.gz"),
    ("macos-arm64", "SHADE-Engine-macOS-ARM64.zip"),
    ("macos-intel", "SHADE-Engine-macOS-Intel.zip"),
]

LINUX_EXEC_NAMES = (
    "camoufox",
    "camoufox-bin",
    "minidump-analyzer",
    "pingsender",
    "updater",
)


def _matches_platform(asset_name: str, platform: str) -> bool:
    name = asset_name.lower()
    if not name.endswith(".zip"):
        return False
    if platform == "windows-x64":
        return "win" in name and ("x86_64" in name or "amd64" in name or "x64" in name)
    if platform == "linux-x64":
        return "lin" in name and ("x86_64" in name or "amd64" in name or "x64" in name)
    if platform == "macos-arm64":
        return "mac" in name and "arm64" in name
    if platform == "macos-intel":
        return "mac" in name and ("x86_64" in name or "intel" in name)
    return False


def select_release_assets(releases: list[dict]) -> tuple[str, dict[str, dict]] | None:
    """Pick the newest non-draft release (preferring stable) with all 4 platform ZIPs."""
    ordered = [r for r in releases if not r.get("draft") and not r.get("prerelease")]
    ordered += [r for r in releases if not r.get("draft") and r.get("prerelease")]

    for rel in ordered:
        assets = rel.get("assets") or []
        chosen: dict[str, dict] = {}
        for platform, _ in PLATFORM_SPECS:
            for asset in assets:
                if _matches_platform(asset.get("name", ""), platform):
                    chosen[platform] = asset
                    break
        if len(chosen) == len(PLATFORM_SPECS):
            return str(rel.get("tag_name", "unknown")), chosen
    return None


def _http_headers() -> dict[str, str]:
    headers = {
        "User-Agent": "shade-ci",
        "Accept": "application/vnd.github+json",
    }
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    return headers


def fetch_releases() -> list[dict]:
    req = urllib.request.Request(RELEASES_API, headers=_http_headers())
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def download_file(url: str, dest: pathlib.Path) -> None:
    req = urllib.request.Request(url, headers={"User-Agent": "shade-ci"})
    with urllib.request.urlopen(req, timeout=300) as resp, dest.open("wb") as out:
        shutil.copyfileobj(resp, out, length=1024 * 1024)


def repackage_platform(
    platform: str,
    asset: dict,
    out_dir: pathlib.Path,
    work_dir: pathlib.Path,
    output_name: str,
) -> pathlib.Path:
    raw_zip = work_dir / f"{platform}-raw.zip"
    stage_dir = work_dir / f"{platform}-stage"
    engine_dir = stage_dir / "engine"
    engine_dir.mkdir(parents=True, exist_ok=True)

    url = asset["browser_download_url"]
    print(f"[{platform}] Downloading {asset['name']}...")
    download_file(url, raw_zip)

    subprocess.run(["unzip", "-q", str(raw_zip), "-d", str(engine_dir)], check=True)

    out_path = out_dir / output_name
    if platform == "linux-x64":
        for exec_name in LINUX_EXEC_NAMES:
            candidate = engine_dir / exec_name
            if candidate.is_file():
                mode = candidate.stat().st_mode
                candidate.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        subprocess.run(
            ["tar", "-czf", str(out_path), "-C", str(stage_dir), "engine"],
            check=True,
        )
    else:
        subprocess.run(
            ["zip", "-q", "-r", "-y", str(out_path.resolve()), "engine"],
            cwd=str(stage_dir),
            check=True,
        )

    size = out_path.stat().st_size if out_path.is_file() else 0
    if size <= MIN_ARCHIVE_BYTES:
        raise RuntimeError(f"Output archive too small: {out_path} ({size} bytes)")
    print(f"[{platform}] Packaged {output_name} ({size / (1024 * 1024):.1f} MiB)")
    return out_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Package official Camoufox engines for S·H·A·D·E")
    parser.add_argument("--out-dir", required=True, help="Output directory for SHADE-Engine-* archives")
    args = parser.parse_args()

    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    releases = fetch_releases()
    selected = select_release_assets(releases)
    if selected is None:
        print("No Camoufox release matched all 4 required platform ZIPs.", file=sys.stderr)
        for rel in releases:
            names = [a.get("name", "") for a in (rel.get("assets") or [])]
            print(f" - {rel.get('tag_name')}: {names}", file=sys.stderr)
        return 1

    tag, chosen = selected
    print(f"Selected Camoufox release: {tag}")
    with tempfile.TemporaryDirectory(prefix="shade-camoufox-") as tmp:
        work_dir = pathlib.Path(tmp)
        for platform, output_name in PLATFORM_SPECS:
            repackage_platform(platform, chosen[platform], out_dir, work_dir, output_name)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
