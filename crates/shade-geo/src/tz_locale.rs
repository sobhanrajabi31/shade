//! Timezone and locale helpers for offline GeoIP records.

/// Resolve `(locale, accept_language)` from an ISO 3166-1 alpha-2 country code.
pub fn resolve_locale_and_accept_language(country_code: &str) -> (&'static str, &'static str) {
    match country_code.to_ascii_uppercase().as_str() {
        "US" => ("en-US", "en-US,en;q=0.9"),
        "GB" | "UK" => ("en-GB", "en-GB,en;q=0.9"),
        "CA" => ("en-CA", "en-CA,en;q=0.9,fr-CA;q=0.8,fr;q=0.7"),
        "AU" => ("en-AU", "en-AU,en;q=0.9"),
        "NZ" => ("en-NZ", "en-NZ,en;q=0.9"),
        "IE" => ("en-IE", "en-IE,en;q=0.9"),
        "SG" => ("en-SG", "en-SG,en;q=0.9"),
        "ZA" => ("en-ZA", "en-ZA,en;q=0.9"),
        "IN" => ("en-IN", "en-IN,en;q=0.9"),
        "PH" => ("en-PH", "en-PH,en;q=0.9"),
        "DE" => ("de-DE", "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7"),
        "AT" => ("de-AT", "de-AT,de;q=0.9,en-US;q=0.8,en;q=0.7"),
        "CH" => ("de-CH", "de-CH,de;q=0.9,fr-CH;q=0.8,en;q=0.7"),
        "FR" => ("fr-FR", "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7"),
        "BE" => ("fr-BE", "fr-BE,fr;q=0.9,nl-BE;q=0.8,en;q=0.7"),
        "LU" => ("fr-LU", "fr-LU,fr;q=0.9,de-LU;q=0.8,en;q=0.7"),
        "NL" => ("nl-NL", "nl-NL,nl;q=0.9,en-US;q=0.8,en;q=0.7"),
        "ES" => ("es-ES", "es-ES,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "MX" => ("es-MX", "es-MX,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "AR" => ("es-AR", "es-AR,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "CL" => ("es-CL", "es-CL,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "CO" => ("es-CO", "es-CO,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "PE" => ("es-PE", "es-PE,es;q=0.9,en-US;q=0.8,en;q=0.7"),
        "IT" => ("it-IT", "it-IT,it;q=0.9,en-US;q=0.8,en;q=0.7"),
        "PT" => ("pt-PT", "pt-PT,pt;q=0.9,en-US;q=0.8,en;q=0.7"),
        "BR" => ("pt-BR", "pt-BR,pt;q=0.9,en-US;q=0.8,en;q=0.7"),
        "SE" => ("sv-SE", "sv-SE,sv;q=0.9,en-US;q=0.8,en;q=0.7"),
        "NO" => ("nb-NO", "nb-NO,nb;q=0.9,no;q=0.8,en;q=0.7"),
        "DK" => ("da-DK", "da-DK,da;q=0.9,en-US;q=0.8,en;q=0.7"),
        "FI" => ("fi-FI", "fi-FI,fi;q=0.9,en-US;q=0.8,en;q=0.7"),
        "IS" => ("is-IS", "is-IS,is;q=0.9,en;q=0.8"),
        "PL" => ("pl-PL", "pl-PL,pl;q=0.9,en-US;q=0.8,en;q=0.7"),
        "CZ" => ("cs-CZ", "cs-CZ,cs;q=0.9,en-US;q=0.8,en;q=0.7"),
        "SK" => ("sk-SK", "sk-SK,sk;q=0.9,en-US;q=0.8,en;q=0.7"),
        "HU" => ("hu-HU", "hu-HU,hu;q=0.9,en-US;q=0.8,en;q=0.7"),
        "RO" => ("ro-RO", "ro-RO,ro;q=0.9,en-US;q=0.8,en;q=0.7"),
        "BG" => ("bg-BG", "bg-BG,bg;q=0.9,en-US;q=0.8,en;q=0.7"),
        "GR" => ("el-GR", "el-GR,el;q=0.9,en-US;q=0.8,en;q=0.7"),
        "HR" => ("hr-HR", "hr-HR,hr;q=0.9,en;q=0.8"),
        "SI" => ("sl-SI", "sl-SI,sl;q=0.9,en;q=0.8"),
        "RS" => ("sr-RS", "sr-RS,sr;q=0.9,en;q=0.8"),
        "EE" => ("et-EE", "et-EE,et;q=0.9,en;q=0.8"),
        "LV" => ("lv-LV", "lv-LV,lv;q=0.9,en;q=0.8"),
        "LT" => ("lt-LT", "lt-LT,lt;q=0.9,en;q=0.8"),
        "UA" => ("uk-UA", "uk-UA,uk;q=0.9,en-US;q=0.8,en;q=0.7"),
        "RU" => ("ru-RU", "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7"),
        "TR" => ("tr-TR", "tr-TR,tr;q=0.9,en-US;q=0.8,en;q=0.7"),
        "IR" => ("fa-IR", "fa-IR,fa;q=0.9,en-US;q=0.8,en;q=0.7"),
        "AE" => ("ar-AE", "ar-AE,ar;q=0.9,en-US;q=0.8,en;q=0.7"),
        "SA" => ("ar-SA", "ar-SA,ar;q=0.9,en-US;q=0.8,en;q=0.7"),
        "EG" => ("ar-EG", "ar-EG,ar;q=0.9,en;q=0.8"),
        "IL" => ("he-IL", "he-IL,he;q=0.9,en-US;q=0.8,en;q=0.7"),
        "JP" => ("ja-JP", "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7"),
        "KR" => ("ko-KR", "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7"),
        "CN" => ("zh-CN", "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7"),
        "TW" => ("zh-TW", "zh-TW,zh;q=0.9,en-US;q=0.8,en;q=0.7"),
        "HK" => ("zh-HK", "zh-HK,zh;q=0.9,en-GB;q=0.8,en;q=0.7"),
        "TH" => ("th-TH", "th-TH,th;q=0.9,en;q=0.8"),
        "VN" => ("vi-VN", "vi-VN,vi;q=0.9,en;q=0.8"),
        "ID" => ("id-ID", "id-ID,id;q=0.9,en;q=0.8"),
        "MY" => ("ms-MY", "ms-MY,ms;q=0.9,en;q=0.8"),
        "PK" => ("en-PK", "en-PK,en;q=0.9,ur;q=0.8"),
        "MD" => ("ro-MD", "ro-MD,ro;q=0.9,ru;q=0.8,en;q=0.7"),
        "GE" => ("ka-GE", "ka-GE,ka;q=0.9,en;q=0.8"),
        "AM" => ("hy-AM", "hy-AM,hy;q=0.9,en;q=0.8"),
        "KZ" => ("kk-KZ", "kk-KZ,kk;q=0.9,ru;q=0.8,en;q=0.7"),
        _ => ("en-US", "en-US,en;q=0.9"),
    }
}

/// Fallback IANA timezone when an MMDB database omits `location.time_zone`.
pub fn fallback_timezone(
    country_code: &str,
    subdivision: Option<&str>,
    longitude: Option<f64>,
) -> &'static str {
    let cc = country_code.to_ascii_uppercase();
    match cc.as_str() {
        "DE" => "Europe/Berlin",
        "AT" => "Europe/Vienna",
        "CH" => "Europe/Zurich",
        "FR" => "Europe/Paris",
        "BE" => "Europe/Brussels",
        "LU" => "Europe/Luxembourg",
        "NL" => "Europe/Amsterdam",
        "GB" | "UK" => "Europe/London",
        "IE" => "Europe/Dublin",
        "ES" => "Europe/Madrid",
        "PT" => "Europe/Lisbon",
        "IT" => "Europe/Rome",
        "SE" => "Europe/Stockholm",
        "NO" => "Europe/Oslo",
        "DK" => "Europe/Copenhagen",
        "FI" => "Europe/Helsinki",
        "IS" => "Atlantic/Reykjavik",
        "PL" => "Europe/Warsaw",
        "CZ" => "Europe/Prague",
        "SK" => "Europe/Bratislava",
        "HU" => "Europe/Budapest",
        "RO" => "Europe/Bucharest",
        "BG" => "Europe/Sofia",
        "GR" => "Europe/Athens",
        "HR" => "Europe/Zagreb",
        "SI" => "Europe/Ljubljana",
        "RS" => "Europe/Belgrade",
        "EE" => "Europe/Tallinn",
        "LV" => "Europe/Riga",
        "LT" => "Europe/Vilnius",
        "UA" => "Europe/Kyiv",
        "MD" => "Europe/Chisinau",
        "TR" => "Europe/Istanbul",
        "IR" => "Asia/Tehran",
        "AE" => "Asia/Dubai",
        "SA" => "Asia/Riyadh",
        "EG" => "Africa/Cairo",
        "IL" => "Asia/Jerusalem",
        "GE" => "Asia/Tbilisi",
        "AM" => "Asia/Yerevan",
        "IN" => "Asia/Kolkata",
        "PK" => "Asia/Karachi",
        "KZ" => "Asia/Almaty",
        "TH" => "Asia/Bangkok",
        "VN" => "Asia/Ho_Chi_Minh",
        "SG" => "Asia/Singapore",
        "MY" => "Asia/Kuala_Lumpur",
        "ID" => "Asia/Jakarta",
        "PH" => "Asia/Manila",
        "CN" => "Asia/Shanghai",
        "TW" => "Asia/Taipei",
        "HK" => "Asia/Hong_Kong",
        "KR" => "Asia/Seoul",
        "JP" => "Asia/Tokyo",
        "NZ" => "Pacific/Auckland",
        "ZA" => "Africa/Johannesburg",
        "AR" => "America/Argentina/Buenos_Aires",
        "CL" => "America/Santiago",
        "CO" => "America/Bogota",
        "PE" => "America/Lima",
        "US" => us_timezone(subdivision, longitude),
        "CA" => ca_timezone(subdivision, longitude),
        "AU" => au_timezone(subdivision, longitude),
        "RU" => ru_timezone(longitude),
        "BR" => br_timezone(longitude),
        "MX" => mx_timezone(longitude),
        _ => "UTC",
    }
}

fn us_timezone(subdivision: Option<&str>, longitude: Option<f64>) -> &'static str {
    if let Some(sub) = subdivision.map(|s| s.to_ascii_uppercase()) {
        return match sub.as_str() {
            "HI" => "Pacific/Honolulu",
            "AK" => "America/Anchorage",
            "WA" | "OR" | "CA" | "NV" => "America/Los_Angeles",
            "AZ" => "America/Phoenix",
            "ID" | "MT" | "WY" | "UT" | "CO" | "NM" => "America/Denver",
            "ND" | "SD" | "NE" | "KS" | "OK" | "TX" | "MN" | "IA" | "MO" | "AR" | "LA" | "WI"
            | "IL" | "MS" | "AL" | "TN" => "America/Chicago",
            _ => "America/New_York",
        };
    }
    match longitude {
        Some(lon) if lon < -150.0 => "Pacific/Honolulu",
        Some(lon) if lon < -130.0 => "America/Anchorage",
        Some(lon) if lon < -114.0 => "America/Los_Angeles",
        Some(lon) if lon < -102.0 => "America/Denver",
        Some(lon) if lon < -87.0 => "America/Chicago",
        _ => "America/New_York",
    }
}

fn ca_timezone(subdivision: Option<&str>, longitude: Option<f64>) -> &'static str {
    if let Some(sub) = subdivision.map(|s| s.to_ascii_uppercase()) {
        return match sub.as_str() {
            "BC" | "YT" => "America/Vancouver",
            "AB" | "NT" => "America/Edmonton",
            "SK" => "America/Regina",
            "MB" => "America/Winnipeg",
            "ON" | "QC" => "America/Toronto",
            "NB" | "NS" | "PE" => "America/Halifax",
            "NL" => "America/St_Johns",
            _ => "America/Toronto",
        };
    }
    match longitude {
        Some(lon) if lon < -114.0 => "America/Vancouver",
        Some(lon) if lon < -101.0 => "America/Edmonton",
        Some(lon) if lon < -90.0 => "America/Winnipeg",
        Some(lon) if lon < -67.0 => "America/Toronto",
        _ => "America/Halifax",
    }
}

fn au_timezone(subdivision: Option<&str>, longitude: Option<f64>) -> &'static str {
    if let Some(sub) = subdivision.map(|s| s.to_ascii_uppercase()) {
        return match sub.as_str() {
            "WA" => "Australia/Perth",
            "NT" => "Australia/Darwin",
            "SA" => "Australia/Adelaide",
            "QLD" => "Australia/Brisbane",
            "VIC" | "TAS" | "NSW" | "ACT" => "Australia/Sydney",
            _ => "Australia/Sydney",
        };
    }
    match longitude {
        Some(lon) if lon < 129.0 => "Australia/Perth",
        Some(lon) if lon < 141.0 => "Australia/Adelaide",
        _ => "Australia/Sydney",
    }
}

fn ru_timezone(longitude: Option<f64>) -> &'static str {
    match longitude {
        Some(lon) if lon > 110.0 => "Asia/Vladivostok",
        Some(lon) if lon > 75.0 => "Asia/Novosibirsk",
        Some(lon) if lon > 52.0 => "Asia/Yekaterinburg",
        _ => "Europe/Moscow",
    }
}

fn br_timezone(longitude: Option<f64>) -> &'static str {
    match longitude {
        Some(lon) if lon < -60.0 => "America/Manaus",
        _ => "America/Sao_Paulo",
    }
}

fn mx_timezone(longitude: Option<f64>) -> &'static str {
    match longitude {
        Some(lon) if lon < -110.0 => "America/Tijuana",
        _ => "America/Mexico_City",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_known_locales_and_accept_language() {
        let (loc, accept) = resolve_locale_and_accept_language("de");
        assert_eq!(loc, "de-DE");
        assert!(accept.starts_with("de-DE"));

        let (loc, accept) = resolve_locale_and_accept_language("ZZ");
        assert_eq!(loc, "en-US");
        assert_eq!(accept, "en-US,en;q=0.9");
    }

    #[test]
    fn fallback_timezone_handles_single_and_multi_zone_countries() {
        assert_eq!(fallback_timezone("DE", None, None), "Europe/Berlin");
        assert_eq!(fallback_timezone("US", Some("CA"), None), "America/Los_Angeles");
        assert_eq!(fallback_timezone("US", None, Some(-74.0)), "America/New_York");
        assert_eq!(fallback_timezone("AU", Some("WA"), None), "Australia/Perth");
        assert_eq!(fallback_timezone("ZZ", None, None), "UTC");
    }
}
