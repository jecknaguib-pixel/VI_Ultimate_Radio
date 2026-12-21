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
const FN_APPLY_SCALE: usize = 0x57272B0; // (C01, f32) -> deformScale + weight base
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
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static TARGET_CONT: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);

struct PartGeom {
    base: usize,
    cnt: usize,
    n: [f32; 3],
    u: [f32; 3],
    v: [f32; 3],
    umin: f32,
    umax: f32,
    vmin: f32,
    vmax: f32,
    top: bool,
    rigid: bool,
    compliance: f32,
}

struct DentState {
    container: usize,
    layout_ok: bool,
    last_delta: Vec<[f32; 3]>,
    vdir: Vec<[f32; 3]>,
    vwt: Vec<f32>,
    vtgt: Vec<f32>,
    vgrp: Vec<u8>,
    flagged: Vec<(usize, usize, usize)>,
    groups: usize,
    static_parts: usize,
    ox: [f32; 4],
    ov: [f32; 4],
    env_slow: f32,
    sub_slow: f32,
    kick_slow: f32,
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
}
static DENT: LazyLock<Mutex<DentState>> = LazyLock::new(|| Mutex::new(DentState {
    container: 0, layout_ok: false, last_delta: Vec::new(), vdir: Vec::new(), vwt: Vec::new(), vtgt: Vec::new(), vgrp: Vec::new(), flagged: Vec::new(),
    groups: 0, static_parts: 0, ox: [0.0; 4], ov: [0.0; 4], env_slow: 0.0, sub_slow: 0.0, kick_slow: 0.0, have_time: false, last_call: Instant::now(),
    active: false, moved: 0, dumped: false, f4_orig: 0, f4_forced: false, last_force: None,
    calls: 0, forces: 0, last_log: Instant::now() - Duration::from_secs(99), last_msg: String::new(),
}));
/// Minimum interval between forced dirty-mask/upload passes ([container+0xF4]=1). The game's
/// render-side container update (vtable+0x18) is expensive, so the deformed vertex array is
/// published at this rate instead of on every solver call (20 Hz still looks smooth).
static UPLOAD_MS: AtomicU64 = AtomicU64::new(120);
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
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn point_aabb_dist(p: [f32; 3], mn: [f32; 3], mx: [f32; 3]) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let d = if p[k] < mn[k] { mn[k] - p[k] } else if p[k] > mx[k] { p[k] - mx[k] } else { 0.0 };
        d2 += d * d;
    }
    d2.sqrt()
}

/// Eigenvector of the smallest eigenvalue of a symmetric 3x3 matrix (Jacobi rotations).
fn min_eigvec(mut a: [[f32; 3]; 3]) -> [f32; 3] {
    let mut v = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        let (mut p, mut q, mut mx) = (0usize, 1usize, 0.0f32);
        for i in 0..3 {
            for j in (i + 1)..3 {
                if a[i][j].abs() > mx { mx = a[i][j].abs(); p = i; q = j; }
            }
        }
        if mx < 1e-12 { break; }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = if theta >= 0.0 { 1.0 / (theta + (theta * theta + 1.0).sqrt()) } else { -1.0 / (-theta + (theta * theta + 1.0).sqrt()) };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        for k in 0..3 {
            let akp = a[k][p]; let akq = a[k][q];
            a[k][p] = c * akp - s * akq; a[k][q] = s * akp + c * akq;
        }
        for k in 0..3 {
            let apk = a[p][k]; let aqk = a[q][k];
            a[p][k] = c * apk - s * aqk; a[q][k] = s * apk + c * aqk;
        }
        for k in 0..3 {
            let vkp = v[k][p]; let vkq = v[k][q];
            v[k][p] = c * vkp - s * vkq; v[k][q] = s * vkp + c * vkq;
        }
    }
    let mut best = 0usize;
    for i in 1..3 { if a[i][i] < a[best][best] { best = i; } }
    [v[0][best], v[1][best], v[2][best]]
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
unsafe fn build_weights(st: &mut DentState, p140: usize, maxv: usize, flagged: &[(usize, usize, usize)], _statics: &[(usize, usize)]) {
    if maxv == 0 { return; }
    let mut basepos = vec![[0.0f32; 3]; maxv];
    for i in 0..maxv {
        let cur = read_v3(p140 + i * 0x10);
        let d = st.last_delta[i];
        basepos[i] = [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]];
    }
    let mut xs: Vec<f32> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    let mut zs: Vec<f32> = Vec::new();
    for &(_idx, b, n) in flagged {
        for v in b..b + n {
            let p = basepos[v];
            if p[0].is_finite() && p[1].is_finite() && p[2].is_finite() { xs.push(p[0]); ys.push(p[1]); zs.push(p[2]); }
        }
    }
    let nv = xs.len();
    if nv < 16 { return; }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let q = |v: &Vec<f32>, f: f32| -> f32 { let i = ((v.len() - 1) as f32 * f).round() as usize; v[i.min(v.len() - 1)] };
    let zmin = q(&zs, 0.02);
    let zmax = q(&zs, 0.98);
    let cx = 0.5 * (q(&xs, 0.02) + q(&xs, 0.98));
    let cy = 0.5 * (q(&ys, 0.02) + q(&ys, 0.98));
    let hx = (0.5 * (q(&xs, 0.98) - q(&xs, 0.02))).max(0.1);
    let hy = (0.5 * (q(&ys, 0.98) - q(&ys, 0.02))).max(0.1);
    let lz = (zmax - zmin).max(0.05);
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
    st.vwt = vec![0.0f32; maxv];
    st.vdir = vec![[0.0f32; 3]; maxv];
    st.vtgt = vec![0.0f32; maxv];
    st.vgrp = vec![0u8; maxv];
    let mut nz = 0usize;
    let mut active_parts = 0usize;
    let mut rigid_n = 0usize;
    let mut seen: std::collections::HashMap<(i32, i32, i32), (f32, [f32; 3], f32, u8)> = std::collections::HashMap::new();
    let mut mismatch = 0usize;
    let up = |x: f32, y: f32| -> [f32; 3] {
        let d = [-x * 0.06, y, 1.0];
        let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        [d[0] / dl, d[1] / dl, d[2] / dl]
    };
    for &(_idx, b, n) in flagged {
        if n < 12 { rigid_n += 1; continue; }
        let mut any = false;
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
            // roof: middle of the roof, centre width, upper shell (slow heavy flex)
            let w_roof = smoothstep(-0.64, -0.45, ny) * (1.0 - smoothstep(0.02, 0.20, ny))
                * (1.0 - smoothstep(0.45, 0.70, nx.abs())) * smoothstep(0.45, 0.70, hz);
            if w_roof > bw { bw = w_roof; bd = up(p[0], -0.12); bt = 0.020; bg = 0; }
            // bonnet: front upper panel (medium)
            let w_bon = smoothstep(0.34, 0.48, ny) * (1.0 - smoothstep(0.90, 1.02, ny))
                * (1.0 - smoothstep(0.55, 0.80, nx.abs())) * smoothstep(0.45, 0.65, hz);
            if w_bon > bw { bw = w_bon; bd = up(p[0], -0.10); bt = 0.012; bg = 1; }
            // boot: rear upper panel, edges at the rear glass and the trunk sill fixed (medium)
            let w_boot = smoothstep(-1.05, -0.88, ny) * (1.0 - smoothstep(-0.62, -0.50, ny))
                * (1.0 - smoothstep(0.45, 0.62, nx.abs()))
                * smoothstep(-0.18, 0.10, p[2]) * (1.0 - smoothstep(0.55, 0.72, p[2]));
            if w_boot > bw { bw = w_boot; bd = up(p[0], -0.10); bt = 0.012; bg = 1; }
            // sides: doors / wings / skirts, outer skin only (inner structure |x| ~ 0.35 hx stays)
            let w_side = smoothstep(0.32, 0.75, nx.abs())
                * (1.0 - smoothstep(1.20, 1.60, (p[1] - cy).abs()))
                * smoothstep(0.0, 0.18, hz) * (1.0 - smoothstep(0.82, 1.0, hz));
            if w_side > bw { bw = w_side; bd = [if nx >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0]; bt = 0.016; bg = 2; }
            // bumpers: front / rear faces, mounting edge and corners fixed (fast)
            let fy_b = if ny > 0.60 { smoothstep(0.72, 0.95, ny) } else if ny < -0.60 { smoothstep(-0.72, -0.95, ny) } else { 0.0 };
            let w_bump = fy_b * (1.0 - smoothstep(0.55, 0.92, nx.abs())) * (1.0 - smoothstep(0.0, 0.09, p[2]));
            if w_bump > bw { bw = w_bump; bd = [0.0, if ny >= 0.0 { 1.0 } else { -1.0 }, 0.0]; bt = 0.008; bg = 3; }
            if bw > 1e-4 {
                st.vwt[v] = bw;
                st.vdir[v] = bd;
                st.vtgt[v] = bt;
                st.vgrp[v] = bg;
                nz += 1;
                any = true;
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
        if any { active_parts += 1; }
    }
    st.flagged = flagged.to_vec();
    st.groups = active_parts;
    st.static_parts = rigid_n;
    crate::log(&format!("deform weights: parts {} rigid {} active {} nonzero {}/{} mismatch {} bbox x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}]",
        flagged.len(), rigid_n, active_parts, nz, nv, mismatch, cx - hx, cx + hx, cy - hy, cy + hy, zmin, zmax));
}

/// Removes our per-vertex delta from the container's working array (+0x140). Called when the target
/// container changes and on teardown, so an old car never keeps a dent (and the vertices are never
/// stripped twice).
unsafe fn strip_delta(st: &mut DentState) {
    let cont = st.container;
    if cont != 0 && st.layout_ok && !st.last_delta.is_empty() && crate::probe::readable(cont, OFF_CONT_VERT_DONE + 8) {
        let p140 = rq(cont + OFF_CONT_VERT_WORK);
        if p140 != 0 {
            for (v, d) in st.last_delta.iter_mut().enumerate() {
                if d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0 {
                    let p = p140 + v * 0x10;
                    let cur = read_v3(p);
                    if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() {
                        write_v3(p, [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]]);
                    }
                    *d = [0.0; 3];
                }
            }
        }
    }
    for d in st.last_delta.iter_mut() { *d = [0.0; 3]; }
    st.active = false;
    st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
    if st.f4_forced && cont != 0 && crate::probe::readable(cont + OFF_CONT_F4, 4) {
        std::ptr::write_volatile((cont + OFF_CONT_F4) as *mut u32, st.f4_orig);
    }
    st.f4_forced = false;
    if TARGET_CONT.load(Ordering::Relaxed) == cont { TARGET_CONT.store(0, Ordering::Relaxed); }
}

/// Runs on the game thread right after 0x490AE0(container, ...) transformed [container+0x140].
/// No VirtualQuery / allocation in this hot path: the container is the target resolved by op_cmd and
/// its mesh/parts/vertex pointers are validated once per layout (VirtualQuery costs milliseconds in
/// this process).
unsafe fn dent_after_solve(container: usize) {
    let mut env = f32::from_bits(ENV_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut punch = f32::from_bits(PUNCH_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut sub = f32::from_bits(SUB_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut kick = f32::from_bits(KICK_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut click = f32::from_bits(CLICK_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let mut beat = f32::from_bits(BEAT_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let strn = f32::from_bits(STR_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    if container == 0 { return; }
    let target = TARGET_CONT.load(Ordering::Relaxed);
    let mut st = match DENT.lock() { Ok(g) => g, Err(_) => return };
    if !(target == container || (st.active && st.container == container)) { return; }
    // envelope timeout: if Lua stops sending deform_op (station off, menu, vehicle gone), release
    if !st.active && env <= 0.0005 && punch <= 0.0005 && sub <= 0.0005 && kick <= 0.0005 && click <= 0.0005 && beat <= 0.0005 { return; }
    let last_op = f64::from_bits(LAST_OP_BITS.load(Ordering::Relaxed));
    if crate::beat::now_s() - last_op > 0.15 { env = 0.0; punch = 0.0; sub = 0.0; kick = 0.0; click = 0.0; beat = 0.0; }
    st.calls = st.calls.wrapping_add(1);
    let mesh = rq(container + OFF_CONT_MESH);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let f4 = rd(container + OFF_CONT_F4);
    let f8 = rd(container + OFF_CONT_F8);
    let vcount = rd(container + 0x14C);
    let nparts = rd(container + OFF_CONT_PART_COUNT) as usize;
    if mesh == 0 || p140 == 0 || nparts == 0 || nparts > 4096 { return; }
    let parts = rq(mesh + 0x30);
    if parts == 0 { return; }
    let vlimit = (vcount as usize).min(200_000);
    let mut flagged: Vec<(usize, usize, usize)> = Vec::new();
    let mut statics: Vec<(usize, usize)> = Vec::new();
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
        if flags & 1 != 0 {
            flagged.push((i, base, cnt));
            if base + cnt > maxv { maxv = base + cnt; }
        } else {
            statics.push((base, cnt));
        }
    }
    if flagged.is_empty() {
        if !st.dumped {
            st.dumped = true;
            crate::log(&format!("deform hook: cont {container:#x} no flagged parts (nparts {nparts}, f4 {f4}, p140 {p140:#x}, p150 {p150:#x}, vcount {vcount}, mesh {mesh:#x}, parts {parts:#x}, {part_summary})"));
        }
        return;
    }
    if maxv == 0 { return; }
    let relayout = st.container != container || st.last_delta.len() != maxv;
    if relayout {
        // an old car keeps its last delta forever unless we remove it before switching
        if st.container != 0 && st.container != container { strip_delta(&mut st); }
        st.container = container;
        st.last_delta = vec![[0.0f32; 3]; maxv];
        st.vwt = vec![0.0f32; maxv];
        st.vdir = vec![[0.0f32; 3]; maxv];
        st.vtgt = vec![0.0f32; maxv];
        st.vgrp = vec![0u8; maxv];
        st.flagged.clear();
        st.active = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.env_slow = 0.0; st.have_time = false;
        st.moved = 0;
        st.dumped = false;
        st.f4_forced = false;
        st.f4_orig = f4;
        st.last_force = None;
        st.layout_ok = crate::probe::readable(parts, nparts * 0x16) && crate::probe::readable(p140, maxv * 0x10);
    }
    if !st.layout_ok { return; }
    if !st.dumped {
        st.dumped = true;
        crate::log(&format!("deform hook: cont {container:#x} f4 {f4} f8 {f8} vcount {vcount} nparts {nparts} flagged {} static {} maxv {maxv} p140 {p140:#x} p150 {p150:#x} mesh {mesh:#x} parts {parts:#x} | {part_summary}", flagged.len(), statics.len()));
    }
    if p150 == 0 {
        let msg = format!("deform hook: cont {container:#x} f4={f4} and p150=0: mask/copy/upload path disabled");
        if st.last_log.elapsed() >= Duration::from_secs(2) && st.last_msg != msg {
            st.last_log = Instant::now(); st.last_msg = msg.clone();
            crate::log(&msg);
        }
        return;
    }
    // (Re)build the weights when a new activation starts.
    if !st.active && (env > 0.0005 || punch > 0.0005 || sub > 0.0005 || kick > 0.0005 || click > 0.0005 || beat > 0.0005) {
        build_weights(&mut st, p140, maxv, &flagged, &statics);
        st.active = true;
        st.have_time = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.env_slow = env; st.sub_slow = sub; st.kick_slow = kick;
        st.last_force = None;
    }
    let now = Instant::now();
    // Publish the deformed array to the render side only at the configured rate: forcing
    // [container+0xF4]=1 makes the game build a dirty mask and run its container update
    // (vtable+0x18) right after 0x490AE0 returns. On skipped calls f4 is left 0 so the
    // game keeps the previous committed copy (+0x150); the next forced call uploads everything.
    let interval = Duration::from_millis(UPLOAD_MS.load(Ordering::Relaxed).max(1));
    let force_now = match st.last_force { None => true, Some(t) => now.duration_since(t) >= interval };
    if force_now { st.last_force = Some(now); }
    let cur_f4 = rd(container + OFF_CONT_F4);
    if force_now {
        if !st.f4_forced { st.f4_orig = cur_f4; st.f4_forced = true; }
        if cur_f4 != 1 { std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, 1); }
        st.forces = st.forces.wrapping_add(1);
    } else if st.f4_forced && cur_f4 == 1 {
        std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, 0);
    }
    let dt = if st.have_time { now.duration_since(st.last_call).as_secs_f32().clamp(0.0, 0.2) } else { 0.016 };
    st.last_call = now;
    st.have_time = true;
    // Four response groups, each its own modal oscillator driven by a different part of the new
    // multi-band analysis: the roof answers slow sub-bass swells and the beat pulse, the bonnet / boot
    // mix swells, kick hits and the beat, the doors / wings follow the kick band and its onsets, and
    // the bumpers rattle with the click/onset transient. High-passed envelopes make the panels
    // oscillate around the rest shape.
    // Threshold (F8 "Threshold, %"): 0% lets even quiet rumble through, 20% is the noise gate,
    // 100% turns the bass effects off; Strength is applied in bass.rs (shake amount) and in the
    // deformation strength sent from Lua; Buzz scales the fast layers (bumpers, camera flutter).
    let thr_pct = crate::bass::shake_threshold();
    let thr = (thr_pct.min(99) as f32) / 100.0;
    let thr_on = thr_pct < 100;
    let gate = |x: f32| -> f32 { if !thr_on { 0.0 } else { ((x - thr) / (1.0 - thr).max(0.01)).clamp(0.0, 1.0) } };
    let buzz = (crate::bass::shake_buzz() as f32 / 100.0).clamp(0.0, 1.0);
    let sub_g = gate(sub);
    let kick_g = gate(kick);
    let click_g = gate(click);
    let punch_g = gate(punch);
    let beat_g = gate(beat);
    let env_g = gate(env);
    st.env_slow += (env_g - st.env_slow) * (dt * 1.5).min(1.0);
    st.sub_slow += (sub_g - st.sub_slow) * (dt * 1.7).min(1.0);
    st.kick_slow += (kick_g - st.kick_slow) * (dt * 3.0).min(1.0);
    let sub_hp = (sub_g - st.sub_slow) * 1.8;
    let kick_hp = (kick_g - st.kick_slow) * 1.8;
    let slow_drive = (env_g - st.env_slow) * 1.2;
    let drive = [
        1.2 * sub_hp + 0.9 * beat_g,
        0.6 * sub_hp + 0.7 * slow_drive + 0.8 * punch_g + 0.4 * beat_g,
        0.8 * kick_hp + 1.0 * punch_g,
        (0.35 + 0.65 * buzz) * (1.3 * click_g + 0.5 * punch_g),
    ];
    let freq = [2.0f32, 4.0, 6.0, 8.0];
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
            st.ov[g] = v;
        }
    }
    let mut sat = [0.0f32; 4];
    for g in 0..4 { sat[g] = ((1.6 * st.ox[g]).tanh() / 0.9217f32).clamp(-1.0, 1.0); }
    let strk = strn.powf(1.5);
    let quiet = env <= 0.001 && punch <= 0.001 && sub <= 0.001 && kick <= 0.001 && click <= 0.001 && beat <= 0.001
        && st.ox.iter().all(|x| x.abs() < 0.01) && st.ov.iter().all(|v| v.abs() < 0.02);
    if quiet {
        let mut touched = 0usize;
        for &(_idx, base, cnt) in &flagged {
            for v in base..base + cnt {
                let d = st.last_delta[v];
                if d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0 {
                    let p = p140 + v * 0x10;
                    let cur = read_v3(p);
                    write_v3(p, [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]]);
                    st.last_delta[v] = [0.0; 3];
                    touched += 1;
                }
            }
        }
        st.active = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
        if st.f4_forced {
            std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, st.f4_orig);
            st.f4_forced = false;
        }
        if touched > 0 { crate::log(&format!("deform hook: restored {touched} vertices (env 0) cont {container:#x}")); }
        if TARGET_CONT.load(Ordering::Relaxed) == container { TARGET_CONT.store(0, Ordering::Relaxed); }
        return;
    }
    let mut moved = 0usize;
    let mut max_a = 0f32;
    let mut dirty_n = 0usize;
    for &(_idx, base, cnt) in &flagged {
        for v in base..base + cnt {
            let p = p140 + v * 0x10;
            let cur = read_v3(p);
            if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
            let d_prev = st.last_delta[v];
            let bx = cur[0] - d_prev[0];
            let by = cur[1] - d_prev[1];
            let bz = cur[2] - d_prev[2];
            let a = strk * sat[st.vgrp[v] as usize] * st.vtgt[v] * st.vwt[v];
            let dir = st.vdir[v];
            let nd = [dir[0] * a, dir[1] * a, dir[2] * a];
            write_v3(p, [bx + nd[0], by + nd[1], bz + nd[2]]);
            st.last_delta[v] = nd;
            let m = (nd[0] * nd[0] + nd[1] * nd[1] + nd[2] * nd[2]).sqrt();
            if m > max_a { max_a = m; }
            if m > 0.002 { dirty_n += 1; }
            if a.abs() > 1e-5 { moved += 1; }
        }
    }
    st.moved = moved;
    if st.last_log.elapsed() >= Duration::from_secs(1) {
        let hn = HOOK_N.swap(0, Ordering::Relaxed).max(1);
        let ho_us = HOOK_ORIG_NS.swap(0, Ordering::Relaxed) / hn / 1000;
        let hd_us = HOOK_DENT_NS.swap(0, Ordering::Relaxed) / hn / 1000;
        let vq_n = crate::probe::VQ_N.swap(0, Ordering::Relaxed);
        let vq_ms = crate::probe::VQ_NS.swap(0, Ordering::Relaxed) / 1_000_000;
        let msg = format!("deform hook: cont {container:#x} env {env:.2} sub {sub:.2} kick {kick:.2} click {click:.2} beat {beat:.2} punch {punch:.2} x [{:.2},{:.2},{:.2},{:.2}] sat [{:.2},{:.2},{:.2},{:.2}] str {strn:.2} moved {moved} max_cm {:.2} dirty {dirty_n} groups {} static {} f4 {f4} f8 {f8} calls {} forces {} p150 {p150:#x} orig_us {ho_us} dent_us {hd_us} vq_ms {vq_ms} vq_n {vq_n}", st.ox[0], st.ox[1], st.ox[2], st.ox[3], sat[0], sat[1], sat[2], sat[3], max_a * 100.0, st.groups, st.static_parts, st.calls, st.forces);
        if st.last_msg != msg {
            st.last_log = Instant::now();
            st.last_msg = msg.clone();
            crate::log(&msg);
        }
        st.calls = 0; st.forces = 0;
    }
}

unsafe extern "system" fn apply_hook(container: usize, rdx: usize, r8: usize, r9: usize) {
    let t0 = Instant::now();
    let orig = ORIG_APPLY.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(orig);
        f(container, rdx, r8, r9);
    }
    let t1 = Instant::now();
    // Fast path for every other vehicle's container: no lock, no work while the effect is off.
    if TARGET_CONT.load(Ordering::Relaxed) == 0 { return; }
    let _ = std::panic::catch_unwind(|| dent_after_solve(container));
    let t2 = Instant::now();
    HOOK_ORIG_NS.fetch_add((t1 - t0).as_nanos() as u64, Ordering::Relaxed);
    HOOK_DENT_NS.fetch_add((t2 - t1).as_nanos() as u64, Ordering::Relaxed);
    HOOK_N.fetch_add(1, Ordering::Relaxed);
}

/// Install the 0x490AE0 entry detour. Prologue: push rbp; push r15; push r14; push r13; push r12;
/// push rsi; push rdi; push rbx (12 bytes, position-independent).
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    let mut at = hook::near_page(image).ok_or("no free page near image")?;
    hook::detour(&mut at, image + FN_APPLY_VERTS,
        &[0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53],
        apply_hook as *const () as usize, false, &ORIG_APPLY, &PATCHES)?;
    let up = crate::source::config_num("deform_upload_ms").filter(|v| v.is_finite() && *v >= 1.0).unwrap_or(40.0) as u64;
    UPLOAD_MS.store(up.clamp(1, 1000), Ordering::Relaxed);
    INSTALLED.store(true, Ordering::SeqCst);
    crate::log(&format!("deform: vertex hook installed at 0x490AE0 (upload every {up} ms)"));
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    ENV_BITS.store(0, Ordering::Relaxed);
    if let Ok(mut st) = DENT.lock() { unsafe { strip_delta(&mut st); } }
    let n = unsafe { hook::undo_detours(&PATCHES) };
    crate::log(&format!("deform: vertex hook removed ({n})"));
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
            s.push_str(&format!(" parts={} states=[{}] contScale={:.3} mesh={:#x} geom={:#x} activePart={} m18={:#x} m28={:#x} ops={}/{} opsPtr={:#x} f4={:#x} vcount={} p140={:#x} p150={:#x}",
                rd(cont + OFF_CONT_PART_COUNT), st, rf(cont + OFF_CONT_SCALE), mesh, geom, active, m18, m28, op_count, op_cap, ops, f4, vcount, p140, p150));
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
    // Stop feeding the vertex hook: the modal oscillator decays to zero and the hook then removes
    // our per-vertex delta (no game deformScale call any more — the scale is never touched).
    ENV_BITS.store(0, Ordering::Relaxed);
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
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = current_vehicle(image);
    if veh == 0 { fail_log("deform op: no vehicle"); return; }
    let cached = CHAIN.lock().map(|g| *g).unwrap_or((0, 0, 0));
    let (c01, container) = if cached.0 == veh && cached.1 != 0 && cached.2 != 0 {
        (cached.1, cached.2)
    } else {
        let (_ecs, c01) = match unsafe { c01_of(image, veh) } {
            Some(v) => v,
            None => { fail_log(&format!("deform op: C01 unresolved veh {veh:#x}")); return; }
        };
        let container = unsafe { resolve_container(image, c01) }.unwrap_or(0);
        if let Ok(mut g) = CHAIN.lock() { *g = (veh, c01, container); }
        (c01, container)
    };
    let switching = match STATE.lock() {
        Ok(st) => st.active && (st.veh != veh || st.c01 != c01),
        Err(_) => return,
    };
    if switching { restore("vehicle change"); }
    let now = Instant::now();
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
    }
    unsafe {
        if container != 0 && VT_CONT.load(Ordering::Relaxed) != container {
            let vt = rq(container);
            let f18 = if vt != 0 { rq(vt + 0x18) } else { 0 };
            VT_CONT.store(container, Ordering::Relaxed);
            crate::log(&format!("deform vtable: cont {container:#x} vt {vt:#x} (image+{:#x}) slot18 {f18:#x} (image+{:#x})", vt.wrapping_sub(image), f18.wrapping_sub(image)));
        }
        if container != 0 {
            let prev = TARGET_CONT.swap(container, Ordering::Relaxed);
            if prev != 0 && prev != container { ENV_BITS.store(0, Ordering::Relaxed); }
            TARGET_CONT.store(container, Ordering::Relaxed);
            ENV_BITS.store(env.to_bits(), Ordering::Relaxed);
        }
        let due = {
            let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
            let due = now.duration_since(st.last_log) >= Duration::from_secs(1);
            if due { st.last_log = now; }
            due
        };
        // NOTE: the game's own deformScale/weight update (0x57272B0) is NOT called any more: the
        // weights it rebuilds are not what moves the vertices (our hook writes them directly) and
        // calling it up to 20x/s cost several FPS while the bass was active.
        if due {
            let (state0, ops, f4, vcount) = if container != 0 {
                let states = rq(container + OFF_CONT_STATES);
                let s0 = if states != 0 { rb(states) } else { 0xFF };
                (s0, rd(container + OFF_CONT_OP_COUNT), rd(container + OFF_CONT_F4), rd(container + 0x14C))
            } else { (0, 0, 0, 0) };
            let op_n = OP_N.swap(0, Ordering::Relaxed).max(1);
            let op_us = OP_NS.swap(0, Ordering::Relaxed) / op_n / 1000;
            crate::log(&format!("deform op: env {:.2} cont {container:#x} state0 {state0:#x} ops {ops} f4 {f4:#x} vcount {vcount} op_us {op_us} n {}", env, op_n));
        }
    }
    OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
    OP_N.fetch_add(1, Ordering::Relaxed);
}
