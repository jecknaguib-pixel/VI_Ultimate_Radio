//! Station volume: 0..100% for the car and for portable (on foot) playback,
//! kept separately and saved between sessions in `vi_ultimate_radio_level.txt` and
//! `vi_ultimate_radio_portable_level.txt` next to the DLL. Older
//! `vi_radio_level*.txt` and `yandex_radio_level*.txt` files are read when the
//! new ones are not there yet, so levels from previous builds carry over.
//!
//! The audio block we feed into the game is multiplied by the current
//! context's level (`inject.rs`, `station_gain`), on top of `volume_db` and
//! the game's own radio volume. Input (pad.rs): Ctrl+Up/Down changes the current
//! context by 5% (hold to repeat); LT/RT change it by 10% while the radio wheel
//! is held open. The F8 menu's Settings sliders call `set_level` directly.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Once;

static CAR: AtomicU8 = AtomicU8::new(100);
static PORTABLE: AtomicU8 = AtomicU8::new(100);
static IN_CAR: AtomicBool = AtomicBool::new(false);
/// Linear amplitude gain for the current context (f32 bits), 1.0 = 100%.
static GAIN: AtomicU32 = AtomicU32::new(0x3f80_0000);
static INIT: Once = Once::new();

fn parse_level(text: &str) -> Option<u8> {
    text.trim().parse::<i32>().ok().map(|v| v.clamp(0, 100) as u8)
}

/// (level, came from an older level file)
fn load_one(new: &str, legacy: &[&str]) -> (u8, bool) {
    let dir = crate::our_dir();
    if let Ok(text) = std::fs::read_to_string(dir.join(new)) {
        if let Some(v) = parse_level(&text) { return (v, false); }
    }
    for name in legacy {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            if let Some(v) = parse_level(&text) { return (v, true); }
        }
    }
    (100, false)
}

fn file_name(car: bool) -> &'static str {
    if car { "vi_ultimate_radio_level.txt" } else { "vi_ultimate_radio_portable_level.txt" }
}

fn save_level(car: bool, level: u8) -> bool {
    std::fs::write(crate::our_dir().join(file_name(car)), format!("{level}\n")).is_ok()
}

fn update_gain() {
    let lvl = current() as f32 / 100.0;
    GAIN.store(lvl.to_bits(), Ordering::SeqCst);
}

/// Load saved levels. Call once at start-up (after `source::init`).
pub fn init() {
    INIT.call_once(|| {
        let (car, car_legacy) = load_one("vi_ultimate_radio_level.txt",
            &["vi_radio_level.txt", "yandex_radio_level.txt"]);
        let (portable, portable_legacy) = load_one("vi_ultimate_radio_portable_level.txt",
            &["vi_radio_portable_level.txt", "yandex_radio_portable_level.txt"]);
        CAR.store(car, Ordering::SeqCst);
        PORTABLE.store(portable, Ordering::SeqCst);
        update_gain();
        // keep the new files present (and migrate older levels on first run)
        let _ = save_level(true, car);
        let _ = save_level(false, portable);
        crate::log(&format!(
            "volume: station volume loaded: car {car}%, on foot {portable}%{}",
            if car_legacy || portable_legacy { " (migrated from previous level files)" } else { "" }));
    });
}

/// True while the player is in a vehicle (driver or passenger).
pub fn in_car() -> bool { IN_CAR.load(Ordering::SeqCst) }

/// Follow the game's car / on-foot context (called from the link tick).
pub fn set_in_car(car: bool) {
    if IN_CAR.swap(car, Ordering::SeqCst) != car {
        update_gain();
        crate::log(&format!("volume: context = {} (station volume {}%)", if car { "car" } else { "on foot" }, current()));
    }
}

pub fn level(car: bool) -> u8 {
    if car { CAR.load(Ordering::SeqCst) } else { PORTABLE.load(Ordering::SeqCst) }
}

/// Level of the current context (car or on foot).
pub fn current() -> u8 { level(in_car()) }

/// Linear amplitude gain applied to our audio block; 1.0 at 100%.
pub fn station_gain() -> f32 { f32::from_bits(GAIN.load(Ordering::Relaxed)) }

/// Set one context's level (0..100), save it and update the gain. True if changed.
pub fn set_level(car: bool, level: u8) -> bool {
    let v = level.min(100);
    let prev = if car { CAR.swap(v, Ordering::SeqCst) } else { PORTABLE.swap(v, Ordering::SeqCst) };
    update_gain();
    if prev != v && !save_level(car, v) {
        crate::log(&format!("volume: could not save {} ({}%)", file_name(car), v));
    }
    prev != v
}

/// One volume step in the current context (clamped 0..100). Logs the change.
pub fn change(up: bool, step: u8, who: &str) -> bool {
    let car = in_car();
    let old = level(car);
    let new = if up { old.saturating_add(step).min(100) } else { old.saturating_sub(step) };
    if new == old { return false; }
    set_level(car, new);
    crate::log(&format!("volume: {who} station volume {old}% -> {new}% ({})", if car { "car" } else { "on foot" }));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_levels_clamped() {
        assert_eq!(parse_level("40\n"), Some(40));
        assert_eq!(parse_level(" 0 "), Some(0));
        assert_eq!(parse_level("150"), Some(100));
        assert_eq!(parse_level("-5"), Some(0));
        assert_eq!(parse_level("abc"), None);
        assert_eq!(parse_level(""), None);
    }
}
