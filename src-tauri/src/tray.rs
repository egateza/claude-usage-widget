//! Tray icon and its menu.

use std::sync::Mutex;

use cuw_core::aggregate::{Mood, UsageSnapshot};
use cuw_core::claude_settings;
use cuw_core::config::{CHARACTERS, InfoMode, PetSettings};
use cuw_core::i18n::{self, I18n};
use cuw_core::{paths, tray_icon};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::app::{self, AppState};
use crate::{pet, updater, whats_new};

const TRAY_ID: &str = "main";
const OPEN_PANEL: &str = "open_panel";
const TOGGLE_STATUSLINE: &str = "toggle_statusline";
const QUIT: &str = "quit";
const UPDATE: &str = "update";
const WHATS_NEW: &str = "whats_new";
const LOCALE_PREFIX: &str = "locale:";
const PET_VISIBLE: &str = "pet:visible";
const PET_ON_TOP: &str = "pet:on_top";
const PET_CLICK_THROUGH: &str = "pet:click_through";
const PET_MEDIA: &str = "pet:media";
const INFO_PREFIX: &str = "info:";
const CHARACTER_PREFIX: &str = "character:";
const SIZE_PREFIX: &str = "size:";

/// Event sent to windows when the language changes; payload is the locale code.
pub const EVENT_LOCALE: &str = "locale:changed";
/// Event sent to windows when the statusline setup changes.
pub const EVENT_STATUS: &str = "status:changed";

/// Tray icons are drawn at 2× (32 px): sharp at 100 % and 200 % display scale.
const ICON_SCALE: u32 = 2;

/// Character and mood the tray icon currently shows.
static SHOWN: Mutex<Option<(String, Mood)>> = Mutex::new(None);

/// Head of the pet's character with the expression of `mood`.
fn icon_for(app: &AppHandle, mood: Mood) -> (String, Option<Image<'static>>) {
    let character = app
        .state::<AppState>()
        .config
        .lock()
        .unwrap()
        .pet
        .character
        .clone();
    let side = tray_icon::GRID * ICON_SCALE;
    let image = tray_icon::render(&character, mood, ICON_SCALE)
        .map(|rgba| Image::new_owned(rgba, side, side));
    (character, image)
}

/// Shows the pet's head for the snapshot's mood, if it changed.
pub fn update_icon(app: &AppHandle, snapshot: Option<&UsageSnapshot>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let mood = snapshot.map_or(Mood::Idle, |s| s.mood);
    let (character, image) = icon_for(app, mood);
    let mut shown = SHOWN.lock().unwrap();
    if shown.as_ref() == Some(&(character.clone(), mood)) {
        return;
    }
    if let Some(image) = image
        && tray.set_icon(Some(image)).is_ok()
    {
        *shown = Some((character, mood));
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let (character, head) = icon_for(app, Mood::Idle);
    let icon = match head {
        Some(head) => {
            *SHOWN.lock().unwrap() = Some((character, Mood::Idle));
            head
        }
        None => app
            .default_window_icon()
            .cloned()
            .expect("bundle icon missing from tauri.conf.json"),
    };
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(app.state::<AppState>().i18n().t("tray.tooltip", &[]))
        .menu(&build_menu(app)?)
        // Left click opens the panel; the menu is on right click. (On Linux
        // AppIndicator any click opens the menu, which also has "Open panel".)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            crate::panel::remember(tray.app_handle(), &event);
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = app::show_panel(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<AppState>();
    let t = state.i18n();
    let pref = state.config.lock().unwrap().locale.clone();
    let installed = paths::claude_config_dir().is_some_and(|d| claude_settings::is_installed(&d));

    let open = MenuItem::with_id(
        app,
        OPEN_PANEL,
        t.t("tray.open_panel", &[]),
        true,
        None::<&str>,
    )?;
    let statusline = CheckMenuItem::with_id(
        app,
        TOGGLE_STATUSLINE,
        t.t("tray.statusline", &[]),
        true,
        installed,
        None::<&str>,
    )?;

    let mut languages = vec![CheckMenuItem::with_id(
        app,
        format!("{LOCALE_PREFIX}auto"),
        t.t("tray.language_auto", &[]),
        true,
        pref == "auto",
        None::<&str>,
    )?];
    for code in i18n::supported() {
        languages.push(CheckMenuItem::with_id(
            app,
            format!("{LOCALE_PREFIX}{code}"),
            t.t(&format!("language.{code}"), &[]),
            true,
            pref == code,
            None::<&str>,
        )?);
    }
    let language_items: Vec<&dyn IsMenuItem<Wry>> = languages
        .iter()
        .map(|i| i as &dyn IsMenuItem<Wry>)
        .collect();
    let language = Submenu::with_items(app, t.t("tray.language", &[]), true, &language_items)?;

    let pet = state.config.lock().unwrap().pet.clone();
    let check = |id: &str, key: &str, checked: bool| {
        CheckMenuItem::with_id(app, id, t.t(key, &[]), true, checked, None::<&str>)
    };
    let show_pet = check(PET_VISIBLE, "tray.show_pet", pet.visible)?;
    let on_top = check(PET_ON_TOP, "tray.always_on_top", pet.always_on_top)?;
    let click_through = check(PET_CLICK_THROUGH, "tray.click_through", pet.click_through)?;
    let media = check(PET_MEDIA, "tray.media", pet.media)?;
    let characters = CHARACTERS
        .iter()
        .map(|id| {
            check(
                &format!("{CHARACTER_PREFIX}{id}"),
                &format!("character.{id}"),
                pet.character == *id,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let character = submenu(app, &t, "tray.character", &characters)?;
    let sizes = [1u8, 2]
        .iter()
        .map(|k| {
            check(
                &format!("{SIZE_PREFIX}{k}"),
                &format!("tray.size_{k}"),
                pet.scale == *k,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let size = submenu(app, &t, "tray.size", &sizes)?;
    let infos = InfoMode::ALL
        .iter()
        .map(|m| {
            let id = m.as_str();
            check(
                &format!("{INFO_PREFIX}{id}"),
                &format!("tray.info_{id}"),
                pet.info == *m,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let info = submenu(app, &t, "tray.info", &infos)?;

    let update_label = match updater::available(app) {
        Some(version) => t.t("tray.install_update", &[("version", &version)]),
        None => t.t("tray.check_update", &[]),
    };
    let update = MenuItem::with_id(app, UPDATE, update_label, true, None::<&str>)?;
    let whats_new = MenuItem::with_id(
        app,
        WHATS_NEW,
        t.t("tray.whats_new", &[]),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT, t.t("tray.quit", &[]), true, None::<&str>)?;
    Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &show_pet,
            &on_top,
            &click_through,
            &media,
            &info,
            &character,
            &size,
            &PredefinedMenuItem::separator(app)?,
            &statusline,
            &language,
            &PredefinedMenuItem::separator(app)?,
            &update,
            &whats_new,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )
}

fn submenu(
    app: &AppHandle,
    t: &I18n,
    key: &str,
    items: &[CheckMenuItem<Wry>],
) -> tauri::Result<Submenu<Wry>> {
    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
    Submenu::with_items(app, t.t(key, &[]), true, &refs)
}

/// Rebuilds the menu and tooltip (after a language or status change).
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    if let Ok(menu) = build_menu(app) {
        let _ = tray.set_menu(Some(menu));
    }
    let snapshot = crate::usage::latest(app);
    update_tooltip(app, snapshot.as_ref());
    update_icon(app, snapshot.as_ref());
}

/// Tooltip with the current usage, e.g. "5h 42% · weekly 18%".
pub fn update_tooltip(app: &AppHandle, snapshot: Option<&UsageSnapshot>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let t = app.state::<AppState>().i18n();
    let pct = |w: Option<&cuw_core::store::RateWindow>| {
        w.map_or_else(|| "–".to_owned(), |w| format!("{:.0}", w.used_pct))
    };
    let text = match snapshot {
        Some(s) if s.peak_pct.is_some() => t.t(
            "tray.tooltip_usage",
            &[
                ("five", &pct(s.five_hour.as_ref())),
                ("week", &pct(s.seven_day.as_ref())),
            ],
        ),
        _ => t.t("tray.tooltip", &[]),
    };
    let _ = tray.set_tooltip(Some(text));
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        OPEN_PANEL => {
            let _ = app::show_panel(app);
        }
        TOGGLE_STATUSLINE => {
            toggle_statusline(app);
            refresh(app);
            let _ = app.emit(EVENT_STATUS, ());
        }
        QUIT => app.exit(0),
        UPDATE => updater::from_tray(app),
        WHATS_NEW => whats_new::open(app),
        PET_VISIBLE => update_pet(app, |p| p.visible = !p.visible),
        PET_ON_TOP => update_pet(app, |p| p.always_on_top = !p.always_on_top),
        PET_CLICK_THROUGH => update_pet(app, |p| p.click_through = !p.click_through),
        PET_MEDIA => update_pet(app, |p| p.media = !p.media),
        _ => {
            if let Some(pref) = id.strip_prefix(LOCALE_PREFIX) {
                set_locale(app, pref);
            } else if let Some(character) = id.strip_prefix(CHARACTER_PREFIX) {
                let character = character.to_owned();
                update_pet(app, move |p| p.character = character);
            } else if let Some(mode) = id.strip_prefix(INFO_PREFIX).and_then(InfoMode::parse) {
                update_pet(app, move |p| p.info = mode);
            } else if let Some(scale) = id.strip_prefix(SIZE_PREFIX).and_then(|s| s.parse().ok()) {
                update_pet(app, |p| p.scale = scale);
            }
        }
    }
}

/// Changes the pet settings, saves them and applies them to the window.
fn update_pet(app: &AppHandle, change: impl FnOnce(&mut PetSettings)) {
    let state = app.state::<AppState>();
    {
        let mut cfg = state.config.lock().unwrap();
        let mut pet = cfg.pet.clone();
        change(&mut pet);
        cfg.pet = pet.sanitized();
        if let Err(e) = cfg.save(&state.base) {
            *state.last_error.lock().unwrap() = Some(e.to_string());
        }
    }
    if let Err(e) = pet::apply(app) {
        *state.last_error.lock().unwrap() = Some(e.to_string());
    }
    refresh(app);
}

fn toggle_statusline(app: &AppHandle) {
    let state = app.state::<AppState>();
    let result = (|| -> Result<(), String> {
        let claude_dir = paths::claude_config_dir().ok_or("home directory not found")?;
        let mut cfg = state.config.lock().unwrap();
        if claude_settings::is_installed(&claude_dir) {
            claude_settings::uninstall(&claude_dir, &mut cfg).map_err(|e| e.to_string())?;
        } else {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            claude_settings::install(&claude_dir, &exe, &mut cfg).map_err(|e| e.to_string())?;
        }
        cfg.save(&state.base).map_err(|e| e.to_string())
    })();
    *state.last_error.lock().unwrap() = result.err();
}

fn set_locale(app: &AppHandle, pref: &str) {
    let state = app.state::<AppState>();
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.locale = pref.to_owned();
        if let Err(e) = cfg.save(&state.base) {
            *state.last_error.lock().unwrap() = Some(e.to_string());
        }
    }
    refresh(app);
    let _ = app.emit(EVENT_LOCALE, state.locale());
}
