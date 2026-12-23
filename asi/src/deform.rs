//! Vehicle deformation: bass-driven body flex via the container's CPU vertex pipeline.
//!
//! GTA VI 1.0.2.1 deformation container (`container = [[[comp+0x18]+0x170]+0x118]`):
//!   +0x78  mesh descriptor: u32[+4] = part count, [mesh+0x30] = part entries (0x16 stride:
//!          byte +0 flags (bit0 = deformable/copyable), u16 +4 vertex count, u16 +6 base index),
//!          [mesh+0x40] = bind-pose vertices (12-byte stride);
//!   +0x110 per-part 0x80-byte transform records (consumed by 0x490AE0);
//!   +0x140 shared vec4 vertex array (16-byte stride, working copy) transformed in place by
//!          0x490AE0(container, ...) on every deformation update;
//!   +0x150 committed copy of the same array (what the render side keeps);
//!   +0xF4  dword request field: when non-zero the caller 0x52A5E00 builds a per-part dirty mask by
//!          comparing +0x150 vs +0x140 (epsilon^2 = 4e-6), calls [container.vtable+0x18](container, mask)
//!          and copies the changed part ranges +0x140 -> +0x150; when zero the whole update is skipped.
//!          The game uses bit 0x4 for its own damage uploads, so we only ever set 1 when the field is 0
//!          and take our bit back at the end of the same frame;
//!   +0xF8  update timer; +0x148/+0x14C capacity/count; +0x12C part count.
//!
//! Per-frame pipeline of 0x52A5E00 (the only caller that also publishes to the render side):
//!   0x52A6380 applies pending collision damage to +0x140 (for damaged parts it overwrites the
//!             vertices from the geometry buffer), 0x52A68F0 updates +0x110 records from +0x140,
//!             then 0x490AE0 transforms +0x140 in place (rotation + translation per part), then the
//!             +0xF4 check -> dirty mask -> vtable+0x18 -> +0x140 -> +0x150 copy -> counters.
//!
//! Our hooks live around 0x52A5E00:
//!   - entry of 0x52A5E00 (before 0x52A6380 applies damage and 0x52A68F0 updates transforms): remove
//!     the previous frame's delta from +0x140, so the whole damage / transform-record / solver
//!     pipeline always works on the clean base.
//!   - 0x52A5E00+0x1B4 (right after 0x490AE0 returns, before the +0xF4 check): add the new bass
//!     delta to +0x140, ask for an upload pass if needed and let the game's own mask/vtable/copy
//!     commit base + delta into +0x150. The delta stays in +0x140 until the next frame's entry hook
//!     (the render commit that runs after 0x52A5E00 returns reads the deformed working vertices).
//!   - every other game entry point that reads +0x140 between frames (secondary solver 0x54F43F0,
//!     collision handler 0x238170, damage sync 0x1C84EA0, transform pass 0x5239BD0) is wrapped with
//!     a strip/re-apply guard: the delta is removed before the call and put back after it, so the
//!     game's damage / transform systems never take the bass offset for real deformation.
//! A per-vertex damage mask fades the bass weight out where collision damage moved a vertex away
//! from its bind-pose position, so crumpled panels keep their real shape while intact panels of a
//! damaged car still flex. No gate bytes, m18/m28 or component objects are involved.

use crate::game::{rb, rd, rq};
use crate::hook;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const FN_C01_GET: usize = 0x04DB7A10;
const FN_RESOLVE: usize = 0x04E25990;
/// Engine function that lazily creates the deformation container for a fragment:
/// `bool ensure(fragment, template_or_0, flags)` (image + 0x1A44350). It allocates the 0x2b0
/// container (vtable image+0x6209280), fills it from the fragment's damage template, stores it at
/// [fragment+0x118] and registers it in the global container list. The game calls it when a car is
/// damaged; a car that never took damage (e.g. loaded from a clean save) may have no container at
/// all, so the bass flex creates it once for the player's car.
const FN_ENSURE_CONTAINER: usize = 0x1A44350;
/// Per-vehicle deformation container update (0x52A5E00): applies collision damage, updates the
/// transform records, calls 0x490AE0 (in-place transform of +0x140) and then runs the dirty-mask /
/// vtable+0x18 / +0x140 -> +0x150 copy when [container+0xF4] != 0.
const FN_CONT_UPDATE: usize = 0x52A5E00;
/// Function entry of 0x52A5E00 (rcx = container): push rbp; push r15; push r14; push r12;
/// push rsi; push rdi; push rbx (10 bytes, position-independent).
const PRO_UPDATE_ENTRY: [u8; 10] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53];
/// Right after the 0x490AE0 call returns, before `cmp dword [rsi+0xf4], 0` (rsi = container):
///   add rsp,0x20 ; cmp dword [rsi+0xf4], 0   (11 bytes, whole instructions)
const OFF_UPDATE_INJECT: usize = 0x1B4;
const PRO_UPDATE_INJECT: [u8; 11] = [0x48, 0x83, 0xc4, 0x20, 0x83, 0xbe, 0xf4, 0x00, 0x00, 0x00, 0x00];
/// Secondary solver pass of the same container (0x54F43F0): applies pending collision damage
/// (0x52A6380), rebuilds the per-part transform records from +0x140 (0x52A68F0) and transforms
/// +0x140 in place (0x490AE0). It is called outside 0x52A5E00 (the full pass from 0x10A2CF0 and a
/// single-part pass from the detach handler 0x2119FB0), so without stripping there the game reads
/// our bass delta as real deformation and bakes it into its persistent part transforms: the hood
/// then slowly drifts off and the side panels (with the rear quarter windows) deform on their own.
const FN_SOLVE_PASS: usize = 0x54F43F0;
/// Prologue of 0x54F43F0: push rbp; push r15; push r14; push r13; push r12; push rsi; push rdi;
/// push rbx; sub rsp, 0x88 (19 bytes, whole position-independent instructions).
const PRO_SOLVE_ENTRY: [u8; 19] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00];
/// Other game entry points that read/write the working vertex array (+0x140) outside 0x52A5E00.
/// The bass offset stays in +0x140 between frames for the render commit, so each of them is wrapped
/// with a strip/re-apply guard: the game must only ever compute damage, transform records and part
/// transforms from the clean body shape.
///   0x238170  collision damage handler: applies deform ops directly into +0x140 (0x52A84C0) and
///             syncs shared vertices; without a guard a hit (curb) bakes bass into the damage state;
///   0x1C84EA0 damage sync: 0x52A6380 (damage) + 0x554AA30 (recomputes the per-part transform
///             records from +0x140) and marks broken parts;
///   0x5239BD0 transform pass: 0x490AE0 moves +0x140 by the records.
const FN_COLLISION_HANDLER: usize = 0x238170;
const FN_DAMAGE_SYNC: usize = 0x1C84EA0;
const FN_TRANSFORM_PASS: usize = 0x5239BD0;
/// Prologue of 0x238170: push rbp/r15/r14/r13/r12/rsi/rdi/rbx; sub rsp,0x368 (19 bytes).
const PRO_COLLISION_ENTRY: [u8; 19] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x68, 0x03, 0x00, 0x00];
/// Prologue of 0x1C84EA0: push r15/r14/rsi/rdi/rbp/rbx; sub rsp,0x28 (12 bytes).
const PRO_DAMAGE_SYNC_ENTRY: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28];
/// Prologue of 0x5239BD0: push rbp/r15/r14/r13/r12/rsi/rdi/rbx; sub rsp,0xf8 (19 bytes).
const PRO_TRANSFORM_ENTRY: [u8; 19] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xf8, 0x00, 0x00, 0x00];
/// Render-instance sync 0x48F230 (called from 0x52A5B60 right after 0x52A5E00 returns). We hook
/// its entry to inject the bass/susp delta AFTER the game container update finished (so +0x150
/// and all damage/record steps stay clean) and BEFORE the renderer reads the vertices.
/// Prologue: push r15/r14/r13/r12/rsi/rdi/rbp/rbx; sub rsp,0xc8 (19 bytes).
const FN_RENDER_SYNC: usize = 0x48F230;
const PRO_RENDER_SYNC_ENTRY: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xc8, 0x00, 0x00, 0x00];
/// Render node sync 0x2699360 (called from 0x48F230 right after 0x52A5E00 for every render node).
/// Node type [node+0x78]+0xC: == 1 is the pose-fit branch (calls 0x52A6D60 and writes per-part
/// pose matrices) and must only see clean +0x140 vertices; any other node uploads the vertex array
/// built from +0x140 to the renderer and must see our delta. Only the pose-fit nodes are guarded;
/// wrapping the whole 0x48F230 made the renderer receive clean vertices on every frame.
const FN_RENDER_NODE: usize = 0x2699360;
/// Prologue of 0x2699360: push rbp; push r15; push r14 (5 bytes, whole instructions).
const PRO_RENDER_NODE_ENTRY: [u8; 5] = [0x55, 0x41, 0x57, 0x41, 0x56];
/// Container follow-up 0x48EC60: calls [container.vtable+0x10] (soft-body / secondary motion) when
/// the update timer changed. It must not see our temporary delta either.
const FN_SOFT_COMMIT: usize = 0x48EC60;
/// Prologue of 0x48EC60: push rsi; sub rsp,0x20 (5 bytes, whole instructions).
const PRO_SOFT_COMMIT_ENTRY: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x20];
/// Owner/fragment follow-up 0x2EB40(render_owner, 1, 0), called from 0x52A5B60 after 0x48F230:
/// it must only ever see clean +0x140 vertices, so our delta is stripped around it as well.
const FN_OWNER_UPDATE: usize = 0x2EB40;
/// Prologue of 0x2EB40: push rbp/r15/r14/r13/r12/rsi/rdi/rbx; sub rsp,0x348 (19 bytes).
const PRO_OWNER_UPDATE_ENTRY: [u8; 19] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x48, 0x03, 0x00, 0x00];
/// Per-fragment deform update 0x52A5B60(fragment): runs 0x52A5E00 (container update) and 0x48F230
/// (render-instance sync) and the owner/container follow-up. Guarded at both ends: our temporary
/// +0x140 delta is stripped right after 0x52A5E00 returns (finish_frame) and put back only after
/// 0x52A5B60 returns, so every game step in between works on the clean vertices while the renderer
/// still sees the deformed +0x140. Also called by the script-tick driver when the game sleeps the
/// stationary car's fragment (no updates -> no deformation while standing still).
/// Prologue: push rbp/r15/r14/r13/r12/rsi/rdi/rbx; sub rsp,0x58 (16 bytes).
const FN_FRAG_UPDATE: usize = 0x52A5B60;
const PRO_FRAG_UPDATE: [u8; 16] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x58];
/// Game script tick (image+0x3DE2550, the per-frame script-thread dispatcher VISE also hooks):
/// once per game frame, on the game's script thread, drives the target fragment update when the
/// game has paused it. Prologue: push r15/r14/r13/r12/rsi/rdi/rbp/rbx; sub rsp,0x4d8 (19 bytes).
const FN_SCRIPT_TICK: usize = 0x3DE2550;
/// Single proven deformation hook point (v1.1.2 architecture): 0x490AE0(container, ...) transforms
/// [container+0x140] in place inside 0x52A5E00 right before the +0xF4 dirty-mask/copy/upload step.
/// Prologue: push rbp/r15/r14/r13/r12/rsi/rdi/rbx (12 bytes).
const FN_APPLY_VERTS: usize = 0x490AE0;
const PRO_APPLY_ENTRY: [u8; 12] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53];
const PRO_SCRIPT_TICK: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xd8, 0x04, 0x00, 0x00];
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
    container_mesh: usize,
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
    container_mesh: 0,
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

/// Picks a part for the lazy deformation-container creation (Lua `deform_init_wake`): the first id
/// from `BODY_PANELS` that this car's G15 part list actually has (bonnet is preferred). A car with
/// no bonnet (or a different panel set) used to ignore the hard-coded bonnet wake, so its container
/// was never created and deformation did nothing. Returns (signed joaat id, count of body panels
/// present). Cached per vehicle handle: the G15 walk uses VirtualQuery and runs once per car.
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

/// Signed joaat id of a body panel present on the current player's car (for the Lua wake event).
pub fn wake_part_id() -> i32 {
    let Some((image, _)) = crate::find_image() else { return BODY_PANELS[0] as i32; };
    let veh = current_vehicle(image);
    wake_info(image, veh).0
}

/// True while a deformation target (container) is armed for the bass flex.
pub fn is_armed() -> bool {
    STATE.lock().map(|st| st.active && st.container != 0).unwrap_or(false)
}

/// Best-effort chain walk + engine-side container creation for a vehicle whose container is still
/// missing. Returns (container or 0, diagnostic text for the log). Never panics; every pointer is
/// readability-checked before use.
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
// Container-update hooks (0x52A5E00 entry strip, +0x1B4 inject) and bass-driven dent state
// ---------------------------------------------------------------------------------------------

static PATCHES: Mutex<Vec<(usize, Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
static ORIG_INJECT: AtomicUsize = AtomicUsize::new(0);
static ORIG_ENTRY: AtomicUsize = AtomicUsize::new(0);
static ORIG_SOLVE: AtomicUsize = AtomicUsize::new(0);
static ORIG_COLL: AtomicUsize = AtomicUsize::new(0);
static ORIG_SYNC: AtomicUsize = AtomicUsize::new(0);
static ORIG_XFORM: AtomicUsize = AtomicUsize::new(0);
static ORIG_RENDER_SYNC: AtomicUsize = AtomicUsize::new(0);
static ORIG_RENDER_NODE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SOFT_COMMIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_OWNER_UPDATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_APPLY: AtomicUsize = AtomicUsize::new(0);
static ORIG_FRAG_UPDATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SCRIPT_TICK: AtomicUsize = AtomicUsize::new(0);
/// Cached fragment pointer of the target container (container+0x250 owner -> +0x170 fragment),
/// validated once per container with VirtualQuery; 0 until known.
static FRAG_PTR: AtomicUsize = AtomicUsize::new(0);
static FRAG_CONT: AtomicUsize = AtomicUsize::new(0);
/// Time of the last fragment update (seconds, f64 bits) and the game image base for the ticker.
static LAST_FRAG_BITS: AtomicU64 = AtomicU64::new(0);
/// Fragment update calls this second (diagnostic).
static FRAG_N: AtomicU32 = AtomicU32::new(0);
/// Render node calls this second: [pose-fit, vertex-upload] (diagnostic).
static RN_POSE: AtomicU32 = AtomicU32::new(0);
static RN_UPLOAD: AtomicU32 = AtomicU32::new(0);
static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static TARGET_CONT: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// True while Lua wants the effect on (set on deform_op on=true, cleared on on=false / timeout).
static ARM_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Old containers (vehicle/container switch) that need one clean publish pass so the game's
/// committed copy +0x150 drops our last delta. The hook at +0x1B4 fires for every vehicle's
/// container, so a slot is restored without touching any vertex.
const RESTORE_SLOTS: usize = 8;
/// Containers whose +0xF4 bit 0 we set (cleared at the start of the next 0x52A5E00 call for that
/// container, i.e. after the render commit of the frame that used it, never before it).
const OUR_F4_SLOTS: usize = 4;
static OUR_F4: [AtomicUsize; OUR_F4_SLOTS] = [const { AtomicUsize::new(0) }; OUR_F4_SLOTS];
static OUR_F4_ANY: AtomicBool = AtomicBool::new(false);
static RESTORE_CONT: [AtomicUsize; RESTORE_SLOTS] = [const { AtomicUsize::new(0) }; RESTORE_SLOTS];
/// Roof-glass static parts of old containers queued for a clean restore pass (part, base, cnt).
static RESTORE_GLASS: [Mutex<Vec<(usize, usize, usize)>>; RESTORE_SLOTS] = [const { Mutex::new(Vec::new()) }; RESTORE_SLOTS];
static RESTORE_GLASS_SET: [AtomicBool; RESTORE_SLOTS] = [const { AtomicBool::new(false) }; RESTORE_SLOTS];
static RESTORE_WROTE_F4: [AtomicBool; RESTORE_SLOTS] = [const { AtomicBool::new(false) }; RESTORE_SLOTS];
static RESTORE_TS: [AtomicU64; RESTORE_SLOTS] = [const { AtomicU64::new(0) }; RESTORE_SLOTS];

/// Peak panel travel at 100% (m): roof, bonnet/boot, doors/wings, bumpers.
const GROUP_TARGET: [f32; 4] = [0.020, 0.012, 0.016, 0.008];
const GROUP_NAMES: [&str; 4] = ["roof", "bon/tb", "side", "bumper"];
/// Auto-calibration limits (one-time per car layout in compute_weights).
const MAX_GAIN: f32 = 2.5;
const WEAK_PEAK: f32 = 0.35;
const MIN_STRONG: u32 = 4;
const ABSENT_PEAK: f32 = 0.25;
/// Flagged parts smaller than this are skipped (the 8-vertex flagged parts are seats / mirrors /
/// small boxes, not body panels; weighting them made the seats bounce with the roof).
const MIN_PART_VERTS: usize = 12;
/// Static parts in the roof region (panoramic glass roof / headliner) are weighted with the roof
/// group regardless of size; they are made copyable only during the game's mask/copy step.
const MIN_GLASS_VERTS: usize = 3;
/// When a group is missing on a car, its drive goes to the first present group in this order.
const REROUTE_PREF: [[usize; 2]; 4] = [[1, 2], [2, 0], [1, 3], [2, 1]];
/// Collision-damage mask: a vertex keeps full bass flex until it has moved DMG_LO from its bind-pose
/// position, fades out smoothly up to DMG_HI, and stays untouched beyond that. Game collision damage
/// shifts even lightly damaged panels by 10-25 cm, so the thresholds are generous: only genuinely
/// crumpled geometry (beyond 35 cm) is frozen.
const DMG_LO: f32 = 0.08;
const DMG_HI: f32 = 0.35;
/// Auto-fix of collision damage that did not come from the bass delta (the game's own damage is the
/// base we strip back to every frame): a non-rigid displacement from the bind pose above REPAIR_LO
/// is remembered as the panel's new shape with its length capped at REPAIR_CLAMP (so the post-hit
/// look is kept, only limited in depth, and the panel does not return to the pristine shape).
/// Smaller dents (<= REPAIR_LO) are left untouched. Rigidly transformed parts (open doors, boot lid,
/// bonnet) are detected and skipped so opening a door never fights the game's part transform.
const REPAIR_LO: f32 = 0.035;
const REPAIR_CLAMP: f32 = 0.12;
/// Rigid-part test: radial distances from the part centroid must be preserved within this tolerance,
/// and the displacement field must vary across the part (rotation/opening, not a uniform shift).
const RIGID_TOL: f32 = 0.025;
/// Minimum variation of the displacement field across a part for the rigid-motion test (a uniform
/// shift is damage, a rotation/opening has varying displacement vectors).
const RIGID_VAR_MIN: f32 = 0.01;
/// Rotation angle (rad) above which a part's rigid fit is treated as a moving part (open door, boot
/// lid, bonnet) rather than collision damage; below it the fit is ignored and displacement from bind
/// is capped as damage.
const ROT_MIN: f32 = 0.08;
/// Safety limit: a part whose vertices moved further than this from bind is left completely alone,
/// so a corrupt fit or an exploded mesh can never teleport vertices. Parts the game destroyed/
/// detached are detected by their container state byte (state & 7 == 5) and skipped as well.
const DETACH_DISP: f32 = 1.50;
/// Whole-panel motion guard: if the median vertex of a part moved more than this from the bind
/// pose, the part is not a local dent but a panel the game is moving/opening/detaching (a flapping
/// hood, boot lid, door, or a heavily shifted collision panel). It is left completely to the game
/// (no bass delta, no autofix), so the mod never fights the game's physics and tears it off.
const PART_MOVE_LO: f32 = 0.04;
/// Auto-fix never corrects a vertex by more than this in one frame. The dent cap itself is
/// REPAIR_CLAMP (12 cm); a larger correction means a whole panel moved and must not be yanked back.
const MAX_FIX_OFF: f32 = 0.20;
/// Deltas below this (0.8 mm) are not worth an upload pass (the game's own mask threshold is 2 mm).
const UPLOAD_DELTA_EPS: f32 = 0.0008;
/// Integrity check tolerance at strip (m): the game must not have changed +0x140 between inject and strip.
const STRIP_TOL: f32 = 5e-4;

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
    mesh: usize,
    parts_ptr: usize,
    /// Per-part state byte array pointer (container+0x130): validated once per layout, never per frame
    /// (VirtualQuery costs ~1 ms in this process).
    states_ptr: usize,
    p140: usize,
    vcount: u32,
    nparts: usize,
    layout_ok: bool,
    /// Delta currently present in +0x140 (non-zero only between the inject and strip hooks).
    frame_delta: Vec<[f32; 3]>,
    /// Exact vertex value we wrote at inject (integrity check at strip).
    last_written: Vec<[f32; 3]>,
    /// Bind-pose positions when has_bind (for the collision-damage mask).
    bind_pos: Vec<[f32; 3]>,
    bind_mesh: usize,
    bind_cont: usize,
    has_bind: bool,
    /// Per-part mode for the current frame: 0 = normal, 1 = rigidly moved (open door/boot/bonnet),
    /// 2 = detached/destroyed by the game (far from bind; left untouched).
    part_mode: Vec<u8>,
    /// Per-part best-fit rigid transform bind -> current (R row-major 9 + t 3) and its rotation angle.
    part_xf: Vec<[f32; 12]>,
    part_rot: Vec<f32>,
    /// True while any non-rigid collision damage is remembered this frame (keeps the target armed).
    repair_any: bool,
    /// Max total offset (repair + bass delta) published by the last pass that ran.
    pub_off: f32,
    /// Per-frame seen stamps (a vertex index shared by overlapping parts is processed once) and the
    /// list of vertices written this frame (strip touches only these).
    seen: Vec<u32>,
    gen: u32,
    touched: Vec<usize>,
    vdir: Vec<[f32; 3]>,
    vwt: Vec<f32>,
    vtgt: Vec<f32>,
    vgrp: Vec<u8>,
    flagged: Vec<(usize, usize, usize)>,
    /// Static (flags bit0 = 0) parts detected as roof glass: weighted with the roof group and made
    /// copyable only during the game's mask/copy step (the bit is cleared right after the call).
    extra: Vec<(usize, usize, usize)>,
    glass_set: bool,
    /// Diagnostic snapshot of mesh+0x20 per-part entries (stride 0x30): flags u16, record index u16
    /// at +2, base index u16 at +6.
    mf_flags: Vec<u16>,
    mf_rec: Vec<u16>,
    mf_base: Vec<u16>,
    /// Previous frame's (mode, state byte) per flagged+extra part: logs one line whenever a part's
    /// mode or game state changes (with the reason/displacement).
    prev_modes: Vec<(u8, u8)>,
    /// Bounding box of the target car's flagged vertices (for logging matching fragments).
    bbox: [f32; 6],
    scan: Vec<(usize, usize, usize)>,
    weights_ready: bool,
    groups: usize,
    static_parts: usize,
    calib: [GroupCalib; 4],
    moved_g: [u32; 4],
    max_g: [f32; 4],
    dead_t: [f32; 4],
    ox: [f32; 4],
    ov: [f32; 4],
    beat_phase: f32,
    beat_pulse: f32,
    beat_prev: f32,
    /// Slow follower of the side (doors/wings) drive: subtracted before the modal oscillator so the
    /// doors flex in and out around their flush rest pose instead of sitting deflected outward.
    side_dc: f32,
    env_slow: f32,
    sub_slow: f32,
    kick_slow: f32,
    have_time: bool,
    last_call: Instant,
    active: bool,
    dumped: bool,
    last_force: Option<Instant>,
    calls: u32,
    forces: u32,
    prev_max: f32,
    committed_nonzero: bool,
    committed_touched: usize,
    /// Frame handoff between inject (0x52A5E00+0x1B4) and the next frame entry strip, both on the game thread.
    pending: bool,
    /// Our delta was stripped after 0x52A5E00 and must be re-applied when 0x52A5B60 returns.
    delta_out: bool,
    /// Door/panel watch (diagnostic): clean +0x140 snapshot at the previous checkpoint and logger.
    watch_prev: Vec<[f32; 3]>,
    watch_ready: bool,
    watch_last: [f64; 4],
    watch_logs: u32,
    frame_wrote_f4: bool,
    frame_pass: bool,
    frame_quiet: bool,
    last_log: Instant,
    last_msg: String,
    // per-second diagnostics
    cut_v: u32,
    fade_v: u32,
    strip_mismatch: u32,
    strip_err_mm: f32,
    inj_ns: u64,
    strip_ns: u64,
    frame_n: u32,
    /// Solver passes (0x54F43F0) that stripped and re-applied our delta this second (diagnostics).
    sstrip_n: u32,
    /// Max |+0x150 - +0x140| at the touched vertices right after 0x52A5E00 (0 = copy committed).
    p150_err: f32,
}
static DENT: LazyLock<Mutex<DentState>> = LazyLock::new(|| Mutex::new(DentState {
    container: 0, mesh: 0, parts_ptr: 0, states_ptr: 0, p140: 0, vcount: 0, nparts: 0, layout_ok: false,
    frame_delta: Vec::new(), last_written: Vec::new(), bind_pos: Vec::new(), bind_mesh: 0, bind_cont: 0, has_bind: false,
    seen: Vec::new(), gen: 0, touched: Vec::new(),
    vdir: Vec::new(), vwt: Vec::new(), vtgt: Vec::new(), vgrp: Vec::new(), flagged: Vec::new(),
    extra: Vec::new(), glass_set: false, mf_flags: Vec::new(), mf_rec: Vec::new(), mf_base: Vec::new(), prev_modes: Vec::new(), bbox: [0.0; 6],
    part_mode: Vec::new(), part_xf: Vec::new(), part_rot: Vec::new(), repair_any: false, pub_off: 0.0, scan: Vec::new(),
    weights_ready: false, groups: 0, static_parts: 0, calib: [GroupCalib::default(); 4],
    moved_g: [0; 4], max_g: [0.0; 4], dead_t: [0.0; 4], ox: [0.0; 4], ov: [0.0; 4], beat_phase: 0.0, beat_pulse: 0.0, beat_prev: 0.0,
    side_dc: 0.0, env_slow: 0.0, sub_slow: 0.0, kick_slow: 0.0, have_time: false, last_call: Instant::now(),
    active: false, dumped: false, last_force: None, calls: 0, forces: 0,
    prev_max: 0.0, committed_nonzero: false, committed_touched: 0,
    pending: false, delta_out: false, watch_prev: Vec::new(), watch_ready: false, watch_last: [-10.0; 4], watch_logs: 0, frame_wrote_f4: false, frame_pass: false, frame_quiet: false,
    last_log: Instant::now() - Duration::from_secs(99), last_msg: String::new(),
    cut_v: 0, fade_v: 0, strip_mismatch: 0, strip_err_mm: 0.0, inj_ns: 0, strip_ns: 0, frame_n: 0, sstrip_n: 0, p150_err: 0.0,
}));
/// Minimum interval between forced dirty-mask/upload passes ([container+0xF4]=1). The game's
/// render-side container update (vtable+0x18) is expensive, so the deformed vertex array is
/// published at this rate instead of on every update (25 Hz still looks smooth).
static UPLOAD_MS: AtomicU64 = AtomicU64::new(40);
/// `bass_fg_fix` config key, read once at install: when a frame-generation module is loaded this
/// switches the deformation oscillators to the low-frequency FG profile.
static FG_FIX_ON: AtomicBool = AtomicBool::new(true);
// timing diagnostics (per-second averages in the log): our inject and strip work, and op_cmd (50 Hz events)
static OP_NS: AtomicU64 = AtomicU64::new(0);
static OP_N: AtomicU64 = AtomicU64::new(0);
static STR_BITS: AtomicU32 = AtomicU32::new(0x3F4CCCCD); // 0.8f32
static PUNCH_BITS: AtomicU32 = AtomicU32::new(0);
static SUB_BITS: AtomicU32 = AtomicU32::new(0);
static KICK_BITS: AtomicU32 = AtomicU32::new(0);
static CLICK_BITS: AtomicU32 = AtomicU32::new(0);
static BEAT_BITS: AtomicU32 = AtomicU32::new(0);
/// Visual suspension heave in metres (signed, sent by Lua in deform_op "susp"), clamped in inject.
static SUSP_BITS: AtomicU32 = AtomicU32::new(0);
/// Vehicle speed in m/s from Lua (deform_op "spd"), for the door/panel watch log.
static SPD_BITS: AtomicU32 = AtomicU32::new(0);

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

/// Best-fit rigid transform bind -> cur using Horn's quaternion method (pure, unit-tested).
/// Returns (R row-major 3x3, translation t, rotation angle in radians).
fn rigid_fit(bind: &[[f32; 3]], cur: &[[f32; 3]]) -> ([f32; 9], [f32; 3], f32) {
    let ident = ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], [0.0f32; 3], 0.0f32);
    let n = bind.len().min(cur.len());
    let ok = |i: usize| -> bool {
        let b = bind[i]; let c = cur[i];
        b[0].is_finite() && b[1].is_finite() && b[2].is_finite() && c[0].is_finite() && c[1].is_finite() && c[2].is_finite()
    };
    let mut cb = [0.0f32; 3]; let mut cc = [0.0f32; 3]; let mut cnt = 0usize;
    for i in 0..n {
        if !ok(i) { continue; }
        for k in 0..3 { cb[k] += bind[i][k]; cc[k] += cur[i][k]; }
        cnt += 1;
    }
    if cnt < 3 { return ident; }
    let inv = 1.0 / cnt as f32;
    for k in 0..3 { cb[k] *= inv; cc[k] *= inv; }
    let mut s = [[0.0f32; 3]; 3];
    for i in 0..n {
        if !ok(i) { continue; }
        for r in 0..3 {
            let br = bind[i][r] - cb[r];
            for k in 0..3 { s[r][k] += br * (cur[i][k] - cc[k]); }
        }
    }
    let (sxx, sxy, sxz) = (s[0][0], s[0][1], s[0][2]);
    let (syx, syy, syz) = (s[1][0], s[1][1], s[1][2]);
    let (szx, szy, szz) = (s[2][0], s[2][1], s[2][2]);
    let n4 = [
        [sxx + syy + szz, syz - szy, szx - sxz, sxy - syx],
        [syz - szy, sxx - syy - szz, sxy + syx, szx + sxz],
        [szx - sxz, sxy + syx, -sxx + syy - szz, syz + szy],
        [sxy - syx, szx + sxz, syz + szy, -sxx - syy + szz],
    ];
    let mut scale = 0.0f32;
    for row in &s { for &v in row { if v.abs() > scale { scale = v.abs(); } } }
    let shift = scale * 4.0 + 1e-6;
    let mut q = [1.0f32, 0.0, 0.0, 0.0];
    for _ in 0..48 {
        let mut nq = [0.0f32; 4];
        for i in 0..4 {
            let mut v = q[i] * shift;
            for j in 0..4 { v += n4[i][j] * q[j]; }
            nq[i] = v;
        }
        let l = (nq[0] * nq[0] + nq[1] * nq[1] + nq[2] * nq[2] + nq[3] * nq[3]).sqrt();
        if !l.is_finite() || l < 1e-9 { return ident; }
        for k in 0..4 { q[k] = nq[k] / l; }
    }
    let (w, x, y, z) = (q[0], q[1], q[2], q[3]);
    let r = [
        1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y),
        2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x),
        2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y),
    ];
    let t = [
        cc[0] - (r[0] * cb[0] + r[1] * cb[1] + r[2] * cb[2]),
        cc[1] - (r[3] * cb[0] + r[4] * cb[1] + r[5] * cb[2]),
        cc[2] - (r[6] * cb[0] + r[7] * cb[1] + r[8] * cb[2]),
    ];
    let angle = 2.0 * w.abs().clamp(0.0, 1.0).acos();
    (r, t, angle)
}

/// Auto-fix of one vertex (pure, unit-tested): returns (visible base position, remembered offset
/// length, damaged flag). `rigid` marks a part that the game moved rigidly (open door/boot/bonnet):
/// its vertices are left exactly as the game has them. Otherwise a displacement from bind above
/// REPAIR_LO is remembered with its length capped at REPAIR_CLAMP; smaller dents stay as they are.
fn autofix_vertex(cur: [f32; 3], bind: [f32; 3], rigid: bool) -> ([f32; 3], f32, bool) {
    if rigid { return (cur, 0.0, false); }
    let d = [cur[0] - bind[0], cur[1] - bind[1], cur[2] - bind[2]];
    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !dl.is_finite() || dl <= REPAIR_LO {
        return (cur, 0.0, false);
    }
    let k = if dl > REPAIR_CLAMP { REPAIR_CLAMP / dl } else { 1.0 };
    let off = [d[0] * k, d[1] * k, d[2] * k];
    ([bind[0] + off[0], bind[1] + off[1], bind[2] + off[2]], (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt(), true)
}

/// Bass flex weight multiplier for a vertex that collision damage moved `disp` metres away from its
/// bind-pose position: 1 on intact geometry, fading to 0 on crumpled panels (pure, unit-tested).
#[inline]
fn damage_factor(disp: f32) -> f32 {
    if !disp.is_finite() { return 0.0; }
    1.0 - smoothstep(DMG_LO, DMG_HI, disp)
}

/// Decide whether the game's dirty-mask/upload pass runs this frame and whether we must set +0xF4.
/// The game reads +0xF4 as "non-zero" and uses bit 0x4 for its own damage uploads, so we never
/// overwrite a non-zero value; we only set 1 when it is 0 (and the strip hook takes our 1 back).
/// Returns (value to write or None, pass runs this frame).
fn pass_decision(cur_f4: u32, want_pass: bool, interval_ok: bool, force_restore: bool) -> (Option<u32>, bool) {
    if cur_f4 != 0 { return (None, true); }
    if want_pass && (interval_ok || force_restore) { return (Some(1), true); }
    (None, false)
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

/// Modal frequencies (Hz) of the four response groups (roof, bonnet/boot, doors/wings, bumpers).
/// Without frame generation the panels keep their original 2/4/6/8 Hz. With FG the vertex flex has
/// no motion vectors and the generator interpolates linearly between base frames, so a 6-8 Hz flex
/// sampled at 30-35 base fps (4-5 frames per cycle, 16-29% linear-interpolation error) turns into
/// fast jitter/smear. In FG mode the frequencies follow the base fps at low ratios instead (the
/// error (2*pi*f*dt)^2/8 depends only on the base frame interval, not on the 2x..6x multiplier),
/// with caps so the panels never look frantic on a high-refresh base.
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

/// BPM-synced beat pulse step (pure, unit-tested). The analyzer's beat envelope locks the phase on
/// real onsets; the local phase keeps a steady pulse at the measured BPM between game frames.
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

/// Update the "p150 may still hold our delta" bookkeeping after an upload pass (pure, unit-tested).
/// The flag is sticky while the effect is active: a later pass whose delta fell below the upload
/// threshold must NOT clear it, otherwise the quiet restore pass could be skipped and a residual
/// dent (the last published delta, up to a few mm) would stay in the committed render copy.
fn update_committed(committed_nonzero: &mut bool, committed_touched: &mut usize, pass: bool, clean: bool, max_off: f32, dirty_n: usize) {
    if !pass || clean { return; }
    if max_off > 0.0001 {
        *committed_nonzero = true;
        if dirty_n > 0 { *committed_touched = dirty_n; }
    }
}

/// base + delta for finite values (None for NaN/Inf, so garbage is never written).
#[inline]
fn add_delta(base: [f32; 3], d: [f32; 3]) -> Option<[f32; 3]> {
    for k in 0..3 {
        if !base[k].is_finite() || !d[k].is_finite() { return None; }
    }
    Some([base[0] + d[0], base[1] + d[1], base[2] + d[2]])
}

/// cur - delta for a finite vertex (inverse of add_delta).
#[inline]
fn sub_delta(cur: [f32; 3], d: [f32; 3]) -> Option<[f32; 3]> {
    if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { return None; }
    Some([cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]])
}

// +0xF4 is a 4-byte aligned bit field shared with the game (bit 0x4 = its damage upload). All our
// accesses go through atomics: we only ever set bit 0 from 0 and clear only bit 0, never touching
// the game's bits even if it sets one between our read and write.
#[inline]
unsafe fn f4_load(container: usize) -> u32 {
    (*( (container + OFF_CONT_F4) as *const AtomicU32)).load(Ordering::Acquire)
}
#[inline]
unsafe fn f4_try_set_ours(container: usize) -> bool {
    (*( (container + OFF_CONT_F4) as *const AtomicU32))
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
}
#[inline]
unsafe fn f4_clear_ours(container: usize) {
    (*( (container + OFF_CONT_F4) as *const AtomicU32)).fetch_and(!1u32, Ordering::AcqRel);
}

fn mark_our_f4(container: usize) {
    for s in &OUR_F4 {
        if s.load(Ordering::Relaxed) == container { return; }
    }
    for s in &OUR_F4 {
        if s.compare_exchange(0, container, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            OUR_F4_ANY.store(true, Ordering::Release);
            return;
        }
    }
}

/// Clear our bit 0 on the container if we set it in its previous frame (keeps the game's bits).
unsafe fn clear_our_f4(container: usize) {
    if !OUR_F4_ANY.load(Ordering::Relaxed) { return; }
    for s in &OUR_F4 {
        if s.load(Ordering::Acquire) == container {
            f4_clear_ours(container);
            s.store(0, Ordering::Release);
        }
    }
}

/// Write `base + delta` for every non-zero delta and remember the exact value written; returns the
/// number of vertices changed. Pure version of the inject loop (unit-tested).
#[cfg(test)]
fn apply_frame_delta_pure(arr: &mut [[f32; 3]], delta: &mut [[f32; 3]], written: &mut [[f32; 3]]) -> usize {
    let mut n = 0;
    for v in 0..arr.len().min(delta.len()) {
        let d = delta[v];
        if d == [0.0; 3] { continue; }
        match add_delta(arr[v], d) {
            Some(w) => { arr[v] = w; if v < written.len() { written[v] = w; } n += 1; }
            None => { delta[v] = [0.0; 3]; }
        }
    }
    n
}

/// Inverse of apply_frame_delta_pure: returns (stripped, max |cur - written| in metres, mismatches).
#[cfg(test)]
fn strip_frame_delta_pure(arr: &mut [[f32; 3]], delta: &mut [[f32; 3]], written: &[[f32; 3]]) -> (usize, f32, u32) {
    let mut n = 0; let mut max_err = 0.0f32; let mut bad = 0u32;
    for v in 0..arr.len().min(delta.len()) {
        let d = delta[v];
        if d == [0.0; 3] { continue; }
        if v < written.len() {
            let (c, w) = (arr[v], written[v]);
            let e = ((c[0] - w[0]).powi(2) + (c[1] - w[1]).powi(2) + (c[2] - w[2]).powi(2)).sqrt();
            if e.is_finite() && e > max_err { max_err = e; }
            if !(e <= STRIP_TOL) { bad += 1; }
        }
        if let Some(b) = sub_delta(arr[v], d) { arr[v] = b; n += 1; }
        delta[v] = [0.0; 3];
    }
    (n, max_err, bad)
}

#[inline]
fn up_dir(x: f32, y: f32) -> [f32; 3] {
    let d = [-x * 0.06, y, 1.0];
    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    [d[0] / dl, d[1] / dl, d[2] / dl]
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

/// Same as compute_weights, plus `extra` parts (static roof-glass parts) whose vertices always get
/// weights regardless of their vertex count.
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

/// The bind-pose vertex array must describe the same car as the working vertices. Collision damage
/// can crush the working cloud by half a metre or more, so the check validates the bind array itself
/// (finite, plausible car dimensions, near the working cloud) and only requires a minority of
/// vertices to still be close to bind; junk pointers / wrong layouts are rejected with a reason.
fn bind_check(bind: &[[f32; 3]], work: &[[f32; 3]], flagged: &[(usize, usize, usize)]) -> Result<(), String> {
    for &(_idx, b, cnt) in flagged {
        if b >= bind.len() || b + cnt > bind.len() { continue; }
        for v in b..b + cnt {
            let p = bind[v];
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { return Err("non-finite bind vertex".into()); }
        }
    }
    let Some((bmin, bmax)) = cloud_bbox(bind, flagged) else { return Err("no finite bind bbox".into()); };
    let Some((wmin, wmax)) = cloud_bbox(work, flagged) else { return Err("no finite work bbox".into()); };
    for k in 0..3 {
        let bs = bmax[k] - bmin[k];
        if !bs.is_finite() || bs < 0.15 || bs > 20.0 {
            return Err(format!("bind size axis {k} {bs:.2}m out of range"));
        }
        let bc = 0.5 * (bmax[k] + bmin[k]);
        let wc = 0.5 * (wmax[k] + wmin[k]);
        if (bc - wc).abs() > 8.0 {
            return Err(format!("bind centre axis {k} is {:.1}m from work", (bc - wc).abs()));
        }
    }
    let mut total = 0usize;
    let mut near = 0usize;
    for &(_idx, b, cnt) in flagged {
        if b >= bind.len() || b + cnt > bind.len() || b + cnt > work.len() { continue; }
        for v in b..b + cnt {
            let (p, q) = (bind[v], work[v]);
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
            if !q[0].is_finite() || !q[1].is_finite() || !q[2].is_finite() { continue; }
            total += 1;
            let d2 = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2);
            if d2 <= 4.0 { near += 1; } // within 2 m of the working vertex
        }
    }
    if total == 0 || near * 10 < total {
        return Err(format!("only {near}/{total} vertices near bind"));
    }
    Ok(())
}

#[cfg(test)]
fn bind_plausible(bind: &[[f32; 3]], work: &[[f32; 3]], flagged: &[(usize, usize, usize)]) -> bool {
    bind_check(bind, work, flagged).is_ok()
}

/// One-time (per car layout) shape precompute.
/// The container parts are big mesh chunks that overlap and duplicate each other's vertices (p0 = the
/// whole body shell; p29/30/32/33/34/35/37/38 duplicate p0's side vertices, and the front/rear slabs
/// share the B-pillar vertices), so the weight is a pure function of the vertex position in the car's
/// local space: every copy of the same point gets exactly the same displacement and the seams stay
/// welded. Edges / attachment points stay fixed; only panel interiors flex. Four response groups get
/// their own modal oscillator (different natural frequency and damping, driven by different parts of
/// the bass signal - see inject_target):
///   0 roof            middle of the roof, upper shell, centre width       vertical  20 mm at 100%
///   1 bonnet / boot   front / rear upper panels, centre, edges fixed      vertical  12 mm
///   2 doors / wings   outer skin (|x| > 0.32 hx), between the arches      X in/out  16 mm
///   3 bumpers / sills front / rear faces, mounting edge and corners fixed Y in/out   8 mm
/// Weights come from the mesh's bind-pose array when it passes bind_check; otherwise from the clean
/// working base (and the damage mask is disabled). p140 is always the clean base here (our delta is
/// removed by the strip hook at the end of every frame).
unsafe fn build_weights(st: &mut DentState, p140: usize, maxv: usize, flagged: &[(usize, usize, usize)], _static_n: &usize, mesh: usize, parts: usize, nparts: usize) -> bool {
    if maxv == 0 { return false; }
    let mut basepos = vec![[0.0f32; 3]; maxv];
    for i in 0..maxv {
        let cur = read_v3(p140 + i * 0x10);
        basepos[i] = if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() { cur } else { [0.0; 3] };
    }
    static VERTS_CONT: AtomicUsize = AtomicUsize::new(0);
    if VERTS_CONT.load(Ordering::Relaxed) != st.container {
        VERTS_CONT.store(st.container, Ordering::Relaxed);
        let mut vs = String::new();
        for &(idx, b, n) in flagged {
            if n < MIN_PART_VERTS { continue; }
            vs.push_str(&format!(" | p{idx}:"));
            let show = n.min(24);
            for v in b..b + show {
                let p = basepos[v];
                vs.push_str(&format!(" {:.2},{:.2},{:.2}", p[0], p[1], p[2]));
            }
            if n > show { vs.push_str(&format!(" ...(+{})", n - show)); }
        }
        crate::log(&format!("deform verts:{}", vs));
    }
    // Prefer the mesh's bind-pose vertex array (12-byte stride, pointer at mesh+0x40): collision
    // damage changes the working vertices and would otherwise shift the bbox/weights. The array is
    // cached per mesh/maxv so a layout rebuild does not repeat the slow VirtualQuery checks.
    let mut src = "work";
    let mut reject = String::new();
    let mut weight_pos = basepos.clone();
    let cache_ok = st.has_bind && st.bind_cont == st.container && st.bind_mesh == mesh && st.bind_pos.len() == maxv;
    if cache_ok {
        weight_pos = st.bind_pos.clone();
        src = "bind";
    } else {
        st.bind_pos.clear();
        st.has_bind = false;
        st.bind_mesh = 0;
        st.bind_cont = 0;
        if mesh != 0 && crate::probe::readable(mesh + 0x40, 8) {
            let bp = rq(mesh + 0x40);
            if bp != 0 && crate::probe::readable(bp, maxv * 12) {
                let mut bind = vec![[0.0f32; 3]; maxv];
                let mut finite = true;
                for i in 0..maxv {
                    let p = [rf(bp + i * 12), rf(bp + i * 12 + 4), rf(bp + i * 12 + 8)];
                    if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { finite = false; break; }
                    bind[i] = p;
                }
                if !finite {
                    reject = "non-finite_bind".into();
                } else {
                    match bind_check(&bind, &basepos, flagged) {
                        Ok(()) => {
                            weight_pos = bind.clone();
                            st.bind_pos = bind;
                            st.has_bind = true;
                            st.bind_mesh = mesh;
                            st.bind_cont = st.container;
                            src = "bind";
                        }
                        Err(why) => { reject = why.replace(' ', "_"); }
                    }
                }
            } else {
                reject = "bind_array_unreadable".into();
            }
        } else {
            reject = "mesh_bind_ptr_unreadable".into();
        }
    }
    let mut bind_diag = String::new();
    if src == "bind" {
        let mut ds: Vec<f32> = Vec::new();
        for &(_idx, b, n) in flagged {
            if b >= maxv || b + n > maxv { continue; }
            for v in b..b + n {
                let (p, q) = (basepos[v], weight_pos[v]);
                ds.push(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
            }
        }
        if !ds.is_empty() {
            ds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let p50 = ds[ds.len() / 2] * 100.0;
            let p90 = ds[ds.len() * 9 / 10] * 100.0;
            let mx = ds[ds.len() - 1] * 100.0;
            bind_diag = format!(" work-bind p50={p50:.2}cm p90={p90:.2}cm max={mx:.2}cm");
        }
    }
    let Some(plan0) = compute_weights(&weight_pos, flagged) else { return false; };
    // Roof glass on panoramic-roof cars is a static part (flags bit0 = 0): the game's copy loop
    // skips it, so it never moved with the roof. Static parts whose vertices form a flat horizontal
    // panel in the roof region (and whose working vertices still match the bind pose) are weighted
    // with the roof group; inject_target sets their copyable bit for the mask/copy step only.
    let [bx0, bx1, by0, by1, bz0, bz1] = plan0.bbox;
    let (gcx, gcy) = (0.5 * (bx0 + bx1), 0.5 * (by0 + by1));
    let (ghx, ghy, glz) = ((0.5 * (bx1 - bx0)).max(0.1), (0.5 * (by1 - by0)).max(0.1), (bz1 - bz0).max(0.05));
    let mut extra: Vec<(usize, usize, usize)> = Vec::new();
    static STATIC_CONT: AtomicUsize = AtomicUsize::new(0);
    let log_static = STATIC_CONT.load(Ordering::Relaxed) != st.container;
    if parts != 0 && nparts > 0 && nparts <= 4096 && crate::probe::readable(parts, nparts * 0x16) {
        let mut slog = String::new();
        for i in 0..nparts {
            let e = parts + i * 0x16;
            let fl = std::ptr::read_unaligned(e as *const u16);
            if fl & 1 != 0 { continue; }
            let cnt = std::ptr::read_unaligned((e + 4) as *const u16) as usize;
            let base = std::ptr::read_unaligned((e + 6) as *const u16) as usize;
            if cnt == 0 || base + cnt > maxv {
                if log_static { slog.push_str(&format!(" | p{i}[fl={fl:#x} cnt={cnt} base={base} out-of-range]")); }
                continue;
            }
            let (mut n_roof, mut n_tot) = (0usize, 0usize);
            let (mut mnx, mut mxx, mut mny, mut mxy, mut mnz, mut mxz) =
                (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
            let mut maxdiff = 0.0f32;
            let mut work_ok = true;
            for v in base..base + cnt {
                let p = weight_pos[v];
                let q = basepos[v];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
                if !q[0].is_finite() || !q[1].is_finite() || !q[2].is_finite() { work_ok = false; continue; }
                n_tot += 1;
                if p[0] < mnx { mnx = p[0]; } if p[0] > mxx { mxx = p[0]; }
                if p[1] < mny { mny = p[1]; } if p[1] > mxy { mxy = p[1]; }
                if p[2] < mnz { mnz = p[2]; } if p[2] > mxz { mxz = p[2]; }
                let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                if d.is_finite() && d > maxdiff { maxdiff = d; }
                let nx = (p[0] - gcx) / ghx;
                let ny = (p[1] - gcy) / ghy;
                let hz = (p[2] - bz0) / glz;
                if hz >= 0.80 && nx.abs() <= 0.85 && ny >= -0.88 && ny <= 0.42 { n_roof += 1; }
            }
            let span = if n_tot > 0 { mxz - mnz } else { 0.0 };
            let frac = if n_tot > 0 { n_roof as f32 / n_tot as f32 } else { 0.0 };
            let in_bbox = n_tot > 0 && mnx >= bx0 - 0.3 && mxx <= bx1 + 0.3 && mny >= by0 - 0.3 && mxy <= by1 + 0.3
                && mnz >= bz0 - 0.1 && mxz <= bz1 + 0.2;
            let glass = n_tot >= MIN_GLASS_VERTS && frac >= 0.60 && span <= 0.28 * glz && work_ok && maxdiff <= 0.05 && in_bbox;
            if log_static {
                slog.push_str(&format!(" | p{i}[fl={fl:#x} cnt={cnt} base={base} roof {n_roof}/{n_tot} span {span:.2} diff {maxdiff:.3} x[{mnx:.2},{mxx:.2}] y[{mny:.2},{mxy:.2}] z[{mnz:.2},{mxz:.2}]{}]",
                    if glass { " GLASS" } else { "" }));
            }
            if glass { extra.push((i, base, cnt)); }
        }
        if log_static {
            STATIC_CONT.store(st.container, Ordering::Relaxed);
            crate::log(&format!("deform static: glass {} parts{}", extra.len(), slog));
        }
    }
    let Some(plan) = (if extra.is_empty() { Some(plan0) } else { compute_weights_ext(&weight_pos, flagged, &extra) }) else { return false; };
    st.bbox = plan.bbox;
    st.extra = extra;
    // One-time structure dump: render object, mesh descriptor fields and container+0x16C map.
    static RENDER_CONT: AtomicUsize = AtomicUsize::new(0);
    if RENDER_CONT.load(Ordering::Relaxed) != st.container {
        RENDER_CONT.store(st.container, Ordering::Relaxed);
        let ro = RENDER_OBJ.load(Ordering::Relaxed);
        let mut rs = String::new();
        if ro != 0 && crate::probe::readable(ro, 0x200) {
            let vt = rq(ro);
            rs.push_str(&format!(" render_obj {ro:#x} vt {vt:#x}"));
            for off in (0..0x200).step_by(8) {
                let v = rq(ro + off);
                if v == 0 { continue; }
                let tag = if v > 0x10000 && crate::probe::readable(v, 8) { "*" } else { "" };
                rs.push_str(&format!(" +{off:x}={v:#x}{tag}"));
            }
        } else {
            rs.push_str(&format!(" render_obj {ro:#x} unreadable"));
        }
        crate::log(&format!("deform render:{rs}"));
        let mut ms = String::new();
        if mesh != 0 && crate::probe::readable(mesh, 0xC0) {
            for off in (0..0xC0).step_by(8) {
                let v = rq(mesh + off);
                if v == 0 { continue; }
                let tag = if v > 0x10000 && crate::probe::readable(v, 8) { "*" } else { "" };
                ms.push_str(&format!(" +{off:x}={v:#x}{tag}"));
            }
        }
        crate::log(&format!("deform mesh:{ms}"));
        let cnt = rd(st.container + 0x16C) as usize;
        let arr = rq(st.container + 0x170);
        let mut es = String::new();
        if cnt > 0 && cnt <= 256 && arr != 0 && crate::probe::readable(arr, cnt * 4) {
            for i in 0..cnt {
                let a = std::ptr::read_unaligned((arr + i * 4) as *const u16);
                let b = std::ptr::read_unaligned((arr + i * 4 + 2) as *const u16);
                es.push_str(&format!(" {i}:{a}->{b}"));
            }
        }
        crate::log(&format!("deform map: count {cnt} entries{es}"));
    }
    st.vwt = plan.vwt;
    st.vdir = plan.vdir;
    st.vtgt = plan.vtgt;
    st.vgrp = plan.vgrp;
    st.flagged = flagged.to_vec();
    st.groups = plan.active_parts;
    st.static_parts = plan.rigid_n;
    st.calib = plan.calib;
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
    gs.push_str(&format!(" | geom dev>15 [{},{},{},{}]", plan.geom_dev[0], plan.geom_dev[1], plan.geom_dev[2], plan.geom_dev[3]));
    let mut ps = String::new();
    for &(idx, b, n) in st.flagged.iter().chain(st.extra.iter()) {
        if b >= maxv || b + n > maxv { continue; }
        let mut cnt = [0u32; 4];
        let mut wmax = 0.0f32;
        for v in b..b + n {
            let w = st.vwt[v];
            if w > 0.05 {
                let g = st.vgrp[v] as usize;
                if g < 4 { cnt[g] += 1; }
            }
            if w > wmax { wmax = w; }
        }
        if cnt.iter().all(|&c| c == 0) { continue; }
        let fl = if parts != 0 && crate::probe::readable(parts + idx * 0x16, 2) {
            std::ptr::read_unaligned((parts + idx * 0x16) as *const u16)
        } else { 0 };
        ps.push_str(&format!(" | p{idx}[fl={fl:#x} n={n} r{} b{} s{} u{} w={wmax:.2}]", cnt[0], cnt[1], cnt[2], cnt[3]));
    }
    // Diagnostics: mesh+0x20 per-part entries (stride 0x30: flags u16, record index u16 at +2, base
    // index u16 at +6) and the container's per-part state bytes. One line per container.
    st.mf_flags.clear(); st.mf_rec.clear(); st.mf_base.clear();
    let mut m20s = String::new();
    if mesh != 0 && crate::probe::readable(mesh, 0x28) {
        let m20 = rq(mesh + 0x20);
        let mcnt = (rd(mesh + 4) as usize).min(4096);
        if m20 != 0 && mcnt > 0 && crate::probe::readable(m20, mcnt * 0x30) {
            for i in 0..mcnt {
                let e = m20 + i * 0x30;
                let fl = std::ptr::read_unaligned(e as *const u16);
                let rec = std::ptr::read_unaligned((e + 2) as *const u16);
                let bas = std::ptr::read_unaligned((e + 6) as *const u16);
                st.mf_flags.push(fl); st.mf_rec.push(rec); st.mf_base.push(bas);
                if fl != 0 {
                    let stb = if st.states_ptr != 0 && i < 256 && crate::probe::readable(st.states_ptr + i, 1) { rb(st.states_ptr + i) } else { 0xFF };
                    m20s.push_str(&format!(" p{i}[fl=0x{fl:x} rec={rec} base={bas} st={stb:#x}]"));
                }
            }
        }
    }
    if !m20s.is_empty() { crate::log(&format!("deform m20: mesh {mesh:#x} entries {}{}", st.mf_flags.len(), m20s)); }
    st.weights_ready = true;
    let rej = if reject.is_empty() { String::new() } else { format!(" bind_reject={reject}") };
    crate::log(&format!("deform weights: parts {} glass {} rigid {} active {} nonzero {}/{} mismatch {} bbox x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}] src={}{}{}{}{}",
        flagged.len(), st.extra.len(), plan.rigid_n, plan.active_parts, plan.nz, plan.nv, plan.mismatch, x0, x1, y0, y1, z0, z1, src, gs, ps, rej, bind_diag));
    true
}

// ---------------------------------------------------------------------------------------------
// Frame hooks: strip at 0x52A5E00 entry, inject at 0x52A5E00+0x1B4
// ---------------------------------------------------------------------------------------------

static PENDING_CONT: AtomicUsize = AtomicUsize::new(0);
static RESTORE_ANY: AtomicBool = AtomicBool::new(false);
/// Second argument of 0x52A5E00 for the target container (the fragment's render object).
static RENDER_OBJ: AtomicUsize = AtomicUsize::new(0);

fn any_envelope() -> bool {
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed)) > 0.0005;
    f(&ENV_BITS) || f(&PUNCH_BITS) || f(&SUB_BITS) || f(&KICK_BITS) || f(&CLICK_BITS) || f(&BEAT_BITS)
}

fn push_restore(container: usize) {
    if container == 0 { return; }
    for s in &RESTORE_CONT {
        if s.load(Ordering::Relaxed) == container { return; }
    }
    for i in 0..RESTORE_SLOTS {
        if RESTORE_CONT[i].compare_exchange(0, container, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            RESTORE_WROTE_F4[i].store(false, Ordering::Release);
            RESTORE_GLASS_SET[i].store(false, Ordering::Release);
            if let Ok(mut g) = RESTORE_GLASS[i].lock() {
                g.clear();
                if let Ok(d) = DENT.lock() {
                    if d.container == container && !d.extra.is_empty() { g.extend_from_slice(&d.extra); }
                }
            }
            RESTORE_TS[i].store(crate::beat::now_s().to_bits(), Ordering::Relaxed);
            RESTORE_ANY.store(true, Ordering::Release);
            return;
        }
    }
}

fn remove_restore(container: usize) {
    if container == 0 || !RESTORE_ANY.load(Ordering::Relaxed) { return; }
    for i in 0..RESTORE_SLOTS {
        if RESTORE_CONT[i].load(Ordering::Acquire) == container {
            if RESTORE_WROTE_F4[i].load(Ordering::Acquire) {
                // A restore frame for this slot is in flight on the game thread; let strip_restore
                // finish it (it takes our bit back and clears the slot).
                continue;
            }
            RESTORE_CONT[i].store(0, Ordering::Release);
            RESTORE_GLASS_SET[i].store(false, Ordering::Release);
            if let Ok(mut g) = RESTORE_GLASS[i].lock() { g.clear(); }
            RESTORE_TS[i].store(0, Ordering::Relaxed);
        }
    }
}

fn is_restore(container: usize) -> bool {
    RESTORE_CONT.iter().any(|s| s.load(Ordering::Relaxed) == container)
}

/// Runs at 0x52A5E00+0x1B4 on the game thread, right after 0x490AE0 transformed the clean base
/// vertices in +0x140 and before the +0xF4 check / dirty mask / vtable+0x18 / copy to +0x150.
/// No VirtualQuery or allocation in the per-frame path (layout pointers are validated only when
/// they change; VirtualQuery costs milliseconds in this process).
/// Diagnostic door/panel watch: compares the clean +0x140 vertices of every flagged part with the
/// snapshot taken at the previous checkpoint and logs which parts moved and by how much, with the
/// current vehicle speed. Checkpoints: entry (after the previous delta was stripped, before the
/// game's damage/pose/transform steps) -> update (start of our inject, after those steps) ->
/// postupdate (right after our delta is stripped again, after mask/copy/vtable+0x18) -> fragend
/// (after the rest of 0x52A5B60: render-instance sync 0x48F230, owner update 0x14002EB40,
/// container follow-up 0x48EC60) -> entry (next frame: everything between frames). If the doors
/// drift again, the stage name tells exactly which game step moved the vertices.
unsafe fn watch_check(st: &mut DentState, p140: usize, stage: &str, container: usize, subtract_ours: bool) {
    if p140 == 0 { return; }
    let n = st.frame_delta.len();
    if n == 0 { return; }
    if !st.watch_ready || st.watch_prev.len() != n {
        st.watch_prev = vec![[0.0f32; 3]; n];
        for v in 0..n { st.watch_prev[v] = read_v3(p140 + v * 0x10); }
        st.watch_ready = true;
        return;
    }
    let mut s = String::new();
    for pass in 0..2 {
        let list_len = if pass == 0 { st.flagged.len() } else { st.extra.len() };
        for li in 0..list_len {
            let (pidx, base, cnt) = if pass == 0 { st.flagged[li] } else { st.extra[li] };
            if cnt == 0 || base + cnt > n { continue; }
            let mut mx = 0.0f32;
            let mut mean = [0.0f32; 3];
            let mut m = 0usize;
            for v in base..base + cnt {
                let raw = read_v3(p140 + v * 0x10);
                if !raw[0].is_finite() || !raw[1].is_finite() || !raw[2].is_finite() { continue; }
                // While our temporary delta sits in +0x140 (old 1.1.5 pipeline: from inject until the
                // next entry strip), subtract it so the watch always compares the clean game base.
                let cur = if subtract_ours && v < st.frame_delta.len() {
                    let d = st.frame_delta[v];
                    [raw[0] - d[0], raw[1] - d[1], raw[2] - d[2]]
                } else { raw };
                let prev = st.watch_prev[v];
                let d = [cur[0] - prev[0], cur[1] - prev[1], cur[2] - prev[2]];
                let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if dist > mx { mx = dist; }
                mean[0] += d[0]; mean[1] += d[1]; mean[2] += d[2];
                m += 1;
                st.watch_prev[v] = cur;
            }
            if m > 0 && mx * 100.0 >= 0.5 {
                let stb = if st.states_ptr != 0 && pidx < st.nparts { rb(st.states_ptr + pidx) } else { 0xFF };
                let mf = st.mf_flags.get(pidx).copied().unwrap_or(0);
                let fl = if st.parts_ptr != 0 { std::ptr::read_unaligned((st.parts_ptr + pidx * 0x16) as *const u16) } else { 0 };
                s.push_str(&format!(" p{pidx}[d={:.1}cm mean=({:+.1},{:+.1},{:+.1}) st={stb:#x} fl={fl:#x} m20=0x{mf:x}]",
                    mx * 100.0, mean[0] / m as f32 * 100.0, mean[1] / m as f32 * 100.0, mean[2] / m as f32 * 100.0));
            }
        }
    }
    let now_s = crate::beat::now_s();
    let si = match stage { "entry" => 0usize, "update" => 1, "postupdate" => 2, _ => 3 };
    if !s.is_empty() && now_s - st.watch_last[si] >= 0.35 && st.watch_logs < 500 {
        st.watch_last[si] = now_s;
        st.watch_logs += 1;
        let spd = f32::from_bits(SPD_BITS.load(Ordering::Relaxed));
        crate::log(&format!("deform watch [{stage}] cont {container:#x} spd {spd:.2} t {now_s:.1}:{s}"));
    }
}

/// Locks DENT and runs watch_check at `+0x140` of `container` for the armed target.
unsafe fn watch_at(container: usize, stage: &str, subtract_ours: bool) {
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    if p140 == 0 { return; }
    if let Ok(mut g) = DENT.lock() {
        let st: &mut DentState = &mut g;
        if st.container == container && st.layout_ok {
            watch_check(st, p140, stage, container, subtract_ours);
        }
    }
}

/// v1.1.2 delta bookkeeping: remove the previous call's bass/susp delta from the working array
/// AFTER the game transformed [container+0x140] this frame (0x490AE0 already ran). This mirrors
/// the proven v1.1.2 `bx = cur - d_prev` math: whatever the game did to the vertices stays, only
/// our old offset is taken back before the new offset is computed on the clean base.
unsafe fn undo_prev_delta(container: usize) {
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    if !st.pending { return; }
    let old = st.container;
    let p140 = if old == container && st.p140 != 0 { st.p140 } else if old != 0 { rq(old + OFF_CONT_VERT_WORK) } else { 0 };
    if p140 != 0 && !st.touched.is_empty() && !st.frame_delta.is_empty() {
        let touched = std::mem::take(&mut st.touched);
        for &v in &touched {
            if v >= st.frame_delta.len() { continue; }
            let d = st.frame_delta[v];
            if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
            let p = p140 + v * 0x10;
            let cur = read_v3(p);
            if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() {
                write_v3(p, [cur[0] - d[0], cur[1] - d[1], cur[2] - d[2]]);
            }
            st.frame_delta[v] = [0.0; 3];
        }
        st.touched = touched;
        st.touched.clear();
    }
    st.pending = false;
    let _ = PENDING_CONT.compare_exchange(old, 0, Ordering::AcqRel, Ordering::Relaxed);
}

/// The one deformation hook: after 0x490AE0 transformed +0x140, undo our previous delta, compute
/// the new bass/susp delta on the clean game geometry (all the current weight/autofix/mode logic
/// lives in inject_target) and keep it in +0x140 until the next call. The game's mask/copy step
/// runs right after this hook and the render update after 0x52A5E00 sees the deformed +0x140, so
/// the deformation is visible both while parked and while driving.
extern "system" fn apply_hook(container: usize, a: usize, b: usize, c: usize) {
    if container != 0 {
        // Our upload bit was consumed by the game in the previous frame; clear our bit 0 before
        // this frame's +0xF4 check (inject_target sets it again if this frame uploads).
        let _ = std::panic::catch_unwind(|| unsafe { clear_our_f4(container) });
    }
    let orig = ORIG_APPLY.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
        unsafe { f(container, a, b, c) };
    }
    if container == 0 { return; }
    let _ = std::panic::catch_unwind(|| unsafe {
        undo_prev_delta(container);
        if container == TARGET_CONT.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            inject_target(container, t0);
            finish_frame(container);
        }
    });
}

unsafe fn inject_target(container: usize, t0: Instant) {
    let now = Instant::now();
    // Read the analyzer snapshot directly (updated on the audio thread every 256-frame block,
    // 187.5 Hz) instead of waiting for the Lua event round trip: the bass reaches the panels on
    // the very next game frame with no link-tick / Lua-tick latency.
    let snap = crate::bass::snapshot();
    let strn = f32::from_bits(STR_BITS.load(Ordering::Relaxed)).clamp(0.0, 1.0);
    // Lua only arms/disarms (deform_op on=true at 50 Hz) and sends the strength; the envelopes
    // themselves come from the analyzer. A stale arm stream (station off, menu, car gone) releases.
    let last_op = f64::from_bits(LAST_OP_BITS.load(Ordering::Relaxed));
    let fresh = crate::beat::now_s() - last_op <= 0.15;
    let arm = ARM_ACTIVE.load(Ordering::Relaxed) && fresh;
    let susp_z = if fresh { f32::from_bits(SUSP_BITS.load(Ordering::Relaxed)).clamp(-0.05, 0.05) } else { 0.0 };
    let (env, punch, sub, kick, click, beat, bpm, conf) = if fresh {
        (snap.level.clamp(0.0, 1.0), snap.punch.clamp(0.0, 1.0), snap.sub.clamp(0.0, 1.0),
         snap.kick.clamp(0.0, 1.0), snap.click.clamp(0.0, 1.0), snap.beat.clamp(0.0, 1.0),
         snap.bpm, snap.conf.clamp(0.0, 1.0))
    } else {
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    };
    let any_env = env > 0.0005 || punch > 0.0005 || sub > 0.0005 || kick > 0.0005 || click > 0.0005 || beat > 0.0005 || susp_z.abs() > 0.0005;
    let mesh = rq(container + OFF_CONT_MESH);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let f4 = f4_load(container);
    let f8 = rd(container + OFF_CONT_F8);
    let vcount = rd(container + 0x14C);
    let nparts = rd(container + OFF_CONT_PART_COUNT) as usize;
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    // A frame for another container is still between inject and strip: the previous target stopped
    // before its next entry (game paused, save loaded, car despawned) or two containers update at once.
    // Strip the old delta from the array we wrote (if still readable) and drop its pending state,
    // otherwise a new container after a save load would be blocked forever.
    if st.pending && st.container != container {
        let old = st.container;
        let touched = std::mem::take(&mut st.touched);
        if st.p140 != 0 && !touched.is_empty() && crate::probe::readable(st.p140, st.frame_delta.len() * 0x10) {
            let _ = strip_vertices_at(st.p140, &touched, &mut st.frame_delta, &st.last_written);
        }
        st.pending = false;
        let _ = PENDING_CONT.compare_exchange(old, 0, Ordering::AcqRel, Ordering::Relaxed);
        if st.glass_set && st.parts_ptr != 0 && crate::probe::readable(st.parts_ptr, 1) {
            for &(idx, _b, _n) in &st.extra {
                let e = st.parts_ptr + idx * 0x16;
                let fl = std::ptr::read_unaligned(e as *const u16);
                if fl & 1 != 0 { std::ptr::write_volatile(e as *mut u16, fl & !1); }
            }
        }
        st.glass_set = false;
    }
    // Released and nothing committed: drop the target (the hook fast path is then a single atomic load).
    let keep_armed = ARM_ACTIVE.load(Ordering::Relaxed) && any_envelope();
    if !any_env && !keep_armed && !st.active && !st.committed_nonzero && !st.pending && st.prev_max <= UPLOAD_DELTA_EPS && !st.repair_any {
        let _ = TARGET_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
        return;
    }
    if mesh == 0 || p140 == 0 || nparts == 0 || nparts > 4096 { return; }
    let parts = rq(mesh + 0x30);
    if parts == 0 { return; }
    // Checkpoint "update": the game's damage / pose-fit / transform steps inside 0x52A5E00 have
    // already run (before our +0x1B4 hook); compare +0x140 with the clean snapshot from entry.
    if st.container == container && st.layout_ok && st.watch_ready {
        watch_check(st, p140, "update", container, false);
    }
    // New or previously unvalidated layout: validate the mesh and the part table BEFORE reading
    // them (VirtualQuery is slow, so this happens only on layout changes / retries, never per frame).
    let states = rq(container + OFF_CONT_STATES);
    let layout_known = st.container == container && st.mesh == mesh && st.parts_ptr == parts
        && st.states_ptr == states && st.vcount == vcount && st.nparts == nparts && st.layout_ok;
    if !layout_known && (!crate::probe::readable(mesh, 0x44) || !crate::probe::readable(parts, nparts * 0x16)
        || (states != 0 && !crate::probe::readable(states, nparts))) {
        if st.container == container { st.layout_ok = false; }
        return;
    }
    let vlimit = (vcount as usize).min(200_000);
    st.scan.clear();
    let mut static_n = 0usize;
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
        if base + cnt > maxv { maxv = base + cnt; }
        if flags & 1 != 0 {
            st.scan.push((i, base, cnt));
        } else {
            static_n += 1;
        }
    }
    if st.scan.is_empty() || maxv == 0 {
        if !st.dumped {
            st.dumped = true;
            crate::log(&format!("deform hook: cont {container:#x} no flagged parts (nparts {nparts}, f4 {f4}, p140 {p140:#x}, p150 {p150:#x}, vcount {vcount}, mesh {mesh:#x}, parts {parts:#x}, {part_summary})"));
        }
        return;
    }
    let same_car = st.container == container && st.mesh == mesh && st.parts_ptr == parts && st.vcount == vcount && st.nparts == nparts;
    let same_layout = same_car && st.p140 == p140 && st.frame_delta.len() == maxv && st.flagged == st.scan;
    // +0x140 must be readable for maxv vertices; validated only on new/changed layouts (and retried
    // every frame while layout_ok is false, so a transient failure cannot kill the effect forever).
    let p140_ok = if layout_known && st.p140 == p140 && st.frame_delta.len() == maxv {
        st.layout_ok
    } else {
        crate::probe::readable(p140, maxv * 0x10)
    };
    if !same_layout {
        if !same_car {
            // new car / container: full reset
            st.container = container; st.mesh = mesh; st.parts_ptr = parts; st.states_ptr = states; st.p140 = p140; st.vcount = vcount; st.nparts = nparts;
            st.weights_ready = false;
            st.bind_pos.clear(); st.has_bind = false; st.bind_mesh = 0; st.bind_cont = 0;
            st.seen = vec![0u32; maxv]; st.touched.clear();
            st.part_mode.clear(); st.part_xf.clear(); st.part_rot.clear(); st.repair_any = false; st.pub_off = 0.0;
            st.active = false; st.calib = [GroupCalib::default(); 4];
            st.moved_g = [0; 4]; st.max_g = [0.0; 4]; st.dead_t = [0.0; 4];
            st.ox = [0.0; 4]; st.ov = [0.0; 4]; st.beat_phase = 0.0; st.beat_pulse = 0.0; st.beat_prev = 0.0;
            st.side_dc = 0.0;
            st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
            st.have_time = false; st.last_force = None; st.prev_max = 0.0;
            st.committed_nonzero = false; st.committed_touched = 0;
            st.dumped = false; st.pending = false;
            st.frame_delta = vec![[0.0; 3]; maxv];
            st.last_written = vec![[0.0; 3]; maxv];
            st.vwt = vec![0.0; maxv]; st.vdir = vec![[0.0; 3]; maxv]; st.vtgt = vec![0.0; maxv]; st.vgrp = vec![0u8; maxv];
            st.flagged.clear();
            st.extra.clear(); st.glass_set = false;
            st.mf_flags.clear(); st.mf_rec.clear(); st.mf_base.clear(); st.prev_modes.clear();
            st.watch_prev.clear(); st.watch_ready = false; st.watch_logs = 0;
        } else {
            // same car, layout changed (part flags/counts/pointer): rebuild weights, keep the oscillator
            // phase so the panels do not jump.
            let p140_changed = st.p140 != p140;
            let old_maxv = st.frame_delta.len();
            st.parts_ptr = parts; st.states_ptr = states; st.p140 = p140; st.vcount = vcount; st.nparts = nparts;
            st.weights_ready = false;
            // keep st.active and the oscillator phase (ox/ov/env_slow) so a damage-layout change does not jump
            st.calib = [GroupCalib::default(); 4];
            st.moved_g = [0; 4]; st.max_g = [0.0; 4]; st.dead_t = [0.0; 4];
            st.last_force = None;
            st.frame_delta = vec![[0.0; 3]; maxv];
            st.last_written = vec![[0.0; 3]; maxv];
            st.vwt = vec![0.0; maxv]; st.vdir = vec![[0.0; 3]; maxv]; st.vtgt = vec![0.0; maxv]; st.vgrp = vec![0u8; maxv];
            st.seen = vec![0u32; maxv]; st.touched.clear();
            st.part_mode.clear(); st.part_xf.clear(); st.part_rot.clear();
            st.pub_off = 0.0;
            st.flagged.clear();
            st.extra.clear(); st.glass_set = false;
            st.mf_flags.clear(); st.mf_rec.clear(); st.mf_base.clear(); st.prev_modes.clear();
            st.watch_prev.clear(); st.watch_ready = false; st.watch_logs = 0;
            if st.has_bind && st.bind_pos.len() != maxv { st.has_bind = false; st.bind_pos.clear(); st.bind_mesh = 0; st.bind_cont = 0; }
            let _ = (p140_changed, old_maxv);
        }
        st.flagged = st.scan.clone();
    }
    st.layout_ok = p140_ok;
    if !st.layout_ok { return; }
    // Fragment pointer for the stationary ticker: container+0x250 is the owner object whose
    // +0x170 is the fragment owning this container ([fragment+0x118] == container). Validated
    // once per container (probe::readable is slow, never in the per-frame path).
    if FRAG_CONT.load(Ordering::Relaxed) != container {
        FRAG_CONT.store(container, Ordering::Relaxed);
        let owner = rq(container + 0x250);
        let frag = if owner != 0 && crate::probe::readable(owner + 0x170, 8) { rq(owner + 0x170) } else { 0 };
        let ok = frag != 0 && crate::probe::readable(frag + 0x118, 8) && rq(frag + 0x118) == container;
        FRAG_PTR.store(if ok { frag } else { 0 }, Ordering::Release);
    }
    LAST_FRAG_BITS.store(crate::beat::now_s().to_bits(), Ordering::Relaxed);
    if !st.dumped {
        st.dumped = true;
        crate::log(&format!("deform hook: cont {container:#x} f4 {f4} f8 {f8} vcount {vcount} nparts {nparts} flagged {} static {} maxv {maxv} p140 {p140:#x} p150 {p150:#x} mesh {mesh:#x} parts {parts:#x} | {part_summary}", st.flagged.len(), static_n));
    }
    if p150 == 0 {
        let msg = format!("deform hook: cont {container:#x} f4={f4} and p150=0: mask/copy/upload path disabled");
        if st.last_log.elapsed() >= Duration::from_secs(2) && st.last_msg != msg {
            st.last_log = Instant::now(); st.last_msg = msg.clone();
            crate::log(&msg);
        }
        return;
    }
    // (Re)build the weights when activation starts or the layout changed; a relayout of an already
    // active car keeps the oscillator phase, only a fresh activation starts from rest.
    if (st.active || any_env) && !st.weights_ready {
        let flagged = st.scan.clone();
        if !build_weights(st, p140, maxv, &flagged, &static_n, mesh, parts, nparts) {
            st.active = false;
            return;
        }
    }
    if !st.watch_ready && st.layout_ok {
        st.watch_prev = vec![[0.0f32; 3]; maxv];
        for v in 0..maxv { st.watch_prev[v] = read_v3(p140 + v * 0x10); }
        st.watch_ready = true;
    }
    if !st.active && any_env {
        st.active = true;
        st.have_time = false;
        st.ox = [0.0; 4]; st.ov = [0.0; 4];
        st.beat_prev = beat;
        st.side_dc = 0.0;
        st.env_slow = env; st.sub_slow = sub; st.kick_slow = kick;
        st.last_force = None;
    }
    // Roof-glass static parts: set their copyable bit for this frame's dirty-mask / vtable+0x18 /
    // copy step only. The mask builder compares +0x140 vs +0x150 for every part, while the copy
    // loop copies only parts with bit0 set; finish_frame clears the bit right after 0x52A5E00 returns.
    if !st.extra.is_empty() && parts != 0 {
        for &(idx, _b, _n) in &st.extra {
            let e = parts + idx * 0x16;
            let fl = std::ptr::read_unaligned(e as *const u16);
            if fl & 1 == 0 { std::ptr::write_volatile(e as *mut u16, fl | 1); }
        }
        st.glass_set = true;
    }
    // Handoff to the strip hook; set before touching vertices so the strip hook always knows.
    st.pending = true;
    st.frame_wrote_f4 = false; st.frame_pass = false; st.frame_quiet = false;
    st.touched.clear();
    PENDING_CONT.store(container, Ordering::Relaxed);
    let dt = if st.have_time { now.duration_since(st.last_call).as_secs_f32().clamp(0.0, 0.25) } else { 0.016 };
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
    // Beat pulse: the analyzer's beat envelope is a decaying pulse fired on its beat clock; the local
    // phase keeps a steady pulse at the measured BPM between frames. Re-lock the local phase only on
    // a rising edge of the analyzer beat (a real onset), not on a sustained high level, and let the
    // returned drive keep the full analyzer pulse level.
    let beat_rise = beat > 0.5 && beat > st.beat_prev + 0.05;
    st.beat_prev = beat;
    let beat_pulse_raw = beat_step(&mut st.beat_phase, &mut st.beat_pulse, dt, bpm, conf, if beat_rise { beat } else { 0.0 });
    let beat_raw = beat.max(beat_pulse_raw);
    let beat_g = (beat_raw * gate_g).clamp(0.0, 1.0);
    st.env_slow += (env_g - st.env_slow) * (dt * 1.5).min(1.0);
    st.sub_slow += (sub_g - st.sub_slow) * (dt * 1.7).min(1.0);
    st.kick_slow += (kick_g - st.kick_slow) * (dt * 3.0).min(1.0);
    // Transients (high-passed envelopes) make the panels bounce on onsets; the sustained band
    // levels keep a steady deflection while the bass holds, so a long bass note does not fade out
    // once the slow envelope has caught up with it (the old drive used only the high-passed part
    // plus the beat, and with beat confidence 0 the roof stayed at zero during sustained bass).
    let sub_hp = (sub_g - st.sub_slow) * 1.8;
    let kick_hp = (kick_g - st.kick_slow) * 1.8;
    let slow_drive = (env_g - st.env_slow) * 1.2;
    let mut drive = group_drive(sub_g, kick_g, click_g, punch_g, beat_g, sub_hp, kick_hp, slow_drive, buzz);
    // Doors / wings (group 2) must flex around their flush rest pose: the analyzer envelopes are
    // rectified (always positive), so the raw sustained drive would hold the side panels deflected
    // outward for as long as the bass plays, which reads as doors stuck ajar. Remove the slow (DC)
    // part of the side drive so the modal oscillator rings in and out with the beats.
    if dt > 0.0002 {
        drive[2] = side_drive_ac(drive[2], &mut st.side_dc, dt);
    }
    // Per-car calibration: a group that this car does not have (no usable vertices) hands its
    // drive to a present neighbour so the bass still shows on the panels the car does have.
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
            if !arm {
                // explicit release: fade the panel oscillation out quickly instead of waiting for damping
                let fade = (-dt * 8.0).exp();
                x *= fade; v *= fade;
            }
            st.ox[g] = x.clamp(-1.5, 1.5);
            st.ov[g] = v.clamp(-50.0, 50.0);
        }
    }
    let mut sat = [0.0f32; 4];
    for g in 0..4 { sat[g] = ((1.6 * st.ox[g]).tanh() / 0.9217f32).clamp(-1.0, 1.0); }
    // Slider response: the old ^1.5 curve made 60% deform only ~42% of the target amplitude and
    // 75% ~59%, so anything below ~90% looked weak. ^0.75 with a 1.25 gain keeps 60% clearly
    // visible (~81%), 75% near full (~96%) and 100% a bit stronger than the old maximum (~125%).
    let strk = strn.powf(0.75) * 1.25;
    let quiet = env_g <= 0.001 && punch_g <= 0.001 && sub_g <= 0.001 && kick_g <= 0.001 && click_g <= 0.001 && beat_g <= 0.001
        && susp_z.abs() <= 0.0005
        && st.ox.iter().all(|x| x.abs() < 0.01) && st.ov.iter().all(|v| v.abs() < 0.02);
    let mut max_a = 0f32;
    let mut max_off = 0f32;
    let mut heal_n = 0usize;
    let mut dirty_n = 0usize;
    let mut moved = 0usize;
    let mut mg = [0u32; 4];
    let mut xg = [0f32; 4];
    let mut blocked_g = [0u32; 4];
    let mut cut_v = 0u32;
    let mut fade_v = 0u32;
    if quiet {
        st.ox = [0.0; 4]; st.ov = [0.0; 4];
        st.side_dc = 0.0;
        st.env_slow = 0.0; st.sub_slow = 0.0; st.kick_slow = 0.0;
        st.active = false;
        sat = [0.0; 4];
    }
    {
        // Per-part motion / damage classification:
        //  - container state & 7 == 5: the game destroyed/detached the part -> leave it alone;
        //  - rigid motion test (rotation-invariant: radial distances from the part centroid stay the
        //    same and the displacement varies across the part): an opening door / boot lid / bonnet
        //    is left to the game;
        //  - non-rigid displacement above REPAIR_LO is remembered collision damage, capped at
        //    REPAIR_CLAMP. A rotated + damaged part keeps its rigid motion only when the best-fit
        //    rigid transform is reliable (median residual small), otherwise the damage is clamped
        //    relative to bind; a fit that flips a flat panel is rejected by the median residual.
        st.part_mode.clear();
        st.part_xf.clear();
        st.part_rot.clear();
        if st.has_bind && p140 != 0 {
            // (part idx, mode, state byte, max disp, max radial dev, max disp variance, rigid angle, median disp)
            let mut diag: Vec<(usize, u8, u8, f32, f32, f32, f32, f32)> = Vec::new();
            for pass in 0..2 {
                let list: &[(usize, usize, usize)] = if pass == 0 { &st.flagged } else { &st.extra };
                for &(pidx, base, cnt) in list {
                    let mut mode = 0u8;
                    let mut xf = [1.0f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
                    let mut rot = 0.0f32;
                    let stb = if states != 0 && pidx < 256 { rb(states + pidx) } else { 0xFF };
                    let (mut d_disp, mut d_rad, mut d_var, mut d_med) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    if states != 0 && pidx < 256 && (stb & 7) == 5 {
                        mode = 2;
                    }
                    if mode != 2 && cnt >= 3 && base + cnt <= st.bind_pos.len() {
                        let mut bv: Vec<[f32; 3]> = Vec::with_capacity(cnt);
                        let mut cv: Vec<[f32; 3]> = Vec::with_capacity(cnt);
                        let mut cb = [0.0f32; 3];
                        let mut cc = [0.0f32; 3];
                        for v in base..base + cnt {
                            let cur = read_v3(p140 + v * 0x10);
                            if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
                            let bp = st.bind_pos[v];
                            bv.push(bp);
                            cv.push(cur);
                            for k in 0..3 { cb[k] += bp[k]; cc[k] += cur[k]; }
                        }
                        if bv.len() >= 3 {
                            let inv = 1.0 / bv.len() as f32;
                            for k in 0..3 { cb[k] *= inv; cc[k] *= inv; }
                            let (mut max_disp, mut max_rad) = (0.0f32, 0.0f32);
                            let mut dsum = [0.0f32; 3];
                            let mut dvec: Vec<[f32; 3]> = Vec::with_capacity(bv.len());
                            for i in 0..bv.len() {
                                let b = bv[i]; let c = cv[i];
                                let db = [b[0] - cb[0], b[1] - cb[1], b[2] - cb[2]];
                                let dc = [c[0] - cc[0], c[1] - cc[1], c[2] - cc[2]];
                                let rb = (db[0] * db[0] + db[1] * db[1] + db[2] * db[2]).sqrt();
                                let rc = (dc[0] * dc[0] + dc[1] * dc[1] + dc[2] * dc[2]).sqrt();
                                let dev = (rc - rb).abs();
                                if dev > max_rad { max_rad = dev; }
                                let d = [c[0] - b[0], c[1] - b[1], c[2] - b[2]];
                                let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                                if dl > max_disp { max_disp = dl; }
                                dsum[0] += d[0]; dsum[1] += d[1]; dsum[2] += d[2];
                                dvec.push(d);
                            }
                            let dm = [dsum[0] * inv, dsum[1] * inv, dsum[2] * inv];
                            let mut max_var = 0.0f32;
                            for d in &dvec {
                                let e = [d[0] - dm[0], d[1] - dm[1], d[2] - dm[2]];
                                let el = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
                                if el > max_var { max_var = el; }
                            }
                            let mut dlens: Vec<f32> = dvec.iter().map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).collect();
                            dlens.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                            let med_disp = dlens[dlens.len() / 2];
                            d_disp = max_disp; d_rad = max_rad; d_var = max_var; d_med = med_disp;
                            let rigid = max_disp > REPAIR_LO && max_rad < RIGID_TOL && max_var > RIGID_VAR_MIN;
                            if rigid {
                                mode = 1;
                            } else if max_disp > REPAIR_LO {
                                if max_disp > DETACH_DISP {
                                    mode = 2;
                                } else if med_disp > PART_MOVE_LO {
                                    // Most of the part moved: the game is moving/opening/detaching it
                                    // (flapping hood, boot lid, door, shifted collision panel). Leave
                                    // it completely alone; autofix here would yank it back and tear it off.
                                    mode = 2;
                                } else {
                                    let (r, t, angle) = rigid_fit(&bv, &cv);
                                    let mut resids: Vec<f32> = Vec::with_capacity(bv.len());
                                    for i in 0..bv.len() {
                                        let b = bv[i]; let c = cv[i];
                                        let rx = r[0] * b[0] + r[1] * b[1] + r[2] * b[2] + t[0];
                                        let ry = r[3] * b[0] + r[4] * b[1] + r[5] * b[2] + t[1];
                                        let rz = r[6] * b[0] + r[7] * b[1] + r[8] * b[2] + t[2];
                                        let e = [c[0] - rx, c[1] - ry, c[2] - rz];
                                        resids.push((e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt());
                                    }
                                    resids.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                                    let median = resids[resids.len() / 2];
                                    if angle >= ROT_MIN && median < RIGID_TOL {
                                        xf = [r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], t[0], t[1], t[2]];
                                        rot = angle;
                                    }
                                }
                            }
                        }
                    }
                    st.part_mode.push(mode);
                    st.part_xf.push(xf);
                    st.part_rot.push(rot);
                    diag.push((pidx, mode, stb, d_disp, d_rad, d_var, rot, d_med));
                }
            }
            // Diagnostic: log one line whenever a part's mode or container state byte changes.
            let changed = st.prev_modes.len() != diag.len()
                || diag.iter().enumerate().any(|(i, d)| { let p = st.prev_modes[i]; p.0 != d.1 || p.1 != d.2 });
            if changed {
                let mut s = String::new();
                for (i, d) in diag.iter().enumerate() {
                    let prev = st.prev_modes.get(i).copied().unwrap_or((0, 0));
                    let len_changed = st.prev_modes.len() != diag.len();
                    if !len_changed && prev.0 == d.1 && prev.1 == d.2 { continue; }
                    let (pidx, mode, stb, disp, rad, var, rot, med) = *d;
                    let fl = if st.parts_ptr != 0 {
                        std::ptr::read_unaligned((st.parts_ptr + pidx * 0x16) as *const u16)
                    } else { 0 };
                    let mf = st.mf_flags.get(pidx).copied().unwrap_or(0);
                    let rec = st.mf_rec.get(pidx).copied().unwrap_or(0xffff);
                    let bas = st.mf_base.get(pidx).copied().unwrap_or(0xffff);
                    let why = if (stb & 7) == 5 { "state5" } else if mode == 2 { if disp > DETACH_DISP { "disp>150cm" } else { "part-moved" } } else if mode == 1 { "rigid" } else { "normal" };
                    s.push_str(&format!(" p{pidx}:m{}->m{} {why} st={stb:#x} disp={:.1}cm med={:.1}cm rad={:.1}cm var={:.1}cm rot={:.0}deg fl={fl:#x} m20={mf:#x}/rec{rec}/base{bas}", prev.0, mode, disp * 100.0, med * 100.0, rad * 100.0, var * 100.0, rot.to_degrees()));
                }
                if !s.is_empty() {
                    crate::log(&format!("deform mode: cont {container:#x} nparts {} |{}", diag.len(), s));
                }
                st.prev_modes = diag.iter().map(|d| (d.1, d.2)).collect();
            }
        }
        // Generation stamp: if two flagged parts share a vertex index, the vertex is processed once.
        let mut gen = st.gen.wrapping_add(1);
        if gen == 0 { st.seen.fill(0); gen = 1; }
        st.gen = gen;
        let mut repair_any = false;
        let mut pi = 0usize;
        for pass in 0..2 {
          let list: &[(usize, usize, usize)] = if pass == 0 { &st.flagged } else { &st.extra };
          for &(_idx, base, cnt) in list {
            let qi = pi;
            let mode = st.part_mode.get(qi).copied().unwrap_or(0);
            pi += 1;
            // Rigidly moved parts (an opening door / boot lid / bonnet) and parts the game
            // destroyed/detached are left completely to the game: no bass delta, no autofix, no
            // writes at all. Pushing a part the game is already moving (or adding our delta to its
            // vertices) would feed the game's own deformation solver and tear the part off.
            if mode != 0 { continue; }
            for v in base..base + cnt {
                if v >= st.seen.len() || st.seen[v] == gen { continue; }
                st.seen[v] = gen;
                let w = st.vwt[v];
                let gg = st.vgrp[v] as usize;
                if w <= 1e-4 || gg >= 4 { continue; }
                let pv = p140 + v * 0x10;
                let cur = read_v3(pv);
                if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
                // Visible base: non-rigid collision damage is remembered with its depth capped at
                // REPAIR_CLAMP (the post-hit shape is kept, not healed to the pristine bind pose);
                // bass keeps working on damaged panels (no damage mask).
                let mut base = cur;
                let mut damaged_here = false;
                let mut anchor = [0.0f32; 3];
                if st.has_bind && v < st.bind_pos.len() {
                    let bp = st.bind_pos[v];
                    let ang = st.part_rot.get(qi).copied().unwrap_or(0.0);
                    if ang >= ROT_MIN {
                        // Rotated part (door / lid moving): keep its rigid motion, cap only the
                        // non-rigid damage residual.
                        let xf = st.part_xf.get(qi).copied().unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
                        let rx = xf[0] * bp[0] + xf[1] * bp[1] + xf[2] * bp[2] + xf[9];
                        let ry = xf[3] * bp[0] + xf[4] * bp[1] + xf[5] * bp[2] + xf[10];
                        let rz = xf[6] * bp[0] + xf[7] * bp[1] + xf[8] * bp[2] + xf[11];
                        let res = [cur[0] - rx, cur[1] - ry, cur[2] - rz];
                        let rl = (res[0] * res[0] + res[1] * res[1] + res[2] * res[2]).sqrt();
                        if rl.is_finite() && rl > REPAIR_LO {
                            damaged_here = true;
                            anchor = [rx, ry, rz];
                            let k = if rl > REPAIR_CLAMP { REPAIR_CLAMP / rl } else { 1.0 };
                            base = [rx + res[0] * k, ry + res[1] * k, rz + res[2] * k];
                            heal_n += 1; repair_any = true;
                            if rl > REPAIR_CLAMP + 1e-4 { cut_v += 1; } else { fade_v += 1; }
                        }
                    } else {
                        let (b, _off_len, damaged) = autofix_vertex(cur, bp, false);
                        base = b;
                        if damaged {
                            damaged_here = true;
                            anchor = bp;
                            heal_n += 1; repair_any = true;
                            let dl = ((cur[0] - bp[0]).powi(2) + (cur[1] - bp[1]).powi(2) + (cur[2] - bp[2]).powi(2)).sqrt();
                            if dl > REPAIR_CLAMP + 1e-4 { cut_v += 1; } else { fade_v += 1; }
                        }
                    }
                }
                let a = strk * sat[gg] * st.vtgt[v] * w;
                let dir = st.vdir[v];
                let nd = [dir[0] * a, dir[1] * a, dir[2] * a];
                let mut final_pos = [base[0] + nd[0], base[1] + nd[1], base[2] + nd[2]];
                // Bass can never push a remembered dent deeper than the cap: keep the final visible
                // position within REPAIR_CLAMP of the anchor (bind, or the rigidly moved part point).
                if damaged_here {
                    let dv = [final_pos[0] - anchor[0], final_pos[1] - anchor[1], final_pos[2] - anchor[2]];
                    let dl = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
                    if dl > REPAIR_CLAMP {
                        let k = REPAIR_CLAMP / dl;
                        final_pos = [anchor[0] + dv[0] * k, anchor[1] + dv[1] * k, anchor[2] + dv[2] * k];
                    }
                }
                let total = [final_pos[0] - cur[0], final_pos[1] - cur[1], final_pos[2] - cur[2]];
                let off = (total[0] * total[0] + total[1] * total[1] + total[2] * total[2]).sqrt();
                if !off.is_finite() || off <= 1e-5 { continue; }
                // Never teleport a vertex: a correction larger than MAX_FIX_OFF means a whole panel
                // moved (corrupt fit / flapping hood / detached part) and must be left to the game.
                if off > DETACH_DISP || off > MAX_FIX_OFF { continue; }
                let Some(nw) = add_delta(cur, total) else { continue; };
                write_v3(pv, nw);
                st.frame_delta[v] = total;
                st.last_written[v] = nw;
                st.touched.push(v);
                if off > max_off { max_off = off; }
                if off > 0.002 { dirty_n += 1; }
                let m = (nd[0] * nd[0] + nd[1] * nd[1] + nd[2] * nd[2]).sqrt();
                if m > max_a { max_a = m; }
                if a.abs() > 1e-5 {
                    moved += 1;
                    mg[gg] += 1;
                    if m > xg[gg] { xg[gg] = m; }
                }
            }
          }
        }
        // Visual suspension heave: a tiny vertical offset on every intact body-panel vertex, in
        // step with the beat (Lua sends it in the deform_op payload). It is part of the same
        // temporary +0x140 delta and is stripped with it at the next entry of 0x52A5E00.
        if susp_z.is_finite() && susp_z.abs() > 1e-6 {
            let mut qs = 0usize;
            for &(_idx, base, cnt) in &st.flagged {
                let mode = st.part_mode.get(qs).copied().unwrap_or(0);
                qs += 1;
                if mode != 0 { continue; }
                for v in base..base + cnt {
                    if v >= st.frame_delta.len() { break; }
                    let d = st.frame_delta[v];
                    let was = d[0] != 0.0 || d[1] != 0.0 || d[2] != 0.0;
                    let cur = if was { st.last_written[v] } else { read_v3(p140 + v * 0x10) };
                    if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
                    let nw = [cur[0], cur[1], cur[2] + susp_z];
                    write_v3(p140 + v * 0x10, nw);
                    st.last_written[v] = nw;
                    st.frame_delta[v][2] += susp_z;
                    if !was { st.touched.push(v); }
                    let tot = st.frame_delta[v];
                    let off = (tot[0] * tot[0] + tot[1] * tot[1] + tot[2] * tot[2]).sqrt();
                    if off.is_finite() {
                        if off > max_off { max_off = off; }
                        if off > 0.002 && !was { dirty_n += 1; }
                    }
                }
            }
        }
        st.repair_any = repair_any;
    }
    // Runtime check: if a group that should exist on this car moves nothing while it is driven,
    // mark it absent once and reroute its drive. A group whose vertices are all hidden by the
    // collision-damage mask is NOT dead (blocked_g > 0) and keeps its drive for when the car is repaired.
    for g in 0..4 {
        if mg[g] > st.moved_g[g] { st.moved_g[g] = mg[g]; }
        if xg[g] > st.max_g[g] { st.max_g[g] = xg[g]; }
        if blocked_g[g] > 0 {
            st.dead_t[g] = 0.0;
        } else {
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
    }
    // Upload decision: never clobber the game's +0xF4 bits (it uses 0x4 for its own damage uploads);
    // we only set 1 when the field is 0 and take our bit back in the strip hook.
    let interval = Duration::from_millis(UPLOAD_MS.load(Ordering::Relaxed).max(1));
    let interval_ok = st.last_force.map_or(true, |t| now.duration_since(t) >= interval);
    let clean = max_off <= UPLOAD_DELTA_EPS;
    let need_restore = clean && (st.committed_nonzero || st.prev_max > UPLOAD_DELTA_EPS);
    let changed = (max_off - st.pub_off).abs() > UPLOAD_DELTA_EPS;
    let want_pass = if !quiet {
        max_a > UPLOAD_DELTA_EPS || max_off > UPLOAD_DELTA_EPS
    } else {
        !clean && (changed || st.pub_off <= UPLOAD_DELTA_EPS)
    };
    // Publish at the configured rate: forcing +0xF4 makes 0x52A5E00 run the dirty mask,
    // vtable+0x18 (render part update 0x491EC0) and the +0x150 copy while +0x140 holds our delta.
    // This is what makes the deformation visible while stationary too; never clobber the game's
    // own bit 0x4 (pass_decision only sets bit 0 when the field is 0).
    let cur_f4 = f4_load(container);
    let (write_f4, mut pass) = if need_restore {
        pass_decision(cur_f4, true, interval_ok, true)
    } else {
        pass_decision(cur_f4, want_pass, interval_ok, false)
    };
    let mut wrote_f4 = false;
    if write_f4.is_some() {
        if f4_try_set_ours(container) {
            wrote_f4 = true;
            mark_our_f4(container);
            st.forces = st.forces.wrapping_add(1);
        } else {
            // The game set a non-zero bit between our load and the CAS: its pass runs anyway.
            pass = true;
        }
    }
    let _ = (dirty_n, max_a, moved, heal_n, cut_v, fade_v, mg, xg, blocked_g);
    if pass { st.last_force = Some(now); st.pub_off = max_off; }
    st.frame_wrote_f4 = wrote_f4;
    st.frame_pass = pass;
    st.frame_quiet = quiet && clean;
    st.prev_max = max_off;
    update_committed(&mut st.committed_nonzero, &mut st.committed_touched, pass, quiet && clean, max_off, dirty_n);
    st.calls = st.calls.wrapping_add(1);
    st.cut_v = st.cut_v.saturating_add(cut_v);
    st.fade_v = st.fade_v.saturating_add(fade_v);
    st.inj_ns += t0.elapsed().as_nanos() as u64;
    st.frame_n = st.frame_n.saturating_add(1);
    if st.last_log.elapsed() >= Duration::from_secs(1) {
        let n = st.frame_n.max(1) as u64;
        let inj_us = st.inj_ns / n / 1000;
        let str_us = st.strip_ns / n / 1000;
        let vq_n = crate::probe::VQ_N.swap(0, Ordering::Relaxed);
        let vq_ms = crate::probe::VQ_NS.swap(0, Ordering::Relaxed) / 1_000_000;
        let gs = [GSTRIP_N[0].swap(0, Ordering::Relaxed), GSTRIP_N[1].swap(0, Ordering::Relaxed),
            GSTRIP_N[2].swap(0, Ordering::Relaxed), GSTRIP_N[3].swap(0, Ordering::Relaxed),
            GSTRIP_N[4].swap(0, Ordering::Relaxed), GSTRIP_N[5].swap(0, Ordering::Relaxed),
            GSTRIP_N[6].swap(0, Ordering::Relaxed)];
        let mut pm = [0u32; 3];
        for &m in &st.part_mode { pm[(m as usize).min(2)] += 1; }
        let msg = format!("deform hook: cont {container:#x} env {env:.2} sub {sub:.2} kick {kick:.2} click {click:.2} beat {beat:.2} punch {punch:.2} x [{:.2},{:.2},{:.2},{:.2}] sat [{:.2},{:.2},{:.2},{:.2}] str {strn:.2} moved {moved} max_cm {:.2} g_moved [{},{},{},{}] g_cm [{:.2},{:.2},{:.2},{:.2}] dirty {dirty_n} heal {} off_cm {:.2} dmg_cut {} dmg_fade {} groups {} static {} f4 {f4:#x} f8 {f8} calls {} forces {} p150 {p150:#x} inj_us {inj_us} str_us {str_us} strip_mis {} strip_mm {:.2} vq_ms {vq_ms} vq_n {vq_n} sstrip {} gs [{},{},{},{},{},{},{}] pm [{},{},{}] fgm {} fr {} rn [{},{}] p150mm {:.1}",
            st.ox[0], st.ox[1], st.ox[2], st.ox[3], sat[0], sat[1], sat[2], sat[3], max_a * 100.0,
            st.moved_g[0], st.moved_g[1], st.moved_g[2], st.moved_g[3],
            st.max_g[0] * 100.0, st.max_g[1] * 100.0, st.max_g[2] * 100.0, st.max_g[3] * 100.0,
            heal_n, max_off * 100.0, st.cut_v, st.fade_v, st.groups, st.static_parts, st.calls, st.forces,
            st.strip_mismatch, st.strip_err_mm, st.sstrip_n, gs[0], gs[1], gs[2], gs[3], gs[4], gs[5], gs[6],
            pm[0], pm[1], pm[2], if fg_on { 1 } else { 0 }, FRAG_N.swap(0, Ordering::Relaxed),
            RN_POSE.swap(0, Ordering::Relaxed), RN_UPLOAD.swap(0, Ordering::Relaxed), st.p150_err * 1000.0);
        if st.last_msg != msg {
            st.last_log = Instant::now();
            st.last_msg = msg.clone();
            crate::log(&msg);
        }
        st.calls = 0; st.forces = 0;
        st.moved_g = [0; 4]; st.max_g = [0.0; 4];
        st.cut_v = 0; st.fade_v = 0;
        st.strip_mismatch = 0; st.strip_err_mm = 0.0;
        st.sstrip_n = 0; st.p150_err = 0.0;
        st.inj_ns = 0; st.strip_ns = 0; st.frame_n = 0;
    }
}

/// Remove our per-vertex delta from `ptr` for the touched vertex indices, verifying that the game
/// did not change them between inject and strip. Returns (max |cur - written| in metres, mismatches).
unsafe fn strip_vertices_at(ptr: usize, touched: &[usize], frame_delta: &mut [[f32; 3]], last_written: &[[f32; 3]]) -> (f32, u32) {
    let mut max_err = 0.0f32;
    let mut bad = 0u32;
    for &v in touched {
        if v >= frame_delta.len() { continue; }
        let d = frame_delta[v];
        if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
        let pv = ptr + v * 0x10;
        let cur = read_v3(pv);
        if cur[0].is_finite() && cur[1].is_finite() && cur[2].is_finite() {
            let w = if v < last_written.len() { last_written[v] } else { [0.0; 3] };
            let e = ((cur[0] - w[0]).powi(2) + (cur[1] - w[1]).powi(2) + (cur[2] - w[2]).powi(2)).sqrt();
            if e.is_finite() && e > max_err { max_err = e; }
            if e <= STRIP_TOL {
                if let Some(base) = sub_delta(cur, d) { write_v3(pv, base); }
            } else {
                // The game overwrote this vertex after our inject (moved part, fresh damage, door
                // animation): keep the game's value instead of subtracting our stale delta from it.
                bad += 1;
            }
        }
        frame_delta[v] = [0.0; 3];
    }
    (max_err, bad)
}

/// One clean publish pass for an old container after a vehicle/container switch: +0x140 is already
/// the clean base (our delta was stripped at the start of the next frame), so forcing +0xF4 makes
/// the game's dirty mask copy the base back over +0x150 and drop our last delta.
unsafe fn inject_restore_only(container: usize) {
    for i in 0..RESTORE_SLOTS {
        if RESTORE_CONT[i].load(Ordering::Acquire) == container {
            // Roof-glass static parts of the old container: make them copyable for this clean pass
            // too, otherwise the last bass delta in +0x150 would stay on the glass roof.
            let mut any = false;
            if let Ok(g) = RESTORE_GLASS[i].lock() {
                if !g.is_empty() {
                    let mesh = rq(container + OFF_CONT_MESH);
                    let parts = if mesh != 0 { rq(mesh + 0x30) } else { 0 };
                    if parts != 0 {
                        for &(idx, _b, _n) in g.iter() {
                            let e = parts + idx * 0x16;
                            let fl = std::ptr::read_unaligned(e as *const u16);
                            if fl & 1 == 0 { std::ptr::write_volatile(e as *mut u16, fl | 1); any = true; }
                        }
                    }
                }
            }
            RESTORE_GLASS_SET[i].store(any, Ordering::Release);
            let cur = f4_load(container);
            let (write, _pass) = pass_decision(cur, true, true, true);
            let wrote = if write.is_some() { f4_try_set_ours(container) } else { false };
            if wrote { mark_our_f4(container); }
            RESTORE_WROTE_F4[i].store(wrote, Ordering::Release);
            return;
        }
    }
}

/// After 0x52A5E00 returned for a restore-only container: take our +0xF4 bit back and drop the slot.
unsafe fn finish_restore(container: usize) {
    for i in 0..RESTORE_SLOTS {
        if RESTORE_CONT[i].load(Ordering::Acquire) == container {
            if RESTORE_GLASS_SET[i].swap(false, Ordering::AcqRel) {
                if let Ok(mut g) = RESTORE_GLASS[i].lock() {
                    let mesh = rq(container + OFF_CONT_MESH);
                    let parts = if mesh != 0 { rq(mesh + 0x30) } else { 0 };
                    if parts != 0 {
                        for &(idx, _b, _n) in g.iter() {
                            let e = parts + idx * 0x16;
                            let fl = std::ptr::read_unaligned(e as *const u16);
                            if fl & 1 != 0 { std::ptr::write_volatile(e as *mut u16, fl & !1); }
                        }
                    }
                    g.clear();
                }
            } else if let Ok(mut g) = RESTORE_GLASS[i].lock() { g.clear(); }
            // Keep our +0xF4 bit through the render commit; clear_our_f4 takes it back at the next entry.
            RESTORE_WROTE_F4[i].store(false, Ordering::Release);
            RESTORE_CONT[i].store(0, Ordering::Release);
            RESTORE_TS[i].store(0, Ordering::Relaxed);
            crate::log(&format!("deform restore: old container {container:#x} committed copy cleaned"));
            return;
        }
    }
}

/// Entry hook, before the game's damage / transform-record / solver steps of 0x52A5E00: remove the
/// delta the previous frame left in +0x140 (it stayed there through the render commit so the game's
/// renderer saw it). The damage pipeline therefore always works on the clean base.
unsafe fn strip_previous(container: usize, t0: Instant) {
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    if !st.pending || st.container != container { return; }
    st.pending = false;
    let touched = std::mem::take(&mut st.touched);
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let (max_err, bad) = if p140 != 0 && p140 == st.p140 {
        strip_vertices_at(p140, &touched, &mut st.frame_delta, &st.last_written)
    } else if st.p140 != 0 && !touched.is_empty() && crate::probe::readable(st.p140, st.frame_delta.len() * 0x10) {
        // +0x140 moved between frames (rare): strip from the array we actually wrote.
        strip_vertices_at(st.p140, &touched, &mut st.frame_delta, &st.last_written)
    } else {
        for &v in &touched { if v < st.frame_delta.len() { st.frame_delta[v] = [0.0; 3]; } }
        (0.0, 0)
    };
    st.touched = touched;
    st.touched.clear();
    st.strip_mismatch = st.strip_mismatch.saturating_add(bad);
    if max_err * 1000.0 > st.strip_err_mm { st.strip_err_mm = max_err * 1000.0; }
    st.strip_ns += t0.elapsed().as_nanos() as u64;
    // The delta is out of +0x140 again: between this strip and the next inject there is nothing
    // pending, so the guard hooks must not try to strip (PENDING_CONT stays set between frames
    // after inject, which is what makes the guard hooks active for game code running outside 0x52A5E00).
    let _ = PENDING_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
}

/// After 0x52A5E00 returned for the target container: take our +0xF4 bit back (only bit 0; the
/// game's bits stay), log a committed restore and release the target when no fresh events arrive.
/// The delta stays in +0x140 until the next frame's entry hook, so the render commit right after
/// 0x52A5E00 sees the deformed vertices. PENDING_CONT intentionally stays set until the next
/// entry strip: the +0x140 guard hooks check it to strip/re-apply the offset around other game
/// functions that run between container updates (damage sync, transform pass, collision, solver).
unsafe fn finish_frame(container: usize) {
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    if st.glass_set {
        if st.parts_ptr != 0 {
            for &(idx, _b, _n) in &st.extra {
                let e = st.parts_ptr + idx * 0x16;
                let fl = std::ptr::read_unaligned(e as *const u16);
                if fl & 1 != 0 { std::ptr::write_volatile(e as *mut u16, fl & !1); }
            }
        }
        st.glass_set = false;
    }
    if st.container != container || !st.pending { return; }
    // Diagnostic: right after 0x52A5E00 returned, +0x150 should equal +0x140 on the vertices we
    // touched (the game's mask/copy committed our delta). A non-zero value means the commit path
    // was skipped or the game overwrote the work copy.
    if st.layout_ok && st.p140 != 0 && !st.touched.is_empty() {
        let p150 = rq(container + OFF_CONT_VERT_DONE);
        if p150 != 0 {
            let mut mx = 0.0f32;
            for &v in st.touched.iter().take(256) {
                if v >= st.frame_delta.len() { continue; }
                let a = read_v3(p150 + v * 0x10);
                let b = read_v3(st.p140 + v * 0x10);
                if !a[0].is_finite() || !b[0].is_finite() { continue; }
                let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                if d.is_finite() && d > mx { mx = d; }
            }
            if mx > st.p150_err { st.p150_err = mx; }
        }
    }
    // Checkpoint "postupdate": our delta is still in +0x140 (subtract it in the watch); anything
    // moved here was changed by the mask / vtable+0x18 / copy step of 0x52A5E00 or game code
    // running during our delta window.
    if st.layout_ok && st.p140 != 0 {
        watch_check(st, st.p140, "postupdate", container, true);
    }
    let pass = st.frame_pass;
    let quiet = st.frame_quiet;
    // Our +0xF4 bit (if we set it) stays set through the render commit that runs right after
    // 0x52A5E00 returns; clear_our_f4 takes it back at the start of the next frame's call.
    if quiet {
        if pass {
            if st.committed_touched > 0 {
                crate::log(&format!("deform hook: restored {} vertices (env 0) cont {container:#x}", st.committed_touched));
                st.committed_touched = 0;
            }
            st.committed_nonzero = false;
        }
        st.active = false;
        if !any_envelope() && !st.repair_any {
            let _ = TARGET_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
        }
    }
    // The delta stays in +0x140 until the next frame's entry strip: the renderer reads the deformed
    // working vertices between container updates. The guard hooks strip/re-apply it around every
    // other game function that touches +0x140.
    if st.touched.is_empty() {
        let _ = PENDING_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// One vertex of `solver_strip`: returns (clean base to write or None, whether the delta is kept for
/// the re-apply, |cur - written| in metres). A vertex the game changed since our inject keeps the
/// game's value and drops the delta (so the re-apply cannot add it twice). Pure, unit-tested.
fn solver_strip_vertex(cur: [f32; 3], written: [f32; 3], delta: [f32; 3]) -> (Option<[f32; 3]>, bool, f32) {
    if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { return (None, false, 0.0); }
    let e = ((cur[0] - written[0]).powi(2) + (cur[1] - written[1]).powi(2) + (cur[2] - written[2]).powi(2)).sqrt();
    let e = if e.is_finite() { e } else { 0.0 };
    if e <= STRIP_TOL { (sub_delta(cur, delta), true, e) } else { (None, false, e) }
}

/// Strip our delta before a game function that reads/writes +0x140 outside 0x52A5E00, keeping
/// `touched` and `frame_delta` so `pending_reapply` can put the same delta back on top of whatever
/// base the game function produced. Vertices the game already changed (strip mismatch) drop their
/// delta so it is never added twice. Works for any hooked entry point (no container argument needed:
/// only the armed target's pending delta is ever kept in +0x140). Returns true when stripped.
unsafe fn pending_strip() -> bool {
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    pending_strip_locked(st)
}

/// Locked body of `pending_strip` (also used by finish_frame while it already holds the lock).
unsafe fn pending_strip_locked(st: &mut DentState) -> bool {
    if !st.pending || st.touched.is_empty() || st.p140 == 0 { return false; }
    let p140 = st.p140;
    let mut max_err = 0.0f32;
    let mut bad = 0u32;
    for &v in &st.touched {
        if v >= st.frame_delta.len() { continue; }
        let d = st.frame_delta[v];
        if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
        let pv = p140 + v * 0x10;
        let cur = read_v3(pv);
        let w = if v < st.last_written.len() { st.last_written[v] } else { [0.0; 3] };
        let (base, _keep, e) = solver_strip_vertex(cur, w, d);
        if e > max_err { max_err = e; }
        if let Some(b) = base {
            write_v3(pv, b);
        } else {
            bad += 1;
            st.frame_delta[v] = [0.0; 3];
        }
    }
    st.strip_mismatch = st.strip_mismatch.saturating_add(bad);
    if max_err * 1000.0 > st.strip_err_mm { st.strip_err_mm = max_err * 1000.0; }
    st.pending = false;
    let c = st.container;
    let _ = PENDING_CONT.compare_exchange(c, 0, Ordering::AcqRel, Ordering::Relaxed);
    st.sstrip_n = st.sstrip_n.saturating_add(1);
    true
}

/// Put the kept delta back after the guarded game function produced its base (it may have moved the
/// vertices, so the exact written value is refreshed for the next strip check).
unsafe fn pending_reapply() {
    let mut guard = match DENT.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    let st: &mut DentState = &mut guard;
    let _ = pending_reapply_locked(st);
}

/// Locked body of `pending_reapply` (also used by frag_update_hook while it holds the lock).
unsafe fn pending_reapply_locked(st: &mut DentState) -> bool {
    if st.touched.is_empty() || st.p140 == 0 { return false; }
    let p140 = st.p140;
    for &v in &st.touched {
        if v >= st.frame_delta.len() { continue; }
        let d = st.frame_delta[v];
        if d[0] == 0.0 && d[1] == 0.0 && d[2] == 0.0 { continue; }
        let pv = p140 + v * 0x10;
        let cur = read_v3(pv);
        if let Some(nw) = add_delta(cur, d) {
            write_v3(pv, nw);
            st.last_written[v] = nw;
        }
    }
    st.pending = true;
    let c = st.container;
    PENDING_CONT.store(c, Ordering::Relaxed);
    true
}

/// Calls a guarded game function: when our bass delta is pending in +0x140 it is stripped before
/// the call and re-applied after it, so the game always works on the clean body shape.
#[inline]
unsafe fn guard_call(orig_atomic: &AtomicUsize, a: usize, b: usize, c: usize, d: usize, idx: usize) {
    let mut stripped = false;
    if PENDING_CONT.load(Ordering::Relaxed) != 0 {
        stripped = std::panic::catch_unwind(|| unsafe { pending_strip() }).unwrap_or(false);
        if stripped { GSTRIP_N[idx].fetch_add(1, Ordering::Relaxed); }
    }
    let orig = orig_atomic.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
        unsafe { f(a, b, c, d) };
    }
    if stripped {
        let _ = std::panic::catch_unwind(|| unsafe { pending_reapply() });
    }
}

/// Per-guard strip counters: [0x54F43F0 solver, 0x238170 collision, 0x1C84EA0 sync, 0x5239BD0 transform,
/// 0x2699360 pose-fit render node, 0x48EC60 container soft-body follow-up, 0x2EB40 owner update].
static GSTRIP_N: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];
/// Secondary solver pass 0x54F43F0: 0x52A6380 (damage) + 0x52A68F0 (records) + 0x490AE0.
extern "system" fn guard_solve(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_SOLVE, a, b, c, d, 0) } }
/// Collision damage handler 0x238170: applies deform ops directly into +0x140 (0x52A84C0).
extern "system" fn guard_collision(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_COLL, a, b, c, d, 1) } }
/// Damage sync 0x1C84EA0: 0x52A6380 + 0x554AA30 (recomputes the per-part transform records).
extern "system" fn guard_damage_sync(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_SYNC, a, b, c, d, 2) } }
/// Transform pass 0x5239BD0: 0x490AE0 moves +0x140 by the records.
extern "system" fn guard_transform(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_XFORM, a, b, c, d, 3) } }
/// Container follow-up 0x48EC60: soft-body / secondary motion must see the clean vertex array.
extern "system" fn guard_soft_commit(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_SOFT_COMMIT, a, b, c, d, 5) } }
/// Owner/fragment follow-up 0x2EB40: must see the clean vertex array.
extern "system" fn guard_owner_update(a: usize, b: usize, c: usize, d: usize) { unsafe { guard_call(&ORIG_OWNER_UPDATE, a, b, c, d, 6) } }
/// Render node sync 0x2699360 (called from 0x48F230 for every render node).
/// Node type is `[node+0x78]+0xC`: == 1 is the skinned pose-fit branch (calls 0x52A6D60 and bakes
/// per-part pose matrices from the cached vertex buffer) -> it must only see clean vertices, so the
/// temporary delta is stripped around it. Any other node is the vertex-upload branch: it builds the
/// render vertex array from container+0x140 and uploads it when it differs from its cached copy, so
/// it MUST see the deformed vertices - otherwise the deformation is never uploaded/shown (this was
/// the stationary-invisible bug: wrapping all of 0x48F230 fed the renderer clean vertices).
extern "system" fn render_node_hook(a: usize, b: usize, c: usize, d: usize) {
    let is_pose = if a == 0 { false } else {
        let md = unsafe { rq(a + 0x78) };
        md != 0 && unsafe { rd(md + 0xc) } == 1
    };
    if a != 0 {
        if is_pose { RN_POSE.fetch_add(1, Ordering::Relaxed); } else { RN_UPLOAD.fetch_add(1, Ordering::Relaxed); }
    }
    if is_pose {
        unsafe { guard_call(&ORIG_RENDER_NODE, a, b, c, d, 4) };
    } else {
        let orig = ORIG_RENDER_NODE.load(Ordering::SeqCst);
        if orig != 0 {
            let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
            unsafe { f(a, b, c, d) };
        }
    }
}

/// Diagnostic: log the first distinct non-target deformation containers seen after the target car's
/// weights are known (to find other vehicle fragments, e.g. a separate glass mesh).
static OTHER_CONT: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
static OTHER_N: AtomicUsize = AtomicUsize::new(0);

unsafe fn note_other_container(container: usize) {
    let n = OTHER_N.load(Ordering::Relaxed).min(64);
    for i in 0..n {
        if OTHER_CONT[i].load(Ordering::Relaxed) == container { return; }
    }
    if n >= 64 { return; }
    // Wait until the target car's bbox is known so only containers updated alongside it are logged.
    let tb = DENT.lock().map(|d| d.bbox).unwrap_or([0.0; 6]);
    if !(tb[1] > tb[0]) { return; }
    // Claim the slot first so a container is scanned at most once.
    let idx = n;
    if OTHER_CONT[idx].compare_exchange(0, container, Ordering::AcqRel, Ordering::Relaxed).is_err() { return; }
    OTHER_N.store(idx + 1, Ordering::Release);
    if !crate::probe::readable(container, OFF_CONT_SCALE + 4) {
        crate::log(&format!("deform other: cont {container:#x} unreadable"));
        return;
    }
    let mesh = rq(container + OFF_CONT_MESH);
    let nparts = rd(container + OFF_CONT_PART_COUNT) as usize;
    let vcount = rd(container + 0x14C) as usize;
    let p140 = rq(container + OFF_CONT_VERT_WORK);
    let p150 = rq(container + OFF_CONT_VERT_DONE);
    let f4 = f4_load(container);
    let parts = if mesh != 0 && crate::probe::readable(mesh, 0x44) { rq(mesh + 0x30) } else { 0 };
    let bindp = if mesh != 0 && crate::probe::readable(mesh, 0x48) { rq(mesh + 0x40) } else { 0 };
    let mut ps = String::new();
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    let mut ok = 0usize;
    let work_ok = p140 != 0 && vcount > 0 && vcount <= 20000 && crate::probe::readable(p140, vcount * 0x10);
    let bind_ok = bindp != 0 && vcount > 0 && vcount <= 20000 && crate::probe::readable(bindp, vcount * 12);
    let mut nflag = 0usize;
    let mut nstat = 0usize;
    if parts != 0 && nparts > 0 && nparts <= 96 && crate::probe::readable(parts, nparts * 0x16) {
        for i in 0..nparts {
            let e = parts + i * 0x16;
            let fl = std::ptr::read_unaligned(e as *const u16);
            let cnt = std::ptr::read_unaligned((e + 4) as *const u16) as usize;
            let base = std::ptr::read_unaligned((e + 6) as *const u16) as usize;
            if fl & 1 != 0 { nflag += 1; } else { nstat += 1; }
            let (mut a0, mut a1, mut b0, mut b1, mut c0, mut c1) =
                (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
            let mut have = 0usize;
            if cnt > 0 && base + cnt <= vcount {
                if work_ok {
                    for v in base..base + cnt {
                        let p = read_v3(p140 + v * 0x10);
                        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
                        have += 1;
                        if p[0] < a0 { a0 = p[0]; } if p[0] > a1 { a1 = p[0]; }
                        if p[1] < b0 { b0 = p[1]; } if p[1] > b1 { b1 = p[1]; }
                        if p[2] < c0 { c0 = p[2]; } if p[2] > c1 { c1 = p[2]; }
                        if p[0] < mn[0] { mn[0] = p[0]; } if p[0] > mx[0] { mx[0] = p[0]; }
                        if p[1] < mn[1] { mn[1] = p[1]; } if p[1] > mx[1] { mx[1] = p[1]; }
                        if p[2] < mn[2] { mn[2] = p[2]; } if p[2] > mx[2] { mx[2] = p[2]; }
                    }
                } else if bind_ok {
                    for v in base..base + cnt {
                        let q = bindp + v * 12;
                        let p = [rf(q), rf(q + 4), rf(q + 8)];
                        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() { continue; }
                        have += 1;
                        if p[0] < a0 { a0 = p[0]; } if p[0] > a1 { a1 = p[0]; }
                        if p[1] < b0 { b0 = p[1]; } if p[1] > b1 { b1 = p[1]; }
                        if p[2] < c0 { c0 = p[2]; } if p[2] > c1 { c1 = p[2]; }
                        if p[0] < mn[0] { mn[0] = p[0]; } if p[0] > mx[0] { mx[0] = p[0]; }
                        if p[1] < mn[1] { mn[1] = p[1]; } if p[1] > mx[1] { mx[1] = p[1]; }
                        if p[2] < mn[2] { mn[2] = p[2]; } if p[2] > mx[2] { mx[2] = p[2]; }
                    }
                }
            }
            ok += have;
            ps.push_str(&format!(" p{i}[fl={fl:#x} cnt={cnt} base={base} n={have} x[{a0:.2},{a1:.2}] y[{b0:.2},{b1:.2}] z[{c0:.2},{c1:.2}]]"));
        }
    }
    let bb = if ok > 0 {
        format!(" bbox x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}]", mn[0], mx[0], mn[1], mx[1], mn[2], mx[2])
    } else { " bbox none".to_string() };
    let src = if work_ok { "work" } else if bind_ok { "bind" } else { "none" };
    crate::log(&format!("deform other: cont {container:#x} vcount {vcount} nparts {nparts} flagged {nflag} static {nstat} mesh {mesh:#x} parts {parts:#x} p140 {p140:#x} p150 {p150:#x} f4 {f4:#x} src {src}{bb} |{ps}"));
}

/// Function-entry detour of 0x52A5E00(container, ...): strip the previous frame's delta before the
/// game's damage/transform/solver steps, run the original function (our +0x1B4 inject hook adds the
/// new delta before the mask/copy and it stays in +0x140 for the render commit), then finish the
/// frame bookkeeping. rcx = container, rdx/r8/r9 = the game's other arguments.
extern "system" fn entry_hook(container: usize, a2: usize, a3: usize, a4: usize) {
    let orig = ORIG_ENTRY.load(Ordering::SeqCst);
    if container != 0 && OUR_F4_ANY.load(Ordering::Relaxed) {
        let _ = std::panic::catch_unwind(|| unsafe { clear_our_f4(container) });
    }
    let is_target = container != 0 && container == TARGET_CONT.load(Ordering::Relaxed);
    if is_target {
        if a2 != 0 { RENDER_OBJ.store(a2, Ordering::Relaxed); }
        let t0 = Instant::now();
        let _ = std::panic::catch_unwind(|| unsafe { strip_previous(container, t0) });
        // Checkpoint "entry": +0x140 is clean (previous delta stripped); any movement since the
        // last "fragend" checkpoint came from game code running between fragment updates.
        let _ = std::panic::catch_unwind(|| unsafe { watch_at(container, "entry", false) });
        if orig != 0 {
            let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
            unsafe { f(container, a2, a3, a4) };
        }
        let _ = std::panic::catch_unwind(|| unsafe { finish_frame(container) });
    } else {
        // The target switched to another container while this one still had our delta pending: strip it
        // before the game's damage/solver steps, then let the game run normally.
        if container != 0 && PENDING_CONT.load(Ordering::Relaxed) == container {
            let t0 = Instant::now();
            let _ = std::panic::catch_unwind(|| unsafe { strip_previous(container, t0) });
        }
        if orig != 0 {
            let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
            unsafe { f(container, a2, a3, a4) };
        }
        if container != 0 {
            if RESTORE_ANY.load(Ordering::Relaxed) {
                let _ = std::panic::catch_unwind(|| unsafe { finish_restore(container) });
            }
            if PENDING_CONT.load(Ordering::Relaxed) == container {
                let _ = std::panic::catch_unwind(|| unsafe { finish_frame(container) });
            }
            if OTHER_N.load(Ordering::Relaxed) < 64 {
                let _ = std::panic::catch_unwind(|| unsafe { note_other_container(container) });
            }
        }
    }
}

/// Mid-function thunk for 0x52A5E00+0x1B4: rsi = container. Calls the inject work and tail-jumps to
/// the displaced prologue (add rsp,0x20; cmp [rsi+0xf4],0) + the rest of the game function.
#[unsafe(naked)]
unsafe extern "system" fn inject_thunk() {
    core::arch::naked_asm!(
        "sub rsp, 0x20",
        "mov rcx, rsi",
        "call {work}",
        "add rsp, 0x20",
        "lea rax, [rip + {orig}]",
        "jmp qword ptr [rax]",
        work = sym inject_work,
        orig = sym ORIG_INJECT,
    );
}

extern "system" fn inject_work(container: usize) {
    let t0 = Instant::now();
    if container == 0 { return; }
    if container == TARGET_CONT.load(Ordering::Relaxed) {
        let _ = std::panic::catch_unwind(|| unsafe { inject_target(container, t0) });
    } else if RESTORE_ANY.load(Ordering::Relaxed) && is_restore(container) {
        let _ = std::panic::catch_unwind(|| unsafe { inject_restore_only(container) });
    }
}

/// Render-instance sync hook 0x48F230 (called from 0x52A5B60 immediately after 0x52A5E00 has
/// finished, BEFORE the renderer reads the vertices). The game update 0x52A5E00 ran on clean
/// +0x140 and left +0x150 clean. Here we inject the bass/susp delta into +0x140 on top of the
/// freshly updated clean geometry, then let 0x48F230 and the post-update render calls read the
/// deformed +0x140. The next 0x52A5E00 entry strips it before damage/transform-record/copy steps,
/// so the game's solver and the committed copy +0x150 never see our delta (no door drift), while
/// the renderer sees it on every fragment update (standing still and driving).
extern "system" fn render_sync_hook(owner: usize, a: usize, b: usize, c: usize) {
    // Resolve the deformation container (owner+0x170 -> object -> +0x118 -> container).
    let cont = if owner != 0 {
        let obj = unsafe { rq(owner + 0x170) };
        if obj != 0 { unsafe { rq(obj + 0x118) } } else { 0 }
    } else { 0 };
    if cont != 0 && cont == TARGET_CONT.load(Ordering::Relaxed) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            undo_prev_delta(cont);
            let t0 = Instant::now();
            inject_target(cont, t0);
            finish_frame(cont);
        }));
    }
    let orig = ORIG_RENDER_SYNC.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
        unsafe { f(owner, a, b, c) };
    }
}

/// Fragment update detour (0x52A5B60): read-only telemetry checkpoint after the original returns.
/// Our delta is still in +0x140 here (1.1.5 pipeline); the watch subtracts it, so any movement
/// logged as [fragend] was made by 0x48F230 (render-instance pose fitting), 0x14002EB40 (owner
/// update) or 0x48EC60 (container follow-up) inside the rest of the fragment update.
extern "system" fn frag_update_hook(a: usize, b: usize, c: usize, d: usize) {
    FRAG_N.fetch_add(1, Ordering::Relaxed);
    let orig = ORIG_FRAG_UPDATE.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = unsafe { std::mem::transmute(orig) };
        unsafe { f(a, b, c, d) };
    }
    let _ = std::panic::catch_unwind(|| unsafe {
        if TARGET_CONT.load(Ordering::Relaxed) == 0 { return; }
        if let Ok(mut g) = DENT.lock() {
            let st: &mut DentState = &mut g;
            if st.container != 0 && st.layout_ok && st.p140 != 0 && st.watch_ready
                && TARGET_CONT.load(Ordering::Relaxed) == st.container {
                if st.pending && !st.touched.is_empty() {
                    watch_check(st, st.p140, "fragend", st.container, true);
                } else {
                    watch_check(st, st.p140, "fragend", st.container, false);
                }
            }
            // The whole fragment update is done: remove our delta from +0x140 before returning
            // to 0x9E1C40, so the post-update node/owner calls and the next frame's damage /
            // transform-record / solver steps only ever see the clean game geometry. Without this
            // anything that modified +0x140 after our inject made strip_previous leave the stale
            // delta in place and 0x52A6380/0x52A68F0/0x490AE0 baked it into the persistent part
            // transforms (doors slowly opened / stuck). +0x150 already holds the committed copy.
            if st.pending && st.container != 0 && st.p140 != 0 && !st.touched.is_empty() {
                let touched = std::mem::take(&mut st.touched);
                let (max_err, bad) = strip_vertices_at(st.p140, &touched, &mut st.frame_delta, &st.last_written);
                st.touched = touched;
                st.touched.clear();
                st.strip_mismatch = st.strip_mismatch.saturating_add(bad);
                if max_err * 1000.0 > st.strip_err_mm { st.strip_err_mm = max_err * 1000.0; }
                st.pending = false;
                let c = st.container;
                let _ = PENDING_CONT.compare_exchange(c, 0, Ordering::AcqRel, Ordering::Relaxed);
            }
        }
    });
}

/// Install the two 0x52A5E00 mid-function detours (inject before the +0xF4 check, strip at the common
/// cleanup after the copy). Both sites are inside one function and use rsi = container; the naked
/// thunks pass rsi as rcx and tail-jump into the trampolines, so no stack frame of ours is ever live
/// while game code runs.
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    IMAGE_BASE.store(image, Ordering::Relaxed);
    let mut at = hook::near_page(image).ok_or("no free page near image")?;
    let entry_site = image + FN_CONT_UPDATE;
    let inject_site = image + FN_CONT_UPDATE + OFF_UPDATE_INJECT;
    // 1. Entry of 0x52A5E00: strip the previous frame's delta before the game's damage /
    //    transform-record / solver steps, so they always work on clean geometry.
    hook::detour(&mut at, entry_site, &PRO_UPDATE_ENTRY,
        entry_hook as *const () as usize, false, &ORIG_ENTRY, &PATCHES)?;
    // 2. Mid-function +0x1B4 (right after 0x490AE0, before the +0xF4 check): add the new delta to
    //    +0x140. With +0xF4 forced on upload frames, 0x52A5E00 then builds the dirty mask, calls
    //    vtable+0x18 (0x491EC0 render part update) and copies to +0x150 WHILE +0x140 is deformed;
    //    the delta stays through 0x48F230 (0x269987E render-instance vertex sync) and the post-
    //    update calls until the next 0x52A5E00 entry strips it.
    if let Err(e) = hook::detour(&mut at, inject_site, &PRO_UPDATE_INJECT,
        inject_thunk as *const () as usize, false, &ORIG_INJECT, &PATCHES) {
        let n = hook::undo_detours(&PATCHES);
        crate::log(&format!("deform: inject hook failed ({e}); rolled back {n} hook(s)"));
        return Err(e);
    }
    // 3. Guards for game code that touches +0x140 while our delta is present between updates.
    //    NOTE: 0x48F230 itself is NOT guarded: the render-instance sync inside it must see the
    //    deformed +0x140 (guarding all of it was why stationary deformation was invisible).
    let guards: [(&str, usize, &[u8], usize, &AtomicUsize); 6] = [
        ("0x54F43F0", FN_SOLVE_PASS, &PRO_SOLVE_ENTRY, guard_solve as *const () as usize, &ORIG_SOLVE),
        ("0x238170", FN_COLLISION_HANDLER, &PRO_COLLISION_ENTRY, guard_collision as *const () as usize, &ORIG_COLL),
        ("0x1C84EA0", FN_DAMAGE_SYNC, &PRO_DAMAGE_SYNC_ENTRY, guard_damage_sync as *const () as usize, &ORIG_SYNC),
        ("0x5239BD0", FN_TRANSFORM_PASS, &PRO_TRANSFORM_ENTRY, guard_transform as *const () as usize, &ORIG_XFORM),
        ("0x2699360", FN_RENDER_NODE, &PRO_RENDER_NODE_ENTRY, render_node_hook as *const () as usize, &ORIG_RENDER_NODE),
        ("0x48EC60", FN_SOFT_COMMIT, &PRO_SOFT_COMMIT_ENTRY, guard_soft_commit as *const () as usize, &ORIG_SOFT_COMMIT),
    ];
    let mut guards_ok = 0u32;
    for (name, rva, pro, f, orig) in guards {
        match hook::detour(&mut at, image + rva, pro, f, false, orig, &PATCHES) {
            Ok(_) => guards_ok += 1,
            Err(e) => crate::log(&format!("deform: guard hook not installed at {name} ({e}); the game may absorb the bass flex on that path")),
        }
    }
    let up = crate::source::config_num("deform_upload_ms").filter(|v| v.is_finite() && *v >= 1.0).unwrap_or(40.0) as u64;
    UPLOAD_MS.store(up.clamp(1, 1000), Ordering::Relaxed);
    let fg_fix = crate::source::config_bool("bass_fg_fix", true);
    FG_FIX_ON.store(fg_fix, Ordering::Relaxed);
    INSTALLED.store(true, Ordering::SeqCst);
    crate::log(&format!("deform: hooks installed at 0x52A5E00 entry (strip) / +0x1B4 (inject before dirty-mask + vtable+0x18 + copy; +0xF4 forced on upload frames), guards: {guards_ok}/6 (0x48F230 NOT guarded so 0x269987E sees delta), FG profile: {}", if fg_fix { "auto (bass_fg_fix=true)" } else { "off (bass_fg_fix=false)" }));
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    ENV_BITS.store(0, Ordering::Relaxed);
    PUNCH_BITS.store(0, Ordering::Relaxed);
    SUB_BITS.store(0, Ordering::Relaxed);
    KICK_BITS.store(0, Ordering::Relaxed);
    CLICK_BITS.store(0, Ordering::Relaxed);
    BEAT_BITS.store(0, Ordering::Relaxed);
    LAST_OP_BITS.store(0, Ordering::Relaxed);
    SUSP_BITS.store(0, Ordering::Relaxed);
    SPD_BITS.store(0, Ordering::Relaxed);
    ARM_ACTIVE.store(false, Ordering::Relaxed);
    TARGET_CONT.store(0, Ordering::Relaxed);
    FRAG_PTR.store(0, Ordering::Relaxed);
    FRAG_CONT.store(0, Ordering::Relaxed);
    LAST_FRAG_BITS.store(0, Ordering::Relaxed);
    IMAGE_BASE.store(0, Ordering::Relaxed);
    // Remove the hooks first (inject before entry, because inject was installed last) and give an
    // in-flight frame time to leave our code; only then clean the state.
    let n = unsafe { hook::undo_detours(&PATCHES) };
    if let Ok(mut guard) = DENT.lock() {
        let st: &mut DentState = &mut guard;
        // A frame caught between inject and strip when the hooks came out: strip its delta best-effort.
        if st.pending {
            let touched = std::mem::take(&mut st.touched);
            let ptr = st.p140;
            if !touched.is_empty() && ptr != 0 && unsafe { crate::probe::readable(ptr, st.frame_delta.len() * 0x10) } {
                unsafe { strip_vertices_at(ptr, &touched, &mut st.frame_delta, &st.last_written); }
            }
            for &v in &touched { if v < st.frame_delta.len() { st.frame_delta[v] = [0.0; 3]; } }
            st.touched = touched;
            st.touched.clear();
            let cont = st.container;
            if st.frame_wrote_f4 && cont != 0 && unsafe { crate::probe::readable(cont + OFF_CONT_F4, 4) } {
                unsafe { f4_clear_ours(cont); }
            }
        }
        if st.glass_set && st.parts_ptr != 0 {
            for &(idx, _b, _n) in &st.extra {
                let e = st.parts_ptr + idx * 0x16;
                unsafe {
                    let fl = std::ptr::read_unaligned(e as *const u16);
                    if fl & 1 != 0 { std::ptr::write_volatile(e as *mut u16, fl & !1); }
                }
            }
        }
        st.glass_set = false; st.extra.clear();
        st.part_mode.clear(); st.part_xf.clear(); st.part_rot.clear(); st.repair_any = false; st.pub_off = 0.0;
        st.active = false; st.pending = false; st.delta_out = false; st.watch_ready = false; st.watch_prev.clear(); st.weights_ready = false; st.frame_wrote_f4 = false;
        for d in st.frame_delta.iter_mut() { *d = [0.0; 3]; }
    }
    PENDING_CONT.store(0, Ordering::Relaxed);
    for s in &OUR_F4 {
        let c = s.swap(0, Ordering::AcqRel);
        if c != 0 && unsafe { crate::probe::readable(c + OFF_CONT_F4, 4) } { unsafe { f4_clear_ours(c); } }
    }
    OUR_F4_ANY.store(false, Ordering::Relaxed);
    for i in 0..RESTORE_SLOTS {
        RESTORE_CONT[i].store(0, Ordering::Relaxed);
        RESTORE_WROTE_F4[i].store(false, Ordering::Relaxed);
        RESTORE_GLASS_SET[i].store(false, Ordering::Relaxed);
        if let Ok(mut g) = RESTORE_GLASS[i].lock() { g.clear(); }
        RESTORE_TS[i].store(0, Ordering::Relaxed);
    }
    RESTORE_ANY.store(false, Ordering::Relaxed);
    crate::log(&format!("deform: container update hooks removed ({n})"));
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
    // Stop feeding the hook: envelopes go to zero, ARM_ACTIVE clears (the inject hook then fades the
    // oscillator out quickly) and the next frame commits the clean base to +0x150. +0x140 is never
    // written from this thread; TARGET_CONT stays set until the hook finishes the restore pass.
    ENV_BITS.store(0, Ordering::Relaxed);
    PUNCH_BITS.store(0, Ordering::Relaxed);
    SUB_BITS.store(0, Ordering::Relaxed);
    KICK_BITS.store(0, Ordering::Relaxed);
    CLICK_BITS.store(0, Ordering::Relaxed);
    BEAT_BITS.store(0, Ordering::Relaxed);
    LAST_OP_BITS.store(0, Ordering::Relaxed);
    SUSP_BITS.store(0, Ordering::Relaxed);
    SPD_BITS.store(0, Ordering::Relaxed);
    ARM_ACTIVE.store(false, Ordering::Relaxed);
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
        // Diagnostic: per-part work-vs-bind displacement at release (shows whether any part actually
        // moved in +0x140, its direction and the game state byte). Note: the last frame's bass delta
        // may still be present here until the hook's clean restore pass.
        if let Ok(d) = DENT.lock() {
            if d.container != 0 && d.p140 != 0 && d.has_bind && !d.flagged.is_empty()
                && crate::probe::readable(d.p140, d.frame_delta.len() * 0x10)
            {
                let mut s = String::new();
                for pass in 0..2 {
                    let list: &[(usize, usize, usize)] = if pass == 0 { &d.flagged } else { &d.extra };
                    for &(pidx, base, cnt) in list {
                        if base + cnt > d.bind_pos.len() || base + cnt > d.frame_delta.len() { continue; }
                        let mut mx = 0.0f32;
                        let mut mean = [0.0f32; 3];
                        let mut n = 0usize;
                        for v in base..base + cnt {
                            let cur = read_v3(d.p140 + v * 0x10);
                            let bp = d.bind_pos[v];
                            if !cur[0].is_finite() || !cur[1].is_finite() || !cur[2].is_finite() { continue; }
                            let dev = [cur[0] - bp[0], cur[1] - bp[1], cur[2] - bp[2]];
                            let dist = (dev[0] * dev[0] + dev[1] * dev[1] + dev[2] * dev[2]).sqrt();
                            if dist > mx { mx = dist; }
                            mean[0] += dev[0]; mean[1] += dev[1]; mean[2] += dev[2];
                            n += 1;
                        }
                        if n == 0 || mx < 0.02 { continue; }
                        let stb = if d.states_ptr != 0 && pidx < 256 && crate::probe::readable(d.states_ptr + pidx, 1) { rb(d.states_ptr + pidx) } else { 0xFF };
                        let mf = d.mf_flags.get(pidx).copied().unwrap_or(0);
                        let fl = if d.parts_ptr != 0 && crate::probe::readable(d.parts_ptr + pidx * 0x16, 2) {
                            std::ptr::read_unaligned((d.parts_ptr + pidx * 0x16) as *const u16)
                        } else { 0 };
                        s.push_str(&format!(" p{pidx}[disp={:.1}cm mean=({:+.1},{:+.1},{:+.1}) st={stb:#x} fl={fl:#x} m20=0x{mf:x}]",
                            mx * 100.0, mean[0] / n as f32 * 100.0, mean[1] / n as f32 * 100.0, mean[2] / n as f32 * 100.0));
                    }
                }
                if !s.is_empty() {
                    crate::log(&format!("deform state at release ({reason}):{}", s));
                }
            }
        }
    }
}

/// Vehicle/container chain cached for op_cmd: (veh, c01, container). Resolving it costs ~8 VirtualQuery
/// calls, and VirtualQuery is milliseconds slow in this process — never resolve it on the 50 Hz path.
static CHAIN: LazyLock<Mutex<(usize, usize, usize)>> = LazyLock::new(|| Mutex::new((0, 0, 0)));
static LAST_OP_BITS: AtomicU64 = AtomicU64::new(0);
/// Rate limit for expensive C01/container resolution (several VirtualQuery calls): at most once
/// per second per vehicle while the container is unavailable.
static RESOLVE_TRY: LazyLock<Mutex<(usize, Instant)>> = LazyLock::new(|| Mutex::new((0, Instant::now() - Duration::from_secs(99))));
/// Engine-side container creation attempts for the current vehicle: (veh, attempts). A missing
/// container is created directly with 0x1A44350 (attempts once per resolve tick, capped at 5).
static CREATE_TRY: LazyLock<Mutex<(usize, u32)>> = LazyLock::new(|| Mutex::new((0, 0)));

fn may_resolve(veh: usize, now: Instant) -> bool {
    let mut g = match RESOLVE_TRY.lock() { Ok(g) => g, Err(p) => p.into_inner() };
    if g.0 != veh || now.duration_since(g.1) >= Duration::from_secs(1) {
        *g = (veh, now);
        true
    } else {
        false
    }
}

/// Bass envelope -> container hooks. Payload: {"cmd":"deform_op","on":true,"env":0..1} or {"cmd":"deform_op","on":false}.
/// Bass envelope -> container hooks. Payload: {"cmd":"deform_op","on":true,"env":0..1} or {"cmd":"deform_op","on":false}.
pub fn op_cmd(payload: &str) {
    let t_op = Instant::now();
    let on = crate::vise_bridge::json_get(payload, "on").map(|v| v == "true" || v == "1").unwrap_or(false);
    if !on {
        restore("off");
        OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
        OP_N.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if !INSTALLED.load(Ordering::Relaxed) {
        // Hooks are not installed (unsupported build / detour failed): do not arm anything.
        ARM_ACTIVE.store(false, Ordering::Relaxed);
        return;
    }
    // Parse first; the envelope atomics are published only after the vehicle/container is validated,
    // so a failed resolve never keeps an old target flexing on fresh bass events.
    let env = crate::vise_bridge::json_get(payload, "env")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let str_v = crate::vise_bridge::json_get(payload, "str").and_then(|v| v.trim().parse::<f32>().ok());
    let punch_v = crate::vise_bridge::json_get(payload, "punch").and_then(|v| v.trim().parse::<f32>().ok());
    let sub_v = crate::vise_bridge::json_get(payload, "sub").and_then(|v| v.trim().parse::<f32>().ok());
    let kick_v = crate::vise_bridge::json_get(payload, "kick").and_then(|v| v.trim().parse::<f32>().ok());
    let click_v = crate::vise_bridge::json_get(payload, "click").and_then(|v| v.trim().parse::<f32>().ok());
    let beat_v = crate::vise_bridge::json_get(payload, "beat").and_then(|v| v.trim().parse::<f32>().ok());
    let susp_v = crate::vise_bridge::json_get(payload, "susp").and_then(|v| v.trim().parse::<f32>().ok());
    let spd_v = crate::vise_bridge::json_get(payload, "spd").and_then(|v| v.trim().parse::<f32>().ok());
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let now = Instant::now();
    let veh = current_vehicle(image);
    if veh == 0 { fail_log("deform op: no vehicle"); return; }
    // Vehicle change is known before any resolution: release the old target immediately, even if
    // the new car's C01/container cannot be resolved yet, and queue the old container for one clean
    // publish pass.
    {
        let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
        if st.active && st.veh != veh {
            let old_cont = st.container;
            st.active = false;
            st.container_mesh = 0;
            st.applied_scale = 1.0;
            crate::log("deform op: release (vehicle change)");
            if old_cont != 0 {
                push_restore(old_cont);
                let _ = TARGET_CONT.compare_exchange(old_cont, 0, Ordering::AcqRel, Ordering::Relaxed);
            }
            ARM_ACTIVE.store(false, Ordering::Relaxed);
        }
    }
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
        if container == 0 {
            // The game has not created the deformation container for this car yet (it normally does
            // it lazily on damage). Call the engine's own creation function for the fragment; if it
            // refuses, the diagnostic line tells which condition failed (damage template/owner).
            let attempt = match CREATE_TRY.lock() {
                Ok(mut g) => {
                    if g.0 != veh { *g = (veh, 0); }
                    if g.1 < 5 { g.1 += 1; g.1 } else { 0 }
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
    // Same vehicle but a different C01 object (vehicle re-created): release the old target too.
    {
        let mut st = match STATE.lock() { Ok(g) => g, Err(_) => return };
        if st.active && st.c01 != c01 {
            let old_cont = st.container;
            st.active = false;
            st.container_mesh = 0;
            st.applied_scale = 1.0;
            crate::log("deform op: release (vehicle change)");
            if old_cont != 0 && old_cont != container {
                push_restore(old_cont);
                let _ = TARGET_CONT.compare_exchange(old_cont, 0, Ordering::AcqRel, Ordering::Relaxed);
            }
            ARM_ACTIVE.store(false, Ordering::Relaxed);
        }
    }
    if container == 0 {
        fail_log(&format!("deform op: container unresolved, waiting (veh {veh:#x} c01 {c01:#x})"));
        return;
    }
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
            let old = st.container;
            st.container = container;
            st.container_mesh = if unsafe { crate::probe::readable(container, OFF_CONT_MESH + 8) } { unsafe { rq(container + OFF_CONT_MESH) } } else { 0 };
            st.saved_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
            st.applied_scale = st.saved_scale;
            st.active = true;
            st.last_log = now - Duration::from_secs(99);
            crate::log(&format!("deform op: armed veh {veh:#x} c01 {c01:#x} cont {container:#x} scale {:.3}", st.saved_scale));
            if old != 0 && old != container { push_restore(old); }
        } else if st.container != container {
            let old = st.container;
            st.container = container;
            st.container_mesh = if unsafe { crate::probe::readable(container, OFF_CONT_MESH + 8) } { unsafe { rq(container + OFF_CONT_MESH) } } else { 0 };
            crate::log(&format!("deform op: container changed {old:#x} -> {container:#x}"));
            if old != 0 && old != container { push_restore(old); }
        }
        st.last_cmd = now;
        due = now.duration_since(st.last_log) >= Duration::from_secs(1);
        if due { st.last_log = now; }
    }
    remove_restore(container);
    unsafe {
        // VirtualQuery is milliseconds slow in this process: re-validate the container only on the
        // 1 Hz summary tick, never on the 50 Hz deform_op path.
        if due && !crate::probe::readable(container, OFF_CONT_SCALE + 4) {
            crate::log(&format!("deform op: container {container:#x} became unreadable, releasing"));
            if let Ok(mut g) = CHAIN.lock() { *g = (0, 0, 0); }
            if let Ok(mut st) = STATE.lock() { st.active = false; st.container_mesh = 0; }
            let _ = TARGET_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
            PUNCH_BITS.store(0, Ordering::Relaxed);
            SUB_BITS.store(0, Ordering::Relaxed);
            KICK_BITS.store(0, Ordering::Relaxed);
            CLICK_BITS.store(0, Ordering::Relaxed);
            BEAT_BITS.store(0, Ordering::Relaxed);
            ENV_BITS.store(0, Ordering::Relaxed);
            ARM_ACTIVE.store(false, Ordering::Relaxed);
            OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
            OP_N.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if due {
            // Identity check: the cached container address may have been freed and reused by another
            // mesh/vehicle while still readable. Its mesh pointer then differs from the arm-time one.
            let mesh_now = rq(container + OFF_CONT_MESH);
            let changed = STATE.lock().map(|st| st.active && st.container == container && st.container_mesh != 0 && st.container_mesh != mesh_now).unwrap_or(false);
            if changed {
                crate::log(&format!("deform op: container {container:#x} identity changed, re-resolving"));
                if let Ok(mut g) = CHAIN.lock() { *g = (0, 0, 0); }
                if let Ok(mut st) = STATE.lock() { st.active = false; st.container_mesh = 0; }
                let _ = TARGET_CONT.compare_exchange(container, 0, Ordering::AcqRel, Ordering::Relaxed);
                ARM_ACTIVE.store(false, Ordering::Relaxed);
                OP_NS.fetch_add(t_op.elapsed().as_nanos() as u64, Ordering::Relaxed);
                OP_N.fetch_add(1, Ordering::Relaxed);
                return;
            }
            // Prune stale old-container restore slots (despawned car / freed memory / >15 s). Probing
            // happens at most once per second; RESTORE_ANY stays sticky so a concurrent push is never lost.
            let now_s = crate::beat::now_s();
            for i in 0..RESTORE_SLOTS {
                let c = RESTORE_CONT[i].load(Ordering::Acquire);
                if c == 0 { continue; }
                let ts = f64::from_bits(RESTORE_TS[i].load(Ordering::Relaxed));
                let stale = now_s - ts > 15.0;
                if stale || !crate::probe::readable(c, OFF_CONT_VERT_DONE + 8) {
                    if RESTORE_WROTE_F4[i].swap(false, Ordering::AcqRel) && crate::probe::readable(c + OFF_CONT_F4, 4) {
                        f4_clear_ours(c);
                    }
                    RESTORE_CONT[i].store(0, Ordering::Release);
                    RESTORE_GLASS_SET[i].store(false, Ordering::Release);
                    if let Ok(mut g) = RESTORE_GLASS[i].lock() { g.clear(); }
                    RESTORE_TS[i].store(0, Ordering::Relaxed);
                }
            }
        }
        if due && VT_CONT.load(Ordering::Relaxed) != container && crate::probe::readable(container, 8) {
            let vt = rq(container);
            let f18 = if vt != 0 && crate::probe::readable(vt + 0x18, 8) { rq(vt + 0x18) } else { 0 };
            VT_CONT.store(container, Ordering::Relaxed);
            crate::log(&format!("deform vtable: cont {container:#x} vt {vt:#x} (image+{:#x}) slot18 {f18:#x} (image+{:#x})", vt.wrapping_sub(image), f18.wrapping_sub(image)));
        }
        // Publish only after the vehicle/container is validated: envelope bits, LAST_OP, ARM_ACTIVE,
        // then the target container (the hook checks the target with one atomic load and must see
        // fresh envelopes when it matches).
        LAST_OP_BITS.store(crate::beat::now_s().to_bits(), Ordering::Relaxed);
        if let Some(s) = str_v { STR_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = punch_v { PUNCH_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = sub_v { SUB_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = kick_v { KICK_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = click_v { CLICK_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = beat_v { BEAT_BITS.store(s.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
        if let Some(s) = susp_v { if s.is_finite() { SUSP_BITS.store(s.clamp(-0.05, 0.05).to_bits(), Ordering::Relaxed); } }
        if let Some(s) = spd_v { if s.is_finite() { SPD_BITS.store(s.max(0.0).to_bits(), Ordering::Relaxed); } }
        ENV_BITS.store(env.to_bits(), Ordering::Relaxed);
        ARM_ACTIVE.store(true, Ordering::Relaxed);
        let prev = TARGET_CONT.swap(container, Ordering::Relaxed);
        if prev != 0 && prev != container { push_restore(prev); }
        // NOTE: the game's own deformScale/weight update (0x57272B0) is NOT called any more: the
        // weights it rebuilds are not what moves the vertices (our hook writes them directly) and
        // calling it up to 20x/s cost several FPS while the bass was active.
        if due {
            let states = rq(container + OFF_CONT_STATES);
            let s0 = if states != 0 && crate::probe::readable(states, 1) { rb(states) } else { 0xFF };
            let (ops, f4, vcount) = (rd(container + OFF_CONT_OP_COUNT), f4_load(container), rd(container + 0x14C));
            let op_n = OP_N.swap(0, Ordering::Relaxed).max(1);
            let op_us = OP_NS.swap(0, Ordering::Relaxed) / op_n / 1000;
            crate::log(&format!("deform op: env {:.2} cont {container:#x} state0 {s0:#x} ops {ops} f4 {f4:#x} vcount {vcount} op_us {op_us} n {}", env, op_n));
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
    fn rigid_fit_recovers_rotation_and_residual() {
        // 90-degree rotation around Z plus translation: residuals must be ~0 and the angle pi/2.
        let bind: Vec<[f32; 3]> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.5, 0.5, 0.2]];
        let cur: Vec<[f32; 3]> = bind.iter().map(|p| [-p[1] + 0.3, p[0] - 0.2, p[2] + 0.1]).collect();
        let (r, t, angle) = rigid_fit(&bind, &cur);
        assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 0.02, "angle {angle}");
        for i in 0..bind.len() {
            let b = bind[i];
            let x = r[0] * b[0] + r[1] * b[1] + r[2] * b[2] + t[0];
            let y = r[3] * b[0] + r[4] * b[1] + r[5] * b[2] + t[1];
            let z = r[6] * b[0] + r[7] * b[1] + r[8] * b[2] + t[2];
            let e = ((x - cur[i][0]).powi(2) + (y - cur[i][1]).powi(2) + (z - cur[i][2]).powi(2)).sqrt();
            assert!(e < 1e-3, "residual {e}");
        }
        // A pure crush (one vertex pushed in) has a significant residual.
        let mut crushed = bind.clone();
        crushed[4] = [0.5, 0.5, -0.25];
        let (r2, t2, _) = rigid_fit(&bind, &crushed);
        let b = bind[4];
        let x = r2[0] * b[0] + r2[1] * b[1] + r2[2] * b[2] + t2[0];
        let y = r2[3] * b[0] + r2[4] * b[1] + r2[5] * b[2] + t2[1];
        let z = r2[6] * b[0] + r2[7] * b[1] + r2[8] * b[2] + t2[2];
        let e = ((x - crushed[4][0]).powi(2) + (y - crushed[4][1]).powi(2) + (z - crushed[4][2]).powi(2)).sqrt();
        assert!(e > RIGID_TOL, "crush residual {e}");
    }

    #[test]
    fn autofix_remembers_capped_damage_and_skips_rigid_parts() {
        let bind = [0.0f32, 0.0, 0.75];
        // 40 cm crush: remembered with depth capped at 12 cm, pointing toward the dent.
        let cur = [0.0f32, 0.0, 0.35];
        let (b0, off0, d0) = autofix_vertex(cur, bind, false);
        assert!(d0);
        assert!((off0 - REPAIR_CLAMP).abs() < 1e-5, "off {off0}");
        assert!((b0[2] - (bind[2] - REPAIR_CLAMP)).abs() < 1e-5, "base {b0:?}");
        // A moderate dent (8 cm) is remembered as is.
        let cur2 = [0.0f32, 0.0, 0.67];
        let (b2, off2, d2) = autofix_vertex(cur2, bind, false);
        assert!(d2 && (off2 - 0.08).abs() < 1e-5 && (b2[2] - 0.67).abs() < 1e-5);
        // Small dents below REPAIR_LO stay as real damage, untouched.
        let small = [0.0f32, 0.0, 0.72];
        let (bs, os, ds) = autofix_vertex(small, bind, false);
        assert!(!ds && os == 0.0 && bs == small);
        // Rigidly moved parts (open door/boot) are left exactly as the game has them.
        let open = [0.8f32, -1.2, 0.4];
        let (br, or, dr) = autofix_vertex(open, bind, true);
        assert!(!dr && or == 0.0 && br == open);
    }

    #[test]
    fn extra_static_glass_roof_gets_roof_weights() {
        let (mut pos, parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, false, true);
        let base = pos.len();
        pos.extend([[-0.3, -0.2, 1.4], [0.3, -0.2, 1.4], [-0.3, 0.2, 1.4], [0.3, 0.2, 1.4]]);
        let plan0 = compute_weights(&pos, &parts).expect("plan");
        assert_eq!(plan0.vwt[base], 0.0, "static glass part must be unweighted without extra");
        let extra = vec![(9usize, base, 4usize)];
        let plan = compute_weights_ext(&pos, &parts, &extra).expect("plan ext");
        assert!(plan.vwt[base] > 0.5, "glass roof weight {}", plan.vwt[base]);
        assert_eq!(plan.vgrp[base], 0);
        assert_eq!(plan.calib[0].peak_w, 1.0);
    }

    /// Fastback-like synthetic car: low roof over the cabin, high rear deck close to roof height,
    /// long side door cages (two copies each side) and front/rear bumpers.
    fn fastback_car() -> (Vec<[f32; 3]>, Vec<(usize, usize, usize)>) {
        let mut pos = Vec::new();
        let mut parts = Vec::new();
        let mut shell = Vec::new();
        for x in [-0.32f32, 0.0, 0.32] {
            for y in [-0.6, -0.1, 0.4] { shell.push([x, y, 1.10]); }        // roof
            for y in [0.9, 1.5, 2.15] { shell.push([x, y, 0.62]); }         // bonnet
            for y in [-2.2, -1.85, -1.45] { shell.push([x, y, 0.95]); }     // high fastback deck
        }
        for side in [-1.0f32, 1.0] {
            for y in [-0.7, -0.05, 0.6, 1.3] {
                for z in [-0.25, 0.3, 0.8] { shell.push([side, y, z]); }
            }
        }
        add_part(&mut pos, &mut parts, 0, shell);
        for (k, side) in [(1usize, -1.0f32), (2, 1.0)] {
            let mut pts = Vec::new();
            for y in [-0.7, -0.05, 0.6, 1.3] { for z in [-0.25, 0.3, 0.8] { pts.push([side, y, z]); } }
            add_part(&mut pos, &mut parts, k, pts.clone());
            add_part(&mut pos, &mut parts, k + 2, pts);
        }
        for (k, sy) in [(5usize, 1.0f32), (6, -1.0)] {
            let mut pts = Vec::new();
            for x in [-0.8, -0.3, 0.3, 0.8] { for z in [-0.2, 0.0] { pts.push([x, sy * 2.42, z]); } }
            add_part(&mut pos, &mut parts, k, pts);
        }
        (pos, parts)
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
        // Wedge hull with a steeply sloped tail (dz/dy ~ 0.68): its outward normal is strongly tilted
        // back, so the bonnet/boot direction must turn from straight up towards that normal.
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
        // Deep interior point (not part of the hull cloud): must keep the canonical up direction.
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
    fn fastback_deck_and_side_windows_cover_doors() {
        let (pos, parts) = fastback_car();
        let plan = compute_weights(&pos, &parts).expect("plan");
        assert_eq!(plan.mismatch, 0);
        let mut deck_n = 0;
        let mut side_mid = 0;
        let mut side_front = 0;
        let mut side_bottom_w = 0.0f32;
        for (v, p) in pos.iter().enumerate() {
            // High fastback deck: z ~ 0.95, y in the rear -> boot group (1) with real weight.
            if p[2] > 0.9 && p[1] < -1.3 && p[1] > -2.3 && p[0].abs() < 0.6 {
                assert_eq!(plan.vgrp[v], 1, "deck vertex {:?} group {} w {}", p, plan.vgrp[v], plan.vwt[v]);
                assert!(plan.vwt[v] > 0.3, "deck weight {} at {:?}", plan.vwt[v], p);
                let dd = plan.vdir[v];
                let dl = (dd[0] * dd[0] + dd[1] * dd[1] + dd[2] * dd[2]).sqrt();
                assert!((dl - 1.0).abs() < 1e-4 && dd[2] > 0.5, "deck direction {:?}", dd);
                deck_n += 1;
            }
            // Door outer skin: mid-height row, both rear and front columns, must deform sideways.
            if p[0].abs() > 0.9 && (p[2] - 0.3).abs() < 0.05 {
                assert_eq!(plan.vgrp[v], 2, "side group at {:?}: grp {} w {} dir {:?}", p, plan.vgrp[v], plan.vwt[v], plan.vdir[v]);
                assert!(plan.vwt[v] > 0.5, "side weight {} at {:?}", plan.vwt[v], p);
                assert!(plan.vdir[v][0].abs() > 0.85 && plan.vdir[v][2].abs() < 0.2, "side dir {:?}", plan.vdir[v]);
                if p[1] < 0.0 { side_mid += 1; }
                if p[1] > 1.0 { side_front += 1; }
            }
            // Sill row stays practically fixed (edge pinned, no "ajar door" translation).
            if p[0].abs() > 0.9 && p[2] < -0.2 {
                side_bottom_w = side_bottom_w.max(plan.vwt[v]);
            }
        }
        assert!(deck_n >= 3, "fastback deck vertices weighted as boot: {deck_n}");
        assert!(side_mid >= 3 && side_front >= 3, "door columns weighted: mid {side_mid} front {side_front}");
        assert!(side_bottom_w < 0.12, "sill weight {side_bottom_w}");
        // Duplicate copies of the same position (shell + both side cages) get identical results.
        for a in 0..pos.len() {
            if plan.vwt[a] <= 1e-4 { continue; }
            for b in a + 1..pos.len() {
                let d = (pos[a][0] - pos[b][0]).abs() + (pos[a][1] - pos[b][1]).abs() + (pos[a][2] - pos[b][2]).abs();
                if d < 1e-5 {
                    assert!((plan.vwt[a] - plan.vwt[b]).abs() < 1e-5, "dup weight {a}/{b}");
                    assert_eq!(plan.vgrp[a], plan.vgrp[b], "dup group {a}/{b}");
                    let ddir = (plan.vdir[a][0] - plan.vdir[b][0]).abs() + (plan.vdir[a][1] - plan.vdir[b][1]).abs() + (plan.vdir[a][2] - plan.vdir[b][2]).abs();
                    assert!(ddir < 1e-4, "dup dir {a}/{b}: {:?} vs {:?}", plan.vdir[a], plan.vdir[b]);
                }
            }
        }
    }

    #[test]
    fn side_drive_removes_dc_and_passes_onsets() {
        let dt = 1.0 / 60.0;
        let mut dc = 0.0f32;
        // Constant sustained drive: the AC output must settle near zero (no held "ajar" offset).
        for _ in 0..180 { let _ = side_drive_ac(0.8, &mut dc, dt); }
        let steady = side_drive_ac(0.8, &mut dc, dt);
        assert!(steady.abs() < 0.03, "steady ac {steady}");
        // An onset on top of the sustain passes through as a positive pulse.
        let onset = side_drive_ac(1.0, &mut dc, dt);
        assert!(onset > 0.12, "onset ac {onset}");
        // And when the level drops, the output swings negative (door moves back in).
        let mut low = 0.0f32;
        for _ in 0..20 { low = side_drive_ac(0.2, &mut dc, dt); }
        assert!(low < -0.05, "release ac {low}");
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
        // NaN rejected (explicit non-finite check).
        let mut nan = pos.clone();
        nan[0][0] = f32::NAN;
        assert!(!bind_plausible(&nan, &pos, &parts));
        assert!(bind_check(&nan, &pos, &parts).unwrap_err().contains("non-finite"));
    }

    #[test]
    fn group_targets_and_gain_bounds() {
        assert_eq!(GROUP_TARGET, [0.020, 0.012, 0.016, 0.008]);
        assert!(MAX_GAIN > 1.0 && MAX_GAIN <= 4.0);
    }

    #[test]
    fn damage_mask_fades_crumpled_vertices() {
        assert_eq!(damage_factor(0.0), 1.0);
        assert_eq!(damage_factor(DMG_LO * 0.5), 1.0);
        assert_eq!(damage_factor(DMG_LO), 1.0);
        assert_eq!(damage_factor(DMG_HI), 0.0);
        assert_eq!(damage_factor(0.8), 0.0);
        assert_eq!(damage_factor(f32::NAN), 0.0);
        // Monotonic fade between the thresholds, with a smooth midpoint.
        let mid = 0.5 * (DMG_LO + DMG_HI);
        let mut prev = 1.0;
        for i in 0..=10 {
            let x = DMG_LO + (DMG_HI - DMG_LO) * i as f32 / 10.0;
            let f = damage_factor(x);
            assert!((0.0..=1.0).contains(&f));
            assert!(f <= prev + 1e-6, "not monotonic at {x}");
            prev = f;
        }
        assert!((damage_factor(mid) - 0.5).abs() < 1e-4);
        // A light scratch (2 cm) keeps the full bass flex; a 10 cm dent mostly follows it; even a
        // 15 cm hit keeps most of the flex (the old 3.5-15 cm mask killed it completely).
        assert_eq!(damage_factor(0.02), 1.0);
        assert!(damage_factor(0.10) > 0.0 && damage_factor(0.10) < 1.0);
        assert!(damage_factor(0.15) > 0.7, "15 cm dent fac {:.2}", damage_factor(0.15));
        assert_eq!(damage_factor(0.36), 0.0);
    }

    #[test]
    fn pass_decision_never_clobbers_game_bits() {
        // Game field is 0 and we want a pass at the allowed rate: set our 1, pass runs.
        assert_eq!(pass_decision(0, true, true, false), (Some(1), true));
        // Rate limited and not a restore: no write, no pass.
        assert_eq!(pass_decision(0, true, false, false), (None, false));
        // Restore ignores the rate limit.
        assert_eq!(pass_decision(0, true, false, true), (Some(1), true));
        // Game's own bit 0x4 is non-zero: pass runs, we must not overwrite it (nor write 1).
        assert_eq!(pass_decision(4, true, true, false), (None, true));
        assert_eq!(pass_decision(4, false, false, false), (None, true));
        assert_eq!(pass_decision(5, true, false, true), (None, true));
        // Nothing to publish: leave the field alone.
        assert_eq!(pass_decision(0, false, true, false), (None, false));
        assert_eq!(pass_decision(1, false, true, false), (None, true));
    }

    #[test]
    fn frame_delta_roundtrip_and_integrity() {
        let base = [[0.1f32, 0.2, 0.3], [-1.0, 2.5, -0.5], [0.0, 0.0, 0.0]];
        let mut arr = base;
        let mut delta = [[0.01f32, 0.0, -0.02], [0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0]];
        let mut written = [[0.0f32; 3]; 3];
        // NaN delta is skipped (delta cleared, array untouched); finite delta is applied.
        let n = apply_frame_delta_pure(&mut arr, &mut delta, &mut written);
        assert_eq!(n, 1);
        assert!((arr[0][0] - 0.11).abs() < 1e-6 && (arr[0][2] - 0.28).abs() < 1e-6);
        assert_eq!(arr[1], base[1]);
        assert_eq!(arr[2], base[2]);
        assert_eq!(delta[2], [0.0; 3]);
        // Clean strip recovers the exact base and reports no mismatch.
        let (stripped, max_err, bad) = strip_frame_delta_pure(&mut arr, &mut delta, &written);
        assert_eq!(stripped, 1);
        assert_eq!(max_err, 0.0);
        assert_eq!(bad, 0);
        for v in 0..3 { assert!((arr[v][0] - base[v][0]).abs() < 1e-6 && (arr[v][1] - base[v][1]).abs() < 1e-6 && (arr[v][2] - base[v][2]).abs() < 1e-6); }
        assert!(delta.iter().all(|d| *d == [0.0; 3]));
        // If something changes the vertex between apply and strip, the mismatch is reported (and the
        // strip still removes our delta from the current value).
        let mut arr2 = base;
        let mut d2 = [[0.02f32, 0.0, 0.0], [0.0; 3], [0.0; 3]];
        let mut w2 = [[0.0f32; 3]; 3];
        apply_frame_delta_pure(&mut arr2, &mut d2, &mut w2);
        arr2[0][1] += 0.05;
        let (n2, err2, bad2) = strip_frame_delta_pure(&mut arr2, &mut d2, &w2);
        assert_eq!(n2, 1);
        assert!((err2 - 0.05).abs() < 1e-5);
        assert_eq!(bad2, 1);
        assert!((arr2[0][0] - base[0][0]).abs() < 1e-6 && (arr2[0][1] - (base[0][1] + 0.05)).abs() < 1e-5);
        // NaN base vertex is never written.
        let mut nan_arr = [[f32::NAN, 0.0, 0.0]];
        let mut nan_d = [[0.01f32, 0.0, 0.0]];
        let mut nan_w = [[0.0f32; 3]; 1];
        assert_eq!(apply_frame_delta_pure(&mut nan_arr, &mut nan_d, &mut nan_w), 0);
        assert!(nan_arr[0][0].is_nan());
        assert_eq!(nan_d[0], [0.0; 3]);
    }

    #[test]
    fn bind_check_accepts_crushed_car_and_explains_rejects() {
        let (pos, parts) = synth_car(4.5, 1.8, 1.4, 0.0, 0.30, false, true);
        // Heavily damaged working copy: 60% of the vertices pushed 3 m away, bbox crushed; the rest
        // still near bind -> the bind-pose array is still accepted (weights stay on the intact shape).
        let mut crushed = pos.clone();
        for (i, p) in crushed.iter_mut().enumerate() {
            if i % 5 < 3 { p[0] += 3.0; p[2] -= 0.35; }
        }
        assert!(bind_check(&pos, &crushed, &parts).is_ok(), "crushed car should accept bind: {:?}", bind_check(&pos, &crushed, &parts));
        // Junk bind: wild scale -> rejected with a reason.
        let junk: Vec<[f32; 3]> = pos.iter().map(|p| [p[0] * 20.0, p[1], p[2]]).collect();
        let err = bind_check(&junk, &pos, &parts).unwrap_err();
        assert!(err.contains("bind size"), "{err}");
        // Every vertex far from the working copy -> rejected.
        let far: Vec<[f32; 3]> = pos.iter().map(|p| [p[0] + 50.0, p[1], p[2]]).collect();
        assert!(bind_check(&far, &pos, &parts).is_err());
        let all_far: Vec<[f32; 3]> = pos.iter().map(|p| [p[0], p[1], p[2] + 5.0]).collect();
        assert!(bind_check(&pos, &all_far, &parts).is_err());
    }

    #[test]
    fn bpm_beat_pulse_tracks_tempo_and_decays() {
        let (mut ph, mut pu) = (0.0f32, 0.0f32);
        let mut peaks = 0;
        let mut prev = 0.0f32;
        for _ in 0..100 { // 1 s at 120 BPM -> 2 beats
            let b = beat_step(&mut ph, &mut pu, 0.01, 120.0, 0.8, 0.0);
            if b > prev + 0.3 { peaks += 1; }
            prev = b;
        }
        assert!((1..=3).contains(&peaks), "peaks {peaks}");
        // No tempo / low confidence: the pulse decays to zero.
        let (mut ph2, mut pu2) = (0.2f32, 0.8f32);
        for _ in 0..100 { beat_step(&mut ph2, &mut pu2, 0.01, 0.0, 0.0, 0.0); }
        assert!(pu2 < 0.001 && ph2 == 0.0);
        // A strong analyzer beat resyncs the phase and keeps at least 0.85.
        let (mut ph3, mut pu3) = (0.8f32, 0.0f32);
        let b3 = beat_step(&mut ph3, &mut pu3, 0.01, 120.0, 0.8, 1.0);
        assert!(b3 >= 0.85 && ph3 == 0.0, "b3 {b3} ph3 {ph3}");
    }

    #[test]
    fn fg_modal_freqs_stay_slow_and_interpolatable() {
        assert_eq!(modal_freqs(1.0 / 33.0, false), [2.0, 4.0, 6.0, 8.0]);
        let fg = modal_freqs(1.0 / 33.0, true);
        for g in 0..4 {
            assert!(fg[g] < [2.0f32, 4.0, 6.0, 8.0][g], "fg freq {fg:?}");
            let err = (2.0 * std::f32::consts::PI * fg[g] / 33.0).powi(2) / 8.0;
            assert!(err < 0.06, "group {g} fg freq {} err {err}", fg[g]);
        }
        assert!(fg[0] < fg[1] && fg[1] < fg[2] && fg[2] < fg[3], "order {fg:?}");
        let hi = modal_freqs(1.0 / 120.0, true);
        assert!(hi[3] <= 4.3 + 1e-4 && hi[0] < hi[3], "cap {hi:?}");
        let lo = modal_freqs(1.0 / 15.0, true);
        assert!(lo[0] >= 0.8 && lo[0] < lo[3], "floor {lo:?}");
    }

    #[test]
    fn committed_delta_stays_sticky_until_clean_pass() {
        let (mut c, mut t) = (false, 0usize);
        // Loud pass publishes a delta: committed.
        update_committed(&mut c, &mut t, true, false, 0.02, 190);
        assert!(c && t == 190);
        // Decay pass with a tiny delta below the upload epsilon must NOT clear the flag/touched:
        // p150 still holds the old delta until a quiet pass copies the clean base back.
        update_committed(&mut c, &mut t, true, false, 0.0004, 0);
        assert!(c, "flag must stay sticky");
        assert_eq!(t, 190, "touched count must keep the last published count");
        // No pass, or a pass with no delta yet (quiet restore handled in finish_frame): unchanged.
        update_committed(&mut c, &mut t, false, false, 0.0, 0);
        assert!(c && t == 190);
        // A non-quiet pass with a new dirty count updates the logged count.
        update_committed(&mut c, &mut t, true, false, 0.015, 120);
        assert!(c && t == 120);
    }

    #[test]
    fn sustained_bass_keeps_panels_driven() {
        // Sustained loud bass: slow envelopes have caught up, so the high-passed parts are ~0.
        // The roof must still be driven by the sustained sub level (the old formula gave ~0 here).
        let d = group_drive(1.0, 1.0, 0.1, 0.6, 0.0, 0.0, 0.0, 0.0, 1.0);
        assert!(d[0] >= 0.40, "roof drive {:.2}", d[0]);
        let sat_roof = (1.6 * d[0]).tanh() / 0.9217;
        assert!(sat_roof > 0.6, "roof sat {:.2}", sat_roof);
        assert!(d[1] > 0.5 && d[2] > 0.6 && d[3] > 0.3, "drive {d:?}");
        // Onset: the high-passed parts add a strong transient on top of the sustained level.
        let on = group_drive(1.0, 1.0, 0.8, 0.8, 0.5, 1.0, 0.6, 1.0, 1.0);
        assert!(on[0] > d[0] && on[1] > d[1] && on[2] > d[2] && on[3] > d[3], "on {on:?} vs {d:?}");
        // Buzz scales the bumper group only.
        let low = group_drive(1.0, 1.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0);
        let high = group_drive(1.0, 1.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0);
        assert!(high[3] > low[3]);
        assert_eq!(low[0], high[0]);
        // Silence: no drive at all.
        assert_eq!(group_drive(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5), [0.0; 4]);
    }

    #[test]
    fn strip_vertices_at_touches_only_listed() {
        let mut buf = [[0.0f32; 4]; 3];
        buf[0] = [1.0, 2.0, 3.0, 7.0];
        buf[1] = [4.0, 5.0, 6.0, 8.0];
        buf[2] = [9.0, 9.0, 9.0, 9.0];
        let base = buf;
        let ptr = buf.as_mut_ptr() as usize;
        let mut delta = [[0.01f32, -0.02, 0.03], [0.0; 3], [0.05, 0.0, 0.0]];
        let mut written = [[0.0f32; 3]; 3];
        written[0] = [1.01, 1.98, 3.03];
        written[2] = [9.05, 9.0, 9.0];
        buf[0][0] += 0.01; buf[0][1] -= 0.02; buf[0][2] += 0.03;
        buf[2][0] += 0.05;
        let touched = vec![0usize, 2];
        let (err, bad) = unsafe { strip_vertices_at(ptr, &touched, &mut delta, &written) };
        assert_eq!(bad, 0);
        assert!(err < 1e-5, "err {err}");
        assert!((buf[0][0] - base[0][0]).abs() < 1e-5 && (buf[0][1] - base[0][1]).abs() < 1e-5 && (buf[0][2] - base[0][2]).abs() < 1e-5);
        assert_eq!(buf[0][3], 7.0, "4th component must stay untouched");
        assert_eq!(buf[1], base[1], "unlisted vertex must stay untouched");
        assert!((buf[2][0] - base[2][0]).abs() < 1e-5);
        assert_eq!(delta, [[0.0; 3]; 3]);
    }

    #[test]
    fn solver_strip_and_reapply_keep_bass_out_of_the_game_solver() {
        // base + our delta -> solver strip gives the clean base back; the solver may transform the
        // base; re-applying adds the same delta on top; the next strip returns the transformed base.
        let base = [1.0f32, 2.0, 3.0];
        let delta = [0.004f32, -0.006, 0.008];
        let written = add_delta(base, delta).unwrap();
        let (stripped, keep, err) = solver_strip_vertex(written, written, delta);
        assert!(keep && err < 1e-6);
        let clean = stripped.unwrap();
        assert!((clean[0] - base[0]).abs() < 1e-6 && (clean[1] - base[1]).abs() < 1e-6 && (clean[2] - base[2]).abs() < 1e-6);
        let moved_base = [clean[0] + 0.25, clean[1] - 0.10, clean[2] + 0.05]; // the game's solver moved it
        let reapplied = add_delta(moved_base, delta).unwrap();
        let (again, keep2, err2) = solver_strip_vertex(reapplied, reapplied, delta);
        assert!(keep2 && err2 < 1e-6);
        let clean2 = again.unwrap();
        assert!((clean2[0] - moved_base[0]).abs() < 1e-6 && (clean2[1] - moved_base[1]).abs() < 1e-6 && (clean2[2] - moved_base[2]).abs() < 1e-6);
        // A vertex the game changed before the pass keeps the game's value and drops our delta.
        let changed = [base[0] + 0.5, base[1], base[2]];
        let (none, keep3, err3) = solver_strip_vertex(changed, written, delta);
        assert!(none.is_none() && !keep3 && err3 > STRIP_TOL);
    }
}
