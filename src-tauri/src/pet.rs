//! The floating pet window: transparent, borderless, optionally always on top.

use cuw_core::config::{InfoMode, PetSettings};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalRect, PhysicalSize,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::app::AppState;

pub const PET: &str = "pet";
/// Event with the current [`PetSettings`] as payload.
pub const EVENT_PET_SETTINGS: &str = "pet:settings";

/// Sprite size at scale 1 (64 sprite pixels × 2), in logical pixels.
const SPRITE_PX: f64 = 128.0;
/// Room above the sprite for the speech bubble, at scale 1. Keep in sync with ui/pet/style.css.
const BUBBLE_PX: f64 = 40.0;
/// Room below the sprite for the usage bars, at scale 1. Keep in sync with ui/pet/style.css.
const INFO_PX: f64 = 34.0;
/// Extra width so the bubble has some room beside the sprite, at scale 1.
const SIDE_PX: f64 = 32.0;
/// The window counts as "let go" once it has not moved for this long.
const SETTLE: Duration = Duration::from_millis(400);

fn window_size(s: &PetSettings) -> LogicalSize<f64> {
    let k = f64::from(s.scale);
    // Room for the bars stays reserved in hover mode so the window never jumps.
    let info = if s.info == InfoMode::Never {
        0.0
    } else {
        INFO_PX
    };
    LogicalSize::new(
        (SPRITE_PX + SIDE_PX) * k,
        (BUBBLE_PX + SPRITE_PX + info) * k,
    )
}

fn settings(app: &AppHandle) -> PetSettings {
    app.state::<AppState>().config.lock().unwrap().pet.clone()
}

/// Creates the pet window (hidden) if needed and applies the current
/// settings. The page calls `pet_ready` after its first frame, which shows it.
pub fn apply(app: &AppHandle) -> tauri::Result<()> {
    let s = settings(app);
    let window = match app.get_webview_window(PET) {
        Some(w) => w,
        None if s.visible => create(app, &s)?,
        None => return Ok(()),
    };
    window.set_size(window_size(&s))?;
    // A bigger size can push the pet past the screen edge.
    keep_on_screen(&window);
    window.set_always_on_top(s.always_on_top)?;
    window.set_ignore_cursor_events(s.click_through)?;
    if s.visible {
        window.show()?;
    } else {
        window.hide()?;
    }
    let _ = app.emit_to(PET, EVENT_PET_SETTINGS, &s);
    Ok(())
}

fn create(app: &AppHandle, s: &PetSettings) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, PET, WebviewUrl::App("pet/index.html".into()))
        .title("Claude Usage Widget pet")
        .inner_size(window_size(s).width, window_size(s).height)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(s.always_on_top)
        .visible_on_all_workspaces(true)
        // Clicking the pet must not take focus away from the app you work in.
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    let position = s
        .position
        .map(|(x, y)| PhysicalPosition::new(x, y))
        .filter(|p| on_screen(&window, *p))
        .or_else(|| default_position(&window));
    if let Some(p) = position {
        window.set_position(p)?;
    }
    keep_on_screen(&window);
    window.set_ignore_cursor_events(s.click_through)?;
    watch_moves(app, &window);
    Ok(window)
}

/// Called by the page once its first frame is drawn, to avoid a blank flash.
pub fn ready(app: &AppHandle) {
    if settings(app).visible
        && let Some(w) = app.get_webview_window(PET)
    {
        let _ = w.show();
    }
}

/// After the window stops moving (the user let go of it, or it was moved by
/// code), puts it back inside the screen and saves the position. Done here
/// rather than in the page because the OS owns the mouse during a drag and
/// the page cannot tell reliably when it ends.
fn watch_moves(app: &AppHandle, window: &WebviewWindow) {
    let (tx, rx) = mpsc::channel::<()>();
    window.on_window_event(move |event| {
        if let WindowEvent::Moved(_) = event {
            let _ = tx.send(());
        }
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // Each burst of moves ends after SETTLE without a new one.
        while rx.recv().is_ok() {
            loop {
                match rx.recv_timeout(SETTLE) {
                    Ok(()) => continue,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if let Some(window) = app.get_webview_window(PET) {
                let pos = keep_on_screen(&window);
                save_position(&app, pos);
            }
        }
    });
}

fn save_position(app: &AppHandle, pos: Option<PhysicalPosition<i32>>) {
    let Some(pos) = pos else { return };
    let state = app.state::<AppState>();
    let mut cfg = state.config.lock().unwrap();
    if cfg.pet.position != Some((pos.x, pos.y)) {
        cfg.pet.position = Some((pos.x, pos.y));
        let _ = cfg.save(&state.base);
    }
}

/// Moves the window fully inside the work area (the screen minus the taskbar
/// or Dock) of the monitor it is mostly on. Returns the resulting position.
fn keep_on_screen(window: &WebviewWindow) -> Option<PhysicalPosition<i32>> {
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return None;
    };
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return Some(pos);
    };
    let target = clamp_into(pos, size, *monitor.work_area());
    if target != pos {
        let _ = window.set_position(target);
    }
    Some(target)
}

/// Position that puts a window of `size` inside `area`, as close to `pos` as possible.
fn clamp_into(
    pos: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    area: PhysicalRect<i32, u32>,
) -> PhysicalPosition<i32> {
    let axis = |p: i32, len: u32, start: i32, avail: u32| {
        let max = start + avail as i32 - len as i32;
        if max < start {
            start
        } else {
            p.clamp(start, max)
        }
    };
    PhysicalPosition::new(
        axis(pos.x, size.width, area.position.x, area.size.width),
        axis(pos.y, size.height, area.position.y, area.size.height),
    )
}

/// Bottom-right corner of the primary monitor's work area (above the taskbar).
fn default_position(window: &WebviewWindow) -> Option<PhysicalPosition<i32>> {
    let monitor = window.primary_monitor().ok().flatten()?;
    let area = monitor.work_area();
    let size = window.outer_size().ok()?;
    let margin = (24.0 * monitor.scale_factor()) as i32;
    Some(PhysicalPosition::new(
        area.position.x + area.size.width as i32 - size.width as i32 - margin,
        area.position.y + area.size.height as i32 - size.height as i32 - margin,
    ))
}

/// Whether the window's centre would be on some monitor at `pos`.
fn on_screen(window: &WebviewWindow, pos: PhysicalPosition<i32>) -> bool {
    let Ok(size) = window.outer_size() else {
        return false;
    };
    let (cx, cy) = (
        pos.x + size.width as i32 / 2,
        pos.y + size.height as i32 / 2,
    );
    window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .any(|m| {
            let (p, s) = (m.position(), m.size());
            cx >= p.x && cy >= p.y && cx < p.x + s.width as i32 && cy < p.y + s.height as i32
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> PhysicalRect<i32, u32> {
        // A 1920×1080 screen with a 48 px taskbar at the bottom.
        PhysicalRect {
            position: PhysicalPosition::new(0, 0),
            size: PhysicalSize::new(1920, 1032),
        }
    }

    #[test]
    fn keeps_the_window_inside_the_work_area() {
        let size = PhysicalSize::new(200, 250);
        let at = |x, y| clamp_into(PhysicalPosition::new(x, y), size, area());
        assert_eq!(
            at(100, 100),
            PhysicalPosition::new(100, 100),
            "already inside"
        );
        assert_eq!(
            at(1850, 900),
            PhysicalPosition::new(1720, 782),
            "past right and taskbar"
        );
        assert_eq!(
            at(-50, -20),
            PhysicalPosition::new(0, 0),
            "past left and top"
        );
    }

    #[test]
    fn works_on_a_monitor_left_of_the_primary() {
        let left = PhysicalRect {
            position: PhysicalPosition::new(-1920, 0),
            size: PhysicalSize::new(1920, 1032),
        };
        let p = clamp_into(
            PhysicalPosition::new(-100, 500),
            PhysicalSize::new(200, 250),
            left,
        );
        assert_eq!(p, PhysicalPosition::new(-200, 500));
    }
}
