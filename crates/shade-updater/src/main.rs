//! Standalone dual-mode updater binary (`shade-updater`) for S·H·A·D·E.
//!
//! - Mode A (`--silent`): App-initiated atomic swap with health-check auto-rollback.
//! - Mode B (interactive): Console recovery / manual update without auto-relaunch.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use shade_net::resolve_network_mode;
use shade_updater_core::github::{check_for_updates, stage_release};
use shade_updater_core::ipc::{default_ipc_endpoint, ipc_ping, ipc_request_exit};
use shade_updater_core::platform::{
    data_dir, extract_update_binaries, retry_fs_op, wait_for_exit_safe,
};
use shade_updater_core::security::{
    validate_sha256_hex, validate_staged_path, validate_target_filename, verify_file_sha256_ct,
};
use shade_updater_core::version::{AppVersion, ReleaseCandidate, UpdateDecision};

const HEALTH_TIMEOUT: Duration = Duration::from_secs(10);
const HEALTH_HOLD: Duration = Duration::from_millis(1500);

#[derive(Debug)]
struct SilentArgs {
    pid: u32,
    install_dir: PathBuf,
    target: String,
    staged: PathBuf,
    staging_dir: PathBuf,
    sha256: String,
    ipc: String,
    token_stdin: bool,
}

fn parse_silent_args(args: &[String]) -> Result<Option<SilentArgs>, String> {
    if !args.iter().any(|a| a == "--silent") {
        return Ok(None);
    }
    let mut pid: Option<u32> = None;
    let mut install_dir: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut staged: Option<PathBuf> = None;
    let mut staging_dir: Option<PathBuf> = None;
    let mut sha256: Option<String> = None;
    let mut ipc: Option<String> = None;
    let mut token_stdin = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--silent" => {}
            "--token-stdin" => token_stdin = true,
            "--pid" => {
                i += 1;
                pid = Some(
                    args.get(i)
                        .ok_or("missing --pid value")?
                        .parse()
                        .map_err(|_| "invalid --pid")?,
                );
            }
            "--install-dir" => {
                i += 1;
                install_dir = Some(PathBuf::from(args.get(i).ok_or("missing --install-dir")?));
            }
            "--target" => {
                i += 1;
                target = Some(args.get(i).ok_or("missing --target")?.clone());
            }
            "--staged" => {
                i += 1;
                staged = Some(PathBuf::from(args.get(i).ok_or("missing --staged")?));
            }
            "--staging-dir" => {
                i += 1;
                staging_dir = Some(PathBuf::from(args.get(i).ok_or("missing --staging-dir")?));
            }
            "--sha256" => {
                i += 1;
                sha256 = Some(args.get(i).ok_or("missing --sha256")?.clone());
            }
            "--ipc" => {
                i += 1;
                ipc = Some(args.get(i).ok_or("missing --ipc")?.clone());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }

    Ok(Some(SilentArgs {
        pid: pid.ok_or("missing --pid")?,
        install_dir: install_dir.ok_or("missing --install-dir")?,
        target: target.ok_or("missing --target")?,
        staged: staged.ok_or("missing --staged")?,
        staging_dir: staging_dir.ok_or("missing --staging-dir")?,
        sha256: sha256.ok_or("missing --sha256")?,
        ipc: ipc.ok_or("missing --ipc")?,
        token_stdin,
    }))
}

fn read_token_stdin() -> Result<String, String> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|err| format!("failed reading token from stdin: {err}"))?;
    let token = line.trim().to_string();
    if token.is_empty() {
        return Err("empty exit token on stdin".to_string());
    }
    Ok(token)
}

fn atomic_swap_file(new_file: &Path, target: &Path, backup: &Path) -> io::Result<()> {
    if backup.exists() {
        let _ = retry_fs_op(|| fs::remove_file(backup));
    }
    if target.exists() {
        retry_fs_op(|| fs::rename(target, backup))?;
    }
    if let Err(err) = retry_fs_op(|| fs::copy(new_file, target)) {
        if backup.exists() {
            let _ = retry_fs_op(|| fs::rename(backup, target));
        }
        return Err(err);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(target) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(target, perms);
        }
    }
    Ok(())
}

fn rollback_backup(target: &Path, backup: &Path) {
    if !backup.exists() {
        return;
    }
    let _ = retry_fs_op(|| {
        if target.exists() {
            let _ = fs::remove_file(target);
        }
        fs::rename(backup, target)
    });
}

fn run_silent(args: SilentArgs) -> Result<(), String> {
    if !args.token_stdin {
        return Err("--token-stdin is required in --silent mode".to_string());
    }
    if !validate_sha256_hex(&args.sha256) {
        return Err("invalid --sha256 (must be 64 hex chars)".to_string());
    }
    validate_target_filename(&args.target)?;
    let staged_canon = validate_staged_path(&args.staged, &args.staging_dir)?;

    let exit_token = read_token_stdin()?;
    verify_file_sha256_ct(&staged_canon, &args.sha256)?;

    let target_exe = args.install_dir.join(&args.target);
    let backup_exe = args.install_dir.join(format!("{}.old", args.target));

    let _ = ipc_request_exit(&args.ipc, &exit_token);
    let _ = wait_for_exit_safe(args.pid, &target_exe, &args.ipc, Duration::from_secs(15));

    let extract_dir = args.staging_dir.join("extracted");
    let extracted = extract_update_binaries(&staged_canon, &extract_dir)?;

    let new_main = extracted
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(args.target.as_str()))
        .ok_or_else(|| format!("target binary {} not found in archive", args.target))?;

    atomic_swap_file(new_main, &target_exe, &backup_exe)
        .map_err(|err| format!("failed to install {}: {err}", target_exe.display()))?;

    // Best-effort swap of sibling updater if running from data_dir copy.
    let updater_name = if cfg!(target_os = "windows") {
        "shade-updater.exe"
    } else {
        "shade-updater"
    };
    if let Some(new_upd) = extracted
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(updater_name))
    {
        let target_upd = args.install_dir.join(updater_name);
        let backup_upd = args.install_dir.join(format!("{updater_name}.old"));
        if std::env::current_exe().ok().as_deref() != Some(target_upd.as_path()) {
            let _ = atomic_swap_file(new_upd, &target_upd, &backup_upd);
        }
    }

    // Relaunch with post-launch health-check auto-rollback.
    let mut child = match Command::new(&target_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            rollback_backup(&target_exe, &backup_exe);
            let _ = Command::new(&target_exe).spawn();
            return Err(format!("relaunch failed, rolled back: {err}"));
        }
    };

    let deadline = Instant::now() + HEALTH_TIMEOUT;
    let mut healthy = false;
    let mut pong_since: Option<Instant> = None;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if ipc_ping(&args.ipc) {
            let since = *pong_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= HEALTH_HOLD {
                healthy = true;
                break;
            }
        } else {
            pong_since = None;
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    if !healthy {
        let _ = child.kill();
        let _ = child.wait();
        rollback_backup(&target_exe, &backup_exe);
        let _ = Command::new(&target_exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return Err("new version failed health-check; rolled back to previous binary".to_string());
    }

    let _ = fs::remove_dir_all(&extract_dir);
    Ok(())
}

fn detect_installed_version(install_dir: &Path, ddir: &Path) -> Option<AppVersion> {
    let exe_name = if cfg!(target_os = "windows") {
        "shade.exe"
    } else {
        "shade"
    };
    let exe = install_dir.join(exe_name);
    if exe.is_file() {
        if let Ok(out) = Command::new(&exe).arg("--version").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(v) = AppVersion::parse(text.trim()) {
                    return Some(v);
                }
            }
        }
    }
    if let Ok(text) = fs::read_to_string(ddir.join("version.txt")) {
        return AppVersion::parse(text.trim());
    }
    None
}

fn choose_release(decision: &UpdateDecision) -> Option<ReleaseCandidate> {
    match decision {
        UpdateDecision::OfficialOnly { official } => Some(official.clone()),
        UpdateDecision::BothAvailable { official, .. } => Some(official.clone()),
        UpdateDecision::PrereleaseAvailable { prerelease } => Some(prerelease.clone()),
        UpdateDecision::OnPrereleaseAhead { .. } | UpdateDecision::UpToDate => None,
    }
}

fn run_interactive() -> Result<(), String> {
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let ddir = data_dir();
    let local = detect_installed_version(&install_dir, &ddir)
        .unwrap_or_else(|| AppVersion::parse(env!("CARGO_PKG_VERSION")).unwrap());

    println!("S·H·A·D·E Standalone Updater");
    println!("Installed: {}", local.format_cli());
    let resolved = resolve_network_mode(None, false);
    println!("Network:   {}", resolved.display_label());

    let report = check_for_updates(&resolved.mode, &ddir, &local, true)?;
    println!("Floor:     {}", report.effective_floor.tag());
    if let Some(reason) = &report.rollback_reason {
        println!("Rollback:  {reason}");
    }

    let Some(target_rel) = choose_release(&report.decision) else {
        println!("Already up to date.");
        return Ok(());
    };

    println!("Available: {} ({})", target_rel.tag, target_rel.asset_name);
    print!("Download and install now? [y/N]: ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    let _ = io::stdin().lock().read_line(&mut answer);
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        println!("Cancelled.");
        return Ok(());
    }

    let ipc = default_ipc_endpoint(&ddir);
    if ipc_ping(&ipc) {
        println!("Waiting for running S·H·A·D·E instance to close...");
        while ipc_ping(&ipc) {
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    let staging_dir = ddir.join(format!("update-staging-{}", std::process::id()));
    let (staged, _sha) = stage_release(&resolved.mode, &target_rel, &staging_dir, |done, total| {
        if let Some(t) = total {
            if t > 0 {
                let pct = (done * 100) / t;
                print!("\rDownloading & verifying... {pct}%   ");
                let _ = io::stdout().flush();
            }
        }
    })?;
    println!("\nSignature & SHA-256 verified.");

    let extract_dir = staging_dir.join("extracted");
    let extracted = extract_update_binaries(&staged, &extract_dir)?;
    let main_name = if cfg!(target_os = "windows") {
        "shade.exe"
    } else {
        "shade"
    };
    let new_main = extracted
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(main_name))
        .ok_or_else(|| format!("{main_name} missing from archive"))?;
    let target_main = install_dir.join(main_name);
    let backup_main = install_dir.join(format!("{main_name}.old"));
    atomic_swap_file(new_main, &target_main, &backup_main)
        .map_err(|err| format!("install failed: {err}"))?;

    let _ = fs::remove_dir_all(&staging_dir);
    println!("Updated to {}. Launch S·H·A·D·E when ready.", target_rel.tag);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match parse_silent_args(&args) {
        Ok(Some(silent)) => run_silent(silent),
        Ok(None) => run_interactive(),
        Err(err) => Err(err),
    };
    if let Err(err) = res {
        eprintln!("shade-updater error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_updater_core::security::verify_ed25519_sig;
    use shade_updater_core::version::{evaluate_updates, UPDATER_PUBKEY_HEX};

    #[test]
    fn silent_args_reject_unknown_and_missing_fields() {
        let bad = vec!["--silent".to_string(), "--unknown".to_string()];
        assert!(parse_silent_args(&bad).is_err());
        let ok_none = vec![];
        assert!(parse_silent_args(&ok_none).unwrap().is_none());
    }

    #[test]
    fn updater_shares_decision_matrix_and_ed25519_check() {
        let local = AppVersion::parse("0.5.0-test.1+aaa1111").unwrap();
        let floor = AppVersion::parse("0.5.0").unwrap();
        let rep = evaluate_updates(&local, &[], false, &floor);
        assert!(matches!(rep.decision, UpdateDecision::OnPrereleaseAhead { .. }));
        assert!(verify_ed25519_sig(UPDATER_PUBKEY_HEX, b"tampered", &[0u8; 64]).is_err());
    }
}
