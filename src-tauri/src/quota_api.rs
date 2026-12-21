//! Polls Claude's usage endpoint for the 5-hour and 7-day percentages.
//!
//! The statusline only reports them from the terminal CLI; this fills in for
//! VS Code, SDK and other sessions. See `cuw_core::oauth_usage`.

use std::sync::Mutex;
use std::time::Duration;

use cuw_core::oauth_usage::{self, ApiQuota};
use cuw_core::paths;
use tauri::AppHandle;

use crate::usage;

/// How often to ask while Claude Code is in use.
const ACTIVE_INTERVAL_MS: i64 = 3 * 60 * 1000;
/// How often to ask while nothing is running, to notice resets.
const IDLE_INTERVAL_MS: i64 = 15 * 60 * 1000;
/// Wait after the endpoint says "too many requests".
const BACKOFF_MS: i64 = 10 * 60 * 1000;
/// A statusline report newer than this makes a request unnecessary.
const STATUSLINE_FRESH_MS: i64 = 2 * 60 * 1000;
const CHECK_EVERY: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(20);

static LATEST: Mutex<Option<ApiQuota>> = Mutex::new(None);

/// The last quota received from the endpoint.
pub fn latest() -> Option<ApiQuota> {
    LATEST.lock().unwrap().clone()
}

enum Outcome {
    Got(ApiQuota),
    /// No usable token, or the endpoint refused it: try again later.
    Skipped,
    RateLimited,
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut next_at = 0_i64;
        loop {
            let now = cuw_core::now_ms();
            if now >= next_at {
                let snapshot = usage::latest(&app);
                let online = snapshot.as_ref().is_some_and(|s| s.online);
                let interval = if online {
                    ACTIVE_INTERVAL_MS
                } else {
                    IDLE_INTERVAL_MS
                };
                // The statusline (terminal CLI) just reported: nothing to add.
                let api_at = latest().map(|q| q.fetched_at).unwrap_or(0);
                let statusline_fresh = snapshot
                    .and_then(|s| s.quota_updated_at)
                    .is_some_and(|at| at > api_at && now - at < STATUSLINE_FRESH_MS);
                next_at = now + interval;
                if !statusline_fresh {
                    match tauri::async_runtime::block_on(fetch(now)) {
                        Outcome::Got(quota) => {
                            *LATEST.lock().unwrap() = Some(quota);
                            usage::refresh(&app, false);
                        }
                        Outcome::RateLimited => next_at = now + BACKOFF_MS,
                        Outcome::Skipped => {}
                    }
                }
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

async fn fetch(now: i64) -> Outcome {
    let Some(token) = paths::claude_config_dir().and_then(|dir| oauth_usage::read_token(&dir, now))
    else {
        return Outcome::Skipped;
    };
    // ring, like tauri-plugin-updater: one TLS backend in the app.
    #[allow(deprecated)]
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let client = match reqwest::Client::builder()
        .user_agent(concat!("claude-usage-widget/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("usage endpoint: {e}");
            return Outcome::Skipped;
        }
    };
    let response = client
        .get(oauth_usage::URL)
        .bearer_auth(token)
        .header(oauth_usage::BETA_HEADER.0, oauth_usage::BETA_HEADER.1)
        .send()
        .await;
    let response = match response {
        Ok(r) => r,
        Err(e) => {
            eprintln!("usage endpoint: {e}");
            return Outcome::Skipped;
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Outcome::RateLimited;
    }
    if !status.is_success() {
        eprintln!("usage endpoint: HTTP {status}");
        return Outcome::Skipped;
    }
    match response.json::<serde_json::Value>().await {
        Ok(body) => oauth_usage::parse(&body, cuw_core::now_ms())
            .map(Outcome::Got)
            .unwrap_or(Outcome::Skipped),
        Err(e) => {
            eprintln!("usage endpoint: {e}");
            Outcome::Skipped
        }
    }
}
