//! Installing and removing the widget as Claude Code's statusline.
//!
//! Only the `statusLine` key of `settings.json` is touched; every other key
//! and its order stay as they were. The user's own statusline is kept in the
//! widget config, run through the widget while installed, and put back on
//! uninstall.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::Config;
use crate::fsutil;

/// Argument that makes the widget binary act as a statusline command.
pub const SUBCOMMAND: &str = "statusline";

/// Marker used to recognise our own command in settings.json.
const EXE_MARKER: &str = "claude-usage-widget";

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// settings.json exists but is not a JSON object; it is left untouched.
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Invalid(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    /// Installed; `kept_previous` tells whether a user statusline was saved.
    Installed { kept_previous: bool },
    /// Already ours; the command was refreshed (e.g. the exe moved).
    Updated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallOutcome {
    Removed { restored_previous: bool },
    NotInstalled,
}

pub fn settings_path(claude_dir: &Path) -> PathBuf {
    claude_dir.join("settings.json")
}

/// The shell command Claude Code should run, e.g.
/// `C:/Users/me/AppData/Local/Claude Usage Widget/claude-usage-widget.exe statusline`
/// with quoting only when the path needs it.
pub fn command_for(exe: &Path) -> String {
    format!("{} {SUBCOMMAND}", shell_path(exe))
}

/// Whether a `statusLine` value runs this widget.
pub fn is_ours(status_line: &Value) -> bool {
    status_line
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|cmd| {
            let Some(exe) = cmd.trim_end().strip_suffix(&format!(" {SUBCOMMAND}")) else {
                return false;
            };
            let exe = exe.trim().trim_matches(|c| c == '"' || c == '\'');
            names_widget(exe) || long_path(exe).is_some_and(|p| names_widget(&p))
        })
}

/// Whether an executable path is the widget's, ignoring case.
fn names_widget(exe: &str) -> bool {
    exe.to_ascii_lowercase().contains(EXE_MARKER)
}

/// Long form of an 8.3 path such as `C:/Users/me/AppData/Local/CLAUDE~4/CLAUDE~1.EXE`
/// (which [`command_for`] writes and which does not contain [`EXE_MARKER`]).
#[cfg(windows)]
fn long_path(path: &str) -> Option<String> {
    use std::ffi::{OsStr, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;

    if !path.contains('~') {
        return None;
    }
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `buf` has the length we pass.
    let len = unsafe { GetLongPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 || len as usize >= buf.len() {
        return None;
    }
    Some(
        OsString::from_wide(&buf[..len as usize])
            .to_string_lossy()
            .into_owned(),
    )
}

#[cfg(not(windows))]
fn long_path(_path: &str) -> Option<String> {
    None
}

/// The shell command of a saved user statusline, if it is a command one.
pub fn previous_command(cfg: &Config) -> Option<&str> {
    let prev = cfg.previous_status_line.as_ref()?;
    if is_ours(prev) || prev.get("type").and_then(Value::as_str) != Some("command") {
        return None;
    }
    prev.get("command")
        .and_then(Value::as_str)
        .filter(|c| !c.trim().is_empty())
}

/// Whether settings.json currently runs the widget as statusline.
pub fn is_installed(claude_dir: &Path) -> bool {
    read_settings(&settings_path(claude_dir))
        .ok()
        .and_then(|root| root.get("statusLine").map(is_ours))
        .unwrap_or(false)
}

/// Sets the widget as statusline. Updates `cfg` (the caller saves it).
pub fn install(claude_dir: &Path, exe: &Path, cfg: &mut Config) -> Result<InstallOutcome, Error> {
    let path = settings_path(claude_dir);
    let mut root = read_settings(&path)?;
    let existing = root.get("statusLine").cloned();

    let outcome = match &existing {
        Some(current) if is_ours(current) => InstallOutcome::Updated,
        other => {
            cfg.previous_status_line = other.clone();
            InstallOutcome::Installed {
                kept_previous: other.is_some(),
            }
        }
    };

    // Keep the user's extra options (padding, refreshInterval, ...).
    let mut entry = match existing {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    entry.insert("type".into(), Value::String("command".into()));
    entry.insert("command".into(), Value::String(command_for(exe)));
    root.insert("statusLine".into(), Value::Object(entry));

    write_settings(&path, &root)?;
    Ok(outcome)
}

/// Removes the widget and restores the user's previous statusline, if any.
pub fn uninstall(claude_dir: &Path, cfg: &mut Config) -> Result<UninstallOutcome, Error> {
    let path = settings_path(claude_dir);
    if !path.exists() {
        return Ok(UninstallOutcome::NotInstalled);
    }
    let mut root = read_settings(&path)?;
    if !root.get("statusLine").is_some_and(is_ours) {
        return Ok(UninstallOutcome::NotInstalled);
    }
    let restored = match cfg.previous_status_line.take() {
        Some(prev) if !is_ours(&prev) => {
            root.insert("statusLine".into(), prev);
            true
        }
        _ => {
            root.remove("statusLine");
            false
        }
    };
    write_settings(&path, &root)?;
    Ok(UninstallOutcome::Removed {
        restored_previous: restored,
    })
}

fn read_settings(path: &Path) -> Result<Map<String, Value>, Error> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(e.into()),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(Error::Invalid(format!(
            "{} is not a JSON object",
            path.display()
        ))),
        Err(e) => Err(Error::Invalid(format!(
            "{} is not valid JSON: {e}",
            path.display()
        ))),
    }
}

/// Backs up the current file to `settings.json.cuw-backup`, then writes atomically.
fn write_settings(path: &Path, root: &Map<String, Value>) -> Result<(), Error> {
    if path.exists() {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".cuw-backup");
        std::fs::copy(path, PathBuf::from(backup))?;
    }
    fsutil::atomic_write(path, &fsutil::to_pretty_json(root)?)?;
    Ok(())
}

/// Path written so that both Git Bash and PowerShell (Windows) or sh
/// (macOS/Linux) can run it.
fn shell_path(exe: &Path) -> String {
    #[cfg(windows)]
    let exe = &short_path(exe).unwrap_or_else(|| exe.to_path_buf());
    // Git Bash treats backslashes as escapes; forward slashes work everywhere on Windows.
    let text = exe.to_string_lossy().replace('\\', "/");
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-:+~,@".contains(c));
    if plain {
        return text;
    }
    if cfg!(windows) {
        // Works in Git Bash and cmd. PowerShell would need `& "..."`; the 8.3
        // short path above avoids quoting in the common "Program Files" case.
        format!("\"{text}\"")
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// 8.3 short form of a path (e.g. `C:\PROGRA~1\...`), which has no spaces.
#[cfg(windows)]
fn short_path(path: &Path) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `buf` has the length we pass.
    let len = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 || len as usize >= buf.len() {
        return None;
    }
    let short = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
    // Short names can be disabled per volume; then the path keeps its spaces.
    (!short.to_string_lossy().contains(' ')).then_some(short)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const EXE: &str = "/opt/cuw/claude-usage-widget";

    fn setup(initial: Option<Value>) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(v) = initial {
            std::fs::write(
                settings_path(dir.path()),
                serde_json::to_vec_pretty(&v).unwrap(),
            )
            .unwrap();
        }
        let p = dir.path().to_path_buf();
        (dir, p)
    }

    fn read(dir: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(settings_path(dir)).unwrap()).unwrap()
    }

    #[test]
    fn installs_into_missing_settings() {
        let (_t, dir) = setup(None);
        let mut cfg = Config::default();
        let out = install(&dir, Path::new(EXE), &mut cfg).unwrap();
        assert_eq!(
            out,
            InstallOutcome::Installed {
                kept_previous: false
            }
        );
        let v = read(&dir);
        assert_eq!(v["statusLine"]["type"], "command");
        assert!(is_ours(&v["statusLine"]));
        assert!(is_installed(&dir));
        assert_eq!(cfg.previous_status_line, None);
    }

    #[test]
    fn keeps_other_keys_in_order_and_restores_previous() {
        let previous = json!({"type": "command", "command": "~/.claude/my.sh", "padding": 2});
        let (_t, dir) = setup(Some(json!({
            "model": "opus",
            "statusLine": previous,
            "permissions": {"allow": ["Bash(ls)"]}
        })));
        let mut cfg = Config::default();
        let out = install(&dir, Path::new(EXE), &mut cfg).unwrap();
        assert_eq!(
            out,
            InstallOutcome::Installed {
                kept_previous: true
            }
        );
        assert_eq!(cfg.previous_status_line.as_ref(), Some(&previous));
        assert_eq!(previous_command(&cfg), Some("~/.claude/my.sh"));

        let v = read(&dir);
        let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["model", "statusLine", "permissions"]);
        assert_eq!(v["statusLine"]["padding"], 2, "user options kept");
        assert!(
            settings_path(&dir)
                .with_extension("json.cuw-backup")
                .exists()
        );

        // Installing again only refreshes the command and keeps the saved previous.
        assert_eq!(
            install(&dir, Path::new(EXE), &mut cfg).unwrap(),
            InstallOutcome::Updated
        );
        assert_eq!(cfg.previous_status_line.as_ref(), Some(&previous));

        let out = uninstall(&dir, &mut cfg).unwrap();
        assert_eq!(
            out,
            UninstallOutcome::Removed {
                restored_previous: true
            }
        );
        assert_eq!(read(&dir)["statusLine"], previous);
        assert_eq!(cfg.previous_status_line, None);
    }

    #[test]
    fn recognises_own_command_in_any_form() {
        let ours = |c: &str| is_ours(&json!({"type": "command", "command": c}));
        assert!(ours("/opt/cuw/claude-usage-widget statusline"));
        assert!(ours(
            "\"C:/Program Files/Claude Usage Widget/Claude-Usage-Widget.exe\" statusline"
        ));
        assert!(!ours("/opt/cuw/claude-usage-widget"));
        assert!(!ours("~/.claude/my.sh statusline"));
    }

    /// The installed command uses the 8.3 path, which lacks the marker.
    #[cfg(windows)]
    #[test]
    fn recognises_own_short_path_command() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Claude Usage Widget");
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("claude-usage-widget.exe");
        std::fs::write(&exe, b"").unwrap();
        let cmd = command_for(&exe);
        assert!(
            is_ours(&json!({"type": "command", "command": cmd})),
            "{cmd}"
        );
    }

    #[test]
    fn uninstall_without_previous_removes_key() {
        let (_t, dir) = setup(Some(json!({"model": "opus"})));
        let mut cfg = Config::default();
        install(&dir, Path::new(EXE), &mut cfg).unwrap();
        assert_eq!(
            uninstall(&dir, &mut cfg).unwrap(),
            UninstallOutcome::Removed {
                restored_previous: false
            }
        );
        assert_eq!(read(&dir), json!({"model": "opus"}));
    }

    #[test]
    fn uninstall_leaves_foreign_statusline_alone() {
        let (_t, dir) = setup(Some(
            json!({"statusLine": {"type": "command", "command": "x"}}),
        ));
        let mut cfg = Config::default();
        assert_eq!(
            uninstall(&dir, &mut cfg).unwrap(),
            UninstallOutcome::NotInstalled
        );
        assert_eq!(read(&dir)["statusLine"]["command"], "x");
    }

    #[test]
    fn refuses_to_touch_invalid_settings() {
        let (_t, dir) = setup(None);
        std::fs::write(settings_path(&dir), b"{ \"model\": ").unwrap();
        let err = install(&dir, Path::new(EXE), &mut Config::default()).unwrap_err();
        assert!(matches!(err, Error::Invalid(_)));
        assert_eq!(
            std::fs::read(settings_path(&dir)).unwrap(),
            b"{ \"model\": "
        );
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(command_for(Path::new(EXE)), format!("{EXE} statusline"));
        let spaced = command_for(Path::new(
            "/Applications/Claude Usage Widget.app/claude-usage-widget",
        ));
        assert!(spaced.ends_with(" statusline"));
        assert!(spaced.starts_with('\'') || spaced.starts_with('"'));
        assert!(is_ours(&json!({"command": spaced})));
    }
}
