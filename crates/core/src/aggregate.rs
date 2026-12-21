//! Combines the per-session records into one [`UsageSnapshot`] for the UI,
//! and derives the pet's mood from it.

use serde::Serialize;

use crate::activity::{Activity, LimitHit, SessionActivity};
use crate::oauth_usage::ApiQuota;
use crate::store::{RateWindow, SessionRecord};

/// Without a statusline update for this long, the widget counts as offline.
pub const ONLINE_MS: i64 = 10 * 60 * 1000;
/// How long the pet stays "fresh" after a reset was detected.
pub const FRESH_MS: i64 = 60 * 1000;
/// A drop of at least this many points between two snapshots counts as a reset.
const RESET_DROP_PCT: f64 = 30.0;

/// The pet's state as derived from usage. `drag` is decided by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mood {
    Idle,
    Alert,
    Panic,
    Sleep,
    Fresh,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub five_hour: Option<RateWindow>,
    pub seven_day: Option<RateWindow>,
    /// Newest sign of Claude Code activity: a statusline update or a
    /// transcript write, from any client (epoch ms).
    pub last_update: Option<i64>,
    /// When the percentages were last reported by a statusline (epoch ms).
    pub quota_updated_at: Option<i64>,
    pub online: bool,
    pub just_reset: bool,
    pub mood: Mood,
    /// Highest of the two windows, 0–100; `None` without rate-limit data.
    pub peak_pct: Option<f64>,
    /// Statusline records updated within [`ONLINE_MS`], newest first.
    pub sessions: Vec<SessionRecord>,
    /// Sessions of any client (CLI, VS Code, SDK) active within [`ONLINE_MS`].
    pub active_sessions: Vec<SessionActivity>,
    /// Limits reported as reached in the transcripts and not reset yet.
    pub limit_hits: Vec<LimitHit>,
    pub now: i64,
}

impl UsageSnapshot {
    /// Equal apart from the clock: used to skip sending unchanged snapshots.
    pub fn same_as(&self, other: &UsageSnapshot) -> bool {
        UsageSnapshot {
            now: 0,
            ..self.clone()
        } == UsageSnapshot {
            now: 0,
            ..other.clone()
        }
    }
}

/// Keeps what is needed between snapshots to notice a quota reset.
#[derive(Debug, Default)]
pub struct Aggregator {
    prev_five: Option<RateWindow>,
    prev_seven: Option<RateWindow>,
    last_reset_at: Option<i64>,
}

impl Aggregator {
    /// Builds the snapshot from statusline `records` (any order), the usage
    /// endpoint's `api` quota and transcript `activity` at time `now` (epoch ms).
    pub fn snapshot(
        &mut self,
        records: &[SessionRecord],
        api: Option<&ApiQuota>,
        activity: &Activity,
        now: i64,
    ) -> UsageSnapshot {
        let mut sorted: Vec<&SessionRecord> = records.iter().collect();
        sorted.sort_by_key(|r| std::cmp::Reverse(r.received_at));

        // Limits are per account: take them from the newest report that has
        // any, a statusline record or the usage endpoint.
        let with_limits = sorted
            .iter()
            .find(|r| r.five_hour.is_some() || r.seven_day.is_some())
            .map(|r| (r.received_at, &r.five_hour, &r.seven_day));
        let from_api = api.map(|q| (q.fetched_at, &q.five_hour, &q.seven_day));
        let newest = match (with_limits, from_api) {
            (Some(s), Some(a)) => Some(if a.0 > s.0 { a } else { s }),
            (s, a) => s.or(a),
        };
        let quota_updated_at = newest.map(|(at, _, _)| at);
        let mut five = newest.and_then(|(_, f, _)| current(f.as_ref(), now));
        let mut seven = newest.and_then(|(_, _, s)| current(s.as_ref(), now));
        // A limit hit newer than the last statusline report means 100% until it resets.
        for hit in &activity.limit_hits {
            if hit.at <= quota_updated_at.unwrap_or(0) {
                continue;
            }
            let full = Some(RateWindow {
                used_pct: 100.0,
                resets_at: Some(hit.resets_at),
            });
            match hit.kind.as_str() {
                "five_hour" => five = full,
                k if k.starts_with("seven_day") => seven = full,
                _ => {}
            }
        }

        let reset = is_reset(self.prev_five.as_ref(), five.as_ref(), now)
            || is_reset(self.prev_seven.as_ref(), seven.as_ref(), now);
        if reset {
            self.last_reset_at = Some(now);
        }
        self.prev_five = five.clone();
        self.prev_seven = seven.clone();

        let last_update = sorted
            .first()
            .map(|r| r.received_at)
            .max(activity.last_activity);
        let online = last_update.is_some_and(|t| now - t < ONLINE_MS);
        let just_reset = self.last_reset_at.is_some_and(|t| now - t < FRESH_MS);
        let peak_pct = [&five, &seven]
            .into_iter()
            .flatten()
            .map(|w| w.used_pct)
            .reduce(f64::max);

        UsageSnapshot {
            mood: mood(online, just_reset, peak_pct),
            five_hour: five,
            seven_day: seven,
            last_update,
            quota_updated_at,
            online,
            just_reset,
            peak_pct,
            sessions: sorted
                .into_iter()
                .filter(|r| now - r.received_at < ONLINE_MS)
                .cloned()
                .collect(),
            active_sessions: activity.sessions.clone(),
            limit_hits: activity.limit_hits.clone(),
            now,
        }
    }
}

/// A window whose reset time has passed is back at 0% (Claude Code drops it too).
fn current(w: Option<&RateWindow>, now: i64) -> Option<RateWindow> {
    let w = w?;
    match w.resets_at {
        Some(at) if at * 1000 <= now => Some(RateWindow {
            used_pct: 0.0,
            resets_at: None,
        }),
        _ => Some(w.clone()),
    }
}

/// A reset happened if the reset time just passed, or usage dropped sharply.
fn is_reset(prev: Option<&RateWindow>, cur: Option<&RateWindow>, now: i64) -> bool {
    let (Some(prev), Some(cur)) = (prev, cur) else {
        return false;
    };
    let passed = prev.resets_at.is_some_and(|at| at * 1000 <= now);
    passed || prev.used_pct - cur.used_pct >= RESET_DROP_PCT
}

/// Order of checks from PLAN.md §2 (drag is handled by the UI).
pub fn mood(online: bool, just_reset: bool, peak_pct: Option<f64>) -> Mood {
    if !online {
        return Mood::Offline;
    }
    if just_reset {
        return Mood::Fresh;
    }
    match peak_pct {
        Some(p) if p >= 100.0 => Mood::Sleep,
        Some(p) if p > 80.0 => Mood::Panic,
        Some(p) if p >= 50.0 => Mood::Alert,
        _ => Mood::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60 * 1000;

    fn rec(
        id: &str,
        at: i64,
        five: Option<(f64, i64)>,
        seven: Option<(f64, i64)>,
    ) -> SessionRecord {
        let w = |(used_pct, resets): (f64, i64)| RateWindow {
            used_pct,
            resets_at: Some(resets),
        };
        SessionRecord {
            session_id: id.into(),
            received_at: at,
            model: None,
            project_dir: None,
            version: None,
            cost_usd: None,
            context_pct: None,
            five_hour: five.map(w),
            seven_day: seven.map(w),
        }
    }

    #[test]
    fn mood_thresholds() {
        assert_eq!(mood(false, true, Some(100.0)), Mood::Offline);
        assert_eq!(mood(true, true, Some(100.0)), Mood::Fresh);
        assert_eq!(mood(true, false, Some(100.0)), Mood::Sleep);
        assert_eq!(mood(true, false, Some(80.5)), Mood::Panic);
        assert_eq!(mood(true, false, Some(80.0)), Mood::Alert);
        assert_eq!(mood(true, false, Some(50.0)), Mood::Alert);
        assert_eq!(mood(true, false, Some(49.9)), Mood::Idle);
        assert_eq!(mood(true, false, None), Mood::Idle);
    }

    #[test]
    fn takes_limits_from_newest_record_that_has_them_and_peak_of_both() {
        let now = 100 * MIN;
        let far = 10_000_000_000;
        let records = vec![
            rec("old", now - 5 * MIN, Some((10.0, far)), Some((20.0, far))),
            rec("mid", now - 2 * MIN, Some((40.0, far)), Some((85.0, far))),
            rec("new", now - MIN, None, None),
        ];
        let s = Aggregator::default().snapshot(&records, None, &Activity::default(), now);
        assert_eq!(s.five_hour.unwrap().used_pct, 40.0);
        assert_eq!(s.peak_pct, Some(85.0));
        assert_eq!(s.mood, Mood::Panic);
        assert_eq!(s.last_update, Some(now - MIN));
        assert_eq!(
            s.sessions
                .iter()
                .map(|r| r.session_id.as_str())
                .collect::<Vec<_>>(),
            ["new", "mid", "old"]
        );
    }

    #[test]
    fn offline_after_ten_minutes_without_updates() {
        let now = 100 * MIN;
        let s = Aggregator::default().snapshot(
            &[rec("a", now - 11 * MIN, None, None)],
            None,
            &Activity::default(),
            now,
        );
        assert!(!s.online);
        assert_eq!(s.mood, Mood::Offline);
        assert!(s.sessions.is_empty());
        let s = Aggregator::default().snapshot(&[], None, &Activity::default(), now);
        assert_eq!(s.mood, Mood::Offline);
    }

    #[test]
    fn reset_time_passing_gives_fresh_then_idle() {
        let reset_s = 1_000_000; // epoch seconds
        let before = reset_s * 1000 - MIN;
        let records = vec![rec("a", before - MIN, Some((100.0, reset_s)), None)];
        let mut agg = Aggregator::default();
        assert_eq!(
            agg.snapshot(&records, None, &Activity::default(), before)
                .mood,
            Mood::Sleep
        );

        let after = reset_s * 1000 + 1000;
        let s = agg.snapshot(&records, None, &Activity::default(), after);
        assert_eq!(s.five_hour.as_ref().unwrap().used_pct, 0.0);
        assert!(s.just_reset);
        assert_eq!(s.mood, Mood::Fresh);

        let later = after + FRESH_MS + 1000;
        assert_eq!(
            agg.snapshot(&records, None, &Activity::default(), later)
                .mood,
            Mood::Idle
        );
    }

    #[test]
    fn sharp_drop_counts_as_reset_but_first_snapshot_does_not() {
        let now = 100 * MIN;
        let far = 10_000_000_000;
        let mut agg = Aggregator::default();
        let s = agg.snapshot(
            &[rec("a", now, Some((5.0, far)), None)],
            None,
            &Activity::default(),
            now,
        );
        assert!(!s.just_reset);
        agg.snapshot(
            &[rec("a", now, Some((90.0, far)), None)],
            None,
            &Activity::default(),
            now + 1,
        );
        let s = agg.snapshot(
            &[rec("a", now + 2, Some((3.0, far)), None)],
            None,
            &Activity::default(),
            now + 2,
        );
        assert!(s.just_reset);
    }

    #[test]
    fn transcript_activity_keeps_it_online_without_statusline() {
        let now = 100 * MIN;
        let far = 10_000_000_000;
        let records = vec![rec(
            "cli",
            now - 60 * MIN,
            Some((30.0, far)),
            Some((40.0, far)),
        )];
        let activity = Activity {
            last_activity: Some(now - MIN),
            sessions: vec![SessionActivity {
                session_id: "vscode".into(),
                project: None,
                entrypoint: Some("claude-vscode".into()),
                last_activity: now - MIN,
            }],
            limit_hits: vec![],
        };
        let s = Aggregator::default().snapshot(&records, None, &activity, now);
        assert!(s.online);
        assert_eq!(s.mood, Mood::Idle);
        assert_eq!(
            s.quota_updated_at,
            Some(now - 60 * MIN),
            "old percentages kept"
        );
        assert_eq!(s.peak_pct, Some(40.0));
        assert_eq!(s.active_sessions.len(), 1);
        assert!(
            s.sessions.is_empty(),
            "statusline record is older than 10 min"
        );

        // The usage endpoint fills in for the missing statusline.
        let api = ApiQuota {
            five_hour: Some(RateWindow {
                used_pct: 64.0,
                resets_at: Some(far),
            }),
            seven_day: None,
            fetched_at: now - 2 * MIN,
        };
        let s = Aggregator::default().snapshot(&records, Some(&api), &activity, now);
        assert_eq!(s.quota_updated_at, Some(now - 2 * MIN));
        assert_eq!(s.peak_pct, Some(64.0));
        assert_eq!(s.mood, Mood::Alert);
    }

    #[test]
    fn newer_statusline_wins_over_older_api_quota() {
        let now = 100 * MIN;
        let far = 10_000_000_000;
        let records = vec![rec("cli", now - MIN, Some((20.0, far)), None)];
        let api = ApiQuota {
            five_hour: Some(RateWindow {
                used_pct: 90.0,
                resets_at: Some(far),
            }),
            seven_day: None,
            fetched_at: now - 5 * MIN,
        };
        let s = Aggregator::default().snapshot(&records, Some(&api), &Activity::default(), now);
        assert_eq!(s.five_hour.unwrap().used_pct, 20.0);
        let s = Aggregator::default().snapshot(&[], Some(&api), &Activity::default(), now);
        assert_eq!(s.five_hour.unwrap().used_pct, 90.0);
    }

    #[test]
    fn limit_hit_in_transcript_means_sleep_until_reset() {
        let now = 100 * MIN;
        let reset_s = now / 1000 + 3600;
        let records = vec![rec("cli", now - 30 * MIN, Some((70.0, reset_s)), None)];
        let hit = |at| LimitHit {
            kind: "five_hour".into(),
            resets_at: reset_s,
            at,
        };
        let activity = Activity {
            last_activity: Some(now - MIN),
            sessions: vec![],
            limit_hits: vec![hit(now - 2 * MIN)],
        };
        let s = Aggregator::default().snapshot(&records, None, &activity, now);
        assert_eq!(s.five_hour.as_ref().unwrap().used_pct, 100.0);
        assert_eq!(s.mood, Mood::Sleep);

        // A statusline report newer than the hit wins.
        let activity = Activity {
            limit_hits: vec![hit(now - 40 * MIN)],
            ..activity
        };
        let s = Aggregator::default().snapshot(&records, None, &activity, now);
        assert_eq!(s.five_hour.unwrap().used_pct, 70.0);
    }

    #[test]
    fn same_as_ignores_the_clock() {
        let mut agg = Aggregator::default();
        let a = agg.snapshot(&[], None, &Activity::default(), 1);
        let b = agg.snapshot(&[], None, &Activity::default(), 2);
        assert!(a.same_as(&b));
    }
}
