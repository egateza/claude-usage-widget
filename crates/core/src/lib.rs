//! Core logic for Claude Usage Widget.
//!
//! Everything here is GUI-free so it can be unit tested and reused by the
//! short-lived `statusline` subcommand, which must start and exit quickly.

pub mod activity;
pub mod aggregate;
pub mod changelog;
pub mod claude_settings;
pub mod cli;
pub mod config;
pub mod fsutil;
pub mod i18n;
pub mod oauth_usage;
pub mod paths;
pub mod stats;
pub mod statusline;
pub mod store;
pub mod tray_icon;

/// Current time in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
