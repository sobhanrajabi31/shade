//! Hardened Firefox / Gecko `user.js` generator for zero-trace ephemeral sessions.

use shade_identity::{OsFamily, Persona, WebRtcMode};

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
    let fpp_overrides = match persona.os {
        OsFamily::Windows => "+AllTargets,-CSSPrefersColorScheme",
        OsFamily::Linux | OsFamily::MacOs => "+AllTargets,-JSDateTimeUTC,-CSSPrefersColorScheme",
    };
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
        // RAM-only capped memory cache (zero disk trace) with forced document revalidation
        // so reloads while Kill-Switch is frozen still hit the gateway and fail closed.
        "user_pref(\"browser.cache.memory.enable\", true);".to_string(),
        "user_pref(\"browser.cache.memory.capacity\", 65536);".to_string(),
        "user_pref(\"browser.cache.memory.max_entry_size\", 5120);".to_string(),
        "user_pref(\"browser.cache.check_doc_frequency\", 1);".to_string(),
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
        // Uniform en-US locale matching stock Firefox ESR Intl/app locale (zero HTTP/JS/Intl mismatch).
        "user_pref(\"intl.accept_languages\", \"en-US, en\");".to_string(),
        "user_pref(\"intl.locale.requested\", \"en-US\");".to_string(),
        "user_pref(\"privacy.spoof_english\", 2);".to_string(),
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
        // Native Gecko C++ Fingerprinting Protection (Windows locks UTC since MSVC ignores TZ env).
        "user_pref(\"privacy.fingerprintingProtection\", true);".to_string(),
        "user_pref(\"privacy.fingerprintingProtection.pbmode\", true);".to_string(),
        format!(
            "user_pref(\"privacy.fingerprintingProtection.overrides\", {});",
            js_str(fpp_overrides)
        ),
        // Phase 5: font allowlist, WebGL debug scrub, network partitioning, and OS-locale seal.
        "user_pref(\"intl.regional_prefs.use_os_locales\", false);".to_string(),
        "user_pref(\"javascript.use_us_english_locale\", true);".to_string(),
        "user_pref(\"layout.css.font-visibility.private\", 1);".to_string(),
        "user_pref(\"layout.css.font-visibility.standard\", 1);".to_string(),
        "user_pref(\"layout.css.font-visibility.trackingprotection\", 1);".to_string(),
        "user_pref(\"layout.css.font-visibility.resistFingerprinting\", 1);".to_string(),
        "user_pref(\"gfx.font_rendering.opentype_svg.enabled\", false);".to_string(),
        "user_pref(\"webgl.enable-debug-renderer-info\", false);".to_string(),
        "user_pref(\"dom.network.enabled\", false);".to_string(),
        "user_pref(\"network.cookie.cookieBehavior\", 5);".to_string(),
        "user_pref(\"privacy.partition.network_state\", true);".to_string(),
        "user_pref(\"privacy.partition.always_partition_third_party_non_cookie_storage\", true);".to_string(),
        "user_pref(\"network.http.referer.XOriginTrimmingPolicy\", 2);".to_string(),
        "user_pref(\"privacy.globalprivacycontrol.enabled\", true);".to_string(),
        "user_pref(\"privacy.donottrackheader.enabled\", false);".to_string(),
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
        // Silence remaining Firefox background network callers (zero idle traffic).
        "user_pref(\"services.settings.server\", \"data:,\");".to_string(),
        "user_pref(\"services.settings.default_bucket\", \"\");".to_string(),
        "user_pref(\"services.settings.poll_interval\", 0);".to_string(),
        "user_pref(\"services.settings.clock_skew_seconds\", 0);".to_string(),
        "user_pref(\"security.remote_settings.crlite_filters.enabled\", false);".to_string(),
        "user_pref(\"security.remote_settings.intermediates.enabled\", false);".to_string(),
        "user_pref(\"security.remote_settings.intermediates.downloads_per_poll\", 0);".to_string(),
        "user_pref(\"security.pki.crlite_mode\", 0);".to_string(),
        "user_pref(\"datareporting.usage.uploadEnabled\", false);".to_string(),
        "user_pref(\"datareporting.dau.cachedUsageProfileGroupID\", \"\");".to_string(),
        "user_pref(\"toolkit.telemetry.pioneer-new-studies-available\", false);".to_string(),
        "user_pref(\"services.blocklist.update_enabled\", false);".to_string(),
        "user_pref(\"extensions.blocklist.enabled\", false);".to_string(),
        "user_pref(\"extensions.blocklist.url\", \"\");".to_string(),
        "user_pref(\"media.gmp-manager.url\", \"\");".to_string(),
        "user_pref(\"media.gmp-provider.enabled\", false);".to_string(),
        "user_pref(\"media.gmp-gmpopenh264.enabled\", false);".to_string(),
        "user_pref(\"media.gmp-gmpopenh264.autoupdate\", false);".to_string(),
        "user_pref(\"extensions.systemAddon.update.enabled\", false);".to_string(),
        "user_pref(\"extensions.systemAddon.update.url\", \"\");".to_string(),
        "user_pref(\"app.update.url\", \"\");".to_string(),
        "user_pref(\"app.update.auto\", false);".to_string(),
        "user_pref(\"browser.region.network.url\", \"\");".to_string(),
        "user_pref(\"browser.region.update.enabled\", false);".to_string(),
        "user_pref(\"browser.search.update\", false);".to_string(),
        "user_pref(\"browser.search.geoip.url\", \"\");".to_string(),
        "user_pref(\"identity.fxaccounts.enabled\", false);".to_string(),
        "user_pref(\"messaging-system.rsexperimentloader.enabled\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.feeds.telemetry\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.telemetry\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.feeds.system.topstories\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.feeds.section.topstories\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.showSponsored\", false);".to_string(),
        "user_pref(\"browser.newtabpage.activity-stream.showSponsoredTopSites\", false);".to_string(),
        "user_pref(\"browser.ping-centre.telemetry\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.server\", \"data:,\");".to_string(),
        "user_pref(\"toolkit.telemetry.archive.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.newProfilePing.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.shutdownPingSender.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.updatePing.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.bhrPing.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.firstShutdownPing.enabled\", false);".to_string(),
        "user_pref(\"toolkit.telemetry.dap_enabled\", false);".to_string(),
        "user_pref(\"toolkit.coverage.opt-out\", true);".to_string(),
        "user_pref(\"toolkit.coverage.endpoint.base\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.blockedURIs.enabled\", false);".to_string(),
        "user_pref(\"browser.safebrowsing.downloads.remote.url\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.mozilla.updateURL\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.mozilla.gethashURL\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.google4.updateURL\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.google4.gethashURL\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.google.updateURL\", \"\");".to_string(),
        "user_pref(\"browser.safebrowsing.provider.google.gethashURL\", \"\");".to_string(),
        "user_pref(\"dom.push.serverURL\", \"\");".to_string(),
        "user_pref(\"browser.contentblocking.report.lockwise.enabled\", false);".to_string(),
        "user_pref(\"browser.contentblocking.report.monitor.enabled\", false);".to_string(),
        "user_pref(\"browser.contentblocking.report.hide_vpn_banner\", true);".to_string(),
        "user_pref(\"browser.contentblocking.report.show_mobile_app\", false);".to_string(),
        "user_pref(\"captivedetect.canonicalURL\", \"\");".to_string(),
        "user_pref(\"browser.topsites.useRemoteSetting\", false);".to_string(),
        "user_pref(\"browser.urlbar.quicksuggest.remoteSettings.enabled\", false);".to_string(),
        "user_pref(\"browser.uitour.enabled\", false);".to_string(),
        "user_pref(\"browser.uitour.url\", \"\");".to_string(),
        "user_pref(\"extensions.webcompat-reporter.enabled\", false);".to_string(),
        "user_pref(\"security.OCSP.enabled\", 0);".to_string(),
        // Performance & low-RAM tuning (proxy concurrency, capped content processes, image/media RAM caps).
        "user_pref(\"network.http.http2.enabled\", true);".to_string(),
        "user_pref(\"network.http.max-persistent-connections-per-proxy\", 96);".to_string(),
        "user_pref(\"network.http.max-persistent-connections-per-server\", 8);".to_string(),
        "user_pref(\"dom.ipc.processCount\", 4);".to_string(),
        "user_pref(\"dom.ipc.processCount.webIsolated\", 2);".to_string(),
        "user_pref(\"browser.tabs.unloadOnLowMemory\", true);".to_string(),
        "user_pref(\"image.mem.discardable\", true);".to_string(),
        "user_pref(\"image.mem.surfacecache.max_size_kb\", 65536);".to_string(),
        "user_pref(\"media.memory_cache_max_size\", 32768);".to_string(),
        "user_pref(\"accessibility.force_disabled\", 1);".to_string(),
        "user_pref(\"browser.sessionhistory.max_entries\", 10);".to_string(),
        "user_pref(\"javascript.options.mem.gc_incremental\", true);".to_string(),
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
