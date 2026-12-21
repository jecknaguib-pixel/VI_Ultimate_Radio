//! Bass-driven hair effect: envelope bridge from the Luau script to `head_bass.rs`.
//!
//! GTA VI hair is a GPU guide-strand XPBD simulation (`smh_sim_*`) attached to the ped's skeleton.
//! The hair pass follows the skeleton world matrix `[skel+8]`, so oscillating that matrix's
//! translation (see `head_bass.rs`, hook at 0x4DA5740) makes the hair strands lag behind with
//! inertia and whip / flare relative to the head.
//!
//! The Luau script sends `viradio:cmd` `{cmd:"hair", on:true, env:<effective drive 0..2>}` as a
//! heartbeat (~12 Hz) while the player is in the car or near its doors. `env` already includes
//! the proximity fade (full <= 1.5 m, zero at 5 m), open door = full / closed = x0.2, the bass
//! gate and crouch x2. If the heartbeat stops, the envelope expires after 500 ms.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::LazyLock;
use std::time::Instant;

// Effective drive forwarded from Lua, valid for 500 ms after the last command so it drops to
// zero when the script stops sending (menu open / far from the car / unloaded).
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static ENV_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static ENV_T0: LazyLock<Instant> = LazyLock::new(Instant::now);
fn env_now_ms() -> u64 { ENV_T0.elapsed().as_millis() as u64 }

/// Effective hair drive (0..2) while the heartbeat is fresh, else 0.
pub fn current_env() -> f32 {
    if env_now_ms() > ENV_UNTIL_MS.load(Ordering::Relaxed) { 0.0 } else { f32::from_bits(ENV_BITS.load(Ordering::Relaxed)) }
}

/// Parse a `viradio:cmd` payload with cmd="hair" and update the envelope.
pub fn command(payload: &str) {
    let on = crate::vise_bridge::json_get(payload, "on")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(false);
    let num = |k: &str, def: f32| -> f32 {
        crate::vise_bridge::json_get(payload, k)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(def)
    };
    // `env` is the effective drive (0..2: proximity, open/closed door, bass gate and crouch x2).
    let env = num("env", 0.0);
    let env = if env.is_finite() { env.clamp(0.0, 2.0) } else { 0.0 };
    if on && env > 0.02 {
        ENV_BITS.store(env.to_bits(), Ordering::Relaxed);
        ENV_UNTIL_MS.store(env_now_ms() + 500, Ordering::Relaxed);
    } else {
        ENV_BITS.store(0, Ordering::Relaxed);
        ENV_UNTIL_MS.store(0, Ordering::Relaxed);
    }
}

pub fn teardown() {
    ENV_BITS.store(0, Ordering::Relaxed);
    ENV_UNTIL_MS.store(0, Ordering::Relaxed);
}

/// Safe to call from shutdown: drop the envelope.
pub fn restore_now(_reason: &str) {
    teardown();
}

/// Read-only diagnostic dump of the player's hair context (logged only when it changes).
pub fn debug_log() {
    use crate::game::{rb, rd, rq};
    const FN_PLAYER_PED: usize = 0x05172940;
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    unsafe {
        let ped: unsafe extern "system" fn(*mut [u32; 4]) = std::mem::transmute(image + FN_PLAYER_PED);
        let mut out = [0u32; 4];
        ped(&mut out);
        let resolve_ped: unsafe extern "system" fn(*const [u32; 4]) -> usize = std::mem::transmute(image + 0x0526E340);
        let cped = resolve_ped(&out);
        if cped == 0 || !crate::probe::readable(cped + 0x9C, 4) { crate::log("hair data: no player ped"); return; }
        let ecs = rd(cped + 0x9C);
        let get_c06: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + 0x04F12500);
        let obj = get_c06(ecs);
        let mut s = format!("hair data: env {:.2} ecs {ecs:#x} c06 {obj:#x}", current_env());
        if obj != 0 && crate::probe::readable(obj + 0x970, 0x10) {
            let f = |off: usize| f32::from_bits(rd(obj + off));
            s.push_str(&format!(" ctx970={:.3},{:.3},{:.3},{:.3}", f(0x970), f(0x974), f(0x978), f(0x97C)));
            if crate::probe::readable(obj + 0x20C, 8) {
                s.push_str(&format!(" f20c={:#x} f20d={:#x} f213={:#x}", rb(obj + 0x20C), rb(obj + 0x20D), rb(obj + 0x213)));
            }
            if crate::probe::readable(obj + 0x168, 0x40) {
                s.push_str(" slots=[");
                for i in 0..8 {
                    if i > 0 { s.push(','); }
                    s.push_str(&format!("{:#x}", rq(obj + 0x168 + i * 8)));
                }
                s.push(']');
            }
            if crate::probe::readable(obj + 0x20E, 8) {
                s.push_str(" counts=[");
                for i in 0..8 {
                    if i > 0 { s.push(','); }
                    s.push_str(&format!("{}", rb(obj + 0x20E + i)));
                }
                s.push(']');
            }
            if crate::probe::readable(obj + 0x984, 0x1C) {
                let f = |off: usize| f32::from_bits(rd(obj + off));
                s.push_str(&format!(" w984={:.3},{:.3},{:.3} b998={:#x}", f(0x984), f(0x988), f(0x98C), rb(obj + 0x998)));
            }
        }
        static LAST: LazyLock<std::sync::Mutex<String>> = LazyLock::new(|| std::sync::Mutex::new(String::new()));
        if let Ok(mut last) = LAST.lock() {
            if *last == s { return; }
            *last = s.clone();
        }
        crate::log(&s);
    }
}
