use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=SHADE_PRERELEASE");

    let prerelease = std::env::var("SHADE_PRERELEASE").unwrap_or_else(|_| "false".to_string());
    println!("cargo:rustc-env=SHADE_PRERELEASE={prerelease}");

    let git_sha = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    println!("cargo:rustc-env=SHADE_GIT_SHA={git_sha}");
}
