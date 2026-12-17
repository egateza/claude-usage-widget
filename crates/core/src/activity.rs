//! Claude Code activity from its transcript files.
//!
//! Every Claude Code session (CLI in any terminal, the VS Code extension, the
//! SDK) appends to `<claude dir>/projects/<project>/<session>.jsonl`, and
//! subagents to `<project>/<session>/subagents/*.jsonl`. This module watches
//! all of them to tell:
//!
//! - whether Claude Code is in use anywhere (file modification times), and
//! - when a usage limit was hit (`apiErrorParams.rate_limit_info` events),
//!   which also covers clients that never run the statusline.
//!
//! The transcript format is not a documented API, so parsing is lenient and
//! limited to the few fields used here. Files are read incrementally: only
//! bytes appended since the last scan, and only the tail of a file on first
//! sight, so large transcripts stay cheap.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::Value;

/// Files not modified for this long are ignored (a weekly limit is the longest window).
const MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// On first sight of a file only its last bytes are read.
const TAIL_BYTES: u64 = 512 * 1024;
/// Upper bound for one read, so a burst of appended data cannot stall a scan.
const MAX_READ: u64 = 8 * 1024 * 1024;
/// Folder depth below `projects/` to search (subagents sit at depth 4).
const MAX_DEPTH: usize = 4;

/// One session seen in the transcripts.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionActivity {
    pub session_id: String,
    /// Working directory of the session, when known.
    pub project: Option<String>,
    /// Which client wrote it: `cli`, `claude-vscode`, `sdk-cli`, ...
    pub entrypoint: Option<String>,
    /// Last write to any of its transcript files (epoch ms).
    pub last_activity: i64,
}

/// A usage limit that was reached and has not reset yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitHit {
    /// `five_hour`, `seven_day`, ... as written by Claude Code.
    pub kind: String,
    /// Unix epoch seconds.
    pub resets_at: i64,
    /// When the limit was hit (epoch ms).
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    /// Newest write to any transcript (epoch ms).
    pub last_activity: Option<i64>,
    /// Sessions with a write within `active_ms` of `now`, newest first.
    pub sessions: Vec<SessionActivity>,
    /// Latest hit per kind whose reset is still in the future.
    pub limit_hits: Vec<LimitHit>,
}

#[derive(Debug, Default)]
struct FileState {
    /// Bytes consumed so far.
    offset: u64,
    /// Whether `offset` is known to be at the start of a line.
    aligned: bool,
    mtime_ms: i64,
    session_id: String,
    project: Option<String>,
    entrypoint: Option<String>,
    limit_hits: Vec<LimitHit>,
}

/// Remembers read offsets between scans.
#[derive(Debug, Default)]
pub struct ActivityScanner {
    files: HashMap<PathBuf, FileState>,
}

impl ActivityScanner {
    /// Scans `projects_dir` and returns the activity as of `now` (epoch ms).
    /// Sessions count as active when written within `active_ms`.
    pub fn scan(&mut self, projects_dir: &Path, now: i64, active_ms: i64) -> Activity {
        let mut seen = Vec::new();
        collect_jsonl(projects_dir, projects_dir, 0, &mut seen);

        let mut alive = std::collections::HashSet::new();
        for (path, session_id) in seen {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            if now - mtime_ms > MAX_AGE_MS {
                continue;
            }
            alive.insert(path.clone());
            let len = meta.len();
            let state = self.files.entry(path.clone()).or_insert_with(|| {
                let offset = len.saturating_sub(TAIL_BYTES);
                FileState {
                    offset,
                    aligned: offset == 0,
                    session_id,
                    ..FileState::default()
                }
            });
            state.mtime_ms = mtime_ms;
            if len < state.offset {
                // Truncated or replaced.
                state.offset = 0;
                state.aligned = true;
            }
            if len > state.offset {
                read_new_lines(&path, state, len, mtime_ms);
            }
        }
        self.files.retain(|path, _| alive.contains(path));
        self.summary(now, active_ms)
    }

    fn summary(&self, now: i64, active_ms: i64) -> Activity {
        let mut sessions: HashMap<&str, SessionActivity> = HashMap::new();
        let mut hits: HashMap<&str, &LimitHit> = HashMap::new();
        let mut last_activity = None;
        for state in self.files.values() {
            last_activity = last_activity.max(Some(state.mtime_ms));
            for hit in &state.limit_hits {
                if hit.resets_at * 1000 > now
                    && hits.get(hit.kind.as_str()).is_none_or(|h| h.at < hit.at)
                {
                    hits.insert(&hit.kind, hit);
                }
            }
            if now - state.mtime_ms >= active_ms {
                continue;
            }
            let entry = sessions
                .entry(&state.session_id)
                .or_insert_with(|| SessionActivity {
                    session_id: state.session_id.clone(),
                    project: None,
                    entrypoint: None,
                    last_activity: state.mtime_ms,
                });
            entry.last_activity = entry.last_activity.max(state.mtime_ms);
            if entry.project.is_none() {
                entry.project = state.project.clone();
            }
            if entry.entrypoint.is_none() {
                entry.entrypoint = state.entrypoint.clone();
            }
        }
        let mut sessions: Vec<_> = sessions.into_values().collect();
        sessions.sort_by_key(|s| std::cmp::Reverse(s.last_activity));
        let mut limit_hits: Vec<LimitHit> = hits.into_values().cloned().collect();
        limit_hits.sort_by(|a, b| a.kind.cmp(&b.kind));
        Activity {
            last_activity,
            sessions,
            limit_hits,
        }
    }
}

/// Finds `*.jsonl` files below `dir`, with the session id each belongs to:
/// the file stem, or for subagent transcripts the session folder name.
pub(crate) fn collect_jsonl(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, String)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                collect_jsonl(root, &path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            let session = session_of(root, &path);
            out.push((path, session));
        }
    }
}

/// `projects/<p>/<session>.jsonl` → `<session>`;
/// `projects/<p>/<session>/subagents/<x>.jsonl` → `<session>`.
fn session_of(root: &Path, path: &Path) -> String {
    let rel: Vec<_> = path
        .strip_prefix(root)
        .map(|r| {
            r.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    match rel.as_slice() {
        [_, session, ..] if rel.len() > 2 => session.clone(),
        _ => path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Reads complete lines appended since `state.offset` and updates `state`.
fn read_new_lines(path: &Path, state: &mut FileState, len: u64, mtime_ms: i64) {
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    let start = state.offset.max(len.saturating_sub(MAX_READ));
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if file.take(len - start).read_to_end(&mut buf).is_err() {
        return;
    }
    // Starting inside a line (first tail read, or a skipped burst): drop the partial line.
    let aligned = state.aligned && start == state.offset;
    let begin = if aligned {
        0
    } else {
        buf.iter()
            .position(|&b| b == b'\n')
            .map_or(buf.len(), |i| i + 1)
    };
    let Some(end) = buf.iter().rposition(|&b| b == b'\n').map(|i| i + 1) else {
        return;
    };
    for line in buf[begin.min(end)..end].split(|&b| b == b'\n') {
        handle_line(line, state, mtime_ms);
    }
    state.offset = start + end as u64;
    state.aligned = true;
}

fn handle_line(line: &[u8], state: &mut FileState, mtime_ms: i64) {
    let need_meta = state.project.is_none() || state.entrypoint.is_none();
    let is_limit = contains(line, b"\"rate_limit_info\"");
    if !is_limit && !(need_meta && contains(line, b"\"cwd\"")) {
        return;
    }
    let Ok(v) = serde_json::from_slice::<Value>(line) else {
        return;
    };
    if need_meta {
        if state.project.is_none() {
            state.project = v.get("cwd").and_then(Value::as_str).map(str::to_owned);
        }
        if state.entrypoint.is_none() {
            state.entrypoint = v
                .get("entrypoint")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
    }
    if is_limit && let Some(hit) = limit_hit(&v, mtime_ms) {
        state
            .limit_hits
            .retain(|h| h.kind != hit.kind || h.at > hit.at);
        if !state.limit_hits.iter().any(|h| h.kind == hit.kind) {
            state.limit_hits.push(hit);
        }
    }
}

/// `{"apiErrorParams": {"rate_limit_info": {"status": "rejected",
/// "resetsAt": 1797493800, "rateLimitType": "five_hour"}}, "timestamp": "..."}`
fn limit_hit(v: &Value, fallback_at: i64) -> Option<LimitHit> {
    let info = v.get("apiErrorParams")?.get("rate_limit_info")?;
    if info.get("status").and_then(Value::as_str) != Some("rejected") {
        return None;
    }
    Some(LimitHit {
        kind: info.get("rateLimitType")?.as_str()?.to_owned(),
        resets_at: info.get("resetsAt")?.as_f64()? as i64,
        at: v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_ms)
            .unwrap_or(fallback_at),
    })
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Parses `2026-12-17T07:34:09.212Z` (UTC) to epoch milliseconds.
pub fn parse_iso_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || !s.ends_with('Z') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let millis = match s.get(19..s.len() - 1) {
        Some(frac) if frac.starts_with('.') && frac.len() > 1 => {
            let digits: String = frac[1..].chars().take(3).collect();
            digits.parse::<i64>().ok()? * 10i64.pow(3 - digits.len() as u32)
        }
        _ => 0,
    };
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + sec * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const MIN: i64 = 60_000;

    fn now() -> i64 {
        crate::now_ms()
    }

    fn line(v: Value) -> String {
        serde_json::to_string(&v).unwrap() + "\n"
    }

    fn limit_line(kind: &str, resets_at: i64, ts: &str) -> String {
        line(serde_json::json!({
            "type": "assistant",
            "timestamp": ts,
            "apiError": "usage_limit_reached",
            "apiErrorParams": {"rate_limit_info": {
                "status": "rejected", "resetsAt": resets_at, "rateLimitType": kind
            }}
        }))
    }

    #[test]
    fn parses_iso_timestamps() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso_ms("2026-12-17T07:34:09.212Z"),
            Some(1_797_492_849_212)
        );
        assert_eq!(
            parse_iso_ms("2000-02-29T12:00:00.5Z"),
            Some(951_825_600_500)
        );
        assert_eq!(parse_iso_ms("garbage"), None);
    }

    #[test]
    fn finds_sessions_across_projects_and_subagents() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("d--proj-a");
        let b = root.path().join("C--Users-me");
        std::fs::create_dir_all(a.join("s1").join("subagents")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(
            a.join("s1.jsonl"),
            line(serde_json::json!({"type": "user", "cwd": "d:\\proj-a", "entrypoint": "claude-vscode"})),
        )
        .unwrap();
        std::fs::write(a.join("s1").join("subagents").join("agent-1.jsonl"), "{}\n").unwrap();
        std::fs::write(
            b.join("s2.jsonl"),
            line(serde_json::json!({"type": "user", "cwd": "C:\\Users\\me", "entrypoint": "cli"})),
        )
        .unwrap();

        let act = ActivityScanner::default().scan(root.path(), now(), 10 * MIN);
        let mut ids: Vec<_> = act.sessions.iter().map(|s| s.session_id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["s1", "s2"], "subagent folded into its session");
        let s1 = act.sessions.iter().find(|s| s.session_id == "s1").unwrap();
        assert_eq!(s1.entrypoint.as_deref(), Some("claude-vscode"));
        assert_eq!(s1.project.as_deref(), Some("d:\\proj-a"));
        assert!(act.last_activity.is_some());

        // Nothing written within the window: no active sessions, but last activity stays.
        let later = now() + 11 * MIN;
        let act = ActivityScanner::default().scan(root.path(), later, 10 * MIN);
        assert!(act.sessions.is_empty());
        assert!(act.last_activity.is_some());
    }

    #[test]
    fn reads_limit_hits_incrementally_and_drops_expired_ones() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("p");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let future = now() / 1000 + 3600;
        let past = now() / 1000 - 60;
        std::fs::write(&path, limit_line("five_hour", past, "2026-01-01T00:00:00Z")).unwrap();

        let mut scanner = ActivityScanner::default();
        assert!(
            scanner
                .scan(root.path(), now(), 10 * MIN)
                .limit_hits
                .is_empty(),
            "already reset"
        );

        // Append a fresh hit plus a half-written line; only the complete line counts.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(limit_line("five_hour", future, "2026-12-17T07:00:00Z").as_bytes())
            .unwrap();
        f.write_all(b"{\"type\":\"assist").unwrap();
        drop(f);
        let act = scanner.scan(root.path(), now(), 10 * MIN);
        assert_eq!(
            act.limit_hits,
            vec![LimitHit {
                kind: "five_hour".into(),
                resets_at: future,
                at: parse_iso_ms("2026-12-17T07:00:00Z").unwrap()
            }]
        );

        // The partial line is completed later and parsed then, without errors.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"ant\"}\n").unwrap();
        drop(f);
        assert_eq!(
            scanner.scan(root.path(), now(), 10 * MIN).limit_hits.len(),
            1
        );
    }

    #[test]
    fn large_file_is_read_from_its_tail_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("p");
        std::fs::create_dir_all(&dir).unwrap();
        let future = now() / 1000 + 3600;
        let mut content = limit_line("seven_day", future, "2026-12-17T01:00:00Z"); // outside the tail
        let filler = line(serde_json::json!({"type": "user", "text": "x".repeat(1000)}));
        while (content.len() as u64) < TAIL_BYTES + 10_000 {
            content.push_str(&filler);
        }
        content.push_str(&limit_line("five_hour", future, "2026-12-17T02:00:00Z"));
        std::fs::write(dir.join("big.jsonl"), content).unwrap();

        let act = ActivityScanner::default().scan(root.path(), now(), 10 * MIN);
        let kinds: Vec<_> = act.limit_hits.iter().map(|h| h.kind.as_str()).collect();
        assert_eq!(kinds, ["five_hour"]);
    }
}
