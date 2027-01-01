//! Security primitives for S·H·A·D·E updater: URL allowlist, Ed25519, streaming SHA-256, caps.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

pub const MAX_SIG_BYTES: usize = 128;
pub const MAX_SUMS_BYTES: usize = 1024 * 1024;
pub const MAX_API_JSON_BYTES: usize = 4 * 1024 * 1024;
pub const MIN_ASSET_MB: u64 = 10;
pub const MAX_ASSET_MB_CAP: u64 = 2048;
pub const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 5;

pub const ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

pub struct FetchResponse {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

/// Constant-time byte slice comparison.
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

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// Enforce HTTPS-only, zero `@` credentials, and strict GitHub host allowlist.
pub fn validate_update_url(raw: &str) -> Result<(), String> {
    let rest = raw
        .strip_prefix("https://")
        .ok_or_else(|| format!("non-HTTPS update URL rejected: {raw}"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(format!("empty host in update URL: {raw}"));
    }
    if authority.contains('@') {
        return Err("credentials (@) in update URL rejected".to_string());
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALLOWED_HOSTS.contains(&host.as_str()) {
        return Err(format!("disallowed update host: {host}"));
    }
    Ok(())
}

fn resolve_redirect(base: &str, location: &str) -> String {
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_string();
    }
    if location.starts_with('/') {
        if let Some(rest) = base.strip_prefix("https://") {
            let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
            return format!("https://{auth}{location}");
        }
    }
    location.to_string()
}

/// Fetch bytes with manual redirect hop validation and hard streaming size cap.
pub fn fetch_bytes_capped(
    agent: &ureq::Agent,
    start_url: &str,
    max_bytes: usize,
    extra_headers: &[(&str, &str)],
) -> Result<FetchResponse, String> {
    let mut current_url = start_url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        validate_update_url(&current_url)?;
        let mut req = agent.get(&current_url).set("User-Agent", "shade-updater/0.5");
        for (k, v) in extra_headers {
            req = req.set(k, v);
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_code, r)) => r,
            Err(err) => return Err(format!("HTTPS request failed: {err}")),
        };
        let status = resp.status();
        if (300..400).contains(&status) {
            let loc = resp
                .header("location")
                .ok_or_else(|| format!("redirect HTTP {status} missing Location header"))?;
            current_url = resolve_redirect(&current_url, loc);
            continue;
        }
        let etag = resp.header("etag").map(|s| s.to_string());
        let mut body = Vec::new();
        resp.into_reader()
            .take((max_bytes as u64) + 1)
            .read_to_end(&mut body)
            .map_err(|err| format!("response read error: {err}"))?;
        if body.len() > max_bytes {
            return Err(format!("response exceeded hard cap of {max_bytes} bytes"));
        }
        return Ok(FetchResponse { status, etag, body });
    }
    Err("too many redirect hops".to_string())
}

/// Verify Ed25519 signature (raw 64B or 128-char hex) against compiled public key.
pub fn verify_ed25519_sig(pubkey_hex: &str, message: &[u8], sig_raw: &[u8]) -> Result<(), String> {
    if sig_raw.is_empty() || sig_raw.len() > MAX_SIG_BYTES {
        return Err(format!("invalid signature length: {} bytes", sig_raw.len()));
    }
    let pk_bytes = hex_decode(pubkey_hex).ok_or_else(|| "invalid compiled public key hex".to_string())?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| "compiled public key must be 32 bytes".to_string())?;
    let verifying_key =
        VerifyingKey::from_bytes(&pk_arr).map_err(|err| format!("invalid Ed25519 key: {err}"))?;

    let sig_bytes: Vec<u8> = if sig_raw.len() == 64 {
        sig_raw.to_vec()
    } else {
        let text = std::str::from_utf8(sig_raw)
            .map_err(|_| "signature must be 64 raw bytes or hex ASCII".to_string())?;
        hex_decode(text).ok_or_else(|| "invalid Ed25519 signature hex".to_string())?
    };
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "Ed25519 signature must decode to 64 bytes".to_string())?;
    let signature = Signature::from_bytes(&sig_arr);
    verifying_key
        .verify(message, &signature)
        .map_err(|_| "Ed25519 signature verification FAILED".to_string())
}

/// Parse an already Ed25519-verified `SHA256SUMS.txt` and return the expected 64-hex digest.
pub fn parse_sha256sums(verified_sums: &[u8], target_asset: &str) -> Result<String, String> {
    let text = std::str::from_utf8(verified_sums)
        .map_err(|_| "SHA256SUMS.txt is not valid UTF-8".to_string())?;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name_raw) = parts.next() else { continue };
        let name = name_raw.trim_start_matches('*');
        if name == target_asset && validate_sha256_hex(hash) {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(format!("asset {target_asset} not found in verified SHA256SUMS.txt"))
}

/// Stream archive download in 64 KB chunks with inline SHA-256 verification and hard cap.
pub fn stream_download_verified<F>(
    agent: &ureq::Agent,
    start_url: &str,
    dest: &Path,
    expected_sha256: &str,
    max_mb: u64,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    if !validate_sha256_hex(expected_sha256) {
        return Err("expected SHA-256 is not 64 hex chars".to_string());
    }
    let max_bytes = max_mb.clamp(MIN_ASSET_MB, MAX_ASSET_MB_CAP) * 1024 * 1024;
    let mut current_url = start_url.to_string();
    let mut hops = 0;
    let resp = loop {
        validate_update_url(&current_url)?;
        let r = agent
            .get(&current_url)
            .set("User-Agent", "shade-updater/0.5")
            .call()
            .map_err(|err| format!("download request failed: {err}"))?;
        if (300..400).contains(&r.status()) {
            let loc = r
                .header("location")
                .ok_or_else(|| "redirect missing Location header".to_string())?;
            current_url = resolve_redirect(&current_url, loc);
            hops += 1;
            if hops > MAX_REDIRECTS {
                return Err("too many redirect hops".to_string());
            }
            continue;
        }
        break r;
    };

    if resp.status() != 200 {
        return Err(format!("download returned HTTP {}", resp.status()));
    }
    let total = resp
        .header("content-length")
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(t) = total {
        if t > max_bytes {
            return Err(format!("asset size {t} exceeds cap {max_bytes}"));
        }
    }

    let mut file = File::create(dest).map_err(|err| format!("failed to create staged file: {err}"))?;
    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
    let mut downloaded = 0u64;

    loop {
        let n = reader.read(&mut buf).map_err(|err| {
            let _ = std::fs::remove_file(dest);
            format!("download stream error: {err}")
        })?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > max_bytes {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err(format!("download exceeded hard cap of {max_bytes} bytes"));
        }
        hasher.update(&buf[..n]);
        if let Err(err) = file.write_all(&buf[..n]) {
            drop(file);
            let _ = std::fs::remove_file(dest);
            return Err(format!("staged write error: {err}"));
        }
        on_progress(downloaded, total);
    }
    file.flush().map_err(|err| format!("staged flush error: {err}"))?;
    drop(file);

    let computed = hex_encode(&hasher.finalize());
    if !ct_eq(computed.as_bytes(), expected_sha256.to_ascii_lowercase().as_bytes()) {
        let _ = std::fs::remove_file(dest);
        return Err("SHA-256 verification FAILED (constant-time mismatch)".to_string());
    }
    Ok(())
}

/// Re-verify SHA-256 of an existing file on disk in constant time.
pub fn verify_file_sha256_ct(path: &Path, expected_sha256: &str) -> Result<(), String> {
    if !validate_sha256_hex(expected_sha256) {
        return Err("invalid SHA-256 format".to_string());
    }
    let mut file = File::open(path).map_err(|err| format!("cannot open staged file: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
    loop {
        let n = file.read(&mut buf).map_err(|err| format!("read error: {err}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let computed = hex_encode(&hasher.finalize());
    if !ct_eq(computed.as_bytes(), expected_sha256.to_ascii_lowercase().as_bytes()) {
        return Err("staged file SHA-256 mismatch".to_string());
    }
    Ok(())
}

pub fn validate_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn validate_target_filename(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(format!("invalid target filename: {name}"));
    }
    Ok(())
}

pub fn validate_staged_path(staged: &Path, staging_dir: &Path) -> Result<PathBuf, String> {
    let staged_canon = staged
        .canonicalize()
        .map_err(|err| format!("invalid --staged path: {err}"))?;
    let dir_canon = staging_dir
        .canonicalize()
        .map_err(|err| format!("invalid --staging-dir path: {err}"))?;
    if !staged_canon.starts_with(&dir_canon) || staged_canon == dir_canon {
        return Err("--staged path escapes --staging-dir".to_string());
    }
    Ok(staged_canon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_allowlist_blocks_http_bad_hosts_and_credentials() {
        assert!(validate_update_url("https://api.github.com/repos/a/b/releases").is_ok());
        assert!(validate_update_url("https://objects.githubusercontent.com/file").is_ok());
        assert!(validate_update_url("https://release-assets.githubusercontent.com/file").is_ok());
        assert!(validate_update_url("http://api.github.com/repos/a/b").is_err());
        assert!(validate_update_url("https://evil.example/a.zip").is_err());
        assert!(validate_update_url("https://user:pass@github.com/a.zip").is_err());
        assert!(validate_update_url("https://api.github.com@evil.example/a.zip").is_err());
    }

    #[test]
    fn path_and_sha_validators_reject_traversal() {
        assert!(validate_sha256_hex(&"a".repeat(64)));
        assert!(!validate_sha256_hex("deadbeef"));
        assert!(validate_target_filename("shade.exe").is_ok());
        assert!(validate_target_filename("../shade.exe").is_err());
        assert!(validate_target_filename("dir/shade").is_err());
        assert!(validate_target_filename("C:shade.exe").is_err());
    }

    #[test]
    fn ed25519_rejects_tampered_and_oversized_signatures() {
        let msg = b"abc  SHADE-Linux-x64.tar.gz\n";
        assert!(verify_ed25519_sig(crate::UPDATER_PUBKEY_HEX, msg, &[0u8; 64]).is_err());
        assert!(verify_ed25519_sig(crate::UPDATER_PUBKEY_HEX, msg, &[0u8; 129]).is_err());
        assert!(verify_ed25519_sig(crate::UPDATER_PUBKEY_HEX, msg, b"").is_err());
    }
}
