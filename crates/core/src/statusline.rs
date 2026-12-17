//! Parsing the JSON that Claude Code sends to a statusline command on stdin.
//!
//! Extraction is deliberately lenient: every field may be missing or `null`,
//! and a field with an unexpected type is ignored instead of failing the whole
//! input. See <https://code.claude.com/docs/en/statusline>.

use serde_json::Value;

use crate::i18n::I18n;
use crate::store::{RateWindow, SessionRecord};

fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |cur, key| cur.get(key))
}

fn str_at(v: &Value, path: &[&str]) -> Option<String> {
    at(v, path).and_then(Value::as_str).map(str::to_owned)
}

fn f64_at(v: &Value, path: &[&str]) -> Option<f64> {
    at(v, path)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
}

fn window_at(v: &Value, name: &str) -> Option<RateWindow> {
    let used_pct = f64_at(v, &["rate_limits", name, "used_percentage"])?;
    Some(RateWindow {
        used_pct: used_pct.clamp(0.0, 100.0),
        resets_at: f64_at(v, &["rate_limits", name, "resets_at"]).map(|s| s as i64),
    })
}

impl SessionRecord {
    /// Builds a record from statusline input received at `received_at` (ms).
    pub fn from_input(input: &Value, received_at: i64) -> Self {
        Self {
            session_id: str_at(input, &["session_id"]).unwrap_or_else(|| "unknown".into()),
            received_at,
            model: str_at(input, &["model", "display_name"])
                .or_else(|| str_at(input, &["model", "id"])),
            project_dir: str_at(input, &["workspace", "project_dir"])
                .or_else(|| str_at(input, &["workspace", "current_dir"]))
                .or_else(|| str_at(input, &["cwd"])),
            version: str_at(input, &["version"]),
            cost_usd: f64_at(input, &["cost", "total_cost_usd"]),
            context_pct: f64_at(input, &["context_window", "used_percentage"]),
            five_hour: window_at(input, "five_hour"),
            seven_day: window_at(input, "seven_day"),
        }
    }
}

/// The widget's own one-line statusline, e.g. `Opus · 5h 42% · 7d 18% · ctx 31%`.
pub fn format_line(i18n: &I18n, record: Option<&SessionRecord>) -> String {
    let Some(r) = record else {
        return i18n.t("statusline.waiting", &[]);
    };
    let pct = |p: f64| format!("{:.0}", p.round());
    let mut parts: Vec<String> = Vec::new();
    if let Some(model) = &r.model {
        parts.push(model.clone());
    }
    if let Some(w) = &r.five_hour {
        parts.push(i18n.t("statusline.five_hour", &[("pct", &pct(w.used_pct))]));
    }
    if let Some(w) = &r.seven_day {
        parts.push(i18n.t("statusline.seven_day", &[("pct", &pct(w.used_pct))]));
    }
    if let Some(c) = r.context_pct {
        parts.push(i18n.t("statusline.context", &[("pct", &pct(c))]));
    }
    if parts.is_empty() {
        return i18n.t("statusline.waiting", &[]);
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn parses_full_input() {
        let r = SessionRecord::from_input(&fixture("full.json"), 1_000);
        assert_eq!(r.session_id, "6f1c9a52-3d7e-4b8a-9a0f-2c5d1e7b8f40");
        assert_eq!(r.model.as_deref(), Some("Opus 5.5"));
        assert_eq!(r.project_dir.as_deref(), Some("/home/user/projects/demo"));
        assert_eq!(r.cost_usd, Some(1.2345));
        assert_eq!(r.context_pct, Some(31.4));
        assert_eq!(
            r.five_hour,
            Some(RateWindow {
                used_pct: 42.0,
                resets_at: Some(1_797_000_000)
            })
        );
        assert_eq!(
            r.seven_day,
            Some(RateWindow {
                used_pct: 18.5,
                resets_at: Some(1_797_400_000)
            })
        );
        assert_eq!(r.received_at, 1_000);
    }

    #[test]
    fn tolerates_missing_null_and_wrong_types() {
        let r = SessionRecord::from_input(&fixture("early_session.json"), 5);
        assert_eq!(r.session_id, "early");
        assert_eq!(r.context_pct, None);
        assert_eq!(r.five_hour, None);
        assert_eq!(r.seven_day, None);
        assert_eq!(r.cost_usd, None, "string cost is ignored");

        let r = SessionRecord::from_input(&serde_json::json!({}), 5);
        assert_eq!(r.session_id, "unknown");
    }

    #[test]
    fn one_window_may_be_absent() {
        let v = serde_json::json!({
            "session_id": "s",
            "rate_limits": { "five_hour": { "used_percentage": 120, "resets_at": 10 } }
        });
        let r = SessionRecord::from_input(&v, 0);
        assert_eq!(r.five_hour.unwrap().used_pct, 100.0, "clamped");
        assert!(r.seven_day.is_none());
    }

    #[test]
    fn formats_the_line() {
        let en = I18n::new("en");
        let id = I18n::new("id");
        let r = SessionRecord::from_input(&fixture("full.json"), 0);
        assert_eq!(
            format_line(&en, Some(&r)),
            "Opus 5.5 · 5h 42% · 7d 19% · ctx 31%"
        );
        assert_eq!(
            format_line(&id, Some(&r)),
            "Opus 5.5 · 5j 42% · 7h 19% · ctx 31%"
        );
        assert_eq!(
            format_line(&en, None),
            "Claude Usage Widget: waiting for data"
        );
    }
}
