#!/usr/bin/env python3
"""SemVer 2.0.0 validator, channel resolver, tag guard, and bumper for S·H·A·D·E."""

from __future__ import annotations

import argparse
import pathlib
import re
import subprocess
import sys

SEMVER_CORE_RE = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")
CARGO_VER_RE = re.compile(r'(?m)^version\s*=\s*"([^"]+)"\s*$')


def read_cargo_version(cargo_path: pathlib.Path) -> str:
    text = cargo_path.read_text(encoding="utf-8")
    match = CARGO_VER_RE.search(text)
    if not match:
        raise ValueError(f"Could not find version in {cargo_path}")
    version = match.group(1).strip()
    if not SEMVER_CORE_RE.match(version):
        raise ValueError(f"Version '{version}' in {cargo_path} is not strict SemVer 2.0.0 MAJOR.MINOR.PATCH")
    return version


def resolve_channel(branch: str, official: bool) -> tuple[str, bool]:
    if official or branch in ("main", "master"):
        return "", False
    if branch.startswith("stage/"):
        return "rc", True
    return "test", True


def get_short_sha() -> str:
    res = subprocess.run(
        ["git", "rev-parse", "--short", "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    return res.stdout.strip() if res.returncode == 0 else ""


def official_tag_exists(tag: str) -> bool:
    res = subprocess.run(
        ["git", "tag", "-l", tag],
        capture_output=True,
        text=True,
        check=False,
    )
    return res.returncode == 0 and tag in res.stdout.splitlines()


def cmd_check(args: argparse.Namespace) -> int:
    cargo_path = pathlib.Path(args.cargo)
    changelog_path = pathlib.Path(args.changelog)

    version = read_cargo_version(cargo_path)
    if changelog_path.is_file():
        ch_text = changelog_path.read_text(encoding="utf-8")
        if f"## [{version}]" not in ch_text:
            print(f"ERROR: CHANGELOG.md is missing section '## [{version}]'", file=sys.stderr)
            return 1

    channel, prerelease = resolve_channel(args.branch, args.official)
    prerelease_num = 0
    if prerelease:
        if channel == "test":
            res = subprocess.run(
                ["git", "tag", "-l", f"v{version}-test.*"],
                capture_output=True,
                text=True,
                check=False,
            )
            nums = []
            if res.returncode == 0:
                for t in res.stdout.splitlines():
                    tail = t.strip().split(f"v{version}-test.")[-1]
                    if tail.isdigit():
                        nums.append(int(tail))
            prerelease_num = max(nums, default=0) + 1
            tag = f"v{version}-test.{prerelease_num}"
        else:
            tag = f"v{version}-{channel}"
    else:
        tag = f"v{version}"
    short_sha = get_short_sha()

    if prerelease and not args.skip_git_tag_check and official_tag_exists(f"v{version}"):
        print(
            f"ERROR: Official release tag v{version} already exists. "
            f"Bump Cargo.toml with `python scripts/version.py bump patch|minor|major` first.",
            file=sys.stderr,
        )
        return 1

    if not prerelease:
        title = f"S·H·A·D·E {tag}"
    elif channel == "rc":
        title = f"S·H·A·D·E {tag} (Release Candidate — {args.branch})"
    else:
        title = f"S·H·A·D·E {tag} (Test Pre-Release — {args.branch})"

    outputs = {
        "version": version,
        "tag": tag,
        "prerelease": "true" if prerelease else "false",
        "channel": channel,
        "prerelease_num": str(prerelease_num),
        "title": title,
        "short_sha": short_sha,
    }
    if args.github_output:
        with pathlib.Path(args.github_output).open("a", encoding="utf-8") as fh:
            for k, v in outputs.items():
                fh.write(f"{k}={v}\n")

    print(
        f"SemVer 2.0.0 OK: version={version} tag={tag} prerelease={outputs['prerelease']} "
        f"channel={channel or 'stable'} sha={short_sha or 'unknown'}"
    )
    return 0


def cmd_bump(args: argparse.Namespace) -> int:
    cargo_path = pathlib.Path(args.cargo)
    version = read_cargo_version(cargo_path)
    major, minor, patch = (int(x) for x in version.split("."))
    if args.part == "major":
        major, minor, patch = major + 1, 0, 0
    elif args.part == "minor":
        minor, patch = minor + 1, 0
    else:
        patch += 1
    new_ver = f"{major}.{minor}.{patch}"
    if args.write:
        text = cargo_path.read_text(encoding="utf-8")
        updated = CARGO_VER_RE.sub(f'version = "{new_ver}"', text, count=1)
        cargo_path.write_text(updated, encoding="utf-8")
    print(f"{version} -> {new_ver}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="S·H·A·D·E SemVer 2.0.0 helper")
    sub = parser.add_subparsers(dest="command", required=True)

    p_check = sub.add_parser("check")
    p_check.add_argument("--branch", required=True)
    p_check.add_argument("--cargo", default="Cargo.toml")
    p_check.add_argument("--changelog", default="CHANGELOG.md")
    p_check.add_argument("--official", action="store_true")
    p_check.add_argument("--github-output", default=None)
    p_check.add_argument("--skip-git-tag-check", action="store_true")
    p_check.set_defaults(func=cmd_check)

    p_bump = sub.add_parser("bump")
    p_bump.add_argument("part", choices=("major", "minor", "patch"))
    p_bump.add_argument("--cargo", default="Cargo.toml")
    p_bump.add_argument("--write", action="store_true")
    p_bump.set_defaults(func=cmd_bump)

    args = parser.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
