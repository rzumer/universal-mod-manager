//! The main window's place between runs: its size and position as last shown (not maximized),
//! and whether it was maximized, kept in `window.json` in UMM's data folder.
//!
//! The window starts hidden (`tauri.conf.json`), takes its place, then shows, so it never
//! jumps. A place no screen shows any more (a monitor unplugged) is not taken: the window
//! opens where the system puts it.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};

/// Where it is kept, in UMM's data folder.
const FILE: &str = "window.json";

/// The window's place, in physical pixels: its outer top-left corner and its inner size, as
/// last shown neither maximized nor minimized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

/// The main window's place as it changes, written when UMM exits.
#[derive(Default)]
pub struct Tracked(pub Mutex<Option<Place>>);

fn file(data: &Path) -> PathBuf {
    data.join(FILE)
}

/// The place kept, if there is one that reads.
pub fn load(data: &Path) -> Option<Place> {
    let text = std::fs::read(file(data)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Keeps the place; a failure only means the next start opens where the system puts it.
pub fn save(data: &Path, place: &Place) {
    // Written beside it, then moved over it, so a file cut short is never read.
    let Ok(bytes) = serde_json::to_vec_pretty(place) else {
        return;
    };
    let tmp = data.join(format!("{FILE}.tmp"));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, file(data)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Whether a screen (`(x, y, width, height)` each) shows enough of the window at `place` to
/// take hold of it: of the strip of its title bar 240 pixels wide from its top-left corner, at
/// least 60 across, with the bar's 32 pixels of height on the screen.
pub fn on_screen(place: &Place, screens: &[(i32, i32, u32, u32)]) -> bool {
    let (strip, enough, bar) = (240i64, 60i64, 32i64);
    let (x, y) = (i64::from(place.x), i64::from(place.y));
    screens.iter().any(|&(sx, sy, sw, sh)| {
        let (sx, sy) = (i64::from(sx), i64::from(sy));
        let (right, bottom) = (sx + i64::from(sw), sy + i64::from(sh));
        let across = (x + strip).min(right) - x.max(sx);
        // A few pixels above the top: Windows' invisible border, on a window snapped there.
        across >= enough && y >= sy - 16 && y + bar <= bottom
    })
}

/// Gives the window its kept place, when a screen still shows it, then shows the window.
pub fn restore<R: Runtime>(window: &WebviewWindow<R>, data: &Path) {
    if let Some(place) = load(data).filter(|p| p.width > 0 && p.height > 0) {
        let screens: Vec<(i32, i32, u32, u32)> = window
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|m| {
                let (p, s) = (m.position(), m.size());
                (p.x, p.y, s.width, s.height)
            })
            .collect();
        if on_screen(&place, &screens) {
            let _ = window.set_size(PhysicalSize::new(place.width, place.height));
            let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
            if place.maximized {
                let _ = window.maximize();
            }
            if let Some(t) = window.try_state::<Tracked>() {
                if let Ok(mut p) = t.0.lock() {
                    *p = Some(place);
                }
            }
        }
    }
    let _ = window.show();
    let _ = window.set_focus();
}

/// Notes the window's place after it moved or was resized: its size and position while it is
/// neither maximized nor minimized (so a maximized window comes back to them when restored),
/// and whether it is maximized.
pub fn track<R: Runtime>(window: &tauri::Window<R>) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let Some(t) = window.try_state::<Tracked>() else {
        return;
    };
    let Ok(mut kept) = t.0.lock() else {
        return;
    };
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        if let Some(p) = kept.as_mut() {
            p.maximized = true;
        }
        return;
    }
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    *kept = Some(Place {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        maximized: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32, u32, u32) = (0, 0, 1920, 1080);
    const LEFT: (i32, i32, u32, u32) = (-2560, 0, 2560, 1440);

    fn at(x: i32, y: i32) -> Place {
        Place {
            x,
            y,
            width: 1120,
            height: 740,
            maximized: false,
        }
    }

    #[test]
    fn a_place_is_taken_only_where_a_screen_shows_its_title_bar() {
        assert!(on_screen(&at(100, 100), &[SCREEN]));
        // Partly off the right edge, its title bar still in reach.
        assert!(on_screen(&at(1700, 100), &[SCREEN]));
        // On a screen to the left, and once that screen is gone.
        assert!(on_screen(&at(-1800, 200), &[SCREEN, LEFT]));
        assert!(!on_screen(&at(-1800, 200), &[SCREEN]));
        // Its title bar above the screen's top, or below its bottom.
        assert!(!on_screen(&at(100, -200), &[SCREEN]));
        assert!(!on_screen(&at(100, 1070), &[SCREEN]));
        // Windows' own place for a minimized window.
        assert!(!on_screen(&at(-32000, -32000), &[SCREEN, LEFT]));
        assert!(!on_screen(&at(100, 100), &[]));
    }

    #[test]
    fn a_place_is_kept_and_read_back() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), None);
        let p = Place {
            maximized: true,
            ..at(-1800, 200)
        };
        save(tmp.path(), &p);
        assert_eq!(load(tmp.path()), Some(p));
        // A file that does not read is no place.
        std::fs::write(tmp.path().join(FILE), "{").unwrap();
        assert_eq!(load(tmp.path()), None);
    }
}
