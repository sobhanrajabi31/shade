//! Deterministic, IP-matched browser persona synthesizer for S·H·A·D·E.
//!
//! Produces Gecko-native identity traits only (no Chromium-only `deviceMemory`)
//! with city-radius coordinate jitter and chunked `CAMOU_CONFIG_*` serialization.

use shade_core::GeoProfile;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

/// Host or target OS family advertised by the synthesized persona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsFamily {
    Windows,
    MacOs,
    Linux,
}

impl OsFamily {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    pub fn as_camoufox_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Linux => "linux",
        }
    }
}

/// WebRTC leak-prevention policy applied to the browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebRtcMode {
    /// Disable WebRTC peer connections completely (maximum stealth).
    Off,
    /// Allow WebRTC only through the local gateway proxy with no host candidates.
    ProxyOnly,
}

impl Default for WebRtcMode {
    fn default() -> Self {
        Self::Off
    }
}

/// Viewport / screen geometry aligned to common real-world displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenGeometry {
    pub width: u32,
    pub height: u32,
    pub avail_width: u32,
    pub avail_height: u32,
}

/// Coherent, ephemeral persona synthesized from the active egress GeoIP profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Persona {
    pub session_id: String,
    pub seed: u64,
    pub os: OsFamily,
    pub timezone: String,
    pub locale: String,
    pub accept_language: String,
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: u32,
    pub screen: ScreenGeometry,
    pub hardware_concurrency: u32,
    pub webrtc: WebRtcMode,
}

/// Generate a fresh per-session seed from wall-clock nanos, PID, and stack entropy.
pub fn generate_session_seed() -> u64 {
    let mut hasher = DefaultHasher::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    let stack_marker = 0u8;
    (&stack_marker as *const u8 as usize).hash(&mut hasher);
    hasher.finish()
}

/// Deterministic xorshift64 step for repeatable per-seed persona synthesis.
fn next_u64(state: &mut u64) -> u64 {
    let mut x = if *state == 0 { 0x9e37_79b9_7f4a_7c15 } else { *state };
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn clamp_lat(lat: f64) -> f64 {
    lat.clamp(-85.0, 85.0)
}

fn wrap_lon(lon: f64) -> f64 {
    let mut v = lon;
    while v > 180.0 {
        v -= 360.0;
    }
    while v < -180.0 {
        v += 360.0;
    }
    v
}

fn pick_screen(rng: &mut u64, os: OsFamily) -> ScreenGeometry {
    let taskbar = match os {
        OsFamily::Windows => 40,
        OsFamily::MacOs => 28,
        OsFamily::Linux => 32,
    };
    const PRESETS: [(u32, u32); 4] = [(1920, 1080), (1536, 864), (1440, 900), (1366, 768)];
    let (w, h) = PRESETS[(next_u64(rng) as usize) % PRESETS.len()];
    ScreenGeometry {
        width: w,
        height: h,
        avail_width: w,
        avail_height: h.saturating_sub(taskbar),
    }
}

/// Synthesize a coherent, Gecko-native [`Persona`] from `geo`, `os`, `webrtc`, and `seed`.
pub fn synthesize_persona(geo: &GeoProfile, os: OsFamily, webrtc: WebRtcMode, seed: u64) -> Persona {
    let mut rng = seed;
    let session_id = format!("shade-{:016x}", next_u64(&mut rng));

    // City-radius jitter within ±0.008 degrees (~0.9 km).
    let lat_unit = (next_u64(&mut rng) % 10_001) as f64 / 5_000.0 - 1.0;
    let lon_unit = (next_u64(&mut rng) % 10_001) as f64 / 5_000.0 - 1.0;
    let latitude = clamp_lat(geo.latitude + lat_unit * 0.008);
    let longitude = wrap_lon(geo.longitude + lon_unit * 0.008);
    let accuracy_meters = 25 + (next_u64(&mut rng) % 75) as u32;

    let screen = pick_screen(&mut rng, os);
    const CORES: [u32; 4] = [4, 6, 8, 12];
    let hardware_concurrency = CORES[(next_u64(&mut rng) as usize) % CORES.len()];

    Persona {
        session_id,
        seed,
        os,
        timezone: geo.timezone.clone(),
        locale: geo.locale.clone(),
        accept_language: geo.accept_language.clone(),
        latitude,
        longitude,
        accuracy_meters,
        screen,
        hardware_concurrency,
        webrtc,
    }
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

impl Persona {
    /// Serialize the native S·H·A·D·E Engine JSON configuration (`shade.config.json`).
    pub fn to_shade_config_json(&self) -> String {
        let webrtc_str = match self.webrtc {
            WebRtcMode::Off => "off",
            WebRtcMode::ProxyOnly => "proxy_only",
        };
        format!(
            concat!(
                "{{",
                "\"schema_version\":1,",
                "\"session_id\":{sid},",
                "\"os\":{os},",
                "\"timezone\":{tz},",
                "\"locale\":{locale},",
                "\"accept_language\":{accept_lang},",
                "\"geolocation\":{{\"latitude\":{lat:.6},\"longitude\":{lon:.6},\"accuracy_meters\":{acc}}},",
                "\"screen\":{{\"width\":{sw},\"height\":{sh},\"avail_width\":{aw},\"avail_height\":{ah}}},",
                "\"hardware_concurrency\":{cores},",
                "\"webrtc\":{webrtc}",
                "}}"
            ),
            sid = json_escape(&self.session_id),
            os = json_escape(self.os.as_camoufox_str()),
            tz = json_escape(&self.timezone),
            locale = json_escape(&self.locale),
            accept_lang = json_escape(&self.accept_language),
            lat = self.latitude,
            lon = self.longitude,
            acc = self.accuracy_meters,
            sw = self.screen.width,
            sh = self.screen.height,
            aw = self.screen.avail_width,
            ah = self.screen.avail_height,
            cores = self.hardware_concurrency,
            webrtc = json_escape(webrtc_str),
        )
    }

    /// Serialize Gecko-native Camoufox configuration JSON (no `deviceMemory`).
    pub fn to_camoufox_json(&self) -> String {
        let locale_lang = self.locale.split('-').next().unwrap_or("en");
        let locale_region = self.locale.split('-').nth(1).unwrap_or("US");
        let webrtc_disabled = matches!(self.webrtc, WebRtcMode::Off);
        format!(
            concat!(
                "{{",
                "\"timezone\":{tz},",
                "\"locale:language\":{lang},",
                "\"locale:region\":{region},",
                "\"locale:all\":{accept_lang},",
                "\"geolocation:latitude\":{lat:.6},",
                "\"geolocation:longitude\":{lon:.6},",
                "\"geolocation:accuracy\":{acc},",
                "\"screen.width\":{sw},",
                "\"screen.height\":{sh},",
                "\"screen.availWidth\":{aw},",
                "\"screen.availHeight\":{ah},",
                "\"navigator.hardwareConcurrency\":{cores},",
                "\"navigator.oscpu\":{oscpu},",
                "\"webrtc:disabled\":{webrtc_off},",
                "\"humanize\":true",
                "}}"
            ),
            tz = json_escape(&self.timezone),
            lang = json_escape(locale_lang),
            region = json_escape(locale_region),
            accept_lang = json_escape(&self.accept_language),
            lat = self.latitude,
            lon = self.longitude,
            acc = self.accuracy_meters,
            sw = self.screen.width,
            sh = self.screen.height,
            aw = self.screen.avail_width,
            ah = self.screen.avail_height,
            cores = self.hardware_concurrency,
            oscpu = json_escape(self.os.as_camoufox_str()),
            webrtc_off = if webrtc_disabled { "true" } else { "false" },
        )
    }

    /// Split Camoufox JSON into `CAMOU_CONFIG_1`, `CAMOU_CONFIG_2`, ... env var pairs.
    ///
    /// Uses `1800` chars per chunk on Windows (cmd/env limit safety) and `16000` on Unix.
    pub fn camoufox_env_chunks(&self, is_windows: bool) -> Vec<(String, String)> {
        let max_chunk = if is_windows { 1800 } else { 16_000 };
        let json = self.to_camoufox_json();
        let mut chunks = Vec::new();
        let mut start = 0usize;
        let mut idx = 1usize;
        while start < json.len() {
            let mut end = (start + max_chunk).min(json.len());
            while end > start && !json.is_char_boundary(end) {
                end -= 1;
            }
            chunks.push((format!("CAMOU_CONFIG_{idx}"), json[start..end].to_string()));
            start = end;
            idx += 1;
        }
        chunks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_geo() -> GeoProfile {
        GeoProfile {
            country_code: "DE".to_string(),
            city: "Frankfurt".to_string(),
            timezone: "Europe/Berlin".to_string(),
            locale: "de-DE".to_string(),
            accept_language: "de-DE,de;q=0.9,en;q=0.8".to_string(),
            latitude: 50.1109,
            longitude: 8.6821,
            asn: Some(24940),
            organization: Some("Example ISP".to_string()),
            provider: "ip.sb".to_string(),
        }
    }

    #[test]
    fn synthesize_persona_is_deterministic_with_city_jitter() {
        let geo = sample_geo();
        let a = synthesize_persona(&geo, OsFamily::Windows, WebRtcMode::Off, 42);
        let b = synthesize_persona(&geo, OsFamily::Windows, WebRtcMode::Off, 42);
        assert_eq!(a, b);
        assert!((a.latitude - geo.latitude).abs() <= 0.008001);
        assert!((a.longitude - geo.longitude).abs() <= 0.008001);
        assert!(a.screen.avail_height < a.screen.height);
    }

    #[test]
    fn shade_config_json_has_schema_and_no_device_memory() {
        let p = synthesize_persona(&sample_geo(), OsFamily::Linux, WebRtcMode::ProxyOnly, 99);
        let json = p.to_shade_config_json();
        assert!(json.contains("\"schema_version\":1"));
        assert!(json.contains("\"timezone\":\"Europe/Berlin\""));
        assert!(json.contains("\"webrtc\":\"proxy_only\""));
        assert!(!json.contains("deviceMemory"));
    }

    #[test]
    fn camoufox_json_is_gecko_native_without_device_memory() {
        let p = synthesize_persona(&sample_geo(), OsFamily::Linux, WebRtcMode::Off, 7);
        let json = p.to_camoufox_json();
        assert!(json.contains("\"timezone\":\"Europe/Berlin\""));
        assert!(json.contains("\"webrtc:disabled\":true"));
        assert!(!json.contains("deviceMemory"));
        let chunks = p.camoufox_env_chunks(true);
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].0, "CAMOU_CONFIG_1");
        let reassembled: String = chunks.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(reassembled, json);
    }
}
