//! Auto update from GitHub Releases: checks in the background, asks before
//! installing. The release's `latest.json` and signatures come from
//! `scripts/release.cjs`; the public key is in tauri.conf.json.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app::{self, AppState};
use crate::tray;

/// Event sent to windows when the update state changes; payload is [`UpdateStatus`].
pub const EVENT_UPDATE: &str = "update:changed";

const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum UpdateStatus {
    Idle,
    Checking,
    /// Result of a check the user asked for.
    UpToDate,
    #[serde(rename_all = "camelCase")]
    Available {
        version: String,
    },
    #[serde(rename_all = "camelCase")]
    Downloading {
        percent: Option<u8>,
    },
    Installing,
    #[serde(rename_all = "camelCase")]
    Error {
        message: String,
    },
}

#[derive(Default)]
pub struct UpdaterState {
    status: Mutex<Option<UpdateStatus>>,
    update: Mutex<Option<Update>>,
    /// Version already announced with a notification.
    notified: Mutex<Option<String>>,
}

pub fn status(app: &AppHandle) -> UpdateStatus {
    app.state::<UpdaterState>()
        .status
        .lock()
        .unwrap()
        .clone()
        .unwrap_or(UpdateStatus::Idle)
}

/// Version waiting to be installed, for the tray menu.
pub fn available(app: &AppHandle) -> Option<String> {
    app.state::<UpdaterState>()
        .update
        .lock()
        .unwrap()
        .as_ref()
        .map(|u| u.version.clone())
}

fn set(app: &AppHandle, status: UpdateStatus) {
    *app.state::<UpdaterState>().status.lock().unwrap() = Some(status.clone());
    let _ = app.emit(EVENT_UPDATE, status);
}

/// Checks soon after start and then every few hours. Debug builds only check
/// when asked, so development runs don't offer the published release.
pub fn start(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            tauri::async_runtime::block_on(check(&app, false));
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// Looks for a newer release. Background checks stay quiet when nothing is
/// found or the check fails; a check the user asked for shows the result.
pub async fn check(app: &AppHandle, manual: bool) {
    if matches!(
        status(app),
        UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Installing
    ) {
        return;
    }
    let before = status(app);
    if manual {
        set(app, UpdateStatus::Checking);
    }
    let result = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    match result {
        Ok(Some(update)) => {
            let version = update.version.clone();
            *app.state::<UpdaterState>().update.lock().unwrap() = Some(update);
            set(
                app,
                UpdateStatus::Available {
                    version: version.clone(),
                },
            );
            tray::refresh(app);
            notify(app, &version);
        }
        Ok(None) => {
            *app.state::<UpdaterState>().update.lock().unwrap() = None;
            set(
                app,
                if manual {
                    UpdateStatus::UpToDate
                } else {
                    UpdateStatus::Idle
                },
            );
            tray::refresh(app);
        }
        Err(e) if manual => set(
            app,
            UpdateStatus::Error {
                message: describe(app, &e),
            },
        ),
        Err(_) => set(app, before),
    }
}

/// Readable reason for a failed check. "No release manifest" covers both being
/// offline and a latest release published without `latest.json`.
fn describe(app: &AppHandle, error: &tauri_plugin_updater::Error) -> String {
    match error {
        tauri_plugin_updater::Error::ReleaseNotFound => {
            app.state::<AppState>().i18n().t("update.unreachable", &[])
        }
        other => other.to_string(),
    }
}

/// One system notification per new version.
fn notify(app: &AppHandle, version: &str) {
    let state = app.state::<UpdaterState>();
    let mut notified = state.notified.lock().unwrap();
    if notified.as_deref() == Some(version) {
        return;
    }
    *notified = Some(version.to_owned());
    let t = app.state::<AppState>().i18n();
    let _ = app
        .notification()
        .builder()
        .title(t.t("update.notify_title", &[("version", version)]))
        .body(t.t("update.notify_body", &[]))
        .show();
}

/// Downloads, verifies and installs the found update, then restarts. On
/// Windows the installer closes the app and starts it again itself.
pub async fn install(app: &AppHandle) {
    let Some(update) = app.state::<UpdaterState>().update.lock().unwrap().clone() else {
        return check(app, true).await;
    };
    if matches!(
        status(app),
        UpdateStatus::Downloading { .. } | UpdateStatus::Installing
    ) {
        return;
    }
    set(app, UpdateStatus::Downloading { percent: None });
    let mut received = 0u64;
    let mut shown = None;
    let result = update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let percent = total
                    .filter(|t| *t > 0)
                    .map(|t| (received.min(t) * 100 / t) as u8);
                if percent != shown {
                    shown = percent;
                    set(app, UpdateStatus::Downloading { percent });
                }
            },
            || set(app, UpdateStatus::Installing),
        )
        .await;
    match result {
        Ok(()) => app.restart(),
        Err(e) => set(
            app,
            UpdateStatus::Error {
                message: describe(app, &e),
            },
        ),
    }
}

/// Tray action: installs a found update, otherwise checks; shows the panel
/// so the progress or result is visible.
pub fn from_tray(app: &AppHandle) {
    let _ = app::show_panel(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if available(&app).is_some() {
            install(&app).await;
        } else {
            check(&app, true).await;
        }
    });
}
