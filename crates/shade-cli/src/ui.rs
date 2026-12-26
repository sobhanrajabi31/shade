//! Multi-tone TrueColor terminal banner and console helpers for S·H·A·D·E.

use shade_core::SessionConfig;
use shade_geo::sync::{SyncProgress, SyncStage};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";

// Multi-tone palette: deep steel frame, cyan->cobalt->indigo 3D logo gradient.
const FRAME: &str = "\x1b[38;2;44;64;89m";
const SLATE: &str = "\x1b[38;2;139;157;181m";
const WHITE: &str = "\x1b[38;2;232;238;246m";
const CYAN: &str = "\x1b[38;2;56;189;248m";
const EMERALD: &str = "\x1b[38;2;52;211;153m";
const AMBER: &str = "\x1b[38;2;251;191;36m";
const CRIMSON: &str = "\x1b[38;2;251;113;133m";
const INDIGO: &str = "\x1b[38;2;129;140;248m";

const GRADIENT: [&str; 6] = [
    "\x1b[38;2;125;211;252m", // icy sky
    "\x1b[38;2;56;189;248m",  // bright cyan
    "\x1b[38;2;14;165;233m",  // electric azure
    "\x1b[38;2;59;130;246m",  // cobalt blue
    "\x1b[38;2;99;102;241m",  // indigo
    "\x1b[38;2;139;92;246m",  // deep violet
];

const LOGO_LINES: [&str; 6] = [
    "███████╗██╗  ██╗ █████╗ ██████╗ ███████╗",
    "██╔════╝██║  ██║██╔══██╗██╔══██╗██╔════╝",
    "███████╗███████║███████║██║  ██║█████╗  ",
    "╚════██║██╔══██║██╔══██║██║  ██║██╔══╝  ",
    "███████║██║  ██║██║  ██║██████╔╝███████╗",
    "╚══════╝╚═╝  ╚═╝╚═╝  ╚═╝╚═════╝ ╚══════╝",
];

const BOX_INNER_WIDTH: usize = 64;

/// ANSI sequence to clear viewport, scrollback buffer, and reset cursor to home.
pub const CLEAR_SCREEN_SEQ: &str = "\x1b[2J\x1b[3J\x1b[H";

pub fn clear_screen() {
    use std::io::Write;
    print!("{CLEAR_SCREEN_SEQ}");
    let _ = std::io::stdout().flush();
}

/// Determine the command-prefix flags required by a Linux terminal emulator.
pub fn terminal_exec_args(bin: &str) -> &'static [&'static str] {
    let name = bin.rsplit('/').next().unwrap_or(bin);
    match name {
        "gnome-terminal" | "kgx" | "ptyxis" | "kitty" | "foot" => &["--"],
        "xfce4-terminal" | "mate-terminal" | "terminator" => &["-x"],
        "wezterm" => &["start", "--"],
        _ => &["-e"],
    }
}

/// On Linux GUI launches (no TTY, graphical session present), spawn a terminal
/// emulator running `shade` directly so double-clicking opens the console.
/// Returns `true` if a child terminal was spawned and this process should exit.
pub fn relaunch_in_terminal_if_needed() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::io::IsTerminal;
        use std::process::Command;

        if std::io::stdin().is_terminal() || std::io::stdout().is_terminal() {
            return false;
        }
        if std::env::var_os("SHADE_IN_TERMINAL").is_some() {
            return false;
        }
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };

        let try_spawn = |bin: &str, prefix: &[&str]| -> bool {
            let mut cmd = Command::new(bin);
            cmd.args(prefix)
                .arg(&exe)
                .env("SHADE_IN_TERMINAL", "1")
                .env("COLORTERM", "truecolor");
            if std::env::var_os("TERM").is_none() {
                cmd.env("TERM", "xterm-256color");
            }
            cmd.spawn().is_ok()
        };

        if let Some(term) = std::env::var("TERMINAL").ok().filter(|s| !s.is_empty()) {
            let prefix = terminal_exec_args(&term);
            if try_spawn(&term, prefix) {
                return true;
            }
        }

        const CANDIDATES: &[(&str, &[&str])] = &[
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("kgx", &["--"]),
            ("ptyxis", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-x"]),
            ("mate-terminal", &["-x"]),
            ("tilix", &["-e"]),
            ("alacritty", &["-e"]),
            ("kitty", &["--"]),
            ("wezterm", &["start", "--"]),
            ("foot", &["--"]),
            ("terminator", &["-x"]),
            ("lxterminal", &["-e"]),
            (
                "xterm",
                &[
                    "-fa",
                    "Monospace",
                    "-fs",
                    "11",
                    "-bg",
                    "#070a0f",
                    "-fg",
                    "#e8eef6",
                    "-e",
                ],
            ),
        ];

        for &(bin, prefix) in CANDIDATES {
            if try_spawn(bin, prefix) {
                return true;
            }
        }
        false
    }

    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Enable UTF-8 output, VT100 TrueColor ANSI sequences, and window title on Windows.
pub fn init_console() {
    #[cfg(windows)]
    {
        const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
        const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
        const CP_UTF8: u32 = 65001;

        #[link(name = "kernel32")]
        extern "system" {
            fn SetConsoleOutputCP(w_code_page_id: u32) -> i32;
            fn GetStdHandle(n_std_handle: u32) -> isize;
            fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
            fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
            fn SetConsoleTitleW(lp_console_title: *const u16) -> i32;
        }

        let title: Vec<u16> = "S·H·A·D·E — Stealth Hardened Anti-Detect Engine\0"
            .encode_utf16()
            .collect();

        unsafe {
            SetConsoleOutputCP(CP_UTF8);
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if handle != 0 && handle != -1 {
                let mut mode: u32 = 0;
                if GetConsoleMode(handle, &mut mode) != 0 {
                    SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
            SetConsoleTitleW(title.as_ptr());
        }
    }
}

fn colorize_logo_line(line: &str, base_color: &str) -> String {
    let mut out = String::with_capacity(line.len() * 2);
    for ch in line.chars() {
        match ch {
            '█' => {
                out.push_str(base_color);
                out.push(ch);
            }
            '╔' | '═' | '╗' | '║' | '╚' | '╝' => {
                out.push_str(FRAME);
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push_str(RESET);
    out
}

fn centered_line(content: &str, visible_len: usize) -> String {
    let pad_total = BOX_INNER_WIDTH.saturating_sub(visible_len);
    let left = pad_total / 2;
    let right = pad_total - left;
    format!(
        "{FRAME}║{RESET}{}{content}{}{FRAME}║{RESET}\n",
        " ".repeat(left),
        " ".repeat(right)
    )
}

/// Render the framed 3D multi-tone S·H·A·D·E banner.
pub fn render_banner(version: &str) -> String {
    let bar = "═".repeat(BOX_INNER_WIDTH);
    let mut out = String::new();
    out.push_str(&format!("{FRAME}╔{bar}╗{RESET}\n"));
    out.push_str(&centered_line("", 0));

    for (idx, line) in LOGO_LINES.iter().enumerate() {
        let colored = colorize_logo_line(line, GRADIENT[idx]);
        out.push_str(&centered_line(&colored, line.chars().count()));
    }

    out.push_str(&centered_line("", 0));

    let spaced = format!("{BOLD}{WHITE}S {CYAN}·{WHITE} H {CYAN}·{WHITE} A {CYAN}·{WHITE} D {CYAN}·{WHITE} E{RESET}");
    out.push_str(&centered_line(&spaced, "S · H · A · D · E".chars().count()));

    let acronym = format!(
        "{CYAN}[{BOLD}{WHITE}S{RESET}{CYAN}]{SLATE}tealth \
         {CYAN}[{BOLD}{WHITE}H{RESET}{CYAN}]{SLATE}ardened \
         {CYAN}[{BOLD}{WHITE}A{RESET}{CYAN}]{SLATE}nti-\
         {CYAN}[{BOLD}{WHITE}D{RESET}{CYAN}]{SLATE}etect \
         {CYAN}[{BOLD}{WHITE}E{RESET}{CYAN}]{SLATE}ngine{RESET}"
    );
    out.push_str(&centered_line(
        &acronym,
        "[S]tealth [H]ardened [A]nti-[D]etect [E]ngine".len(),
    ));

    out.push_str(&centered_line("", 0));

    let tags = format!(
        "{EMERALD}Zero-Trace{SLATE}  ·  {CYAN}IP-Matched{SLATE}  ·  {INDIGO}Ghost Mode{RESET}"
    );
    out.push_str(&centered_line(
        &tags,
        "Zero-Trace  ·  IP-Matched  ·  Ghost Mode".chars().count(),
    ));

    let ver_line = format!("{DIM}{SLATE}{version}{RESET}");
    out.push_str(&centered_line(&ver_line, version.chars().count()));
    out.push_str(&centered_line("", 0));
    out.push_str(&format!("{FRAME}╚{bar}╝{RESET}\n"));
    out
}

pub fn print_banner(version: &str) {
    print!("{}", render_banner(version));
}

pub fn print_posture_panel(cfg: &SessionConfig, geoip_status: &str) {
    let ks_color = match cfg.kill_switch {
        shade_core::KillSwitchState::Armed => AMBER,
        shade_core::KillSwitchState::Open => EMERALD,
        shade_core::KillSwitchState::Tripped { .. } => CRIMSON,
    };
    let geo_color = if geoip_status.starts_with("ready") {
        EMERALD
    } else if geoip_status.starts_with("missing") {
        AMBER
    } else {
        SLATE
    };
    println!();
    println!(
        "  {SLATE}Network Mode{RESET}   {WHITE}{:?}{RESET}",
        cfg.network_mode
    );
    println!(
        "  {SLATE}Kill-Switch{RESET}    {BOLD}{ks_color}{:?}{RESET} {DIM}{SLATE}(fail-closed){RESET}",
        cfg.kill_switch
    );
    println!(
        "  {SLATE}DNS Resolver{RESET}   {EMERALD}Encrypted DoH{RESET} {DIM}{SLATE}(zero OS DNS · zero ECS){RESET}"
    );
    println!(
        "  {SLATE}GeoIP DB{RESET}       {geo_color}{geoip_status}{RESET}"
    );
    println!(
        "  {SLATE}Zero-Trace{RESET}     {EMERALD}{}{RESET}",
        cfg.zero_trace
    );
}

pub fn print_menu() {
    let rule = "─".repeat(BOX_INNER_WIDTH + 2);
    println!();
    println!("{FRAME}{rule}{RESET}");
    println!("  {BOLD}{CYAN}[1]{RESET} {WHITE}Probe Egress IPv4, IPv6 Leak & GeoIP{RESET}");
    println!("  {BOLD}{CYAN}[2]{RESET} {WHITE}Start Fail-Closed SOCKS5 Gateway{RESET} {DIM}{SLATE}(DoH + Kill-Switch){RESET}");
    println!("  {BOLD}{CYAN}[3]{RESET} {WHITE}Sync / Update Offline GeoIP Database{RESET} {DIM}{SLATE}(SHA-256 verified){RESET}");
    println!("  {BOLD}{CYAN}[4]{RESET} {WHITE}Show CLI Usage & Flags{RESET}");
    println!("  {BOLD}{SLATE}[0]{RESET} {SLATE}Exit (or press Enter){RESET}");
    println!("{FRAME}{rule}{RESET}");
}

/// Format a single-line TrueColor progress bar for GeoIP sync.
pub fn render_progress_bar(progress: &SyncProgress) -> String {
    match progress.stage {
        SyncStage::CheckingHash => {
            format!("  {CYAN}Checking GeoIP SHA-256 manifest...{RESET}")
        }
        SyncStage::VerifyingAndExtracting => {
            let mb = (progress.downloaded_bytes as f64) / (1024.0 * 1024.0);
            format!(
                "  {EMERALD}[{}]{RESET} {WHITE}100.0%{RESET}  {SLATE}{mb:.1} MB  Verifying SHA-256 & extracting...{RESET}",
                "█".repeat(28)
            )
        }
        SyncStage::Downloading => {
            const BAR_WIDTH: usize = 28;
            let dl_mb = (progress.downloaded_bytes as f64) / (1024.0 * 1024.0);
            let speed_mb = progress.bytes_per_sec / (1024.0 * 1024.0);
            if let Some(total) = progress.total_bytes.filter(|&t| t > 0) {
                let ratio = (progress.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0);
                let filled = (ratio * BAR_WIDTH as f64).round() as usize;
                let empty = BAR_WIDTH.saturating_sub(filled);
                let total_mb = (total as f64) / (1024.0 * 1024.0);
                let pct = ratio * 100.0;
                format!(
                    "  {CYAN}[{}{FRAME}{}{CYAN}]{RESET} {WHITE}{pct:5.1}%{RESET}  {SLATE}{dl_mb:.1} / {total_mb:.1} MB  {speed_mb:.2} MB/s{RESET}",
                    "█".repeat(filled),
                    "░".repeat(empty)
                )
            } else {
                format!(
                    "  {CYAN}Downloading GeoIP...{RESET} {WHITE}{dl_mb:.1} MB{RESET}  {SLATE}{speed_mb:.2} MB/s{RESET}"
                )
            }
        }
    }
}

pub fn print_progress_bar(progress: &SyncProgress) {
    use std::io::Write;
    print!("\r{}\x1b[K", render_progress_bar(progress));
    let _ = std::io::stdout().flush();
}

pub fn print_section(title: &str) {
    println!();
    println!("{BOLD}{CYAN}▸ {title}{RESET}");
}

/// Clear the viewport, keep the top 3D banner pinned, and render a dedicated sub-screen header.
pub fn enter_screen(version: &str, section_title: &str) {
    clear_screen();
    print_banner(version);
    print_section(section_title);
}

pub fn print_ok(label: &str, value: &str) {
    println!("  {SLATE}{label:<14}{RESET} {EMERALD}{value}{RESET}");
}

pub fn print_warn(label: &str, value: &str) {
    println!("  {SLATE}{label:<14}{RESET} {AMBER}{value}{RESET}");
}

pub fn print_fail(label: &str, value: &str) {
    println!("  {SLATE}{label:<14}{RESET} {BOLD}{CRIMSON}{value}{RESET}");
}

pub fn print_err(msg: &str) {
    eprintln!("  {BOLD}{CRIMSON}{msg}{RESET}");
}

pub fn prompt(label: &str) -> Option<String> {
    use std::io::Write;
    print!("  {CYAN}{label}{RESET}");
    let _ = std::io::stdout().flush();
    let mut input = String::new();
    match std::io::stdin().read_line(&mut input) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(input.trim().to_string()),
    }
}

pub fn pause_for_enter() {
    let _ = prompt("\nPress Enter to return to main menu...");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_screen_seq_resets_cursor_and_viewport() {
        assert!(CLEAR_SCREEN_SEQ.contains("\x1b[2J"));
        assert!(CLEAR_SCREEN_SEQ.contains("\x1b[H"));
    }

    #[test]
    fn terminal_exec_args_maps_linux_emulators() {
        assert_eq!(terminal_exec_args("xfce4-terminal"), &["-x"]);
        assert_eq!(terminal_exec_args("gnome-terminal"), &["--"]);
        assert_eq!(terminal_exec_args("wezterm"), &["start", "--"]);
        assert_eq!(terminal_exec_args("konsole"), &["-e"]);
        assert_eq!(terminal_exec_args("/usr/bin/kitty"), &["--"]);
    }

    #[test]
    fn banner_contains_brand_and_version() {
        let rendered = render_banner("v0.1.1-test");
        assert!(rendered.contains("tealth"));
        assert!(rendered.contains("Ghost Mode"));
        assert!(rendered.contains("v0.1.1-test"));
        assert!(rendered.contains("\x1b[38;2;"));
    }
}
