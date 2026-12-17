//! Daily statistics from the transcripts, computed on a worker thread so the
//! first full read (all files of the last 30 days) never delays the usage
//! snapshot or the UI.

use std::sync::Mutex;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use cuw_core::stats::{StatsScanner, StatsSnapshot};
use tauri::{AppHandle, Emitter, Manager};

use crate::usage;

/// Event with the latest [`StatsSnapshot`] as payload.
pub const EVENT_STATS: &str = "stats:updated";

/// Rescan at least this often, so the day rolls over at midnight.
const TICK: Duration = Duration::from_secs(60);

pub struct StatsState {
    latest: Mutex<Option<StatsSnapshot>>,
    wake: Mutex<Option<Sender<()>>>,
}

impl StatsState {
    pub fn new() -> Self {
        Self {
            latest: Mutex::new(None),
            wake: Mutex::new(None),
        }
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    *app.state::<StatsState>().wake.lock().unwrap() = Some(tx);
    let handle = app.clone();
    std::thread::spawn(move || {
        let mut scanner = StatsScanner::default();
        loop {
            if let Some(dir) = usage::projects_dir() {
                let now = cuw_core::now_ms();
                scanner.scan(&dir, now);
                publish(&handle, scanner.snapshot(now));
            } else {
                publish(
                    &handle,
                    StatsScanner::default().snapshot(cuw_core::now_ms()),
                );
            }
            match rx.recv_timeout(TICK) {
                // Coalesce a burst of file events into one scan.
                Ok(()) => while rx.try_recv().is_ok() {},
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

/// Asks for a rescan (transcripts changed).
pub fn poke(app: &AppHandle) {
    if let Some(tx) = app.state::<StatsState>().wake.lock().unwrap().as_ref() {
        let _ = tx.send(());
    }
}

/// `None` until the first scan has finished.
pub fn latest(app: &AppHandle) -> Option<StatsSnapshot> {
    app.state::<StatsState>().latest.lock().unwrap().clone()
}

fn publish(app: &AppHandle, snapshot: StatsSnapshot) {
    let state = app.state::<StatsState>();
    let mut latest = state.latest.lock().unwrap();
    if latest.as_ref() != Some(&snapshot) {
        let _ = app.emit(EVENT_STATS, &snapshot);
        *latest = Some(snapshot);
    }
}
