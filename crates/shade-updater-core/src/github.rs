//! GitHub Releases discovery, ETag caching, cooldown, and Ed25519-verified staging.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use shade_core::NetworkMode;

use crate::security::{
    fetch_bytes_capped, parse_sha256sums, stream_download_verified, verify_ed25519_sig,
    MAX_API_JSON_BYTES, MAX_SIG_BYTES, MAX_SUMS_BYTES,
};
use crate::version::{
    evaluate_updates, parse_rollback_lock, AppVersion, ReleaseCandidate, UpdateCheckReport,
    LOCK_ROLLBACK, MAX_ASSET_MB, MIN_ROLLBACK_VERSION, REPO_SLUG, UPDATER_PUBKEY_HEX,
};

const STARTUP_COOLDOWN_SECS: u64 = 30 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReleasesCache {
    etag: Option<String>,
    fetched_at_unix: u64,
    body: String,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// Exact platform archive filename published on GitHub Releases.
pub fn platform_asset_name() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return "SHADE-Windows-x64.zip";
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return "SHADE-Linux-x64.tar.gz";
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return "SHADE-macOS-ARM64.zip";
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    return "SHADE-macOS-Intel.zip";
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64")
    )))]
    return "SHADE-Unknown.zip";
}

/// Build an HTTPS-only `ureq::Agent` respecting S·H·A·D·E's active VPN/proxy mode.
pub fn build_agent(mode: &NetworkMode, timeout: Duration) -> Result<ureq::Agent, String> {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(timeout)
        .timeout_read(timeout)
        .timeout_write(timeout)
        .redirects(0);
    if let NetworkMode::UpstreamProxy(url) = mode {
        let proxy =
            ureq::Proxy::new(url).map_err(|err| format!("invalid updater proxy URL: {err}"))?;
        builder = builder.proxy(proxy);
    }
    Ok(builder.build())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_commit_sha(body: &str) -> Option<String> {
    for line in body.lines() {
        if let Some(idx) = line.find("Commit:") {
            let token = line[idx + "Commit:".len()..]
                .trim()
                .trim_matches('`')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches('`');
            if !token.is_empty() && token.len() <= 40 && token.chars().all(|c| c.is_ascii_hexdigit())
            {
                return Some(token.to_ascii_lowercase());
            }
        }
    }
    None
}

fn to_candidate(rel: &GhRelease, asset_name: &str) -> Option<ReleaseCandidate> {
    if rel.draft {
        return None;
    }
    let version = AppVersion::parse(&rel.tag_name)?;
    let asset = rel.assets.iter().find(|a| a.name == asset_name)?;
    let sums = rel.assets.iter().find(|a| a.name == "SHA256SUMS.txt")?;
    let sig = rel.assets.iter().find(|a| a.name == "SHA256SUMS.txt.sig")?;
    let body = rel.body.as_deref().unwrap_or("");
    Some(ReleaseCandidate {
        tag: rel.tag_name.clone(),
        version,
        commit_sha: parse_commit_sha(body),
        rollback_lock: parse_rollback_lock(body),
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        sums_url: sums.browser_download_url.clone(),
        sig_url: sig.browser_download_url.clone(),
        published_at: rel.published_at.clone(),
    })
}

fn load_cache(path: &Path) -> Option<ReleasesCache> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_cache(path: &Path, cache: &ReleasesCache) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(cache) {
        let _ = std::fs::write(path, json);
    }
}

/// Check GitHub Releases with ETag caching, 30-min startup cooldown, and `/releases/latest` fallback.
pub fn check_for_updates(
    mode: &NetworkMode,
    data_dir: &Path,
    local: &AppVersion,
    force: bool,
) -> Result<UpdateCheckReport, String> {
    let cache_path = data_dir.join("releases-cache.json");
    let cached = load_cache(&cache_path);
    let now = unix_now();

    let body_json = if !force {
        if let Some(c) = &cached {
            if now.saturating_sub(c.fetched_at_unix) < STARTUP_COOLDOWN_SECS {
                c.body.clone()
            } else {
                fetch_releases_json(mode, &cache_path, cached.as_ref(), now)?
            }
        } else {
            fetch_releases_json(mode, &cache_path, None, now)?
        }
    } else {
        fetch_releases_json(mode, &cache_path, cached.as_ref(), now)?
    };

    let gh_releases: Vec<GhRelease> =
        serde_json::from_str(&body_json).map_err(|err| format!("invalid releases JSON: {err}"))?;
    let asset_name = platform_asset_name();
    let mut candidates: Vec<ReleaseCandidate> = gh_releases
        .iter()
        .filter_map(|r| to_candidate(r, asset_name))
        .collect();

    // Fallback: if first 100 releases contain no valid official release, query `/releases/latest`.
    if !candidates.iter().any(|c| !c.version.is_prerelease) {
        let agent = build_agent(mode, Duration::from_secs(10))?;
        let latest_url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
        if let Ok(resp) = fetch_bytes_capped(
            &agent,
            &latest_url,
            MAX_API_JSON_BYTES,
            &[("Accept", "application/vnd.github+json")],
        ) {
            if resp.status == 200 {
                if let Ok(rel) = serde_json::from_slice::<GhRelease>(&resp.body) {
                    if let Some(cand) = to_candidate(&rel, asset_name) {
                        candidates.push(cand);
                    }
                }
            }
        }
    }

    let floor = AppVersion::parse(MIN_ROLLBACK_VERSION)
        .unwrap_or(AppVersion {
            major: 0,
            minor: 5,
            patch: 0,
            is_prerelease: false,
            prerelease_num: 0,
            git_sha: None,
        });
    Ok(evaluate_updates(local, &candidates, LOCK_ROLLBACK, &floor))
}

fn fetch_releases_json(
    mode: &NetworkMode,
    cache_path: &Path,
    cached: Option<&ReleasesCache>,
    now: u64,
) -> Result<String, String> {
    let agent = build_agent(mode, Duration::from_secs(12))?;
    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases?per_page=100");
    let mut headers: Vec<(&str, &str)> = vec![("Accept", "application/vnd.github+json")];
    if let Some(etag) = cached.and_then(|c| c.etag.as_deref()) {
        headers.push(("If-None-Match", etag));
    }

    let resp = fetch_bytes_capped(&agent, &url, MAX_API_JSON_BYTES, &headers)?;
    match resp.status {
        200 => {
            let text = String::from_utf8(resp.body)
                .map_err(|_| "releases JSON was not valid UTF-8".to_string())?;
            save_cache(
                cache_path,
                &ReleasesCache {
                    etag: resp.etag,
                    fetched_at_unix: now,
                    body: text.clone(),
                },
            );
            Ok(text)
        }
        304 => {
            if let Some(c) = cached {
                save_cache(
                    cache_path,
                    &ReleasesCache {
                        etag: c.etag.clone(),
                        fetched_at_unix: now,
                        body: c.body.clone(),
                    },
                );
                Ok(c.body.clone())
            } else {
                Err("HTTP 304 received with empty releases cache".to_string())
            }
        }
        403 | 429 => Err(format!(
            "GitHub API rate limit reached (HTTP {}). Try again later.",
            resp.status
        )),
        other => Err(format!("GitHub API returned HTTP {other}")),
    }
}

/// Download `SHA256SUMS.txt.sig` + `SHA256SUMS.txt`, verify Ed25519 BEFORE parsing,
/// then stream the platform archive in 64 KB chunks with constant-time SHA-256 verification.
pub fn stage_release<F>(
    mode: &NetworkMode,
    release: &ReleaseCandidate,
    staging_dir: &Path,
    on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(u64, Option<u64>),
{
    std::fs::create_dir_all(staging_dir)
        .map_err(|err| format!("failed to create staging dir: {err}"))?;
    let agent = build_agent(mode, Duration::from_secs(30))?;

    let sig_resp = fetch_bytes_capped(&agent, &release.sig_url, MAX_SIG_BYTES, &[])?;
    if sig_resp.status != 200 {
        return Err(format!("signature download returned HTTP {}", sig_resp.status));
    }
    let sums_resp = fetch_bytes_capped(&agent, &release.sums_url, MAX_SUMS_BYTES, &[])?;
    if sums_resp.status != 200 {
        return Err(format!("checksums download returned HTTP {}", sums_resp.status));
    }

    // STRICT: Verify Ed25519 signature BEFORE parsing SHA256SUMS.txt.
    verify_ed25519_sig(UPDATER_PUBKEY_HEX, &sums_resp.body, &sig_resp.body)?;
    let expected_sha256 = parse_sha256sums(&sums_resp.body, &release.asset_name)?;

    let staged_path = staging_dir.join(&release.asset_name);
    stream_download_verified(
        &agent,
        &release.asset_url,
        &staged_path,
        &expected_sha256,
        MAX_ASSET_MB,
        on_progress,
    )?;
    Ok((staged_path, expected_sha256))
}
