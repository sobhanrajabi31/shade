import importlib.util
import json
import pathlib
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[3]
HARNESS_SERVER = REPO_ROOT / "tools" / "stealth-harness" / "server.py"
QA_DIR = REPO_ROOT / "tools" / "shade-qa-mcp"
sys.path.insert(0, str(QA_DIR))

import audit  # noqa: E402


def _load_harness():
    spec = importlib.util.spec_from_file_location("shade_harness_test", HARNESS_SERVER)
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _raw_http(port: int, method: str, path: str, headers: dict[str, str], body: bytes = b"") -> str:
    lines = [f"{method} {path} HTTP/1.1"]
    for k, v in headers.items():
        lines.append(f"{k}: {v}")
    if body:
        lines.append(f"Content-Length: {len(body)}")
    lines.append("Connection: close")
    raw = ("\r\n".join(lines) + "\r\n\r\n").encode("utf-8") + body
    with socket.create_connection(("127.0.0.1", port), timeout=3.0) as s:
        s.sendall(raw)
        chunks = []
        while True:
            data = s.recv(4096)
            if not data:
                break
            chunks.append(data)
    return b"".join(chunks).decode("utf-8", errors="replace")


class TestStealthHarnessAndMcp(unittest.TestCase):
    def test_harness_serves_html_and_enforces_token_and_origin(self):
        mod = _load_harness()
        srv = mod.StealthHarnessServer(port=0)
        srv.start()
        try:
            port = srv.port
            r_get = _raw_http(port, "GET", "/", {"Host": f"127.0.0.1:{port}"})
            self.assertTrue(r_get.startswith("HTTP/1.1 200"))
            self.assertIn("worker-src blob:", r_get)
            self.assertIn("S·H·A·D·E Stealth Audit Harness", r_get)

            r_hdr = _raw_http(
                port,
                "GET",
                "/headers",
                {
                    "Host": f"127.0.0.1:{port}",
                    "User-Agent": "TestGecko/153",
                    "Accept-Language": "en-US,en;q=0.9",
                },
            )
            self.assertTrue(r_hdr.startswith("HTTP/1.1 200"))
            hdr_body = json.loads(r_hdr.split("\r\n\r\n", 1)[1])
            self.assertEqual(hdr_body["user_agent"], "TestGecko/153")
            self.assertEqual(hdr_body["accept_language"], "en-US,en;q=0.9")

            payload = json.dumps({"ok": True, "checks": []}).encode("utf-8")
            self.assertTrue(
                _raw_http(port, "POST", "/report", {"Host": f"127.0.0.1:{port}"}, payload).startswith("HTTP/1.1 403")
            )
            self.assertTrue(
                _raw_http(
                    port,
                    "POST",
                    "/report",
                    {"Host": f"127.0.0.1:{port}", "X-Shade-Token": "wrong"},
                    payload,
                ).startswith("HTTP/1.1 403")
            )
            self.assertTrue(
                _raw_http(
                    port,
                    "POST",
                    "/report",
                    {"Host": "evil.example", "X-Shade-Token": srv.token},
                    payload,
                ).startswith("HTTP/1.1 403")
            )
            self.assertTrue(
                _raw_http(
                    port,
                    "POST",
                    "/report",
                    {
                        "Host": f"127.0.0.1:{port}",
                        "Origin": "https://evil.example",
                        "X-Shade-Token": srv.token,
                    },
                    payload,
                ).startswith("HTTP/1.1 403")
            )

            r_ok = _raw_http(
                port,
                "POST",
                "/report",
                {
                    "Host": f"127.0.0.1:{port}",
                    "Origin": f"http://127.0.0.1:{port}",
                    "X-Shade-Token": srv.token,
                    "Content-Type": "application/json",
                },
                payload,
            )
            self.assertTrue(r_ok.startswith("HTTP/1.1 200"))
            self.assertEqual(srv.wait_for_report(timeout=2.0), {"ok": True, "checks": []})
        finally:
            srv.stop()

    def test_extract_user_js_from_prefs_rs(self):
        ujs = audit.extract_user_js_from_prefs_rs(socks_port=23456, no_proxies_on="127.0.0.1:9999")
        self.assertIn('user_pref("network.proxy.socks_port", 23456);', ujs)
        self.assertIn('user_pref("network.proxy.no_proxies_on", "127.0.0.1:9999");', ujs)
        self.assertIn('user_pref("media.peerconnection.enabled", false);', ujs)
        self.assertIn('user_pref("privacy.fingerprintingProtection", true);', ujs)
        self.assertIn('user_pref("privacy.spoof_english", 2);', ujs)
        self.assertIn('user_pref("layout.css.font-visibility.private", 1);', ujs)
        self.assertIn('user_pref("webgl.enable-debug-renderer-info", false);', ujs)
        self.assertIn('user_pref("security.OCSP.enabled", 0);', ujs)

    def test_verify_zero_trace_detects_and_clears(self):
        tmp = pathlib.Path(tempfile.mkdtemp(prefix="shade-zt-test-"))
        try:
            self.assertTrue(audit.verify_zero_trace(str(tmp))["ok"])
            (tmp / "shade-session-abc123").mkdir()
            self.assertFalse(audit.verify_zero_trace(str(tmp))["ok"])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_mcp_stdio_initialize_list_and_call(self):
        proc = subprocess.Popen(
            [sys.executable, str(QA_DIR / "server.py")],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        try:
            msgs = [
                {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
                {"jsonrpc": "2.0", "method": "notifications/initialized"},
                {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
                {
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {"name": "verify_zero_trace", "arguments": {}},
                },
                {
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {"name": "no_such_tool", "arguments": {}},
                },
            ]
            assert proc.stdin and proc.stdout
            for m in msgs:
                proc.stdin.write(json.dumps(m) + "\n")
            proc.stdin.flush()
            proc.stdin.close()

            replies = [json.loads(line) for line in proc.stdout if line.strip()]
            self.assertEqual(len(replies), 4)
            self.assertEqual(replies[0]["result"]["serverInfo"]["name"], "shade-qa-mcp")
            names = {t["name"] for t in replies[1]["result"]["tools"]}
            self.assertEqual(
                names,
                {
                    "inspect_binary",
                    "audit_socks5_gateway",
                    "run_stealth_audit",
                    "verify_zero_trace",
                    "extract_user_js",
                    "run_full_audit",
                },
            )
            self.assertFalse(replies[2]["result"]["isError"])
            self.assertIn("error", replies[3])
        finally:
            proc.terminate()
            proc.wait(timeout=5)


if __name__ == "__main__":
    unittest.main()
