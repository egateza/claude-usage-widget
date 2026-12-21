//! Live usage: watches the widget's statusline records and every Claude Code
//! transcript (CLI, VS Code, SDK), and pushes snapshots to the UI.

use std::sync::Mutex;
use std::time::Duration;

use cuw_core::aggregate::{ONLINE_MS, UsageSnapshot};
use cuw_core::{paths, store};
use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{Debouncer, new_debouncer};
use tauri::{AppHandle, Emitter, Manager};

use crate::app::AppState;
use crate::tray;

/// Event with the latest [`UsageSnapshot`] as payload.
pub const EVENT_USAGE: &str = "usage:updated";

/// Re-evaluates on a timer too, so time-based changes (offline after 10
/// minutes, a reset time passing) show up without new files.
const TICK: Duration = Duration::from_secs(15);

/// Keeps the file watcher alive for the lifetime of the app.
struct WatcherGuard(#[allow(dead_code)] Mutex<Debouncer<RecommendedWatcher>>);

pub fn projects_dir() -> Option<std::path::PathBuf> {
    paths::claude_config_dir().map(|dir| dir.join("projects"))
}

pub fn start(app: &AppHandle) {
    let dir = paths::sessions_dir(&app.state::<AppState>().base);
    let _ = std::fs::create_dir_all(&dir);
    refresh(app, true);

    let handle = app.clone();
    let watcher = new_debouncer(Duration::from_millis(400), move |res: Result<_, _>| {
        if res.is_ok() {
            refresh(&handle, false);
            crate::stats::poke(&handle);
        }
    })
    .and_then(|mut debouncer| {
        debouncer
            .watcher()
            .watch(&dir, RecursiveMode::NonRecursive)?;
        // Transcripts of every Claude Code session, whatever client wrote them.
        if let Some(projects) = projects_dir().filter(|p| p.is_dir()) {
            debouncer
                .watcher()
                .watch(&projects, RecursiveMode::Recursive)?;
        }
        Ok(debouncer)
    });
    match watcher {
        Ok(debouncer) => {
            app.manage(WatcherGuard(Mutex::new(debouncer)));
        }
        // The timer below still picks up changes, just later.
        Err(e) => eprintln!("file watcher unavailable, falling back to polling: {e}"),
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            refresh(&handle, false);
        }
    });
}

/// Rebuilds the snapshot and sends it if it changed (or when `force`).
pub fn refresh(app: &AppHandle, force: bool) {
    let state = app.state::<AppState>();
    let now = cuw_core::now_ms();
    let records = store::read_all(&state.base);
    let activity = projects_dir()
        .map(|dir| state.activity.lock().unwrap().scan(&dir, now, ONLINE_MS))
        .unwrap_or_default();
    let snapshot = state.aggregator.lock().unwrap().snapshot(
        &records,
        crate::quota_api::latest().as_ref(),
        &activity,
        now,
    );
    let changed = {
        let mut last = state.snapshot.lock().unwrap();
        let changed = last.as_ref().is_none_or(|prev| !prev.same_as(&snapshot));
        *last = Some(snapshot.clone());
        changed
    };
    if changed || force {
        tray::update_tooltip(app, Some(&snapshot));
        tray::update_icon(app, Some(&snapshot));
        let _ = app.emit(EVENT_USAGE, &snapshot);
    }
}

pub fn latest(app: &AppHandle) -> Option<UsageSnapshot> {
    app.state::<AppState>().snapshot.lock().unwrap().clone()
}
