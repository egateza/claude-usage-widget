//! Where the panel opens: the right corner of the work area on the monitor
//! that has the tray icon. Bottom-right above the taskbar, or top-right below
//! a menu bar (macOS, GNOME) when the icon is at the top. The icon's position
//! comes from tray events; when opened from the menu or a second launch the
//! last known position is used, and without any (e.g. Linux AppIndicator,
//! which reports no clicks) the primary monitor's bottom-right corner.

use std::sync::Mutex;

use tauri::tray::TrayIconEvent;
use tauri::{
    AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, PhysicalRect, PhysicalSize,
    WebviewWindow,
};

/// Panel size in logical pixels.
pub const SIZE: LogicalSize<f64> = LogicalSize::new(360.0, 600.0);
/// Space between the panel and the right edge of the screen, in logical pixels
/// (as far in as Windows 11's own flyouts).
const SIDE_GAP: f64 = 12.0;
/// Space between the panel and the taskbar (or menu bar): none, it sits right on it.
const EDGE_GAP: f64 = 0.0;

/// Last known position of the tray icon.
#[derive(Default)]
pub struct TrayAnchor(Mutex<Option<PhysicalRect<i32, u32>>>);

/// Remembers the icon's position from any tray event that carries it.
pub fn remember(app: &AppHandle, event: &TrayIconEvent) {
    let rect = match event {
        TrayIconEvent::Click { rect, .. }
        | TrayIconEvent::DoubleClick { rect, .. }
        | TrayIconEvent::Enter { rect, .. }
        | TrayIconEvent::Move { rect, .. }
        | TrayIconEvent::Leave { rect, .. } => rect,
        _ => return,
    };
    // Tray rects are reported in physical pixels.
    let rect = PhysicalRect {
        position: rect.position.to_physical::<i32>(1.0),
        size: rect.size.to_physical::<u32>(1.0),
    };
    if rect.size.width > 0 && rect.size.height > 0 {
        *app.state::<TrayAnchor>().0.lock().unwrap() = Some(rect);
    }
}

/// Position for the panel window, or `None` when no monitor is known.
pub fn position(app: &AppHandle, window: &WebviewWindow) -> Option<PhysicalPosition<i32>> {
    let anchor = *app.state::<TrayAnchor>().0.lock().unwrap();
    let monitors = window.available_monitors().ok().unwrap_or_default();
    let monitor = anchor
        .and_then(|rect| monitor_at(&monitors, center(rect)))
        .or_else(|| window.primary_monitor().ok().flatten())
        .or_else(|| monitors.first().cloned())?;
    let work = *monitor.work_area();
    let screen = PhysicalRect {
        position: *monitor.position(),
        size: *monitor.size(),
    };
    // No icon position: pretend it sits in the bottom-right corner.
    let tray = anchor.unwrap_or(PhysicalRect {
        position: PhysicalPosition::new(
            work.position.x + work.size.width as i32 - 1,
            work.position.y + work.size.height as i32 - 1,
        ),
        size: PhysicalSize::new(1, 1),
    });
    let scale = monitor.scale_factor();
    let content = place(
        tray,
        SIZE.to_physical(scale),
        screen,
        work,
        (
            (SIDE_GAP * scale).round() as i32,
            (EDGE_GAP * scale).round() as i32,
        ),
    );
    // `set_position` moves the outer frame, which on Windows includes invisible
    // resize borders around the content; shift by them so the content itself
    // lands in the corner.
    let (dx, dy) = match (window.inner_position(), window.outer_position()) {
        (Ok(inner), Ok(outer)) => (inner.x - outer.x, inner.y - outer.y),
        _ => (0, 0),
    };
    Some(PhysicalPosition::new(content.x - dx, content.y - dy))
}

fn center(r: PhysicalRect<i32, u32>) -> (i32, i32) {
    (
        r.position.x + r.size.width as i32 / 2,
        r.position.y + r.size.height as i32 / 2,
    )
}

fn monitor_at(monitors: &[Monitor], (x, y): (i32, i32)) -> Option<Monitor> {
    monitors
        .iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            x >= p.x && x < p.x + s.width as i32 && y >= p.y && y < p.y + s.height as i32
        })
        .cloned()
}

/// Puts a window of `size` in the right corner of `work`, `gap.0` from its
/// right edge and `gap.1` from its bottom (or top) edge: the top-right corner when `tray` is in the upper half of `screen`
/// (a menu bar), else the bottom-right corner (above the taskbar). The icon
/// itself is not avoided: on Windows it may sit in the hidden-icons flyout
/// above the taskbar, which closes when the panel opens anyway.
fn place(
    tray: PhysicalRect<i32, u32>,
    size: PhysicalSize<u32>,
    screen: PhysicalRect<i32, u32>,
    work: PhysicalRect<i32, u32>,
    (gap_x, gap_y): (i32, i32),
) -> PhysicalPosition<i32> {
    let (_, cy) = center(tray);
    let (w, h) = (size.width as i32, size.height as i32);
    let (wl, wt) = (work.position.x, work.position.y);
    let (wr, wb) = (wl + work.size.width as i32, wt + work.size.height as i32);
    let top = cy < screen.position.y + screen.size.height as i32 / 2;

    let x = (wr - w - gap_x).max(wl);
    let y = if top {
        wt + gap_y
    } else {
        (wb - h - gap_y).max(wt)
    };
    PhysicalPosition::new(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: u32, h: u32) -> PhysicalRect<i32, u32> {
        PhysicalRect {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(w, h),
        }
    }

    const SIZE: PhysicalSize<u32> = PhysicalSize::new(360, 600);

    #[test]
    fn opens_in_the_bottom_right_corner_above_the_taskbar() {
        let screen = rect(0, 0, 1920, 1080);
        let work = rect(0, 0, 1920, 1032);
        let corner = PhysicalPosition::new(1920 - 12 - 360, 1032 - 600);
        // Wherever the icon is on the taskbar.
        assert_eq!(
            place(rect(1800, 1040, 32, 32), SIZE, screen, work, (12, 0)),
            corner
        );
        assert_eq!(
            place(rect(400, 1040, 32, 32), SIZE, screen, work, (12, 0)),
            corner
        );
        // Side taskbars too.
        let left = rect(60, 0, 1860, 1080);
        assert_eq!(
            place(rect(14, 900, 32, 32), SIZE, screen, left, (12, 0)),
            PhysicalPosition::new(1920 - 12 - 360, 1080 - 600)
        );
    }

    #[test]
    fn opens_in_the_top_right_corner_below_a_menu_bar() {
        let screen = rect(0, 0, 1440, 900);
        let work = rect(0, 25, 1440, 875);
        let pos = place(rect(1200, 0, 24, 24), SIZE, screen, work, (12, 0));
        assert_eq!(pos, PhysicalPosition::new(1440 - 12 - 360, 25));
    }

    #[test]
    fn uses_the_monitor_work_area_given() {
        let screen = rect(-1920, 0, 1920, 1080);
        let work = rect(-1920, 0, 1920, 1040);
        let pos = place(rect(-100, 1045, 32, 32), SIZE, screen, work, (12, 0));
        assert_eq!(pos, PhysicalPosition::new(-12 - 360, 1040 - 600));
    }

    #[test]
    fn ignores_an_icon_in_the_hidden_icons_flyout() {
        // The flyout sits above the taskbar, inside the work area.
        let screen = rect(0, 0, 1920, 1080);
        let work = rect(0, 0, 1920, 1032);
        let pos = place(rect(1790, 895, 32, 32), SIZE, screen, work, (12, 0));
        assert_eq!(pos, PhysicalPosition::new(1920 - 12 - 360, 1032 - 600));
    }
}
