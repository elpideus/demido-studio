//! Where the window was and how large (DECISIONS F55). It opens as it was left, on the screen it was on, and never larger than
//! that screen: a laptop taken off its large screen, or another one taken away, would leave a part of it, or all, out of reach.
//! The first time it is a good size in the middle, and fills a small screen. Kept in the folder its web view has anyway.
//!
//! Its place is in the screens' own pixels, its size in those of 100 %, as the system's calls take them. Full screen is not
//! kept: it is asked for by what is shown (a film, a picture), which is not shown again.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{LogicalSize, Manager, PhysicalPosition, WebviewWindow};

/// The size it has where there is room, and where nothing is kept.
pub const SIZE: (f64, f64) = (1280.0, 840.0);
/// The smallest it can be made.
pub const LEAST: (f64, f64) = (720.0, 480.0);
/// What the system draws around it, at most: a title bar above, and nothing much at the sides.
const TITLE: f64 = 40.0;
/// Windows counts an edge nobody sees as part of a window: at a screen's side it begins a little outside.
const UNSEEN: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub at: Option<(i32, i32)>,
    pub size: (f64, f64),
    pub fills: bool,
}

/// What a window may take of a screen: without the system's own bars.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub at: (i32, i32),
    pub size: (u32, u32),
    pub scale: f64,
}

impl Screen {
    /// How many of its pixels a window covers.
    fn shares(&self, at: (i32, i32), size: (f64, f64)) -> f64 {
        let side = |from: i32, long: f64, start: i32, room: u32| (f64::from(from) + long * self.scale).min(f64::from(start) + f64::from(room)) - f64::from(from.max(start));
        side(at.0, size.0, self.at.0, self.size.0).max(0.0) * side(at.1, size.1, self.at.1, self.size.1).max(0.0)
    }
}

/// Where it opens. `screens` begins with the main one.
pub fn fit(kept: Option<Place>, screens: &[Screen]) -> Place {
    let Some(main) = screens.first() else { return kept.unwrap_or(Place { at: None, size: SIZE, fills: false }) };
    let room = |s: &Screen| (f64::from(s.size.0) / s.scale, f64::from(s.size.1) / s.scale - TITLE);
    // Reckoned here: the system's own way takes a window that is not shown yet for one of no size.
    let middle = |s: &Screen, size: (f64, f64)| {
        let half = |start: i32, room: u32, long: f64| (f64::from(start) + ((f64::from(room) - long * s.scale) / 2.0).max(0.0)).round() as i32;
        Some((half(s.at.0, s.size.0, size.0), half(s.at.1, s.size.1, size.1 + TITLE)))
    };
    let within = |size: (f64, f64), room: (f64, f64)| (size.0.min(room.0).max(LEAST.0), size.1.min(room.1).max(LEAST.1));
    let Some(kept) = kept else {
        let room = room(main);
        // Where its usual size leaves next to nothing beside it, it fills the screen, and is a little smaller when it is let go.
        let fills = room.0 < SIZE.0 + 160.0 || room.1 < SIZE.1;
        let size = within(SIZE, if fills { (room.0 * 0.9, room.1 * 0.9) } else { room });
        return Place { at: middle(main, size), size, fills };
    };
    let on = kept.at.and_then(|at| screens.iter().map(|s| (s, s.shares(at, kept.size))).filter(|(_, share)| *share > 0.0).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(s, _)| (s, at)));
    let Some((screen, at)) = on else {
        let size = within(kept.size, room(main));
        return Place { at: middle(main, size), size, fills: kept.fills };
    };
    let size = within(kept.size, room(screen));
    let hold = |at: i32, start: i32, room: u32, long: f64, before: f64, after: f64| {
        let first = f64::from(start) - before * screen.scale;
        let last = f64::from(start) + f64::from(room) - (long - after) * screen.scale;
        f64::from(at).min(last).max(first).round() as i32
    };
    let at = (hold(at.0, screen.at.0, screen.size.0, size.0, UNSEEN, UNSEEN), hold(at.1, screen.at.1, screen.size.1, size.1 + TITLE, 0.0, UNSEEN));
    Place { at: Some(at), size, fills: kept.fills }
}

fn written(place: &Place) -> Value {
    json!({ "at": place.at.map(|(x, y)| [x, y]), "size": [place.size.0, place.size.1], "fills": place.fills })
}

/// What was kept. Nothing, or what no window can be: as the first time.
fn read(text: &str) -> Option<Place> {
    let kept: Value = serde_json::from_str(text).ok()?;
    let size = (kept["size"][0].as_f64()?, kept["size"][1].as_f64()?);
    let whole = |v: &Value| v.as_i64().and_then(|n| i32::try_from(n).ok());
    let at = whole(&kept["at"][0]).zip(whole(&kept["at"][1]));
    (size.0 >= 1.0 && size.1 >= 1.0).then_some(Place { at, size, fills: kept["fills"].as_bool().unwrap_or(false) })
}

/// Keeps the window's place while it is moved and resized.
pub struct Keeper {
    file: Option<PathBuf>,
    place: Mutex<Place>,
    /// It is to fill the screen, once it is shown: on Windows, making a hidden window fill it shows it.
    to_fill: AtomicBool,
    looks: AtomicBool,
}

impl Keeper {
    /// Gives a window that is not shown yet its place.
    pub fn settle(window: &WebviewWindow) -> Arc<Self> {
        let file = window.app_handle().path().app_local_data_dir().ok().map(|d| d.join("window.json"));
        let main = window.primary_monitor().ok().flatten();
        let others = window.available_monitors().unwrap_or_default().into_iter().filter(|m| main.as_ref().is_none_or(|p| p.position() != m.position()));
        let screens: Vec<Screen> = main
            .iter()
            .cloned()
            .chain(others)
            .map(|m| {
                let area = m.work_area();
                Screen { at: (area.position.x, area.position.y), size: (area.size.width, area.size.height), scale: m.scale_factor() }
            })
            .collect();
        let place = fit(file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| read(&t)), &screens);
        // Its place first: on another screen a pixel may be of another size.
        if let Some((x, y)) = place.at {
            let _ = window.set_position(PhysicalPosition::new(x, y));
        }
        let _ = window.set_size(LogicalSize::new(place.size.0, place.size.1));
        Arc::new(Self { file, place: Mutex::new(place), to_fill: AtomicBool::new(place.fills), looks: AtomicBool::new(false) })
    }

    /// Just before it is shown.
    pub fn before_it_shows(&self, window: &WebviewWindow) {
        if self.to_fill.swap(false, Ordering::Relaxed) {
            let _ = window.maximize();
        }
    }

    /// It was moved or resized. Looked at once it has come to rest, or every so often while it goes on.
    pub fn moved(self: &Arc<Self>, window: WebviewWindow) {
        if self.looks.swap(true, Ordering::Relaxed) {
            return;
        }
        let keeper = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            keeper.looks.store(false, Ordering::Relaxed);
            keeper.keep(&window);
        });
    }

    fn keep(&self, window: &WebviewWindow) {
        // Hidden or put down, a system gives it a place where no window is.
        if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
            return;
        }
        let mut place = self.place.lock().unwrap_or_else(|e| e.into_inner());
        let mut now = Place { fills: window.is_maximized().unwrap_or(false), ..*place };
        if !now.fills
            && let (Ok(at), Ok(size), Ok(scale)) = (window.outer_position(), window.inner_size(), window.scale_factor())
        {
            let size = size.to_logical::<f64>(scale);
            now = Place { at: Some((at.x, at.y)), size: (size.width.round(), size.height.round()), fills: false };
        }
        if now == *place {
            return;
        }
        *place = now;
        if let Some(file) = &self.file {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(file, written(&now).to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: Screen = Screen { at: (0, 0), size: (2560, 1400), scale: 1.0 };
    /// A small laptop: 1366 by 768, less the system's bar.
    const SMALL: Screen = Screen { at: (0, 0), size: (1366, 728), scale: 1.0 };

    fn kept(at: (i32, i32), size: (f64, f64)) -> Option<Place> {
        Some(Place { at: Some(at), size, fills: false })
    }

    #[test]
    fn the_first_time_it_has_a_good_size_and_fills_a_small_screen() {
        assert_eq!(fit(None, &[LARGE]), Place { at: Some((640, 260)), size: SIZE, fills: false });
        let small = fit(None, &[SMALL]);
        assert!(small.fills && small.size.0 < 1366.0 && small.size.1 + TITLE < 728.0, "{small:?}");
        // The same laptop's panel with twice the pixels.
        assert!(fit(None, &[Screen { size: (2732, 1456), scale: 2.0, ..SMALL }]).fills);
        assert_eq!(fit(None, &[]).size, SIZE);
    }

    #[test]
    fn it_comes_back_where_it_was() {
        let was = kept((300, 200), (1000.0, 700.0));
        assert_eq!(fit(was, &[LARGE]), was.unwrap());
        // On a second screen, to the left of the main one and of another scale.
        let left = Screen { at: (-3840, 0), size: (3840, 2100), scale: 2.0 };
        let there = kept((-3000, 100), (1200.0, 800.0));
        assert_eq!(fit(there, &[LARGE, left]), there.unwrap());
        // Windows' own unseen edge, at the screen's side.
        let side = kept((-8, 0), (1280.0, 1360.0));
        assert_eq!(fit(side, &[LARGE]), side.unwrap());
        assert!(fit(Some(Place { fills: true, ..was.unwrap() }), &[LARGE]).fills);
    }

    #[test]
    fn no_part_of_it_is_out_of_reach() {
        // Its screen is gone: in the middle of the one that is left, no larger than it.
        let gone = fit(kept((3000, 300), (1900.0, 1200.0)), &[SMALL]);
        assert_eq!((gone.at, gone.size), (Some((0, 0)), (1366.0, 688.0)));
        assert_eq!(fit(kept((5000, 300), (1000.0, 700.0)), &[Screen { at: (100, 50), scale: 2.0, size: (3840, 2080) }]).at, Some((1020, 350)));
        // As large as another screen was: the title bar and the last line are on this one.
        let large = fit(kept((100, 60), (1900.0, 1200.0)), &[SMALL]);
        assert_eq!(large.size, (1366.0, 688.0));
        let (x, y) = large.at.unwrap();
        assert!((-10..=10).contains(&x) && (0..=10).contains(&y), "{large:?}");
        // Half past an edge, or above the top.
        assert_eq!(fit(kept((2000, 1200), (1000.0, 700.0)), &[LARGE]).at, Some((1570, 670)));
        assert_eq!(fit(kept((200, -300), (1000.0, 700.0)), &[LARGE]).at, Some((200, 0)));
    }

    #[test]
    fn what_is_kept_is_read_again_and_nonsense_is_not() {
        for place in [kept((-12, 40), (1000.0, 700.5)).unwrap(), Place { at: None, size: SIZE, fills: true }] {
            assert_eq!(read(&written(&place).to_string()), Some(place));
        }
        for text in ["", "{", "{}", r#"{"size":[0,700]}"#, r#"{"size":["a",1]}"#, r#"{"at":[1,2]}"#] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(read(r#"{"at":[99999999999,1],"size":[900,600]}"#).unwrap().at, None);
    }
}
