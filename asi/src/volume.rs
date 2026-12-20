//! Station volume: 0..100% for the car and for portable (on foot) playback,
//! kept separately and saved between sessions in `vi_ultimate_radio_level.txt`
//! and `vi_ultimate_radio_portable_level.txt` next to the DLL. Fresh installs
//! start at 100% for both contexts.
//!
//! The audio block we feed into the game is multiplied by the portable level when
//! on foot (or the car level while our station is heard from the remembered car
//! radio), while every radio emitter in the player's own car — native stations too —
//! gets the car level in cargain.rs (the game's own per-emitter stream gain is
//! scaled, not its global radio setting). Both are on top of `volume_db` and the
//! game's own radio volume. Input (pad.rs): Ctrl+Up/Down changes the current
//! context by 5% (hold to repeat); LT/RT change it by 10% while the radio wheel
//! is held open. The F8 menu's Settings sliders call `set_level` directly.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Once;

static CAR: AtomicU8 = AtomicU8::new(100);
static PORTABLE: AtomicU8 = AtomicU8::new(100);
static IN_CAR: AtomicBool = AtomicBool::new(false);
static INIT: Once = Once::new();

fn parse_level(text: &str) -> Option<u8> {
    text.trim().parse::<i32>().ok().map(|v| v.clamp(0, 100) as u8)
}

/// Saved level from `new`, or 100% when the file is missing or invalid.
fn load_one(new: &str) -> u8 {
    let dir = crate::our_dir();
    std::fs::read_to_string(dir.join(new)).ok().and_then(|text| parse_level(&text)).unwrap_or(100)
}

fn file_name(car: bool) -> &'static str {
    if car { "vi_ultimate_radio_level.txt" } else { "vi_ultimate_radio_portable_level.txt" }
}

fn save_level(car: bool, level: u8) -> bool {
    std::fs::write(crate::our_dir().join(file_name(car)), format!("{level}\n")).is_ok()
}

/// Load saved levels. Call once at start-up (after `source::init`).
pub fn init() {
    INIT.call_once(|| {
        let car = load_one("vi_ultimate_radio_level.txt");
        let portable = load_one("vi_ultimate_radio_portable_level.txt");
        CAR.store(car, Ordering::SeqCst);
        PORTABLE.store(portable, Ordering::SeqCst);
        // keep the files present so the current levels are easy to see and edit
        let _ = save_level(true, car);
        let _ = save_level(false, portable);
        crate::log(&format!("volume: station volume loaded: car {car}%, on foot {portable}%"));
    });
}

/// True while the player is in a vehicle (driver or passenger).
pub fn in_car() -> bool { IN_CAR.load(Ordering::SeqCst) }

/// Follow the game's car / on-foot context (called from the link tick).
pub fn set_in_car(car: bool) {
    if IN_CAR.swap(car, Ordering::SeqCst) != car {
        crate::log(&format!("volume: context = {} (station volume {}%)", if car { "car" } else { "on foot" }, current()));
    }
}

pub fn level(car: bool) -> u8 {
    if car { CAR.load(Ordering::SeqCst) } else { PORTABLE.load(Ordering::SeqCst) }
}

/// Level of the current context (car or on foot).
pub fn current() -> u8 { level(in_car()) }

/// Linear car-context level (0..1) regardless of the current context: used for the per-car radio emitter gain
/// of every station (cargain.rs) while the player is in or left in the vehicle.
pub fn car_gain() -> f32 { CAR.load(Ordering::Relaxed) as f32 / 100.0 }

/// Linear portable (on foot) level (0..1).
pub fn portable_gain() -> f32 { PORTABLE.load(Ordering::Relaxed) as f32 / 100.0 }

/// Set one context's level (0..100), save it. True if changed.
pub fn set_level(car: bool, level: u8) -> bool {
    let v = level.min(100);
    let prev = if car { CAR.swap(v, Ordering::SeqCst) } else { PORTABLE.swap(v, Ordering::SeqCst) };
    if prev == v { return false; }
    crate::vise_bridge::emit_volume_event_for(car);
    if !save_level(car, v) {
        crate::log(&format!("volume: could not save {} ({}%)", file_name(car), v));
    }
    true
}

/// Live update during a held volume key: changes the current context's level without logging or writing
/// the file (the file is saved when the hold ends). Returns true if the level changed.
pub fn set_live(level: u8) -> bool {
    let car = in_car();
    let v = level.min(100);
    let prev = if car { CAR.swap(v, Ordering::SeqCst) } else { PORTABLE.swap(v, Ordering::SeqCst) };
    if prev == v { return false; }
    crate::vise_bridge::emit_volume_event_for(car);
    true
}

/// Save the current context's level to its file.
pub fn save_current() -> bool {
    let car = in_car();
    let v = level(car);
    let ok = save_level(car, v);
    if !ok { crate::log(&format!("volume: could not save {} ({}%)", file_name(car), v)); }
    ok
}

/// One volume tap step in the current context (clamped 0..100). Logs the change.
pub fn change(up: bool, step: u8, who: &str) -> bool {
    let car = in_car();
    let old = level(car);
    let new = if up { old.saturating_add(step).min(100) } else { old.saturating_sub(step) };
    if new == old { return false; }
    if !set_level(car, new) { return false; }
    crate::log(&format!("volume: {who} station volume {old}% -> {new}% ({})", if car { "car" } else { "on foot" }));
    true
}

/// Finish a held volume change: save the level and log the final value. Returns the final level.
pub fn finish_hold(who: &str, start: u8) -> u8 {
    let end = current();
    let _ = save_current();
    if end != start {
        crate::log(&format!("volume: {who} hold station volume {start}% -> {end}% ({})",
            if in_car() { "car" } else { "on foot" }));
    }
    end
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
