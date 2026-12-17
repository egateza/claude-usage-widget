//! "What's new" card in the panel: shown once after an update, and again on
//! request from the tray menu.

use std::sync::Mutex;

use cuw_core::changelog::{self, Release};
use cuw_core::config::Config;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{self, AppState};

/// Event sent to the panel when the card should appear or go away.
pub const EVENT_WHATS_NEW: &str = "whatsnew:changed";

/// `Some(last seen version)` while the card is due; `Some(None)` when it was
/// opened from the menu or the previous version is unknown.
#[derive(Default)]
pub struct WhatsNewState(Mutex<Option<Option<String>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNew {
    pub version: &'static str,
    /// Newest first; empty when the card is not shown.
    pub releases: Vec<Release>,
}

/// Decides at start whether this run follows an update. A fresh install (no
/// config file yet) just records the version.
pub fn init(cfg: &mut Config, had_config: bool) -> (WhatsNewState, bool) {
    let current = changelog::CURRENT;
    if cfg.last_seen_version.as_deref() == Some(current) {
        return (WhatsNewState::default(), false);
    }
    let due = had_config && changelog::has_notes(current);
    let previous = cfg.last_seen_version.clone();
    if due {
        (WhatsNewState(Mutex::new(Some(previous))), false)
    } else {
        cfg.last_seen_version = Some(current.to_owned());
        (WhatsNewState::default(), true)
    }
}

pub fn get(app: &AppHandle) -> WhatsNew {
    let due = app.state::<WhatsNewState>().0.lock().unwrap().clone();
    let releases = match due {
        Some(after) => {
            let locale = app.state::<AppState>().locale();
            changelog::between(after.as_deref(), changelog::CURRENT, locale)
        }
        None => Vec::new(),
    };
    WhatsNew {
        version: changelog::CURRENT,
        releases,
    }
}

/// Tray action: shows this version's notes in the panel.
pub fn open(app: &AppHandle) {
    {
        let state = app.state::<WhatsNewState>();
        let mut due = state.0.lock().unwrap();
        if due.is_none() {
            *due = Some(None);
        }
    }
    let _ = app.emit(EVENT_WHATS_NEW, ());
    let _ = app::show_panel(app);
}

/// The user closed the card: remember the version so it stays closed.
pub fn dismiss(app: &AppHandle) {
    *app.state::<WhatsNewState>().0.lock().unwrap() = None;
    let state = app.state::<AppState>();
    {
        let mut cfg = state.config.lock().unwrap();
        if cfg.last_seen_version.as_deref() != Some(changelog::CURRENT) {
            cfg.last_seen_version = Some(changelog::CURRENT.to_owned());
            if let Err(e) = cfg.save(&state.base) {
                *state.last_error.lock().unwrap() = Some(e.to_string());
            }
        }
    }
    let _ = app.emit(EVENT_WHATS_NEW, ());
}
