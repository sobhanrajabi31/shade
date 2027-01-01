#!/usr/bin/env python3
"""Reusable live & offline QA audit engine for S·H·A·D·E (Python stdlib only)."""

from __future__ import annotations

import argparse
import collections
import importlib.util
import json
import os
import pathlib
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
HARNESS_DIR = REPO_ROOT / "tools" / "stealth-harness"
PREFS_RS_DEFAULT = REPO_ROOT / "crates" / "shade-ephemeral" / "src" / "prefs.rs"
ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")

MOZILLA_NOISE_HOSTS = {
    "firefox.settings.services.mozilla.com",
    "content-signature-2.cdn.mozilla.net",
    "firefox-settings-attachments.cdn.mozilla.net",
    "incoming.telemetry.mozilla.org",
    "location.services.mozilla.com",
    "aus5.mozilla.org",
    "shavar.services.mozilla.com",
    "classify-client.services.mozilla.com",
    "contile.services.mozilla.com",
    "merino.services.mozilla.com",
    "normandy.cdn.mozilla.net",
    "detectportal.firefox.com",
    "push.services.mozilla.com",
    "ciscobinary.openh264.org",
}


def _load_harness_module():
    spec = importlib.util.spec_from_file_location("shade_stealth_harness", HARNESS_DIR / "server.py")
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _strip_ansi(s: str) -> str:
    return ANSI_RE.sub("", s)


def _check(name: str, ok: bool, detail: str, warn: bool = False) -> dict[str, str]:
    status = "PASS" if ok else ("WARN" if warn else "FAIL")
    return {"name": name, "status": status, "detail": detail}


def _result(checks: list[dict[str, str]], meta: dict[str, Any] | None = None) -> dict[str, Any]:
    failed = sum(1 for c in checks if c["status"] == "FAIL")
    warned = sum(1 for c in checks if c["status"] == "WARN")
    total = len(checks)
    return {
        "ok": failed == 0,
        "summary": f"{total - failed}/{total} passed ({failed} fail, {warned} warn)",
        "checks": checks,
        "meta": meta or {},
    }


def extract_user_js_from_prefs_rs(
    prefs_rs_path: str | pathlib.Path = PREFS_RS_DEFAULT,
    socks_port: int = 19080,
    no_proxies_on: str = "",
    locale: str = "en-US",
    accept_language: str = "en-US, en",
    webrtc_off: bool = True,
) -> str:
    """Parse production Gecko prefs directly from `crates/shade-ephemeral/src/prefs.rs`."""
    rust_src = pathlib.Path(prefs_rs_path).read_text(encoding="utf-8")
    prefs: list[str] = []
    for m in re.finditer(r'"(user_pref\(.*?\);)"\.to_string\(\)', rust_src):
        line = m.group(1).replace(r'\"', '"').replace(r"\\", "\\")
        prefs.append(line)
    fpp_overrides = (
        "+AllTargets,-CSSPrefersColorScheme"
        if os.name == "nt"
        else "+AllTargets,-JSDateTimeUTC,-CSSPrefersColorScheme"
    )
    prefs.append(f'user_pref("privacy.fingerprintingProtection.overrides", "{fpp_overrides}");')
    prefs.append(f'user_pref("network.proxy.socks_port", {socks_port});')
    prefs.append(f'user_pref("network.proxy.no_proxies_on", "{no_proxies_on}");')
    if webrtc_off:
        prefs.append('user_pref("media.peerconnection.enabled", false);')
        prefs.append('user_pref("media.peerconnection.ice.no_host", true);')
    else:
        prefs.append('user_pref("media.peerconnection.enabled", true);')
        prefs.append('user_pref("media.peerconnection.ice.proxy_only_if_behind_proxy", true);')
        prefs.append('user_pref("media.peerconnection.ice.no_host", true);')
        prefs.append('user_pref("media.peerconnection.ice.default_address_only", true);')
    return "\n".join(prefs) + "\n"


def _ephemeral_root(temp_dir: str | None = None) -> pathlib.Path:
    if temp_dir:
        return pathlib.Path(temp_dir)
    if sys.platform.startswith("linux"):
        shm = pathlib.Path("/dev/shm")
        if shm.is_dir() and os.access(shm, os.W_OK):
            return shm
    return pathlib.Path(tempfile.gettempdir())


def verify_zero_trace(temp_dir: str | None = None) -> dict[str, Any]:
    """Verify no leftover `shade-session-*` ephemeral profile directories exist."""
    root = _ephemeral_root(temp_dir)
    leftovers: list[str] = []
    if root.is_dir():
        for entry in root.iterdir():
            if entry.is_dir() and entry.name.startswith("shade-session-"):
                leftovers.append(str(entry))
    checks = [
        _check(
            "zero_trace_dirs",
            len(leftovers) == 0,
            f"root={root}, leftovers={leftovers}",
        )
    ]
    return _result(checks, {"root": str(root), "leftovers": leftovers})


def _socks5_request(port: int, cmd: int, atyp: int, addr_bytes: bytes, dst_port: int, timeout: float = 10.0) -> int:
    with socket.create_connection(("127.0.0.1", port), timeout=timeout) as s:
        s.settimeout(timeout)
        s.sendall(b"\x05\x01\x00")
        greeting = s.recv(2)
        if greeting != b"\x05\x00":
            raise RuntimeError(f"bad SOCKS5 greeting: {greeting!r}")
        req = bytes([0x05, cmd, 0x00, atyp]) + addr_bytes + dst_port.to_bytes(2, "big")
        s.sendall(req)
        resp = s.recv(4)
        if len(resp) < 2:
            raise RuntimeError(f"short SOCKS5 reply: {resp!r}")
        return resp[1]


def _run_reader(proc: subprocess.Popen[str], lines_list: list[str]) -> None:
    assert proc.stdout is not None
    for raw in proc.stdout:
        lines_list.append(_strip_ansi(raw).rstrip("\r\n"))


def _wait_for_match(lines_list: list[str], pattern: str, start_idx: int = 0, timeout: float = 20.0, proc=None):
    rx = re.compile(pattern)
    deadline = time.time() + timeout
    while time.time() < deadline:
        for i in range(start_idx, len(lines_list)):
            m = rx.search(lines_list[i])
            if m:
                return i, m
        if proc is not None and proc.poll() is not None:
            time.sleep(0.2)
            for i in range(start_idx, len(lines_list)):
                m = rx.search(lines_list[i])
                if m:
                    return i, m
            return None, None
        time.sleep(0.15)
    return None, None


def inspect_binary(shade_exe: str) -> dict[str, Any]:
    """Run `--version`, `status`, `probe`, and `lookup 1.1.1.1` against `shade_exe`."""
    checks: list[dict[str, str]] = []
    meta: dict[str, Any] = {"shade_exe": shade_exe}
    for sub, args in [
        ("version", ["--version"]),
        ("status", ["status"]),
        ("probe", ["probe"]),
        ("lookup_1_1_1_1", ["lookup", "1.1.1.1"]),
    ]:
        try:
            res = subprocess.run(
                [shade_exe, *args],
                capture_output=True,
                text=True,
                timeout=20,
                encoding="utf-8",
                errors="replace",
            )
            out = _strip_ansi(res.stdout + res.stderr).strip()
            last_line = out.splitlines()[-1] if out else ""
            checks.append(_check(sub, res.returncode == 0, f"rc={res.returncode} | {last_line[:160]}"))
            if sub == "version":
                meta["version"] = out
        except Exception as exc:
            checks.append(_check(sub, False, str(exc)))
    return _result(checks, meta)


def audit_socks5_gateway(shade_exe: str) -> dict[str, Any]:
    """Run 10 live RFC 1928 anti-leak checks against `shade gateway --port 0`."""
    checks: list[dict[str, str]] = []
    proc = subprocess.Popen(
        [shade_exe, "gateway", "--port", "0"],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        stdin=subprocess.DEVNULL,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    lines: list[str] = []
    threading.Thread(target=_run_reader, args=(proc, lines), daemon=True).start()
    try:
        _, m = _wait_for_match(lines, r"socks5h://127\.0\.0\.1:(\d+)", timeout=15.0, proc=proc)
        if not m:
            checks.append(_check("gateway_startup", False, f"no socks5h line; output={lines[:8]}"))
            return _result(checks)
        gw_port = int(m.group(1))
        checks.append(_check("gateway_startup", True, f"socks5h://127.0.0.1:{gw_port}"))

        cases = [
            ("reject_udp_associate", 0x03, 0x01, socket.inet_aton("0.0.0.0"), 0, 0x07),
            ("reject_bind", 0x02, 0x01, socket.inet_aton("0.0.0.0"), 0, 0x07),
            ("block_loopback", 0x01, 0x01, socket.inet_aton("127.0.0.1"), 80, 0x02),
            ("block_rfc1918_192", 0x01, 0x01, socket.inet_aton("192.168.1.1"), 80, 0x02),
            ("block_rfc1918_10", 0x01, 0x01, socket.inet_aton("10.0.0.1"), 80, 0x02),
            ("block_localhost", 0x01, 0x03, bytes([9]) + b"localhost", 80, 0x02),
            ("block_dot_local", 0x01, 0x03, bytes([13]) + b"printer.local", 80, 0x02),
            ("block_ipv6", 0x01, 0x04, socket.inet_pton(socket.AF_INET6, "2606:4700::1111"), 443, 0x02),
            ("block_mozilla_noise", 0x01, 0x03, bytes([37]) + b"firefox.settings.services.mozilla.com", 443, 0x02),
            ("allow_api_ip_sb_doh", 0x01, 0x03, bytes([9]) + b"api.ip.sb", 443, 0x00),
        ]
        for label, cmd, atyp, addr, dport, expected in cases:
            try:
                rep = _socks5_request(gw_port, cmd, atyp, addr, dport, timeout=12.0)
                checks.append(_check(label, rep == expected, f"REP=0x{rep:02x} (expected 0x{expected:02x})"))
            except Exception as exc:
                checks.append(_check(label, False, str(exc)))
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
    return _result(checks)


def _handle_dummy_socks5(conn: socket.socket, logged: list[str]) -> None:
    try:
        conn.settimeout(2.0)
        hdr = conn.recv(2)
        if len(hdr) < 2 or hdr[0] != 0x05:
            return
        if hdr[1] > 0:
            conn.recv(hdr[1])
        conn.sendall(b"\x05\x00")
        req = conn.recv(4)
        if len(req) < 4 or req[0] != 0x05:
            return
        atyp = req[3]
        if atyp == 0x01:
            addr = socket.inet_ntoa(conn.recv(4))
        elif atyp == 0x03:
            dlen = conn.recv(1)[0]
            addr = conn.recv(dlen).decode("utf-8", errors="replace")
        elif atyp == 0x04:
            addr = socket.inet_ntop(socket.AF_INET6, conn.recv(16))
        else:
            addr = f"atyp={atyp}"
        port = int.from_bytes(conn.recv(2), "big")
        logged.append(f"{addr}:{port}")
        conn.sendall(b"\x05\x02\x00\x01\x00\x00\x00\x00\x00\x00")
    except Exception:
        pass
    finally:
        try:
            conn.close()
        except Exception:
            pass


def _kill_process_tree(proc: subprocess.Popen[Any]) -> None:
    if proc.poll() is not None:
        return
    if os.name == "nt":
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    else:
        try:
            os.killpg(os.getpgid(proc.pid), signal.SIGTERM)
        except OSError:
            proc.terminate()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.kill()


def _remove_dir_retries(path: pathlib.Path) -> bool:
    for _ in range(15):
        if not path.exists():
            return True
        try:
            shutil.rmtree(path)
            return True
        except OSError:
            time.sleep(0.15)
    return not path.exists()


def run_stealth_audit(
    firefox_exe: str,
    expected_tz: str = "Europe/Berlin",
    expected_locale: str = "en-US",
    prefs_rs_path: str | None = None,
    timeout: float = 20.0,
) -> dict[str, Any]:
    """Launch headless Firefox with production `user.js` against the offline stealth harness."""
    harness_mod = _load_harness_module()
    harness = harness_mod.StealthHarnessServer(port=0)
    harness.start()

    logged: list[str] = []
    stop_flag = threading.Event()
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.bind(("127.0.0.1", 0))
    srv.listen(64)
    srv.settimeout(0.5)
    socks_port = srv.getsockname()[1]

    def accept_loop() -> None:
        while not stop_flag.is_set():
            try:
                c, _ = srv.accept()
                threading.Thread(target=_handle_dummy_socks5, args=(c, logged), daemon=True).start()
            except socket.timeout:
                continue
            except OSError:
                break

    threading.Thread(target=accept_loop, daemon=True).start()

    tmp_dir = pathlib.Path(tempfile.mkdtemp(prefix="shade-stealth-qa-"))
    proc: subprocess.Popen[Any] | None = None
    report: dict[str, Any] | None = None
    cleaned = False
    try:
        user_js = extract_user_js_from_prefs_rs(
            prefs_rs_path or PREFS_RS_DEFAULT,
            socks_port=socks_port,
            no_proxies_on=f"127.0.0.1:{harness.port}",
            locale=expected_locale,
            accept_language=f"{expected_locale},en-US;q=0.8,en;q=0.7",
        )
        (tmp_dir / "user.js").write_text(user_js, encoding="utf-8")

        env = os.environ.copy()
        env["TZ"] = expected_tz
        env["MOZ_CRASHREPORTER_DISABLE"] = "1"
        env["MOZ_NO_REMOTE"] = "1"

        popen_kwargs: dict[str, Any] = {
            "stdout": subprocess.DEVNULL,
            "stderr": subprocess.DEVNULL,
            "stdin": subprocess.DEVNULL,
            "env": env,
        }
        if os.name != "nt":
            popen_kwargs["start_new_session"] = True

        cmd = [
            firefox_exe,
            "-headless",
            "-no-remote",
            "-wait-for-browser",
            "-profile",
            str(tmp_dir),
            harness.url(
                expected_tz=expected_tz,
                expected_locale=expected_locale,
                allow_utc=(os.name == "nt"),
            ),
        ]
        proc = subprocess.Popen(cmd, **popen_kwargs)
        report = harness.wait_for_report(timeout=timeout)
    finally:
        if proc is not None:
            _kill_process_tree(proc)
        stop_flag.set()
        srv.close()
        harness.stop()
        cleaned = _remove_dir_retries(tmp_dir)

    checks: list[dict[str, str]] = []
    meta: dict[str, Any] = {"firefox_exe": firefox_exe, "expected_tz": expected_tz, "expected_locale": expected_locale}
    if report is None:
        checks.append(_check("harness_report_received", False, f"timed out after {timeout}s waiting for browser POST /report"))
    else:
        for item in report.get("checks", []):
            checks.append({
                "name": str(item.get("name", "unknown")),
                "status": str(item.get("status", "FAIL")),
                "detail": str(item.get("detail", "")),
            })
        meta["browser"] = report.get("meta", {})

    counts = collections.Counter(logged)
    non_mozilla = [
        f"{cnt}x {hp}"
        for hp, cnt in counts.most_common()
        if hp.rsplit(":", 1)[0].lower() not in MOZILLA_NOISE_HOSTS
    ]
    mozilla_count = sum(
        cnt for hp, cnt in counts.items() if hp.rsplit(":", 1)[0].lower() in MOZILLA_NOISE_HOSTS
    )
    checks.append(
        _check(
            "no_unexpected_outbound",
            len(non_mozilla) == 0,
            f"unexpected={non_mozilla}, sinkholed_mozilla={mozilla_count}",
        )
    )
    checks.append(_check("temp_profile_cleaned", cleaned, f"removed={cleaned}"))
    return _result(checks, meta)


def run_full_audit(
    shade_exe: str | None = None,
    firefox_exe: str | None = None,
    expected_tz: str = "Europe/Berlin",
    expected_locale: str = "en-US",
) -> dict[str, Any]:
    """Run all applicable QA suites and return a unified scorecard."""
    sections: dict[str, Any] = {}
    all_checks: list[dict[str, str]] = []
    if shade_exe and pathlib.Path(shade_exe).is_file():
        for key, fn in [
            ("binary", inspect_binary),
            ("socks5_gateway", audit_socks5_gateway),
        ]:
            res = fn(shade_exe)
            sections[key] = res
            for c in res["checks"]:
                all_checks.append({**c, "name": f"{key}.{c['name']}"})
    if firefox_exe and pathlib.Path(firefox_exe).is_file():
        res = run_stealth_audit(firefox_exe, expected_tz=expected_tz, expected_locale=expected_locale)
        sections["stealth"] = res
        for c in res["checks"]:
            all_checks.append({**c, "name": f"stealth.{c['name']}"})
    zt = verify_zero_trace()
    sections["zero_trace"] = zt
    for c in zt["checks"]:
        all_checks.append({**c, "name": f"zero_trace.{c['name']}"})
    return _result(all_checks, {"sections": list(sections.keys())})


def _print_result(res: dict[str, Any], as_json: bool) -> None:
    if as_json:
        print(json.dumps(res, indent=2))
        return
    print(f"SUMMARY: {res['summary']}")
    for c in res["checks"]:
        print(f"  [{c['status']}] {c['name']}: {c['detail']}")


def main() -> int:
    parser = argparse.ArgumentParser(description="S·H·A·D·E QA Audit Engine")
    parser.add_argument("--shade", default="", help="Path to shade binary")
    parser.add_argument("--firefox", default="", help="Path to portable Firefox/Gecko binary")
    parser.add_argument("--expected-tz", default="Europe/Berlin")
    parser.add_argument("--expected-locale", default="en-US")
    parser.add_argument("--stealth-only", action="store_true")
    parser.add_argument("--zero-trace-only", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()

    if args.zero_trace_only:
        res = verify_zero_trace()
    elif args.stealth_only:
        if not args.firefox:
            print("ERROR: --stealth-only requires --firefox <path>", file=sys.stderr)
            return 2
        res = run_stealth_audit(args.firefox, expected_tz=args.expected_tz, expected_locale=args.expected_locale)
    else:
        res = run_full_audit(
            shade_exe=args.shade or None,
            firefox_exe=args.firefox or None,
            expected_tz=args.expected_tz,
            expected_locale=args.expected_locale,
        )
    _print_result(res, as_json=args.json)
    return 0 if res["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
