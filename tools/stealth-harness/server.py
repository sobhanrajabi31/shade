#!/usr/bin/env python3
"""Offline localhost Stealth & Leak Audit Harness server (Python stdlib only)."""

from __future__ import annotations

import argparse
import hmac
import json
import pathlib
import secrets
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

HERE = pathlib.Path(__file__).resolve().parent
INDEX_HTML = (HERE / "index.html").read_text(encoding="utf-8")
MAX_BODY_BYTES = 65536


class StealthHarnessServer:
    """Token-locked localhost HTTP server serving the offline stealth audit page."""

    def __init__(self, port: int = 0) -> None:
        self.token = secrets.token_hex(16)
        self._report_event = threading.Event()
        self._report_lock = threading.Lock()
        self._report: dict[str, Any] | None = None

        parent = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
                return

            def _send(self, code: int, content_type: str, body: bytes) -> None:
                self.send_response(code)
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Cache-Control", "no-store, max-age=0")
                self.send_header("X-Frame-Options", "DENY")
                self.send_header("Referrer-Policy", "no-referrer")
                self.send_header("Connection", "close")
                self.send_header(
                    "Content-Security-Policy",
                    "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; "
                    "connect-src 'self'; worker-src blob:",
                )
                self.end_headers()
                self.wfile.write(body)

            def _check_host_and_origin(self) -> bool:
                expected_host = f"127.0.0.1:{parent.port}"
                host = self.headers.get("Host", "")
                if host.lower() != expected_host.lower():
                    return False
                origin = self.headers.get("Origin")
                if origin is not None and origin.lower() != f"http://{expected_host}".lower():
                    return False
                return True

            def _check_token(self, query: str) -> bool:
                hdr_tok = self.headers.get("X-Shade-Token", "")
                if not hdr_tok:
                    qs = urllib.parse.parse_qs(query)
                    hdr_tok = (qs.get("token") or [""])[0]
                return bool(hdr_tok) and hmac.compare_digest(hdr_tok, parent.token)

            def do_GET(self) -> None:  # noqa: N802
                parsed = urllib.parse.urlsplit(self.path)
                if not self._check_host_and_origin():
                    self._send(403, "text/plain; charset=utf-8", b"Forbidden")
                    return
                if parsed.path in ("/", "/index.html"):
                    self._send(200, "text/html; charset=utf-8", INDEX_HTML.encode("utf-8"))
                    return
                if parsed.path == "/headers":
                    data = {
                        "user_agent": self.headers.get("User-Agent", ""),
                        "accept_language": self.headers.get("Accept-Language", ""),
                        "sec_ch_ua": self.headers.get("Sec-CH-UA", ""),
                        "dnt": self.headers.get("DNT", ""),
                        "sec_gpc": self.headers.get("Sec-GPC", ""),
                    }
                    self._send(200, "application/json", json.dumps(data).encode("utf-8"))
                    return
                self._send(404, "text/plain; charset=utf-8", b"Not Found")

            def do_POST(self) -> None:  # noqa: N802
                parsed = urllib.parse.urlsplit(self.path)
                if parsed.path != "/report":
                    self._send(404, "text/plain; charset=utf-8", b"Not Found")
                    return
                if not self._check_host_and_origin() or not self._check_token(parsed.query):
                    self._send(403, "text/plain; charset=utf-8", b"Forbidden")
                    return
                try:
                    length = int(self.headers.get("Content-Length", "0"))
                except ValueError:
                    self._send(400, "text/plain; charset=utf-8", b"Bad Content-Length")
                    return
                if length <= 0 or length > MAX_BODY_BYTES:
                    self._send(413, "text/plain; charset=utf-8", b"Payload Too Large")
                    return
                raw = self.rfile.read(length)
                try:
                    payload = json.loads(raw.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError):
                    self._send(400, "text/plain; charset=utf-8", b"Invalid JSON")
                    return
                if not isinstance(payload, dict):
                    self._send(400, "text/plain; charset=utf-8", b"Expected JSON Object")
                    return
                with parent._report_lock:
                    parent._report = payload
                    parent._report_event.set()
                self._send(200, "application/json", b'{"ok":true}')

        self._httpd = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        self.port: int = self._httpd.server_address[1]
        self._thread = threading.Thread(target=self._httpd.serve_forever, daemon=True)

    def start(self) -> None:
        self._thread.start()

    def stop(self) -> None:
        self._httpd.shutdown()
        self._httpd.server_close()
        self._thread.join(timeout=2.0)

    def url(self, expected_tz: str = "", expected_locale: str = "", allow_utc: bool = False) -> str:
        params = {"token": self.token}
        if expected_tz:
            params["expected_tz"] = expected_tz
        if expected_locale:
            params["expected_locale"] = expected_locale
        if allow_utc:
            params["allow_utc"] = "1"
        return f"http://127.0.0.1:{self.port}/?{urllib.parse.urlencode(params)}"

    def wait_for_report(self, timeout: float = 20.0) -> dict[str, Any] | None:
        if not self._report_event.wait(timeout=timeout):
            return None
        with self._report_lock:
            return self._report


def main() -> int:
    parser = argparse.ArgumentParser(description="Run offline S·H·A·D·E stealth audit harness")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--expected-tz", default="")
    parser.add_argument("--expected-locale", default="")
    args = parser.parse_args()

    srv = StealthHarnessServer(port=args.port)
    srv.start()
    print(f"Stealth harness listening: {srv.url(args.expected_tz, args.expected_locale)}", flush=True)
    try:
        report = srv.wait_for_report(timeout=300.0)
        if report is not None:
            print(json.dumps(report, indent=2))
    except KeyboardInterrupt:
        pass
    finally:
        srv.stop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
