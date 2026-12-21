//! Rate limits from Claude's account usage endpoint, the same data as
//! Claude Code's `/usage`.
//!
//! Claude Code sends rate limits to a statusline only in the terminal CLI, so
//! sessions in VS Code or the SDK leave the widget without percentages. The
//! app then asks this endpoint, signed in with the token Claude Code keeps in
//! `.credentials.json`. The token is only read: refreshing it here would
//! rotate Claude Code's own login, so an expired token is skipped until
//! Claude Code refreshes it.
//!
//! The endpoint is not documented, so parsing is lenient like the statusline.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::store::RateWindow;

/// Usage endpoint, called with `Authorization: Bearer <token>`.
pub const URL: &str = "https://api.anthropic.com/api/oauth/usage";
/// Beta header the endpoint expects for OAuth tokens.
pub const BETA_HEADER: (&str, &str) = ("anthropic-beta", "oauth-2025-04-20");

/// Tokens expiring within this many ms are treated as expired.
const EXPIRY_MARGIN_MS: i64 = 60 * 1000;

/// Percentages reported by the endpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiQuota {
    pub five_hour: Option<RateWindow>,
    pub seven_day: Option<RateWindow>,
    /// When the response was received, epoch ms.
    pub fetched_at: i64,
}

/// Claude Code's credentials file in `claude_dir`.
pub fn credentials_path(claude_dir: &Path) -> PathBuf {
    claude_dir.join(".credentials.json")
}

/// The access token from `.credentials.json`, if present and not expired at
/// `now_ms`. On macOS Claude Code keeps it in the Keychain instead, so there
/// this usually returns `None`.
pub fn read_token(claude_dir: &Path, now_ms: i64) -> Option<String> {
    let bytes = std::fs::read(credentials_path(claude_dir)).ok()?;
    token_from(&serde_json::from_slice(&bytes).ok()?, now_ms)
}

fn token_from(creds: &Value, now_ms: i64) -> Option<String> {
    let oauth = creds.get("claudeAiOauth")?;
    let expires_at = oauth.get("expiresAt").and_then(Value::as_i64);
    if expires_at.is_some_and(|at| at - EXPIRY_MARGIN_MS <= now_ms) {
        return None;
    }
    oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// Parses a response body received at `fetched_at` (ms). `None` when it has
/// neither window, e.g. an error body.
pub fn parse(body: &Value, fetched_at: i64) -> Option<ApiQuota> {
    let quota = ApiQuota {
        five_hour: window(body.get("five_hour")),
        seven_day: window(body.get("seven_day")),
        fetched_at,
    };
    (quota.five_hour.is_some() || quota.seven_day.is_some()).then_some(quota)
}

fn window(v: Option<&Value>) -> Option<RateWindow> {
    let v = v?;
    let used = v
        .get("utilization")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())?;
    let resets_at = v
        .get("resets_at")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.timestamp());
    Some(RateWindow {
        used_pct: used.clamp(0.0, 100.0),
        resets_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_valid_token_only() {
        let creds = |exp: i64| json!({"claudeAiOauth": {"accessToken": "tok", "expiresAt": exp}});
        assert_eq!(token_from(&creds(10_000_000), 0).as_deref(), Some("tok"));
        assert_eq!(token_from(&creds(10_000), 0), None, "expires within margin");
        assert_eq!(token_from(&creds(5), 10), None, "expired");
        assert_eq!(
            token_from(&json!({"claudeAiOauth": {"accessToken": "t"}}), 0).as_deref(),
            Some("t")
        );
        assert_eq!(token_from(&json!({"mcpOAuth": {}}), 0), None);
    }

    #[test]
    fn reads_token_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_token(dir.path(), 0), None);
        std::fs::write(
            credentials_path(dir.path()),
            r#"{"claudeAiOauth":{"accessToken":"abc","expiresAt":99999999}}"#,
        )
        .unwrap();
        assert_eq!(read_token(dir.path(), 0).as_deref(), Some("abc"));
    }

    #[test]
    fn parses_response() {
        let body = json!({
            "five_hour": {"utilization": 64.0, "utilization_precise": 63.3,
                          "resets_at": "2026-12-21T11:40:00+00:00"},
            "seven_day": {"utilization": 16.0, "resets_at": null},
            "seven_day_opus": null
        });
        let q = parse(&body, 7).unwrap();
        assert_eq!(
            q.five_hour,
            Some(RateWindow {
                used_pct: 64.0,
                resets_at: Some(1_797_853_200)
            })
        );
        assert_eq!(
            q.seven_day,
            Some(RateWindow {
                used_pct: 16.0,
                resets_at: None
            })
        );
        assert_eq!(q.fetched_at, 7);
    }

    #[test]
    fn rejects_bodies_without_windows() {
        assert_eq!(
            parse(&json!({"error": {"type": "authentication_error"}}), 0),
            None
        );
        assert_eq!(
            parse(
                &json!({"five_hour": null, "seven_day": {"utilization": "x"}}),
                0
            ),
            None
        );
    }
}
