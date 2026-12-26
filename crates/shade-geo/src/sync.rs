//! Verified offline GeoIP database downloader and SHA-256 auto-sync.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use shade_core::NetworkMode;

use crate::sha256::{constant_time_eq_hex, sha256_file, Sha256};
use crate::{GeoDatabase, GeoError};

pub const GEOIP_FILENAME: &str = "shade-geoip.mmdb";
pub const GEOIP_GZ_ASSET: &str = "shade-geoip.mmdb.gz";
pub const GEOIP_SHA_ASSET: &str = "shade-geoip.mmdb.sha256";
pub const REPO_RELEASES_BASE: &str = "https://github.com/sobhanrajabi31/shade/releases";

const CHUNK_SIZE: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(60);

/// Parsed `shade-geoip.mmdb.sha256` manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoManifest {
    pub mmdb_sha256: String,
    pub gz_sha256: Option<String>,
}

/// High-level stage reported to progress callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStage {
    CheckingHash,
    Downloading,
    VerifyingAndExtracting,
}

/// Live progress snapshot emitted during GeoIP sync.
#[derive(Debug, Clone)]
pub struct SyncProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub bytes_per_sec: f64,
    pub stage: SyncStage,
}

/// Result of a completed GeoIP sync check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    UpToDate {
        path: PathBuf,
        sha256: String,
    },
    Downloaded {
        path: PathBuf,
        sha256: String,
        bytes: u64,
    },
    Updated {
        path: PathBuf,
        sha256: String,
        bytes: u64,
    },
}

/// Configuration for `sync_geoip`.
#[derive(Debug, Clone)]
pub struct SyncConfig {
    pub target_path: PathBuf,
    pub release_tag: Option<String>,
    pub network_mode: NetworkMode,
    pub timeout: Duration,
    pub force: bool,
}

/// Default GeoIP path located directly beside the `shade` executable.
pub fn default_geoip_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(GEOIP_FILENAME)))
        .unwrap_or_else(|| PathBuf::from(GEOIP_FILENAME))
}

/// Allow HTTPS responses strictly from GitHub release hosts.
pub fn is_allowed_github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("").to_ascii_lowercase();
    host == "github.com"
        || host == "objects.githubusercontent.com"
        || host == "release-assets.githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
}

/// Parse a `sha256sum`-formatted manifest containing `.mmdb` and optional `.mmdb.gz` hashes.
pub fn parse_manifest(text: &str) -> Result<GeoManifest, GeoError> {
    let mut mmdb_sha256 = None;
    let mut gz_sha256 = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(filename) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(GeoError::Sync(format!("invalid SHA-256 entry: {line}")));
        }
        let clean_name = filename.trim_start_matches('*');
        if clean_name == GEOIP_FILENAME || clean_name.ends_with(&format!("/{GEOIP_FILENAME}")) {
            mmdb_sha256 = Some(hash.to_ascii_lowercase());
        } else if clean_name == GEOIP_GZ_ASSET || clean_name.ends_with(&format!("/{GEOIP_GZ_ASSET}")) {
            gz_sha256 = Some(hash.to_ascii_lowercase());
        }
    }

    let mmdb = mmdb_sha256
        .ok_or_else(|| GeoError::Sync(format!("manifest missing {GEOIP_FILENAME} checksum")))?;
    Ok(GeoManifest {
        mmdb_sha256: mmdb,
        gz_sha256,
    })
}

/// Check remote manifest hash and download/extract/verify `shade-geoip.mmdb` if missing or stale.
pub fn sync_geoip<F>(config: &SyncConfig, mut on_progress: F) -> Result<SyncOutcome, GeoError>
where
    F: FnMut(SyncProgress),
{
    on_progress(SyncProgress {
        downloaded_bytes: 0,
        total_bytes: None,
        bytes_per_sec: 0.0,
        stage: SyncStage::CheckingHash,
    });

    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(config.timeout)
        .timeout_read(config.timeout)
        .timeout_write(config.timeout)
        .redirects(5);

    if let NetworkMode::UpstreamProxy(url) = &config.network_mode {
        let proxy = ureq::Proxy::new(url)
            .map_err(|err| GeoError::Sync(format!("invalid proxy URL: {err}")))?;
        builder = builder.proxy(proxy);
    }
    let agent = builder.build();

    let mut bases = Vec::new();
    if let Some(tag) = &config.release_tag {
        bases.push(format!("{REPO_RELEASES_BASE}/download/{tag}"));
    }
    bases.push(format!("{REPO_RELEASES_BASE}/latest/download"));

    let mut chosen_base = None;
    let mut manifest = None;
    let mut last_err = None;

    for base in &bases {
        let url = format!("{base}/{GEOIP_SHA_ASSET}");
        if !is_allowed_github_url(&url) {
            continue;
        }
        match agent.get(&url).call() {
            Ok(resp) => {
                if !is_allowed_github_url(resp.get_url()) {
                    last_err = Some(GeoError::Sync(format!(
                        "redirected to disallowed host: {}",
                        resp.get_url()
                    )));
                    continue;
                }
                match resp.into_string() {
                    Ok(body) => match parse_manifest(&body) {
                        Ok(m) => {
                            chosen_base = Some(base.clone());
                            manifest = Some(m);
                            break;
                        }
                        Err(err) => last_err = Some(err),
                    },
                    Err(err) => {
                        last_err = Some(GeoError::Sync(format!("failed reading manifest: {err}")));
                    }
                }
            }
            Err(err) => {
                last_err = Some(GeoError::Sync(format!("manifest request failed ({url}): {err}")));
            }
        }
    }

    let (Some(base_url), Some(manifest)) = (chosen_base, manifest) else {
        return Err(last_err.unwrap_or_else(|| {
            GeoError::Sync("no release with GeoIP manifest found".to_string())
        }));
    };

    let existed = config.target_path.exists();
    if existed && !config.force {
        if let Ok(local_hash) = sha256_file(&config.target_path) {
            if constant_time_eq_hex(&local_hash, &manifest.mmdb_sha256) {
                return Ok(SyncOutcome::UpToDate {
                    path: config.target_path.clone(),
                    sha256: local_hash,
                });
            }
        }
    }

    if let Some(parent) = config.target_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let gz_part = part_path(&config.target_path, ".gz.part");
    let mmdb_part = part_path(&config.target_path, ".part");
    let _cleanup = PartCleanup {
        paths: vec![gz_part.clone(), mmdb_part.clone()],
    };

    let gz_url = format!("{base_url}/{GEOIP_GZ_ASSET}");
    let resp = agent
        .get(&gz_url)
        .call()
        .map_err(|err| GeoError::Sync(format!("GeoIP download failed: {err}")))?;
    if !is_allowed_github_url(resp.get_url()) {
        return Err(GeoError::Sync(format!(
            "redirected to disallowed host: {}",
            resp.get_url()
        )));
    }

    let total_bytes = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());

    let mut reader = resp.into_reader();
    let mut gz_file = File::create(&gz_part)?;
    let mut gz_hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut downloaded: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|err| GeoError::Sync(format!("download stream error: {err}")))?;
        if n == 0 {
            break;
        }
        gz_file.write_all(&buf[..n])?;
        gz_hasher.update(&buf[..n]);
        downloaded += n as u64;

        let now = Instant::now();
        if now.duration_since(last_emit) >= PROGRESS_INTERVAL {
            let elapsed = now.duration_since(started).as_secs_f64().max(0.001);
            on_progress(SyncProgress {
                downloaded_bytes: downloaded,
                total_bytes,
                bytes_per_sec: (downloaded as f64) / elapsed,
                stage: SyncStage::Downloading,
            });
            last_emit = now;
        }
    }
    gz_file.flush()?;
    drop(gz_file);

    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    on_progress(SyncProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.or(Some(downloaded)),
        bytes_per_sec: (downloaded as f64) / elapsed,
        stage: SyncStage::VerifyingAndExtracting,
    });

    let actual_gz_hash = gz_hasher.finalize_hex();
    if let Some(expected_gz) = &manifest.gz_sha256 {
        if !constant_time_eq_hex(&actual_gz_hash, expected_gz) {
            return Err(GeoError::Sync(format!(
                "compressed GeoIP SHA-256 mismatch (expected {expected_gz}, got {actual_gz_hash})"
            )));
        }
    }

    let mmdb_bytes = extract_and_verify_gz(&gz_part, &mmdb_part, &manifest.mmdb_sha256)?;
    let _ = fs::remove_file(&gz_part);

    // Confirm extracted binary parses as a valid MMDB v2 database before replacing.
    let _ = GeoDatabase::from_file(&mmdb_part)?;

    atomic_replace(&mmdb_part, &config.target_path)?;

    if existed {
        Ok(SyncOutcome::Updated {
            path: config.target_path.clone(),
            sha256: manifest.mmdb_sha256,
            bytes: mmdb_bytes,
        })
    } else {
        Ok(SyncOutcome::Downloaded {
            path: config.target_path.clone(),
            sha256: manifest.mmdb_sha256,
            bytes: mmdb_bytes,
        })
    }
}

fn extract_and_verify_gz(gz_path: &Path, out_path: &Path, expected_mmdb_sha: &str) -> Result<u64, GeoError> {
    let input = File::open(gz_path)?;
    let mut decoder = GzDecoder::new(input);
    let mut output = File::create(out_path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut total: u64 = 0;

    loop {
        let n = decoder
            .read(&mut buf)
            .map_err(|err| GeoError::Sync(format!("gzip extraction failed: {err}")))?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    output.flush()?;

    let actual = hasher.finalize_hex();
    if !constant_time_eq_hex(&actual, expected_mmdb_sha) {
        return Err(GeoError::Sync(format!(
            "extracted MMDB SHA-256 mismatch (expected {expected_mmdb_sha}, got {actual})"
        )));
    }
    Ok(total)
}

fn atomic_replace(src: &Path, dst: &Path) -> Result<(), GeoError> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            let backup = part_path(dst, ".bak");
            let _ = fs::remove_file(&backup);
            let had_dst = dst.exists();
            if had_dst {
                fs::rename(dst, &backup)?;
            }
            if let Err(err) = fs::rename(src, dst) {
                if had_dst {
                    let _ = fs::rename(&backup, dst);
                }
                return Err(GeoError::Io(err));
            }
            if had_dst {
                let _ = fs::remove_file(&backup);
            }
            Ok(())
        }
    }
}

fn part_path(target: &Path, suffix: &str) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| GEOIP_FILENAME.into());
    name.push(suffix);
    target.with_file_name(name)
}

struct PartCleanup {
    paths: Vec<PathBuf>,
}

impl Drop for PartCleanup {
    fn drop(&mut self) {
        for p in &self.paths {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn parses_two_line_and_single_line_manifest() {
        let mmdb_h = "a".repeat(64);
        let gz_h = "b".repeat(64);
        let two = format!("{mmdb_h}  shade-geoip.mmdb\n{gz_h}  shade-geoip.mmdb.gz\n");
        let parsed = parse_manifest(&two).unwrap();
        assert_eq!(parsed.mmdb_sha256, mmdb_h);
        assert_eq!(parsed.gz_sha256.as_deref(), Some(gz_h.as_str()));

        let one = format!("{mmdb_h}  shade-geoip.mmdb\n");
        let parsed_one = parse_manifest(&one).unwrap();
        assert_eq!(parsed_one.mmdb_sha256, mmdb_h);
        assert!(parsed_one.gz_sha256.is_none());

        assert!(parse_manifest("invalid line").is_err());
    }

    #[test]
    fn allowlists_only_official_github_https_hosts() {
        assert!(is_allowed_github_url(
            "https://github.com/sobhanrajabi31/shade/releases/latest/download/shade-geoip.mmdb.gz"
        ));
        assert!(is_allowed_github_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!is_allowed_github_url("http://github.com/foo"));
        assert!(!is_allowed_github_url("https://evil.com/shade-geoip.mmdb.gz"));
        assert!(!is_allowed_github_url("https://github.com.evil.com/foo"));
    }

    #[test]
    fn verifies_and_extracts_gzipped_mmdb_end_to_end() {
        let ip = Ipv4Addr::new(185, 10, 20, 30);
        let mmdb_bytes = crate::mmdb::build_sample_ipv4_mmdb(ip);
        let mut hasher = Sha256::new();
        hasher.update(&mmdb_bytes);
        let expected_sha = hasher.finalize_hex();

        let dir = std::env::temp_dir().join("shade-geo-sync-test");
        let _ = fs::create_dir_all(&dir);
        let gz_path = dir.join("test.mmdb.gz");
        let out_path = dir.join("test.mmdb");

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&mmdb_bytes).unwrap();
        let compressed = enc.finish().unwrap();
        fs::write(&gz_path, compressed).unwrap();

        let n = extract_and_verify_gz(&gz_path, &out_path, &expected_sha).unwrap();
        assert_eq!(n, mmdb_bytes.len() as u64);

        let db = GeoDatabase::from_file(&out_path).unwrap();
        let geo = db.lookup(IpAddr::V4(ip)).unwrap().unwrap();
        assert_eq!(geo.country_code, "DE");

        let _ = fs::remove_dir_all(&dir);
    }
}
