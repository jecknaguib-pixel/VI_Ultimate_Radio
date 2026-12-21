//! Bass-driven hair motion for the real GPU hair simulation.
//!
//! GTA VI hair is a GPU guide-strand XPBD simulation bound to the ped's skeleton. The hair
//! component resolves the world transforms of its anchor bones (hair bones 718 / 722 / 595) every
//! frame through 0x4FB4F10, which reads the bone's model pose (skeleton data array, model-pose
//! section) and transforms it by the skeleton world matrix. Those bones are not skinned to the
//! visible body mesh, so oscillating their model-pose translation makes the hair anchors move
//! while the body and head stay still; the strand simulation lags behind with inertia and the
//! hair visibly lifts / whips / flares.
//!
//! We hook the per-frame animation apply 0x4DA5740(skel, anim, dst) - called on the game thread
//! once per frame for the player's skeleton - and right after the original call add the bass
//! offset to the hair bones' model-pose translations (only for the player's skeleton, only while
//! the Lua hair effect is active: env > 0.02, already scaled by proximity/door/crouch).

use crate::game::{rd, rq};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const FN_ANIM_APPLY: usize = 0x4DA5740;
const FN_PLAYER_PED: usize = 0x05172940;
const FN_RESOLVE_PED: usize = 0x0526E340;
const FN_PED_SKELETON: usize = 0x4E258A0;
const HAIR_BONES: [usize; 3] = [718, 722, 595];

static ORIG: AtomicUsize = AtomicUsize::new(0);
static PATCHES: Mutex<Vec<(usize, Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
static INSTALLED: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicBool = AtomicBool::new(false);

static PLAYER_SKEL: AtomicUsize = AtomicUsize::new(0);
static PLAYER_DATA: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU32 = AtomicU32::new(0);
static HITS: AtomicU32 = AtomicU32::new(0);
static APPLIED: AtomicU32 = AtomicU32::new(0);
static LAST_DZ: AtomicU32 = AtomicU32::new(0);
static LAST_DX: AtomicU32 = AtomicU32::new(0);

// Per-hair-bone base / last-written model-pose translation (offset is added on top of the
// animation's fresh base; if the game did not rewrite the pose since our last call the stored
// base is reused so offsets never accumulate).
static BASE_T: [[AtomicU32; 3]; 3] = [const { [const { AtomicU32::new(0) }; 3] }; 3];
static LAST_T: [[AtomicU32; 3]; 3] = [const { [const { AtomicU32::new(0) }; 3] }; 3];
static HAVE_LAST: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];

static T0: LazyLock<Instant> = LazyLock::new(Instant::now);
fn now_s() -> f32 { T0.elapsed().as_secs_f32() }

pub fn set_bone(_idx: i32) {}

unsafe fn apply_hair_bones(skel: usize, env: f32) {
    let n = rd(skel + 0x1D8) as usize;
    let data = rq(skel);
    if n == 0 || n > 8192 || data == 0 { return; }
    let remap_base = data + n * 0x60 + 0x30;
    let model_base = data + n * 0x30;
    let t = now_s();
    let tau = 6.2831855f32;
    let a = env.clamp(0.0, 2.0);
    // Strong vertical whip + fast high-acceleration jitter; the hair sim lags behind with inertia
    // and flares / lifts relative to the head while the body itself stays still.
    let dz = a * (0.28 * (tau * 2.0 * t).sin() + 0.14 * (tau * 5.9 * t + 0.4).sin() + 0.045 * (tau * 8.7 * t + 1.9).sin());
    let dx = a * (0.12 * (tau * 1.6 * t + 0.7).sin() + 0.06 * (tau * 4.7 * t + 0.2).sin());
    let dy = a * (0.10 * (tau * 2.7 * t + 1.1).sin() + 0.05 * (tau * 6.3 * t + 2.3).sin());
    for (k, &bi) in HAIR_BONES.iter().enumerate() {
        let rm = std::ptr::read_unaligned((remap_base + bi * 2) as *const i16);
        if rm < 0 || (rm as usize) >= n + 64 { continue; }
        let p = model_base + (rm as usize + 1) * 0x30 + 0x10;
        let cur = [rd(p), rd(p + 4), rd(p + 8)];
        let same = HAVE_LAST[k].load(Ordering::Relaxed)
            && LAST_T[k].iter().zip(cur.iter()).all(|(x, y)| x.load(Ordering::Relaxed) == *y);
        let base = if same {
            [f32::from_bits(BASE_T[k][0].load(Ordering::Relaxed)),
             f32::from_bits(BASE_T[k][1].load(Ordering::Relaxed)),
             f32::from_bits(BASE_T[k][2].load(Ordering::Relaxed))]
        } else {
            let b = [f32::from_bits(cur[0]), f32::from_bits(cur[1]), f32::from_bits(cur[2])];
            for i in 0..3 { BASE_T[k][i].store(cur[i], Ordering::Relaxed); }
            b
        };
        let nx = base[0] + dx; let ny = base[1] + dy; let nz = base[2] + dz;
        std::ptr::write_unaligned(p as *mut f32, nx);
        std::ptr::write_unaligned((p + 4) as *mut f32, ny);
        std::ptr::write_unaligned((p + 8) as *mut f32, nz);
        LAST_T[k][0].store(nx.to_bits(), Ordering::Relaxed);
        LAST_T[k][1].store(ny.to_bits(), Ordering::Relaxed);
        LAST_T[k][2].store(nz.to_bits(), Ordering::Relaxed);
        HAVE_LAST[k].store(true, Ordering::Relaxed);
    }
    LAST_DZ.store(dz.to_bits(), Ordering::Relaxed);
    LAST_DX.store(dx.to_bits(), Ordering::Relaxed);
}

unsafe extern "system" fn anim_hook(skel: usize, anim: usize, dst: usize, r9: usize) {
    let c = CALLS.load(Ordering::Relaxed);
    CALLS.store(c.wrapping_add(1), Ordering::Relaxed);
    let ps = PLAYER_SKEL.load(Ordering::Relaxed);
    let pd = PLAYER_DATA.load(Ordering::Relaxed);
    // NOTE: no probe::readable (VirtualQuery syscall) here: 0x4DA5740 is called ~200x per frame for every hair-bearing entity, and a syscall per call cut the frame rate in half. The original function dereferences rcx immediately, so skel is a valid pointer whenever this hook runs.
    let data = if skel != 0 { rq(skel) } else { 0 };
    let is_player = skel != 0 && (skel == ps || (pd != 0 && data == pd));
    if is_player {
        let h = HITS.load(Ordering::Relaxed);
        HITS.store(h.wrapping_add(1), Ordering::Relaxed);
    }
    let orig = ORIG.load(Ordering::SeqCst);
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, usize, usize) = std::mem::transmute(orig);
        f(skel, anim, dst, r9);
    }
    if is_player {
        let env = crate::hair::current_env();
        if env > 0.02 {
            let a = APPLIED.load(Ordering::Relaxed);
            APPLIED.store(a.wrapping_add(1), Ordering::Relaxed);
            let _ = std::panic::catch_unwind(|| apply_hair_bones(skel, env));
        }
    }
}

fn ensure_thread() {
    if THREAD.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        let mut last_log = Instant::now() - Duration::from_secs(10);
        let mut last_msg = String::new();
        while !crate::QUIT.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(400));
            if let Some((image, _)) = crate::find_image() {
                unsafe {
                    let ped: unsafe extern "system" fn(*mut [u32; 4]) = std::mem::transmute(image + FN_PLAYER_PED);
                    let mut out = [0u32; 4];
                    ped(&mut out);
                    let resolve: unsafe extern "system" fn(*const [u32; 4]) -> usize = std::mem::transmute(image + FN_RESOLVE_PED);
                    let cped = resolve(&out);
                    if cped != 0 {
                        let get_skel: unsafe extern "system" fn(usize) -> usize = std::mem::transmute(image + FN_PED_SKELETON);
                        let skel = get_skel(cped);
                        if skel != 0 && crate::probe::readable(skel, 0x1E0) {
                            let n = rd(skel + 0x1D8);
                            let data = rq(skel);
                            if n > 0 && n < 8192 && data != 0 {
                                PLAYER_SKEL.store(skel, Ordering::Relaxed);
                                PLAYER_DATA.store(data, Ordering::Relaxed);
                            }
                        }
                    }
                }
            }
            if last_log.elapsed() >= Duration::from_secs(1) {
                last_log = Instant::now();
                let env = crate::hair::current_env();
                if env > 0.02 || APPLIED.load(Ordering::Relaxed) > 0 {
                    let msg = format!("hair local: env={env:.2} calls={} hits={} applied={} dz_cm={:.1} dx_cm={:.1} skel={:#x}",
                        CALLS.load(Ordering::Relaxed), HITS.load(Ordering::Relaxed), APPLIED.load(Ordering::Relaxed),
                        f32::from_bits(LAST_DZ.load(Ordering::Relaxed)) * 100.0,
                        f32::from_bits(LAST_DX.load(Ordering::Relaxed)) * 100.0,
                        PLAYER_SKEL.load(Ordering::Relaxed));
                    if msg != last_msg { crate::log(&msg); last_msg = msg; }
                }
            }
        }
    });
}

/// Detour 0x4DA5740 entry: push r15; push r14; push r13; push r12; push rsi; push rdi; push rbp; push rbx (12 bytes).
pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    let mut at = crate::hook::near_page(image).ok_or("no free page near image")?;
    let pro = [0x41u8, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
    crate::hook::detour(&mut at, image + FN_ANIM_APPLY, &pro, anim_hook as *const () as usize,
        false, &ORIG, &PATCHES)?;
    INSTALLED.store(true, Ordering::SeqCst);
    ensure_thread();
    crate::log("hair local: animation-apply hook installed (0x4DA5740) - hair-bone model-pose shake");
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    unsafe { let n = crate::hook::undo_detours(&PATCHES); crate::log(&format!("hair local: hook removed ({n})")); }
}
