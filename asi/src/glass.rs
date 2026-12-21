//! Visible glass vibration for the player's car.
//!
//! GTA VI keeps one "glass" component per rollable side window; the game's own ROLL_DOWN_WINDOW path ends in
//! `0x9013E0(comp, target_ratio, param)` (the same function the game uses when a window rolls down). We call it
//! with a small oscillating target ratio (a few percent of full travel), so the glass visibly buzzes in its
//! frame without touching the car body, suspension or collision. When the bass stops the original ratio is put
//! back (a closed window returns to 0).
//!
//! Layout (verified in 1.0.2.1, image base + RVA):
//!   0x31E9D0 (hierarchy_id) -> window key (only ids 83..86 = LF/RF/LR/RR)
//!   0x11756D0 (vehicle ecs handle, window key) -> glass component pointer
//!   comp + 0x10 -> limits struct; +0x28 min ratio, +0x2C max ratio
//!   comp + 0xF4 -> target ratio; +0xFC current ratio; +0x100 second parameter
//!   0x9013E0 (comp, target_ratio, param2)
//!
//! `frame` is called from the VISE command callback (the Lua script thread, once per game frame) with the same
//! envelopes the Luau body shake uses.

use crate::game::*;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const FN_WINDOW_KEY: usize = 0x31E9D0;   // (hierarchy_id) -> key
const FN_GET_GLASS: usize = 0x11756D0;   // (ecs_handle, key) -> glass component or 0
const FN_SET_GLASS: usize = 0x9013E0;    // (comp, target_ratio, param2) -> queues the game's glass update
const FN_APPLY_GLASS: usize = 0x901390;  // (vehicle, ratio in xmm1) -> sets the glass parameter immediately
const WINDOW_IDS: [u32; 4] = [83, 84, 85, 86]; // LF, RF, LR, RR (rollable side windows)
/// Peak target-ratio offset at full bass/buzz/proximity. TEST VALUE: 0.50 (half of full window travel).
const GLASS_TRAVEL: f32 = 0.50;
const MIN_RANGE: f32 = 0.05; // ignore components whose limits do not describe a rollable window

struct Win {
    comp: usize,
    base: f32,      // ratio the window should return to when the effect stops
    last_off: f32,  // target - base written on the previous frame
    phase: f32,
    fmul: f32,
    amul: f32,
    id: u32,
}

struct State {
    wins: Vec<Win>,
    clock: f32,
    last: Option<Instant>,
    fps: f32,
    active: bool,
    ecs: u32,
    veh: usize,
    logged: bool,
    log_t: f32,
    last_tgt: f32,
    last_cur: f32,
    last_min: f32,
    last_max: f32,
    dbg_n: u32,
    cur_min: f32,
    cur_max: f32,
    tgt_min: f32,
    tgt_max: f32,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State {
    wins: Vec::new(), clock: 0.0, last: None, fps: 60.0, active: false, ecs: 0, veh: 0, logged: false, log_t: 0.0,
    last_tgt: 0.0, last_cur: 0.0, last_min: 0.0, last_max: 0.0, dbg_n: 0,
    cur_min: 9.0, cur_max: -9.0, tgt_min: 9.0, tgt_max: -9.0,
}));

#[inline]
fn hash1(n: f32) -> f32 {
    let s = (n * 127.1 + 311.7).sin() * 43758.5453;
    let f = s - s.floor();
    f * 2.0 - 1.0
}

#[inline]
fn noise1(x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    hash1(i) * (1.0 - u) + hash1(i + 1.0) * u
}

#[inline]
unsafe fn rf(a: usize) -> f32 { f32::from_bits(rd(a)) }

/// Writes the glass state fields the game update reads (+0xF0 prev, +0xF4 target, +0xFC current), queues the
/// game's own glass update (0x9013E0) and applies the ratio directly (0x901390).
unsafe fn apply_ratio(image: usize, veh: usize, comp: usize, ratio: f32) -> bool {
    if comp == 0 || !crate::probe::readable(comp, 0x110) { return false; }
    // Queue the game's own glass update first (it compares the fields, so do it before forcing them).
    let set_fn: unsafe extern "system" fn(usize, f32, f32) = std::mem::transmute(image + FN_SET_GLASS);
    set_fn(comp, ratio, 0.0);
    let cur = rf(comp + 0xFC);
    std::ptr::write_unaligned((comp + 0xF0) as *mut f32, cur);
    std::ptr::write_unaligned((comp + 0xF4) as *mut f32, ratio);
    std::ptr::write_unaligned((comp + 0xFC) as *mut f32, ratio);
    if veh != 0 && crate::probe::readable(veh, 0x28) {
        let f: unsafe extern "system" fn(usize, f32) = std::mem::transmute(image + FN_APPLY_GLASS);
        f(veh, ratio);
        true
    } else {
        false
    }
}

fn restore(state: &mut State, image: usize) {
    if !state.wins.is_empty() {
        let n = state.wins.len();
        let veh = state.veh;
        let mut last_base = 0.0;
        for w in state.wins.drain(..) {
            unsafe {
                if crate::probe::readable(w.comp, 0x110) {
                    let lim = rq(w.comp + 0x10);
                    let mut base = w.base;
                    if crate::probe::readable(lim, 0x30) {
                        let mn = rf(lim + 0x28);
                        let mx = rf(lim + 0x2C);
                        if mn.is_finite() && mx.is_finite() && mx > mn { base = base.clamp(mn, mx); }
                    }
                    apply_ratio(image, veh, w.comp, base);
                    last_base = base;
                }
            }
        }
        unsafe {
            if veh != 0 && crate::probe::readable(veh, 0x28) {
                let f: unsafe extern "system" fn(usize, f32) = std::mem::transmute(image + FN_APPLY_GLASS);
                f(veh, last_base);
            }
        }
        crate::log(&format!("glass: stop (restored {n} window(s))"));
    }
    state.active = false;
    state.logged = false;
}

fn discover(state: &mut State, image: usize, ecs: u32) {
    state.wins.clear();
    let key_fn: unsafe extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(image + FN_WINDOW_KEY) };
    let get_fn: unsafe extern "C" fn(u32, u32) -> usize = unsafe { std::mem::transmute(image + FN_GET_GLASS) };
    let phases = [0.0f32, 0.0, 0.0, 0.0];
    let fmuls = [1.0f32, 1.0, 1.0, 1.0];
    let amuls = [1.0f32, 1.0, 1.0, 1.0];
    for (i, &id) in WINDOW_IDS.iter().enumerate() {
        unsafe {
            let key = key_fn(id);
            if key == 0 { continue; }
            let comp = get_fn(ecs, key);
            if comp == 0 || !crate::probe::readable(comp, 0x110) { continue; }
            let lim = rq(comp + 0x10);
            if !crate::probe::readable(lim, 0x30) { continue; }
            let mn = rf(lim + 0x28);
            let mx = rf(lim + 0x2C);
            if !mn.is_finite() || !mx.is_finite() || mx - mn < MIN_RANGE { continue; }
            let cur = rf(comp + 0xFC); // actual current ratio (the game interpolates it toward +0xF4)
            let base = if cur.is_finite() { cur.clamp(mn, mx) } else { mn };
            state.wins.push(Win { comp, base, last_off: 0.0, phase: phases[i], fmul: fmuls[i], amul: amuls[i], id });
        }
    }
    if let Some(w) = state.wins.first() {
        unsafe {
            let lim = rq(w.comp + 0x10);
            let mn = rf(lim + 0x28);
            let mx = rf(lim + 0x2C);
            let cur = rf(w.comp + 0xFC);
            let vt = rq(state.veh);
            let mut obj = 0usize;
            let mut bone: i16 = -1;
            if vt != 0 && crate::probe::readable(vt + 0x160, 8) {
                let get_obj: unsafe extern "system" fn(usize) -> usize = std::mem::transmute(rq(vt + 0x160));
                obj = get_obj(state.veh);
                if obj != 0 && crate::probe::readable(obj + 0xa4, 2) {
                    bone = std::ptr::read_unaligned((obj + 0xa2) as *const i16);
                }
            }
            crate::log(&format!("glass: found {} window(s): comp {:#x} id {} limits [{:.3}..{:.3}] cur {:.3} veh {:#x} obj {:#x} bone {}",
                state.wins.len(), w.comp, w.id, mn, mx, cur, state.veh, obj, bone));
        }
    } else if !state.logged {
        crate::log(&format!("glass: no rollable glass component found (ecs {:#x})", ecs));
    }
}

/// One frame of visible glass vibration. `amount`, `punch`, `near`, `buzz` are 0..1; `rattle` is a signed
/// one-frame impulse (-1..1) or 0; `active` says whether the station/bass is currently driving the car.
pub fn frame(amount: f32, punch: f32, near: f32, buzz: f32, rattle: f32, active: bool) {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = crate::cargain::remembered_vehicle();
    let now = Instant::now();
    let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
    let dt = st.last.map(|t| now.duration_since(t).as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(0.001, 0.05);
    st.last = Some(now);
    st.clock = (st.clock + dt) % 3600.0;
    st.fps += (1.0 / dt - st.fps) * (dt * 2.0).min(1.0);
    let f1 = (st.fps * 0.42).clamp(11.0, 24.0);
    let f2 = (st.fps * 0.47).clamp(12.0, 27.0);

    let on = active && amount > 0.002 && near > 0.001 && buzz > 0.0 && veh != 0 && unsafe { crate::probe::readable(veh, 0xa0) };
    let ecs = if on { unsafe { rd(veh + 0x9c) } } else { 0 };
    if !on || ecs == 0 {
        if st.active || !st.wins.is_empty() { restore(&mut st, image); }
        return;
    }
    if !st.active || st.ecs != ecs || st.wins.is_empty() {
        if st.active { restore(&mut st, image); }
        st.ecs = ecs;
        st.veh = veh;
        discover(&mut st, image, ecs);
        if st.wins.is_empty() { return; }
        st.active = true;
        st.logged = true;
    }

    let drive = (0.65 * amount + 0.45 * punch).clamp(0.0, 1.2);
    let gain = GLASS_TRAVEL * near * buzz;
    // No bias: every cycle goes back to the closed base ratio, so glass never hangs open.
    let clock = st.clock;
    let mut i = 0usize;
    let mut last_target = 0.0;
    while i < st.wins.len() {
        let w = &mut st.wins[i];
        let mut drop = false;
        unsafe {
            if !crate::probe::readable(w.comp, 0x110) {
                drop = true;
            } else {
                let lim = rq(w.comp + 0x10);
                if !crate::probe::readable(lim, 0x30) {
                    drop = true;
                } else {
                    let mn = rf(lim + 0x28);
                    let mx = rf(lim + 0x2C);
                    if !mn.is_finite() || !mx.is_finite() || mx - mn < MIN_RANGE {
                        drop = true;
                    } else {
                        let cur = rf(w.comp + 0xFC);
                        let n = 0.60 * noise1(clock * f1 * w.fmul + w.phase) + 0.40 * noise1(clock * f2 * w.fmul + w.phase * 1.7 + 13.0);
                        let off = gain * w.amul * (drive * n + 0.9 * rattle).max(0.0);
                        let lo = mn + 0.0005;
                        let hi = (mx - 0.0005).max(lo);
                        // Windows may already be open (base near 1.0): oscillate inward from the limit instead of
                        // clipping at max; closed windows (base 0) oscillate outward as usual.
                        let room_up = hi - w.base;
                        let room_down = w.base - lo;
                        let need = gain * w.amul + 0.002;
                        let dir = if room_up >= need { 1.0 } else if room_down >= need { -1.0 } else { 1.0 };
                        let target = (w.base + dir * off).clamp(lo, hi);
                        let _ = apply_ratio(image, veh, w.comp, target);
                        w.last_off = target - w.base;
                        last_target = target;
                        if i == 0 {
                            st.last_tgt = target;
                            st.last_cur = cur;
                            st.last_min = mn;
                            st.last_max = mx;
                            if cur.is_finite() {
                                if cur < st.cur_min { st.cur_min = cur; }
                                if cur > st.cur_max { st.cur_max = cur; }
                            }
                            if target < st.tgt_min { st.tgt_min = target; }
                            if target > st.tgt_max { st.tgt_max = target; }
                        }
                    }
                }
            }
        }
        if drop { st.wins.remove(i); } else { i += 1; }
    }
    if !st.wins.is_empty() {
        unsafe {
            if veh != 0 && crate::probe::readable(veh, 0x28) {
                let f: unsafe extern "system" fn(usize, f32) = std::mem::transmute(image + FN_APPLY_GLASS);
                f(veh, last_target);
            }
        }
    }
    if st.wins.is_empty() { restore(&mut st, image); return; }
    st.log_t += dt;
    if st.log_t >= 2.0 {
        st.log_t = 0.0;
        st.dbg_n += 1;
        crate::log(&format!("glass dbg: n={} tgt={:.4} cur={:.4} cur_rng=[{:.4}..{:.4}] tgt_rng=[{:.4}..{:.4}] lim=[{:.3}..{:.3}] drive={:.2} gain={:.4}",
            st.wins.len(), st.last_tgt, st.last_cur, st.cur_min, st.cur_max, st.tgt_min, st.tgt_max, st.last_min, st.last_max, drive, gain));
        st.cur_min = 9.0; st.cur_max = -9.0; st.tgt_min = 9.0; st.tgt_max = -9.0;
    }
}

/// Restores the windows when the plugin unloads (called from the link shutdown path).
pub fn shutdown() {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    if let Ok(mut st) = STATE.lock() {
        if st.active || !st.wins.is_empty() { restore(&mut st, image); }
    }
}
