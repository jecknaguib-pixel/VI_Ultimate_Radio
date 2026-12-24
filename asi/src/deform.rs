//! Vehicle deformation: bass-driven body flex via the container's CPU vertex pipeline.
//!
//! GTA VI 1.0.2.1 deformation container (`container = [[[comp+0x18]+0x170]+0x118]`):
//!   +0x78  mesh descriptor: u32[+4] = part count, [mesh+0x30] = part entries (0x16 stride:
//!          byte +0 flags (bit0 = deformable/copyable), u16 +4 vertex count, u16 +6 base index),
//!          [mesh+0x40] = bind-pose vertices (12-byte stride);
//!   +0x110 per-part 0x80-byte transform records (consumed by 0x490AE0);
//!   +0x140 shared vec4 vertex array (16-byte stride, working copy) transformed in place by
//!          0x490AE0(container, ...) on every deformation update;
//!   +0x150 committed copy of the same array;
//!   +0xF4  dword flag: when non-zero the caller 0x52A5E00 builds a per-part dirty mask by comparing
//!          +0x150 vs +0x140 (epsilon^2 = 4e-6), calls [container.vtable+0x18](container, mask) and
//!          copies the changed part ranges +0x140 -> +0x150; when zero the whole update is skipped;
//!   +0xF8  update timer; +0x148/+0x14C capacity/count; +0x12C part count.
//!
//! We hook the entry of 0x490AE0(container, rdx, r8, r9): after the original returns, we add a
//! bass-envelope-driven smooth squash (top of the body down, sides slightly in) to the vertices of
//! the flagged parts in [container+0x140]. Our own per-vertex delta is remembered, so the next call
//! subtracts the previous delta before adding the new one, and when the bass stops the delta
//! becomes zero and the original shape is restored without touching any real collision damage.
//! The caller's mask/copy/upload step then propagates +0x140 -> +0x150 in the same frame.
//! No damage events, gate bytes, m18/m28 or component objects are involved.

use crate::game::{rb, rd, rq};
use crate::hook;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const FN_C01_GET: usize = 0x04DB7A10;
const FN_RESOLVE: usize = 0x04E25990;
const FN_APPLY_VERTS: usize = 0x490AE0;  // (container, rdx, r8, r9) -> transform [container+0x140]
const FN_G15_GET: usize = 0x05049640;

const G15_COUNT: usize = 0x14C;
const G15_ARRAY: usize = 0x150;
const OFF_C01_ECS: usize = 0x9C;
const OFF_C01_DEFORM_SCALE: usize = 0x284;
const OFF_CONT_PART_COUNT: usize = 0x12C;
const OFF_CONT_STATES: usize = 0x130;
const OFF_CONT_MESH: usize = 0x78;
const OFF_CONT_F4: usize = 0xF4;
const OFF_CONT_F8: usize = 0xF8;
const OFF_CONT_VERT_WORK: usize = 0x140;
const OFF_CONT_VERT_DONE: usize = 0x150;
const OFF_CONT_OP_COUNT: usize = 0x294;
const OFF_CONT_OP_ARRAY: usize = 0x298;
const OFF_CONT_SCALE: usize = 0x2A8;
const OFF_CONT_RECORDS: usize = 0x110;
const OFF_CONT_F70: usize = 0x70;
const FN_ENSURE_CONTAINER: usize = 0x1A44350;

/// joaat hashes of body panels (GTA VI G15 part ids).
const BODY_PANELS: &[u32] = &[
    0x659da09b, // bonnet
    0xb55e9119, // boot
    0xbc96a7e5, // roof
    0x6801c9cc, // door_dside_f
    0xe179bcee, // door_dside_r
    0x98303b0f, // door_pside_f
    0x41628d75, // door_pside_r
    0x1d4bd50d, // wing_lf
    0xe89f6975, // wing_rf
    0xd4c24393, // wing_lr
    0xc696a560, // wing_rr
    0xe7a4b1f5, // bumper_f
    0x8d48fd33, // bumper_r
];
/// Container whose vtable was logged (once per container; diagnostics only).
static VT_CONT: AtomicUsize = AtomicUsize::new(0);

struct State {
    active: bool,
    image: usize,
    veh: usize,
    c01: usize,
    container: usize,
    saved_scale: f32,
    applied_scale: f32,
    last_cmd: Instant,
    last_log: Instant,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State {
    active: false,
    image: 0,
    veh: 0,
    c01: 0,
    container: 0,
    saved_scale: 1.0,
    applied_scale: 1.0,
    last_cmd: Instant::now() - Duration::from_secs(99),
    last_log: Instant::now() - Duration::from_secs(99),
}));
static FAIL_COUNT: AtomicU64 = AtomicU64::new(0);

fn fail_log(msg: &str) {
    let n = FAIL_COUNT.fetch_add(1, Ordering::Relaxed);
    if n % 120 == 0 { crate::log(msg); }
}

#[inline]
unsafe fn rf(a: usize) -> f32 { f32::from_bits(rd(a)) }

fn current_vehicle(image: usize) -> usize {
    let v = crate::cargain::remembered_vehicle();
    if v != 0 { return v; }
    let r = crate::game::radio_object(image);
    if r != 0 { unsafe { rq(r + crate::game::O_PLAYER_VEH) } } else { 0 }
}

unsafe fn c01_of(image: usize, veh: usize) -> Option<(u32, usize)> {
    if image == 0 || veh == 0 || !crate::probe::readable(veh + OFF_C01_ECS, 4) { return None; }
    let ecs = rd(veh + OFF_C01_ECS);
    if ecs == 0 { return None; }
    let c01_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_C01_GET);
    let c01 = c01_get(ecs);
    if c01 == 0 || !crate::probe::readable(c01 + 0x278, 0x30) { return None; }
    Some((ecs, c01))
}

/// Exact game chain: C01+8 tagged CVehicle -> &~0xF -> +0x9C ECS -> resolve -> [comp+0x18] -> X
/// -> [X+0x170] -> fragment -> [fragment+0x118] -> container.
unsafe fn resolve_container(image: usize, c01: usize) -> Option<usize> {
    if c01 == 0 || !crate::probe::readable(c01 + 8, 8) { return None; }
    let tagged = rq(c01 + 8);
    if tagged == 0 { return None; }
    let v = tagged & !0xF;
    if !crate::probe::readable(v + OFF_C01_ECS, 4) { return None; }
    let ecs = rd(v + OFF_C01_ECS);
    if ecs == 0 { return None; }
    let resolve: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_RESOLVE);
    let comp = resolve(ecs);
    if comp == 0 || !crate::probe::readable(comp + 0x18, 8) { return None; }
    let x = rq(comp + 0x18);
    if x == 0 || !crate::probe::readable(x + 0x170, 8) { return None; }
    let fragment = rq(x + 0x170);
    if fragment == 0 || !crate::probe::readable(fragment + 0x118, 8) { return None; }
    let container = rq(fragment + 0x118);
    if container == 0 || !crate::probe::readable(container + OFF_CONT_SCALE, 4) { return None; }
    Some(container)
}

unsafe fn ecs_of_c01(c01: usize) -> u32 {
    if c01 == 0 || !crate::probe::readable(c01 + 8, 8) { return 0; }
    let tagged = rq(c01 + 8);
    if tagged == 0 { return 0; }
    let v = tagged & !0xF;
    if !crate::probe::readable(v + OFF_C01_ECS, 4) { return 0; }
    rd(v + OFF_C01_ECS)
}

/// G15 part index i corresponds to partIndex in the deformation container. Returns matching body
/// panels (by joaat id) that are within the container part count.
unsafe fn body_parts(image: usize, ecs: u32, container: usize) -> (Vec<usize>, Vec<u32>, usize) {
    let mut out = Vec::new();
    let mut ids = Vec::new();
    let cont_count = rd(container + OFF_CONT_PART_COUNT) as usize;
    if ecs == 0 { return (out, ids, cont_count); }
    let g15_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_G15_GET);
    let g15 = g15_get(ecs);
    if g15 == 0 || !crate::probe::readable(g15 + G15_COUNT, 8) { return (out, ids, cont_count); }
    let count = rd(g15 + G15_COUNT).min(256) as usize;
    let array = rq(g15 + G15_ARRAY);
    if array == 0 { return (out, ids, cont_count); }
    for i in 0..count {
        let rec = array + i * 0x20;
        if !crate::probe::readable(rec, 0x20) { continue; }
        let pp = rq(rec);
        if pp == 0 || !crate::probe::readable(pp, 4) { continue; }
        let id = rd(pp);
        if BODY_PANELS.contains(&id) && i < cont_count {
            out.push(i);
            ids.push(id);
        }
    }
    (out, ids, cont_count)
}

static WAKE_PART: LazyLock<Mutex<(usize, i32, u32)>> = LazyLock::new(|| Mutex::new((0, 0, 0)));

unsafe fn wake_info_uncached(image: usize, veh: usize) -> (i32, u32) {
    let fallback = BODY_PANELS[0] as i32;
    let (ecs, _c01) = match c01_of(image, veh) { Some(v) => v, None => return (fallback, 0) };
    let g15_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_G15_GET);
    let g15 = g15_get(ecs);
    if g15 == 0 || !crate::probe::readable(g15 + G15_COUNT, 8) { return (fallback, 0); }
    let count = rd(g15 + G15_COUNT).min(256) as usize;
    let array = rq(g15 + G15_ARRAY);
    if array == 0 { return (fallback, 0); }
    let mut present: Vec<u32> = Vec::new();
    for i in 0..count {
        let rec = array + i * 0x20;
        if !crate::probe::readable(rec, 0x20) { continue; }
        let pp = rq(rec);
        if pp == 0 || !crate::probe::readable(pp, 4) { continue; }
        let id = rd(pp);
        if BODY_PANELS.contains(&id) && !present.contains(&id) { present.push(id); }
    }
    let chosen = BODY_PANELS.iter().copied().find(|id| present.contains(id)).unwrap_or(BODY_PANELS[0]);
    (chosen as i32, present.len() as u32)
}

fn wake_info(image: usize, veh: usize) -> (i32, u32) {
    if veh == 0 { return (BODY_PANELS[0] as i32, 0); }
    if let Ok(g) = WAKE_PART.lock() {
        if g.0 == veh && g.1 != 0 { return (g.1, g.2); }
    }
    let info = unsafe { wake_info_uncached(image, veh) };
    if let Ok(mut g) = WAKE_PART.lock() { *g = (veh, info.0, info.1); }
    info
}

pub fn wake_part_id() -> i32 {
    let Some((image, _)) = crate::find_image() else { return BODY_PANELS[0] as i32; };
    let veh = current_vehicle(image);
    wake_info(image, veh).0
}

pub fn is_armed() -> bool {
    STATE.lock().map(|st| st.active && st.container != 0).unwrap_or(false)
}

unsafe fn try_create_container(image: usize, c01: usize) -> (usize, String) {
    if !crate::probe::readable(c01 + 8, 8) { return (0, "c01 unreadable".into()); }
    let tagged = rq(c01 + 8);
    let v = tagged & !0xF;
    if v == 0 || !crate::probe::readable(v + OFF_C01_ECS, 4) { return (0, format!("tagged {tagged:#x} v {v:#x} unreadable")); }
    let ecs = rd(v + OFF_C01_ECS);
    if ecs == 0 { return (0, format!("tagged {tagged:#x} v {v:#x} ecs 0")); }
    let resolve: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_RESOLVE);
    let comp = resolve(ecs);
    let x = if comp != 0 && crate::probe::readable(comp + 0x18, 8) { rq(comp + 0x18) } else { 0 };
    let frag = if x != 0 && crate::probe::readable(x + 0x170, 8) { rq(x + 0x170) } else { 0 };
    if frag == 0 || !crate::probe::readable(frag, 0x120) {
        return (0, format!("ecs {ecs:#x} comp {comp:#x} x {x:#x} frag {frag:#x} (fragment unreadable)"));
    }
    let owner = rq(frag + 0x100);
    let x1a0 = if owner != 0 && crate::probe::readable(owner + 0x1A0, 8) { rq(owner + 0x1A0) } else { 0 };
    let ftype = if owner != 0 && crate::probe::readable(owner + 0x1A8, 8) { rq(owner + 0x1A8) } else { 0 };
    let a0 = if ftype != 0 && crate::probe::readable(ftype + 0xA0, 8) { rq(ftype + 0xA0) } else { 0 };
    let b9 = if ftype != 0 && crate::probe::readable(ftype + 0xB9, 1) { rb(ftype + 0xB9) } else { 0 };
    let f: unsafe extern "system" fn(usize, usize, u32) -> u8 = std::mem::transmute(image + FN_ENSURE_CONTAINER);
    let ok = f(frag, 0, 0);
    let c = if crate::probe::readable(frag + 0x118, 8) { rq(frag + 0x118) } else { 0 };
    let valid = c != 0 && crate::probe::readable(c + OFF_CONT_SCALE, 4);
    let diag = format!("ecs {ecs:#x} comp {comp:#x} x {x:#x} frag {frag:#x} owner {owner:#x} x1a0 {x1a0:#x} ftype {ftype:#x} a0 {a0:#x} b9 {b9:#x} -> ok {ok} cont {c:#x} valid {valid}");
    (if valid { c } else { 0 }, diag)
}

/// Enumerate all G15 parts -> `viradio:parts` (for diagnostics; includes index).
pub fn send_parts() {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = current_vehicle(image);
    if veh == 0 { crate::vise_bridge::emit("viradio:parts", "{\"parts\":[]}"); return; }
    unsafe {
        let (ecs, _c01) = match c01_of(image, veh) { Some(v) => v, None => { crate::vise_bridge::emit("viradio:parts", "{\"parts\":[]}"); return; } };
        let g15_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_G15_GET);
        let g15 = g15_get(ecs);
        if g15 == 0 || !crate::probe::readable(g15 + G15_COUNT, 8) { crate::vise_bridge::emit("viradio:parts", "{\"parts\":[]}"); return; }
        let count = rd(g15 + G15_COUNT).min(256) as usize;
        let array = rq(g15 + G15_ARRAY);
        let mut json = String::from("{\"parts\":[");
        let mut n = 0usize;
        if array != 0 {
            for i in 0..count {
                let rec = array + i * 0x20;
                if !crate::probe::readable(rec, 0x20) { continue; }
                let pp = rq(rec);
                if pp == 0 || !crate::probe::readable(pp, 0x20) { continue; }
                let id = rd(pp);
                let raw = rf(rec + 0x10);
                let p2 = rq(pp + 0x10);
                let max = if p2 != 0 && crate::probe::readable(p2 + 8, 4) { rf(p2 + 8) } else { 0.0 };
                if n > 0 { json.push(','); }
                json.push_str(&format!("{{\"idx\":{},\"id\":{},\"raw\":{:.4},\"max\":{:.2}}}", i, id, raw, max));
                n += 1;
            }
        }
        json.push_str("]}");
        crate::vise_bridge::emit("viradio:parts", &json);
    }
}

// ---------------------------------------------------------------------------------------------
// Vertex hook (0x490AE0) and bass-driven dent state
// ---------------------------------------------------------------------------------------------

static PATCHES: Mutex<Vec<(usize, Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
static ORIG_APPLY: AtomicUsize = AtomicUsize::new(0);
static ORIG_UPD_ENTRY: AtomicUsize = AtomicUsize::new(0);
static ORIG_UPD_INJECT: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_SOLVE: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_COLL: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_SYNC: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_XFORM: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_SNAP: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_DEFOPS: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_SYNC2: AtomicUsize = AtomicUsize::new(0);
static ORIG_G_OWNER: AtomicUsize = AtomicUsize::new(0);
static PENDING_CONT: AtomicUsize = AtomicUsize::new(0);
static OWNER_TID: AtomicU32 = AtomicU32::new(0);
static GUARD_OFF_THREAD: AtomicU64 = AtomicU64::new(0);
static STRIP_MIS: AtomicU64 = AtomicU64::new(0);
/// Number of guarded game calls currently running with our delta stripped from the work array.
/// While non-zero, entry/inject must not write a new delta (the stripped guard will re-apply the
/// kept delta when the last guarded call returns).
static GUARD_ACTIVE: AtomicU32 = AtomicU32::new(0);
static GUARD_STRIPPED: AtomicU32 = AtomicU32::new(0);
/// Set by entry_hook when 0x52A5E00 runs during an in-flight guard: its inject site must skip this
/// update, otherwise it would add a fresh delta over the delta the guard is about to re-apply.
static SKIP_INJECT_CONT: AtomicUsize = AtomicUsize::new(0);
/// Container whose 0x52A5E00 entry already stripped the old delta but whose inject site has not
/// run yet. Guards take the slow (stripping/active-counted) path during this window.
static ENTRY_WINDOW_CONT: AtomicUsize = AtomicUsize::new(0);
/// 1 while inject_at_update is writing state; guards must take the slow path then.
static INJECT_ACTIVE: AtomicU32 = AtomicU32::new(0);
/// Target container whose 0x52A5E00 update is currently running (entry..inject site). While set,
/// a guard finishing must NOT re-apply our kept delta over the game's in-progress damage/records.
static UPDATE_ACTIVE_CONT: AtomicUsize = AtomicUsize::new(0);
/// Per-guard slow-path hit counters (handy to spot over-broad guards).
static GUARD_HITS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

struct InjectActiveGuard;
impl Drop for InjectActiveGuard {
    fn drop(&mut self) { INJECT_ACTIVE.fetch_sub(1, Ordering::SeqCst); }
}
static SPD_BITS: AtomicU32 = AtomicU32::new(0);

#[link(name = "kernel32")]
extern "system" { fn GetCurrentThreadId() -> u32; }
#[inline]
fn current_tid() -> u32 { unsafe { GetCurrentThreadId() } }
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static TARGET_CONT: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Peak panel travel at 100% (m): roof, bonnet/boot, doors/wings, bumpers.
const GROUP_TARGET: [f32; 4] = [0.020, 0.012, 0.016, 0.008];
const GROUP_NAMES: [&str; 4] = ["roof", "bon/tb", "side", "bumper"];
/// Auto-calibration limits (one-time per car layout in compute_weights).
const MAX_GAIN: f32 = 2.5;
const WEAK_PEAK: f32 = 0.35;
const MIN_STRONG: u32 = 4;
const ABSENT_PEAK: f32 = 0.25;
const MIN_PART_VERTS: usize = 12;
const MIN_GLASS_VERTS: usize = 3;
/// When a group is missing on a car, its drive goes to the first present group in this order.
const REROUTE_PREF: [[usize; 2]; 4] = [[1, 2], [2, 0], [1, 3], [2, 1]];

#[derive(Clone, Copy)]
struct GroupCalib {
    n: u32,          // vertices with weight > 0.05
    strong: u32,     // vertices with weight > 0.30
    peak_w: f32,     // strongest weight after gain (1.0 = full target)
    gain: f32,       // auto-gain applied (1.0 = unchanged)
    peak_mm: f32,    // peak_w * target mm at 100%
    fallback: u32,   // vertices added by the geometric fallback
    absent: bool,    // no usable vertices for this group on this car
    reroute: i8,     // group index that receives this group's drive, or -1
}
impl Default for GroupCalib {
    fn default() -> Self {
        GroupCalib { n: 0, strong: 0, peak_w: 0.0, gain: 1.0, peak_mm: 0.0, fallback: 0, absent: false, reroute: -1 }
    }
}

struct WeightPlan {
    vwt: Vec<f32>,
    vdir: Vec<[f32; 3]>,
    vtgt: Vec<f32>,
    vgrp: Vec<u8>,
    nz: usize,
    active_parts: usize,
    rigid_n: usize,
    mismatch: usize,
    nv: usize,
    bbox: [f32; 6],
    calib: [GroupCalib; 4],
    /// Vertices per group whose direction the geometry pass turned by more than ~15 degrees.
    geom_dev: [u32; 4],
}

struct DentState {
    container: usize,
    layout_ok: bool,
    last_delta: Vec<[f32; 3]>,
    last_written: Vec<[f32; 3]>,
    p140: usize,
    p140_ok: bool,
    applied: bool,
    committed_delta: bool,
    vdir: Vec<[f32; 3]>,
    vwt: Vec<f32>,
    vtgt: Vec<f32>,
    vgrp: Vec<u8>,
    flagged: Vec<(usize, usize, usize)>,
    weights_ready: bool,
    groups: usize,
    static_parts: usize,
    calib: [GroupCalib; 4],
    owner_image: usize,
    owner_veh: usize,
    owner_c01: usize,
    moved_g: [u32; 4],
    max_g: [f32; 4],
    dead_t: [f32; 4],
    ox: [f32; 4],
    ov: [f32; 4],
    env_slow: f32,
    sub_slow: f32,
    kick_slow: f32,
    side_dc: f32,
    have_time: bool,
    last_call: Instant,
    active: bool,
    moved: usize,
    dumped: bool,
    f4_orig: u32,
    f4_forced: bool,
    last_force: Option<Instant>,
    calls: u32,
    forces: u32,
    last_log: Instant,
    last_msg: String,
    bind_pos: Vec<[f32; 3]>,
    beat_prev: f32,
    beat_phase: f32,
    beat_pulse: f32,
    recs_ptr: usize,
    recs_ok: bool,
    tel_prev: Vec<(usize, [f32; 16])>,
    canary: Vec<usize>,
    last_tel: Instant,
    damaged: Vec<usize>,
    bind_ok: bool,
    last_damage: Instant,
    last_damaged_log: Instant,
    pending_dmg: String,
}
static DENT: LazyLock<Mutex<DentState>> = LazyLock::new(|| Mutex::new(DentState {
    container: 0, layout_ok: false, last_delta: Vec::new(), last_written: Vec::new(), p140: 0, p140_ok: false, applied: false, committed_delta: false, vdir: Vec::new(), vwt: Vec::new(), vtgt: Vec::new(), vgrp: Vec::new(), flagged: Vec::new(),
    weights_ready: false, groups: 0, static_parts: 0, calib: [GroupCalib::default(); 4], owner_image: 0, owner_veh: 0, owner_c01: 0, moved_g: [0; 4], max_g: [0.0; 4], dead_t: [0.0; 4],
    ox: [0.0; 4], ov: [0.0; 4], env_slow: 0.0, sub_slow: 0.0, kick_slow: 0.0, side_dc: 0.0, have_time: false, last_call: Instant::now(),
    active: false, moved: 0, dumped: false, f4_orig: 0, f4_forced: false, last_force: None,
    calls: 0, forces: 0, last_log: Instant::now() - Duration::from_secs(99), last_msg: String::new(),
    bind_pos: Vec::new(), beat_prev: 0.0, beat_phase: 0.0, beat_pulse: 0.0, recs_ptr: 0, recs_ok: false,
    tel_prev: Vec::new(), canary: Vec::new(), last_tel: Instant::now() - Duration::from_secs(99), damaged: Vec::new(), bind_ok: false, last_damage: Instant::now() - Duration::from_secs(99), last_damaged_log: Instant::now() - Duration::from_secs(99), pending_dmg: String::new(),
}));
/// Minimum interval between forced dirty-mask/upload passes ([container+0xF4]=1). The game's
/// render-side container update (vtable+0x18) is expensive, so the deformed vertex array is
/// published at this rate instead of on every solver call (20 Hz still looks smooth).
static UPLOAD_MS: AtomicU64 = AtomicU64::new(40);
// timing diagnostics (per-second averages in the log): the game's solver call (0x490AE0), our work inside
// the hook, and our op_cmd handler (20 Hz events from Lua)
static HOOK_ORIG_NS: AtomicU64 = AtomicU64::new(0);
static HOOK_DENT_NS: AtomicU64 = AtomicU64::new(0);
static HOOK_N: AtomicU64 = AtomicU64::new(0);
static OP_NS: AtomicU64 = AtomicU64::new(0);
static OP_N: AtomicU64 = AtomicU64::new(0);
static STR_BITS: AtomicU32 = AtomicU32::new(0x3F4CCCCD); // 0.8f32
static PUNCH_BITS: AtomicU32 = AtomicU32::new(0);
static SUB_BITS: AtomicU32 = AtomicU32::new(0);
static KICK_BITS: AtomicU32 = AtomicU32::new(0);
static CLICK_BITS: AtomicU32 = AtomicU32::new(0);
static BEAT_BITS: AtomicU32 = AtomicU32::new(0);
static SUSP_BITS: AtomicU32 = AtomicU32::new(0);

// Parts externally deformed by the game (collision damage): a part whose clean vertices sit further
// than these thresholds from the mesh bind pose is skipped by the bass deformation, so its pose fit
// (0x52A68F0/0x490AE0 -> 0x52A6D50) never sees our delta and cannot jerk the damaged panel.
const DAMAGE_MED_M: f32 = 0.015;
const DAMAGE_MAX_M: f32 = 0.030;

// Feature flags — all optional post-1.1.2 features are OFF by default so the first build is the
// exact v1.1.2 core plus read-only telemetry. Enable one at a time via the TOML config.
static FG_FIX_ON: AtomicBool = AtomicBool::new(false);
static BEAT_FIX_ON: AtomicBool = AtomicBool::new(false);
static SUSP_FIX_ON: AtomicBool = AtomicBool::new(false);
static ENSURE_CONT_ON: AtomicBool = AtomicBool::new(false);
static CANARY_ON: AtomicBool = AtomicBool::new(false);
static TELEM_ON: AtomicBool = AtomicBool::new(true);
static DAMAGE_SKIP_ON: AtomicBool = AtomicBool::new(false);

// Telemetry: call-site breakdown of our 0x490AE0 hook (return address - image base).
static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);
static CALL_R1: AtomicU64 = AtomicU64::new(0); // 0x52A5FB4 (from 0x52A5E00)
static CALL_R2: AtomicU64 = AtomicU64::new(0); // 0x5239E77 (from 0x5239BD0)
static CALL_R3: AtomicU64 = AtomicU64::new(0); // 0x54F46D6 (from 0x54F43F0)
static CALL_RO: AtomicU64 = AtomicU64::new(0); // any other caller
static CREATE_TRY: LazyLock<Mutex<(usize, u32, Instant)>> = LazyLock::new(|| Mutex::new((0, 0, Instant::now() - Duration::from_secs(99))));

// Read-only call-chain counters for the stationary-render diagnosis. Except for 0x48F230 (a checked
// Rust wrapper that only samples atomics after probe::readable), each hook is a tiny naked stub:
// lock-increment the counter(s), compare the fake return address / rdx as needed, then jump to the
// original via its trampoline; no register, xmm or stack state is changed, so game behaviour is unchanged.
static CNT_52A5B60: AtomicU64 = AtomicU64::new(0);
static CNT_48F230: AtomicU64 = AtomicU64::new(0);
static CNT_2699360: AtomicU64 = AtomicU64::new(0);
static CNT_2699360_Z: AtomicU64 = AtomicU64::new(0);
static CNT_2699360_NZ: AtomicU64 = AtomicU64::new(0);
static CNT_1DC1FD0: AtomicU64 = AtomicU64::new(0);
static CNT_491EC0: AtomicU64 = AtomicU64::new(0);
static CNT_491EC0_48FF70: AtomicU64 = AtomicU64::new(0);
static CNT_491EC0_1DC1: AtomicU64 = AtomicU64::new(0);
static CNT_491EC0_OTH: AtomicU64 = AtomicU64::new(0);
static CNT_52A7BD0: AtomicU64 = AtomicU64::new(0);
static CNT_48FF70: AtomicU64 = AtomicU64::new(0);
static CNT_2EB40: AtomicU64 = AtomicU64::new(0);
static CNT_48EC60: AtomicU64 = AtomicU64::new(0);
static CNT_52A68F0: AtomicU64 = AtomicU64::new(0);
static CNT_269_39C: AtomicU64 = AtomicU64::new(0);
static CNT_269_3D2: AtomicU64 = AtomicU64::new(0);
static CNT_269_406: AtomicU64 = AtomicU64::new(0);
static CNT_269_9BD6: AtomicU64 = AtomicU64::new(0);
static CNT_269_DFF8: AtomicU64 = AtomicU64::new(0);
static CNT_269_OTH: AtomicU64 = AtomicU64::new(0);
// Entry gate sampling for 0x48F230 (read-only, game thread): [rcx+0x170] -> rbx; rbx+0x488 is
// the node list (next +0x478, instance +0x128, inst+0x90/+0x68/+0x74/+0x78), rbx+0x134/+0x138
// is the fallback instance array, rbx+0x118 is the container.
static G48_F134_SUM: AtomicU64 = AtomicU64::new(0);
static G48_F134_NZ: AtomicU64 = AtomicU64::new(0);
static G48_F138_NZ: AtomicU64 = AtomicU64::new(0);
static G48_F488_NZ: AtomicU64 = AtomicU64::new(0);
static G48_NODES_SUM: AtomicU64 = AtomicU64::new(0);
static G48_N128_SUM: AtomicU64 = AtomicU64::new(0);
static G48_N90_SUM: AtomicU64 = AtomicU64::new(0);
static G48_TRUNC: AtomicU64 = AtomicU64::new(0);
static G48_LAST_CONT: AtomicU64 = AtomicU64::new(0);
static G48_LAST_F134: AtomicU64 = AtomicU64::new(0);
static G48_LAST_F138: AtomicU64 = AtomicU64::new(0);
static G48_LAST_F488: AtomicU64 = AtomicU64::new(0);
static G48_LAST_NODES: AtomicU64 = AtomicU64::new(0);
static G48_LAST_INST: AtomicU64 = AtomicU64::new(0);
static G48_LAST_INST90: AtomicU64 = AtomicU64::new(0);
static G48_LAST_INST68: AtomicU64 = AtomicU64::new(0);
static G48_LAST_INST78: AtomicU64 = AtomicU64::new(0);
static G48_LAST_INST74: AtomicU64 = AtomicU64::new(0);
static G48_LAST_POSE: AtomicU64 = AtomicU64::new(0);
static G48_POSE1_N: AtomicU64 = AtomicU64::new(0);
static G48_POSEN_N: AtomicU64 = AtomicU64::new(0);
static G48_NULL78: AtomicU64 = AtomicU64::new(0);
static G48_BADINST: AtomicU64 = AtomicU64::new(0);
static G48_BADPOSE: AtomicU64 = AtomicU64::new(0);
static G48_SKIP: AtomicU64 = AtomicU64::new(0);
static G48_SAMPLES: AtomicU64 = AtomicU64::new(0);
static G48_TICK: AtomicU64 = AtomicU64::new(0);
// Last container driven by Lua deform_op; unlike TARGET_CONT it survives the quiet-time reset,
// so diagnostics still see the vehicle while the effect is silent.
static DIAG_CONT: AtomicUsize = AtomicUsize::new(0);
static LAST_FULL_MS: AtomicU64 = AtomicU64::new(0);
static ORIG_52A5B60: AtomicUsize = AtomicUsize::new(0);
static ORIG_48F230: AtomicUsize = AtomicUsize::new(0);
static ORIG_2699360: AtomicUsize = AtomicUsize::new(0);
static ORIG_1DC1FD0: AtomicUsize = AtomicUsize::new(0);
static ORIG_491EC0: AtomicUsize = AtomicUsize::new(0);
static ORIG_52A7BD0: AtomicUsize = AtomicUsize::new(0);
static ORIG_48FF70: AtomicUsize = AtomicUsize::new(0);
static ORIG_2EB40: AtomicUsize = AtomicUsize::new(0);
static ORIG_48EC60: AtomicUsize = AtomicUsize::new(0);
static ORIG_52A68F0: AtomicUsize = AtomicUsize::new(0);
static CHAIN_THREAD: AtomicBool = AtomicBool::new(false);

#[unsafe(naked)]
unsafe extern "system" fn cnt_52a5b60() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_52A5B60, o = sym ORIG_52A5B60);
}
/// Read-only entry sampler for 0x48F230, called on every 4th call that passes the DIAG_CONT filter
/// (G48_TICK counts only target calls). Signature checked by disassembly: the only direct call site
/// 0x52A5D0D passes rcx=[rdi+0x100], rdx=&stack struct; r8/r9 are not inputs (set inside), no
/// float/XMM arguments, and the call site does not use rax/xmm0-5 or any return value after the call
/// (immediately `call 0x532D4C0`), so the Rust ABI wrapper is safe: non-volatile GPR/XMM6-15 are
/// preserved by the compiler, volatile rax/xmm0-5 are not needed by this call site. Every pointer is
/// validated with `probe::readable` before any dereference; only the DIAG_CONT vehicle is sampled,
/// foreign calls go to `G48_SKIP`. No lock, allocation or logging happens here — only atomics/reads.
unsafe fn sample_48f230(rcx: usize) {
    let target = DIAG_CONT.load(Ordering::Relaxed);
    if target == 0 || rcx == 0 || !crate::probe::readable(rcx + 0x170, 8) {
        G48_SKIP.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let owner = rq(rcx + 0x170);
    if owner == 0 || !crate::probe::readable(owner, 0x490) {
        G48_SKIP.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let cont = rq(owner + 0x118);
    if cont != target {
        G48_SKIP.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // Throttle only target calls after the filter (the tick is shared, but it only advances here).
    if G48_TICK.fetch_add(1, Ordering::Relaxed) & 3 != 0 { return; }
    G48_SAMPLES.fetch_add(1, Ordering::Relaxed);
    G48_LAST_CONT.store(cont as u64, Ordering::Relaxed);
    let f134 = rd(owner + 0x134) as u64;
    G48_LAST_F134.store(f134, Ordering::Relaxed);
    G48_F134_SUM.fetch_add(f134, Ordering::Relaxed);
    if f134 != 0 { G48_F134_NZ.fetch_add(1, Ordering::Relaxed); }
    let f138 = rq(owner + 0x138);
    G48_LAST_F138.store(f138 as u64, Ordering::Relaxed);
    if f138 != 0 { G48_F138_NZ.fetch_add(1, Ordering::Relaxed); }
    let mut next = rq(owner + 0x488);
    G48_LAST_F488.store(next as u64, Ordering::Relaxed);
    if next != 0 { G48_F488_NZ.fetch_add(1, Ordering::Relaxed); }
    let mut n = 0u64;
    let mut n128 = 0u64;
    let mut n90 = 0u64;
    let mut pose1 = 0u64;
    let mut posen = 0u64;
    let mut null78 = 0u64;
    let mut badinst = 0u64;
    let mut badpose = 0u64;
    while next != 0 && n < 64 {
        let node = next;
        if !crate::probe::readable(node, 0x480) { break; }
        let inst = rq(node + 0x128);
        next = rq(node + 0x478);
        if inst != 0 {
            n128 += 1;
            G48_LAST_INST.store(inst as u64, Ordering::Relaxed);
            if crate::probe::readable(inst + 0x68, 0x30) {
                let i90 = rb(inst + 0x90) as u64;
                G48_LAST_INST90.store(i90, Ordering::Relaxed);
                n90 += i90;
                G48_LAST_INST68.store(rq(inst + 0x68) as u64, Ordering::Relaxed);
                G48_LAST_INST74.store(rd(inst + 0x74) as u64, Ordering::Relaxed);
                let pose = rq(inst + 0x78);
                G48_LAST_INST78.store(pose as u64, Ordering::Relaxed);
                if pose == 0 {
                    null78 += 1;
                } else if crate::probe::readable(pose + 0xc, 4) {
                    let pk = rd(pose + 0xc) as u64;
                    G48_LAST_POSE.store(pk, Ordering::Relaxed);
                    if pk == 1 { pose1 += 1; } else { posen += 1; }
                } else {
                    badpose += 1;
                }
            } else {
                badinst += 1;
            }
        }
        n += 1;
        if n >= 64 && next != 0 { G48_TRUNC.fetch_add(1, Ordering::Relaxed); break; }
    }
    G48_LAST_NODES.store(n, Ordering::Relaxed);
    G48_NODES_SUM.fetch_add(n, Ordering::Relaxed);
    G48_N128_SUM.fetch_add(n128, Ordering::Relaxed);
    G48_N90_SUM.fetch_add(n90, Ordering::Relaxed);
    G48_POSE1_N.fetch_add(pose1, Ordering::Relaxed);
    G48_POSEN_N.fetch_add(posen, Ordering::Relaxed);
    G48_NULL78.fetch_add(null78, Ordering::Relaxed);
    G48_BADINST.fetch_add(badinst, Ordering::Relaxed);
    G48_BADPOSE.fetch_add(badpose, Ordering::Relaxed);
}

unsafe extern "system" fn hook_48f230(rcx: usize, rdx: usize, r8: usize, r9: usize) -> usize {
    CNT_48F230.fetch_add(1, Ordering::Relaxed);
    sample_48f230(rcx);
    let orig = ORIG_48F230.load(Ordering::SeqCst);
    if orig == 0 { return 0; }
    let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(orig);
    f(rcx, rdx, r8, r9)
}
// Direct call sites of 0x2699360 in the image (verified against the image): 0x48F39C -> ret 0x48F3A1,
// 0x48F3D2 -> ret 0x48F3D7, 0x48F406 -> ret 0x48F40B, 0x2699BD6 -> ret 0x2699BDB,
// 0x269DFF8 -> ret 0x269DFFD. The naked stub only reads the return address and rdx, then jumps on.
#[unsafe(naked)]
unsafe extern "system" fn cnt_2699360() {
    core::arch::naked_asm!(
        "lock inc qword ptr [rip + {c}]",
        "mov r10, qword ptr [rsp]",
        "sub r10, qword ptr [rip + {base}]",
        "cmp r10, 0x48F3A1",
        "je 2f",
        "cmp r10, 0x48F3D7",
        "je 3f",
        "cmp r10, 0x48F40B",
        "je 4f",
        "cmp r10, 0x2699BDB",
        "je 5f",
        "cmp r10, 0x269DFFD",
        "je 6f",
        "lock inc qword ptr [rip + {oth}]",
        "jmp 7f",
        "2:",
        "lock inc qword ptr [rip + {a}]",
        "jmp 7f",
        "3:",
        "lock inc qword ptr [rip + {b}]",
        "jmp 7f",
        "4:",
        "lock inc qword ptr [rip + {f406}]",
        "jmp 7f",
        "5:",
        "lock inc qword ptr [rip + {n9bd6}]",
        "jmp 7f",
        "6:",
        "lock inc qword ptr [rip + {ndff8}]",
        "7:",
        "test rdx, rdx",
        "jz 8f",
        "lock inc qword ptr [rip + {nz}]",
        "jmp qword ptr [rip + {o}]",
        "8:",
        "lock inc qword ptr [rip + {z}]",
        "jmp qword ptr [rip + {o}]",
        c = sym CNT_2699360, base = sym IMAGE_BASE, z = sym CNT_2699360_Z, nz = sym CNT_2699360_NZ,
        a = sym CNT_269_39C, b = sym CNT_269_3D2, f406 = sym CNT_269_406, n9bd6 = sym CNT_269_9BD6,
        ndff8 = sym CNT_269_DFF8, oth = sym CNT_269_OTH, o = sym ORIG_2699360,
    );
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_1dc1fd0() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_1DC1FD0, o = sym ORIG_1DC1FD0);
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_491ec0() {
    core::arch::naked_asm!(
        "lock inc qword ptr [rip + {c}]",
        "mov r11, qword ptr [rsp]",
        "sub r11, qword ptr [rip + {base}]",
        "cmp r11, 0x490127",
        "je 2f",
        "cmp r11, 0x1DC21E2",
        "je 3f",
        "lock inc qword ptr [rip + {oth}]",
        "jmp qword ptr [rip + {o}]",
        "2:",
        "lock inc qword ptr [rip + {a}]",
        "jmp qword ptr [rip + {o}]",
        "3:",
        "lock inc qword ptr [rip + {b}]",
        "jmp qword ptr [rip + {o}]",
        c = sym CNT_491EC0, base = sym IMAGE_BASE, a = sym CNT_491EC0_48FF70, b = sym CNT_491EC0_1DC1, oth = sym CNT_491EC0_OTH, o = sym ORIG_491EC0,
    );
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_52a7bd0() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_52A7BD0, o = sym ORIG_52A7BD0);
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_48ff70() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_48FF70, o = sym ORIG_48FF70);
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_2eb40() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_2EB40, o = sym ORIG_2EB40);
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_48ec60() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_48EC60, o = sym ORIG_48EC60);
}
#[unsafe(naked)]
unsafe extern "system" fn cnt_52a68f0() {
    core::arch::naked_asm!("lock inc qword ptr [rip + {c}]", "jmp qword ptr [rip + {o}]", c = sym CNT_52A68F0, o = sym ORIG_52A68F0);
}

fn chain_reset() {
    for c in [&CNT_52A5B60, &CNT_48F230, &CNT_2699360, &CNT_2699360_Z, &CNT_2699360_NZ, &CNT_1DC1FD0, &CNT_491EC0,
              &CNT_491EC0_48FF70, &CNT_491EC0_1DC1, &CNT_491EC0_OTH, &CNT_52A7BD0, &CNT_48FF70, &CNT_2EB40, &CNT_48EC60,
              &CNT_52A68F0, &CNT_269_39C, &CNT_269_3D2, &CNT_269_406, &CNT_269_9BD6, &CNT_269_DFF8, &CNT_269_OTH,
              &G48_F134_SUM, &G48_F134_NZ, &G48_F138_NZ, &G48_F488_NZ, &G48_NODES_SUM, &G48_N128_SUM,
              &G48_N90_SUM, &G48_TRUNC, &G48_LAST_CONT, &G48_LAST_F134, &G48_LAST_F138, &G48_LAST_F488, &G48_LAST_NODES,
              &G48_LAST_INST, &G48_LAST_INST90, &G48_LAST_INST68, &G48_LAST_INST78, &G48_LAST_INST74, &G48_LAST_POSE,
              &G48_POSE1_N, &G48_POSEN_N, &G48_NULL78, &G48_BADINST, &G48_BADPOSE, &G48_SKIP, &G48_SAMPLES, &G48_TICK] {
        c.store(0, Ordering::Relaxed);
    }
    DIAG_CONT.store(0, Ordering::Relaxed);
    LAST_FULL_MS.store(0, Ordering::Relaxed);
}
fn log_chain_once() {
    let c48 = CNT_48F230.swap(0, Ordering::Relaxed);
    let s = format!("deform chain: 52A5B60:{} 52A68F0:{} 48F230:{} 2699360:{} [rdx0:{} nz:{} | 3A1:{} 3D7:{} 40B:{} 9BDB:{} DFFD:{} oth:{}] 1DC1FD0:{} 491EC0:{} [48FF70:{} 1DC1:{} oth:{}] 52A7BD0:{} 48FF70:{} 2EB40:{} 48EC60:{}",
        CNT_52A5B60.swap(0, Ordering::Relaxed), CNT_52A68F0.swap(0, Ordering::Relaxed), c48,
        CNT_2699360.swap(0, Ordering::Relaxed), CNT_2699360_Z.swap(0, Ordering::Relaxed), CNT_2699360_NZ.swap(0, Ordering::Relaxed),
        CNT_269_39C.swap(0, Ordering::Relaxed), CNT_269_3D2.swap(0, Ordering::Relaxed), CNT_269_406.swap(0, Ordering::Relaxed),
        CNT_269_9BD6.swap(0, Ordering::Relaxed), CNT_269_DFF8.swap(0, Ordering::Relaxed), CNT_269_OTH.swap(0, Ordering::Relaxed),
        CNT_1DC1FD0.swap(0, Ordering::Relaxed), CNT_491EC0.swap(0, Ordering::Relaxed),
        CNT_491EC0_48FF70.swap(0, Ordering::Relaxed), CNT_491EC0_1DC1.swap(0, Ordering::Relaxed), CNT_491EC0_OTH.swap(0, Ordering::Relaxed),
        CNT_52A7BD0.swap(0, Ordering::Relaxed), CNT_48FF70.swap(0, Ordering::Relaxed), CNT_2EB40.swap(0, Ordering::Relaxed), CNT_48EC60.swap(0, Ordering::Relaxed));
    crate::log(&s);
    let samples = G48_SAMPLES.swap(0, Ordering::Relaxed);
    let mut g = format!("deform gate (sample 1/4 target): 48F230:{} samples:{} skip:{} f134_sum:{} f134_nz:{} f138_nz:{} f488_nz:{} nodes_sum:{} n128_sum:{} n90_sum:{} pose1:{} poseN:{} null78:{} badinst:{} badpose:{} trunc:{}",
        c48, samples,
        G48_SKIP.swap(0, Ordering::Relaxed), G48_F134_SUM.swap(0, Ordering::Relaxed),
        G48_F134_NZ.swap(0, Ordering::Relaxed), G48_F138_NZ.swap(0, Ordering::Relaxed), G48_F488_NZ.swap(0, Ordering::Relaxed),
        G48_NODES_SUM.swap(0, Ordering::Relaxed), G48_N128_SUM.swap(0, Ordering::Relaxed), G48_N90_SUM.swap(0, Ordering::Relaxed),
        G48_POSE1_N.swap(0, Ordering::Relaxed), G48_POSEN_N.swap(0, Ordering::Relaxed), G48_NULL78.swap(0, Ordering::Relaxed),
        G48_BADINST.swap(0, Ordering::Relaxed), G48_BADPOSE.swap(0, Ordering::Relaxed), G48_TRUNC.swap(0, Ordering::Relaxed));
    if samples > 0 {
        g.push_str(&format!(" | last cont {:#x} f134 {} f138 {:#x} f488 {:#x} nodes {} inst {:#x} i90 {} i68 {:#x} i78 {:#x} pose {} i74 {}",
            G48_LAST_CONT.load(Ordering::Relaxed), G48_LAST_F134.load(Ordering::Relaxed), G48_LAST_F138.load(Ordering::Relaxed),
            G48_LAST_F488.load(Ordering::Relaxed), G48_LAST_NODES.load(Ordering::Relaxed), G48_LAST_INST.load(Ordering::Relaxed),
            G48_LAST_INST90.load(Ordering::Relaxed), G48_LAST_INST68.load(Ordering::Relaxed), G48_LAST_INST78.load(Ordering::Relaxed),
            G48_LAST_POSE.load(Ordering::Relaxed), G48_LAST_INST74.load(Ordering::Relaxed)));
    }
    crate::log(&g);
}

#[inline]
unsafe fn read_v3(p: usize) -> [f32; 3] {
    [std::ptr::read_unaligned(p as *const f32), std::ptr::read_unaligned((p + 4) as *const f32), std::ptr::read_unaligned((p + 8) as *const f32)]
}

#[inline]
unsafe fn write_v3(p: usize, v: [f32; 3]) {
    std::ptr::write_unaligned(p as *mut f32, v[0]);
    std::ptr::write_unaligned((p + 4) as *mut f32, v[1]);
    std::ptr::write_unaligned((p + 8) as *mut f32, v[2]);
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let d = e1 - e0;
    if d.abs() < 1e-9 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

const FG_MODAL_RATIO: [f32; 4] = [0.038, 0.058, 0.080, 0.102];
const FG_MODAL_CAP: [f32; 4] = [2.3, 3.1, 3.8, 4.3];
fn modal_freqs(dt: f32, fg: bool) -> [f32; 4] {
    if !fg { return [2.0, 4.0, 6.0, 8.0]; }
    let d = if dt > 0.0002 && dt.is_finite() { dt } else { 1.0 / 33.0 };
    let fps = (1.0 / d).clamp(15.0, 120.0);
    let mut f = [0.0f32; 4];
    for g in 0..4 { f[g] = (FG_MODAL_RATIO[g] * fps).clamp(0.8, FG_MODAL_CAP[g]); }
    f
}

fn beat_step(phase: &mut f32, pulse: &mut f32, dt: f32, bpm: f32, conf: f32, beat_raw: f32) -> f32 {
    let ok = conf > 0.15 && bpm > 70.0 && bpm < 200.0;
    if ok {
        let period = 60.0 / bpm;
        *phase += dt / period;
        if *phase >= 1.0 { *phase -= 1.0; *pulse = 1.0; }
        if beat_raw > 0.55 && *phase > 0.35 { *phase = 0.0; *pulse = pulse.max(0.85); }
        *pulse *= (-dt / 0.16).exp();
    } else {
        *phase = 0.0;
        *pulse *= (-dt / 0.05).exp();
    }
    beat_raw.max(*pulse).clamp(0.0, 1.0)
}

/// Drive of the four response groups from the analyzer envelopes (pure, unit-tested).
/// `sub_hp` / `kick_hp` / `slow_hp` are the high-passed (transient) parts that make panels bounce on
/// onsets; the sustained levels `sub_g` / `kick_g` / `click_g` keep a steady deflection while the bass
/// holds, so a long bass note does not fade out once the slow envelopes have caught up with it.
fn group_drive(sub_g: f32, kick_g: f32, click_g: f32, punch_g: f32, beat_g: f32,
               sub_hp: f32, kick_hp: f32, slow_hp: f32, buzz: f32) -> [f32; 4] {
    [
        0.45 * sub_g + 0.55 * sub_hp + 0.9 * beat_g,
        0.22 * sub_g + 0.18 * kick_g + 0.40 * sub_hp + 0.30 * slow_hp + 0.65 * punch_g + 0.4 * beat_g,
        0.30 * kick_g + 0.55 * kick_hp + 0.9 * punch_g,
        (0.35 + 0.65 * buzz.clamp(0.0, 1.0)) * (1.3 * click_g + 0.5 * punch_g),
    ]
}

/// Zero-mean side (doors/wings) drive: `dc` follows the sustained level with a 0.35 s time constant
/// and the returned drive is the transient excess over it, so the side modal oscillator rings in and
/// out around the flush rest pose instead of holding the doors deflected outward (pure, unit-tested).
fn side_drive_ac(drive: f32, dc: &mut f32, dt: f32) -> f32 {
    if !(dt > 0.0002) { return drive; }
    *dc += (drive - *dc) * (dt / 0.35).min(1.0);
    (drive - *dc).clamp(-1.0, 1.0)
}

#[inline]
fn up_dir(x: f32, y: f32) -> [f32; 3] {
    let d = [-x * 0.06, y, 1.0];
    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    [d[0] / dl, d[1] / dl, d[2] / dl]
}

fn fallback_dir(p: [f32; 3], g: usize, cx: f32, cy: f32, hx: f32, hy: f32) -> [f32; 3] {
    let nx = (p[0] - cx) / hx;
    let ny = (p[1] - cy) / hy;
    match g {
        0 => up_dir(p[0], -0.12),
        1 => up_dir(p[0], -0.10),
        2 => [if nx >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0],
        _ => [0.0, if ny >= 0.0 { 1.0 } else { -1.0 }, 0.0],
    }
}

/// Geometric fallback weight, used only when a group is weak or missing after the main windows.
/// Quantile z anchors adapt to the car's height; the weight is a pure function of the position.
fn fallback_weight(p: [f32; 3], g: usize, cx: f32, cy: f32, hx: f32, hy: f32, zq: &[f32; 8]) -> f32 {
    let nx = (p[0] - cx) / hx;
    let ny = (p[1] - cy) / hy;
    let z = p[2];
    let (z05, z20, z50, z80, z95, z98) = (zq[0], zq[1], zq[2], zq[5], zq[6], zq[7]);
    match g {
        0 => smoothstep(z80, z98, z) * (1.0 - smoothstep(0.50, 0.80, nx.abs())) * (1.0 - smoothstep(0.55, 0.85, ny.abs())),
        1 => {
            let fr = smoothstep(0.35, 0.55, ny) * (1.0 - smoothstep(0.85, 1.0, ny));
            let rr = smoothstep(-0.35, -0.55, ny) * (1.0 - smoothstep(-0.85, -1.0, ny));
            fr.max(rr) * (1.0 - smoothstep(0.50, 0.80, nx.abs())) * smoothstep(z50, z80, z) * (1.0 - smoothstep(z95, z98, z))
        }
        2 => smoothstep(0.55, 0.85, nx.abs()) * (1.0 - smoothstep(0.65, 0.92, ny.abs())) * smoothstep(z05, z20, z) * (1.0 - smoothstep(z80, z95, z)),
        _ => {
            let fr = smoothstep(0.55, 0.80, ny);
            let rr = smoothstep(-0.55, -0.80, ny);
            fr.max(rr) * (1.0 - smoothstep(0.55, 0.88, nx.abs())) * (1.0 - smoothstep(z20, z50, z))
        }
    }
}

/// Fibonacci-lattice directions on the unit sphere (used by the convex-envelope normal field).
fn sphere_dirs(n: usize) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity(n);
    let ga = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    for i in 0..n {
        let z = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let th = ga * i as f32;
        out.push([r * th.cos(), r * th.sin(), z]);
    }
    out
}

/// Support-function convex-envelope normal and depth at point `p` (support values `h[j]` =
/// max over car vertices of dot(dirs[j], v)). Returns the smoothed outward normal of the car's
/// convex hull nearest to `p` and how deep inside the hull `p` lies (`depth` ~ 0 on the outer skin,
/// large for inner structure / cage centres). Pure, unit-tested.
fn envelope_normal(dirs: &[[f32; 3]], h: &[f32], p: [f32; 3]) -> ([f32; 3], f32) {
    let mut best = f32::NEG_INFINITY;
    let mut s = Vec::with_capacity(dirs.len());
    for (j, u) in dirs.iter().enumerate() {
        let v = u[0] * p[0] + u[1] * p[1] + u[2] * p[2] - h[j];
        if v.is_finite() && v > best { best = v; }
        s.push(v);
    }
    if !best.is_finite() { return ([0.0, 0.0, 1.0], f32::INFINITY); }
    let eps = 0.025f32;
    let mut acc = [0.0f32; 3];
    for (j, u) in dirs.iter().enumerate() {
        let e = (s[j] - best) / eps;
        if e > -12.0 {
            let w = e.exp();
            acc[0] += u[0] * w; acc[1] += u[1] * w; acc[2] += u[2] * w;
        }
    }
    let len = (acc[0] * acc[0] + acc[1] * acc[1] + acc[2] * acc[2]).sqrt();
    let n = if len.is_finite() && len > 1e-6 { [acc[0] / len, acc[1] / len, acc[2] / len] } else { [0.0, 0.0, 1.0] };
    (n, (-best).max(0.0))
}

/// Generic auto-calibration of deformation directions from the car's shape. The car's vertices form
/// a convex envelope; at every weighted vertex we take the envelope's outward normal there (the way
/// that piece of bodywork faces the outside) and blend it with the region's canonical direction
/// (roof/bonnet/boot: up, doors/wings: sideways, bumpers: front/rear). A sloped hood, fastback tail
/// or vertical tailgate therefore moves along its own outward normal instead of a fixed world axis,
/// while inner cage structure (deep inside the envelope) and regions whose hull normal disagrees
/// with the canonical axis keep the proven direction. The result is a pure function of position, so
/// duplicated part vertices stay welded. Returns the number of vertices whose direction was changed
/// by more than ~15 degrees, per group (diagnostics/tests).
fn geometry_refine(basepos: &[[f32; 3]], flagged: &[(usize, usize, usize)], extra: &[(usize, usize, usize)],
                   cx: f32, cy: f32, hx: f32, hy: f32, zmin: f32, lz: f32,
                   vwt: &mut [f32], vdir: &mut [[f32; 3]], vgrp: &mut [u8]) -> [u32; 4] {
    let maxv = basepos.len();
    let _ = (cx, cy, hx, hy, zmin, lz);
    let mut cloud: Vec<[f32; 3]> = Vec::new();
    for (_, b, n) in flagged.iter().chain(extra.iter()) {
        if *b >= maxv || b + n > maxv { continue; }
        for v in *b..*b + n {
            let p = basepos[v];
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() { cloud.push(p); }
        }
    }
    let mut changed = [0u32; 4];
    if cloud.len() < 16 { return changed; }
    let dirs = sphere_dirs(160);
    let mut h = vec![f32::NEG_INFINITY; dirs.len()];
    for p in &cloud {
        for (j, u) in dirs.iter().enumerate() {
            let d = u[0] * p[0] + u[1] * p[1] + u[2] * p[2];
            if d > h[j] { h[j] = d; }
        }
    }
    for v in 0..maxv {
        if vwt[v] <= 1e-4 { continue; }
        let g = vgrp[v] as usize;
        if g >= 4 { continue; }
        let p = basepos[v];
        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
        let d = vdir[v];
        let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if !dl.is_finite() || dl < 1e-5 { continue; }
        let d = [d[0] / dl, d[1] / dl, d[2] / dl];
        let (nh, depth) = envelope_normal(&dirs, &h, p);
        if !nh[0].is_finite() || !nh[1].is_finite() || !nh[2].is_finite() { continue; }
        let wd = 1.0 - smoothstep(0.20, 0.38, depth);
        let dot = nh[0] * d[0] + nh[1] * d[1] + nh[2] * d[2];
        let mut wh = 0.0f32;
        let mut hdir = nh;
        match g {
            0 => { // roof: only tilt when the envelope still faces mostly up
                wh = wd * smoothstep(0.55, 0.90, dot);
            }
            1 => { // bonnet / boot / tailgate: follow the local outer normal (up, sloped or rear-facing)
                if nh[2] >= -0.25 { wh = wd; }
            }
            2 => { // doors / wings: keep the motion sideways (horizontal projection of the outer normal)
                let hl = (nh[0] * nh[0] + nh[1] * nh[1]).sqrt();
                if hl > 0.5 && nh[0] * d[0] > 0.0 {
                    hdir = [nh[0] / hl, nh[1] / hl, 0.0];
                    wh = wd * smoothstep(0.55, 0.85, nh[0].abs());
                }
            }
            _ => { // bumpers: follow the envelope only near the canonical front/rear axis
                wh = wd * smoothstep(0.45, 0.80, dot);
            }
        }
        if wh <= 1e-3 { continue; }
        let m = [
            d[0] * (1.0 - wh) + hdir[0] * wh,
            d[1] * (1.0 - wh) + hdir[1] * wh,
            d[2] * (1.0 - wh) + hdir[2] * wh,
        ];
        let ml = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
        if !ml.is_finite() || ml < 1e-5 { continue; }
        let m = [m[0] / ml, m[1] / ml, m[2] / ml];
        if m[0] * d[0] + m[1] * d[1] + m[2] * d[2] < 0.966 { changed[g] += 1; } // > ~15 deg
        vdir[v] = m;
    }
    changed
}

fn apply_reroute(drive: &mut [f32; 4], calib: &[GroupCalib; 4]) {
    let mut add = [0.0f32; 4];
    let mut zero = [false; 4];
    for g in 0..4 {
        if !calib[g].absent { continue; }
        // Follow a chain of absent groups (runtime reroute can mark a target absent later)
        // until a present group is reached; guard against cycles.
        let mut r = calib[g].reroute;
        let mut hops = 0;
        while r >= 0 && (r as usize) < 4 && calib[r as usize].absent && hops < 4 {
            r = calib[r as usize].reroute;
            hops += 1;
        }
        if r >= 0 && (r as usize) < 4 && r as usize != g && !calib[r as usize].absent {
            add[r as usize] += drive[g] * 0.75;
        }
        zero[g] = true;
    }
    for g in 0..4 {
        if zero[g] { drive[g] = 0.0; }
        drive[g] += add[g];
    }
}

/// Runtime dead-group detector (pure, unit-tested): counts how long a group that should move
/// (strength > 0 and calibrated weights present) moves nothing while driven. Zero strength must
/// never mark groups dead (the Deform % slider at 0 would otherwise kill them until silence).
fn dead_group_step(dead_t: &mut f32, drive: f32, moved: u32, strk: f32, peak_w: f32, absent: bool, dt: f32) -> bool {
    if absent || strk <= 0.05 || peak_w <= 0.05 || drive <= 0.15 || moved > 0 {
        *dead_t = 0.0;
        return false;
    }
    *dead_t += dt;
    *dead_t > 2.0
}

fn group_stats(vwt: &[f32], vgrp: &[u8]) -> [(u32, u32, f32); 4] {
    let mut st = [(0u32, 0u32, 0f32); 4];
    for (i, &w) in vwt.iter().enumerate() {
        if w > 1e-4 {
            let g = vgrp[i] as usize;
            if g < 4 {
                if w > 0.05 { st[g].0 += 1; }
                if w > 0.30 { st[g].1 += 1; }
                if w > st[g].2 { st[g].2 = w; }
            }
        }
    }
    st
}

/// Pure per-car weight + calibration computation (no game memory; unit-tested).
/// The main windows are the proven car-space profiles; if a car's shape leaves a group weak or
/// empty, a geometric fallback fills it, a per-group gain brings the strongest vertex to the full
/// target amplitude (capped), and an absent group reroutes its drive to a present neighbour.
fn compute_weights(basepos: &[[f32; 3]], flagged: &[(usize, usize, usize)]) -> Option<WeightPlan> {
    compute_weights_ext(basepos, flagged, &[])
}

/// Same as compute_weights, plus `extra` parts (static roof-glass parts) that are weighted by the
/// same position profile with a lower minimum vertex count (`MIN_GLASS_VERTS`).
fn compute_weights_ext(basepos: &[[f32; 3]], flagged: &[(usize, usize, usize)], extra: &[(usize, usize, usize)]) -> Option<WeightPlan> {
    let maxv = basepos.len();
    if maxv == 0 { return None; }
    let mut xs: Vec<f32> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    let mut zs: Vec<f32> = Vec::new();
    for &(_idx, b, n) in flagged {
        if b >= maxv || b + n > maxv { continue; }
        for v in b..b + n {
            let p = basepos[v];
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() { xs.push(p[0]); ys.push(p[1]); zs.push(p[2]); }
        }
    }
    let nv = xs.len();
    if nv < 16 { return None; }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let q = |v: &[f32], f: f32| -> f32 { let i = ((v.len() - 1) as f32 * f).round() as usize; v[i.min(v.len() - 1)] };
    let zmin = q(&zs, 0.02);
    let zmax = q(&zs, 0.98);
    let cx = 0.5 * (q(&xs, 0.02) + q(&xs, 0.98));
    let cy = 0.5 * (q(&ys, 0.02) + q(&ys, 0.98));
    let hx = (0.5 * (q(&xs, 0.98) - q(&xs, 0.02))).max(0.1);
    let hy = (0.5 * (q(&ys, 0.98) - q(&ys, 0.02))).max(0.1);
    let lz = (zmax - zmin).max(0.05);
    let zq: [f32; 8] = [q(&zs, 0.05), q(&zs, 0.20), q(&zs, 0.50), q(&zs, 0.55), q(&zs, 0.80), q(&zs, 0.88), q(&zs, 0.95), q(&zs, 0.98)];

    let mut vwt = vec![0.0f32; maxv];
    let mut vdir = vec![[0.0f32; 3]; maxv];
    let mut vtgt = vec![0.0f32; maxv];
    let mut vgrp = vec![0u8; maxv];
    let mut rigid_n = 0usize;
    let mut seen: std::collections::HashMap<(i32, i32, i32), (f32, [f32; 3], f32, u8)> = std::collections::HashMap::new();
    let mut mismatch = 0usize;
    let all_parts = flagged.iter().map(|p| (*p, true)).chain(extra.iter().map(|p| (*p, false)));
    for ((_idx, b, n), is_flagged) in all_parts {
        if is_flagged && n < MIN_PART_VERTS { rigid_n += 1; continue; }
        if !is_flagged && n < MIN_GLASS_VERTS { continue; }
        if b >= maxv || b + n > maxv { continue; }
        for v in b..b + n {
            let p = basepos[v];
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
            let nx = (p[0] - cx) / hx;
            let ny = (p[1] - cy) / hy;
            let hz = (p[2] - zmin) / lz;
            let mut bw = 0.0f32;
            let mut bd = [0.0f32; 3];
            let mut bt = 0.0f32;
            let mut bg = 0u8;
            // Roof: top shell over the cabin (central longitudinal band), top shell only (slow heavy
            // flex). The rear edge stops before the boot deck so a long fastback deck is not caught
            // by the roof group; high hz gate covers the full roof while skipping side rails/glass.
            let w_roof = smoothstep(-0.62, -0.46, ny) * (1.0 - smoothstep(0.16, 0.34, ny))
                * (1.0 - smoothstep(0.60, 0.92, nx.abs())) * smoothstep(0.84, 0.94, hz);
            if w_roof > bw { bw = w_roof; bd = up_dir(p[0], -0.12); bt = GROUP_TARGET[0]; bg = 0; }
            // bonnet: front upper panel (medium)
            let w_bon = smoothstep(0.34, 0.48, ny) * (1.0 - smoothstep(0.90, 1.02, ny))
                * (1.0 - smoothstep(0.55, 0.80, nx.abs())) * smoothstep(0.45, 0.65, hz);
            if w_bon > bw { bw = w_bon; bd = up_dir(p[0], -0.10); bt = GROUP_TARGET[1]; bg = 1; }
            // boot: rear upper panel, from the trunk sill up to just below the roof ridge (the height
            // limit is relative to the car, so a high fastback deck is included), edges at the rear
            // glass / cabin and the sides fixed (medium).
            let w_boot = smoothstep(-1.06, -0.975, ny) * (1.0 - smoothstep(-0.62, -0.46, ny))
                * (1.0 - smoothstep(0.45, 0.62, nx.abs()))
                * smoothstep(-0.10, 0.10, p[2]) * (1.0 - smoothstep(0.955, 1.0, hz));
            if w_boot > bw { bw = w_boot; bd = up_dir(p[0], -0.10); bt = GROUP_TARGET[1]; bg = 1; }
            // sides: doors / wings, outer skin only (inner structure |x| ~ 0.35 hx stays). The
            // longitudinal window is relative to the car half-length (covers the whole door span,
            // fades only at the far ends); the height profile pins the sill and the window frame /
            // roof rail, so the door skin flexes around its flush rest pose instead of translating
            // outward like an ajar door.
            let w_side = smoothstep(0.32, 0.75, nx.abs())
                * (1.0 - smoothstep(0.70, 0.86, ny.abs()))
                * smoothstep(0.08, 0.26, hz) * (1.0 - smoothstep(0.72, 0.88, hz));
            if w_side > bw { bw = w_side; bd = [if nx >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0]; bt = GROUP_TARGET[2]; bg = 2; }
            // bumpers: front / rear faces, mounting edge and corners fixed (fast)
            let fy_b = if ny > 0.60 { smoothstep(0.72, 0.95, ny) } else if ny < -0.60 { smoothstep(-0.72, -0.95, ny) } else { 0.0 };
            let w_bump = fy_b * (1.0 - smoothstep(0.55, 0.92, nx.abs())) * (1.0 - smoothstep(0.0, 0.09, p[2]));
            if w_bump > bw { bw = w_bump; bd = [0.0, if ny >= 0.0 { 1.0 } else { -1.0 }, 0.0]; bt = GROUP_TARGET[3]; bg = 3; }
            if bw > 1e-4 {
                vwt[v] = bw;
                vdir[v] = bd;
                vtgt[v] = bt;
                vgrp[v] = bg;
            }
            let key = ((p[0] * 100.0).round() as i32, (p[1] * 100.0).round() as i32, (p[2] * 100.0).round() as i32);
            match seen.get(&key) {
                None => { seen.insert(key, (bw, bd, bt, bg)); }
                Some(&(w0, d0, t0, g0)) => {
                    if (bw - w0).abs() > 0.02 || (bd[0] - d0[0]).abs() + (bd[1] - d0[1]).abs() + (bd[2] - d0[2]).abs() > 0.02 || (bt - t0).abs() > 0.001 || bg != g0 {
                        mismatch += 1;
                    }
                }
            }
        }
    }

    let mut st = group_stats(&vwt, &vgrp);
    let mut fallback_n = [0u32; 4];
    let weak: [bool; 4] = [0, 1, 2, 3].map(|g| st[g].2 < WEAK_PEAK || st[g].1 < MIN_STRONG);
    if weak.iter().any(|&w| w) {
        // Best fallback group per free vertex (no order bias between groups); the weight is a
        // pure function of the position, so duplicated vertices pick the same group.
        let mut best = vec![(0.0f32, 0u8); maxv];
        let fb_parts = flagged.iter().map(|p| (*p, true)).chain(extra.iter().map(|p| (*p, false)));
        for ((_idx, b, n), is_flagged) in fb_parts {
            if is_flagged && n < MIN_PART_VERTS { continue; }
            if !is_flagged && n < MIN_GLASS_VERTS { continue; }
            if b >= maxv || b + n > maxv { continue; }
            for v in b..b + n {
                if vwt[v] > 1e-4 { continue; }
                let p = basepos[v];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
                for g in 0..4 {
                    if !weak[g] { continue; }
                    let fw = fallback_weight(p, g, cx, cy, hx, hy, &zq);
                    if fw > best[v].0 { best[v] = (fw, g as u8); }
                }
            }
        }
        for v in 0..maxv {
            let (fw, g) = best[v];
            if fw > 0.02 && vwt[v] <= 1e-4 && (g as usize) < 4 {
                let p = basepos[v];
                let g = g as usize;
                vwt[v] = fw;
                vgrp[v] = g as u8;
                vtgt[v] = GROUP_TARGET[g];
                vdir[v] = fallback_dir(p, g, cx, cy, hx, hy);
                fallback_n[g] += 1;
            }
        }
        st = group_stats(&vwt, &vgrp);
    }
    // Geometry-aware pass: turn each vertex's direction towards the car's actual outward surface
    // normal at that point (convex-envelope support normals blended with the region's canonical
    // axis). Runs before gain/calibration so the per-car gain targets the final weights.
    let geom_dev = geometry_refine(basepos, flagged, extra, cx, cy, hx, hy, zmin, lz, &mut vwt, &mut vdir, &mut vgrp);
    st = group_stats(&vwt, &vgrp);

    let mut gain = [1.0f32; 4];
    for g in 0..4 {
        let pk = st[g].2;
        if pk > 0.02 && pk < 0.95 {
            let gn = (1.0 / pk).min(MAX_GAIN);
            if gn > 1.0001 {
                for v in 0..maxv {
                    if vgrp[v] as usize == g && vwt[v] > 1e-4 {
                        vwt[v] = (vwt[v] * gn).min(1.0);
                    }
                }
                gain[g] = gn;
            }
        }
    }
    st = group_stats(&vwt, &vgrp);

    let mut calib = [GroupCalib::default(); 4];
    for g in 0..4 {
        let absent = st[g].0 == 0 || st[g].2 < ABSENT_PEAK;
        calib[g] = GroupCalib {
            n: st[g].0,
            strong: st[g].1,
            peak_w: st[g].2,
            gain: gain[g],
            peak_mm: st[g].2 * GROUP_TARGET[g] * 1000.0,
            fallback: fallback_n[g],
            absent,
            reroute: -1,
        };
    }
    for g in 0..4 {
        if calib[g].absent {
            let mut target = -1i8;
            for &t in &REROUTE_PREF[g] {
                if !calib[t].absent { target = t as i8; break; }
            }
            if target < 0 {
                for t in 0..4 { if t != g && !calib[t].absent { target = t as i8; break; } }
            }
            calib[g].reroute = target;
        }
    }

    let mut nz = 0usize;
    for &w in &vwt { if w > 1e-4 { nz += 1; } }
    let mut active_parts = 0usize;
    for &(_idx, b, n) in flagged.iter().chain(extra.iter()) {
        if b >= maxv || b + n > maxv { continue; }
        if (b..b + n).any(|v| vwt[v] > 1e-4) { active_parts += 1; }
    }
    Some(WeightPlan {
        vwt, vdir, vtgt, vgrp, nz, active_parts, rigid_n, mismatch, nv,
        bbox: [cx - hx, cx + hx, cy - hy, cy + hy, zmin, zmax],
        calib, geom_dev,
    })
}

/// Bounding box of finite flagged vertices (used to validate the bind-pose array).
fn cloud_bbox(pos: &[[f32; 3]], flagged: &[(usize, usize, usize)]) -> Option<([f32; 3], [f32; 3])> {
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    let mut n = 0usize;
    for &(_idx, b, cnt) in flagged {
        if b >= pos.len() || b + cnt > pos.len() { continue; }
        for v in b..b + cnt {
            let p = pos[v];
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
            for k in 0..3 {
                if p[k] < mn[k] { mn[k] = p[k]; }
                if p[k] > mx[k] { mx[k] = p[k]; }
            }
            n += 1;
        }
    }
    if n < 16 { None } else { Some((mn, mx)) }
}

/// The bind-pose vertex array must describe the same car as the working vertices (damage can shift
/// some vertices, so allow a generous ratio/centre range; this rejects a wrong pointer/layout).
fn bind_plausible(bind: &[[f32; 3]], work: &[[f32; 3]], flagged: &[(usize, usize, usize)]) -> bool {
    let Some((bmin, bmax)) = cloud_bbox(bind, flagged) else { return false; };
    let Some((wmin, wmax)) = cloud_bbox(work, flagged) else { return false; };
    for k in 0..3 {
        let bs = bmax[k] - bmin[k];
        let ws = wmax[k] - wmin[k];
        if !bs.is_finite() || !ws.is_finite() { return false; }
        if ws > 0.05 && (bs / ws < 0.5 || bs / ws > 2.0) { return false; }
        let bc = 0.5 * (bmax[k] + bmin[k]);
        let wc = 0.5 * (wmax[k] + wmin[k]);
        if (bc - wc).abs() > 2.0 { return false; }
    }
    true
}

/// One-time (per activation) shape precompute.
/// The container parts are big mesh chunks that overlap and duplicate each other's vertices (p0 = the
/// whole body shell; p29/30/32/33/34/35/37/38 duplicate p0's side vertices, and the front/rear slabs
/// share the B-pillar vertices), so the weight is a pure function of the vertex position in the car's
/// local space: every copy of the same point gets exactly the same displacement and the seams stay
/// welded. Edges / attachment points stay fixed; only panel interiors flex. Four response groups get
/// their own modal oscillator (different natural frequency and damping, driven by different parts of
/// the bass signal — see dent_after_solve):
///   0 roof            middle of the roof, upper shell, centre width       vertical  20 mm at 100%
///   1 bonnet / boot   front / rear upper panels, centre, edges fixed      vertical  12 mm
///   2 doors / wings   outer skin (|x| > 0.32 hx), between the arches      X in/out  16 mm
///   3 bumpers / sills front / rear faces, mounting edge and corners fixed Y in/out   8 mm
/// Marks flagged parts whose clean game vertices (cur - our last_delta) are displaced from the bind
/// pose beyond the damage thresholds. Such parts are skipped by the bass deformation. When a part
/// becomes damaged, its leftover delta is removed once so the game's geometry stays clean.
unsafe fn refresh_damaged(st: &mut DentState, p140: usize, maxv: usize) {
    if !st.bind_ok {
        if !st.damaged.is_empty() {
            st.damaged.clear();
            crate::log("deform damaged: detection reset (bind pose unavailable)");
        }
        return;
    }
    let mut damaged: Vec<usize> = Vec::new();
    let mut desc = String::new();
    for &(idx, base, cnt) in &st.flagged {
        let mut ds: Vec<f32> = Vec::with_capacity(cnt.min(256));
        let mut mx = 0.0f32;
        for v in base..base + cnt {
            if v >= maxv || v >= st.bind_pos.len() { continue; }
            let cur = read_v3(p140 + v * 0x10);
            let d = st.last_delta[v];
            let x = cur[0] - d[0]; let y = cur[1] - d[1]; let z = cur[2] - d[2];
            if !x.is_finite() || !y.is_finite() || !z.is_finite() { continue; }
            let b = st.bind_pos[v];
            let dist = ((x - b[0]) * (x - b[0]) + (y - b[1]) * (y - b[1]) + (z - b[2]) * (z - b[2])).sqrt();
            if dist > mx { mx = dist; }
            ds.push(dist);
        }
        if ds.is_empty() { continue; }
        ds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = ds[ds.len() / 2];
        let was = st.damaged.iter().any(|&d| d == idx);
        // Hysteresis: a marked part stays marked until it falls clearly below the thresholds.
        let hit = if was { med > DAMAGE_MED_M * 0.8 || mx > DAMAGE_MAX_M * 0.8 } else { med > DAMAGE_MED_M || mx > DAMAGE_MAX_M };
        if hit {
            damaged.push(idx);
            if st.damaged.iter().all(|&d| d != idx) {
                desc.push_str(&format!(" p{}(med {:.1} max {:.1} cm)", idx, med * 100.0, mx * 100.0));
            }
        }
    }
    if st.damaged != damaged {
        for &idx in &damaged {
            if st.damaged.iter().all(|&d| d != idx) {
                if let Some(&(_, base, cnt)) = st.flagged.iter().find(|(i, _, _)| *i == idx) {
                    for v in base..base + cnt {
                        if v >= maxv { break; }
                        let d = st.last_delta[v];
                        if d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0 {
                            let p = p140 + v * 0x10;
                            let cur = read_v3(p);
                            if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() {
                                write_v3(p, [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]]);
                                st.last_delta[v] = [0.0; 3];
                            }
                        }
                    }
                }
            }
        }
        if !desc.is_empty() { st.pending_dmg.push_str(&desc); }
        if st.last_damaged_log.elapsed() >= Duration::from_secs(1) {
            st.last_damaged_log = Instant::now();
            let pend = std::mem::take(&mut st.pending_dmg);
            crate::log(&format!("deform damaged: skip parts{:?}{} (thresholds med {:.1}cm / max {:.1}cm; keep 0.8x)", damaged,
                if pend.is_empty() { String::new() } else { format!(" new:{pend}") }, DAMAGE_MED_M * 100.0, DAMAGE_MAX_M * 100.0));
        }
        st.damaged = damaged;
    }
}

unsafe fn build_weights(st: &mut DentState, p140: usize, maxv: usize, flagged: &[(usize, usize, usize)], _static_n: &usize, mesh: usize) -> bool {
    if maxv == 0 { return false; }
    let mut basepos = vec![[0.0f32; 3]; maxv];
    for i in 0..maxv {
        let cur = read_v3(p140 + i * 0x10);
        let d = st.last_delta[i];
        basepos[i] = [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]];
    }
    static VERTS_CONT: AtomicUsize = AtomicUsize::new(0);
    if VERTS_CONT.load(Ordering::Relaxed) != st.container {
        VERTS_CONT.store(st.container, Ordering::Relaxed);
        let mut vs = String::new();
        for &(idx, b, n) in flagged {
            if n < 12 { continue; }
            vs.push_str(&format!(" | p{idx}:"));
            for v in b..b + n {
                let p = basepos[v];
                vs.push_str(&format!(" {:.2},{:.2},{:.2}", p[0], p[1], p[2]));
            }
        }
        crate::log(&format!("deform verts:{}", vs));
    }
    // Prefer the mesh's bind-pose vertex array (12-byte stride, pointer at mesh+0x40): collision
    // damage changes the working vertices and would otherwise shift the bbox/weights on rebuild.
    let mut src = "work";
    let mut weight_pos = basepos.clone();
    if mesh != 0 && crate::probe::readable(mesh + 0x40, 8) {
        let bp = rq(mesh + 0x40);
        if bp != 0 && crate::probe::readable(bp, maxv * 12) {
            let mut bind = vec![[0.0f32; 3]; maxv];
            let mut ok = true;
            for i in 0..maxv {
                let p = [rf(bp + i * 12), rf(bp + i * 12 + 4), rf(bp + i * 12 + 8)];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { ok = false; break; }
                bind[i] = p;
            }
            if ok && bind_plausible(&bind, &basepos, flagged) {
                weight_pos = bind;
                src = "bind";
            }
        }
    }
    let Some(plan) = compute_weights(&weight_pos, flagged) else { return false; };
    st.vwt = plan.vwt;
    st.vdir = plan.vdir;
    st.vtgt = plan.vtgt;
    st.vgrp = plan.vgrp;
    st.flagged = flagged.to_vec();
    st.groups = plan.active_parts;
    st.static_parts = plan.rigid_n;
    st.calib = plan.calib;
    if let Ok(g) = STATE.lock() {
        st.owner_image = g.image;
        st.owner_veh = g.veh;
        st.owner_c01 = g.c01;
    }
    st.moved_g = [0; 4];
    st.max_g = [0.0; 4];
    st.dead_t = [0.0; 4];
    let [x0, x1, y0, y1, z0, z1] = plan.bbox;
    let mut gs = String::new();
    for g in 0..4 {
        let c = plan.calib[g];
        gs.push_str(&format!(" | {} n={} strong={} max={:.2} gain={:.2} peak={:.1}mm", GROUP_NAMES[g], c.n, c.strong, c.peak_w, c.gain, c.peak_mm));
        if c.fallback > 0 { gs.push_str(&format!(" fb={}", c.fallback)); }
        if c.absent {
            gs.push_str(&format!(" absent->{}", if c.reroute >= 0 { GROUP_NAMES[c.reroute as usize] } else { "none" }));
        }
    }
    st.bind_pos = weight_pos;
    st.bind_ok = src == "bind";
    st.damaged.clear();
    if DAMAGE_SKIP_ON.load(Ordering::Relaxed) {
        refresh_damaged(st, p140, maxv);
        st.last_damage = Instant::now();
        if !st.bind_ok {
            crate::log("deform damaged: detection disabled (bind pose array unavailable, src=work)");
        }
    }
    st.canary.clear();
    if CANARY_ON.load(Ordering::Relaxed) {
        crate::log("deform canary: ON +50 mm z on ALL non-damaged flagged body vertices (diagnostic lift)");
    }
    st.weights_ready = true;
    crate::log(&format!("deform weights: parts {} rigid {} active {} nonzero {}/{} mismatch {} bbox x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}] geom {:?} src={}{}",
        flagged.len(), plan.rigid_n, plan.active_parts, plan.nz, plan.nv, plan.mismatch, x0, x1, y0, y1, z0, z1, plan.geom_dev, src, gs));
    true
}

/// Removes our per-vertex delta from the container's working array (+0x140). Called when the target
/// container changes and on teardown, so an old car never keeps a dent (and the vertices are never
/// stripped twice).
// ---------------------------------------------------------------------------------------------
// Visibility handoff: 0x52A5E00 entry strip + injection after 0x490AE0 (before f4 check),
// delta kept in +0x140 through the render commit, guards around external +0x140 readers.
// ---------------------------------------------------------------------------------------------
const STRIP_TOL_MM: f32 = 0.5;

#[inline]
unsafe fn f4_set_bit0(container: usize) {
    if container != 0 {
        (*( (container + OFF_CONT_F4) as *const AtomicU32)).fetch_or(1, Ordering::AcqRel);
    }
}
#[inline]
unsafe fn f4_clear_bit0(container: usize) {
    if container != 0 {
        (*( (container + OFF_CONT_F4) as *const AtomicU32)).fetch_and(!1, Ordering::AcqRel);
    }
}
#[inline]
unsafe fn f4_clear_bit0_checked(container: usize) {
    if container != 0 && crate::probe::readable(container + OFF_CONT_F4, 4) { f4_clear_bit0(container); }
}

/// Re-read container+0x140 after a game function or before entry strip; only validate with
/// probe::readable when the pointer actually changed (or was not validated yet).
unsafe fn refresh_p140_locked(st: &mut DentState, container: usize) {
    if container == 0 { return; }
    let p = rq(container + OFF_CONT_VERT_WORK);
    if p != st.p140 || !st.p140_ok {
        st.p140 = p;
        let maxv = st.last_delta.len();
        st.p140_ok = p != 0 && maxv > 0 && crate::probe::readable(p, maxv * 0x10);
        if !st.p140_ok { st.layout_ok = false; }
    }
}

/// Remove our applied delta from [st.container+0x140]. A vertex whose value differs from what we
/// wrote (the game changed it) drops its delta instead of being subtracted twice. `keep` keeps the
/// surviving delta records for guard re-apply; entry strip clears them.
unsafe fn strip_locked(st: &mut DentState, keep: bool) -> usize {
    if !st.applied { return 0; }
    st.applied = false;
    let maxv = st.last_delta.len();
    let mut stripped = 0usize;
    let p140 = st.p140;
    if st.p140_ok && p140 != 0 && maxv > 0 {
        for v in 0..maxv {
            let d = st.last_delta[v];
            if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
            let p = p140 + v * 0x10;
            let cur = read_v3(p);
            let w = if v < st.last_written.len() { st.last_written[v] } else { [0.0; 3] };
            if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() && w[0].is_finite() && dist3_mm(&cur, &w) <= STRIP_TOL_MM {
                write_v3(p, [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]]);
                stripped += 1;
            } else {
                STRIP_MIS.fetch_add(1, Ordering::Relaxed);
                st.last_delta[v] = [0.0; 3];
                if v < st.last_written.len() { st.last_written[v] = [0.0; 3]; }
            }
        }
    } else {
        for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
        for d in st.last_written.iter_mut() { *d = [0.0; 3]; }
    }
    if !keep {
        for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
        for d in st.last_written.iter_mut() { *d = [0.0; 3]; }
    }
    stripped
}

unsafe fn reapply_locked(st: &mut DentState) {
    if st.applied { return; }
    let maxv = st.last_delta.len();
    let p140 = st.p140;
    if !st.p140_ok || p140 == 0 || maxv == 0 { PENDING_CONT.store(0, Ordering::Relaxed); return; }
    let mut any = false;
    for v in 0..maxv {
        let d = st.last_delta[v];
        if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
        let p = p140 + v * 0x10;
        let cur = read_v3(p);
        if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() {
            let w = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
            if w[0].is_finite() && w[1].is_finite() && w[2].is_finite() {
                write_v3(p, w);
                if v < st.last_written.len() { st.last_written[v] = w; }
                any = true;
            } else { st.last_delta[v] = [0.0; 3]; }
        } else { st.last_delta[v] = [0.0; 3]; }
    }
    st.applied = any;
    if any { PENDING_CONT.store(st.container, Ordering::Relaxed); } else { PENDING_CONT.store(0, Ordering::Relaxed); }
}

/// Strip the pending delta before a guarded game function and return (stripped, container).
/// Runs on ANY thread and for ANY call of a guarded entry point (like the v1.1.5 guards): the
/// guarded damage/collision/solver/transform functions must never see the bass offset, otherwise
/// they bake it into the persistent part records and the panels drift/tear off.
unsafe fn guard_strip() -> (bool, usize) {
    let mut st = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let active = GUARD_ACTIVE.load(Ordering::SeqCst);
    if active == 0 {
        // Reserve guard activity BEFORE clearing PENDING_CONT, so another thread's fast-path
        // check (PENDING==0 then GUARD_ACTIVE==0) cannot miss the transition and call its game
        // function while our delta is being stripped/re-applied.
        GUARD_ACTIVE.store(1, Ordering::SeqCst);
        if st.applied && st.container != 0 && PENDING_CONT.load(Ordering::SeqCst) == st.container {
            let container = st.container;
            refresh_p140_locked(&mut st, container);
            let _ = strip_locked(&mut st, true);
            PENDING_CONT.store(0, Ordering::SeqCst);
            GUARD_STRIPPED.store(1, Ordering::SeqCst);
        } else {
            GUARD_STRIPPED.store(0, Ordering::SeqCst);
        }
    } else {
        GUARD_ACTIVE.store(active.wrapping_add(1), Ordering::SeqCst);
    }
    (true, st.container)
}

unsafe fn guard_reapply_unlocked(st: &mut DentState) {
    if GUARD_STRIPPED.swap(0, Ordering::SeqCst) == 0 { return; }
    if UPDATE_ACTIVE_CONT.load(Ordering::SeqCst) != 0 {
        // 0x52A5E00 is in the middle of its damage/records/solver work: writing the old delta
        // back now would corrupt that work. Drop the kept delta; the next update injects fresh.
        for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
        for d in st.last_written.iter_mut() { *d = [0.0; 3]; }
        PENDING_CONT.store(0, Ordering::SeqCst);
        return;
    }
    if st.applied || st.container == 0 { return; }
    if !st.last_delta.iter().any(|d| d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0) { return; }
    // Guarded writers may recreate container+0x140; re-read and re-validate the pointer before
    // adding our delta back on top of whatever base the game function produced.
    let container = st.container;
    refresh_p140_locked(st, container);
    reapply_locked(st);
}

unsafe fn guard_call(orig: &AtomicUsize, gid: usize, a: usize, b: usize, c: usize, d: usize) {
    if PENDING_CONT.load(Ordering::SeqCst) == 0 && GUARD_ACTIVE.load(Ordering::SeqCst) == 0
        && ENTRY_WINDOW_CONT.load(Ordering::SeqCst) == 0 && INJECT_ACTIVE.load(Ordering::SeqCst) == 0
        && UPDATE_ACTIVE_CONT.load(Ordering::SeqCst) == 0 && PENDING_CONT.load(Ordering::SeqCst) == 0 {
        // The second PENDING read pairs with the guard-exit order (PENDING restored before
        // GUARD_ACTIVE drops to zero): if a guard just re-applied the delta, we see PENDING != 0.
        let op = orig.load(Ordering::SeqCst);
        if op != 0 {
            let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(op);
            f(a, b, c, d);
        }
        return;
    }
    if gid < 8 { GUARD_HITS[gid].fetch_add(1, Ordering::Relaxed); }
    let owner = OWNER_TID.load(Ordering::Relaxed);
    if owner != 0 && current_tid() != owner { GUARD_OFF_THREAD.fetch_add(1, Ordering::Relaxed); }
    // v1.1.5 semantics: strip whenever our target delta is pending, regardless of the thread or
    // the function's arguments (a guarded entry point may receive the container in another slot).
    let _ = guard_strip();
    let op = orig.load(Ordering::SeqCst);
    if op != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(op);
        f(a, b, c, d);
    }
    let mut st = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let left = GUARD_ACTIVE.load(Ordering::SeqCst).saturating_sub(1);
    if left == 0 {
        guard_reapply_unlocked(&mut st);
    }
    GUARD_ACTIVE.store(left, Ordering::SeqCst);
}

extern "system" fn guard_solve(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_SOLVE, 0, a, b, c, d) } }
extern "system" fn guard_collision(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_COLL, 1, a, b, c, d) } }
extern "system" fn guard_damage_sync(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_SYNC, 2, a, b, c, d) } }
extern "system" fn guard_transform(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_XFORM, 3, a, b, c, d) } }
extern "system" fn guard_snapshot(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_SNAP, 4, a, b, c, d) } }
extern "system" fn guard_defops(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_DEFOPS, 5, a, b, c, d) } }
extern "system" fn guard_damage_sync2(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_SYNC2, 6, a, b, c, d) } }
extern "system" fn guard_owner(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_G_OWNER, 7, a, b, c, d) } }

/// 0x52A5E00 entry (rcx=container): strip the previous frame's delta before the game's damage,
/// pose-fit and 0x490AE0 steps, clear our +0xF4 bit0 (never the game's bit2), then run original.
extern "system" fn entry_hook(container: usize, a2: usize, a3: usize, a4: usize) {
    unsafe {
        if container != 0 && (TARGET_CONT.load(Ordering::Relaxed) == container || PENDING_CONT.load(Ordering::Relaxed) == container) {
            OWNER_TID.store(current_tid(), Ordering::Relaxed);
            UPDATE_ACTIVE_CONT.store(container, Ordering::SeqCst);
            let mut st = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
            if GUARD_ACTIVE.load(Ordering::SeqCst) > 0 {
                // A guarded game call currently owns the clean work array; leave its kept delta
                // alone and make this update's inject site skip (the guard will re-apply).
                SKIP_INJECT_CONT.store(container, Ordering::SeqCst);
                ENTRY_WINDOW_CONT.store(0, Ordering::SeqCst);
            } else if st.container == container || PENDING_CONT.load(Ordering::Relaxed) == container {
                SKIP_INJECT_CONT.store(0, Ordering::Relaxed);
                refresh_p140_locked(&mut st, container);
                let _ = strip_locked(&mut st, false);
                st.applied = false;
                PENDING_CONT.store(0, Ordering::Relaxed);
                ENTRY_WINDOW_CONT.store(container, Ordering::SeqCst);
                f4_clear_bit0_checked(container);
            }
        }
        let op = ORIG_UPD_ENTRY.load(Ordering::SeqCst);
        if op != 0 {
            let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(op);
            f(container, a2, a3, a4);
        }
    }
}

/// Shown at 0x52A5E00+0x1B8 (the `cmp dword [rsi+0xf4],0` instruction) after 0x490AE0 returned:
/// inject the new bass delta into the clean base, set our +0xF4 bit0 when an upload pass is due,
/// then execute the displaced cmp and continue into the game's f4 branch.
extern "system" fn inject_work(container: usize) {
    if container == 0 || container != TARGET_CONT.load(Ordering::Relaxed) { return; }
    OWNER_TID.store(current_tid(), Ordering::Relaxed);
    let _ = std::panic::catch_unwind(|| unsafe { inject_at_update(container) });
}

#[unsafe(naked)]
unsafe extern "system" fn inject_cmp_thunk() {
    core::arch::naked_asm!(
        "sub rsp, 0x20",
        "mov rcx, rsi",
        "call {work}",
        "add rsp, 0x20",
        "lea rax, [rip + {orig}]",
        "jmp qword ptr [rax]",
        work = sym inject_work,
        orig = sym ORIG_UPD_INJECT,
    );
}

/// Runs inside 0x52A5E00 after 0x490AE0 transformed the clean +0x140 (previous delta was stripped
/// at entry). Writes base+nd into +0x140, keeps it through the render commit, and forces one
/// dirty-mask/vtable/copy pass every UPLOAD_MS via +0xF4 bit0.
unsafe fn inject_at_update(container: usize) {
    let mut env = f32::from_bits(ENV_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut punch = f32::from_bits(PUNCH_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut sub = f32::from_bits(SUB_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut kick = f32::from_bits(KICK_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut click = f32::from_bits(CLICK_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut beat = f32::from_bits(BEAT_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut susp_raw = if SUSP_FIX_ON.load(Ordering::Relaxed) { f32::from_bits(SUSP_BITS.load(Ordering::Relaxed)) } else { 0.0 };
    let strn = f32::from_bits(STR_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    if container == 0 { return; }
    INJECT_ACTIVE.fetch_add(1, Ordering::SeqCst);
    let _inj_active = InjectActiveGuard;
    let target = TARGET_CONT.load(Ordering::Relaxed);
    let mut st = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    if UPDATE_ACTIVE_CONT.load(Ordering::SeqCst) == container {
        UPDATE_ACTIVE_CONT.store(0, Ordering::SeqCst);
    }
    if ENTRY_WINDOW_CONT.load(Ordering::SeqCst) == container {
        ENTRY_WINDOW_CONT.store(0, Ordering::SeqCst);
    }
    if SKIP_INJECT_CONT.load(Ordering::SeqCst) == container {
        SKIP_INJECT_CONT.store(0, Ordering::SeqCst);
        return;
    }
    if GUARD_ACTIVE.load(Ordering::SeqCst) > 0 { return; }
    if !(target == container || (st.active && st.container == container)) { return; }
    let last_op = f64::from_bits(LAST_OP_BITS.load(Ordering::Relaxed));
    if crate::beat::now_s() - last_op > 0.15 { env = 0.0; punch = 0.0; sub = 0.0; kick = 0.0; click = 0.0; beat = 0.0; susp_raw = 0.0; }
    if !st.active && env <= 0.0005 && punch <= 0.0005 && sub <= 0.0005 && kick <= 0.0005 && click <= 0.0005 && beat <= 0.0005 && susp_raw.abs() <= 0.0005 { return; }
    st.calls = st.calls.wrapping_add(1);
    let mesh = rq(container + OFF_CONT_MESH);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let f4 = rd(container + OFF_CONT_F4);
    let f8 = rd(container + OFF_CONT_F8);
    let vcount = rd(container + 0x14C);
    let nparts = rd(container + OFF_CONT_PART_COUNT) as usize;
    if mesh == 0 || p140 == 0 || nparts == 0 || nparts > 4096 { PENDING_CONT.store(0, Ordering::Relaxed); return; }
    let parts = rq(mesh + 0x30);
    if parts == 0 { PENDING_CONT.store(0, Ordering::Relaxed); return; }
    let vlimit = (vcount as usize).min(200_000);
    let mut flagged: Vec<(usize, usize, usize)> = Vec::with_capacity(nparts.min(64));
    // Non-flagged visual parts (glass, lights, grille, ...): the deformation solver does not flex
    // them, but the visual suspension heave moves them together with the flagged panels so the
    // body shell does not slide under its own windows/frames.
    let mut extra_parts: Vec<(usize, usize, usize)> = Vec::with_capacity(nparts.min(64));
    let mut static_n = 0usize;
    let mut extra_verts = 0usize;
    let mut maxv = 0usize;
    let mut part_summary = String::new();
    for i in 0..nparts {
        let e = parts + i * 0x16;
        let flags = rb(e);
        let cnt = std::ptr::read_unaligned((e + 4) as *const u16) as usize;
        let base = std::ptr::read_unaligned((e + 6) as *const u16) as usize;
        if i < 8 && !st.dumped {
            if !part_summary.is_empty() { part_summary.push(' '); }
            part_summary.push_str(&format!("p{i}[fl={flags:#x} cnt={cnt} base={base}]"));
        }
        if cnt == 0 || base + cnt > vlimit { continue; }
        // maxv covers every valid part (not only flagged ones): the heave also writes the
        // non-flagged part vertices, and strip/guard/reapply arrays must span them too.
        if base + cnt > maxv { maxv = base + cnt; }
        if flags & 1 != 0 {
            flagged.push((i, base, cnt));
        } else {
            static_n += 1;
            extra_parts.push((i, base, cnt));
            extra_verts += cnt;
        }
    }
    if flagged.is_empty() {
        if !st.dumped {
            st.dumped = true;
            crate::log(&format!("deform hook: cont {container:#x} no flagged parts (nparts {nparts}, f4 {f4}, p140 {p140:#x}, p150 {p150:#x}, vcount {vcount}, mesh {mesh:#x}, parts {parts:#x}, {part_summary})"));
        }
        st.applied = false; PENDING_CONT.store(0, Ordering::Relaxed);
        return;
    }
    if maxv == 0 { PENDING_CONT.store(0, Ordering::Relaxed); return; }
    let relayout = st.container != container || st.last_delta.len() != maxv || st.flagged != flagged;
    if relayout {
        if st.applied { let _ = strip_locked(&mut st, false); }
        st.container = container;
        let p140_ok = crate::probe::readable(p140, maxv * 0x10);
        st.p140 = p140;
        st.p140_ok = p140_ok;
        st.last_delta = vec![[0.0f32; 3]; maxv];
        st.last_written = vec![[0.0f32; 3]; maxv];
        st.applied = false;
        st.committed_delta = false;
        PENDING_CONT.store(0, Ordering::Relaxed);
        st.vwt = vec![0.0f32; maxv];
        st.vdir = vec![[0.0f32; 3]; maxv];
        st.vtgt = vec![0.0f32; maxv];
        st.vgrp = vec![0u8; maxv];
        st.flagged.clear();
        st.weights_ready = false;
        st.active = false;
        st.calib = [GroupCalib::default(); 4];
        st.moved_g = [0; 4];
        st.max_g = [0.0; 4];
        st.dead_t = [0.0; 4];
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.side_dc = 0.0; st.env_slow = 0.0; st.have_time = false;
        st.moved = 0;
        st.dumped = false;
        st.f4_forced = false;
        st.f4_orig = f4;
        st.last_force = None;
        st.layout_ok = crate::probe::readable(parts, nparts * 0x16) && p140_ok;
        let recs = rq(container + OFF_CONT_RECORDS);
        st.recs_ptr = recs;
        st.recs_ok = recs != 0 && crate::probe::readable(recs, nparts * 0x80);
        st.tel_prev.clear();
        st.bind_pos.clear();
        st.canary.clear();
        st.damaged.clear();
        st.bind_ok = false;
        st.last_damage = Instant::now() - Duration::from_secs(99);
        st.last_damaged_log = Instant::now() - Duration::from_secs(99);
        st.pending_dmg.clear();
        st.beat_prev = 0.0; st.beat_phase = 0.0; st.beat_pulse = 0.0;
    } else if st.p140 != p140 || !st.p140_ok {
        st.p140 = p140;
        st.p140_ok = crate::probe::readable(p140, maxv * 0x10);
        if !st.p140_ok { st.layout_ok = false; }
    }
    if !st.layout_ok || !st.p140_ok { PENDING_CONT.store(0, Ordering::Relaxed); return; }
    if !st.dumped {
        st.dumped = true;
        crate::log(&format!("deform hook: cont {container:#x} f4 {f4} f8 {f8} vcount {vcount} nparts {nparts} flagged {} static {} extra_verts {extra_verts} maxv {maxv} p140 {p140:#x} p150 {p150:#x} mesh {mesh:#x} parts {parts:#x} | {part_summary}", flagged.len(), static_n));
    }
    if p150 == 0 {
        let msg = format!("deform hook: cont {container:#x} f4={f4} and p150=0: mask/copy/upload path disabled");
        if st.last_log.elapsed() >= Duration::from_secs(2) && st.last_msg != msg {
            st.last_log = Instant::now(); st.last_msg = msg.clone();
            crate::log(&msg);
        }
        PENDING_CONT.store(0, Ordering::Relaxed);
        return;
    }
    let any_env = env > 0.0005 || punch > 0.0005 || sub > 0.0005 || kick > 0.0005 || click > 0.0005 || beat > 0.0005 || susp_raw.abs() > 0.0005;
    if (st.active || any_env) && !st.weights_ready {
        if !build_weights(&mut st, p140, maxv, &flagged, &static_n, mesh) {
            st.active = false;
            PENDING_CONT.store(0, Ordering::Relaxed);
            return;
        }
    }
    if !st.active && any_env {
        st.active = true;
        st.have_time = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.side_dc = 0.0; st.env_slow = env; st.sub_slow = sub; st.kick_slow = kick;
        st.last_force = None;
    }
    let now = Instant::now();
    if DAMAGE_SKIP_ON.load(Ordering::Relaxed) && st.last_damage.elapsed() >= Duration::from_millis(250) {
        st.last_damage = now;
        refresh_damaged(&mut st, p140, maxv);
    }
    let dt = if st.have_time { now.duration_since(st.last_call).as_secs_f32().clamp(0.0, 0.2) } else { 0.016 };
    st.last_call = now;
    st.have_time = true;
    if BEAT_FIX_ON.load(Ordering::Relaxed) {
        let snap = crate::bass::snapshot();
        let beat_rise = beat > 0.5 && beat > st.beat_prev + 0.05;
        st.beat_prev = beat;
        let mut bph = st.beat_phase;
        let mut bpu = st.beat_pulse;
        let pulse = beat_step(&mut bph, &mut bpu, dt, snap.bpm, snap.conf, if beat_rise { beat } else { 0.0 });
        st.beat_phase = bph;
        st.beat_pulse = bpu;
        beat = beat.max(pulse);
    }
    let susp_z = if susp_raw.is_finite() { susp_raw.clamp(-0.05, 0.05) } else { 0.0 };
    let thr_pct = crate::bass::shake_threshold();
    let thr = (thr_pct.min(99) as f32) / 100.0;
    let thr_on = thr_pct < 100;
    // Deformation uses a softer gate than the shake: it starts at half the configured threshold
    // and reaches full at 100%, so the panels still follow quieter bass and do not flicker on/off
    // when the level crosses a high threshold (the camera/car shake keeps the exact threshold).
    let thr_d = thr * 0.5;
    let gate = |x: f32| -> f32 { if !thr_on { 0.0 } else { ((x - thr_d) / (1.0 - thr_d).max(0.01)).clamp(0.0, 1.0) } };
    let buzz = (crate::bass::shake_buzz() as f32 / 100.0).clamp(0.0, 1.0);
    // One noise gate on the overall level; the raw band envelopes keep their proportions, so a
    // bass line with the same rhythm but a weaker sub band does not drop to zero on some beats.
    let gate_in = env.max(0.75 * kick).max(0.6 * sub).max(0.8 * punch);
    let gate_g = gate(gate_in);
    let env_g = (env * gate_g).clamp(0.0, 1.0);
    let sub_g = (sub * gate_g).clamp(0.0, 1.0);
    let kick_g = (kick * gate_g).clamp(0.0, 1.0);
    let punch_g = (punch * gate_g).clamp(0.0, 1.0);
    let click_g = (click * gate_g).clamp(0.0, 1.0);
    let beat_g = (beat * gate_g).clamp(0.0, 1.0);
    st.env_slow += (env_g - st.env_slow) * (dt * 1.5).min(1.0);
    st.sub_slow += (sub_g - st.sub_slow) * (dt * 1.7).min(1.0);
    st.kick_slow += (kick_g - st.kick_slow) * (dt * 3.0).min(1.0);
    // Transients (high-passed envelopes) make the panels bounce on onsets; the sustained band
    // levels keep a steady deflection while the bass holds, so a long bass note does not fade out
    // once the slow envelope has caught up with it.
    let sub_hp = (sub_g - st.sub_slow) * 1.8;
    let kick_hp = (kick_g - st.kick_slow) * 1.8;
    let slow_drive = (env_g - st.env_slow) * 1.2;
    let mut drive = group_drive(sub_g, kick_g, click_g, punch_g, beat_g, sub_hp, kick_hp, slow_drive, buzz);
    // Doors / wings (group 2) must flex around their flush rest pose: remove the slow (DC) part of
    // the side drive so the modal oscillator rings in and out with the beats.
    if dt > 0.0002 {
        drive[2] = side_drive_ac(drive[2], &mut st.side_dc, dt);
    }
    apply_reroute(&mut drive, &st.calib);
    let fg_on = FG_FIX_ON.load(Ordering::Relaxed) && crate::vise_bridge::fg_loaded();
    let freq = modal_freqs(dt, fg_on);
    let damp = [0.55f32, 0.35, 0.20, 0.12];
    if dt > 0.0002 {
        let n = ((dt / 0.004).ceil() as usize).clamp(1, 64);
        let h = dt / n as f32;
        for g in 0..4 {
            let w0 = 2.0 * std::f32::consts::PI * freq[g];
            let zeta = damp[g];
            let mut x = st.ox[g];
            let mut v = st.ov[g];
            for _ in 0..n {
                let acc = w0 * w0 * (drive[g] - x) - 2.0 * zeta * w0 * v;
                v += acc * h;
                x += v * h;
            }
            st.ox[g] = x.clamp(-1.5, 1.5);
            st.ov[g] = v.clamp(-50.0, 50.0);
        }
    }
    let mut sat = [0.0f32; 4];
    for g in 0..4 { sat[g] = ((1.6 * st.ox[g]).tanh() / 0.9217f32).clamp(-1.0, 1.0); }
    // Slider curve from the geometry build: the old ^1.5 curve made 60% deform only ~42% of
    // the target and 75% ~59%; ^0.75 with a 1.25 gain keeps 60% clearly visible, 75% near full and
    // 100% a bit stronger than the old maximum.
    let strk = strn.powf(0.75) * 1.25;
    let quiet = env_g <= 0.001 && punch_g <= 0.001 && sub_g <= 0.001 && kick_g <= 0.001 && click_g <= 0.001 && beat_g <= 0.001
        && susp_z.abs() <= 0.0005
        && st.ox.iter().all(|x| x.abs() < 0.01) && st.ov.iter().all(|v| v.abs() < 0.02);
    let interval = Duration::from_millis(UPLOAD_MS.load(Ordering::Relaxed).max(1));
    if quiet {
        let mut restored = false;
        if st.committed_delta {
            unsafe { f4_set_bit0(container); }
            st.forces = st.forces.wrapping_add(1);
            restored = true;
            st.committed_delta = false;
        }
        st.active = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.side_dc = 0.0; st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
        st.applied = false; PENDING_CONT.store(0, Ordering::Relaxed);
        for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
        for d in st.last_written.iter_mut() { *d = [0.0; 3]; }
        st.last_force = None;
        if restored { crate::log(&format!("deform hook: restored committed copy (env 0) cont {container:#x}")); }
        if TARGET_CONT.load(Ordering::Relaxed) == container { TARGET_CONT.store(0, Ordering::Relaxed); }
        return;
    }
    let mut moved = 0usize;
    let mut max_a = 0f32;
    let mut dirty_n = 0usize;
    let mut any_delta = false;
    let mut mg = [0u32; 4];
    let mut xg = [0f32; 4];
    for &(idx, base, cnt) in &flagged {
        if st.damaged.contains(&idx) { continue; }
        for v in base..base + cnt {
            if v >= maxv { break; }
            let p = p140 + v * 0x10;
            let cur = read_v3(p);
            if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
            let gg = st.vgrp[v] as usize;
            let a = strk * sat[gg.min(3)] * st.vtgt[v] * st.vwt[v];
            let dir = st.vdir[v];
            let nd = [dir[0] * a, dir[1] * a, dir[2] * a + susp_z];
            let out = [cur[0] + nd[0], cur[1] + nd[1], cur[2] + nd[2]];
            if !out[0].is_finite() || !out[1].is_finite() || !out[2].is_finite() { continue; }
            st.last_delta[v] = nd;
            if v < st.last_written.len() { st.last_written[v] = out; }
            if nd[0] != 0.0 || nd[1] != 0.0 || nd[2] != 0.0 { any_delta = true; }
            write_v3(p, out);
            let m = (nd[0] * nd[0] + nd[1] * nd[1] + nd[2] * nd[2]).sqrt();
            if m > max_a { max_a = m; }
            if m > 0.002 { dirty_n += 1; }
            if a.abs() > 1e-5 {
                moved += 1;
                if gg < 4 {
                    mg[gg] += 1;
                    if m > xg[gg] { xg[gg] = m; }
                }
            }
        }
    }
    // Visual suspension heave on the whole visual body: non-flagged parts (glass, lights, grille,
    // ...) receive the same vertical susp_z as the flagged panels, so the body moves as one piece
    // on its springs instead of only the outer skin sliding over windows and frames.
    // Guard against overlapping part ranges: never write a vertex already handled by the flagged
    // loop or by an earlier extra part (last_delta is zeroed at entry, so a nonzero entry means
    // this vertex was already written in this pass). Damage tracking (deform_damage_skip) applies
    // to flagged parts only; these visual parts are not damage-tracked.
    if susp_z != 0.0 {
        let in_flagged = |v: usize| flagged.iter().any(|&(_, fb, fc)| v >= fb && v < fb + fc);
        let susp_abs = susp_z.abs();
        for &(_idx, base, cnt) in &extra_parts {
            for v in base..base + cnt {
                if v >= maxv { break; }
                if in_flagged(v) { continue; }
                let already = st.last_delta[v];
                if already[0] != 0.0 || already[1] != 0.0 || already[2] != 0.0 { continue; }
                let p = p140 + v * 0x10;
                let cur = read_v3(p);
                if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
                let nd = [0.0f32, 0.0, susp_z];
                let out = [cur[0], cur[1], cur[2] + susp_z];
                if !out[0].is_finite() || !out[1].is_finite() || !out[2].is_finite() { continue; }
                st.last_delta[v] = nd;
                if v < st.last_written.len() { st.last_written[v] = out; }
                any_delta = true;
                write_v3(p, out);
                if susp_abs > max_a { max_a = susp_abs; }
                if susp_abs > 0.002 { dirty_n += 1; }
            }
        }
    }
    st.applied = any_delta;
    if any_delta { PENDING_CONT.store(container, Ordering::Relaxed); } else { PENDING_CONT.store(0, Ordering::Relaxed); }
    let force_now = match st.last_force { None => true, Some(t) => now.duration_since(t) >= interval };
    if force_now {
        st.last_force = Some(now);
        unsafe { f4_set_bit0(container); }
        st.forces = st.forces.wrapping_add(1);
        if any_delta { st.committed_delta = true; }
    }
    for g in 0..4 {
        if mg[g] > st.moved_g[g] { st.moved_g[g] = mg[g]; }
        if xg[g] > st.max_g[g] { st.max_g[g] = xg[g]; }
        let peak_w = st.calib[g].peak_w;
        let absent = st.calib[g].absent;
        if dead_group_step(&mut st.dead_t[g], drive[g], mg[g], strk, peak_w, absent, dt) {
            let mut target = -1i8;
            for &t in &REROUTE_PREF[g] { if !st.calib[t].absent { target = t as i8; break; } }
            if target < 0 { for t in 0..4 { if t != g && !st.calib[t].absent { target = t as i8; break; } } }
            st.calib[g].absent = true;
            st.calib[g].reroute = target;
            st.dead_t[g] = 0.0;
            crate::log(&format!("deform calibrate: group {} moved nothing while driven, rerouted to {}",
                GROUP_NAMES[g], if target >= 0 { GROUP_NAMES[target as usize] } else { "none" }));
        }
    }
    st.moved = moved;
    if st.last_log.elapsed() >= Duration::from_secs(1) {
        let msg = format!("deform hook: cont {container:#x} env {env:.2} sub {sub:.2} kick {kick:.2} click {click:.2} beat {beat:.2} punch {punch:.2} x [{:.2},{:.2},{:.2},{:.2}] sat [{:.2},{:.2},{:.2},{:.2}] str {strn:.2} moved {moved} max_cm {:.2} dirty {dirty_n} groups {} static {} f4 {f4} f8 {f8} calls {} forces {} applied {} applied_cont {:#x} spd {:.2} off_thread {} strip_mis {} ghit [{},{},{},{},{},{},{},{}]",
            st.ox[0], st.ox[1], st.ox[2], st.ox[3], sat[0], sat[1], sat[2], sat[3], max_a * 100.0,
            st.groups, st.static_parts, st.calls, st.forces, st.applied, PENDING_CONT.load(Ordering::Relaxed),
            f32::from_bits(SPD_BITS.load(Ordering::Relaxed)), GUARD_OFF_THREAD.swap(0, Ordering::Relaxed),
            STRIP_MIS.swap(0, Ordering::Relaxed),
            GUARD_HITS[0].swap(0, Ordering::Relaxed), GUARD_HITS[1].swap(0, Ordering::Relaxed),
            GUARD_HITS[2].swap(0, Ordering::Relaxed), GUARD_HITS[3].swap(0, Ordering::Relaxed),
            GUARD_HITS[4].swap(0, Ordering::Relaxed), GUARD_HITS[5].swap(0, Ordering::Relaxed),
            GUARD_HITS[6].swap(0, Ordering::Relaxed), GUARD_HITS[7].swap(0, Ordering::Relaxed));
        if st.last_msg != msg {
            st.last_log = Instant::now(); st.last_msg = msg.clone();
            crate::log(&msg);
        }
        st.calls = 0; st.forces = 0;
        st.moved_g = [0; 4]; st.max_g = [0.0; 4];
    }
    if TELEM_ON.load(Ordering::Relaxed) && st.last_tel.elapsed() >= Duration::from_secs(1) {
        st.last_tel = Instant::now();
        telemetry_step(&mut st, container, nparts, maxv, p140, f4);
    }
}

/// Stop the effect: strip our delta from +0x140 and take back our +0xF4 bit0.
unsafe fn strip_delta(st: &mut DentState) {
    let cont = st.container;
    if cont != 0 && crate::probe::readable(cont + OFF_CONT_VERT_WORK, 8) { refresh_p140_locked(st, cont); }
    let _ = strip_locked(st, false);
    if cont != 0 { unsafe { f4_clear_bit0_checked(cont); } }
    PENDING_CONT.store(0, Ordering::Relaxed);
    for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
    for d in st.last_written.iter_mut() { *d = [0.0; 3]; }
    st.p140 = 0; st.p140_ok = false;
    st.applied = false;
    st.committed_delta = false;
    st.active = false;
    st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.side_dc = 0.0; st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
    st.last_force = None;
    st.f4_forced = false; st.f4_orig = 0;
    st.owner_image = 0; st.owner_veh = 0; st.owner_c01 = 0;
    if TARGET_CONT.load(Ordering::Relaxed) == cont { TARGET_CONT.store(0, Ordering::Relaxed); }
    if ENTRY_WINDOW_CONT.load(Ordering::Relaxed) == cont { ENTRY_WINDOW_CONT.store(0, Ordering::Relaxed); }
    if SKIP_INJECT_CONT.load(Ordering::Relaxed) == cont { SKIP_INJECT_CONT.store(0, Ordering::Relaxed); }
    if UPDATE_ACTIVE_CONT.load(Ordering::Relaxed) == cont { UPDATE_ACTIVE_CONT.store(0, Ordering::Relaxed); }
    GUARD_STRIPPED.store(0, Ordering::SeqCst);
}

fn quat_angle_deg(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let da = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let na = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2] + a[3] * a[3]).sqrt();
    let nb = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2] + b[3] * b[3]).sqrt();
    if na < 1e-6 || nb < 1e-6 { return 0.0; }
    let c = (da.abs() / (na * nb)).clamp(0.0, 1.0);
    2.0 * c.acos().to_degrees()
}

fn dist3_mm(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let dx = a[0] - b[0]; let dy = a[1] - b[1]; let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt() * 1000.0
}

/// Read-only 1 Hz full snapshot (state + every part): called from apply_hook_inner before
/// dent_after_solve, so it runs even when env is zero or no part has flag&1 (e.g. after a repair).
/// Independent of DENT and telemetry; every pointer is validated with probe::readable first.
unsafe fn maybe_full_snapshot(container: usize) {
    if !TELEM_ON.load(Ordering::Relaxed) { return; }
    let now_ms = (crate::beat::now_s() * 1000.0) as u64;
    let last = LAST_FULL_MS.load(Ordering::Relaxed);
    if now_ms < last.saturating_add(1000) { return; }
    if LAST_FULL_MS.compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed).is_err() { return; }
    if container == 0 || !crate::probe::readable(container, 0x160) || !crate::probe::readable(container + 0x290, 0x18) {
        crate::log("deform state: container unreadable");
        return;
    }
    let f70 = rb(container + OFF_CONT_F70);
    let f4 = rd(container + OFF_CONT_F4);
    let f8 = rd(container + OFF_CONT_F8);
    let ops_n = rd(container + 0x294);
    let ops_ptr = rq(container + 0x298);
    let op2a0 = rd(container + 0x2A0);
    let nparts_raw = rd(container + OFF_CONT_PART_COUNT) as usize;
    let vcount = rd(container + 0x14C);
    let mesh = rq(container + OFF_CONT_MESH);
    let recs = rq(container + OFF_CONT_RECORDS);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let nparts_ok = nparts_raw > 0 && nparts_raw <= 4096;
    let recs_ok = nparts_ok && recs != 0 && crate::probe::readable(recs, nparts_raw * 0x80);
    let parts_ptr = if nparts_ok && mesh != 0 && crate::probe::readable(mesh, 0x40) { rq(mesh + 0x30) } else { 0 };
    let parts_ok = nparts_ok && parts_ptr != 0 && crate::probe::readable(parts_ptr, nparts_raw * 0x16);
    crate::log(&format!("deform state: cont {container:#x} f70 {f70:#x} f4 {f4:#x} f8 {f8} 2a0 {op2a0} ops_n {ops_n} ops_ptr {ops_ptr:#x} nparts {nparts_raw} vcount {vcount} recs_ok {recs_ok} recs_ptr {recs:#x} p140 {p140:#x} p150 {p150:#x} mesh {mesh:#x} parts {parts_ptr:#x} parts_ok {parts_ok}"));
    if !parts_ok {
        crate::log("deform parts: unavailable");
        return;
    }
    let mut line = String::with_capacity(2048);
    let cap = nparts_raw.min(128);
    for p in 0..cap {
        let fl = rb(parts_ptr + p * 0x16);
        let mut rec_ok = false;
        let mut abs0 = 0.0f32;
        let mut abs1 = 0.0f32;
        if recs_ok {
            let rec = recs + p * 0x80;
            let x0 = rf(rec + 0x20); let y0 = rf(rec + 0x24); let z0 = rf(rec + 0x28);
            let x1 = rf(rec + 0x60); let y1 = rf(rec + 0x64); let z1 = rf(rec + 0x68);
            abs0 = (x0 * x0 + y0 * y0 + z0 * z0).sqrt() * 1000.0;
            abs1 = (x1 * x1 + y1 * y1 + z1 * z1).sqrt() * 1000.0;
            rec_ok = true;
        }
        if rec_ok {
            line.push_str(&format!(" p{}[fl={:#x} abs0={:.1} abs1={:.1}]", p, fl, abs0, abs1));
        } else {
            line.push_str(&format!(" p{}[fl={:#x}]", p, fl));
        }
    }
    if nparts_raw > cap { line.push_str(&format!(" (+{} more)", nparts_raw - cap)); }
    crate::log(&format!("deform parts:{}", line));
}

/// Read-only 1 Hz telemetry: samples the per-part transform records [cont+0x110] (0x80 bytes/part:
/// +0x20/+0x30 shift+quat written by 0x52A68F0, +0x60/+0x70 written by 0x490AE0), the vertex
/// displacement vs bind for p0, p27..p38 and all flagged parts, raw +0xF4 bits before our force,
/// the [cont+0x70] byte and the 0x490AE0 call-site breakdown. Never writes game memory.
unsafe fn telemetry_step(st: &mut DentState, container: usize, nparts: usize, maxv: usize, p140: usize, f4_in: u32) {
    if container == 0 || !crate::probe::readable(container, 0x160) {
        crate::log("deform tel: container unreadable");
        return;
    }
    let f4_out = rd(container + OFF_CONT_F4);
    let f70 = rb(container + OFF_CONT_F70);
    // Records array pointer: re-read every second; validate before every use.
    let recs_now = rq(container + OFF_CONT_RECORDS);
    let recs_ok = nparts > 0 && nparts <= 4096 && recs_now != 0 && crate::probe::readable(recs_now, nparts * 0x80);
    if recs_now != st.recs_ptr || recs_ok != st.recs_ok {
        st.recs_ptr = recs_now;
        st.recs_ok = recs_ok;
        st.tel_prev.clear();
    }
    let p140_ok = p140 != 0 && maxv > 0 && crate::probe::readable(p140, maxv * 0x10);
    let bind_ok = p140_ok && st.bind_pos.len() >= maxv;
    let c1 = CALL_R1.swap(0, Ordering::Relaxed);
    let c2 = CALL_R2.swap(0, Ordering::Relaxed);
    let c3 = CALL_R3.swap(0, Ordering::Relaxed);
    let co = CALL_RO.swap(0, Ordering::Relaxed);
    let mut parts: Vec<usize> = Vec::with_capacity(32);
    parts.push(0);
    for p in 27..=38usize { if p < nparts { parts.push(p); } }
    for &(idx, _, _) in &st.flagged {
        if idx < nparts && !parts.contains(&idx) && parts.len() < 64 { parts.push(idx); }
    }
    let mut items = String::new();
    let mut cur_prev: Vec<(usize, [f32; 16])> = Vec::with_capacity(parts.len());
    for &p in &parts {
        let mut cur = [0.0f32; 16];
        let mut rec_ok = false;
        if recs_ok && p < nparts && (p + 1) * 0x80 <= nparts * 0x80 {
            let rec = recs_now + p * 0x80;
            rec_ok = true;
            // record layout: rec+0x20/+0x30 = fit from 0x52A68F0 (shift+quat);
            // rec+0x60/+0x70 = fit from 0x490AE0 (shift+quat).
            for k in 0..4 { cur[k] = rf(rec + 0x20 + k * 4); }
            for k in 0..4 { cur[4 + k] = rf(rec + 0x30 + k * 4); }
            for k in 0..4 { cur[8 + k] = rf(rec + 0x60 + k * 4); }
            for k in 0..4 { cur[12 + k] = rf(rec + 0x70 + k * 4); }
        }
        let prev = st.tel_prev.iter().find(|(idx, _)| *idx == p).map(|(_, v)| *v);
        let mut dsh0 = 0.0f32; let mut dsh1 = 0.0f32; let mut dq0 = 0.0f32; let mut dq1 = 0.0f32;
        if rec_ok {
            if let Some(pr) = prev {
                dsh0 = dist3_mm(&[cur[0], cur[1], cur[2]], &[pr[0], pr[1], pr[2]]);
                dsh1 = dist3_mm(&[cur[8], cur[9], cur[10]], &[pr[8], pr[9], pr[10]]);
                dq0 = quat_angle_deg(&[cur[4], cur[5], cur[6], cur[7]], &[pr[4], pr[5], pr[6], pr[7]]);
                dq1 = quat_angle_deg(&[cur[12], cur[13], cur[14], cur[15]], &[pr[12], pr[13], pr[14], pr[15]]);
            }
            cur_prev.push((p, cur));
        }
        // displacement vs bind for this part
        let mut bind_max = 0.0f32; let mut bind_mean = 0.0f32;
        if bind_ok {
            if let Some(&(_idx, base, cnt)) = st.flagged.iter().find(|(idx, _, _)| *idx == p) {
                let mut sum = 0.0f32; let mut n = 0usize;
                for v in base..base + cnt {
                    if v >= maxv || v >= st.bind_pos.len() { break; }
                    let c = read_v3(p140 + v * 0x10);
                    if !c[0].is_finite() || !c[1].is_finite() || !c[2].is_finite() { continue; }
                    let b = st.bind_pos[v];
                    let d = dist3_mm(&c, &b);
                    if d > bind_max { bind_max = d; }
                    sum += d; n += 1;
                }
                if n > 0 { bind_mean = sum / n as f32; }
            }
        }
        let abs0 = (cur[0] * cur[0] + cur[1] * cur[1] + cur[2] * cur[2]).sqrt() * 1000.0;
        let abs1 = (cur[8] * cur[8] + cur[9] * cur[9] + cur[10] * cur[10]).sqrt() * 1000.0;
        let flagged = st.flagged.iter().any(|(idx, _, _)| *idx == p);
        if rec_ok && (dsh0 > 0.05 || dsh1 > 0.05 || dq0 > 0.05 || bind_max > 0.3 || abs0 > 0.3 || abs1 > 0.3 || flagged || (CANARY_ON.load(Ordering::Relaxed) && p == 0)) {
            items.push_str(&format!(" p{}[sh0 {:.2} q0 {:.2} sh1 {:.2} q1 {:.2} abs {:.1}/{:.1}mm bind {:.1}/{:.1}]", p, dsh0, dq0, dsh1, dq1, abs0, abs1, bind_max, bind_mean));
        }
    }
    st.tel_prev = cur_prev;
    if items.is_empty() { items.push_str(" none"); }
    crate::log(&format!("deform tel: recs_ok {} f70 {f70:#x} f4 {f4_in:#x}->{f4_out:#x} calls [fb4:{} e77:{} 46d6:{} oth:{}] rec{}", recs_ok, c1, c2, c3, co, items));
}

unsafe extern "system" fn apply_hook_inner(container: usize, rdx: usize, r8: usize, r9: usize, ret: usize) {
    let t0 = Instant::now();
    let orig = ORIG_APPLY.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(orig);
        f(container, rdx, r8, r9);
    }
    let t1 = Instant::now();
    // Full 1 Hz snapshot is independent of DENT, env and flagged parts; run it before any fast return.
    if container != 0 && (DIAG_CONT.load(Ordering::Relaxed) == container || TARGET_CONT.load(Ordering::Relaxed) == container) {
        let _ = std::panic::catch_unwind(|| maybe_full_snapshot(container));
    }
    // Fast path for every other vehicle's container: no lock, no work while the effect is off.
    if TARGET_CONT.load(Ordering::Relaxed) == 0 { return; }
    let _ = std::panic::catch_unwind(|| inject_at_update(container));
    let t2 = Instant::now();
    HOOK_ORIG_NS.fetch_add((t1 - t0).as_nanos() as u64, Ordering::Relaxed);
    HOOK_DENT_NS.fetch_add((t2 - t1).as_nanos() as u64, Ordering::Relaxed);
    HOOK_N.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(naked)]
unsafe extern "system" fn apply_hook_entry() {
    core::arch::naked_asm!(
        "mov r11, [rsp]",
        "sub rsp, 0x28",
        "mov [rsp + 0x20], r11",
        "call {inner}",
        "add rsp, 0x28",
        "ret",
        inner = sym apply_hook_inner,
    );
}

/// Read-only call-chain counters: 5-6 byte whole-instruction push prefixes keep every site patch atomic.
unsafe fn install_chain(at: &mut usize, image: usize) -> Result<(), String> {
    hook::detour(at, image + 0x52A5B60, &[0x55, 0x41, 0x57, 0x41, 0x56], cnt_52a5b60 as *const () as usize, false, &ORIG_52A5B60, &PATCHES)?;
    hook::detour(at, image + 0x52A68F0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], cnt_52a68f0 as *const () as usize, false, &ORIG_52A68F0, &PATCHES)?;
    hook::detour(at, image + 0x48F230, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], hook_48f230 as *const () as usize, false, &ORIG_48F230, &PATCHES)?;
    hook::detour(at, image + 0x2699360, &[0x55, 0x41, 0x57, 0x41, 0x56], cnt_2699360 as *const () as usize, false, &ORIG_2699360, &PATCHES)?;
    hook::detour(at, image + 0x1DC1FD0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], cnt_1dc1fd0 as *const () as usize, false, &ORIG_1DC1FD0, &PATCHES)?;
    hook::detour(at, image + 0x491EC0, &[0x55, 0x41, 0x57, 0x41, 0x56], cnt_491ec0 as *const () as usize, false, &ORIG_491EC0, &PATCHES)?;
    hook::detour(at, image + 0x52A7BD0, &[0x55, 0x41, 0x57, 0x41, 0x56], cnt_52a7bd0 as *const () as usize, false, &ORIG_52A7BD0, &PATCHES)?;
    hook::detour(at, image + 0x48FF70, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], cnt_48ff70 as *const () as usize, false, &ORIG_48FF70, &PATCHES)?;
    hook::detour(at, image + 0x2EB40, &[0x55, 0x41, 0x57, 0x41, 0x56], cnt_2eb40 as *const () as usize, false, &ORIG_2EB40, &PATCHES)?;
    hook::detour(at, image + 0x48EC60, &[0x56, 0x48, 0x83, 0xEC, 0x20], cnt_48ec60 as *const () as usize, false, &ORIG_48EC60, &PATCHES)?;
    Ok(())
}

/// Install the 0x490AE0 entry detour (5-byte atomic push prefix) plus the read-only chain counters.
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    IMAGE_BASE.store(image, Ordering::SeqCst);
    if let Ok(mut p) = PATCHES.lock() { p.clear(); }
    chain_reset();
    PENDING_CONT.store(0, Ordering::Relaxed);
    OWNER_TID.store(0, Ordering::Relaxed);
    GUARD_OFF_THREAD.store(0, Ordering::Relaxed);
    STRIP_MIS.store(0, Ordering::Relaxed);
    GUARD_ACTIVE.store(0, Ordering::SeqCst);
    GUARD_STRIPPED.store(0, Ordering::SeqCst);
    SKIP_INJECT_CONT.store(0, Ordering::SeqCst);
    ENTRY_WINDOW_CONT.store(0, Ordering::SeqCst);
    INJECT_ACTIVE.store(0, Ordering::SeqCst);
    UPDATE_ACTIVE_CONT.store(0, Ordering::SeqCst);
    let mut at = hook::near_page(image).ok_or("no free page near image")?;
    let res = (|| -> Result<(), String> {
        // Entry of 0x52A5E00 (short atomic push prefix; the displaced bytes stay in the trampoline).
        hook::detour(&mut at, image + 0x52A5E00,
            &[0x55, 0x41, 0x57, 0x41, 0x56],
            entry_hook as *const () as usize, false, &ORIG_UPD_ENTRY, &PATCHES)?;
        // Guards for external +0x140 readers/writers. Optional: a mismatch is logged, not fatal.
        let guards: [(&str, usize, &[u8], usize, &AtomicUsize); 8] = [
            ("0x54F43F0", 0x54F43F0, &[0x55, 0x41, 0x57, 0x41, 0x56], guard_solve as *const () as usize, &ORIG_G_SOLVE),
            ("0x238170", 0x238170, &[0x55, 0x41, 0x57, 0x41, 0x56], guard_collision as *const () as usize, &ORIG_G_COLL),
            ("0x1C850F0", 0x1C850F0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], guard_damage_sync as *const () as usize, &ORIG_G_SYNC),
            ("0x5239BD0", 0x5239BD0, &[0x55, 0x41, 0x57, 0x41, 0x56], guard_transform as *const () as usize, &ORIG_G_XFORM),
            ("0x10A2CF0", 0x10A2CF0, &[0x41, 0x57, 0x41, 0x56, 0x56], guard_snapshot as *const () as usize, &ORIG_G_SNAP),
            ("0x48EC60", 0x48EC60, &[0x56, 0x48, 0x83, 0xEC, 0x20], guard_defops as *const () as usize, &ORIG_G_DEFOPS),
            // v1.1.5 guarded 0x1C84EA0 as the damage sync; keep both it and the inner 0x1C850F0.
            ("0x1C84EA0", 0x1C84EA0, &[0x41, 0x57, 0x41, 0x56, 0x56], guard_damage_sync2 as *const () as usize, &ORIG_G_SYNC2),
            // Owner follow-up update that also touches +0x140 on some vehicles/frames.
            ("0x2EB40", 0x2EB40, &[0x55, 0x41, 0x57, 0x41, 0x56], guard_owner as *const () as usize, &ORIG_G_OWNER),
        ];
        let mut guards_ok = 0u32;
        for (name, rva, pro, f, orig) in guards {
            match hook::detour(&mut at, image + rva, pro, f, false, orig, &PATCHES) {
                Ok(_) => guards_ok += 1,
                Err(e) => crate::log(&format!("deform: guard hook not installed at {name} ({e})")),
            }
        }
        // Inject site: atomic 7-byte replace of `cmp dword [rsi+0xf4], 0` at 0x52A5FB8; installed
        // last so undo_detours removes it first. The thunk injects the bass delta, then executes
        // the displaced cmp via the trampoline and returns to the f4 branch.
        if let Err(e) = hook::detour(&mut at, image + 0x52A5FB8,
            &[0x83, 0xBE, 0xF4, 0x00, 0x00, 0x00, 0x00],
            inject_cmp_thunk as *const () as usize, false, &ORIG_UPD_INJECT, &PATCHES) {
            let n = hook::undo_detours(&PATCHES);
            crate::log(&format!("deform: inject hook failed ({e}); rolled back {n} hook(s)"));
            return Err(e);
        }
        crate::log(&format!("deform: visibility handoff installed (0x52A5E00 entry + 0x52A5FB8 inject), +0x140 guards: {guards_ok}/8"));
        Ok(())
    })();
    if let Err(e) = res {
        let n = hook::undo_detours(&PATCHES);
        if INSTALLED.swap(false, Ordering::SeqCst) { }
        crate::log(&format!("deform: hook install failed ({e}); rolled back {n} hook(s)"));
        return Err(e);
    }
    let up = crate::source::config_num("deform_upload_ms").filter(|v| v.is_finite() && *v >= 1.0).unwrap_or(40.0) as u64;
    UPLOAD_MS.store(up.clamp(1, 1000), Ordering::Relaxed);
    let fg_fix = crate::source::config_bool("deform_fg_fix", false);
    let beat_fix = crate::source::config_bool("deform_beat_fix", false);
    let susp_fix = crate::source::config_bool("deform_susp", true);
    let ensure_cont = crate::source::config_bool("deform_ensure_container", true);
    let canary = crate::source::config_bool("deform_canary", false);
    let telem = crate::source::config_bool("deform_telemetry", true);
    let dmg_skip = crate::source::config_bool("deform_damage_skip", false);
    FG_FIX_ON.store(fg_fix, Ordering::Relaxed);
    BEAT_FIX_ON.store(beat_fix, Ordering::Relaxed);
    SUSP_FIX_ON.store(susp_fix, Ordering::Relaxed);
    ENSURE_CONT_ON.store(ensure_cont, Ordering::Relaxed);
    CANARY_ON.store(canary, Ordering::Relaxed);
    TELEM_ON.store(telem, Ordering::Relaxed);
    DAMAGE_SKIP_ON.store(dmg_skip, Ordering::Relaxed);
    INSTALLED.store(true, Ordering::SeqCst);
    crate::log(&format!("deform: visibility pipeline active at 0x52A5E00 entry / 0x52A5FB8 inject (upload every {up} ms; flags fg={fg_fix} beat={beat_fix} susp={susp_fix} ensure_cont={ensure_cont} canary={canary} telemetry={telem} damage_skip={dmg_skip})"));
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    ENV_BITS.store(0, Ordering::Relaxed);
    SUSP_BITS.store(0, Ordering::Relaxed);
    SPD_BITS.store(0, Ordering::Relaxed);
    if let Ok(mut st) = DENT.lock() { unsafe { strip_delta(&mut st); } }
    let n = unsafe { hook::undo_detours(&PATCHES) };
    chain_reset();
    PENDING_CONT.store(0, Ordering::Relaxed);
    OWNER_TID.store(0, Ordering::Relaxed);
    GUARD_ACTIVE.store(0, Ordering::SeqCst);
    GUARD_STRIPPED.store(0, Ordering::SeqCst);
    SKIP_INJECT_CONT.store(0, Ordering::SeqCst);
    ENTRY_WINDOW_CONT.store(0, Ordering::SeqCst);
    INJECT_ACTIVE.store(0, Ordering::SeqCst);
    UPDATE_ACTIVE_CONT.store(0, Ordering::SeqCst);
    crate::log(&format!("deform: visibility hooks removed ({n})"));
}

// ---------------------------------------------------------------------------------------------
// Diagnostics (read-only)
// ---------------------------------------------------------------------------------------------

/// Read-only dump of C01 / container / deform ops / G15 damage (called by Lua).
pub fn debug_log() {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = current_vehicle(image);
    if veh == 0 { crate::log("deform data: no vehicle"); return; }
    unsafe {
        let ecs = if crate::probe::readable(veh + OFF_C01_ECS, 4) { rd(veh + OFF_C01_ECS) } else { 0 };
        let (c01_ok, c01) = if ecs != 0 {
            let c01_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_C01_GET);
            let p = c01_get(ecs);
            (p != 0 && crate::probe::readable(p + 0x278, 0x30), p)
        } else { (false, 0) };
        let cont = if c01_ok { resolve_container(image, c01).unwrap_or(0) } else { 0 };
        let mut chain = String::new();
        if c01_ok && crate::probe::readable(c01 + 8, 8) {
            let tagged = rq(c01 + 8);
            let v = tagged & !0xF;
            let ecs2 = if v != 0 && crate::probe::readable(v + OFF_C01_ECS, 4) { rd(v + OFF_C01_ECS) } else { 0 };
            let comp = if ecs2 != 0 {
                let resolve: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_RESOLVE);
                resolve(ecs2)
            } else { 0 };
            let x = if comp != 0 && crate::probe::readable(comp + 0x18, 8) { rq(comp + 0x18) } else { 0 };
            let frag = if x != 0 && crate::probe::readable(x + 0x170, 8) { rq(x + 0x170) } else { 0 };
            let c = if frag != 0 && crate::probe::readable(frag + 0x118, 8) { rq(frag + 0x118) } else { 0 };
            let cscale = if c != 0 && crate::probe::readable(c + OFF_CONT_SCALE, 4) { rf(c + OFF_CONT_SCALE) } else { -1.0 };
            chain = format!(" chain=[tagged {tagged:#x} v {v:#x} ecs {ecs2:#x} comp {comp:#x} x {x:#x} frag {frag:#x} c {c:#x} cscale {cscale:.2}]");
        }
        let mut s = format!("deform data: veh {veh:#x} ecs {ecs:#x} c01 {c01:#x} ok {c01_ok} cont {cont:#x}{chain}");
        if c01_ok {
            s.push_str(&format!(" dmgEn={} dmgMode={} scale={:.3} f298={:#x} defDis={:#x} ev={}/{}",
                rb(c01 + 0x278), rb(c01 + 0x279), rf(c01 + OFF_C01_DEFORM_SCALE),
                rd(c01 + 0x298) & 0xff, rd(c01 + 0x584), rd(c01 + 0x3BC), rd(c01 + 0x3B8)));
        }
        if cont != 0 && crate::probe::readable(cont + OFF_CONT_SCALE, 4) {
            let states = rq(cont + OFF_CONT_STATES);
            let geom = rq(cont + 0xE0);
            let mesh = rq(cont + OFF_CONT_MESH);
            let (active, m18, m28) = if geom != 0 && crate::probe::readable(geom + 8, 0x28) {
                (std::ptr::read_unaligned((geom + 8) as *const u16), rq(geom + 0x18), rq(geom + 0x28))
            } else { (0, 0, 0) };
            let op_count = rd(cont + OFF_CONT_OP_COUNT);
            let op_cap = rd(cont + 0x290);
            let ops = rq(cont + OFF_CONT_OP_ARRAY);
            let mut st = String::new();
            for idx in [5usize, 7usize, 0usize] {
                if states != 0 && crate::probe::readable(states + idx, 1) { st.push_str(&format!(" {idx}:{:#x}", rb(states + idx))); }
            }
            let p140 = if crate::probe::readable(cont + OFF_CONT_VERT_WORK, 0x14) { rq(cont + OFF_CONT_VERT_WORK) } else { 0 };
            let p150 = if crate::probe::readable(cont + OFF_CONT_VERT_WORK, 0x14) { rq(cont + OFF_CONT_VERT_DONE) } else { 0 };
            let f4 = if crate::probe::readable(cont + OFF_CONT_F4, 4) { rd(cont + OFF_CONT_F4) } else { 0xFFFFFFFF };
            let vcount = if crate::probe::readable(cont + 0x14C, 4) { rd(cont + 0x14C) } else { 0 };
            let f70 = if crate::probe::readable(cont + OFF_CONT_F70, 1) { rb(cont + OFF_CONT_F70) } else { 0 };
            let recs = if crate::probe::readable(cont + OFF_CONT_RECORDS, 8) { rq(cont + OFF_CONT_RECORDS) } else { 0 };
            s.push_str(&format!(" parts={} states=[{}] contScale={:.3} mesh={:#x} geom={:#x} activePart={} m18={:#x} m28={:#x} ops={}/{} opsPtr={:#x} f4={:#x} f70={:#x} recs={:#x} vcount={} p140={:#x} p150={:#x}",
                rd(cont + OFF_CONT_PART_COUNT), st, rf(cont + OFF_CONT_SCALE), mesh, geom, active, m18, m28, op_count, op_cap, ops, f4, f70, recs, vcount, p140, p150));
            if ops != 0 && op_count > 0 && crate::probe::readable(ops, (op_count as usize).min(8) * 0xE0) {
                for i in 0..(op_count as usize).min(8) {
                    let op = ops + i * 0xE0;
                    let key = std::ptr::read_unaligned(op as *const u16);
                    let part = std::ptr::read_unaligned((op + 2) as *const u16);
                    let f = |off: usize| f32::from_bits(rd(op + off));
                    s.push_str(&format!(" | op{i}: key={key} part={part} min=({:.1},{:.1},{:.1}) max=({:.1},{:.1},{:.1}) c0={} c4={} c8={} cc={} d0={:.3} d4={:.3}",
                        f(0x10), f(0x14), f(0x18), f(0x20), f(0x24), f(0x28),
                        rd(op + 0xC0) as i32, rd(op + 0xC4) as i32, rd(op + 0xC8) as i32, rd(op + 0xCC) as i32,
                        f(0xD0), f(0xD4)));
                }
            }
        }
        let g15_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_G15_GET);
        let g15 = if ecs != 0 { g15_get(ecs) } else { 0 };
        if g15 != 0 && crate::probe::readable(g15 + 0x14C, 8) {
            let cnt = rd(g15 + 0x14C);
            let arr = rq(g15 + 0x150);
            let perm = if crate::probe::readable(g15 + 0x2A4, 4) { rf(g15 + 0x2A4) } else { -1.0 };
            let dmg_level = if crate::probe::readable(g15 + 0x6C, 4) { rd(g15 + 0x6C) } else { 0 };
            let flags = if crate::probe::readable(g15 + 0x2B0, 1) { rb(g15 + 0x2B0) } else { 0 };
            let mut damaged = 0;
            let mut dmg_list = String::new();
            if arr != 0 {
                for i in 0..(cnt as usize).min(128) {
                    let rec = arr + i * 0x20;
                    if !crate::probe::readable(rec + 0x10, 4) { continue; }
                    let raw = rf(rec + 0x10);
                    if raw > 1e-4 {
                        damaged += 1;
                        if damaged <= 12 {
                            let pp = rq(rec);
                            let id = if pp != 0 && crate::probe::readable(pp, 4) { rd(pp) } else { 0 };
                            let p2 = if pp != 0 && crate::probe::readable(pp + 0x10, 8) { rq(pp + 0x10) } else { 0 };
                            let max = if p2 != 0 && crate::probe::readable(p2 + 8, 4) { rf(p2 + 8) } else { 0.0 };
                            dmg_list.push_str(&format!(" {}:{:#x}/{:.3}/{:.1}", i, id, raw, max));
                        }
                    }
                }
            }
            s.push_str(&format!(" | g15 count={cnt} perm={perm:.3} dmgLevel={dmg_level} flags={flags:#x} damaged={damaged}[{}]", dmg_list));
        }
        static LAST: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
        if let Ok(mut last) = LAST.lock() {
            if *last == s { return; }
            *last = s.clone();
        }
        crate::log(&s);
    }
}

/// Read-only probe: log C01/container chain, part states and ops count.
pub fn probe() {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = current_vehicle(image);
    if veh == 0 { crate::log("deform probe: no vehicle"); return; }
    unsafe {
        let (ecs, c01) = match c01_of(image, veh) { Some(v) => v, None => { crate::log(&format!("deform probe: C01 unresolved veh {veh:#x}")); return; } };
        let cont = match resolve_container(image, c01) { Some(c) => c, None => { crate::log(&format!("deform probe: container unresolved veh {veh:#x} c01 {c01:#x} ecs {ecs:#x}")); return; } };
        let (parts, ids, cont_count) = body_parts(image, ecs, cont);
        let states = rq(cont + OFF_CONT_STATES);
        let mut st = String::new();
        for (k, &idx) in parts.iter().enumerate() {
            let b = if states != 0 && crate::probe::readable(states + idx, 1) { rb(states + idx) } else { 0 };
            st.push_str(&format!(" idx{}={:#x}/state{:#x}", idx, ids.get(k).copied().unwrap_or(0), b));
        }
        crate::log(&format!(
            "deform probe: veh {veh:#x} ecs {ecs:#x} c01 {c01:#x} cont {cont:#x} scale {:.3} contScale {:.3} partCount {} g15body {}{} ops {}/{}",
            rf(c01 + OFF_C01_DEFORM_SCALE), rf(cont + OFF_CONT_SCALE), cont_count, parts.len(), st,
            rd(cont + OFF_CONT_OP_COUNT), rd(cont + OFF_CONT_OP_ARRAY)
        ));
    }
}

/// True while the C01 object still belongs to the same ECS entity.
unsafe fn still_same_c01(image: usize, c01: usize) -> bool {
    if image == 0 || c01 == 0 || !crate::probe::readable(c01 + 8, 8) || !crate::probe::readable(c01 + OFF_C01_DEFORM_SCALE, 4) { return false; }
    let ecs = ecs_of_c01(c01);
    if ecs == 0 { return false; }
    let c01_get: unsafe extern "system" fn(u32) -> usize = std::mem::transmute(image + FN_C01_GET);
    c01_get(ecs) == c01
}

pub fn restore(reason: &str) {
    // Stop feeding the vertex hook and strip our live delta + bit0 now (safe for car switch/off).
    ENV_BITS.store(0, Ordering::Relaxed);
    if let Ok(mut d) = DENT.lock() { unsafe { strip_delta(&mut d); } }
    let (image, c01, was_active) = match STATE.lock() {
        Ok(mut st) => {
            let was = st.active;
            let data = (st.image, st.c01, was);
            st.active = false;
            st.applied_scale = 1.0;
            data
        }
        Err(_) => return,
    };
    if !was_active || image == 0 { return; }
    unsafe {
        if !still_same_c01(image, c01) {
            crate::log(&format!("deform op: release ({reason}, vehicle/c01 changed)"));
            return;
        }
        crate::log(&format!("deform op: release ({reason})"));
    }
}

/// Vehicle/container chain cached for op_cmd: (veh, c01, container). Resolving it costs ~8 VirtualQuery
/// calls, and VirtualQuery is milliseconds slow in this process — never resolve it on the 20 Hz path.
static CHAIN: LazyLock<Mutex<(usize, usize, usize)>> = LazyLock::new(|| Mutex::new((0, 0, 0)));
static LAST_OP_BITS: AtomicU64 = AtomicU64::new(0);
/// Rate limit for expensive C01/container resolution (several VirtualQuery calls): at most once
/// per second per vehicle while the container is unavailable.
static RESOLVE_TRY: LazyLock<Mutex<(usize, Instant)>> = LazyLock::new(|| Mutex::new((0, Instant::now() - Duration::from_secs(99))));

fn may_resolve(veh: usize, now: Instant) -> bool {
    let mut g = match RESOLVE_TRY.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    if g.0 != veh || now.duration_since(g.1) >= Duration::from_secs(1) {
        *g = (veh, now);
        true
    } else {
        false
    }
}

/// Bass envelope -> vertex hook. Payload: {"cmd":"deform_op","on":true,"env":0..1} or {"cmd":"deform_op","on":false}.
pub fn op_cmd(payload: &str) {
    let t_op = Instant::now();
    let on = crate::vise_bridge::json_get(payload, "on").map(|v| v == "true" || v == "1").unwrap_or(false);
    if !on {
        ENV_BITS.store(0, Ordering::Relaxed);
        PUNCH_BITS.store(0, Ordering::Relaxed);
        SUB_BITS.store(0, Ordering::Relaxed);
        KICK_BITS.store(0, Ordering::Relaxed);
        CLICK_BITS.store(0, Ordering::Relaxed);
        BEAT_BITS.store(0, Ordering::Relaxed);
        SUSP_BITS.store(0, Ordering::Relaxed);
        SPD_BITS.store(0, Ordering::Relaxed);
        LAST_OP_BITS.store(0, Ordering::Relaxed);
        restore("off");
        return;
    }
    LAST_OP_BITS.store(crate::beat::now_s().to_bits(), Ordering::Relaxed);
    let env = crate::vise_bridge::json_get(payload, "env")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    if let Some(s) = crate::vise_bridge::json_get(payload, "str").and_then(|v| v.trim().parse::<f32>().ok()) {
        STR_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    if let Some(s) = crate::vise_bridge::json_get(payload, "punch").and_then(|v| v.trim().parse::<f32>().ok()) {
        PUNCH_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    for (key, slot) in [("sub", &SUB_BITS), ("kick", &KICK_BITS), ("click", &CLICK_BITS), ("beat", &BEAT_BITS)] {
        if let Some(s) = crate::vise_bridge::json_get(payload, key).and_then(|v| v.trim().parse::<f32>().ok()) {
            slot.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }
    let susp = match crate::vise_bridge::json_get(payload, "susp").and_then(|v| v.trim().parse::<f32>().ok()) {
        // A missing/invalid "susp" must clear the slot instead of keeping a stale offset while
        // the packet itself still refreshes LAST_OP_BITS.
        Some(s) if s.is_finite() => s.clamp(-0.05, 0.05).to_bits(),
        _ => 0,
    };
    SUSP_BITS.store(susp, Ordering::Relaxed);
    if let Some(s) = crate::vise_bridge::json_get(payload, "spd").and_then(|v| v.trim().parse::<f32>().ok()) {
        if s.is_finite() { SPD_BITS.store(s.max(0.0).to_bits(), Ordering::Relaxed); }
    }
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let now = Instant::now();
    let veh = current_vehicle(image);
    if veh == 0 { fail_log("deform op: no vehicle"); return; }
    let cached = CHAIN.lock().map(|g| *g).unwrap_or((0, 0, 0));
    let (c01, mut container) = if cached.0 == veh && cached.1 != 0 && cached.2 != 0 {
        (cached.1, cached.2)
    } else {
        if !may_resolve(veh, now) { fail_log(&format!("deform op: resolve backoff veh {veh:#x}")); return; }
        let (_ecs, c01) = match unsafe { c01_of(image, veh) } {
            Some(v) => v,
            None => { fail_log(&format!("deform op: C01 unresolved veh {veh:#x}")); return; }
        };
        let mut container = unsafe { resolve_container(image, c01) }.unwrap_or(0);
        if container == 0 && ENSURE_CONT_ON.load(Ordering::Relaxed) {
            let attempt = match CREATE_TRY.lock() {
                Ok(mut g) => {
                    if g.0 != veh { *g = (veh, 0, Instant::now() - Duration::from_secs(99)); }
                    if g.1 >= 5 && now.duration_since(g.2) >= Duration::from_secs(8) { g.1 = 0; }
                    if g.1 < 5 { g.1 += 1; g.2 = now; g.1 } else { 0 }
                }
                Err(_) => 0,
            };
            if attempt > 0 {
                let (c, diag) = unsafe { try_create_container(image, c01) };
                crate::log(&format!("deform op: container missing, create attempt #{attempt} veh {veh:#x}: {diag}"));
                container = c;
            }
        }
        if let Ok(mut g) = CHAIN.lock() { *g = (veh, c01, container); }
        (c01, container)
    };
    if container == 0 { fail_log("deform op: container unresolved, waiting"); return; }
    let switching = match STATE.lock() {
        Ok(st) => st.active && (st.veh != veh || st.c01 != c01),
        Err(_) => return,
    };
    if switching { restore("vehicle change"); }
    // On arming only: make sure the container is still readable. A stale / not yet initialised
    // container must never be dereferenced (the 1.1.0 crash was rq(container+0x130) = 0xFF..FF -> rb).
    let was_active = STATE.lock().map(|st| st.active).unwrap_or(false);
    if !was_active && !unsafe { crate::probe::readable(container, OFF_CONT_SCALE + 4) } {
        if let Ok(mut g) = CHAIN.lock() { *g = (0, 0, 0); }
        if !may_resolve(veh, now) { fail_log(&format!("deform op: container {container:#x} unreadable (backoff)")); return; }
        let fresh = unsafe { resolve_container(image, c01) }.unwrap_or(0);
        if fresh != 0 && unsafe { crate::probe::readable(fresh, OFF_CONT_SCALE + 4) } {
            container = fresh;
            if let Ok(mut g) = CHAIN.lock() { *g = (veh, c01, fresh); }
        } else {
            fail_log(&format!("deform op: container {container:#x} unreadable, waiting"));
            return;
        }
    }
    let due;
    {
        let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
        if !st.active {
            let scale = unsafe { rf(c01 + OFF_C01_DEFORM_SCALE) };
            st.image = image;
            st.veh = veh;
            st.c01 = c01;
            st.container = container;
            st.saved_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
            st.applied_scale = st.saved_scale;
            st.active = true;
            st.last_log = now - Duration::from_secs(99);
            crate::log(&format!("deform op: armed veh {veh:#x} c01 {c01:#x} cont {container:#x} scale {:.3}", st.saved_scale));
        } else {
            st.container = container;
        }
        st.last_cmd = now;
        due = now.duration_since(st.last_log) >= Duration::from_secs(1);
        if due { st.last_log = now; }
    }
    unsafe {
        // VirtualQuery is milliseconds slow in this process: re-validate the container only on the
        // 1 Hz summary tick, never on the periodic deform_op path (50 Hz while bass plays).
        if due && !crate::probe::readable(container, OFF_CONT_SCALE + 4) {
            crate::log(&format!("deform op: container {container:#x} became unreadable, releasing"));
            if let Ok(mut g) = CHAIN.lock() { *g = (0, 0, 0); }
            if let Ok(mut st) = STATE.lock() { st.active = false; }
            if let Ok(mut d) = DENT.lock() { strip_delta(&mut d); }
            PUNCH_BITS.store(0, Ordering::Relaxed);
            SUB_BITS.store(0, Ordering::Relaxed);
            KICK_BITS.store(0, Ordering::Relaxed);
            CLICK_BITS.store(0, Ordering::Relaxed);
            BEAT_BITS.store(0, Ordering::Relaxed);
            SUSP_BITS.store(0, Ordering::Relaxed);
            ENV_BITS.store(0, Ordering::Relaxed);
            OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
            OP_N.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if due && VT_CONT.load(Ordering::Relaxed) != container && crate::probe::readable(container, 8) {
            let vt = rq(container);
            let f18 = if vt != 0 && crate::probe::readable(vt + 0x18, 8) { rq(vt + 0x18) } else { 0 };
            VT_CONT.store(container, Ordering::Relaxed);
            crate::log(&format!("deform vtable: cont {container:#x} vt {vt:#x} (image+{:#x}) slot18 {f18:#x} (image+{:#x})", vt.wrapping_sub(image), f18.wrapping_sub(image)));
        }
        let prev = TARGET_CONT.swap(container, Ordering::Relaxed);
        if prev != 0 && prev != container { ENV_BITS.store(0, Ordering::Relaxed); }
        TARGET_CONT.store(container, Ordering::Relaxed);
        DIAG_CONT.store(container, Ordering::Relaxed);
        ENV_BITS.store(env.to_bits(), Ordering::Relaxed);
        // NOTE: the game's own deformScale/weight update (0x57272B0) is NOT called any more: the
        // weights it rebuilds are not what moves the vertices (our hook writes them directly) and
        // calling it up to 20x/s cost several FPS while the bass was active.
        if due {
            let states = rq(container + OFF_CONT_STATES);
            let s0 = if states != 0 && crate::probe::readable(states, 1) { rb(states) } else { 0xFF };
            let (ops, f4, vcount) = (rd(container + OFF_CONT_OP_COUNT), rd(container + OFF_CONT_F4), rd(container + 0x14C));
            let op_n = OP_N.swap(0, Ordering::Relaxed).max(1);
            let op_us = OP_NS.swap(0, Ordering::Relaxed) / op_n / 1000;
            crate::log(&format!("deform op: env {:.2} spd {:.2} cont {container:#x} state0 {s0:#x} ops {ops} f4 {f4:#x} vcount {vcount} op_us {op_us} n {}", env, f32::from_bits(SPD_BITS.load(Ordering::Relaxed)), op_n));
            maybe_full_snapshot(container);
        }
    }
    OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
    OP_N.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_part(pos: &mut Vec<[f32; 3]>, parts: &mut Vec<(usize, usize, usize)>, idx: usize, pts: Vec<[f32; 3]>) {
        let base = pos.len();
        let cnt = pts.len();
        pos.extend(pts);
        parts.push((idx, base, cnt));
    }

    /// Synthetic car: shell with a raised cabin top, two side doors, front/rear bumpers and a bonnet.
    fn synth_car(l: f32, w: f32, h: f32, roof_shift: f32, roof_half_y: f32, sparse_roof: bool, with_hood: bool) -> (Vec<[f32; 3]>, Vec<(usize, usize, usize)>) {
        let mut pos = Vec::new();
        let mut parts = Vec::new();
        let mut shell = Vec::new();
        let cy0 = -l * 0.05 + roof_shift;
        for iy in 0..9 {
            let y = -l / 2.0 + l * iy as f32 / 8.0;
            for ix in 0..5 {
                let x = -w * 0.45 + w * 0.9 * ix as f32 / 4.0;
                let in_roof = (y - cy0).abs() < roof_half_y * l;
                if sparse_roof && in_roof && x.abs() > w * 0.25 { continue; }
                let z = if in_roof { h } else { h * 0.62 };
                shell.push([x, y, z]);
            }
        }
        for iy in 0..9 {
            let y = -l / 2.0 + l * iy as f32 / 8.0;
            for z in [0.15 * h, 0.45 * h, 0.75 * h] {
                shell.push([-w / 2.0, y, z]);
                shell.push([w / 2.0, y, z]);
            }
        }
        for z in [0.1 * h, 0.3 * h, 0.55 * h] {
            for x in [-w * 0.35, 0.0, w * 0.35] {
                shell.push([x, l / 2.0, z]);
                shell.push([x, -l / 2.0, z]);
            }
        }
        add_part(&mut pos, &mut parts, 0, shell);
        for (k, side) in [(1usize, -1.0f32), (2, 1.0)] {
            let mut pts = Vec::new();
            for iy in 0..4 {
                let y = -l * 0.30 + l * 0.60 * iy as f32 / 3.0;
                for iz in 0..3 {
                    let z = h * (0.20 + 0.30 * iz as f32);
                    pts.push([side * w * 0.5, y, z]);
                }
            }
            add_part(&mut pos, &mut parts, k, pts);
        }
        for (k, sy) in [(3usize, 1.0f32), (4, -1.0)] {
            let mut pts = Vec::new();
            for ix in 0..4 {
                let x = -w * 0.36 + w * 0.72 * ix as f32 / 3.0;
                for iz in 0..3 {
                    let z = h * (0.05 + 0.12 * iz as f32);
                    pts.push([x, sy * l * 0.48, z]);
                }
            }
            add_part(&mut pos, &mut parts, k, pts);
        }
        if with_hood {
            let mut pts = Vec::new();
            for ix in 0..4 {
                let x = -w * 0.36 + w * 0.72 * ix as f32 / 3.0;
                for iy in 0..3 {
                    let y = l * (0.12 + 0.16 * iy as f32);
                    pts.push([x, y, h * 0.62]);
                }
            }
            add_part(&mut pos, &mut parts, 5, pts);
        }
        (pos, parts)
    }

    #[test]
    fn normal_car_hits_all_group_targets() {
        let (pos, parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, false, true);
        let plan = compute_weights(&pos, &parts).expect("plan");
        assert_eq!(plan.mismatch, 0);
        for g in 0..4 {
            let c = plan.calib[g];
            assert!(!c.absent, "group {g} absent");
            assert!(c.n >= 4, "group {g} n={}", c.n);
            let target = GROUP_TARGET[g] * 1000.0;
            assert!((c.peak_mm - target).abs() < 0.05, "group {g} peak {} vs {}", c.peak_mm, target);
            assert!(c.gain >= 1.0 && c.gain <= MAX_GAIN);
        }
        assert!(plan.nz > 0 && plan.active_parts > 0);
    }

    #[test]
    fn weak_group_is_gained_or_filled_to_target() {
        let (pos, parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, true, true);
        let plan = compute_weights(&pos, &parts).expect("plan");
        assert_eq!(plan.mismatch, 0);
        for g in 0..4 {
            let c = plan.calib[g];
            assert!(!c.absent, "group {g} absent");
            let target = GROUP_TARGET[g] * 1000.0;
            assert!((c.peak_mm - target).abs() < 0.05, "group {g} peak {} vs {}", c.peak_mm, target);
        }
        assert!(plan.calib.iter().any(|c| c.gain > 1.0 || c.fallback > 0));
    }

    #[test]
    fn fallback_weight_peaks_at_top_centre() {
        let zq = [0.0, 0.2, 0.5, 0.55, 0.8, 0.9, 1.0, 1.2];
        let w = fallback_weight([0.0, 0.0, 1.2], 0, 0.0, 0.0, 1.0, 2.0, &zq);
        assert!(w > 0.95, "roof fallback {w}");
        let w2 = fallback_weight([0.0, 2.0, 0.0], 3, 0.0, 0.0, 1.0, 2.0, &zq);
        assert!(w2 > 0.5, "bumper fallback {w2}");
    }

    #[test]
    fn missing_groups_are_absent_and_rerouted() {
        // Sides only: no roof, bonnet/boot or bumpers -> those groups are absent and route to a present one.
        let mut pos = Vec::new();
        let mut parts = Vec::new();
        for (k, side) in [(0usize, -1.0f32), (1, 1.0)] {
            let mut pts = Vec::new();
            for iy in 0..4 {
                for iz in 0..4 {
                    pts.push([side * 0.9, -1.5 + iy as f32, 0.2 + iz as f32 * 0.3]);
                }
            }
            add_part(&mut pos, &mut parts, k, pts);
        }
        let plan = compute_weights(&pos, &parts).expect("plan");
        assert!(plan.calib[2].n > 0);
        for g in [0usize, 1, 3] {
            assert!(plan.calib[g].absent, "group {g} should be absent");
            assert!(plan.calib[g].reroute >= 0, "group {g} has no reroute");
            let t = plan.calib[g].reroute as usize;
            assert!(!plan.calib[t].absent && t != g);
        }
        let mut drive = [1.0, 0.0, 0.0, 0.0];
        let calib = [GroupCalib { absent: true, reroute: 2, ..GroupCalib::default() }, GroupCalib::default(), GroupCalib::default(), GroupCalib::default()];
        apply_reroute(&mut drive, &calib);
        assert_eq!(drive[0], 0.0);
        assert!((drive[2] - 0.75).abs() < 1e-6);
        // Reroute chain: 0 -> 1 -> 2 (1 became absent at runtime): both add to 2, no drive lost.
        let chain = [
            GroupCalib { absent: true, reroute: 1, ..GroupCalib::default() },
            GroupCalib { absent: true, reroute: 2, ..GroupCalib::default() },
            GroupCalib::default(),
            GroupCalib::default(),
        ];
        let mut d2 = [1.0, 0.4, 0.2, 0.0];
        apply_reroute(&mut d2, &chain);
        assert_eq!(d2[0], 0.0);
        assert_eq!(d2[1], 0.0);
        assert!((d2[2] - (0.2 + 0.75 * 1.0 + 0.75 * 0.4)).abs() < 1e-5);
        // All absent: drive is zeroed, no panic.
        let all_absent = [GroupCalib { absent: true, reroute: -1, ..GroupCalib::default() }; 4];
        let mut d3 = [0.5, 0.5, 0.5, 0.5];
        apply_reroute(&mut d3, &all_absent);
        assert_eq!(d3, [0.0; 4]);
    }

    #[test]
    fn dead_group_step_ignores_zero_strength_and_resets() {
        let mut t = 0.0f32;
        // Strength 0 (Deform % = 0): never dead, timer stays 0.
        for _ in 0..100 { assert!(!dead_group_step(&mut t, 1.0, 0, 0.0, 1.0, false, 0.05)); }
        assert_eq!(t, 0.0);
        // Present group with weights, driven, moving nothing: becomes dead after > 2 s.
        let mut t2 = 0.0f32;
        let mut fired = false;
        for _ in 0..50 {
            if dead_group_step(&mut t2, 0.5, 0, 0.7, 1.0, false, 0.05) { fired = true; break; }
        }
        assert!(fired);
        // Any movement resets the timer.
        let mut t3 = 1.9f32;
        assert!(!dead_group_step(&mut t3, 0.5, 3, 0.7, 1.0, false, 0.05));
        assert_eq!(t3, 0.0);
        // Absent group or low peak weight: ignored.
        let mut t4 = 0.0f32;
        for _ in 0..100 { assert!(!dead_group_step(&mut t4, 1.0, 0, 0.7, 0.01, false, 0.05)); }
        assert_eq!(t4, 0.0);
    }

    #[test]
    fn degenerate_and_nan_geometry_is_safe() {
        // 16 identical points: finite, no panic, most groups absent.
        let pos = vec![[0.0f32; 3]; 16];
        let plan = compute_weights(&pos, &[(0, 0, 16)]).expect("plan");
        assert!(plan.vwt.iter().all(|w| w.is_finite()));
        assert_eq!(plan.mismatch, 0);
        // NaN/Inf vertices are skipped; a malformed range is ignored.
        let mut pos2: Vec<[f32; 3]> = (0..40).map(|i| [(i % 5) as f32 * 0.4 - 0.8, (i / 5) as f32 * 0.4 - 1.6, ((i / 7) % 4) as f32 * 0.4]).collect();
        pos2[3] = [f32::NAN, 0.0, 0.0];
        pos2[7] = [f32::INFINITY, 0.0, 0.0];
        let parts = vec![(0usize, 0usize, 40usize), (1, 35, 100)];
        let plan2 = compute_weights(&pos2, &parts).expect("plan2");
        assert!(plan2.vwt.iter().all(|w| w.is_finite()));
        assert_eq!(plan2.mismatch, 0);
        // smoothstep edges: equal and reversed bounds are finite and monotonic in the right direction.
        assert_eq!(smoothstep(1.0, 1.0, 0.5), 0.0);
        assert_eq!(smoothstep(1.0, 1.0, 1.5), 1.0);
        assert!(smoothstep(-0.72, -0.95, -0.95) > smoothstep(-0.72, -0.95, -0.72));
    }

    #[test]
    fn duplicate_vertices_get_identical_weights() {
        let (mut pos, mut parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, false, true);
        let (_, b, n) = parts[0];
        let dup: Vec<[f32; 3]> = pos[b..b + n].to_vec();
        add_part(&mut pos, &mut parts, 6, dup);
        let plan = compute_weights(&pos, &parts).expect("plan");
        assert_eq!(plan.mismatch, 0);
        let (_, b2, n2) = parts[parts.len() - 1];
        for i in 0..n.min(n2) {
            assert_eq!(plan.vwt[b + i], plan.vwt[b2 + i], "weight differs at {i}");
            assert_eq!(plan.vgrp[b + i], plan.vgrp[b2 + i], "group differs at {i}");
            assert_eq!(plan.vtgt[b + i], plan.vtgt[b2 + i], "target differs at {i}");
        }
    }

    #[test]
    fn bind_pose_validation_accepts_damage_and_rejects_junk() {
        let (pos, parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, false, true);
        // Same car shifted/damaged: accepted.
        let mut damaged = pos.clone();
        damaged[3][2] -= 0.5;
        assert!(bind_plausible(&pos, &damaged, &parts));
        // Garbage pointer content (wild scale) rejected.
        let junk: Vec<[f32; 3]> = pos.iter().map(|p| [p[0] * 20.0, p[1], p[2]]).collect();
        assert!(!bind_plausible(&junk, &pos, &parts));
        // Far away cloud rejected.
        let far: Vec<[f32; 3]> = pos.iter().map(|p| [p[0] + 50.0, p[1], p[2]]).collect();
        assert!(!bind_plausible(&far, &pos, &parts));
        // NaN rejected.
        let mut nan = pos.clone();
        nan[0][0] = f32::NAN;
        assert!(!bind_plausible(&nan, &pos, &parts) || cloud_bbox(&nan, &parts).is_some());
    }

    #[test]
    fn envelope_normal_points_outward_and_reports_depth() {
        let mut cloud = Vec::new();
        for x in [-1.0f32, 1.0] { for y in [-2.0f32, 2.0] { for z in [-1.0f32, 1.0] { cloud.push([x, y, z]); } } }
        let dirs = sphere_dirs(160);
        assert_eq!(dirs.len(), 160);
        for u in &dirs {
            let l = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
            assert!((l - 1.0).abs() < 1e-4, "unit dir {u:?}");
        }
        let h: Vec<f32> = dirs.iter().map(|u| cloud.iter().map(|p| u[0] * p[0] + u[1] * p[1] + u[2] * p[2]).fold(f32::NEG_INFINITY, f32::max)).collect();
        let (n_top, d_top) = envelope_normal(&dirs, &h, [0.0, 0.0, 1.0]);
        assert!(n_top[2] > 0.9 && d_top < 0.2, "top n {n_top:?} d {d_top}");
        let (n_rear, d_rear) = envelope_normal(&dirs, &h, [0.0, -2.0, 0.0]);
        assert!(n_rear[1] < -0.9 && d_rear < 0.2, "rear n {n_rear:?} d {d_rear}");
        let (_n_in, d_in) = envelope_normal(&dirs, &h, [0.0, 0.0, 0.0]);
        assert!(d_in > 0.7, "centre depth {d_in}");
    }

    #[test]
    fn geometry_refine_follows_sloped_tail_and_keeps_deep_points() {
        let mut pos = Vec::new();
        let mut parts = Vec::new();
        let mut shell = Vec::new();
        for x in [-1.0f32, 1.0] {
            for &(y, z) in &[(-2.2, -0.4), (-2.2, 0.05), (-0.8, 1.0), (0.5, 1.0), (2.0, 0.3), (2.0, -0.4)] {
                shell.push([x, y, z]);
            }
        }
        for y in [-2.2, -0.8, 0.5, 2.0] { for x in [-0.5, 0.0, 0.5] { shell.push([x, y, -0.4]); } }
        add_part(&mut pos, &mut parts, 0, shell);
        let slope = [[-0.4, -1.5, 0.525], [0.4, -1.5, 0.525], [-0.4, -1.1, 0.80], [0.4, -1.1, 0.80]];
        add_part(&mut pos, &mut parts, 1, slope.to_vec());
        let slope_base = pos.len() - 4;
        pos.push([0.0, 0.0, 0.2]);
        let deep = pos.len() - 1;
        let maxv = pos.len();
        let mut vwt = vec![0.0f32; maxv];
        let mut vdir = vec![[0.0, 0.0, 1.0]; maxv];
        let mut vgrp = vec![1u8; maxv];
        for v in 0..maxv { vwt[v] = 1.0; vdir[v] = up_dir(pos[v][0], -0.1); vgrp[v] = 1; }
        let dev = geometry_refine(&pos, &parts, &[], 0.0, 0.0, 1.0, 2.2, -0.4, 1.4, &mut vwt, &mut vdir, &mut vgrp);
        assert!(dev[1] >= 3, "sloped tail vertices turned: {}", dev[1]);
        for v in slope_base..slope_base + 4 {
            let d = vdir[v];
            assert!(d[1] < -0.3 && d[2] > 0.65, "tail dir {d:?} at {:?}", pos[v]);
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            assert!((l - 1.0).abs() < 1e-4);
        }
        let dd = vdir[deep];
        assert!(dd[2] > 0.95 && dd[1].abs() < 0.2, "deep interior must stay canonical: {dd:?}");
    }

    #[test]
    fn side_drive_removes_dc_and_passes_onsets() {
        let dt = 1.0 / 60.0;
        let mut dc = 0.0f32;
        for _ in 0..180 { let _ = side_drive_ac(0.8, &mut dc, dt); }
        let steady = side_drive_ac(0.8, &mut dc, dt);
        assert!(steady.abs() < 0.03, "steady ac {steady}");
        let onset = side_drive_ac(1.0, &mut dc, dt);
        assert!(onset > 0.12, "onset ac {onset}");
        let mut low = 0.0f32;
        for _ in 0..20 { low = side_drive_ac(0.2, &mut dc, dt); }
        assert!(low < -0.05, "release ac {low}");
    }

    #[test]
    fn group_drive_keeps_sustained_bass_visible() {
        // Old drive used only high-passed envelopes, so a long sustained bass note faded out.
        let d = group_drive(0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        assert!(d[0] > 0.3, "roof sustained drive {}", d[0]);
        let d2 = group_drive(0.0, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        assert!(d2[2] > 0.2, "side sustained drive {}", d2[2]);
    }

    #[test]
    fn group_targets_and_gain_bounds() {
        assert_eq!(GROUP_TARGET, [0.020, 0.012, 0.016, 0.008]);
        assert!(MAX_GAIN > 1.0 && MAX_GAIN <= 4.0);
    }
}
