//! Strict Semantic Versioning 2.0.0 parser, formatter, and precedence comparator.

use std::cmp::Ordering;
use std::fmt;

/// A single dot-separated pre-release identifier (SemVer 2.0.0 §9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreId {
    Numeric(u64),
    AlphaNum(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNum(_)) => Ordering::Less,
            (Self::AlphaNum(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNum(a), Self::AlphaNum(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PreId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Numeric(n) => write!(f, "{n}"),
            Self::AlphaNum(s) => f.write_str(s),
        }
    }
}

/// Parsed Semantic Version 2.0.0 value.
#[derive(Debug, Clone)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Vec<PreId>,
    pub build: Option<String>,
}

fn is_valid_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

fn parse_core_num(raw: &str, label: &str) -> Result<u64, String> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid {label} component '{raw}'"));
    }
    if raw.len() > 1 && raw.starts_with('0') {
        return Err(format!("{label} component '{raw}' has leading zero"));
    }
    raw.parse::<u64>()
        .map_err(|_| format!("{label} component '{raw}' overflows u64"))
}

fn parse_prerelease_id(raw: &str) -> Result<PreId, String> {
    if raw.is_empty() {
        return Err("empty pre-release identifier".to_string());
    }
    if !raw.bytes().all(is_valid_ident_char) {
        return Err(format!("invalid character in pre-release identifier '{raw}'"));
    }
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        if raw.len() > 1 && raw.starts_with('0') {
            return Err(format!("numeric pre-release identifier '{raw}' has leading zero"));
        }
        let num = raw
            .parse::<u64>()
            .map_err(|_| format!("numeric pre-release identifier '{raw}' overflows u64"))?;
        Ok(PreId::Numeric(num))
    } else {
        Ok(PreId::AlphaNum(raw.to_string()))
    }
}

impl SemVer {
    /// Parse a strict SemVer 2.0.0 string (optional leading `v` permitted).
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        let rest = trimmed.strip_prefix('v').unwrap_or(trimmed);

        let (without_build, build) = match rest.split_once('+') {
            Some((left, b)) => {
                if b.is_empty() {
                    return Err("empty build metadata".to_string());
                }
                for part in b.split('.') {
                    if part.is_empty() || !part.bytes().all(is_valid_ident_char) {
                        return Err(format!("invalid build metadata identifier '{part}'"));
                    }
                }
                (left, Some(b.to_string()))
            }
            None => (rest, None),
        };

        let (core, pre_str) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };

        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("expected MAJOR.MINOR.PATCH in '{input}'"));
        }

        let major = parse_core_num(parts[0], "major")?;
        let minor = parse_core_num(parts[1], "minor")?;
        let patch = parse_core_num(parts[2], "patch")?;

        let prerelease = match pre_str {
            Some(p) => {
                if p.is_empty() {
                    return Err("empty pre-release section".to_string());
                }
                p.split('.')
                    .map(parse_prerelease_id)
                    .collect::<Result<Vec<_>, _>>()?
            }
            None => Vec::new(),
        };

        Ok(Self {
            major,
            minor,
            patch,
            prerelease,
            build,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.prerelease.is_empty()
    }
}

/// SemVer 2.0.0 §11: build metadata is ignored in equality and precedence.
impl PartialEq for SemVer {
    fn eq(&self, other: &Self) -> bool {
        self.major == other.major
            && self.minor == other.minor
            && self.patch == other.patch
            && self.prerelease == other.prerelease
    }
}

impl Eq for SemVer {}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)) {
            Ordering::Equal => {}
            non_eq => return non_eq,
        }
        match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.prerelease.iter().zip(other.prerelease.iter()) {
                    match a.cmp(b) {
                        Ordering::Equal => continue,
                        non_eq => return non_eq,
                    }
                }
                self.prerelease.len().cmp(&other.prerelease.len())
            }
        }
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.prerelease.is_empty() {
            f.write_str("-")?;
            for (i, id) in self.prerelease.iter().enumerate() {
                if i > 0 {
                    f.write_str(".")?;
                }
                write!(f, "{id}")?;
            }
        }
        if let Some(build) = &self.build {
            write!(f, "+{build}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_semver_and_rejects_invalid() {
        let v = SemVer::parse("v0.2.0-rc.1+abc1234").unwrap();
        assert_eq!(v.major, 0);
        assert_eq!(v.minor, 2);
        assert_eq!(v.patch, 0);
        assert!(v.is_prerelease());
        assert_eq!(v.build.as_deref(), Some("abc1234"));
        assert_eq!(v.to_string(), "0.2.0-rc.1+abc1234");

        assert!(SemVer::parse("01.2.3").is_err());
        assert!(SemVer::parse("1.02.3").is_err());
        assert!(SemVer::parse("1.2").is_err());
        assert!(SemVer::parse("1.2.3-").is_err());
        assert!(SemVer::parse("1.2.3-01").is_err());
        assert!(SemVer::parse("1.2.3+").is_err());
    }

    #[test]
    fn enforces_semver_2_precedence_and_ignores_build_metadata() {
        let a = SemVer::parse("1.0.0+build.1").unwrap();
        let b = SemVer::parse("1.0.0+build.2").unwrap();
        assert_eq!(a, b);

        let chain = [
            "0.2.0-alpha.1",
            "0.2.0-beta.1",
            "0.2.0-rc.1",
            "0.2.0-test",
            "0.2.0",
            "0.2.1",
            "1.0.0",
        ];
        for pair in chain.windows(2) {
            let left = SemVer::parse(pair[0]).unwrap();
            let right = SemVer::parse(pair[1]).unwrap();
            assert!(left < right, "expected {left} < {right}");
        }
    }
}
