#!/usr/bin/env python3
"""Apply ordered patches listed in engine/patches/series inside a Firefox ESR source tree."""

from __future__ import annotations

import argparse
import pathlib
import subprocess
import sys


def load_series(series_file: pathlib.Path) -> list[str]:
    entries: list[str] = []
    for raw in series_file.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        entries.append(line)
    return entries


def main() -> int:
    parser = argparse.ArgumentParser(description="Apply S·H·A·D·E Engine patch series")
    parser.add_argument("--source-dir", required=True, help="Extracted Firefox ESR source directory")
    parser.add_argument("--patches-dir", required=True, help="Path to engine/patches")
    args = parser.parse_args()

    source_dir = pathlib.Path(args.source_dir)
    patches_dir = pathlib.Path(args.patches_dir)
    series_file = patches_dir / "series"

    if not series_file.is_file():
        print(f"No series file found at {series_file}; skipping patches.")
        return 0

    patches = load_series(series_file)
    if not patches:
        print("Patch series is empty; building clean stripped Firefox ESR.")
        return 0

    for name in patches:
        patch_path = patches_dir / name
        if not patch_path.is_file():
            print(f"Missing patch file: {patch_path}", file=sys.stderr)
            return 1
        print(f"Applying {name}...")
        subprocess.run(
            ["patch", "-p1", "--batch", "--forward", "-i", str(patch_path.resolve())],
            cwd=str(source_dir),
            check=True,
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
