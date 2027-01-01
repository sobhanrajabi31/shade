//! Multi-channel SemVer 2.0 decision engine and tamper-proof rollback lock.

use serde::{Deserialize, Serialize};

pub const REPO_SLUG: &str = "sobhanrajabi31/shade";
pub const UPDATER_PUBKEY_HEX: &str =
    "9cfd75ee0a5b0257eab81e7477ebab0ed026ff1d3453374913fe62c4097931ef";
pub const LOCK_ROLLBACK: bool = false;
pub const MIN_ROLLBACK_VERSION: &str = "0.5.0";
pub const MAX_ASSET_MB: u64 = 100;

/// Strict SemVer 2.0 version identity with 5-tuple total ordering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub is_prerelease: bool,
    pub prerelease_num: u64,
    pub git_sha: Option<String>,
}

impl AppVersion {
    /// 5-tuple order key: `(major, minor, patch, !is_prerelease, prerelease_num)`.
    /// Guarantees official `X.Y.Z` > `X.Y.Z-test.2` > `X.Y.Z-test.1` and zero lock leakage.
    pub fn order_key(&self) -> (u64, u64, u64, bool, u64) {
        (
            self.major,
            self.minor,
            self.patch,
            !self.is_prerelease,
            self.prerelease_num,
        )
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let (core_pre, sha_opt) = match s.split_once('+') {
            Some((left, sha)) => {
                let sha = sha.trim();
                let valid = !sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit());
                (left, if valid { Some(sha.to_ascii_lowercase()) } else { None })
            }
            None => (s, None),
        };
        let (core, pre_opt) = match core_pre.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (core_pre, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let (is_prerelease, prerelease_num) = match pre_opt {
            None => (false, 0),
            Some(pre) => {
                if let Some(num_str) = pre.strip_prefix("test.") {
                    (true, num_str.parse::<u64>().ok()?)
                } else if pre == "test" {
                    (true, 0)
                } else if let Some(num_str) = pre.strip_prefix("rc.") {
                    (true, num_str.parse::<u64>().ok()?)
                } else if pre == "rc" {
                    (true, 0)
                } else {
                    return None;
                }
            }
        };
        Some(Self {
            major,
            minor,
            patch,
            is_prerelease,
            prerelease_num,
            git_sha: sha_opt,
        })
    }

    /// Format strict `--version` output: `X.Y.Z+<sha>` or `X.Y.Z-test.<N>+<sha>`.
    pub fn format_cli(&self) -> String {
        let base = if self.is_prerelease {
            if self.prerelease_num > 0 {
                format!("{}.{}.{}-test.{}", self.major, self.minor, self.patch, self.prerelease_num)
            } else {
                format!("{}.{}.{}-test", self.major, self.minor, self.patch)
            }
        } else {
            format!("{}.{}.{}", self.major, self.minor, self.patch)
        };
        match self.git_sha.as_deref() {
            Some(sha) if !sha.is_empty() => format!("{base}+{sha}"),
            _ => base,
        }
    }

    pub fn tag(&self) -> String {
        if self.is_prerelease {
            if self.prerelease_num > 0 {
                format!("v{}.{}.{}-test.{}", self.major, self.minor, self.patch, self.prerelease_num)
            } else {
                format!("v{}.{}.{}-test", self.major, self.minor, self.patch)
            }
        } else {
            format!("v{}.{}.{}", self.major, self.minor, self.patch)
        }
    }
}

/// Verified candidate release metadata extracted from GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseCandidate {
    pub tag: String,
    pub version: AppVersion,
    pub commit_sha: Option<String>,
    pub rollback_lock: Option<AppVersion>,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: String,
    pub sig_url: String,
    pub published_at: String,
}

/// Result of applying the 4-rule multi-channel SemVer 2.0 decision engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateDecision {
    OfficialOnly { official: ReleaseCandidate },
    BothAvailable { official: ReleaseCandidate, prerelease: ReleaseCandidate },
    PrereleaseAvailable { prerelease: ReleaseCandidate },
    OnPrereleaseAhead { official: Option<ReleaseCandidate> },
    UpToDate,
}

/// Full report returned by the update checker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckReport {
    pub decision: UpdateDecision,
    pub latest_official: Option<ReleaseCandidate>,
    pub latest_prerelease: Option<ReleaseCandidate>,
    pub effective_floor: AppVersion,
    pub rollback_locked: bool,
    pub rollback_reason: Option<String>,
}

/// Extract ``Rollback-Lock: `v<ver>` `` from a GitHub Release body.
pub fn parse_rollback_lock(body: &str) -> Option<AppVersion> {
    let marker = "Rollback-Lock:";
    for line in body.lines() {
        if let Some(idx) = line.find(marker) {
            let rest = line[idx + marker.len()..].trim();
            let token = rest
                .trim_matches('`')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches('`');
            if let Some(ver) = AppVersion::parse(token) {
                return Some(ver);
            }
        }
    }
    None
}

fn is_hex_sha(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Enforce rollback lock against the computed 5-tuple `effective_floor`.
pub fn is_rollback_allowed(
    target: &AppVersion,
    local: &AppVersion,
    lock_rollback: bool,
    effective_floor: &AppVersion,
) -> Result<(), String> {
    if target.order_key() >= local.order_key() {
        return Ok(());
    }
    if lock_rollback {
        return Err(format!(
            "Downgrade disabled by compiled rollback lock (minimum: {})",
            effective_floor.tag()
        ));
    }
    if target.order_key() < effective_floor.order_key() {
        return Err(format!(
            "Target {} is below the data-compatibility rollback floor ({})",
            target.tag(),
            effective_floor.tag()
        ));
    }
    Ok(())
}

/// Evaluate updates strictly following the 4-rule multi-channel SemVer 2.0 matrix.
pub fn evaluate_updates(
    local: &AppVersion,
    releases: &[ReleaseCandidate],
    lock_rollback: bool,
    min_rollback: &AppVersion,
) -> UpdateCheckReport {
    let latest_official = releases
        .iter()
        .filter(|r| !r.version.is_prerelease)
        .max_by_key(|r| r.version.order_key())
        .cloned();

    let latest_prerelease = releases
        .iter()
        .filter(|r| r.version.is_prerelease)
        .max_by_key(|r| r.version.order_key())
        .cloned();

    let mut effective_floor = min_rollback.clone();
    for r in releases {
        if let Some(lock) = &r.rollback_lock {
            if lock.order_key() > effective_floor.order_key() {
                effective_floor = lock.clone();
            }
        }
    }

    let mut rollback_locked = lock_rollback;
    let mut rollback_reason = if lock_rollback {
        Some(format!("Downgrades locked at {}", effective_floor.tag()))
    } else {
        None
    };

    if let Some(off) = &latest_official {
        if is_rollback_allowed(&off.version, local, lock_rollback, &effective_floor).is_err() {
            rollback_locked = true;
            rollback_reason = Some(format!(
                "Rollback floor {} prevents returning to {}",
                effective_floor.tag(),
                off.tag
            ));
        }
    }

    let local_core = (local.major, local.minor, local.patch);

    // Rule 1: newer official OR same core version when local is a pre-release (1-step jump).
    if let Some(off) = &latest_official {
        let off_core = (off.version.major, off.version.minor, off.version.patch);
        if off_core > local_core || (off_core == local_core && local.is_prerelease) {
            let decision = match &latest_prerelease {
                Some(pre) if pre.version.order_key() > off.version.order_key() => {
                    UpdateDecision::BothAvailable {
                        official: off.clone(),
                        prerelease: pre.clone(),
                    }
                }
                _ => UpdateDecision::OfficialOnly {
                    official: off.clone(),
                },
            };
            return UpdateCheckReport {
                decision,
                latest_official,
                latest_prerelease,
                effective_floor,
                rollback_locked,
                rollback_reason,
            };
        }
    }

    // Rule 2: newer pre-release (or same pre-release num with different valid hex SHA on pre-release builds only).
    if let Some(pre) = &latest_prerelease {
        let pre_core = (pre.version.major, pre.version.minor, pre.version.patch);
        let pre_newer = pre_core > local_core
            || (pre_core == local_core
                && local.is_prerelease
                && pre.version.prerelease_num > local.prerelease_num)
            || (pre_core == local_core
                && local.is_prerelease
                && pre.version.prerelease_num == local.prerelease_num
                && match (local.git_sha.as_deref(), pre.commit_sha.as_deref()) {
                    (Some(a), Some(b)) => is_hex_sha(a) && is_hex_sha(b) && !a.eq_ignore_ascii_case(b),
                    _ => false,
                });
        if pre_newer {
            return UpdateCheckReport {
                decision: UpdateDecision::PrereleaseAvailable {
                    prerelease: pre.clone(),
                },
                latest_official,
                latest_prerelease,
                effective_floor,
                rollback_locked,
                rollback_reason,
            };
        }
    }

    // Rule 3: local pre-release is ahead of latest official.
    if local.is_prerelease {
        let ahead = match &latest_official {
            Some(off) => local.order_key() > off.version.order_key(),
            None => true,
        };
        if ahead {
            return UpdateCheckReport {
                decision: UpdateDecision::OnPrereleaseAhead {
                    official: latest_official.clone(),
                },
                latest_official,
                latest_prerelease,
                effective_floor,
                rollback_locked,
                rollback_reason,
            };
        }
    }

    // Rule 4: up to date.
    UpdateCheckReport {
        decision: UpdateDecision::UpToDate,
        latest_official,
        latest_prerelease,
        effective_floor,
        rollback_locked,
        rollback_reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(tag: &str, sha: Option<&str>, lock: Option<&str>) -> ReleaseCandidate {
        ReleaseCandidate {
            tag: tag.to_string(),
            version: AppVersion::parse(tag).unwrap(),
            commit_sha: sha.map(|s| s.to_string()),
            rollback_lock: lock.and_then(AppVersion::parse),
            asset_name: "SHADE-Linux-x64.tar.gz".to_string(),
            asset_url: "https://github.com/sobhanrajabi31/shade/releases/download/x/a".to_string(),
            sums_url: "https://github.com/sobhanrajabi31/shade/releases/download/x/s".to_string(),
            sig_url: "https://github.com/sobhanrajabi31/shade/releases/download/x/g".to_string(),
            published_at: "2027-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn matrix_official_only() {
        let local = AppVersion::parse("0.5.0").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[cand("v0.5.1", None, None)], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::OfficialOnly { .. }));
    }

    #[test]
    fn matrix_both_available() {
        let local = AppVersion::parse("0.5.0").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(
            &local,
            &[cand("v0.5.1", None, None), cand("v0.5.2-test.1", None, None)],
            false,
            &floor,
        );
        assert!(matches!(rep.decision, UpdateDecision::BothAvailable { .. }));
    }

    #[test]
    fn matrix_pre_to_same_official_one_step_jump() {
        let local = AppVersion::parse("0.5.1-test.2").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[cand("v0.5.1", None, None)], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::OfficialOnly { .. }));
    }

    #[test]
    fn matrix_pre_to_newer_pre() {
        let local = AppVersion::parse("0.5.1-test.1").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[cand("v0.5.1-test.2", None, None)], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::PrereleaseAvailable { .. }));
    }

    #[test]
    fn matrix_pre_sha_tie_break_only_on_prerelease() {
        let floor = AppVersion::parse("0.5.0").unwrap();
        let pre_local = AppVersion::parse("0.5.1-test.2+aaaa111").unwrap();
        let pre_rep = evaluate_updates(
            &pre_local,
            &[cand("v0.5.1-test.2", Some("bbbb222"), None)],
            false,
            &floor,
        );
        assert!(matches!(pre_rep.decision, UpdateDecision::PrereleaseAvailable { .. }));

        let off_local = AppVersion::parse("0.5.1+aaaa111").unwrap();
        let off_rep = evaluate_updates(
            &off_local,
            &[cand("v0.5.1", Some("bbbb222"), None)],
            false,
            &floor,
        );
        assert!(matches!(off_rep.decision, UpdateDecision::UpToDate));
    }

    #[test]
    fn matrix_on_prerelease_ahead() {
        let local = AppVersion::parse("0.5.2-test.1").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[cand("v0.5.1", None, None)], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::OnPrereleaseAhead { .. }));
    }

    #[test]
    fn matrix_up_to_date() {
        let local = AppVersion::parse("0.5.1").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[cand("v0.5.1", None, None)], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::UpToDate));
    }

    #[test]
    fn rollback_lock_5_tuple_non_leakage() {
        let pre = AppVersion::parse("0.5.1-test.2").unwrap();
        let off = AppVersion::parse("0.5.1").unwrap();
        assert!(pre.order_key() < off.order_key());
        assert!(is_rollback_allowed(&pre, &off, false, &off).is_err());
        assert!(is_rollback_allowed(&off, &off, false, &off).is_ok());
        let parsed = parse_rollback_lock("Notes\nRollback-Lock: `v0.5.1`\n");
        assert_eq!(parsed.unwrap().tag(), "v0.5.1");
    }
}
