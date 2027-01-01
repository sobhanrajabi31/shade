//! Fail-closed Kill-Switch with immediate active-socket termination.

use std::collections::HashMap;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use shade_core::KillSwitchState;

use crate::error::NetError;

const STATE_ARMED: u8 = 0;
const STATE_OPEN: u8 = 1;
const STATE_TRIPPED: u8 = 2;

struct ActiveConnections {
    next_id: u64,
    sockets: HashMap<u64, (TcpStream, TcpStream)>,
}

struct KillSwitchInner {
    state_flag: AtomicU8,
    blocked_count: AtomicU64,
    state: RwLock<KillSwitchState>,
    active: Mutex<ActiveConnections>,
}

/// Shared Kill-Switch handle coordinating gateway admission and live socket shutdown.
#[derive(Clone)]
pub struct KillSwitch {
    inner: Arc<KillSwitchInner>,
}

impl KillSwitch {
    /// Create a Kill-Switch in the fail-closed `Armed` state.
    pub fn new_armed() -> Self {
        Self {
            inner: Arc::new(KillSwitchInner {
                state_flag: AtomicU8::new(STATE_ARMED),
                blocked_count: AtomicU64::new(0),
                state: RwLock::new(KillSwitchState::Armed),
                active: Mutex::new(ActiveConnections {
                    next_id: 1,
                    sockets: HashMap::new(),
                }),
            }),
        }
    }

    pub fn record_blocked(&self) -> u64 {
        self.inner.blocked_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn blocked_count(&self) -> u64 {
        self.inner.blocked_count.load(Ordering::Relaxed)
    }

    pub fn is_open(&self) -> bool {
        self.inner.state_flag.load(Ordering::Acquire) == STATE_OPEN
    }

    pub fn state(&self) -> KillSwitchState {
        self.inner
            .state
            .read()
            .map(|g| g.clone())
            .unwrap_or(KillSwitchState::Tripped {
                reason: "Kill-Switch lock poisoned".to_string(),
            })
    }

    /// Open the gateway after egress IP and GeoIP checks succeed.
    pub fn open(&self) {
        if let Ok(mut guard) = self.inner.state.write() {
            *guard = KillSwitchState::Open;
        }
        self.inner.state_flag.store(STATE_OPEN, Ordering::Release);
    }

    /// Trip the Kill-Switch fail-closed and immediately sever all live tunnels.
    /// Returns the number of active connection pairs terminated.
    pub fn trip(&self, reason: impl Into<String>) -> usize {
        let reason_str = reason.into();
        let mut active = match self.inner.active.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        self.inner.state_flag.store(STATE_TRIPPED, Ordering::Release);
        if let Ok(mut state) = self.inner.state.write() {
            *state = KillSwitchState::Tripped { reason: reason_str };
        }
        let count = active.sockets.len();
        for (_, (client, upstream)) in active.sockets.drain() {
            let _ = client.shutdown(Shutdown::Both);
            let _ = upstream.shutdown(Shutdown::Both);
        }
        count
    }

    /// Reset to `Armed` (blocking all traffic) and sever any remaining sockets.
    pub fn reset_to_armed(&self) -> usize {
        let mut active = match self.inner.active.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        self.inner.state_flag.store(STATE_ARMED, Ordering::Release);
        if let Ok(mut state) = self.inner.state.write() {
            *state = KillSwitchState::Armed;
        }
        let count = active.sockets.len();
        for (_, (client, upstream)) in active.sockets.drain() {
            let _ = client.shutdown(Shutdown::Both);
            let _ = upstream.shutdown(Shutdown::Both);
        }
        count
    }

    /// Atomically check that the Kill-Switch is `Open` and register a tunnel socket pair.
    /// Prevents any race between `trip()` and newly established connections.
    pub fn register_connection(
        &self,
        client: TcpStream,
        upstream: TcpStream,
    ) -> Result<ConnectionGuard, NetError> {
        let mut active = self
            .inner
            .active
            .lock()
            .map_err(|_| NetError::KillSwitchBlocked("Kill-Switch lock poisoned".to_string()))?;

        if !self.is_open() {
            let _ = client.shutdown(Shutdown::Both);
            let _ = upstream.shutdown(Shutdown::Both);
            return Err(NetError::KillSwitchBlocked(format!("{:?}", self.state())));
        }

        let id = active.next_id;
        active.next_id = active.next_id.wrapping_add(1);
        active.sockets.insert(id, (client, upstream));

        Ok(ConnectionGuard {
            inner: Arc::clone(&self.inner),
            id,
        })
    }

    pub fn active_connection_count(&self) -> usize {
        self.inner
            .active
            .lock()
            .map(|g| g.sockets.len())
            .unwrap_or(0)
    }
}

/// RAII guard removing a closed connection pair from the Kill-Switch registry.
pub struct ConnectionGuard {
    inner: Arc<KillSwitchInner>,
    id: u64,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.inner.active.lock() {
            active.sockets.remove(&self.id);
        }
    }
}
