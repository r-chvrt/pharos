//! Remembered geometry of the full window, kept inside the screens that exist now.
//!
//! Positions are physical pixels (the virtual desktop); sizes are logical pixels so that a window
//! keeps the same apparent size across monitors with different DPI.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_SIZE: (f64, f64) = (1280.0, 800.0);
pub const MIN_SIZE: (f64, f64) = (960.0, 600.0);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedGeometry {
    /// Outer position.
    pub x: i32,
    pub y: i32,
    /// Inner size.
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

/// Usable part of a monitor (without the taskbar), in physical pixels.
#[derive(Debug, Clone, Copy)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Outer position, physical pixels.
    pub x: i32,
    pub y: i32,
    /// Inner size, physical pixels.
    pub width: u32,
    pub height: u32,
    /// Minimum inner size in logical pixels; below `MIN_SIZE` only on a screen too small for it.
    pub min_width: f64,
    pub min_height: f64,
    pub maximized: bool,
}

/// Missing or unreadable files simply mean "use the defaults".
pub fn load(path: &Path) -> Option<SavedGeometry> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn save(path: &Path, geometry: &SavedGeometry) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec(geometry)?)
}

/// A maximized window keeps the previous normal bounds, used again when it is restored.
pub fn remember(previous: Option<SavedGeometry>, current: SavedGeometry) -> SavedGeometry {
    match previous {
        Some(previous) if current.maximized => SavedGeometry {
            maximized: true,
            ..previous
        },
        _ => current,
    }
}

fn overlap(saved: &SavedGeometry, area: &WorkArea) -> i64 {
    let side = |start: i32, length: f64, area_start: i32, area_length: u32| {
        let start = i64::from(start);
        let end = start.saturating_add((length * area.scale) as i64);
        let area_start = i64::from(area_start);
        (end.min(area_start + i64::from(area_length)) - start.max(area_start)).max(0)
    };
    side(saved.x, saved.width, area.x, area.width).saturating_mul(side(
        saved.y,
        saved.height,
        area.y,
        area.height,
    ))
}

/// `frame` is what the title bar and borders add around the inner size, in logical pixels.
/// Returns `None` only when no monitor is known.
pub fn place(
    saved: Option<SavedGeometry>,
    areas: &[WorkArea],
    primary: usize,
    frame: (f64, f64),
) -> Option<Placement> {
    // The screen showing most of the saved window; none when it was unplugged or moved.
    let shown = saved.and_then(|saved| {
        areas
            .iter()
            .map(|area| (overlap(&saved, area), area))
            .filter(|(visible, _)| *visible > 0)
            .max_by_key(|(visible, _)| *visible)
            .map(|(_, area)| (saved, area))
    });
    let area = match shown {
        Some((_, area)) => area,
        None => areas.get(primary).or_else(|| areas.first())?,
    };
    let scale = area.scale;
    let px = |logical: f64| (logical * scale).round() as u32;
    let (frame_w, frame_h) = (px(frame.0), px(frame.1));
    let max_w = area.width.saturating_sub(frame_w).max(1);
    let max_h = area.height.saturating_sub(frame_h).max(1);
    let min_w = px(MIN_SIZE.0).min(max_w);
    let min_h = px(MIN_SIZE.1).min(max_h);
    let wanted = saved.map_or(DEFAULT_SIZE, |s| (s.width, s.height));
    let width = px(wanted.0).clamp(min_w, max_w);
    let height = px(wanted.1).clamp(min_h, max_h);

    let axis = |saved: Option<i32>, start: i32, length: u32, outer: u32| {
        let free = length.saturating_sub(outer) as i32;
        match saved {
            Some(position) => position.clamp(start, start + free),
            None => start + free / 2,
        }
    };
    Some(Placement {
        x: axis(shown.map(|(s, _)| s.x), area.x, area.width, width + frame_w),
        y: axis(
            shown.map(|(s, _)| s.y),
            area.y,
            area.height,
            height + frame_h,
        ),
        width,
        height,
        min_width: f64::from(min_w) / scale,
        min_height: f64::from(min_h) / scale,
        maximized: saved.is_some_and(|s| s.maximized),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: (f64, f64) = (16.0, 40.0);

    fn screen(x: i32, width: u32, height: u32, scale: f64) -> WorkArea {
        WorkArea {
            x,
            y: 0,
            width,
            height,
            scale,
        }
    }

    fn saved(x: i32, y: i32, width: f64, height: f64) -> SavedGeometry {
        SavedGeometry {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    fn assert_inside(p: &Placement, area: &WorkArea) {
        let outer_w = p.width + (FRAME.0 * area.scale).round() as u32;
        let outer_h = p.height + (FRAME.1 * area.scale).round() as u32;
        assert!(p.x >= area.x && p.y >= area.y, "{p:?}");
        assert!(p.x + outer_w as i32 <= area.x + area.width as i32, "{p:?}");
        assert!(p.y + outer_h as i32 <= area.y + area.height as i32, "{p:?}");
    }

    #[test]
    fn first_start_is_centered_at_the_default_size() {
        let area = screen(0, 1920, 1040, 1.0);
        let p = place(None, &[area], 0, FRAME).unwrap();
        assert_eq!((p.width, p.height), (1280, 800));
        assert_eq!((p.x, p.y), (312, 100));
        assert_eq!((p.min_width, p.min_height), (960.0, 600.0));
        assert!(!p.maximized);
    }

    #[test]
    fn every_dpi_from_100_to_200_percent_stays_on_screen() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let area = screen(0, 1920, 1032, scale);
            let p = place(None, &[area], 0, FRAME).unwrap();
            assert_inside(&p, &area);
            assert!(p.min_width * scale <= f64::from(p.width) + 0.5, "{p:?}");
            assert!(p.min_height * scale <= f64::from(p.height) + 0.5, "{p:?}");
        }
    }

    #[test]
    fn a_screen_smaller_than_the_minimum_lowers_the_minimum() {
        // 1080p at 200 %: only 960 x 516 logical pixels are usable.
        let p = place(None, &[screen(0, 1920, 1032, 2.0)], 0, FRAME).unwrap();
        assert_eq!((p.width, p.height), (1888, 952));
        assert_eq!((p.min_width, p.min_height), (944.0, 476.0));
    }

    #[test]
    fn size_and_position_survive_a_restart_on_a_second_monitor() {
        let areas = [screen(0, 1920, 1040, 1.0), screen(-2560, 2560, 1400, 1.5)];
        let p = place(Some(saved(-2400, 60, 1100.0, 700.0)), &areas, 0, FRAME).unwrap();
        assert_eq!((p.x, p.y, p.width, p.height), (-2400, 60, 1650, 1050));
    }

    #[test]
    fn an_unplugged_monitor_brings_the_window_back_to_the_primary_one() {
        let area = screen(0, 1920, 1040, 1.0);
        let p = place(Some(saved(4000, 100, 1100.0, 700.0)), &[area], 0, FRAME).unwrap();
        assert_eq!((p.width, p.height), (1100, 700));
        assert_eq!((p.x, p.y), (402, 150));
    }

    #[test]
    fn partly_hidden_oversized_or_absurd_values_are_bounded() {
        let area = screen(0, 1920, 1040, 1.0);
        for geometry in [
            saved(1500, 900, 1100.0, 700.0),
            saved(-300, -200, 5000.0, 4000.0),
            saved(10, 10, -5.0, 0.0),
            saved(i32::MAX, i32::MIN, 1e300, 1e300),
        ] {
            let p = place(Some(geometry), &[area], 0, FRAME).unwrap();
            assert_inside(&p, &area);
            assert!(p.width >= 960 && p.height >= 600, "{p:?}");
        }
        assert!(place(None, &[], 0, FRAME).is_none());
    }

    #[test]
    fn maximizing_keeps_the_normal_bounds() {
        let normal = saved(100, 80, 1100.0, 700.0);
        let full = SavedGeometry {
            maximized: true,
            ..saved(-8, -8, 1920.0, 1001.0)
        };
        let kept = remember(Some(normal), full);
        assert_eq!(
            kept,
            SavedGeometry {
                maximized: true,
                ..normal
            }
        );
        assert!(
            place(Some(kept), &[screen(0, 1920, 1040, 1.0)], 0, FRAME)
                .unwrap()
                .maximized
        );
        assert_eq!(remember(Some(kept), normal), normal);
    }

    #[test]
    fn file_round_trip_and_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("pharos-geometry-{}", std::process::id()));
        let path = dir.join("full-window.json");
        assert_eq!(load(&path), None);
        save(&path, &saved(1, 2, 1000.0, 700.0)).unwrap();
        assert_eq!(load(&path), Some(saved(1, 2, 1000.0, 700.0)));
        std::fs::write(&path, b"{oops").unwrap();
        assert_eq!(load(&path), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
