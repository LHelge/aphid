use std::{path::PathBuf, time::Duration};

use axum::http::HeaderValue;
use clap::{Parser, ValueEnum};

/// A small production static-file server for sites built with aphid.
///
/// Every option can also be set through the environment variable shown;
/// a command-line flag wins over the environment.
#[derive(Debug, Clone, Parser)]
#[command(version, about)]
pub struct Config {
    /// Directory to serve.
    #[arg(long, env = "APHID_ROOT", default_value = "/site")]
    pub root: PathBuf,

    /// Port to listen on (all interfaces).
    #[arg(long, env = "PORT", default_value_t = 8080)]
    pub port: u16,

    /// `Cache-Control` sent with every file. The default makes browsers
    /// revalidate before reusing a copy; an empty value sends no header.
    #[arg(long, env = "APHID_CACHE_CONTROL", default_value = "no-cache")]
    pub cache_control: HeaderValue,

    /// Reverse proxies in front of the server that append to
    /// `X-Forwarded-For`. The logged client is the entry that many places
    /// from the right; `0` ignores the header and logs the peer address.
    #[arg(long, env = "APHID_TRUSTED_PROXIES", default_value_t = 1)]
    pub trusted_proxies: usize,

    /// Seconds a connection may wait for a complete request, or for the
    /// client to read more of a response, before it is closed.
    #[arg(
        long,
        env = "APHID_IDLE_TIMEOUT",
        default_value_t = 60,
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub idle_timeout: u64,

    /// Seconds to let in-flight requests finish after SIGTERM or SIGINT
    /// before the remaining connections are closed.
    #[arg(long, env = "APHID_SHUTDOWN_TIMEOUT", default_value_t = 5)]
    pub shutdown_timeout: u64,

    /// Log output format on stdout. `none` turns stdout logging off, e.g.
    /// when logs only go to OpenTelemetry.
    #[arg(long, env = "APHID_LOG_FORMAT", value_enum, default_value_t = LogFormat::Text)]
    pub log_format: LogFormat,

    /// Log filter, e.g. `info` or `info,aphid_server=debug`.
    #[arg(long, env = "APHID_LOG_LEVEL", default_value = "info")]
    pub log_level: String,

    /// OTLP/HTTP base URL (e.g. `http://collector:4318`). Enables OpenTelemetry
    /// trace and log export; without it nothing is exported.
    #[arg(long, env = "OTEL_EXPORTER_OTLP_ENDPOINT")]
    pub otlp_endpoint: Option<String>,
}

impl Config {
    /// The configured OTLP endpoint, treating an empty value as unset.
    pub fn otlp_endpoint(&self) -> Option<&str> {
        self.otlp_endpoint
            .as_deref()
            .filter(|e| !e.trim().is_empty())
    }

    /// The `Cache-Control` value for files, or `None` when it is empty.
    pub fn cache_control(&self) -> Option<&HeaderValue> {
        Some(&self.cache_control).filter(|v| !v.as_bytes().trim_ascii().is_empty())
    }

    pub fn idle_timeout(&self) -> Duration {
        Duration::from_secs(self.idle_timeout)
    }

    pub fn shutdown_timeout(&self) -> Duration {
        Duration::from_secs(self.shutdown_timeout)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LogFormat {
    /// Human-readable lines.
    Text,
    /// One JSON object per line.
    Json,
    /// Nothing on stdout.
    None,
}
