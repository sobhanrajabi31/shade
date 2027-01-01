use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=SHADE_PRERELEASE");
    println!("cargo:rerun-if-env-changed=SHADE_PRERELEASE_NUM");
    println!("cargo:rerun-if-env-changed=SHADE_GIT_SHA");

    let prerelease = std::env::var("SHADE_PRERELEASE").unwrap_or_else(|_| "false".to_string());
    let pre_num = std::env::var("SHADE_PRERELEASE_NUM").unwrap_or_else(|_| "0".to_string());
    println!("cargo:rustc-env=SHADE_PRERELEASE={prerelease}");
    println!("cargo:rustc-env=SHADE_PRERELEASE_NUM={pre_num}");

    let git_sha = std::env::var("SHADE_GIT_SHA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default();

    println!("cargo:rustc-env=SHADE_GIT_SHA={git_sha}");
}
