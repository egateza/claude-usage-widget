//! Per-session records written by the `statusline` subcommand and read by the app.
//!
//! Each Claude Code session has its own file, `sessions/<session_id>.json`, so
//! several sessions running at once never overwrite each other.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{fsutil, paths};

/// One rate-limit window (5-hour or 7-day).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateWindow {
    /// 0–100.
    pub used_pct: f64,
    /// Unix epoch seconds.
    pub resets_at: Option<i64>,
}

/// What the widget keeps from one statusline update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub session_id: String,
    /// When the widget received it, Unix epoch milliseconds.
    pub received_at: i64,
    pub model: Option<String>,
    pub project_dir: Option<String>,
    pub version: Option<String>,
    pub cost_usd: Option<f64>,
    pub context_pct: Option<f64>,
    pub five_hour: Option<RateWindow>,
    pub seven_day: Option<RateWindow>,
}

/// Records older than this are deleted by [`prune`].
pub const MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Turns a session id into a safe file stem: only `[A-Za-z0-9_-]`, at most
/// 128 characters, never empty.
pub fn file_stem(session_id: &str) -> String {
    let stem: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(128)
        .collect();
    if stem.is_empty() {
        "unknown".into()
    } else {
        stem
    }
}

pub fn session_path(base: &Path, session_id: &str) -> PathBuf {
    paths::sessions_dir(base).join(format!("{}.json", file_stem(session_id)))
}

/// Writes (replaces) the record of its session.
pub fn write(base: &Path, record: &SessionRecord) -> io::Result<PathBuf> {
    let path = session_path(base, &record.session_id);
    fsutil::atomic_write(
        &path,
        &serde_json::to_vec(record).map_err(io::Error::other)?,
    )?;
    Ok(path)
}

/// Reads every readable record, newest first. Broken files are skipped.
pub fn read_all(base: &Path) -> Vec<SessionRecord> {
    let Ok(entries) = std::fs::read_dir(paths::sessions_dir(base)) else {
        return Vec::new();
    };
    let mut records: Vec<SessionRecord> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|p| std::fs::read(p).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect();
    records.sort_by_key(|r| std::cmp::Reverse(r.received_at));
    records
}

/// Deletes records received more than `max_age_ms` before `now_ms`, plus
/// leftover temporary files. Returns how many records were deleted.
pub fn prune(base: &Path, now_ms: i64, max_age_ms: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(paths::sessions_dir(base)) else {
        return 0;
    };
    let mut removed = 0;
    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with('.') && name.ends_with(".tmp") {
            let stale = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 60);
            if stale {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let Some(record) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<SessionRecord>(&b).ok())
        else {
            continue;
        };
        if now_ms - record.received_at > max_age_ms && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, at: i64) -> SessionRecord {
        SessionRecord {
            session_id: id.into(),
            received_at: at,
            model: None,
            project_dir: None,
            version: None,
            cost_usd: None,
            context_pct: None,
            five_hour: Some(RateWindow {
                used_pct: 10.0,
                resets_at: Some(1),
            }),
            seven_day: None,
        }
    }

    #[test]
    fn sanitizes_file_names() {
        assert_eq!(file_stem("abc-123_X"), "abc-123_X");
        assert_eq!(file_stem("../../etc/passwd"), "etcpasswd");
        assert_eq!(file_stem("///"), "unknown");
        assert_eq!(file_stem(&"a".repeat(500)).len(), 128);
    }

    #[test]
    fn writes_reads_newest_first_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &record("a", 1)).unwrap();
        write(dir.path(), &record("b", 3)).unwrap();
        write(dir.path(), &record("a", 2)).unwrap();
        std::fs::write(paths::sessions_dir(dir.path()).join("broken.json"), b"{").unwrap();
        let all = read_all(dir.path());
        assert_eq!(
            all.iter()
                .map(|r| (r.session_id.as_str(), r.received_at))
                .collect::<Vec<_>>(),
            vec![("b", 3), ("a", 2)]
        );
    }

    #[test]
    fn prunes_old_records() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &record("old", 0)).unwrap();
        write(dir.path(), &record("new", MAX_AGE_MS)).unwrap();
        assert_eq!(prune(dir.path(), MAX_AGE_MS + 1, MAX_AGE_MS), 1);
        assert_eq!(read_all(dir.path()).len(), 1);
    }
}
