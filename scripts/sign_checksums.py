#!/usr/bin/env python3
"""Sign SHA256SUMS.txt into raw 64-byte Ed25519 SHA256SUMS.txt.sig for S·H·A·D·E."""

from __future__ import annotations

import argparse
import base64
import os
import pathlib
import sys

EXPECTED_PUBKEY_HEX = "9cfd75ee0a5b0257eab81e7477ebab0ed026ff1d3453374913fe62c4097931ef"


def load_private_key(raw_env: str):
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
    from cryptography.hazmat.primitives.serialization import load_pem_private_key

    val = raw_env.strip()
    if val.startswith("-----BEGIN"):
        return load_pem_private_key(val.encode("utf-8"), password=None)
    if all(c in "0123456789abcdefABCDEF" for c in val) and len(val) in (64, 128):
        seed = bytes.fromhex(val[:64])
        return Ed25519PrivateKey.from_private_bytes(seed)
    decoded = base64.b64decode(val)
    if len(decoded) in (32, 64):
        return Ed25519PrivateKey.from_private_bytes(decoded[:32])
    raise ValueError("Unsupported UPDATER_SIGNING_KEY format (expected 64/128-hex, base64 32/64B, or PEM)")


def main() -> int:
    parser = argparse.ArgumentParser(description="Sign SHA256SUMS.txt with Ed25519")
    parser.add_argument("input", help="Path to SHA256SUMS.txt")
    parser.add_argument("output", help="Path to SHA256SUMS.txt.sig")
    parser.add_argument("--key-env", default="UPDATER_SIGNING_KEY")
    args = parser.parse_args()

    raw_key = os.environ.get(args.key_env, "").strip()
    if not raw_key:
        print(f"ERROR: Environment variable {args.key_env} is empty or unset.", file=sys.stderr)
        return 1

    priv = load_private_key(raw_key)
    pub_hex = priv.public_key().public_bytes_raw().hex()
    if pub_hex.lower() != EXPECTED_PUBKEY_HEX.lower():
        print(
            f"ERROR: Derived public key {pub_hex} does not match compiled key {EXPECTED_PUBKEY_HEX}",
            file=sys.stderr,
        )
        return 1

    data = pathlib.Path(args.input).read_bytes()
    sig = priv.sign(data)
    if len(sig) != 64:
        print(f"ERROR: Expected 64-byte signature, got {len(sig)}", file=sys.stderr)
        return 1
    pathlib.Path(args.output).write_bytes(sig)
    print(f"Signed {args.input} -> {args.output} ({len(sig)} bytes, pubkey verified)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
