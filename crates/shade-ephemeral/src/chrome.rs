//! Minimal dark Ghost UI chrome, stripped `about:preferences`, and internal page stylesheets.

/// Returns `chrome/userChrome.css` stripping Firefox bloat into a sleek dark Ghost UI.
pub fn render_user_chrome_css() -> &'static str {
    r#"/* S·H·A·D·E Ghost UI — pure minimal dark chrome */
:root {
  --toolbar-bgcolor: #070b11 !important;
  --lwt-accent-color: #05080d !important;
  --toolbar-color: #e4ebf5 !important;
  --toolbar-field-background-color: #0d131d !important;
  --toolbar-field-focus-background-color: #0f172a !important;
  --toolbar-field-border-color: #1c2636 !important;
  --toolbar-field-focus-border-color: #38bdf8 !important;
  --toolbar-field-color: #e4ebf5 !important;
  --tab-selected-bgcolor: #0d131d !important;
}

#navigator-toolbox,
#TabsToolbar,
#nav-bar {
  background-color: #070b11 !important;
  border: none !important;
}

#nav-bar::before {
  content: "S·H·A·D·E";
  display: inline-flex;
  align-items: center;
  padding: 0 10px;
  margin-left: 6px;
  margin-right: 4px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.14em;
  color: #38bdf8;
  opacity: 0.94;
  white-space: nowrap;
}

#urlbar-background {
  background-color: #0d131d !important;
  border: 1px solid #1c2636 !important;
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
#shopping-sidebar-button,
#library-button,
#history-panelmenu,
#bookmarks-menu-button,
#tracking-protection-icon-container {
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

/* Streamline hamburger menu (keep pure browsing essentials only) */
#appMenu-fxa-status2,
#appMenu-fxa-separator,
#appMenu-sync-button,
#appMenu-passwords-button,
#appMenu-extensions-themes-button,
#appMenu-bookmarks-button,
#appMenu-history-button,
#appMenu-downloads-button,
#appMenu-library-button,
#appMenu-new-private-window-button2,
#appMenu-more-button2,
#appMenu-report-broken-site-button,
#appMenu-help-button2,
#appMenu-about-button {
  display: none !important;
}
"#
}

/// Returns `chrome/userContent.css` styling internal pages and stripping `about:preferences`.
pub fn render_user_content_css() -> &'static str {
    r#"/* S·H·A·D·E Ghost UI — dark internal pages */
@-moz-document url("about:blank"), url("about:newtab"), url("about:home"), url("about:privatebrowsing") {
  html,
  body {
    background-color: #070b11 !important;
    color: #e4ebf5 !important;
  }

  .logo-and-wordmark,
  .promo,
  .info,
  .outer-wrapper .search-wrapper {
    display: none !important;
  }
}

/* Strip unused Firefox Settings categories and locked sections */
@-moz-document url-prefix("about:preferences") {
  html,
  body,
  .main-content,
  .navigation {
    background-color: #070b11 !important;
    color: #e4ebf5 !important;
  }

  #category-sync,
  #category-home,
  #category-search,
  #category-more-from-mozilla,
  #category-experimental,
  #startupGroup,
  #defaultBrowserBox,
  #updateBox,
  #updatesGroup,
  #connectionGroup,
  #passwordsGroup,
  #historyGroup,
  #dataCollectionGroup,
  #firefoxAccountGroup,
  #addressbarGroup {
    display: none !important;
  }
}
"#
}
