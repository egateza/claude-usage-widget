//! Commands the web UI can call.

use cuw_core::aggregate::UsageSnapshot;
use cuw_core::config::PetSettings;
use cuw_core::stats::StatsSnapshot;
use cuw_core::{claude_settings, paths};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::app::AppState;
use crate::{pet, stats, usage};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub locale: &'static str,
    pub statusline_installed: bool,
    pub last_error: Option<String>,
    pub data_dir: String,
}

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> Status {
    Status {
        locale: state.locale(),
        statusline_installed: paths::claude_config_dir()
            .is_some_and(|dir| claude_settings::is_installed(&dir)),
        last_error: state.last_error.lock().unwrap().clone(),
        data_dir: state.base.display().to_string(),
    }
}

#[tauri::command]
pub fn get_snapshot(app: AppHandle) -> Option<UsageSnapshot> {
    usage::latest(&app)
}

/// `None` while the first scan of the transcripts is still running.
#[tauri::command]
pub fn get_stats(app: AppHandle) -> Option<StatsSnapshot> {
    stats::latest(&app)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetView {
    pub locale: &'static str,
    pub settings: PetSettings,
    pub snapshot: Option<UsageSnapshot>,
}

#[tauri::command]
pub fn get_pet_view(app: AppHandle, state: State<'_, AppState>) -> PetView {
    PetView {
        locale: state.locale(),
        settings: state.config.lock().unwrap().pet.clone(),
        snapshot: usage::latest(&app),
    }
}

#[tauri::command]
pub fn pet_ready(app: AppHandle) {
    pet::ready(&app);
}
