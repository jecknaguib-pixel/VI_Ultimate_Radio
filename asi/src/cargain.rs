//! Per-car radio volume for every station.
//!
//! The game keeps one radio emitter per receiver (a car radio is component `0x6e24e5b7` + 0x70). Every frame
//! its state update (0x392ca0) asks the emitter for the current linear gains of its selected streams:
//! `0x42b6f0(emitter, &out1, &out2)` computes the crossfade/duck pair (type-2 vtable +0xb8 = 0x8f6f50,
//! which for the player's vehicle returns 1 - R+0xfcc / R+0xfcc) and multiplies both by the emitter's own
//! linear gain `[emitter+0x3b8]` (plus its dB trim `[emitter+0x3a0]` on the first stream); 0x52682c0 then
//! hands the two values to 0x42b9d0 / 0x42b830, which apply them to the emitter's sounds.
//!
//! Hooking the return of `0x42b6f0` lets us scale those two linear gains for the radio emitter owned by the
//! player's vehicle only (`[emitter+0x3e8] == [R+0xf90]`, the game's own test at 0x5384240 / 0x8f6ff0).
//! That covers every native station in the player's car, keeps the game's own ducking/crossfade (R+0xfcc),
//! never touches the global radio volume setting and leaves NPC cars / world radios alone (their owners
//! differ).
//!
//! The car radio we leave running: when the player gets out, R+0xf90 becomes 0, so the emitter of the last
//! vehicle the player was in is remembered (vehicle + emitter pointer, reset when the radio object changes
//! or the player enters another vehicle). Its radio keeps the car level at any distance / on coming back.
//!
//! Our own station is not scaled here: its captured block in inject.rs::build() carries the car level,
//! and while the remembered car radio plays our station we keep using the car level for that block
//! (`car_clone_active`, refreshed every frame the remembered emitter plays our clone) instead of the
//! portable level. On foot without our station in the car the block uses the portable level as before.

use crate::game::*;
use crate::{hook, log};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub const FN_EMITTER_GAIN: usize = 0x42b6f0;
/// First 5 bytes: push r14; push rsi; push rdi; push rbx (whole position-independent instructions).
const PRO_EMITTER_GAIN: [u8; 5] = [0x41, 0x56, 0x56, 0x57, 0x53];
/// A linear gain of zero is replaced by this (-80 dB): the game's "no stream" checks compare the gain pair
/// with small constants, so keep it strictly positive while still inaudible.
const SILENT: f32 = 0.0001;
/// How long the remembered car radio keeps our captured block on the car level without fresh frames.
const CLONE_ACTIVE_MS: u64 = 500;

static INSTALLED: AtomicBool = AtomicBool::new(false);
static IMAGE: AtomicUsize = AtomicUsize::new(0);
static ORIG: AtomicUsize = AtomicUsize::new(0);
static PATCHES: Mutex<Vec<(usize, Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
static CALLS: AtomicU64 = AtomicU64::new(0);
static CAR_HITS: AtomicU64 = AtomicU64::new(0);
static SCALED: AtomicU64 = AtomicU64::new(0);
static LAST_EMITTER: AtomicUsize = AtomicUsize::new(0);
static LAST_STATION: AtomicUsize = AtomicUsize::new(0);
static LAST_GAIN: AtomicU32 = AtomicU32::new(0x3f80_0000);
static WAS_SCALED: AtomicBool = AtomicBool::new(false);
/// Remembered player car (driver or passenger) so its radio keeps the car level after we get out.
static REM_RADIO: AtomicUsize = AtomicUsize::new(0);
static REM_VEH: AtomicUsize = AtomicUsize::new(0);
static REM_EMITTER: AtomicUsize = AtomicUsize::new(0);
/// Millisecond timestamp (since install) of the last frame the remembered car emitter played our station.
static CLONE_SEEN_MS: AtomicU64 = AtomicU64::new(0);
static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ms() -> u64 { CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64 }

/// Linear factor to apply to a native station's stream pair at the player's car emitter.
pub fn native_factor(car_pct: u8) -> f32 {
    if car_pct == 0 { SILENT } else { (car_pct.min(100) as f32 / 100.0).clamp(0.0, 1.0) }
}

/// Multiply a pair of linear stream gains; zero level becomes SILENT (-80 dB) instead of an exact zero.
#[inline]
fn scale_pair(out1: &mut f32, out2: &mut f32, factor: f32) {
    if factor >= 1.0 { return; }
    let g = if factor <= 0.0 { SILENT } else { factor.clamp(0.0, 1.0) };
    *out1 *= g;
    *out2 *= g;
}

/// True while the remembered car radio is still heard playing our station: inject.rs then keeps the
/// captured block on the car level after the player got out.
pub fn car_clone_active() -> bool {
    let seen = CLONE_SEEN_MS.load(Ordering::Relaxed);
    seen != 0 && now_ms().saturating_sub(seen) < CLONE_ACTIVE_MS
}

/// The remembered player car (CVehicle*) while in it or after leaving it; 0 before the first radio frame.
pub fn remembered_vehicle() -> usize {
    REM_VEH.load(Ordering::Relaxed)
}

/// Link thread: follow the radio object and the player's current vehicle so the remembered car does not
/// outlive a session reload or leak into another vehicle.
pub fn note_vehicle(r: usize) {
    if r == 0 { return; }
    let prev = REM_RADIO.swap(r, Ordering::Relaxed);
    if prev != r {
        REM_VEH.store(0, Ordering::Relaxed);
        REM_EMITTER.store(0, Ordering::Relaxed);
        CLONE_SEEN_MS.store(0, Ordering::Relaxed);
    }
    let veh = unsafe { rq(r + O_PLAYER_VEH) };
    if veh != 0 {
        let old = REM_VEH.swap(veh, Ordering::Relaxed);
        if old != veh { REM_EMITTER.store(0, Ordering::Relaxed); }
    }
}

/// Is this emitter the radio of the player's car (while in it) or of the car the player last left running?
/// Updates the remembered vehicle/emitter while the player is inside; after getting out it matches that
/// vehicle/emitter pair so the car radio keeps its car-level volume at any distance and on coming back.
unsafe fn is_remembered_car_emitter(image: usize, emitter: usize) -> bool {
    if image == 0 || emitter == 0 { return false; }
    let r = radio_object(image);
    if r == 0 { return false; }
    let prev_r = REM_RADIO.swap(r, Ordering::Relaxed);
    if prev_r != r {
        REM_VEH.store(0, Ordering::Relaxed);
        REM_EMITTER.store(0, Ordering::Relaxed);
        CLONE_SEEN_MS.store(0, Ordering::Relaxed);
    }
    let owner = rq(emitter + EM_OWNER);
    if owner == 0 { return false; }
    let veh = rq(r + O_PLAYER_VEH);
    if veh != 0 {
        if owner != veh { return false; }
        let rv = REM_VEH.load(Ordering::Relaxed);
        if rv != veh {
            REM_VEH.store(veh, Ordering::Relaxed);
            REM_EMITTER.store(emitter, Ordering::Relaxed);
        } else if REM_EMITTER.load(Ordering::Relaxed) != emitter {
            REM_EMITTER.store(emitter, Ordering::Relaxed);
        }
        return true;
    }
    let rv = REM_VEH.load(Ordering::Relaxed);
    let re = REM_EMITTER.load(Ordering::Relaxed);
    rv != 0 && owner == rv && (re == 0 || emitter == re)
}

pub fn installed() -> bool { INSTALLED.load(Ordering::Relaxed) }

pub fn stats() -> String {
    format!("calls {} car_hits {} scaled {} last emitter {:#x} station {:#x} gain {:.2} clone_active {}",
        CALLS.load(Ordering::Relaxed), CAR_HITS.load(Ordering::Relaxed), SCALED.load(Ordering::Relaxed),
        LAST_EMITTER.load(Ordering::Relaxed), LAST_STATION.load(Ordering::Relaxed),
        f32::from_bits(LAST_GAIN.load(Ordering::Relaxed)), car_clone_active())
}

unsafe extern "system" fn emitter_gain_hook(emitter: usize, out1: *mut f32, out2: *mut f32) {
    let orig_addr = ORIG.load(Ordering::Acquire);
    if orig_addr == 0 { return; }
    let orig: unsafe extern "system" fn(usize, *mut f32, *mut f32) = std::mem::transmute(orig_addr);
    orig(emitter, out1, out2);
    CALLS.fetch_add(1, Ordering::Relaxed);
    if emitter == 0 || out1.is_null() || out2.is_null() { return; }
    let image = IMAGE.load(Ordering::Relaxed);
    if image == 0 || !is_remembered_car_emitter(image, emitter) { return; }
    let station = rq(emitter + EM_STATION);
    if station == 0 { return; }
    let clone = crate::setup::CLONE.load(Ordering::Relaxed);
    if clone != 0 && station == clone {
        // Our own station: its captured block in inject.rs::build() already carries the car level.
        // Mark it so the block stays on the car level while the car radio keeps playing after we get out.
        CLONE_SEEN_MS.store(now_ms().max(1), Ordering::Relaxed);
        CAR_HITS.fetch_add(1, Ordering::Relaxed);
        let prev_e = LAST_EMITTER.swap(emitter, Ordering::Relaxed);
        let prev_s = LAST_STATION.swap(station, Ordering::Relaxed);
        if prev_e != emitter || prev_s != station {
            log(&format!("cargain: our station on remembered/player car emitter {emitter:#x} station {station:#x}"));
        }
        return;
    }
    // Native station: the remembered car is not playing our clone right now.
    CLONE_SEEN_MS.store(0, Ordering::Relaxed);
    let level = crate::volume::level(true);
    let factor = native_factor(level);
    CAR_HITS.fetch_add(1, Ordering::Relaxed);
    let prev_e = LAST_EMITTER.swap(emitter, Ordering::Relaxed);
    let prev_s = LAST_STATION.swap(station, Ordering::Relaxed);
    LAST_GAIN.store(factor.to_bits(), Ordering::Relaxed);
    if prev_e != emitter || prev_s != station {
        log(&format!("cargain: car emitter {emitter:#x} station {station:#x} (car level {level}%)"));
    }
    if factor < 1.0 {
        if !WAS_SCALED.swap(true, Ordering::Relaxed) {
            log(&format!("cargain: scaling station {station:#x} at car level {level}%"));
        }
        scale_pair(&mut *out1, &mut *out2, factor);
        SCALED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Install the per-car gain hook. `car_volume_all_stations = false` disables it (old behaviour).
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    if !crate::source::config_bool("car_volume_all_stations", true) {
        log("cargain: disabled (car_volume_all_stations = false)");
        return Ok(());
    }
    if !PATCHES.lock().map(|p| p.is_empty()).unwrap_or(false) { return Err("a failed install left hooks in; not again".into()); }
    let _ = CLOCK.get_or_init(Instant::now);
    IMAGE.store(image, Ordering::SeqCst);
    let page = hook::near_page(image).ok_or("no free page near the image")?;
    let mut at = page;
    hook::detour(&mut at, image + FN_EMITTER_GAIN, &PRO_EMITTER_GAIN,
                 emitter_gain_hook as *const () as usize, false, &ORIG, &PATCHES)?;
    INSTALLED.store(true, Ordering::SeqCst);
    log(&format!("cargain: per-car radio gain hook in at image+{FN_EMITTER_GAIN:#x} (emitter pair)"));
    Ok(())
}

pub unsafe fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    let n = hook::undo_detours(&PATCHES);
    ORIG.store(0, Ordering::SeqCst);
    REM_VEH.store(0, Ordering::Relaxed);
    REM_EMITTER.store(0, Ordering::Relaxed);
    CLONE_SEEN_MS.store(0, Ordering::Relaxed);
    log(&format!("cargain: {n} hook removed ({})", stats()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_car_level_maps_to_linear_gain_with_silent_zero() {
        assert_eq!(native_factor(100), 1.0);
        assert_eq!(native_factor(50), 0.5);
        assert_eq!(native_factor(0), SILENT);
        assert_eq!(native_factor(150), 1.0);
    }

    #[test]
    fn scale_pair_applies_factor_and_keeps_zero_positive() {
        let (mut a, mut b) = (0.8f32, 0.4f32);
        scale_pair(&mut a, &mut b, 0.5);
        assert!((a - 0.4).abs() < 1e-6 && (b - 0.2).abs() < 1e-6);
        let (mut a, mut b) = (0.8f32, 0.4f32);
        scale_pair(&mut a, &mut b, 1.0);
        assert_eq!((a, b), (0.8, 0.4));
        let (mut a, mut b) = (1.0f32, 1.0f32);
        scale_pair(&mut a, &mut b, 0.0);
        assert_eq!((a, b), (SILENT, SILENT));
    }
}
