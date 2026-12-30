//! RAM-only online GeoIP lookup engine for S·H·A·D·E.

mod json;
pub mod online;
pub mod tz_locale;

pub use online::OnlineGeoClient;

/// Errors produced when querying or parsing online GeoIP metadata.
#[derive(Debug)]
pub enum GeoError {
    Network(String),
    Parse(String),
    PolicyDenied(String),
}

impl std::fmt::Display for GeoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(msg) => write!(f, "GeoIP network error: {msg}"),
            Self::Parse(msg) => write!(f, "GeoIP parse error: {msg}"),
            Self::PolicyDenied(msg) => write!(f, "GeoIP policy denied: {msg}"),
        }
    }
}

impl std::error::Error for GeoError {}
