//! Hybrid event-driven + calm multi-endpoint VPN watchdog with Soft-Freeze auto-recovery.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::error::NetError;
use crate::killswitch::KillSwitch;
use crate::probe::{EgressProbe, EgressSnapshot, Ipv6Status};

/// Recovery rule deciding when a frozen Kill-Switch may reopen automatically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryPolicy {
    /// Reopen only when the exact baseline egress IPv4 returns (highest anti-detect safety).
    StrictIp,
    /// Reopen when egress IPv4 is reachable and its country is NOT in `blocked_countries`.
    Blocklist { blocked_countries: Vec<String> },
}

impl Default for RecoveryPolicy {
    fn default() -> Self {
        Self::StrictIp
    }
}

impl RecoveryPolicy {
    pub fn from_blocklist(codes: Vec<String>) -> Self {
        let normalized: Vec<String> = codes
            .into_iter()
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| !c.is_empty())
            .collect();
        if normalized.is_empty() {
            Self::StrictIp
        } else {
            Self::Blocklist {
                blocked_countries: normalized,
            }
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::StrictIp => "StrictIp (same IP only)".to_string(),
            Self::Blocklist { blocked_countries } => {
                format!("Blocklist ({})", blocked_countries.join(", "))
            }
        }
    }

    fn is_blocked(&self, country_code: &str) -> bool {
        match self {
            Self::StrictIp => false,
            Self::Blocklist { blocked_countries } => blocked_countries
                .iter()
                .any(|b| b.eq_ignore_ascii_case(country_code)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WatchdogConfig {
    /// Calm background check interval while traffic is healthy.
    pub interval: Duration,
    /// Faster probe interval used only while the Kill-Switch is frozen.
    pub recovery_interval: Duration,
    pub max_consecutive_failures: u32,
    pub fail_on_ipv6_leak: bool,
    pub recovery_policy: RecoveryPolicy,
    /// Expected OS system proxy URL when running in `AutoSystemProxy` mode.
    pub watch_system_proxy: Option<String>,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(30),
            recovery_interval: Duration::from_secs(4),
            max_consecutive_failures: 3,
            fail_on_ipv6_leak: true,
            recovery_policy: RecoveryPolicy::StrictIp,
            watch_system_proxy: None,
        }
    }
}

struct WakeState {
    stopped: bool,
    probe_now: bool,
    urgent_reason: Option<String>,
}

/// Thread-safe handle allowing OS events and gateway errors to wake the watchdog instantly.
#[derive(Clone)]
pub struct WatchdogTrigger {
    signal: Arc<(Mutex<WakeState>, Condvar)>,
}

impl std::fmt::Debug for WatchdogTrigger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WatchdogTrigger { .. }")
    }
}

impl WatchdogTrigger {
    pub fn notify_network_change(&self, reason: impl Into<String>) {
        let (lock, cvar) = &*self.signal;
        if let Ok(mut state) = lock.lock() {
            state.probe_now = true;
            state.urgent_reason = Some(reason.into());
            cvar.notify_all();
        }
    }

    pub fn notify_upstream_failure(&self) {
        let (lock, cvar) = &*self.signal;
        if let Ok(mut state) = lock.lock() {
            if !state.probe_now {
                state.probe_now = true;
                cvar.notify_all();
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn is_stopped(&self) -> bool {
        let (lock, _) = &*self.signal;
        lock.lock().map(|g| g.stopped).unwrap_or(true)
    }
}

pub struct VpnWatchdog;

impl VpnWatchdog {
    /// Verify baseline egress, open the Kill-Switch, and monitor drift with Soft-Freeze recovery.
    pub fn start(
        probe: Arc<dyn EgressProbe>,
        kill_switch: KillSwitch,
        config: WatchdogConfig,
    ) -> Result<(EgressSnapshot, WatchdogHandle), NetError> {
        let ipv4 = probe.probe_ipv4()?;
        let ipv6_status = probe.probe_ipv6(ipv4)?;

        if config.fail_on_ipv6_leak {
            if let Ipv6Status::Leaked { ip, reason } = &ipv6_status {
                return Err(NetError::PolicyDenied(format!(
                    "IPv6 leak detected ({ip} · {reason}); refusing to open Kill-Switch"
                )));
            }
        }

        let initial_country = match &config.recovery_policy {
            RecoveryPolicy::Blocklist { .. } => {
                let cc = probe.lookup_country(ipv4).map_err(|err| {
                    NetError::PolicyDenied(format!(
                        "unable to verify baseline country against blocklist: {err}"
                    ))
                })?;
                if config.recovery_policy.is_blocked(&cc) {
                    return Err(NetError::PolicyDenied(format!(
                        "baseline egress country {cc} is in blocklist; refusing to open Kill-Switch"
                    )));
                }
                Some(cc)
            }
            RecoveryPolicy::StrictIp => None,
        };

        let baseline = EgressSnapshot {
            ipv4,
            ipv6_status,
            geo: probe.cached_geo(ipv4),
        };
        kill_switch.open();

        let signal = Arc::new((
            Mutex::new(WakeState {
                stopped: false,
                probe_now: false,
                urgent_reason: None,
            }),
            Condvar::new(),
        ));
        let trigger = WatchdogTrigger {
            signal: Arc::clone(&signal),
        };
        let current_country = Arc::new(Mutex::new(initial_country));
        let country_bg = Arc::clone(&current_country);
        let signal_bg = Arc::clone(&signal);
        let ks_bg = kill_switch.clone();
        let baseline_v4 = baseline.ipv4;
        let expected_proxy = config.watch_system_proxy.clone();
        let watch_proxy_flag = expected_proxy.is_some();

        let thread = thread::spawn(move || {
            let mut consecutive_failures: u32 = 0;
            let (lock, cvar) = &*signal_bg;

            loop {
                let wait_for = if ks_bg.is_open() {
                    config.interval
                } else {
                    config.recovery_interval
                };

                let wake = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                let (mut guard, _) = cvar
                    .wait_timeout_while(wake, wait_for, |s| !s.stopped && !s.probe_now)
                    .unwrap_or_else(|e| e.into_inner());
                if guard.stopped {
                    break;
                }
                guard.probe_now = false;
                let urgent_reason = guard.urgent_reason.take();
                drop(guard);

                // Event-driven check: OS system proxy disabled or switched.
                if let Some(expected) = &expected_proxy {
                    let current = crate::sysproxy::detect_system_proxy();
                    if current.as_deref() != Some(expected.as_str()) {
                        consecutive_failures = 0;
                        if ks_bg.is_open() {
                            let msg = urgent_reason.unwrap_or_else(|| {
                                "OS system proxy disabled or changed".to_string()
                            });
                            ks_bg.trip(msg);
                        }
                        continue;
                    }
                }

                match probe.probe_ipv4() {
                    Ok(current) if current == baseline_v4 => {
                        consecutive_failures = 0;
                        if !ks_bg.is_open() {
                            let v6_ok = !config.fail_on_ipv6_leak
                                || !matches!(
                                    probe.probe_ipv6(current),
                                    Ok(Ipv6Status::Leaked { .. })
                                );
                            if v6_ok {
                                ks_bg.open();
                            } else {
                                ks_bg.trip("IPv6 leak detected");
                            }
                        }
                    }
                    Ok(current) => {
                        consecutive_failures = 0;
                        match &config.recovery_policy {
                            RecoveryPolicy::StrictIp => {
                                ks_bg.trip(format!("IP changed ({baseline_v4} -> {current})"));
                            }
                            RecoveryPolicy::Blocklist { .. } => {
                                let v6_leaked = config.fail_on_ipv6_leak
                                    && matches!(
                                        probe.probe_ipv6(current),
                                        Ok(Ipv6Status::Leaked { .. })
                                    );
                                if v6_leaked {
                                    if ks_bg.is_open() {
                                        ks_bg.trip("IPv6 leak detected");
                                    }
                                    continue;
                                }
                                match probe.lookup_country(current) {
                                    Ok(cc) if config.recovery_policy.is_blocked(&cc) => {
                                        ks_bg.trip(format!("blocked country {cc} ({current})"));
                                    }
                                    Ok(cc) => {
                                        if let Ok(mut c) = country_bg.lock() {
                                            *c = Some(cc);
                                        }
                                        if !ks_bg.is_open() {
                                            ks_bg.open();
                                        }
                                    }
                                    Err(_) => {
                                        ks_bg.trip(format!("country unverified for {current}"));
                                    }
                                }
                            }
                        }
                    }
                    Err(_) => {
                        consecutive_failures = consecutive_failures.saturating_add(1);
                        if consecutive_failures >= config.max_consecutive_failures
                            && ks_bg.is_open()
                        {
                            ks_bg.trip(format!(
                                "VPN unreachable ({consecutive_failures} checks failed)"
                            ));
                        }
                    }
                }
            }
        });

        let os_watcher = if watch_proxy_flag {
            spawn_os_proxy_watcher(trigger.clone(), kill_switch.clone())
        } else {
            None
        };
        let route_watcher = spawn_os_route_watcher(trigger.clone(), kill_switch);

        Ok((
            baseline,
            WatchdogHandle {
                signal,
                trigger,
                current_country,
                thread: Some(thread),
                os_watcher,
                route_watcher,
            },
        ))
    }
}

#[cfg(target_os = "windows")]
fn spawn_os_proxy_watcher(trigger: WatchdogTrigger, ks: KillSwitch) -> Option<JoinHandle<()>> {
    use std::ffi::c_void;

    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const KEY_NOTIFY: u32 = 0x0010;
    const REG_NOTIFY_CHANGE_LAST_SET: u32 = 0x0000_0004;
    const WAIT_OBJECT_0: u32 = 0x0000_0000;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut isize,
        ) -> i32;
        fn RegNotifyChangeKeyValue(
            hkey: isize,
            b_watch_subtree: i32,
            dw_notify_filter: u32,
            h_event: isize,
            f_asynchronous: i32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateEventW(
            lp_event_attributes: *const c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> isize;
        fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    let handle = thread::spawn(move || {
        let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\0"
            .encode_utf16()
            .collect();
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_NOTIFY, &mut hkey)
        };
        if rc != 0 || hkey == 0 {
            return;
        }
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if event == 0 {
            unsafe {
                RegCloseKey(hkey);
            }
            return;
        }

        while !trigger.is_stopped() {
            let nrc = unsafe {
                RegNotifyChangeKeyValue(hkey, 0, REG_NOTIFY_CHANGE_LAST_SET, event, 1)
            };
            if nrc != 0 {
                break;
            }
            loop {
                if trigger.is_stopped() {
                    break;
                }
                let wait = unsafe { WaitForSingleObject(event, 500) };
                if wait == WAIT_OBJECT_0 {
                    if ks.is_open() {
                        ks.trip("OS system proxy changed — verifying...");
                    }
                    trigger.notify_network_change("OS system proxy settings changed");
                    break;
                }
            }
        }

        unsafe {
            CloseHandle(event);
            RegCloseKey(hkey);
        }
    });
    Some(handle)
}

#[cfg(not(target_os = "windows"))]
fn spawn_os_proxy_watcher(_trigger: WatchdogTrigger, _ks: KillSwitch) -> Option<JoinHandle<()>> {
    None
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: isize,
}

#[cfg(target_os = "windows")]
fn spawn_os_route_watcher(trigger: WatchdogTrigger, ks: KillSwitch) -> Option<JoinHandle<()>> {
    use std::ffi::c_void;

    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0x0000_0000;

    #[link(name = "iphlpapi")]
    extern "system" {
        fn NotifyRouteChange(handle: *mut isize, overlapped: *mut Overlapped) -> u32;
        fn CancelIPChangeNotify(notify_overlapped: *const Overlapped) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateEventW(
            lp_event_attributes: *const c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> isize;
        fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    let handle = thread::spawn(move || {
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if event == 0 {
            return;
        }
        while !trigger.is_stopped() {
            let mut notify_handle: isize = 0;
            let mut overlapped = Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                h_event: event,
            };
            let rc = unsafe { NotifyRouteChange(&mut notify_handle, &mut overlapped) };
            if rc != 0 && rc != ERROR_IO_PENDING {
                break;
            }
            loop {
                if trigger.is_stopped() {
                    unsafe {
                        CancelIPChangeNotify(&overlapped);
                    }
                    break;
                }
                let wait = unsafe { WaitForSingleObject(event, 250) };
                if wait == WAIT_OBJECT_0 {
                    if ks.is_open() {
                        ks.trip("network route changed — verifying...");
                    }
                    trigger.notify_network_change("network route changed — verifying...");
                    thread::sleep(Duration::from_millis(200));
                    break;
                }
            }
        }
        unsafe {
            CloseHandle(event);
        }
    });
    Some(handle)
}

#[cfg(not(target_os = "windows"))]
fn spawn_os_route_watcher(_trigger: WatchdogTrigger, _ks: KillSwitch) -> Option<JoinHandle<()>> {
    None
}

pub struct WatchdogHandle {
    signal: Arc<(Mutex<WakeState>, Condvar)>,
    trigger: WatchdogTrigger,
    current_country: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    os_watcher: Option<JoinHandle<()>>,
    route_watcher: Option<JoinHandle<()>>,
}

impl WatchdogHandle {
    pub fn trigger(&self) -> WatchdogTrigger {
        self.trigger.clone()
    }

    pub fn current_country(&self) -> Option<String> {
        self.current_country.lock().ok().and_then(|g| g.clone())
    }

    pub fn stop(mut self) {
        self.signal_and_join();
    }

    fn signal_and_join(&mut self) {
        let (lock, cvar) = &*self.signal;
        if let Ok(mut state) = lock.lock() {
            state.stopped = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if let Some(os_handle) = self.os_watcher.take() {
            let _ = os_handle.join();
        }
        if let Some(route_handle) = self.route_watcher.take() {
            let _ = route_handle.join();
        }
    }
}

impl Drop for WatchdogHandle {
    fn drop(&mut self) {
        self.signal_and_join();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod win_tests {
    use super::Overlapped;

    #[test]
    fn win32_overlapped_struct_is_32_bytes() {
        assert_eq!(std::mem::size_of::<Overlapped>(), 32);
    }
}
