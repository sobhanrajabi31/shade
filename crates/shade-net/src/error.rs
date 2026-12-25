//! Error types for `shade-net`.

use std::fmt;

#[derive(Debug)]
pub enum NetError {
    Io(std::io::Error),
    KillSwitchBlocked(String),
    PolicyDenied(String),
    Protocol(String),
    Upstream(String),
    Probe(String),
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "network I/O error: {err}"),
            Self::KillSwitchBlocked(msg) => write!(f, "Kill-Switch blocked traffic: {msg}"),
            Self::PolicyDenied(msg) => write!(f, "destination denied by policy: {msg}"),
            Self::Protocol(msg) => write!(f, "proxy protocol error: {msg}"),
            Self::Upstream(msg) => write!(f, "upstream proxy error: {msg}"),
            Self::Probe(msg) => write!(f, "egress probe error: {msg}"),
        }
    }
}

impl std::error::Error for NetError {}

impl From<std::io::Error> for NetError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}
