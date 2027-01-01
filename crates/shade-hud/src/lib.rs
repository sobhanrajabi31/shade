//! Token-authenticated localhost Ghost HUD & Kill-Switch control server (`std`-only).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shade_core::KillSwitchState;
use shade_net::KillSwitch;

const ACTION_NONE: u8 = 0;
const ACTION_BURN: u8 = 1;
const ACTION_CLOSE: u8 = 2;

/// Control action triggered by the user from the Ghost HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudAction {
    /// Terminate browser, zero-wipe ephemeral profile, and launch a fresh session.
    BurnAndRelaunch,
    /// Terminate browser, zero-wipe ephemeral profile, and return to console.
    ShutdownSession,
}

/// Static session metadata displayed on the live Ghost HUD.
#[derive(Debug, Clone)]
pub struct HudSessionInfo {
    pub egress_ip: String,
    pub location: String,
    pub timezone: String,
    pub locale: String,
    pub ks_policy: String,
    pub webrtc_label: String,
    pub gateway_port: u16,
    pub session_id: String,
    pub version: String,
}

fn next_u64(state: &mut u64) -> u64 {
    let mut x = if *state == 0 {
        0x9e37_79b9_7f4a_7c15
    } else {
        *state
    };
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Generate a 32-hex-char (128-bit) ephemeral per-session token purely in RAM.
pub fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5a5a_a5a5);
    let pid = std::process::id() as u64;
    let marker = 0u8;
    let stack = &marker as *const u8 as usize as u64;
    let mut s1 = nanos ^ (pid.rotate_left(17)) ^ stack;
    let mut s2 = nanos.wrapping_mul(0x517c_c1b7_2722_0a95) ^ stack.rotate_right(11);
    let a = next_u64(&mut s1);
    let b = next_u64(&mut s2);
    format!("{a:016x}{b:016x}")
}

/// Constant-time byte comparison for HUD token verification.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Localhost Ghost HUD HTTP server bound to `127.0.0.1:0`.
pub struct HudServer;

impl HudServer {
    pub fn start(info: HudSessionInfo, ks: KillSwitch) -> std::io::Result<HudHandle> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let token = generate_token();
        let stopped = Arc::new(AtomicBool::new(false));
        let action = Arc::new(AtomicU8::new(ACTION_NONE));

        let stopped_bg = Arc::clone(&stopped);
        let action_bg = Arc::clone(&action);
        let token_bg = token.clone();
        let info_bg = Arc::new(info);

        let thread = thread::spawn(move || {
            for incoming in listener.incoming() {
                if stopped_bg.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = incoming else {
                    continue;
                };
                let _ = stream.set_nodelay(true);
                let _ = handle_conn(stream, port, &token_bg, &info_bg, &ks, &action_bg);
            }
        });

        Ok(HudHandle {
            port,
            token,
            stopped,
            action,
            thread: Some(thread),
        })
    }
}

/// Running handle for the localhost Ghost HUD server.
pub struct HudHandle {
    port: u16,
    token: String,
    stopped: Arc<AtomicBool>,
    action: Arc<AtomicU8>,
    thread: Option<JoinHandle<()>>,
}

impl HudHandle {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn start_url(&self) -> String {
        format!("http://127.0.0.1:{}/?token={}", self.port, self.token)
    }

    pub fn killswitch_url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/killswitch?token={}",
            self.port, self.token
        )
    }

    pub fn take_action(&self) -> Option<HudAction> {
        match self.action.swap(ACTION_NONE, Ordering::AcqRel) {
            ACTION_BURN => Some(HudAction::BurnAndRelaunch),
            ACTION_CLOSE => Some(HudAction::ShutdownSession),
            _ => None,
        }
    }

    pub fn shutdown(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(
            &format!("127.0.0.1:{}", self.port).parse().unwrap(),
            Duration::from_millis(120),
        );
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HudHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> std::io::Result<()> {
    let bytes = body.as_bytes();
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store, max-age=0\r\n\
         X-Frame-Options: DENY\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'\r\n\
         Connection: close\r\n\r\n",
        bytes.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(bytes)?;
    stream.flush()
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

fn handle_conn(
    mut stream: TcpStream,
    port: u16,
    expected_token: &str,
    info: &HudSessionInfo,
    ks: &KillSwitch,
    action: &AtomicU8,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return write_response(&mut stream, "400 Bad Request", "text/plain", "Bad Request");
    }
    let method = parts[0];
    let target = parts[1];
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let expected_host = format!("127.0.0.1:{port}");
    let expected_origin = format!("http://127.0.0.1:{port}");
    let mut host_ok = false;
    let mut origin_ok = true;
    let mut header_token: Option<String> = None;
    let mut content_len = 0usize;

    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "host" => host_ok = val.eq_ignore_ascii_case(&expected_host),
                "origin" => origin_ok = val.eq_ignore_ascii_case(&expected_origin),
                "x-shade-token" => header_token = Some(val.to_string()),
                "content-length" => content_len = val.parse().unwrap_or(0).min(4096),
                _ => {}
            }
        }
    }

    if content_len > 0 {
        let mut discard = vec![0u8; content_len];
        let _ = reader.read_exact(&mut discard);
    }

    if !host_ok || !origin_ok {
        return write_response(&mut stream, "403 Forbidden", "text/plain", "Forbidden");
    }

    let provided = header_token
        .as_deref()
        .or_else(|| query_param(query, "token"))
        .unwrap_or("");
    if !ct_eq(provided.as_bytes(), expected_token.as_bytes()) {
        return write_response(&mut stream, "403 Forbidden", "text/plain", "Unauthorized");
    }

    match (method, path) {
        ("GET", "/") => {
            let body = render_hud_html(info, expected_token);
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", &body)
        }
        ("GET", "/killswitch") => {
            let body = render_killswitch_html(info, expected_token);
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", &body)
        }
        ("GET", "/about") => {
            let body = render_about_html(info, expected_token);
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", &body)
        }
        ("GET", "/api/update/status") => {
            let floor = shade_updater_core::MIN_ROLLBACK_VERSION;
            let body = format!(
                "{{\"state\":\"idle\",\"version\":{},\"rollback_floor\":{},\"repo\":{}}}",
                json_escape(&info.version),
                json_escape(&format!("v{floor}")),
                json_escape(shade_updater_core::REPO_SLUG),
            );
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("GET", "/api/status") => {
            let (state_str, reason) = match ks.state() {
                KillSwitchState::Open => ("open", String::new()),
                KillSwitchState::Armed => ("armed", "Initializing".to_string()),
                KillSwitchState::Tripped { reason } => ("frozen", reason),
            };
            let body = format!(
                concat!(
                    "{{",
                    "\"state\":{st},",
                    "\"reason\":{rsn},",
                    "\"blocked\":{blk},",
                    "\"egress_ip\":{ip},",
                    "\"location\":{loc},",
                    "\"timezone\":{tz},",
                    "\"locale\":{locale},",
                    "\"ks_policy\":{ksp},",
                    "\"gateway_port\":{port}",
                    "}}"
                ),
                st = json_escape(state_str),
                rsn = json_escape(&reason),
                blk = ks.blocked_count(),
                ip = json_escape(&info.egress_ip),
                loc = json_escape(&info.location),
                tz = json_escape(&info.timezone),
                locale = json_escape(&info.locale),
                ksp = json_escape(&info.ks_policy),
                port = info.gateway_port,
            );
            write_response(&mut stream, "200 OK", "application/json", &body)
        }
        ("POST", "/api/burn") => {
            action.store(ACTION_BURN, Ordering::Release);
            write_response(
                &mut stream,
                "200 OK",
                "application/json",
                "{\"ok\":true,\"action\":\"burn\"}",
            )
        }
        ("POST", "/api/close") => {
            action.store(ACTION_CLOSE, Ordering::Release);
            write_response(
                &mut stream,
                "200 OK",
                "application/json",
                "{\"ok\":true,\"action\":\"close\"}",
            )
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain", "Not Found"),
    }
}

fn render_hud_html(info: &HudSessionInfo, token: &str) -> String {
    let ip = html_escape(&info.egress_ip);
    let loc = html_escape(&info.location);
    let tz = html_escape(&info.timezone);
    let locale = html_escape(&info.locale);
    let ks = html_escape(&info.ks_policy);
    let webrtc = html_escape(&info.webrtc_label);
    let sid = html_escape(&info.session_id);
    let ver = html_escape(&info.version);
    let tok = html_escape(token);
    let port = info.gateway_port;

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>S·H·A·D·E — Ghost session</title>
<style>
  :root {{
    color-scheme: dark;
    --bg: #070b11;
    --surface: #0d131d;
    --line: #1c2636;
    --ink: #e4ebf5;
    --muted: #7f91ab;
    --accent: #38bdf8;
    --ok: #34d399;
    --danger: #fb7185;
  }}
  * {{ box-sizing: border-box; }}
  html, body {{
    margin: 0;
    padding: 0;
    min-height: 100vh;
    background: var(--bg);
    color: var(--ink);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  }}
  main {{ max-width: 700px; margin: 0 auto; padding: 11vh 28px 48px; }}
  header {{ display: flex; align-items: baseline; justify-content: space-between; gap: 16px; margin-bottom: 24px; }}
  .brand {{ font-size: 28px; font-weight: 700; letter-spacing: 0.14em; }}
  .ver {{ margin-left: 10px; font-size: 13px; color: var(--muted); }}
  .status {{ display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--ok); }}
  .status.frozen {{ color: var(--danger); }}
  .dot {{ width: 8px; height: 8px; border-radius: 50%; background: var(--ok); }}
  .status.frozen .dot {{ background: var(--danger); }}
  #ks-banner {{
    display: none;
    margin-bottom: 20px;
    padding: 12px 14px;
    border: 1px solid rgba(251, 113, 133, 0.45);
    border-radius: 10px;
    background: rgba(251, 113, 133, 0.08);
    color: var(--danger);
    font-size: 13px;
  }}
  form {{ margin-bottom: 26px; }}
  input[type="text"] {{
    width: 100%; padding: 14px 16px; background: var(--surface); color: var(--ink);
    border: 1px solid var(--line); border-radius: 10px; font-size: 15px; outline: none;
  }}
  input[type="text"]:focus {{ border-color: var(--accent); box-shadow: 0 0 0 3px rgba(56, 189, 248, 0.16); }}
  table {{ width: 100%; border-collapse: collapse; border-top: 1px solid var(--line); }}
  tr {{ border-bottom: 1px solid var(--line); }}
  th, td {{ padding: 11px 4px; text-align: left; font-size: 14px; }}
  th {{ width: 34%; font-weight: 500; color: var(--muted); }}
  td {{ font-variant-numeric: tabular-nums; }}
  .ok {{ color: var(--ok); }}
  .actions {{ display: flex; gap: 10px; margin-top: 24px; }}
  button {{
    padding: 10px 16px; border-radius: 8px; font-size: 13px; font-weight: 600;
    cursor: pointer; border: 1px solid var(--line); background: var(--surface); color: var(--ink);
  }}
  button.burn {{ border-color: rgba(251, 113, 133, 0.5); color: var(--danger); }}
  button.burn:hover {{ background: rgba(251, 113, 133, 0.12); }}
  button.close:hover {{ border-color: var(--muted); }}
  footer {{ margin-top: 22px; font-size: 12px; color: var(--muted); }}
</style>
</head>
<body>
<main>
  <header>
    <div><span class="brand">S·H·A·D·E</span><span class="ver">{ver}</span></div>
    <span id="status-pill" class="status"><span class="dot"></span><span id="status-text">Ghost session active</span></span>
  </header>

  <div id="ks-banner"></div>

  <form id="nav">
    <input id="q" type="text" placeholder="Enter a web address or search..." autofocus autocomplete="off" spellcheck="false">
  </form>

  <table>
    <tr><th>Egress IP</th><td id="v-ip" class="ok">{ip}</td></tr>
    <tr><th>Location</th><td id="v-loc">{loc}</td></tr>
    <tr><th>Timezone</th><td id="v-tz">{tz}</td></tr>
    <tr><th>Locale</th><td id="v-locale">{locale}</td></tr>
    <tr><th>Kill-Switch</th><td id="v-ks">{ks}</td></tr>
    <tr><th>WebRTC</th><td>{webrtc}</td></tr>
    <tr><th>Local gateway</th><td>127.0.0.1:{port}</td></tr>
    <tr><th>Blocked requests</th><td id="v-blocked">0</td></tr>
    <tr><th>Storage</th><td>Zero-trace (RAM / ephemeral)</td></tr>
  </table>

  <div class="actions">
    <button id="btn-burn" class="burn" type="button">Burn &amp; New Session</button>
    <button id="btn-close" class="close" type="button">Close Session</button>
    <a href="/about?token={tok}" style="margin-left:auto;align-self:center;font-size:13px;color:var(--muted);text-decoration:none;border:1px solid var(--line);padding:9px 14px;border-radius:8px;">About &amp; Updates</a>
  </div>

  <footer id="foot">Ephemeral session {sid} — wiped automatically when closed.</footer>
</main>
<script>
const TOKEN = "{tok}";
document.getElementById('nav').addEventListener('submit', function(e) {{
  e.preventDefault();
  const v = document.getElementById('q').value.trim();
  if (!v) return;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(v)) location.href = v;
  else if (/^[^\s]+\.[^\s]+/.test(v)) location.href = 'https://' + v;
  else location.href = 'https://duckduckgo.com/?q=' + encodeURIComponent(v);
}});
async function postAction(path, label) {{
  document.getElementById('foot').textContent = label;
  await fetch(path, {{ method: 'POST', headers: {{ 'X-Shade-Token': TOKEN }} }});
}}
document.getElementById('btn-burn').addEventListener('click', () => postAction('/api/burn', 'Burning identity and starting a fresh session...'));
document.getElementById('btn-close').addEventListener('click', () => postAction('/api/close', 'Closing and wiping ephemeral profile...'));
async function poll() {{
  try {{
    const r = await fetch('/api/status', {{ headers: {{ 'X-Shade-Token': TOKEN }} }});
    if (!r.ok) return;
    const d = await r.json();
    document.getElementById('v-blocked').textContent = String(d.blocked);
    const pill = document.getElementById('status-pill');
    const txt = document.getElementById('status-text');
    const banner = document.getElementById('ks-banner');
    if (d.state === 'frozen') {{
      pill.classList.add('frozen');
      txt.textContent = 'Kill-Switch frozen';
      banner.style.display = 'block';
      banner.textContent = 'Traffic frozen: ' + (d.reason || 'VPN unreachable') + ' (blocked: ' + d.blocked + ')';
    }} else {{
      pill.classList.remove('frozen');
      txt.textContent = 'Ghost session active';
      banner.style.display = 'none';
    }}
  }} catch (_) {{}}
}}
poll();
setInterval(() => {{ if (!document.hidden) poll(); }}, 1500);
document.addEventListener('visibilitychange', () => {{ if (!document.hidden) poll(); }});
</script>
</body>
</html>
"#
    )
}

fn render_about_html(info: &HudSessionInfo, token: &str) -> String {
    let ver = html_escape(&info.version);
    let loc = html_escape(&info.location);
    let tok = html_escape(token);
    let repo = shade_updater_core::REPO_SLUG;
    let floor = shade_updater_core::MIN_ROLLBACK_VERSION;

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>S·H·A·D·E — About &amp; Updates</title>
<style>
  :root {{
    color-scheme: dark;
    --bg: #06090f;
    --card: #0c111a;
    --well: #090d14;
    --line: #1b2537;
    --ink: #ecf2fa;
    --muted: #8494ad;
    --accent: #38bdf8;
    --ok: #34d399;
    --warn: #fbbf24;
  }}
  * {{ box-sizing: border-box; }}
  html, body {{
    margin: 0;
    padding: 0;
    min-height: 100vh;
    background: var(--bg);
    color: var(--ink);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  }}
  main {{ max-width: 580px; margin: 0 auto; padding: 36px 20px 56px; }}
  .topbar {{ display: flex; align-items: center; justify-content: space-between; margin-bottom: 18px; }}
  h1 {{ margin: 0; font-size: 26px; font-weight: 600; letter-spacing: -0.02em; }}
  .back {{ color: var(--muted); text-decoration: none; font-size: 13px; border: 1px solid var(--line); padding: 7px 12px; border-radius: 8px; background: var(--card); }}
  .back:hover {{ color: var(--ink); border-color: #2c3b57; }}
  .card {{
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 28px 26px 22px;
  }}
  .hero {{ text-align: center; padding-bottom: 24px; border-bottom: 1px solid var(--line); }}
  .emblem {{
    width: 56px; height: 56px; margin: 0 auto 14px; border-radius: 14px;
    background: linear-gradient(145deg, #101929, #090e17);
    border: 1px solid var(--line);
    display: flex; align-items: center; justify-content: center;
  }}
  .brand {{ font-size: 22px; font-weight: 700; letter-spacing: 0.16em; margin-bottom: 6px; }}
  .tagline {{ margin: 0; font-size: 13px; color: var(--muted); }}
  .row {{
    display: flex; align-items: center; justify-content: space-between; gap: 16px;
    padding: 16px 0; border-bottom: 1px solid var(--line);
  }}
  .row:last-child {{ border-bottom: none; padding-bottom: 4px; }}
  .label {{ font-size: 14px; font-weight: 500; }}
  .sub {{ font-size: 12px; color: var(--muted); margin-top: 3px; }}
  .val {{ font-size: 13px; color: var(--muted); font-variant-numeric: tabular-nums; text-align: right; }}
  .seg {{
    display: inline-flex; padding: 3px; border-radius: 10px;
    background: var(--well); border: 1px solid var(--line);
  }}
  .seg button {{
    border: none; background: transparent; color: var(--muted);
    padding: 6px 14px; border-radius: 7px; font-size: 12px; font-weight: 600; cursor: pointer;
    transition: background 140ms ease, color 140ms ease;
  }}
  .seg button.active {{ background: #192438; color: var(--ink); }}
  .update-box {{
    margin: 14px 0 6px; padding: 14px 16px; border-radius: 12px;
    background: var(--well); border: 1px solid var(--line);
    display: flex; align-items: center; justify-content: space-between; gap: 14px;
  }}
  .status-line {{ display: flex; align-items: center; gap: 8px; font-size: 14px; font-weight: 600; font-variant-numeric: tabular-nums; }}
  .dot {{ width: 8px; height: 8px; border-radius: 50%; background: var(--ok); }}
  .dot.pre {{ background: var(--warn); }}
  .btn {{
    border: 1px solid #2a3952; background: #131b29; color: var(--ink);
    padding: 8px 16px; border-radius: 9px; font-size: 13px; font-weight: 600;
    cursor: pointer; text-decoration: none; white-space: nowrap;
  }}
  .btn:hover {{ border-color: var(--accent); }}
  .bar {{ height: 4px; border-radius: 99px; background: #162033; margin-top: 10px; overflow: hidden; display: none; }}
  .bar > span {{ display: block; height: 100%; width: 0%; background: var(--accent); transition: width 150ms ease; }}
</style>
</head>
<body>
<main>
  <div class="topbar">
    <h1>About</h1>
    <a class="back" href="/?token={tok}">Back to session</a>
  </div>
  <section class="card">
    <div class="hero">
      <div class="emblem">
        <svg width="28" height="28" viewBox="0 0 28 28" fill="none" aria-hidden="true">
          <path d="M14 2.5L24.5 8.5V19.5L14 25.5L3.5 19.5V8.5L14 2.5Z" stroke="#38bdf8" stroke-width="1.8"/>
          <path d="M14 7.5L19.5 14L14 20.5L8.5 14L14 7.5Z" fill="#34d399" fill-opacity="0.9"/>
        </svg>
      </div>
      <div class="brand">S·H·A·D·E</div>
      <p class="tagline">Zero-trace, IP-matched Ghost Browser. No telemetry.</p>
    </div>

    <div class="row">
      <div class="label">App version</div>
      <div class="val">{ver}</div>
    </div>

    <div class="row">
      <div class="label">Session region</div>
      <div class="val">{loc}</div>
    </div>

    <div style="padding:16px 0 12px;border-bottom:1px solid var(--line);">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;">
        <div class="label">Updates</div>
        <div class="seg" role="tablist" aria-label="Update channel">
          <button id="ch-off" class="active" type="button">Official</button>
          <button id="ch-pre" type="button">Pre-release</button>
        </div>
      </div>
      <div class="update-box">
        <div>
          <div class="status-line"><span id="u-dot" class="dot"></span><span id="u-title">Up to date</span></div>
          <div id="u-sub" class="sub">Ed25519 verified · rollback floor v{floor}</div>
          <div id="u-bar" class="bar"><span id="u-fill"></span></div>
        </div>
        <button id="u-btn" class="btn" type="button">Check again</button>
      </div>
    </div>

    <div class="row">
      <div>
        <div class="label">Browser engine</div>
        <div class="sub">Pinned portable Firefox ESR (core/ preserved on update)</div>
      </div>
      <div class="val">Local</div>
    </div>

    <div class="row">
      <div>
        <div class="label">Source code</div>
        <div class="sub">https://github.com/{repo}</div>
      </div>
      <a class="btn" href="https://github.com/{repo}" target="_blank" rel="noreferrer">GitHub</a>
    </div>

    <div class="row">
      <div>
        <div class="label">Session mode</div>
        <div class="sub">Ephemeral RAM / temp profile wiped on exit</div>
      </div>
      <div class="val">Zero-Trace</div>
    </div>
  </section>
</main>
<script>
const TOKEN = "{tok}";
let channel = "official";
const btnOff = document.getElementById("ch-off");
const btnPre = document.getElementById("ch-pre");
const uDot = document.getElementById("u-dot");
const uTitle = document.getElementById("u-title");
const uSub = document.getElementById("u-sub");
const uBtn = document.getElementById("u-btn");

function setChannel(ch) {{
  channel = ch;
  btnOff.classList.toggle("active", ch === "official");
  btnPre.classList.toggle("active", ch === "prerelease");
  uDot.classList.toggle("pre", ch === "prerelease");
  uSub.textContent = ch === "official"
    ? "Latest stable release channel · rollback floor v{floor}"
    : "Test pre-release channel · Ed25519 signed";
}}
btnOff.addEventListener("click", () => setChannel("official"));
btnPre.addEventListener("click", () => setChannel("prerelease"));
uBtn.addEventListener("click", async () => {{
  uTitle.textContent = "Checking...";
  try {{
    const r = await fetch("/api/update/status", {{ headers: {{ "X-Shade-Token": TOKEN }} }});
    if (r.ok) {{
      const d = await r.json();
      uTitle.textContent = d.version || "Up to date";
      uSub.textContent = "Rollback floor " + d.rollback_floor + " · use shade update to apply";
    }}
  }} catch (_) {{
    uTitle.textContent = "Check failed";
  }}
}});
</script>
</body>
</html>
"##
    )
}

fn render_killswitch_html(info: &HudSessionInfo, token: &str) -> String {
    let ver = html_escape(&info.version);
    let tok = html_escape(token);
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>S·H·A·D·E — Kill-Switch Active</title>
<style>
  :root {{ color-scheme: dark; --bg: #070b11; --surface: #0d131d; --line: #1c2636; --ink: #e4ebf5; --muted: #7f91ab; --danger: #fb7185; }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; min-height: 100vh; display: flex; align-items: center; justify-content: center; background: var(--bg); color: var(--ink); font-family: system-ui, sans-serif; }}
  main {{ max-width: 520px; width: 100%; padding: 32px; border: 1px solid rgba(251,113,133,0.4); border-radius: 12px; background: var(--surface); }}
  h1 {{ margin: 0 0 8px; font-size: 20px; color: var(--danger); }}
  p {{ margin: 8px 0; font-size: 14px; color: var(--muted); }}
  .actions {{ display: flex; gap: 10px; margin-top: 20px; }}
  button {{ padding: 10px 14px; border-radius: 8px; border: 1px solid var(--line); background: var(--bg); color: var(--ink); font-weight: 600; cursor: pointer; }}
  button.burn {{ border-color: rgba(251,113,133,0.5); color: var(--danger); }}
</style>
</head>
<body>
<main>
  <h1>Traffic frozen by Kill-Switch</h1>
  <p id="reason">Verifying VPN state...</p>
  <p id="meta">S·H·A·D·E {ver} — all outbound browser requests are blocked.</p>
  <div class="actions">
    <button id="burn" class="burn" type="button">Burn &amp; New Session</button>
    <button id="close" type="button">Close Session</button>
  </div>
</main>
<script>
const TOKEN = "{tok}";
document.getElementById('burn').addEventListener('click', () => fetch('/api/burn', {{ method: 'POST', headers: {{ 'X-Shade-Token': TOKEN }} }}));
document.getElementById('close').addEventListener('click', () => fetch('/api/close', {{ method: 'POST', headers: {{ 'X-Shade-Token': TOKEN }} }}));
async function poll() {{
  try {{
    const r = await fetch('/api/status', {{ headers: {{ 'X-Shade-Token': TOKEN }} }});
    if (!r.ok) return;
    const d = await r.json();
    if (d.state === 'open') {{ location.href = '/?token=' + encodeURIComponent(TOKEN); return; }}
    document.getElementById('reason').textContent = (d.reason || 'VPN unreachable') + ' — blocked: ' + d.blocked;
  }} catch (_) {{}}
}}
poll();
setInterval(poll, 1200);
</script>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_info(gw_port: u16) -> HudSessionInfo {
        HudSessionInfo {
            egress_ip: "185.10.20.30".to_string(),
            location: "DE / Frankfurt".to_string(),
            timezone: "Europe/Berlin".to_string(),
            locale: "de-DE".to_string(),
            ks_policy: "StrictIp · Soft-Freeze".to_string(),
            webrtc_label: "off (disabled)".to_string(),
            gateway_port: gw_port,
            session_id: "shade-test".to_string(),
            version: "v0.3.0-test".to_string(),
        }
    }

    fn send_raw(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).ok();
        s.write_all(req.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    }

    #[test]
    fn rejects_missing_or_wrong_token_and_foreign_origin() {
        let ks = KillSwitch::new_armed();
        ks.open();
        let hud = HudServer::start(sample_info(19080), ks).unwrap();
        let port = hud.port();

        let r1 = send_raw(
            port,
            &format!("GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
        );
        assert!(r1.starts_with("HTTP/1.1 403"));

        let r2 = send_raw(
            port,
            &format!("GET /api/status?token=wrong HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
        );
        assert!(r2.starts_with("HTTP/1.1 403"));

        let r3 = send_raw(
            port,
            &format!(
                "GET /api/status?token={} HTTP/1.1\r\nHost: evil.example\r\n\r\n",
                hud.token
            ),
        );
        assert!(r3.starts_with("HTTP/1.1 403"));

        let r4 = send_raw(
            port,
            &format!(
                "POST /api/burn HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nX-Shade-Token: {}\r\n\r\n",
                hud.token
            ),
        );
        assert!(r4.starts_with("HTTP/1.1 403"));
        assert!(hud.take_action().is_none());
        hud.shutdown();
    }

    #[test]
    fn serves_live_status_and_triggers_burn_action() {
        let ks = KillSwitch::new_armed();
        ks.open();
        let hud = HudServer::start(sample_info(19080), ks.clone()).unwrap();
        let port = hud.port();

        let open_resp = send_raw(
            port,
            &format!(
                "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Shade-Token: {}\r\n\r\n",
                hud.token
            ),
        );
        assert!(open_resp.starts_with("HTTP/1.1 200"));
        assert!(open_resp.contains("\"state\":\"open\""));

        ks.trip("route changed");
        ks.record_blocked();
        ks.record_blocked();
        let frozen_resp = send_raw(
            port,
            &format!(
                "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Shade-Token: {}\r\n\r\n",
                hud.token
            ),
        );
        assert!(frozen_resp.contains("\"state\":\"frozen\""));
        assert!(frozen_resp.contains("\"blocked\":2"));

        let burn_resp = send_raw(
            port,
            &format!(
                "POST /api/burn HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nX-Shade-Token: {}\r\n\r\n",
                hud.token
            ),
        );
        assert!(burn_resp.starts_with("HTTP/1.1 200"));
        assert_eq!(hud.take_action(), Some(HudAction::BurnAndRelaunch));
        hud.shutdown();
    }
}
