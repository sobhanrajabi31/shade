//! RAM-only online GeoIP client (`api.ip.sb` primary, `ipwho.is` fallback).

use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

use shade_core::{GeoProfile, NetworkMode};

use crate::json::{parse_json, JsonValue};
use crate::tz_locale::{fallback_timezone, resolve_locale_and_accept_language};
use crate::GeoError;

const MAX_RESPONSE_BYTES: u64 = 16 * 1024;
const MAX_TEXT_LEN: usize = 96;

/// Allow HTTPS GeoIP queries strictly to `api.ip.sb` and `ipwho.is`.
pub fn is_allowed_geoip_url(url: &str) -> bool {
    url.starts_with("https://api.ip.sb/geoip/") || url.starts_with("https://ipwho.is/")
}

fn validate_country_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}

fn validate_timezone(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.contains("..") {
        return None;
    }
    let valid = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'+' | b'-'));
    if valid {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn sanitize_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    cleaned.chars().take(MAX_TEXT_LEN).collect()
}

fn valid_coord(lat: f64, lon: f64) -> (f64, f64) {
    let safe_lat = if lat.is_finite() && (-90.0..=90.0).contains(&lat) {
        lat
    } else {
        0.0
    };
    let safe_lon = if lon.is_finite() && (-180.0..=180.0).contains(&lon) {
        lon
    } else {
        0.0
    };
    (safe_lat, safe_lon)
}

/// Parse a response from `https://api.ip.sb/geoip/<ip>`.
pub fn parse_ipsb_json(body: &str) -> Result<GeoProfile, GeoError> {
    let root = parse_json(body).map_err(GeoError::Parse)?;
    let obj = root
        .as_object()
        .ok_or_else(|| GeoError::Parse("api.ip.sb payload is not a JSON object".to_string()))?;

    let country_code = obj
        .get("country_code")
        .and_then(JsonValue::as_str)
        .and_then(validate_country_code)
        .unwrap_or_else(|| "US".to_string());

    let city = obj
        .get("city")
        .and_then(JsonValue::as_str)
        .map(sanitize_text)
        .unwrap_or_default();

    let (latitude, longitude) = valid_coord(
        obj.get("latitude").and_then(JsonValue::as_f64).unwrap_or(0.0),
        obj.get("longitude").and_then(JsonValue::as_f64).unwrap_or(0.0),
    );

    let timezone = obj
        .get("timezone")
        .and_then(JsonValue::as_str)
        .and_then(validate_timezone)
        .unwrap_or_else(|| fallback_timezone(&country_code, None, Some(longitude)).to_string());

    let (locale, accept_language) = resolve_locale_and_accept_language(&country_code);
    let asn = obj.get("asn").and_then(JsonValue::as_u32);
    let organization = obj
        .get("asn_organization")
        .or_else(|| obj.get("organization"))
        .or_else(|| obj.get("isp"))
        .and_then(JsonValue::as_str)
        .map(sanitize_text)
        .filter(|s| !s.is_empty());

    Ok(GeoProfile {
        country_code,
        city,
        timezone,
        locale: locale.to_string(),
        accept_language: accept_language.to_string(),
        latitude,
        longitude,
        asn,
        organization,
        provider: "api.ip.sb".to_string(),
    })
}

/// Parse a response from `https://ipwho.is/<ip>`.
pub fn parse_ipwhois_json(body: &str) -> Result<GeoProfile, GeoError> {
    let root = parse_json(body).map_err(GeoError::Parse)?;
    let obj = root
        .as_object()
        .ok_or_else(|| GeoError::Parse("ipwho.is payload is not a JSON object".to_string()))?;

    if obj.get("success").and_then(JsonValue::as_bool) == Some(false) {
        return Err(GeoError::Parse("ipwho.is reported lookup failure".to_string()));
    }

    let country_code = obj
        .get("country_code")
        .and_then(JsonValue::as_str)
        .and_then(validate_country_code)
        .unwrap_or_else(|| "US".to_string());

    let city = obj
        .get("city")
        .and_then(JsonValue::as_str)
        .map(sanitize_text)
        .unwrap_or_default();

    let (latitude, longitude) = valid_coord(
        obj.get("latitude").and_then(JsonValue::as_f64).unwrap_or(0.0),
        obj.get("longitude").and_then(JsonValue::as_f64).unwrap_or(0.0),
    );

    let tz_raw = obj
        .get("timezone")
        .and_then(JsonValue::as_object)
        .and_then(|t| t.get("id"))
        .and_then(JsonValue::as_str);

    let timezone = tz_raw
        .and_then(validate_timezone)
        .unwrap_or_else(|| fallback_timezone(&country_code, None, Some(longitude)).to_string());

    let (locale, accept_language) = resolve_locale_and_accept_language(&country_code);
    let conn = obj.get("connection").and_then(JsonValue::as_object);
    let asn = conn.and_then(|c| c.get("asn")).and_then(JsonValue::as_u32);
    let organization = conn
        .and_then(|c| c.get("org").or_else(|| c.get("isp")))
        .and_then(JsonValue::as_str)
        .map(sanitize_text)
        .filter(|s| !s.is_empty());

    Ok(GeoProfile {
        country_code,
        city,
        timezone,
        locale: locale.to_string(),
        accept_language: accept_language.to_string(),
        latitude,
        longitude,
        asn,
        organization,
        provider: "ipwho.is".to_string(),
    })
}

/// Trust-bounded, RAM-only HTTPS GeoIP client.
pub struct OnlineGeoClient {
    agent: ureq::Agent,
}

impl OnlineGeoClient {
    pub fn new(mode: &NetworkMode, timeout: Duration) -> Result<Self, GeoError> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .max_idle_connections(0)
            .max_idle_connections_per_host(0)
            .redirects(0);

        if let NetworkMode::UpstreamProxy(url) = mode {
            let proxy = ureq::Proxy::new(url)
                .map_err(|err| GeoError::Network(format!("invalid proxy URL: {err}")))?;
            builder = builder.proxy(proxy);
        }

        Ok(Self {
            agent: builder.build(),
        })
    }

    fn fetch_bounded(&self, url: &str) -> Result<String, GeoError> {
        if !is_allowed_geoip_url(url) {
            return Err(GeoError::PolicyDenied(format!(
                "disallowed GeoIP URL: {url}"
            )));
        }

        let resp = self
            .agent
            .get(url)
            .set("Accept", "application/json")
            .set("Connection", "close")
            .call()
            .map_err(|err| GeoError::Network(format!("request to {url} failed: {err}")))?;

        if !is_allowed_geoip_url(resp.get_url()) {
            return Err(GeoError::PolicyDenied(format!(
                "redirected to disallowed host: {}",
                resp.get_url()
            )));
        }

        let mut buf = Vec::with_capacity(1024);
        resp.into_reader()
            .take(MAX_RESPONSE_BYTES)
            .read_to_end(&mut buf)
            .map_err(|err| GeoError::Network(format!("failed reading {url}: {err}")))?;

        String::from_utf8(buf).map_err(|_| GeoError::Parse("non-UTF-8 GeoIP response".to_string()))
    }

    /// Resolve `ip` via `api.ip.sb`, falling back to `ipwho.is` on error/rate-limit.
    pub fn lookup_ip(&self, ip: IpAddr) -> Result<GeoProfile, GeoError> {
        let ipsb_url = format!("https://api.ip.sb/geoip/{ip}");
        let primary_err = match self.fetch_bounded(&ipsb_url).and_then(|b| parse_ipsb_json(&b)) {
            Ok(profile) => return Ok(profile),
            Err(err) => err,
        };

        let fallback_url = format!("https://ipwho.is/{ip}");
        self.fetch_bounded(&fallback_url)
            .and_then(|b| parse_ipwhois_json(&b))
            .map_err(|fb_err| GeoError::Network(format!("{primary_err}; fallback: {fb_err}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipsb_response() {
        let sample = r#"{
            "country_code": "us",
            "city": "San Francisco",
            "timezone": "America\/Los_Angeles",
            "latitude": 37.7749,
            "longitude": -122.4194,
            "asn": 13335,
            "asn_organization": "Cloudflare, Inc."
        }"#;
        let geo = parse_ipsb_json(sample).unwrap();
        assert_eq!(geo.country_code, "US");
        assert_eq!(geo.city, "San Francisco");
        assert_eq!(geo.timezone, "America/Los_Angeles");
        assert_eq!(geo.locale, "en-US");
        assert_eq!(geo.asn, Some(13335));
        assert_eq!(geo.organization.as_deref(), Some("Cloudflare, Inc."));
        assert_eq!(geo.provider, "api.ip.sb");
    }

    #[test]
    fn parses_ipwhois_response_and_rejects_failure() {
        let ok = r#"{
            "success": true,
            "country_code": "DE",
            "city": "Frankfurt",
            "latitude": 50.1109,
            "longitude": 8.6821,
            "timezone": {"id": "Europe/Berlin"},
            "connection": {"asn": 24940, "org": "Hetzner Online GmbH"}
        }"#;
        let geo = parse_ipwhois_json(ok).unwrap();
        assert_eq!(geo.country_code, "DE");
        assert_eq!(geo.city, "Frankfurt");
        assert_eq!(geo.timezone, "Europe/Berlin");
        assert_eq!(geo.asn, Some(24940));
        assert_eq!(geo.organization.as_deref(), Some("Hetzner Online GmbH"));
        assert_eq!(geo.provider, "ipwho.is");

        let fail = r#"{"success": false, "message": "reserved range"}"#;
        assert!(parse_ipwhois_json(fail).is_err());
    }

    #[test]
    fn sanitizes_invalid_timezone_and_enforces_allowlist() {
        let malicious = r#"{"country_code":"DE","timezone":"../../etc/passwd","latitude":999,"longitude":0}"#;
        let geo = parse_ipsb_json(malicious).unwrap();
        assert_eq!(geo.timezone, "Europe/Berlin");
        assert_eq!(geo.latitude, 0.0);

        assert!(is_allowed_geoip_url("https://api.ip.sb/geoip/1.1.1.1"));
        assert!(is_allowed_geoip_url("https://ipwho.is/1.1.1.1"));
        assert!(!is_allowed_geoip_url("http://api.ip.sb/geoip/1.1.1.1"));
        assert!(!is_allowed_geoip_url("https://evil.com/geoip/1.1.1.1"));
    }
}
