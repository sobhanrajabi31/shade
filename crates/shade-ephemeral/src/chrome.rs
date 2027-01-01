//! Minimal dark Ghost UI chrome and content stylesheets for S·H·A·D·E.

/// Returns `chrome/userChrome.css` stripping Firefox bloat into a sleek dark Ghost UI.
pub fn render_user_chrome_css() -> &'static str {
    r#"/* S·H·A·D·E Ghost UI — dark minimal chrome */
:root {
  --toolbar-bgcolor: #090d14 !important;
  --lwt-accent-color: #06090f !important;
  --toolbar-color: #e8eef6 !important;
  --toolbar-field-background-color: #111827 !important;
  --toolbar-field-focus-background-color: #0f172a !important;
  --toolbar-field-border-color: #1f2937 !important;
  --toolbar-field-focus-border-color: #38bdf8 !important;
  --toolbar-field-color: #e8eef6 !important;
  --tab-selected-bgcolor: #111827 !important;
}

#navigator-toolbox,
#TabsToolbar,
#nav-bar {
  background-color: #090d14 !important;
  border: none !important;
}

#nav-bar::before {
  content: "S·H·A·D·E · GHOST";
  display: inline-flex;
  align-items: center;
  padding: 0 10px;
  margin-left: 6px;
  margin-right: 4px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.08em;
  color: #38bdf8;
  opacity: 0.92;
  white-space: nowrap;
}

#urlbar-background {
  background-color: #111827 !important;
  border: 1px solid #1f2937 !important;
  border-radius: 8px !important;
}

#urlbar[focused="true"] > #urlbar-background {
  border-color: #38bdf8 !important;
  box-shadow: 0 0 0 1px rgba(56, 189, 248, 0.35) !important;
}

/* Strip non-essential Firefox toolbar bloat */
#fxa-toolbar-menu-button,
#unified-extensions-button,
#firefox-view-button,
#sidebar-button,
#private-browsing-indicator-with-label,
#PersonalToolbar,
#alltabs-button,
#star-button-box,
#reader-mode-button,
#translations-button,
#picture-in-picture-button,
#shopping-sidebar-button {
  display: none !important;
}

/* Strip noisy context-menu entries */
#context-take-screenshot,
#context-sendpagetodevice,
#context-sendlinktodevice,
#context-translate-selection,
#context-inspect-a11y {
  display: none !important;
}

/* Streamline hamburger menu (keep essentials only) */
#appMenu-fxa-status2,
#appMenu-fxa-separator,
#appMenu-passwords-button,
#appMenu-extensions-themes-button,
#appMenu-more-button2,
#appMenu-report-broken-site-button,
#appMenu-help-button2 {
  display: none !important;
}
"#
}

/// Returns `chrome/userContent.css` applying a clean dark background to internal pages.
pub fn render_user_content_css() -> &'static str {
    r#"/* S·H·A·D·E Ghost UI — dark internal pages */
@-moz-document url("about:blank"), url("about:newtab"), url("about:home"), url("about:privatebrowsing") {
  html,
  body {
    background-color: #090d14 !important;
    color: #e8eef6 !important;
  }

  .logo-and-wordmark,
  .promo,
  .info,
  .outer-wrapper .search-wrapper {
    display: none !important;
  }
}
"#
}
