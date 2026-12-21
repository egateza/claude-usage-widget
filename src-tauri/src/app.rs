//! The background app: tray icon plus borderless windows, no main window.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cuw_core::activity::ActivityScanner;
use cuw_core::aggregate::{Aggregator, UsageSnapshot};
use cuw_core::config::Config;
use cuw_core::i18n::{self, I18n};
use cuw_core::{paths, store};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::panel::TrayAnchor;
use crate::stats::StatsState;
use crate::updater::UpdaterState;
use crate::{commands, media, panel, pet, quota_api, stats, tray, updater, usage, whats_new};

pub const PANEL: &str = "panel";

pub struct AppState {
    pub base: PathBuf,
    pub config: Mutex<Config>,
    /// Last error from a tray action, shown in the panel.
    pub last_error: Mutex<Option<String>>,
    pub aggregator: Mutex<Aggregator>,
    /// Incremental reader of Claude Code transcripts (all clients).
    pub activity: Mutex<ActivityScanner>,
    /// Latest snapshot sent to the windows.
    pub snapshot: Mutex<Option<UsageSnapshot>>,
    /// When the panel was last shown; blur right after showing is ignored.
    panel_shown_at: Mutex<Option<Instant>>,
}

impl AppState {
    pub fn locale(&self) -> &'static str {
        i18n::resolve(&self.config.lock().unwrap().locale)
    }

    pub fn i18n(&self) -> I18n {
        I18n::new(self.locale())
    }
}

pub fn run() {
    let base = paths::data_dir();
    store::prune(&base, cuw_core::now_ms(), store::MAX_AGE_MS);
    let had_config = paths::config_file(&base).exists();
    let mut config = Config::load(&base);
    let (whats_new, record_version) = whats_new::init(&mut config, had_config);
    if record_version {
        let _ = config.save(&base);
    }
    let state = AppState {
        config: Mutex::new(config),
        base,
        last_error: Mutex::new(None),
        aggregator: Mutex::new(Aggregator::default()),
        activity: Mutex::new(ActivityScanner::default()),
        snapshot: Mutex::new(None),
        panel_shown_at: Mutex::new(None),
    };

    tauri::Builder::default()
        // Starting the app again only brings up the panel.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let _ = show_panel(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .manage(StatsState::new())
        .manage(UpdaterState::default())
        .manage(whats_new)
        .manage(TrayAnchor::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::get_snapshot,
            commands::get_stats,
            commands::get_pet_view,
            commands::pet_ready,
            commands::get_update_status,
            commands::check_update,
            commands::install_update,
            commands::get_whats_new,
            commands::dismiss_whats_new,
        ])
        .setup(|app| {
            // No Dock icon and no app menu bar: tray only.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            tray::create(app.handle())?;
            usage::start(app.handle());
            quota_api::start(app.handle());
            stats::start(app.handle());
            media::start(app.handle());
            updater::start(app.handle());
            pet::apply(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the app")
        .run(|_app, event| {
            // Keep running with every window closed; only "Quit" (exit code set) ends the app.
            if let RunEvent::ExitRequested { api, code, .. } = event
                && code.is_none()
            {
                api.prevent_exit();
            }
        });
}

/// Shows the small borderless panel next to the tray icon, creating it on first use.
pub fn show_panel(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    *state.panel_shown_at.lock().unwrap() = Some(Instant::now());
    let window = match app.get_webview_window(PANEL) {
        Some(window) => window,
        None => {
            let window =
                WebviewWindowBuilder::new(app, PANEL, WebviewUrl::App("panel/index.html".into()))
                    .title(state.i18n().t("app.name", &[]))
                    .inner_size(panel::SIZE.width, panel::SIZE.height)
                    .resizable(false)
                    .decorations(false)
                    .skip_taskbar(true)
                    .always_on_top(true)
                    .visible(false)
                    .build()?;
            let handle = app.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::Focused(false) = event {
                    hide_panel_on_blur(&handle);
                }
            });
            window
        }
    };
    if let Some(pos) = panel::position(app, &window) {
        window.set_position(pos)?;
    }
    window.show()?;
    window.set_focus()?;
    Ok(())
}

/// Closes the panel when it loses focus, like a tray menu does.
fn hide_panel_on_blur(app: &AppHandle) {
    let state = app.state::<AppState>();
    let just_shown = state
        .panel_shown_at
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < Duration::from_millis(400));
    if just_shown {
        return;
    }
    if let Some(window) = app.get_webview_window(PANEL) {
        let _ = window.hide();
    }
}
