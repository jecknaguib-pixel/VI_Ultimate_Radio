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
    last_delta: Vec<[f32; 3]>,
    vdir: Vec<[f32; 3]>,
    vwt: Vec<f32>,
    flagged: Vec<(usize, usize)>,
    groups: usize,
    static_parts: usize,
    x: f32,
    vv: f32,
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
    container: 0, last_delta: Vec::new(), vdir: Vec::new(), vwt: Vec::new(), flagged: Vec::new(),
    groups: 0, static_parts: 0, x: 0.0, vv: 0.0, have_time: false, last_call: Instant::now(),
    active: false, moved: 0, dumped: false, f4_orig: 0, f4_forced: false, last_force: None,
    calls: 0, forces: 0, last_log: Instant::now() - Duration::from_secs(99), last_msg: String::new(),
}));
/// Minimum interval between forced dirty-mask/upload passes ([container+0xF4]=1). The game's
/// render-side container update (vtable+0x18) is expensive, so the deformed vertex array is
/// published at this rate instead of on every solver call (20 Hz still looks smooth).
static UPLOAD_MS: AtomicU64 = AtomicU64::new(120);
static STR_BITS: AtomicU32 = AtomicU32::new(0x3F4CCCCD); // 0.8f32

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

/// One-time (per activation) shape precompute:
///  - per-part normal from the vertex covariance: |nz| >= 0.5 = top panel (bonnet/roof/boot),
///    otherwise side panel (doors/wings); parts with fewer than 12 vertices stay rigid;
///  - top panels: height weight (upper 65% of the body, smoothstep) times a centre-of-width window
///    (the middle of the car moves most, the sides fade to ~0) вЂ” a vertical squash with a slight
///    inward squeeze, with the motion concentrated in the middle of the roof/bonnet/boot;
///  - side panels: weak outward bulge (0.35x) peaking at the vertical middle and the middle of the
///    car length, so doors do not slide sideways as a whole;
///  - compliance grows with part area (large panels flex more, small brackets barely move).
unsafe fn build_weights(st: &mut DentState, p140: usize, maxv: usize, flagged: &[(usize, usize)], _statics: &[(usize, usize)]) {
    if maxv == 0 || !crate::probe::readable(p140, maxv * 0x10) { return; }
    let mut basepos = vec![[0.0f32; 3]; maxv];
    for i in 0..maxv {
        let cur = read_v3(p140 + i * 0x10);
        let d = st.last_delta[i];
        basepos[i] = [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]];
    }
    let mut xs: Vec<f32> = Vec::new();
    let mut ys: Vec<f32> = Vec::new();
    let mut zs: Vec<f32> = Vec::new();
    for &(b, n) in flagged {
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
    st.vwt = vec![0.0f32; maxv];
    st.vdir = vec![[0.0f32; 3]; maxv];
    let mut nz = 0usize;
    let mut rigid_n = 0usize;
    let mut top_n = 0usize;
    let mut side_n = 0usize;
    for &(b, n) in flagged {
        if n < 12 { rigid_n += 1; continue; }
        let mut cen = [0.0f64; 3];
        let mut mn = [f32::INFINITY; 3];
        let mut mx = [f32::NEG_INFINITY; 3];
        for v in b..b + n {
            let p = basepos[v];
            for k in 0..3 { if p[k] < mn[k] { mn[k] = p[k]; } if p[k] > mx[k] { mx[k] = p[k]; } cen[k] += p[k] as f64; }
        }
        let inv = 1.0 / n as f64;
        let cen = [(cen[0] * inv) as f32, (cen[1] * inv) as f32, (cen[2] * inv) as f32];
        let mut cov = [[0.0f32; 3]; 3];
        for v in b..b + n {
            let p = basepos[v];
            let d = [p[0] - cen[0], p[1] - cen[1], p[2] - cen[2]];
            for i in 0..3 { for j in 0..3 { cov[i][j] += d[i] * d[j]; } }
        }
        let mut nrm = min_eigvec(cov);
        let len = (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt();
        nrm = if len > 1e-6 { [nrm[0] / len, nrm[1] / len, nrm[2] / len] } else { [0.0, 0.0, 1.0] };
        let outward = (cen[0] - cx) * nrm[0] + (cen[1] - cy) * nrm[1] + (cen[2] - 0.5 * (zmin + zmax)) * nrm[2];
        if outward < 0.0 { nrm = [-nrm[0], -nrm[1], -nrm[2]]; }
        let mut ext = [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]];
        ext.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let area = (ext[1] * ext[2]).max(1e-4);
        let compliance = (area / 0.6).powf(0.55).clamp(0.35, 1.40);
        let top = nrm[2].abs() >= 0.5;
        if top { top_n += 1; } else { side_n += 1; }
        for v in b..b + n {
            let p = basepos[v];
            let t = ((p[2] - zmin) / lz).clamp(0.0, 1.0);
            if top {
                let a = ((t - 0.35) / 0.65).clamp(0.0, 1.0);
                let wz = a * a * (3.0 - 2.0 * a);
                let rx = ((p[0] - cx) / hx).abs();
                let wx = 1.0 - smoothstep(0.45, 0.95, rx);
                let w = wz * wx * compliance;
                if w > 1e-4 {
                    let mut d = [-p[0] * 0.06, -0.12, 1.0];
                    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
                    d = [d[0] / dl, d[1] / dl, d[2] / dl];
                    st.vwt[v] = w;
                    st.vdir[v] = d;
                    if w > 0.01 { nz += 1; }
                }
            } else {
                let wz = (std::f32::consts::PI * t).sin().clamp(0.0, 1.0);
                let ry = ((p[1] - cy) / hy).abs();
                let wy = 1.0 - smoothstep(0.50, 0.95, ry);
                let w = 0.35 * wz * wy * compliance;
                if w > 1e-4 {
                    let s = if nrm[0] >= 0.0 { 1.0 } else { -1.0 };
                    st.vwt[v] = w;
                    st.vdir[v] = [s, 0.0, 0.0];
                    if w > 0.01 { nz += 1; }
                }
            }
        }
    }
    st.flagged = flagged.to_vec();
    st.groups = top_n + side_n;
    st.static_parts = rigid_n;
    crate::log(&format!("deform weights: parts {} rigid {} top {} side {} nonzero {}/{} bbox x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}]",
        flagged.len(), rigid_n, top_n, side_n, nz, nv, cx - hx, cx + hx, cy - hy, cy + hy, zmin, zmax));
}

/// Runs on the game thread right after 0x490AE0(container, ...) transformed [container+0x140].
unsafe fn dent_after_solve(container: usize) {
    let env = f32::from_bits(ENV_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    let strn = f32::from_bits(STR_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    if container == 0 { return; }
    let target = TARGET_CONT.load(Ordering::Relaxed);
    let mut st = match DENT.lock() { Ok(g) => g, Err(_) => return };
    if !(target == container || (st.active && st.container == container)) { return; }
    if env <= 0.0005 && !st.active { return; }
    st.calls = st.calls.wrapping_add(1);
    // One VirtualQuery for the whole container header (never a syscall per field / per part: the
    // solver runs on the game thread every frame and probe::readable costs real frame time).
    if !crate::probe::readable(container, OFF_CONT_VERT_DONE + 8) { return; }
    let mesh = rq(container + OFF_CONT_MESH);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let f4 = rd(container + OFF_CONT_F4);
    let f8 = rd(container + OFF_CONT_F8);
    let vcount = rd(container + 0x14C);
    let nparts = rd(container + OFF_CONT_PART_COUNT) as usize;
    if mesh == 0 || p140 == 0 || nparts == 0 || nparts > 4096 || !crate::probe::readable(mesh + 0x30, 8) { return; }
    let parts = rq(mesh + 0x30);
    if parts == 0 || !crate::probe::readable(parts, nparts * 0x16) { return; }
    let mut flagged: Vec<(usize, usize)> = Vec::new();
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
        if cnt == 0 || base + cnt > 200_000 { continue; }
        if flags & 1 != 0 {
            flagged.push((base, cnt));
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
    if maxv == 0 || !crate::probe::readable(p140, maxv * 0x10) { return; }
    let relayout = st.container != container || st.last_delta.len() != maxv;
    if relayout {
        if st.f4_forced && st.container != 0 && st.container != container && crate::probe::readable(st.container + OFF_CONT_F4, 4) {
            std::ptr::write_volatile((st.container + OFF_CONT_F4) as *mut u32, st.f4_orig);
        }
        st.container = container;
        st.last_delta = vec![[0.0f32; 3]; maxv];
        st.vwt = vec![0.0f32; maxv];
        st.vdir = vec![[0.0f32; 3]; maxv];
        st.flagged.clear();
        st.active = false;
        st.x = 0.0; st.vv = 0.0; st.have_time = false;
        st.moved = 0;
        st.dumped = false;
        st.f4_forced = false;
        st.f4_orig = f4;
        st.last_force = None;
    }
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
    // (Re)build modal weights when a new activation starts (fresh geometry, e.g. doors open/closed).
    if !st.active && env > 0.0005 {
        build_weights(&mut st, p140, maxv, &flagged, &statics);
        st.active = true;
        st.have_time = false;
        st.x = 0.0; st.vv = 0.0;
        st.last_force = None;
    }
    // Shared 2nd-order modal response driven by the 20 Hz bass envelope (26 Hz, zeta 0.18).
    let now = Instant::now();
    // Publish the deformed array to the render side only at the configured rate: forcing
    // [container+0xF4]=1 makes the game build a dirty mask and run its expensive container
    // update (vtable+0x18) right after 0x490AE0 returns. On skipped calls f4 is left 0 so the
    // game keeps the previous committed copy (+0x150); the next forced call uploads everything.
    let interval = Duration::from_millis(UPLOAD_MS.load(Ordering::Relaxed).max(1));
    let force_now = match st.last_force { None => true, Some(t) => now.duration_since(t) >= interval };
    if force_now { st.last_force = Some(now); }
    let cur_f4 = rd(container + OFF_CONT_F4);
    if force_now {
        if !st.f4_forced { st.f4_orig = cur_f4; st.f4_forced = true; }
        if cur_f4 != 1 { std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, 1); }
        st.forces = st.forces.wrapping_add(1);
    } else if st.f4_forced && cur_f4 != 0 {
        std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, 0);
    }
    let dt = if st.have_time { now.duration_since(st.last_call).as_secs_f32().clamp(0.0, 0.2) } else { 0.016 };
    st.last_call = now;
    st.have_time = true;
    if dt > 0.0002 {
        let w0 = 2.0 * std::f32::consts::PI * 9.0;
        let zeta = 0.12f32;
        let n = ((dt / 0.004).ceil() as usize).clamp(1, 64);
        let h = dt / n as f32;
        for _ in 0..n {
            let acc = w0 * w0 * (env - st.x) - 2.0 * zeta * w0 * st.vv;
            st.vv += acc * h;
            st.x += st.vv * h;
        }
    }
    let sat = (1.2 * st.x).tanh() / 0.8337;
    let amp = 0.045f32 * strn.powf(1.5) * sat;
    if env <= 0.001 && amp.abs() < 1e-4 && st.vv.abs() < 1e-3 {
        let mut touched = 0usize;
        for &(base, cnt) in &flagged {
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
        st.x = 0.0; st.vv = 0.0;
        if st.f4_forced {
            std::ptr::write_volatile((container + OFF_CONT_F4) as *mut u32, st.f4_orig);
            st.f4_forced = false;
        }
        if touched > 0 { crate::log(&format!("deform hook: restored {touched} vertices (env 0) cont {container:#x}")); }
        if TARGET_CONT.load(Ordering::Relaxed) == container { TARGET_CONT.store(0, Ordering::Relaxed); }
        return;
    }
    let mut moved = 0usize;
    for &(base, cnt) in &flagged {
        for v in base..base + cnt {
            let p = p140 + v * 0x10;
            let cur = read_v3(p);
            if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
            let d_prev = st.last_delta[v];
            let bx = cur[0] - d_prev[0];
            let by = cur[1] - d_prev[1];
            let bz = cur[2] - d_prev[2];
            let a = amp * st.vwt[v];
            let dir = st.vdir[v];
            let nd = [dir[0] * a, dir[1] * a, dir[2] * a];
            write_v3(p, [bx + nd[0], by + nd[1], bz + nd[2]]);
            st.last_delta[v] = nd;
            if a.abs() > 1e-5 { moved += 1; }
        }
    }
    st.moved = moved;
    if st.last_log.elapsed() >= Duration::from_secs(1) {
        let msg = format!("deform hook: cont {container:#x} env {env:.2} str {strn:.2} x {:.2} amp_cm {:.2} moved {moved} groups {} static {} f4 {f4} f8 {f8} calls {} forces {} p150 {p150:#x}", st.x, amp * 100.0, st.groups, st.static_parts, st.calls, st.forces);
        if st.last_msg != msg {
            st.last_log = Instant::now();
            st.last_msg = msg.clone();
            crate::log(&msg);
        }
        st.calls = 0; st.forces = 0;
    }
}

unsafe extern "system" fn apply_hook(container: usize, rdx: usize, r8: usize, r9: usize) {
    let orig = ORIG_APPLY.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(orig);
        f(container, rdx, r8, r9);
    }
    // Fast path for every other vehicle's container: no lock, no work while the effect is off.
    if TARGET_CONT.load(Ordering::Relaxed) == 0 { return; }
    let _ = std::panic::catch_unwind(|| dent_after_solve(container));
}

/// Install the 0x490AE0 entry detour. Prologue: push rbp; push r15; push r14; push r13; push r12;
/// push rsi; push rdi; push rbx (12 bytes, position-independent).
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    let mut at = hook::near_page(image).ok_or("no free page near image")?;
    hook::detour(&mut at, image + FN_APPLY_VERTS,
        &[0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53],
        apply_hook as *const () as usize, false, &ORIG_APPLY, &PATCHES)?;
    let up = crate::source::config_num("deform_upload_ms").filter(|v| v.is_finite() && *v >= 1.0).unwrap_or(120.0) as u64;
    UPLOAD_MS.store(up.clamp(1, 1000), Ordering::Relaxed);
    INSTALLED.store(true, Ordering::SeqCst);
    crate::log(&format!("deform: vertex hook installed at 0x490AE0 (upload every {up} ms)"));
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    ENV_BITS.store(0, Ordering::Relaxed);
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
    // Stop feeding the vertex hook: the next 0x490AE0 call for the target container removes our
    // per-vertex delta and restores the original shape.
    ENV_BITS.store(0, Ordering::Relaxed);
    let (image, c01, saved_scale, was_active) = match STATE.lock() {
        Ok(mut st) => {
            let was = st.active;
            let data = (st.image, st.c01, st.saved_scale, was);
            st.active = false;
            st.applied_scale = 1.0;
            data
        }
        Err(_) => return,
    };
    if !was_active || image == 0 { return; }
    unsafe {
        if !still_same_c01(image, c01) {
            crate::log(&format!("deform op: restore skipped ({reason}, vehicle/c01 changed)"));
            return;
        }
        if crate::probe::readable(c01 + OFF_C01_DEFORM_SCALE, 4) {
            let scale: unsafe extern "system" fn(usize, f32) = std::mem::transmute(image + FN_APPLY_SCALE);
            scale(c01, saved_scale.abs().max(0.01));
        }
        crate::log(&format!("deform op: restored scale ({reason}, scale {:.3})", saved_scale));
    }
}

/// Bass envelope -> vertex hook. Payload: {"cmd":"deform_op","on":true,"env":0..1} or {"cmd":"deform_op","on":false}.
pub fn op_cmd(payload: &str) {
    let on = crate::vise_bridge::json_get(payload, "on").map(|v| v == "true" || v == "1").unwrap_or(false);
    if !on {
        ENV_BITS.store(0, Ordering::Relaxed);
        restore("off");
        return;
    }
    let env = crate::vise_bridge::json_get(payload, "env")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    if let Some(s) = crate::vise_bridge::json_get(payload, "str").and_then(|v| v.trim().parse::<f32>().ok()) {
        STR_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let veh = current_vehicle(image);
    if veh == 0 { fail_log("deform op: no vehicle"); return; }
    let (_ecs, c01) = match unsafe { c01_of(image, veh) } {
        Some(v) => v,
        None => { fail_log(&format!("deform op: C01 unresolved veh {veh:#x}")); return; }
    };
    let container = unsafe { resolve_container(image, c01) }.unwrap_or(0);
    let switching = match STATE.lock() {
        Ok(st) => st.active && (st.veh != veh || st.c01 != c01),
        Err(_) => return,
    };
    if switching { restore("vehicle change"); }
    let now = Instant::now();
    {
        let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
        if !st.active {
            let scale = unsafe { if crate::probe::readable(c01 + OFF_C01_DEFORM_SCALE, 4) { rf(c01 + OFF_C01_DEFORM_SCALE) } else { 1.0 } };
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
        if container != 0 {
            let prev = TARGET_CONT.swap(container, Ordering::Relaxed);
            if prev != 0 && prev != container { ENV_BITS.store(0, Ordering::Relaxed); }
            TARGET_CONT.store(container, Ordering::Relaxed);
            ENV_BITS.store(env.to_bits(), Ordering::Relaxed);
        }
        let target = (1.0 - 0.55 * env).clamp(0.45, 1.0);
        let (due, changed) = {
            let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
            let changed = (st.applied_scale - target).abs() > 0.03;
            if changed { st.applied_scale = target; }
            let due = now.duration_since(st.last_log) >= Duration::from_secs(1);
            (due, changed)
        };
        // NOTE: the game's own deformScale/weight update (0x57272B0) is NOT called any more: the
        // weights it rebuilds are not what moves the vertices (our hook writes them directly) and
        // calling it up to 20x/s cost several FPS while the bass was active.
        let _ = changed;
        if due {
            if let Ok(mut st) = STATE.lock() {
                st.last_log = now;
                let cont_scale = if container != 0 && crate::probe::readable(container + OFF_CONT_SCALE, 4) { rf(container + OFF_CONT_SCALE) } else { -1.0 };
                let (state0, ops, f4, vcount) = if container != 0 {
                    let s0 = if crate::probe::readable(container + OFF_CONT_STATES, 8) {
                        let states = rq(container + OFF_CONT_STATES);
                        if states != 0 && crate::probe::readable(states, 1) { rb(states) } else { 0xFF }
                    } else { 0xFF };
                    let o = if crate::probe::readable(container + OFF_CONT_OP_COUNT, 4) { rd(container + OFF_CONT_OP_COUNT) } else { 0 };
                    let f = if crate::probe::readable(container + OFF_CONT_F4, 4) { rd(container + OFF_CONT_F4) } else { 0xFFFFFFFF };
                    let vc = if crate::probe::readable(container + 0x14C, 4) { rd(container + 0x14C) } else { 0 };
                    (s0, o, f, vc)
                } else { (0, 0, 0, 0) };
                crate::log(&format!("deform op: env {:.2} target {:.2} cont {container:#x} contScale {cont_scale:.2} state0 {state0:#x} ops {ops} f4 {f4:#x} vcount {vcount}", env, target));
            }
        }
    }
}
