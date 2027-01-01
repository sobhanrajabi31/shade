#!/usr/bin/env python3
"""Stdio MCP server (`shade-qa-mcp`) exposing S·H·A·D·E QA & stealth audit tools."""

from __future__ import annotations

import json
import sys
from typing import Any

import audit

SERVER_INFO = {"name": "shade-qa-mcp", "version": "0.4.0"}
PROTOCOL_VERSION = "2024-11-05"

TOOLS: list[dict[str, Any]] = [
    {
        "name": "inspect_binary",
        "description": "Run --version, status, probe, and lookup 1.1.1.1 against a shade binary.",
        "inputSchema": {
            "type": "object",
            "properties": {"shade_exe": {"type": "string"}},
            "required": ["shade_exe"],
        },
    },
    {
        "name": "audit_socks5_gateway",
        "description": "Run 10 live RFC 1928 anti-leak checks against `shade gateway --port 0`.",
        "inputSchema": {
            "type": "object",
            "properties": {"shade_exe": {"type": "string"}},
            "required": ["shade_exe"],
        },
    },
    {
        "name": "run_stealth_audit",
        "description": "Launch headless Firefox/Gecko with production user.js against the offline stealth harness.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "firefox_exe": {"type": "string"},
                "expected_tz": {"type": "string", "default": "Europe/Berlin"},
                "expected_locale": {"type": "string", "default": "de-DE"},
                "timeout": {"type": "number", "default": 20.0},
            },
            "required": ["firefox_exe"],
        },
    },
    {
        "name": "verify_zero_trace",
        "description": "Check temp root (/dev/shm on Linux or OS temp dir) for leftover shade-session-* folders.",
        "inputSchema": {
            "type": "object",
            "properties": {"temp_dir": {"type": "string"}},
        },
    },
    {
        "name": "extract_user_js",
        "description": "Render production user.js from crates/shade-ephemeral/src/prefs.rs for inspection.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "socks_port": {"type": "integer", "default": 19080},
                "locale": {"type": "string", "default": "de-DE"},
            },
        },
    },
    {
        "name": "run_full_audit",
        "description": "Run all applicable S·H·A·D·E QA suites (binary, SOCKS5, stealth harness, zero-trace).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "shade_exe": {"type": "string"},
                "firefox_exe": {"type": "string"},
                "expected_tz": {"type": "string", "default": "Europe/Berlin"},
                "expected_locale": {"type": "string", "default": "de-DE"},
            },
        },
    },
]


def _reply(msg_id: Any, result: Any) -> None:
    payload = {"jsonrpc": "2.0", "id": msg_id, "result": result}
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


def _error(msg_id: Any, code: int, message: str) -> None:
    payload = {"jsonrpc": "2.0", "id": msg_id, "error": {"code": code, "message": message}}
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


def _call_tool(name: str, args: dict[str, Any]) -> dict[str, Any]:
    if name == "inspect_binary":
        return audit.inspect_binary(args["shade_exe"])
    if name == "audit_socks5_gateway":
        return audit.audit_socks5_gateway(args["shade_exe"])
    if name == "run_stealth_audit":
        return audit.run_stealth_audit(
            firefox_exe=args["firefox_exe"],
            expected_tz=args.get("expected_tz", "Europe/Berlin"),
            expected_locale=args.get("expected_locale", "de-DE"),
            timeout=float(args.get("timeout", 20.0)),
        )
    if name == "verify_zero_trace":
        return audit.verify_zero_trace(temp_dir=args.get("temp_dir"))
    if name == "extract_user_js":
        ujs = audit.extract_user_js_from_prefs_rs(
            socks_port=int(args.get("socks_port", 19080)),
            locale=args.get("locale", "de-DE"),
        )
        return {"ok": True, "summary": f"{len(ujs.splitlines())} prefs", "user_js": ujs}
    if name == "run_full_audit":
        return audit.run_full_audit(
            shade_exe=args.get("shade_exe"),
            firefox_exe=args.get("firefox_exe"),
            expected_tz=args.get("expected_tz", "Europe/Berlin"),
            expected_locale=args.get("expected_locale", "de-DE"),
        )
    raise KeyError(f"Unknown tool: {name}")


def handle_message(msg: dict[str, Any]) -> None:
    method = msg.get("method")
    msg_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        _reply(
            msg_id,
            {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {}},
                "serverInfo": SERVER_INFO,
            },
        )
    elif method == "notifications/initialized":
        return
    elif method == "ping":
        _reply(msg_id, {})
    elif method == "tools/list":
        _reply(msg_id, {"tools": TOOLS})
    elif method == "tools/call":
        name = params.get("name", "")
        args = params.get("arguments") or {}
        try:
            res = _call_tool(name, args)
            _reply(
                msg_id,
                {
                    "content": [{"type": "text", "text": json.dumps(res, indent=2)}],
                    "isError": not res.get("ok", True),
                },
            )
        except KeyError as exc:
            _error(msg_id, -32602, str(exc))
        except Exception as exc:
            _reply(
                msg_id,
                {
                    "content": [{"type": "text", "text": f"Error: {exc}"}],
                    "isError": True,
                },
            )
    elif msg_id is not None:
        _error(msg_id, -32601, f"Method not found: {method}")


def main() -> int:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError as exc:
            sys.stderr.write(f"shade-qa-mcp invalid JSON: {exc}\n")
            sys.stderr.flush()
            continue
        if isinstance(msg, dict):
            handle_message(msg)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
