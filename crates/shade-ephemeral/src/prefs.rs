//! Hardened Firefox / Gecko `user.js` generator for zero-trace ephemeral sessions.

use shade_identity::{Persona, WebRtcMode};

fn js_str(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Render a hardened `user.js` locking all egress to the local S·H·A·D·E SOCKS5 gateway.
pub fn render_user_js(gateway_port: u16, persona: &Persona) -> String {
    render_user_js_with_hud(gateway_port, None, persona)
}

/// Render `user.js` with an optional narrow `no_proxies_on` bypass ONLY for `127.0.0.1:<hud_port>`.
pub fn render_user_js_with_hud(gateway_port: u16, hud_port: Option<u16>, persona: &Persona) -> String {
    let no_proxies_on = match hud_port {
        Some(p) => format!("127.0.0.1:{p}"),
        None => String::new(),
    };
    let mut lines = vec![
        "// S·H·A·D·E ephemeral Ghost profile (auto-generated, zero-trace)".to_string(),
        // Local fail-closed SOCKS5 gateway (remote DNS, localhost hijack allowed for tests).
        "user_pref(\"network.proxy.type\", 1);".to_string(),
        "user_pref(\"network.proxy.socks\", \"127.0.0.1\");".to_string(),
        format!("user_pref(\"network.proxy.socks_port\", {gateway_port});"),
        "user_pref(\"network.proxy.socks_version\", 5);".to_string(),
        "user_pref(\"network.proxy.socks_remote_dns\", true);".to_string(),
        "user_pref(\"network.proxy.allow_hijacking_localhost\", true);".to_string(),
        format!("user_pref(\"network.proxy.no_proxies_on\", {});", js_str(&no_proxies_on)),
        "user_pref(\"network.proxy.share_proxy_settings\", false);".to_string(),
        "user_pref(\"network.proxy.failover_direct\", false);".to_string(),
        // Disable HTTP/3 (QUIC/UDP bypass risk), IPv6, and browser-native TRR DoH.
        "user_pref(\"network.http.http3.enabled\", false);".to_string(),
        "user_pref(\"network.dns.disableIPv6\", true);".to_string(),
        "user_pref(\"network.trr.mode\", 5);".to_string(),
        "user_pref(\"network.dns.echconfig.enabled\", false);".to_string(),
        // Disable prefetching, speculative connections, and captive portal probes.
        "user_pref(\"network.prefetch-next\", false);".to_string(),
        "user_pref(\"network.dns.disablePrefetch\", true);".to_string(),
        "user_pref(\"network.predictor.enabled\", false);".to_string(),
        "user_pref(\"network.http.speculative-parallel-limit\", 0);".to_string(),
        "user_pref(\"network.captive-portal-service.enabled\", false);".to_string(),
        "user_pref(\"network.connectivity-service.enabled\", false);".to_string(),
        // Disable OS geolocation / Wi-Fi BSSID scanning and hardware fingerprinting APIs.
        "user_pref(\"geo.enabled\", false);".to_string(),
        "user_pref(\"geo.provider.use_geoclue\", false);".to_string(),
        "user_pref(\"geo.provider.use_gpsd\", false);".to_string(),
        "user_pref(\"geo.provider.use_corelocation\", false);".to_string(),
        "user_pref(\"dom.battery.enabled\", false);".to_string(),
        "user_pref(\"device.sensors.enabled\", false);".to_string(),
        "user_pref(\"dom.webaudio.enabled\", true);".to_string(),
        // Zero-trace storage and session state.
        "user_pref(\"browser.privatebrowsing.autostart\", true);".to_string(),
        "user_pref(\"browser.cache.disk.enable\", false);".to_string(),
        "user_pref(\"browser.cache.memory.enable\", false);".to_string(),
        "user_pref(\"browser.sessionhistory.max_total_viewers\", 0);".to_string(),
        "user_pref(\"network.http.altsvc.enabled\", false);".to_string(),
        "user_pref(\"network.http.altsvc.oe\", false);".to_string(),
        "user_pref(\"browser.sessionstore.resume_from_crash\", false);".to_string(),
        "user_pref(\"places.history.enabled\", false);".to_string(),
        "user_pref(\"browser.formfill.enable\", false);".to_string(),
        "user_pref(\"signon.rememberSignons\", false);".to_string(),
        "user_pref(\"dom.serviceWorkers.enabled\", false);".to_string(),
        // Disable telemetry, studies, crash reports, and background updates.
        "user_pref(\"toolkit.telemetry.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.unified\", false);".to_string(),
        "user_pref(\"datareporting.healthreport.uploadEnabled\", false);".to_string(),
        "user_pref(\"datareporting.policy.dataSubmissionEnabled\", false);".to_string(),
        "user_pref(\"app.shield.optoutstudies.enabled\", false);".to_string(),
        "user_pref(\"browser.discovery.enabled\", false);".to_string(),
        "user_pref(\"app.update.enabled\", false);".to_string(),
        // Locale matched to active egress GeoIP profile.
        format!("user_pref(\"intl.accept_languages\", {});", js_str(&persona.accept_language)),
        format!("user_pref(\"intl.locale.requested\", {});", js_str(&persona.locale)),
        // Allow future Ghost UI chrome stylesheets.
        "user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);".to_string(),
        // Skip first-run welcome, Terms of Use modal, and telemetry prompts.
        "user_pref(\"browser.shell.checkDefaultBrowser\", false);".to_string(),
        "user_pref(\"browser.aboutwelcome.enabled\", false);".to_string(),
        "user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");".to_string(),
        "user_pref(\"termsofuse.bypassNotification\", true);".to_string(),
        "user_pref(\"termsofuse.acceptedVersion\", 99);".to_string(),
        "user_pref(\"datareporting.policy.dataSubmissionPolicyBypassNotification\", true);".to_string(),
        "user_pref(\"datareporting.policy.firstRunURL\", \"\");".to_string(),
        "user_pref(\"browser.startup.homepage\", \"about:blank\");".to_string(),
        "user_pref(\"browser.newtabpage.enabled\", false);".to_string(),
        "user_pref(\"browser.newtab.preload\", false);".to_string(),
        "user_pref(\"browser.toolbars.bookmarks.visibility\", \"never\");".to_string(),
        // Dark Ghost UI palette defaults.
        "user_pref(\"ui.systemUsesDarkTheme\", 1);".to_string(),
        "user_pref(\"layout.css.prefers-color-scheme.content-override\", 0);".to_string(),
        // Native Gecko C++ Fingerprinting Protection (keep IP-matched TZ & dark theme).
        "user_pref(\"privacy.fingerprintingProtection\", true);".to_string(),
        "user_pref(\"privacy.fingerprintingProtection.pbmode\", true);".to_string(),
        "user_pref(\"privacy.fingerprintingProtection.overrides\", \"+AllTargets,-JSDateTimeUTC,-CSSPrefersColorScheme\");".to_string(),
        // Strip Mozilla/Google cloud services, AI/ML, translations, Safe Browsing, Push, and Pocket/Relay.
        "user_pref(\"browser.ml.enable\", false);".to_string(),
        "user_pref(\"browser.ml.chat.enabled\", false);".to_string(),
        "user_pref(\"browser.ml.linkPreview.enabled\", false);".to_string(),
        "user_pref(\"browser.tabs.groups.smart.enabled\", false);".to_string(),
        "user_pref(\"browser.translations.enable\", false);".to_string(),
        "user_pref(\"browser.translations.automaticallyPopup\", false);".to_string(),
        "user_pref(\"browser.safebrowsing.malware.enabled\", false);".to_string(),
        "user_pref(\"browser.safebrowsing.phishing.enabled\", false);".to_string(),
        "user_pref(\"browser.safebrowsing.downloads.enabled\", false);".to_string(),
        "user_pref(\"browser.safebrowsing.downloads.remote.enabled\", false);".to_string(),
        "user_pref(\"dom.push.enabled\", false);".to_string(),
        "user_pref(\"dom.push.connection.enabled\", false);".to_string(),
        "user_pref(\"extensions.update.enabled\", false);".to_string(),
        "user_pref(\"extensions.update.autoUpdateDefault\", false);".to_string(),
        "user_pref(\"extensions.getAddons.showPane\", false);".to_string(),
        "user_pref(\"extensions.getAddons.cache.enabled\", false);".to_string(),
        "user_pref(\"extensions.htmlaboutaddons.recommendations.enabled\", false);".to_string(),
        "user_pref(\"app.normandy.enabled\", false);".to_string(),
        "user_pref(\"browser.topsites.contile.enabled\", false);".to_string(),
        "user_pref(\"browser.urlbar.quicksuggest.enabled\", false);".to_string(),
        "user_pref(\"browser.urlbar.merino.enabled\", false);".to_string(),
        "user_pref(\"extensions.pocket.enabled\", false);".to_string(),
        "user_pref(\"signon.firefoxRelay.feature\", \"disabled\");".to_string(),
        "user_pref(\"browser.shopping.experience2023.enabled\", false);".to_string(),
        // Strip URL bar suggestions/leaks, Reader View, PiP, and Screenshots.
        "user_pref(\"browser.search.suggest.enabled\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.searches\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.topsites\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.sponsored\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.quicksuggest.sponsored\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.quicksuggest.nonsponsored\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.quickactions\", false);".to_string(),
        "user_pref(\"browser.urlbar.suggest.engines\", false);".to_string(),
        "user_pref(\"browser.urlbar.speculativeConnect.enabled\", false);".to_string(),
        "user_pref(\"reader.parse-on-load.enabled\", false);".to_string(),
        "user_pref(\"media.videocontrols.picture-in-picture.video-toggle.enabled\", false);".to_string(),
        "user_pref(\"extensions.screenshots.disabled\", true);".to_string(),
        // Disable camera/mic, notifications, Beacon/pings, unused hardware APIs, DRM, and spellcheck.
        "user_pref(\"media.navigator.enabled\", false);".to_string(),
        "user_pref(\"media.getusermedia.screensharing.enabled\", false);".to_string(),
        "user_pref(\"dom.webnotifications.enabled\", false);".to_string(),
        "user_pref(\"permissions.default.desktop-notification\", 2);".to_string(),
        "user_pref(\"beacon.enabled\", false);".to_string(),
        "user_pref(\"browser.send_pings\", false);".to_string(),
        "user_pref(\"dom.gamepad.enabled\", false);".to_string(),
        "user_pref(\"dom.webmidi.enabled\", false);".to_string(),
        "user_pref(\"dom.vr.enabled\", false);".to_string(),
        "user_pref(\"dom.webxr.enabled\", false);".to_string(),
        "user_pref(\"media.webspeech.synth.enabled\", false);".to_string(),
        "user_pref(\"media.webspeech.recognition.enable\", false);".to_string(),
        "user_pref(\"dom.webgpu.enabled\", false);".to_string(),
        "user_pref(\"media.eme.enabled\", false);".to_string(),
        "user_pref(\"media.gmp-widevinecdm.enabled\", false);".to_string(),
        "user_pref(\"layout.spellcheckDefault\", 0);".to_string(),
        // Preserve clipboard compatibility, isolated PDF.js, and ask-before-download.
        "user_pref(\"dom.event.clipboardevents.enabled\", true);".to_string(),
        "user_pref(\"pdfjs.disabled\", false);".to_string(),
        "user_pref(\"browser.download.useDownloadDir\", false);".to_string(),
        "user_pref(\"browser.download.start_downloads_in_tmp_dir\", true);".to_string(),
    ];

    match persona.webrtc {
        WebRtcMode::Off => {
            lines.push("user_pref(\"media.peerconnection.enabled\", false);".to_string());
            lines.push("user_pref(\"media.peerconnection.ice.no_host\", true);".to_string());
        }
        WebRtcMode::ProxyOnly => {
            lines.push("user_pref(\"media.peerconnection.enabled\", true);".to_string());
            lines.push("user_pref(\"media.peerconnection.ice.proxy_only_if_behind_proxy\", true);".to_string());
            lines.push("user_pref(\"media.peerconnection.ice.no_host\", true);".to_string());
            lines.push("user_pref(\"media.peerconnection.ice.default_address_only\", true);".to_string());
        }
    }

    lines.join("\n") + "\n"
}
