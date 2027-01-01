//! Shared cross-platform auto-updater core for S·H·A·D·E.
//!
//! Used identically by both `shade` (Program 1) and `shade-updater` (Program 2).

pub mod github;
pub mod ipc;
pub mod platform;
pub mod security;
pub mod version;

pub use github::{build_agent, check_for_updates, platform_asset_name, stage_release};
pub use ipc::{default_ipc_endpoint, generate_exit_token, ipc_ping, ipc_request_exit, IpcHandle, IpcServer};
pub use platform::{
    data_dir, extract_update_binaries, launch_updater_silent, retry_fs_op, startup_hygiene,
    sync_version_file, wait_for_exit_safe,
};
pub use security::{
    ct_eq, fetch_bytes_capped, hex_decode, hex_encode, parse_sha256sums, stream_download_verified,
    validate_sha256_hex, validate_staged_path, validate_target_filename, validate_update_url,
    verify_ed25519_sig, ALLOWED_HOSTS, MAX_API_JSON_BYTES, MAX_ASSET_MB_CAP, MAX_SIG_BYTES,
    MAX_SUMS_BYTES, MIN_ASSET_MB,
};
pub use version::{
    evaluate_updates, is_rollback_allowed, parse_rollback_lock, AppVersion, ReleaseCandidate,
    UpdateCheckReport, UpdateDecision, LOCK_ROLLBACK, MAX_ASSET_MB, MIN_ROLLBACK_VERSION,
    REPO_SLUG, UPDATER_PUBKEY_HEX,
};
