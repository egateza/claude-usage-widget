//! Daily usage statistics from Claude Code transcripts (all clients).
//!
//! Reads every `*.jsonl` under `<claude dir>/projects` written in the last
//! [`WINDOW_DAYS`] days, then only the bytes appended since. Per local day it
//! counts:
//!
//! - responses: distinct assistant `message.id`s (Claude Code writes one line
//!   per content block, each repeating the message's usage);
//! - tool uses by name, deduplicated by `tool_use.id`; code edits are the
//!   file-editing tools;
//! - tokens (input, output, cache writes, cache reads);
//! - active time: minutes with a transcript event, plus the minutes between
//!   two events of the same file at most [`GAP_MS`] apart;
//! - sessions with any event that day.
//!
//! Because responses and tools are keyed by id, reading a line twice (a file
//! rewritten, a resumed session copying history) does not count it twice.
//! The transcript format is undocumented, so parsing is lenient: lines that do
//! not look like the expected records are skipped.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{Local, NaiveDate, TimeZone, Timelike};
use memchr::memmem;
use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::activity::{collect_jsonl, parse_iso_ms};

/// Days kept, today included.
pub const WINDOW_DAYS: u32 = 30;
/// Days in the snapshot's chart, today included.
pub const CHART_DAYS: u32 = 7;
/// Two events closer than this count the time between them as active.
pub const GAP_MS: i64 = 5 * 60_000;
/// Tools that change files.
const EDIT_TOOLS: &[&str] = &["Edit", "MultiEdit", "Write", "NotebookEdit"];
/// Tools listed per day; the rest are summed into `other_tools`.
const TOP_TOOLS: usize = 8;
const DAY_MS: i64 = 24 * 60 * 60_000;
const MINUTE_WORDS: usize = 1440_usize.div_ceil(64);

/// Statistics of one local day.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayStats {
    /// `YYYY-MM-DD`, local time.
    pub date: String,
    pub responses: u32,
    pub tool_uses: u32,
    pub code_edits: u32,
    pub active_minutes: u32,
    pub sessions: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_write_tokens: u64,
    pub cache_read_tokens: u64,
    /// Most used tools, most first.
    pub tools: Vec<ToolCount>,
    /// Uses of the tools not listed in `tools`.
    pub other_tools: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolCount {
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsSnapshot {
    /// `YYYY-MM-DD`, local time.
    pub today: String,
    /// The last [`CHART_DAYS`] days, oldest first, today last.
    pub days: Vec<DayStats>,
}

/// Token counts of one response, as in the API's `usage` object.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Usage {
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
}

#[derive(Debug, Default)]
struct DayAcc {
    responses: u32,
    tool_uses: u32,
    code_edits: u32,
    usage: Usage,
    minutes: [u64; MINUTE_WORDS],
    sessions: std::collections::HashSet<String>,
    tools: HashMap<String, u32>,
}

/// What one response added to its day, kept to replace it on a re-read.
#[derive(Debug, Clone, Copy)]
struct Contribution {
    day: NaiveDate,
    usage: Usage,
}

impl DayAcc {
    fn apply(&mut self, c: &Contribution, sign: i8) {
        let u = &c.usage;
        let t = &mut self.usage;
        let step = |total: &mut u64, n: u64| {
            *total = if sign > 0 {
                total.saturating_add(n)
            } else {
                total.saturating_sub(n)
            }
        };
        step(&mut t.input, u.input);
        step(&mut t.output, u.output);
        step(&mut t.cache_write, u.cache_write);
        step(&mut t.cache_read, u.cache_read);
    }

    fn mark(&mut self, minute: u32) {
        let m = minute.min(1439) as usize;
        self.minutes[m / 64] |= 1 << (m % 64);
    }

    fn summary(&self, date: NaiveDate) -> DayStats {
        let mut tools: Vec<ToolCount> = self
            .tools
            .iter()
            .map(|(name, &count)| ToolCount {
                name: name.clone(),
                count,
            })
            .collect();
        tools.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        let other_tools = tools.iter().skip(TOP_TOOLS).map(|t| t.count).sum();
        tools.truncate(TOP_TOOLS);
        DayStats {
            date: date.format("%Y-%m-%d").to_string(),
            responses: self.responses,
            tool_uses: self.tool_uses,
            code_edits: self.code_edits,
            active_minutes: self.minutes.iter().map(|w| w.count_ones()).sum(),
            sessions: self.sessions.len() as u32,
            input_tokens: self.usage.input,
            output_tokens: self.usage.output,
            cache_write_tokens: self.usage.cache_write,
            cache_read_tokens: self.usage.cache_read,
            tools,
            other_tools,
        }
    }
}

#[derive(Debug, Default)]
struct Cursor {
    offset: u64,
    /// Newest event seen in this file (epoch ms), for active-time gaps.
    last_event: Option<i64>,
}

/// Incremental statistics over all transcripts.
#[derive(Debug, Default)]
pub struct StatsScanner {
    files: HashMap<PathBuf, Cursor>,
    days: BTreeMap<NaiveDate, DayAcc>,
    responses: HashMap<String, Contribution>,
    tool_ids: HashMap<String, NaiveDate>,
}

impl StatsScanner {
    /// Reads what is new in `projects_dir` as of `now` (epoch ms).
    pub fn scan(&mut self, projects_dir: &Path, now: i64) {
        let Some(today) = local_day(now).map(|(d, _)| d) else {
            return;
        };
        let first_day = today - chrono::Days::new(u64::from(WINDOW_DAYS - 1));
        let needles = Needles::default();

        let mut found = Vec::new();
        collect_jsonl(projects_dir, projects_dir, 0, &mut found);
        let mut alive = std::collections::HashSet::new();
        for (path, session) in found {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            // A day of slack for time zones; older lines are filtered by date below.
            if now - mtime_ms > (i64::from(WINDOW_DAYS) + 1) * DAY_MS {
                continue;
            }
            alive.insert(path.clone());
            let mut cursor = self.files.remove(&path).unwrap_or_default();
            if meta.len() < cursor.offset {
                // Truncated or replaced; ids keep a re-read from counting twice.
                cursor = Cursor::default();
            }
            if meta.len() > cursor.offset {
                self.read_file(&path, &session, &mut cursor, first_day, &needles);
            }
            self.files.insert(path, cursor);
        }
        self.files.retain(|path, _| alive.contains(path));

        self.days.retain(|day, _| *day >= first_day);
        self.responses.retain(|_, c| c.day >= first_day);
        self.tool_ids.retain(|_, day| *day >= first_day);
    }

    pub fn snapshot(&self, now: i64) -> StatsSnapshot {
        let today = local_day(now).map_or_else(|| NaiveDate::MIN, |(d, _)| d);
        let day = |date: NaiveDate| {
            self.days.get(&date).map_or_else(
                || DayStats {
                    date: date.format("%Y-%m-%d").to_string(),
                    ..DayStats::default()
                },
                |acc| acc.summary(date),
            )
        };
        let days = (0..CHART_DAYS)
            .rev()
            .filter_map(|back| today.checked_sub_days(chrono::Days::new(u64::from(back))))
            .map(day)
            .collect();
        StatsSnapshot {
            today: today.format("%Y-%m-%d").to_string(),
            days,
        }
    }

    fn read_file(
        &mut self,
        path: &Path,
        session: &str,
        cursor: &mut Cursor,
        first_day: NaiveDate,
        needles: &Needles,
    ) {
        let Ok(mut file) = File::open(path) else {
            return;
        };
        if file.seek(SeekFrom::Start(cursor.offset)).is_err() {
            return;
        }
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let Ok(n) = reader.read_until(b'\n', &mut line) else {
                return;
            };
            // End of file, or a line still being written: read it next time.
            if n == 0 || line.last() != Some(&b'\n') {
                return;
            }
            cursor.offset += n as u64;
            let mut text = &line[..n - 1];
            if text.last() == Some(&b'\r') {
                text = &text[..text.len() - 1];
            }
            self.handle_line(text, session, cursor, first_day, needles);
        }
    }

    fn handle_line(
        &mut self,
        line: &[u8],
        session: &str,
        cursor: &mut Cursor,
        first_day: NaiveDate,
        needles: &Needles,
    ) {
        if needles.assistant.find(line).is_some() {
            if let Ok(record) = serde_json::from_slice::<Record>(line) {
                let at = record.timestamp.as_deref().and_then(parse_iso_ms);
                if let Some(at) = at {
                    self.event(at, session, cursor, first_day);
                    if record.kind.as_deref() == Some("assistant")
                        && let Some(message) = record.message
                    {
                        self.response(at, message, first_day);
                    }
                }
            }
        } else if needles.user.find(line).is_some() {
            // Only the time is needed: skip parsing (these lines hold tool output).
            // The record's own timestamp follows its message, so it is the last one.
            if let Some(at) = needles.last_timestamp(line) {
                self.event(at, session, cursor, first_day);
            }
        }
    }

    /// Marks active minutes and the session for an event at `at`.
    fn event(&mut self, at: i64, session: &str, cursor: &mut Cursor, first_day: NaiveDate) {
        let from = match cursor.last_event {
            Some(prev) if at > prev && at - prev <= GAP_MS => prev,
            _ => at,
        };
        cursor.last_event = Some(cursor.last_event.map_or(at, |prev| prev.max(at)));
        let mut minute = from.div_euclid(60_000);
        while minute <= at.div_euclid(60_000) {
            if let Some((day, min)) = local_day(minute * 60_000)
                && day >= first_day
            {
                self.days.entry(day).or_default().mark(min);
            }
            minute += 1;
        }
        if let Some((day, _)) = local_day(at).filter(|(day, _)| *day >= first_day) {
            let acc = self.days.entry(day).or_default();
            if !acc.sessions.contains(session) {
                acc.sessions.insert(session.to_owned());
            }
        }
    }

    fn response(&mut self, at: i64, message: Message, first_day: NaiveDate) {
        let Some((day, _)) = local_day(at).filter(|(day, _)| *day >= first_day) else {
            return;
        };
        let model = message.model.unwrap_or_default();
        if model.is_empty() || model == "<synthetic>" {
            return;
        }

        for block in message.content {
            if block.kind.as_deref() != Some("tool_use") {
                continue;
            }
            if let Some(id) = block.id
                && self.tool_ids.insert(id, day).is_some()
            {
                continue;
            }
            let name = block.name.unwrap_or_else(|| "?".into());
            let acc = self.days.entry(day).or_default();
            acc.tool_uses += 1;
            if EDIT_TOOLS.contains(&name.as_str()) {
                acc.code_edits += 1;
            }
            *acc.tools.entry(name).or_default() += 1;
        }

        let Some(raw) = message.usage else {
            return;
        };
        let mut new = Contribution {
            day,
            usage: raw.into_usage(),
        };
        let previous = match message.id {
            Some(id) => self.responses.insert(id, new),
            None => None,
        };
        match previous {
            Some(old) => {
                // Same response again (next content block, or a re-read): replace.
                new.day = old.day;
                let acc = self.days.entry(old.day).or_default();
                acc.apply(&old, -1);
                acc.apply(&new, 1);
            }
            None => {
                let acc = self.days.entry(day).or_default();
                acc.responses += 1;
                acc.apply(&new, 1);
            }
        }
    }
}

/// Local calendar day and minute of the day for an epoch-ms time.
fn local_day(ms: i64) -> Option<(NaiveDate, u32)> {
    let t = Local.timestamp_millis_opt(ms).single()?;
    Some((t.date_naive(), t.hour() * 60 + t.minute()))
}

struct Needles {
    assistant: memmem::Finder<'static>,
    user: memmem::Finder<'static>,
    timestamp: memmem::FinderRev<'static>,
}

impl Default for Needles {
    fn default() -> Self {
        Self {
            assistant: memmem::Finder::new(b"\"type\":\"assistant\""),
            user: memmem::Finder::new(b"\"type\":\"user\""),
            timestamp: memmem::FinderRev::new(b"\"timestamp\":\""),
        }
    }
}

impl Needles {
    fn last_timestamp(&self, line: &[u8]) -> Option<i64> {
        let start = self.timestamp.rfind(line)? + self.timestamp.needle().len();
        let len = line[start..].iter().position(|&b| b == b'"')?;
        parse_iso_ms(std::str::from_utf8(&line[start..start + len]).ok()?)
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<RawUsage>,
    #[serde(default, deserialize_with = "blocks")]
    content: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

impl RawUsage {
    fn into_usage(self) -> Usage {
        Usage {
            input: self.input_tokens.unwrap_or(0),
            output: self.output_tokens.unwrap_or(0),
            cache_write: self.cache_creation_input_tokens.unwrap_or(0),
            cache_read: self.cache_read_input_tokens.unwrap_or(0),
        }
    }
}

/// `content` is a list of blocks in assistant messages, but may be a string
/// elsewhere; anything that is not a list gives no blocks.
fn blocks<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Block>, D::Error> {
    struct Blocks;
    impl<'de> Visitor<'de> for Blocks {
        type Value = Vec<Block>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("message content")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while let Some(block) = seq.next_element::<Option<Block>>()? {
                out.extend(block);
            }
            Ok(out)
        }
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(Vec::new())
        }
    }
    d.deserialize_any(Blocks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDateTime, Utc};
    use serde_json::{Value, json};
    use std::io::Write;

    fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    /// Epoch ms of a local time `days_ago` days before today.
    fn at(days_ago: u64, h: u32, m: u32) -> i64 {
        let date = today() - chrono::Days::new(days_ago);
        let local = NaiveDateTime::new(date, chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap());
        Local
            .from_local_datetime(&local)
            .earliest()
            .unwrap()
            .timestamp_millis()
    }

    fn iso(ms: i64) -> String {
        Utc.timestamp_millis_opt(ms)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    }

    fn now() -> i64 {
        at(0, 23, 30)
    }

    fn line(v: &Value) -> String {
        serde_json::to_string(v).unwrap() + "\n"
    }

    fn assistant(ms: i64, id: &str, content: Value, output: u64) -> String {
        line(&json!({
            "parentUuid": null,
            "isSidechain": false,
            "message": {
                "model": "claude-opus-5-5", "id": id, "type": "message", "role": "assistant",
                "content": content,
                "usage": {
                    "input_tokens": 10, "cache_creation_input_tokens": 1000,
                    "cache_read_input_tokens": 100_000, "output_tokens": output,
                    "cache_creation": {"ephemeral_1h_input_tokens": 1000, "ephemeral_5m_input_tokens": 0},
                    "speed": null, "inference_geo": "global"
                }
            },
            "type": "assistant",
            "timestamp": iso(ms),
            "sessionId": "s"
        }))
    }

    fn user(ms: i64) -> String {
        line(&json!({
            "type": "user",
            "message": {"role": "user", "content": [{"type": "tool_result", "content": "{\"timestamp\":\"x\"}"}]},
            "timestamp": iso(ms),
        }))
    }

    fn tool(id: &str, name: &str) -> Value {
        json!([{"type": "tool_use", "id": id, "name": name, "input": {"file_path": "a"}}])
    }

    fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn counts_responses_tools_and_tokens_once() {
        let root = tempfile::tempdir().unwrap();
        let t = at(0, 10, 0);
        let text = json!([{"type": "text", "text": "hi"}]);
        // msg_a is written as two lines (text block, then tool block) with growing usage.
        let main = assistant(t, "msg_a", text.clone(), 10)
            + &assistant(t, "msg_a", tool("tu_1", "Edit"), 50)
            + &assistant(t + 1000, "msg_b", tool("tu_2", "Bash"), 7)
            + &line(
                &json!({"type": "assistant", "timestamp": iso(t), "message": {
                "model": "<synthetic>", "id": "x", "content": text, "usage": {"output_tokens": 0}}}),
            );
        write(root.path(), "p/s1.jsonl", &main);
        // A resumed session repeating msg_a must not count again.
        write(
            root.path(),
            "p/s2.jsonl",
            &assistant(t, "msg_a", tool("tu_1", "Edit"), 50),
        );

        let mut scanner = StatsScanner::default();
        scanner.scan(root.path(), now());
        let day = scanner.snapshot(now()).days.pop().unwrap();
        assert_eq!(day.date, today().format("%Y-%m-%d").to_string());
        assert_eq!(day.responses, 2);
        assert_eq!(day.tool_uses, 2);
        assert_eq!(day.code_edits, 1);
        assert_eq!(day.output_tokens, 57);
        assert_eq!(day.input_tokens, 20);
        assert_eq!(day.cache_write_tokens, 2000);
        assert_eq!(day.cache_read_tokens, 200_000);
        assert_eq!(day.sessions, 2);
        assert_eq!(
            day.tools,
            vec![
                ToolCount {
                    name: "Bash".into(),
                    count: 1
                },
                ToolCount {
                    name: "Edit".into(),
                    count: 1
                }
            ]
        );

        // Scanning again without changes adds nothing.
        scanner.scan(root.path(), now());
        assert_eq!(scanner.snapshot(now()).days.pop().unwrap(), day);
    }

    #[test]
    fn active_time_bridges_short_gaps_only() {
        let root = tempfile::tempdir().unwrap();
        let content =
            user(at(0, 9, 0)) + &assistant(at(0, 9, 3), "m1", json!([]), 1) + &user(at(0, 9, 20));
        write(root.path(), "p/s.jsonl", &content);
        let mut scanner = StatsScanner::default();
        scanner.scan(root.path(), now());
        let day = scanner.snapshot(now()).days.pop().unwrap();
        // 9:00-9:03 bridged (4 minutes), 9:20 alone (17 minutes is too long a gap).
        assert_eq!(day.active_minutes, 5);
    }

    #[test]
    fn reads_appended_lines() {
        let root = tempfile::tempdir().unwrap();
        let path = write(
            root.path(),
            "p/s.jsonl",
            &(assistant(at(2, 12, 0), "old", json!([]), 1)
                + &assistant(at(1, 12, 0), "y", json!([]), 1)),
        );
        let mut scanner = StatsScanner::default();
        scanner.scan(root.path(), now());
        let snap = scanner.snapshot(now());
        assert_eq!(snap.days.len(), CHART_DAYS as usize);
        assert_eq!(snap.days[CHART_DAYS as usize - 2].responses, 1);

        // A half-written line is left for the next scan.
        let full = assistant(at(0, 8, 0), "t", tool("tu", "Read"), 3);
        let (head, tail) = full.split_at(40);
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(head.as_bytes()).unwrap();
        drop(f);
        scanner.scan(root.path(), now());
        assert_eq!(scanner.snapshot(now()).days.last().unwrap().responses, 0);

        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(tail.as_bytes()).unwrap();
        drop(f);
        scanner.scan(root.path(), now());
        let snap = scanner.snapshot(now());
        assert_eq!(snap.days.last().unwrap().responses, 1);
        assert_eq!(snap.days.last().unwrap().tool_uses, 1);
    }

    #[test]
    fn skips_old_days_and_odd_lines() {
        let root = tempfile::tempdir().unwrap();
        let content = assistant(
            at(u64::from(WINDOW_DAYS) + 3, 12, 0),
            "ancient",
            json!([]),
            1,
        ) + "not json\n"
            + &line(&json!({"type": "assistant", "timestamp": iso(at(0, 1, 0)),
                "message": {"model": "claude-opus-5-5", "id": "str", "content": "plain text",
                    "usage": {"output_tokens": 4, "input_tokens": null}}}))
            + &line(&json!({"type": "assistant", "timestamp": iso(at(0, 1, 1)),
                "message": {"model": "claude-new-9", "id": "unknown", "content": [],
                    "usage": {"output_tokens": 4}}}));
        write(root.path(), "p/s.jsonl", &content);
        let mut scanner = StatsScanner::default();
        scanner.scan(root.path(), now());
        let snap = scanner.snapshot(now());
        let day = snap.days.last().unwrap();
        assert_eq!(day.responses, 2);
        assert_eq!(day.output_tokens, 8);
        assert!(
            scanner
                .days
                .keys()
                .all(|d| *d >= today() - chrono::Days::new(29))
        );
        assert!(!scanner.responses.contains_key("ancient"));
    }
}
