//! Offline GeoIP lookup engine for S·H·A·D·E.

pub mod mmdb;
pub mod sha256;
pub mod sync;
pub mod tz_locale;

use std::net::IpAddr;
use std::path::Path;

use shade_core::GeoProfile;

use crate::mmdb::{MmdbError, MmdbReader};
use crate::tz_locale::{fallback_timezone, resolve_locale_and_accept_language};

/// Errors produced when loading or querying an offline GeoIP database.
#[derive(Debug)]
pub enum GeoError {
    Io(std::io::Error),
    InvalidDatabase(String),
    UnsupportedFormat(String),
    Sync(String),
}

impl std::fmt::Display for GeoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "GeoIP I/O error: {err}"),
            Self::InvalidDatabase(msg) => write!(f, "invalid GeoIP database: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported GeoIP format: {msg}"),
            Self::Sync(msg) => write!(f, "GeoIP sync error: {msg}"),
        }
    }
}

impl std::error::Error for GeoError {}

impl From<std::io::Error> for GeoError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<MmdbError> for GeoError {
    fn from(err: MmdbError) -> Self {
        match err {
            MmdbError::InvalidDatabase(msg) => Self::InvalidDatabase(msg),
            MmdbError::UnsupportedFormat(msg) => Self::UnsupportedFormat(msg),
        }
    }
}

/// Offline MMDB-backed GeoIP database (MaxMind GeoLite2-City / DB-IP City Lite).
pub struct GeoDatabase {
    reader: MmdbReader,
}

impl GeoDatabase {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, GeoError> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, GeoError> {
        Ok(Self {
            reader: MmdbReader::from_bytes(bytes)?,
        })
    }

    pub fn database_type(&self) -> &str {
        self.reader.database_type()
    }

    pub fn lookup(&self, ip: IpAddr) -> Result<Option<GeoProfile>, GeoError> {
        let Some(raw) = self.reader.lookup_raw(ip)? else {
            return Ok(None);
        };

        let country_code = raw.country_code.unwrap_or_else(|| "US".to_string());
        let city = raw.city.unwrap_or_default();
        let (locale, accept_language) = resolve_locale_and_accept_language(&country_code);
        let timezone = raw.timezone.unwrap_or_else(|| {
            fallback_timezone(
                &country_code,
                raw.subdivision_code.as_deref(),
                raw.longitude,
            )
            .to_string()
        });

        Ok(Some(GeoProfile {
            country_code,
            city,
            timezone,
            locale: locale.to_string(),
            accept_language: accept_language.to_string(),
            latitude: raw.latitude.unwrap_or(0.0),
            longitude: raw.longitude.unwrap_or(0.0),
        }))
    }
}
