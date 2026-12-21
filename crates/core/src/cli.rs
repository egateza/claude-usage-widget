//! Command-line entry points that run without starting the GUI.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::claude_settings::{self, InstallOutcome, UninstallOutcome};
use crate::config::Config;
use crate::i18n::{self, I18n};
use crate::statusline;
use crate::store::{self, SessionRecord};

/// Largest stdin accepted from Claude Code.
const MAX_INPUT: u64 = 1024 * 1024;

/// Set for the previous statusline command, so a widget it runs skips its own passthrough.
const NESTED_ENV: &str = "CUW_STATUSLINE_NESTED";

/// `claude-usage-widget statusline`: called by Claude Code on every update
/// with JSON on stdin. Saves the session record, then prints either the
/// user's previous statusline output or the widget's own line.
///
/// Always returns 0: a non-zero exit would blank the user's statusline.
pub fn run_statusline(base: &Path) -> i32 {
    let mut input = Vec::new();
    let _ = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input);
    let cfg = Config::load(base);

    let record = serde_json::from_slice::<serde_json::Value>(&input)
        .ok()
        .map(|v| SessionRecord::from_input(&v, crate::now_ms()));
    if let Some(r) = &record {
        let _ = store::write(base, r);
    }

    // A previous command that runs the widget again must not chain forever.
    let nested = std::env::var_os(NESTED_ENV).is_some();
    let output = claude_settings::previous_command(&cfg)
        .filter(|_| !nested)
        .and_then(|cmd| run_passthrough(cmd, &input))
        .unwrap_or_else(|| {
            let i18n = I18n::new(i18n::resolve(&cfg.locale));
            statusline::format_line(&i18n, record.as_ref()) + "\n"
        });
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(output.as_bytes());
    let _ = out.flush();
    0
}

/// Runs the user's previous statusline command with the same stdin and
/// returns its stdout, or `None` if it failed or printed nothing.
fn run_passthrough(command: &str, input: &[u8]) -> Option<String> {
    let mut child = shell(command)
        .env(NESTED_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input);
    }
    let out = child.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.success() && !text.trim().is_empty()).then_some(text)
}

/// A command that runs `script` the way Claude Code would.
#[cfg(not(windows))]
fn shell(script: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(script);
    cmd
}

/// A command that runs `script` the way Claude Code would on Windows: Git Bash
/// when available, otherwise PowerShell. No console window is shown.
#[cfg(windows)]
fn shell(script: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut cmd = match git_bash() {
        Some(bash) => {
            let mut c = Command::new(bash);
            c.arg("-c").arg(script);
            c
        }
        None => {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
            c
        }
    };
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Git Bash, never WSL's `bash.exe`: `CLAUDE_CODE_GIT_BASH_PATH`, or the
/// `bin\bash.exe` of the Git installation found next to `git.exe` on PATH.
#[cfg(windows)]
fn git_bash() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH") {
        let p = std::path::PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.join("git.exe").is_file())
        .filter_map(|dir| {
            dir.parent()
                .map(|git_root| git_root.join("bin").join("bash.exe"))
        })
        .find(|bash| bash.is_file())
}

/// `claude-usage-widget install-statusline`.
pub fn run_install(base: &Path, i18n: &I18n) -> (i32, String) {
    let Some(claude_dir) = crate::paths::claude_config_dir() else {
        return (
            1,
            i18n.t("cli.error", &[("message", "home directory not found")]),
        );
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return (1, i18n.t("cli.error", &[("message", &e.to_string())])),
    };
    install_with(base, &claude_dir, &exe, i18n)
}

/// `claude-usage-widget uninstall-statusline`.
pub fn run_uninstall(base: &Path, i18n: &I18n) -> (i32, String) {
    let Some(claude_dir) = crate::paths::claude_config_dir() else {
        return (
            1,
            i18n.t("cli.error", &[("message", "home directory not found")]),
        );
    };
    uninstall_with(base, &claude_dir, i18n)
}

/// Installs and saves the config; returns an exit code and a message.
pub fn install_with(base: &Path, claude_dir: &Path, exe: &Path, i18n: &I18n) -> (i32, String) {
    let mut cfg = Config::load(base);
    let path = claude_settings::settings_path(claude_dir)
        .display()
        .to_string();
    let result = claude_settings::install(claude_dir, exe, &mut cfg)
        .map_err(|e| e.to_string())
        .and_then(|outcome| cfg.save(base).map(|_| outcome).map_err(|e| e.to_string()));
    match result {
        Ok(InstallOutcome::Installed {
            kept_previous: false,
        }) => (0, i18n.t("cli.installed", &[("path", &path)])),
        Ok(InstallOutcome::Installed {
            kept_previous: true,
        }) => (0, i18n.t("cli.installed_replaced", &[("path", &path)])),
        Ok(InstallOutcome::Updated) => (0, i18n.t("cli.updated", &[("path", &path)])),
        Err(e) => (1, i18n.t("cli.error", &[("message", &e)])),
    }
}

/// Uninstalls and saves the config; returns an exit code and a message.
pub fn uninstall_with(base: &Path, claude_dir: &Path, i18n: &I18n) -> (i32, String) {
    let mut cfg = Config::load(base);
    let path = claude_settings::settings_path(claude_dir)
        .display()
        .to_string();
    let result = claude_settings::uninstall(claude_dir, &mut cfg)
        .map_err(|e| e.to_string())
        .and_then(|outcome| cfg.save(base).map(|_| outcome).map_err(|e| e.to_string()));
    match result {
        Ok(UninstallOutcome::Removed {
            restored_previous: false,
        }) => (0, i18n.t("cli.uninstalled", &[("path", &path)])),
        Ok(UninstallOutcome::Removed {
            restored_previous: true,
        }) => (0, i18n.t("cli.uninstalled_restored", &[("path", &path)])),
        Ok(UninstallOutcome::NotInstalled) => (0, i18n.t("cli.not_installed", &[("path", &path)])),
        Err(e) => (1, i18n.t("cli.error", &[("message", &e)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_returns_stdout_of_the_previous_command() {
        let out = run_passthrough("echo hello", b"{}").expect("shell available");
        assert_eq!(out.trim(), "hello");
        assert_eq!(run_passthrough("exit 3", b"{}"), None);
    }

    #[test]
    fn install_and_uninstall_messages() {
        let data = tempfile::tempdir().unwrap();
        let claude = tempfile::tempdir().unwrap();
        let en = I18n::new("en");
        let exe = Path::new("/opt/cuw/claude-usage-widget");
        let (code, msg) = install_with(data.path(), claude.path(), exe, &en);
        assert_eq!(code, 0);
        assert!(msg.starts_with("Statusline installed in"), "{msg}");
        let (code, msg) = uninstall_with(data.path(), claude.path(), &en);
        assert_eq!(code, 0);
        assert!(msg.starts_with("Statusline removed from"), "{msg}");
    }
}
