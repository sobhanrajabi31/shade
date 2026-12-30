#!/usr/bin/env python3
"""Strip residual Firefox bloat, inject S·H·A·D·E policies/AutoConfig, and package engine archive."""

from __future__ import annotations

import argparse
import fnmatch
import pathlib
import shutil
import subprocess
import sys
import tempfile
import zipfile

BLOAT_PATTERNS = (
    "pingsender*",
    "crashhelper*",
    "crashreporter*",
    "minidump-analyzer*",
    "updater*",
    "default-browser-agent*",
    "maintenanceservice*",
    "*.pdb",
    "*.dbg",
)


def remove_bloat(root: pathlib.Path) -> int:
    removed = 0
    for path in sorted(root.rglob("*"), reverse=True):
        name = path.name.lower()
        if any(fnmatch.fnmatch(name, pat) for pat in BLOAT_PATTERNS):
            if path.is_file() or path.is_symlink():
                path.unlink()
                removed += 1
            elif path.is_dir():
                shutil.rmtree(path, ignore_errors=True)
                removed += 1
    return removed


def inject_configs(target_root: pathlib.Path, config_dir: pathlib.Path) -> None:
    dist_src = config_dir / "distribution" / "policies.json"
    if dist_src.is_file():
        dist_dst = target_root / "distribution"
        dist_dst.mkdir(parents=True, exist_ok=True)
        shutil.copy2(dist_src, dist_dst / "policies.json")

    auto_src = config_dir / "defaults" / "pref" / "autoconfig.js"
    if auto_src.is_file():
        auto_dst = target_root / "defaults" / "pref"
        auto_dst.mkdir(parents=True, exist_ok=True)
        shutil.copy2(auto_src, auto_dst / "autoconfig.js")

    cfg_src = config_dir / "shade.cfg"
    if cfg_src.is_file():
        shutil.copy2(cfg_src, target_root / "shade.cfg")


def package_engine(
    dist_dir: pathlib.Path,
    engine_config_dir: pathlib.Path,
    platform: str,
    out_file: pathlib.Path,
) -> pathlib.Path:
    if not dist_dir.is_dir():
        raise FileNotFoundError(f"dist directory not found: {dist_dir}")

    out_file.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="shade-strip-") as tmp:
        stage = pathlib.Path(tmp)
        engine_dir = stage / "engine"
        shutil.copytree(dist_dir, engine_dir, symlinks=True)

        removed = remove_bloat(engine_dir)
        config_root = engine_dir
        if platform == "macos-arm64":
            app_matches = sorted(engine_dir.glob("*.app/Contents/Resources"))
            if app_matches:
                config_root = app_matches[0]
        inject_configs(config_root, engine_config_dir)

        if platform == "linux-x64":
            subprocess.run(
                ["tar", "-czf", str(out_file.resolve()), "-C", str(stage), "engine"],
                check=True,
            )
        elif platform == "windows-x64":
            with zipfile.ZipFile(
                out_file, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9
            ) as zf:
                for item in sorted(engine_dir.rglob("*")):
                    if item.is_file():
                        arcname = item.relative_to(stage).as_posix()
                        zf.write(item, arcname)
        else:
            subprocess.run(
                ["zip", "-q", "-r", "-y", str(out_file.resolve()), "engine"],
                cwd=str(stage),
                check=True,
            )

    size_mib = out_file.stat().st_size / (1024 * 1024)
    print(f"[{platform}] Stripped {removed} bloat item(s) -> {out_file.name} ({size_mib:.2f} MiB)")
    return out_file


def main() -> int:
    parser = argparse.ArgumentParser(description="Strip and package S·H·A·D·E Engine")
    parser.add_argument("--dist-dir", required=True)
    parser.add_argument("--engine-config-dir", required=True)
    parser.add_argument("--platform", required=True, choices=("linux-x64", "windows-x64", "macos-arm64"))
    parser.add_argument("--out-file", required=True)
    args = parser.parse_args()

    package_engine(
        dist_dir=pathlib.Path(args.dist_dir),
        engine_config_dir=pathlib.Path(args.engine_config_dir),
        platform=args.platform,
        out_file=pathlib.Path(args.out_file),
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
