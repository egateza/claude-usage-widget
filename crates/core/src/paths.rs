//! Where the widget and Claude Code keep their files.

use std::path::{Path, PathBuf};

/// Folder name under the OS data directory.
pub const APP_DIR: &str = "claude-usage-widget";

/// Base data directory of the widget.
///
/// `CUW_DATA_DIR` overrides it (used by tests and for debugging). Otherwise:
/// Windows `%APPDATA%\claude-usage-widget`, macOS
/// `~/Library/Application Support/claude-usage-widget`, Linux
/// `~/.local/share/claude-usage-widget`.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CUW_DATA_DIR") {
        return PathBuf::from(dir);
    }
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR)
}

/// One JSON file per Claude Code session lives here.
pub fn sessions_dir(base: &Path) -> PathBuf {
    base.join("sessions")
}

/// Widget settings shared by the app and the `statusline` subcommand.
pub fn config_file(base: &Path) -> PathBuf {
    base.join("config.json")
}

/// Claude Code's configuration directory: `CLAUDE_CONFIG_DIR` if set,
/// otherwise `~/.claude`.
pub fn claude_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    dirs::home_dir().map(|home| home.join(".claude"))
}
