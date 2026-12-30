//! Background VPN/egress IP drift watchdog that trips the Kill-Switch.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::error::NetError;
use crate::killswitch::KillSwitch;
use crate::probe::{EgressProbe, EgressSnapshot, Ipv6Status};

#[derive(Debug, Clone)]
pub struct WatchdogConfig {
    pub interval: Duration,
    pub max_consecutive_failures: u32,
    pub fail_on_ipv6_leak: bool,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(5),
            max_consecutive_failures: 2,
            fail_on_ipv6_leak: true,
        }
    }
}

pub struct VpnWatchdog;

impl VpnWatchdog {
    /// Perform the baseline egress check, open the Kill-Switch on success, and monitor drift.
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

        let baseline = EgressSnapshot { ipv4, ipv6_status };
        kill_switch.open();

        let stop_signal = Arc::new((Mutex::new(false), Condvar::new()));
        let stop_bg = Arc::clone(&stop_signal);
        let ks_bg = kill_switch.clone();
        let baseline_v4 = baseline.ipv4;

        let thread = thread::spawn(move || {
            let mut consecutive_failures: u32 = 0;
            let (lock, cvar) = &*stop_bg;

            loop {
                let stopped = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                let (guard, _) = cvar
                    .wait_timeout_while(stopped, config.interval, |s| !*s)
                    .unwrap_or_else(|e| e.into_inner());
                if *guard {
                    break;
                }
                drop(guard);

                if !ks_bg.is_open() {
                    break;
                }

                match probe.probe_ipv4() {
                    Ok(current) if current == baseline_v4 => {
                        consecutive_failures = 0;
                    }
                    Ok(current) => {
                        ks_bg.trip(format!("egress IP drift: {baseline_v4} -> {current}"));
                        break;
                    }
                    Err(err) => {
                        consecutive_failures = consecutive_failures.saturating_add(1);
                        if consecutive_failures >= config.max_consecutive_failures {
                            ks_bg.trip(format!(
                                "egress probe failed {consecutive_failures} times: {err}"
                            ));
                            break;
                        }
                    }
                }
            }
        });

        Ok((
            baseline,
            WatchdogHandle {
                stop_signal,
                thread: Some(thread),
            },
        ))
    }
}

pub struct WatchdogHandle {
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl WatchdogHandle {
    pub fn stop(mut self) {
        self.signal_and_join();
    }

    fn signal_and_join(&mut self) {
        let (lock, cvar) = &*self.stop_signal;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WatchdogHandle {
    fn drop(&mut self) {
        self.signal_and_join();
    }
}
