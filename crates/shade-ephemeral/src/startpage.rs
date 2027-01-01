//! Self-contained, 100% offline S·H·A·D·E Ghost Browser start page generator.

use std::path::Path;

/// Session telemetry rendered inside the ephemeral local `shade-start.html` page.
#[derive(Debug, Clone)]
pub struct StartPageInfo {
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

/// Escape untrusted text (e.g. GeoIP city names) for safe inline HTML rendering.
pub fn html_escape(input: &str) -> String {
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

/// Convert a local filesystem path into a percent-encoded `file:///` URL.
pub fn path_to_file_url(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let with_slash = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    let mut encoded = String::with_capacity(with_slash.len() + 16);
    for ch in with_slash.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            ' ' => encoded.push_str("%20"),
            '#' => encoded.push_str("%23"),
            '?' => encoded.push_str("%3F"),
            c => encoded.push(c),
        }
    }
    format!("file://{encoded}")
}

/// Render the matte dark, zero-external-request S·H·A·D·E start page HTML.
pub fn render_start_page_html(info: &StartPageInfo) -> String {
    let ip = html_escape(&info.egress_ip);
    let loc = html_escape(&info.location);
    let tz = html_escape(&info.timezone);
    let locale = html_escape(&info.locale);
    let ks = html_escape(&info.ks_policy);
    let webrtc = html_escape(&info.webrtc_label);
    let sid = html_escape(&info.session_id);
    let ver = html_escape(&info.version);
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
  }}
  * {{ box-sizing: border-box; }}
  html, body {{
    margin: 0;
    padding: 0;
    min-height: 100vh;
    background: var(--bg);
    color: var(--ink);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    -webkit-font-smoothing: antialiased;
  }}
  main {{
    max-width: 680px;
    margin: 0 auto;
    padding: 13vh 28px 48px;
  }}
  header {{
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 28px;
  }}
  .brand {{
    font-size: 28px;
    font-weight: 700;
    letter-spacing: 0.14em;
    color: var(--ink);
  }}
  .ver {{
    margin-left: 10px;
    font-size: 13px;
    font-weight: 500;
    letter-spacing: 0.02em;
    color: var(--muted);
  }}
  .status {{
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--ok);
  }}
  .dot {{
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--ok);
  }}
  form {{
    margin-bottom: 34px;
  }}
  input[type="text"] {{
    width: 100%;
    padding: 14px 16px;
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--line);
    border-radius: 10px;
    font-size: 15px;
    outline: none;
  }}
  input[type="text"]::placeholder {{
    color: var(--muted);
  }}
  input[type="text"]:focus {{
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(56, 189, 248, 0.16);
  }}
  table {{
    width: 100%;
    border-collapse: collapse;
    border-top: 1px solid var(--line);
  }}
  tr {{
    border-bottom: 1px solid var(--line);
  }}
  th, td {{
    padding: 12px 4px;
    text-align: left;
    font-size: 14px;
  }}
  th {{
    width: 34%;
    font-weight: 500;
    color: var(--muted);
  }}
  td {{
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }}
  .ok {{
    color: var(--ok);
  }}
  footer {{
    margin-top: 28px;
    font-size: 12px;
    color: var(--muted);
  }}
</style>
</head>
<body>
<main>
  <header>
    <div><span class="brand">S·H·A·D·E</span><span class="ver">{ver}</span></div>
    <span class="status"><span class="dot"></span>Ghost session active</span>
  </header>

  <form id="nav">
    <input id="q" type="text" placeholder="Enter a web address or search..." autofocus autocomplete="off" spellcheck="false">
  </form>

  <table>
    <tr><th>Egress IP</th><td class="ok">{ip}</td></tr>
    <tr><th>Location</th><td>{loc}</td></tr>
    <tr><th>Timezone</th><td>{tz}</td></tr>
    <tr><th>Locale</th><td>{locale}</td></tr>
    <tr><th>Kill-Switch</th><td>{ks}</td></tr>
    <tr><th>WebRTC</th><td>{webrtc}</td></tr>
    <tr><th>Local gateway</th><td>127.0.0.1:{port}</td></tr>
    <tr><th>Storage</th><td>Zero-trace (RAM / ephemeral)</td></tr>
  </table>

  <footer>Ephemeral session {sid} — wiped automatically when closed.</footer>
</main>
<script>
document.getElementById('nav').addEventListener('submit', function(e) {{
  e.preventDefault();
  var v = document.getElementById('q').value.trim();
  if (!v) return;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(v)) {{
    location.href = v;
  }} else if (/^[^\s]+\.[^\s]+/.test(v)) {{
    location.href = 'https://' + v;
  }} else {{
    location.href = 'https://duckduckgo.com/?q=' + encodeURIComponent(v);
  }}
}});
</script>
</body>
</html>
"#
    )
}
