//! Read-only SMH (GPU strand hair) diagnostics:
//!  - hook 0x2BD6520 (sim apply): capture view/ctx, dump LOD entries + per-groom [LOD+0] 0x50-byte
//!    block and the sim/pose/reg3 registry slots (keys, cached values, shader object pointers, tails);
//!  - hook 0x4E89380 (generic per-object shader parameter store), filtered to the hair context:
//!    log id, size (dwords), payload bytes and prior slot bytes when they change.
use crate::game::{rb, rd, rq};
use crate::hook;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

static PATCHES: Mutex<Vec<(usize, Vec<u8>, Vec<u8>)>> = Mutex::new(Vec::new());
static ORIG_SIM: AtomicUsize = AtomicUsize::new(0);
static ORIG_STORE: AtomicUsize = AtomicUsize::new(0);
static DUMPED: AtomicBool = AtomicBool::new(false);
static DUMPED2: AtomicBool = AtomicBool::new(false);
static DUMPED3: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicU32 = AtomicU32::new(0);
static LAST_VIEW: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static HAIR_CTX: AtomicUsize = AtomicUsize::new(0);
static STORE_LOGS: AtomicU32 = AtomicU32::new(0);
static STORE_SEEN: Mutex<Vec<(u32, u32, [u8; 16], [u8; 16])>> = Mutex::new(Vec::new());

#[inline]
fn rva(a: usize) -> usize { if a >= 0x1_4000_0000 { a - 0x1_4000_0000 } else { a } }

fn hex_bytes(base: usize, len: usize) -> String {
    if base == 0 || !unsafe { crate::probe::readable(base, len) } { return "?".into(); }
    let mut s = String::with_capacity(len * 2);
    for i in 0..len {
        s.push_str(&format!("{:02x}", unsafe { rb(base + i) }));
    }
    s
}

static DUMPED_SHADERS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static DUMPED_PASSES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Dump a compute-pass object (the 9 sim pass names like InitSimBuffer / SolvePerVertConstraint
/// resolve to these): first 0x120 bytes plus, for every qword that looks like a readable pointer,
/// the first 0x20 bytes it points to (to spot DXBC bytecode, resource tables, constant buffers).
unsafe fn dump_pass_object(rp: usize, nm: &str) {
    if rp == 0 { return; }
    let once = match DUMPED_PASSES.lock() { Ok(mut v) => if v.contains(&rp) { false } else { v.push(rp); true }, Err(_) => false };
    if !once || !crate::probe::readable(rp, 0x120) { return; }
    crate::log(&format!("smh: pass \"{nm}\" at {rp:#x} bytes={}", hex_bytes(rp, 0x120)));
    let mut ptrs = String::new();
    for off in (0..0x120).step_by(8) {
        let v = rq(rp + off);
        if v > 0x10000 && v < 0x7fff_0000_0000 && crate::probe::readable(v, 0x20) {
            ptrs.push_str(&format!(" |+{off:02x}->{v:#x}:{}", hex_bytes(v, 0x20)));
        }
    }
    if !ptrs.is_empty() { crate::log(&format!("smh: pass \"{nm}\" ptrs{ptrs}")); }
}

/// Dump the shader's parameter names (name table at +0xCF0, entries at +0xC68 low 15 bits are
/// offsets into it, hashes at +0xC80, count u16 at +0xCF8) and resolve each parameter's resource
/// pointer via the same descriptor chain the hair passes use: desc index = (entry >> 15) & 0x1FF,
/// resource array index = byte[+0xC70 + desc*0x18 + 5], pointer = [+0xC60 + index*8].
unsafe fn dump_shader_meta(ptr: usize, tag: &str) {
    if ptr == 0 || !crate::probe::readable(ptr + 0xC60, 0xA0) { return; }
    let once = match DUMPED_SHADERS.lock() { Ok(mut v) => if v.contains(&ptr) { false } else { v.push(ptr); true }, Err(_) => false };
    if !once { return; }
    let c60 = rq(ptr + 0xC60);
    let c68 = rq(ptr + 0xC68);
    let c70 = rq(ptr + 0xC70);
    let c80 = rq(ptr + 0xC80);
    let cf0 = rq(ptr + 0xCF0);
    let count = std::ptr::read_unaligned((ptr + 0xCF8) as *const u16) as usize;
    let n = count.min(16);
    crate::log(&format!("smh: meta {tag} shader={ptr:#x} count={count} c60={c60:#x} c68={c68:#x} c70={c70:#x} c80={c80:#x} cf0={cf0:#x}"));
    for i in 0..n {
        let e = if c68 != 0 && crate::probe::readable(c68 + i * 4, 4) { rd(c68 + i * 4) } else { 0 };
        let hash = if c80 != 0 && crate::probe::readable(c80 + i * 4, 4) { rd(c80 + i * 4) } else { 0 };
        let name_off = (e & 0x7FFF) as usize;
        let mut nm = String::new();
        if cf0 != 0 && name_off > 0 && crate::probe::readable(cf0 + name_off, 1) {
            for k in 0..48usize {
                if !crate::probe::readable(cf0 + name_off + k, 1) { break; }
                let b = rb(cf0 + name_off + k);
                if b == 0 { break; }
                nm.push(if (0x20..0x7F).contains(&b) { b as char } else { '?' });
            }
        }
        let idx = ((e >> 15) & 0x1FF) as usize;
        let mut rp = 0usize;
        let mut ri = 0xFFFFusize;
        if c70 != 0 && idx < 0x200 && crate::probe::readable(c70 + idx * 0x18 + 5, 1) {
            ri = rb(c70 + idx * 0x18 + 5) as usize;
            if c60 != 0 && ri < 64 && crate::probe::readable(c60 + ri * 8, 8) { rp = rq(c60 + ri * 8); }
        }
        let data = if rp != 0 && crate::probe::readable(rp, 0x30) { hex_bytes(rp, 0x30) } else { String::new() };
        crate::log(&format!("smh: meta {tag} [{i}] hash={hash:08x} entry={e:08x} desc={idx} ri={ri} res={rp:#x} name=\"{nm}\" data={data}"));
        if rp != 0 { dump_pass_object(rp, &nm); }
    }
}

unsafe fn dump_map(image: usize, name: &str, a_size: usize, a_count: usize, a_table: usize, stride: usize, slot: usize, slots: usize) {
    let g = |a: usize| image + rva(a);
    let sz = rd(g(a_size));
    let cnt = rd(g(a_count)) as usize;
    let tbl = rq(g(a_table));
    crate::log(&format!("smh: {name} size {sz} count {cnt} table {tbl:#x} stride {stride:#x}"));
    if tbl == 0 || sz == 0 || sz > 16 { return; }
    for k in 0..(sz as usize).min(8) {
        let e = tbl + k * stride;
        if !crate::probe::readable(e, stride) { continue; }
        let mut parts: Vec<String> = Vec::new();
        for j in 0..slots {
            let c = rb(e + j);
            if c & 0x80 != 0 { continue; } // empty control byte (0x80)
            let s = e + 0x10 + j * slot;
            let key = rd(s);
            let cached = f32::from_bits(rd(s + 4));
            let ptr = rq(s + 8);
            let tail_len = slot - 0x10;
            parts.push(format!("[{j}]key={key} val={cached:.5} ptr={ptr:#x} tail={}", hex_bytes(s + 0x10, tail_len)));
            if name == "sim" && ptr != 0 && crate::probe::readable(ptr + 0xC60, 0x98) {
                let c60 = rq(ptr + 0xC60);
                let c68 = rq(ptr + 0xC68);
                let c70 = rq(ptr + 0xC70);
                let c80 = rq(ptr + 0xC80);
                let cf8 = rd(ptr + 0xCF8);
                crate::log(&format!("smh: sim[{k}] shader {ptr:#x} +C60={c60:#x} +C68={c68:#x} +C70={c70:#x} +C80={c80:#x} +CF8={cf8} dsc0={} nm0={}",
                    hex_bytes(c70, 0x30), hex_bytes(c80, 0x20)));
                dump_shader_meta(ptr, "sim");
            } else if name == "pose" && ptr != 0 && crate::probe::readable(ptr + 0xC60, 0x98) {
                dump_shader_meta(ptr, "pose");
            }
        }
        crate::log(&format!("smh: {name}[{k}] {}", parts.join(" | ")));
    }
}

fn dump_singleton(image: usize, view: usize) {
    unsafe {
        let ctx = rq(view + 8);
        let vt = rq(view);
        HAIR_CTX.store(ctx, Ordering::SeqCst);
        crate::log(&format!("smh: view {view:#x} vtable {vt:#x} ctx {ctx:#x}"));
        if ctx != 0 && crate::probe::readable(ctx + 0x20, 0x20) {
            crate::log(&format!("smh: ctx +10={:#x} +20={:#x} +24={:#x} +121A4={:#x} +475A0={}",
                rq(ctx + 0x10), rd(ctx + 0x20), rb(ctx + 0x24), rb(ctx + 0x121A4), hex_bytes(ctx + 0x475A0, 0x40)));
            if crate::probe::readable(ctx + 0x39C0, 0x40) {
                crate::log(&format!("smh: ctx globals +39C0={} +40={} +80={}",
                    hex_bytes(ctx + 0x39C0, 0x40), hex_bytes(ctx + 0x40, 0x40), hex_bytes(ctx + 0x80, 0x40)));
            }
        }
        let g = |a: usize| image + rva(a);
        let lod_ptr = rq(g(0x147C17738));
        let lod_count = rd(g(0x147C17744)) as usize;
        let lod_idx = rq(g(0x147C17748));
        crate::log(&format!("smh: lod ptr {lod_ptr:#x} count {lod_count} idx {lod_idx:#x}"));
        if lod_ptr != 0 && lod_idx != 0 && lod_count > 0 {
            for k in 0..lod_count.min(8) {
                let ii = if crate::probe::readable(lod_idx + k * 2, 2) {
                    std::ptr::read_unaligned((lod_idx + k * 2) as *const u16) as usize
                } else { continue };
                let e = lod_ptr + ii * 0xF0;
                if !crate::probe::readable(e, 0xF0) { continue; }
                let dist = f32::from_bits(rd(e + 0x64));
                let d2 = std::ptr::read_unaligned((e + 0xD2) as *const u16);
                let d0 = std::ptr::read_unaligned((e + 0xD0) as *const u16);
                let gr = rq(e);
                crate::log(&format!("smh: lod[{k}] idx {ii} dist {dist:.1} groom {gr:#x} block={} d0 {d0:#x} d2 {d2:#x} f84 {:#x} fac {:#x} e5 {:#x} e8 {:#x} eb {:#x} ec {:#x}",
                    hex_bytes(gr, 0x50), rd(e + 0x84), rd(e + 0xAC), rb(e + 0xE5), rb(e + 0xE8), rb(e + 0xEB), rb(e + 0xEC)));
            }
        }
        dump_map(image, "sim", 0x147C17838, 0x147C1783C, 0x147C17840, 0x210, 0x20, 16);
        dump_map(image, "pose", 0x147C17868, 0x147C1786C, 0x147C17870, 0x190, 0x18, 16);
        dump_map(image, "reg3", 0x147C17848, 0x147C1784C, 0x147C17850, 0x190, 0x18, 16);
    }
}

/// True once at least one LOD entry has a non-null per-groom block pointer ([LOD+0]).
unsafe fn any_lod_ready(image: usize) -> bool {
    let g = |a: usize| image + rva(a);
    let lod_ptr = rq(g(0x147C17738));
    let lod_count = rd(g(0x147C17744)) as usize;
    let lod_idx = rq(g(0x147C17748));
    if lod_ptr == 0 || lod_idx == 0 || lod_count == 0 || lod_count > 256 { return false; }
    for k in 0..lod_count {
        if !crate::probe::readable(lod_idx + k * 2, 2) { continue; }
        let ii = std::ptr::read_unaligned((lod_idx + k * 2) as *const u16) as usize;
        let e = lod_ptr + ii * 0xF0;
        if crate::probe::readable(e, 8) && rq(e) != 0 { return true; }
    }
    false
}

/// On-demand dump of the live SMH state (called from Lua when the hair effect is active near a car).
pub fn dump_now() {
    let view = LAST_VIEW.load(Ordering::Relaxed);
    let image = crate::find_image().map(|(b, _)| b).unwrap_or(0);
    if view == 0 || image == 0 { crate::log("smh: dump_now skipped (no view yet)"); return; }
    crate::log("smh: on-demand dump");
    dump_singleton(image, view);
}

unsafe extern "system" fn sim_apply_hook(rcx: usize) -> usize {
    let orig = ORIG_SIM.load(Ordering::SeqCst);
    if orig == 0 { return 0; }
    let f: unsafe extern "system" fn(usize) -> usize = std::mem::transmute(orig);
    LAST_VIEW.store(rcx, Ordering::Relaxed);
    let c = CALLS.fetch_add(1, Ordering::Relaxed);
    let image = crate::find_image().map(|(b, _)| b).unwrap_or(0);
    if c == 0 && !DUMPED.swap(true, Ordering::SeqCst) {
        dump_singleton(image, rcx);
    } else if c == 900 && !DUMPED2.swap(true, Ordering::SeqCst) {
        crate::log("smh: second dump (initialized LODs)");
        dump_singleton(image, rcx);
    } else if c % 400 == 0 && !DUMPED3.load(Ordering::Relaxed) && image != 0 && any_lod_ready(image) {
        if !DUMPED3.swap(true, Ordering::SeqCst) {
            crate::log("smh: groom-ready dump (active LOD block present)");
            dump_singleton(image, rcx);
        }
    }
    f(rcx)
}

/// 0x4E89380(rcx=ctx+0x12780, rdx=payload ptr, r8d=size in dwords, r9d=id) -> void.
unsafe extern "system" fn store_hook(rcx: usize, rdx: usize, r8: u32, r9: u32) {
    let orig = ORIG_STORE.load(Ordering::SeqCst);
    let ctx = HAIR_CTX.load(Ordering::Relaxed);
    if ctx != 0 && rcx == ctx + 0x12780 && STORE_LOGS.load(Ordering::Relaxed) < 400 {
        let nbytes = ((r8 as usize) * 4).min(16);
        let mut payload = [0u8; 16];
        if rdx != 0 && nbytes > 0 && crate::probe::readable(rdx, nbytes) {
            for i in 0..nbytes { payload[i] = rb(rdx + i); }
        }
        let slot = rcx + (r9 as usize) * 4 + 0x34E20;
        let mut prior = [0u8; 16];
        if nbytes > 0 && crate::probe::readable(slot, nbytes) {
            for i in 0..nbytes { prior[i] = rb(slot + i); }
        }
        let changed = {
            let mut seen = match STORE_SEEN.lock() { Ok(g) => g, Err(_) => return };
            match seen.iter_mut().find(|(id, sz, _, _)| *id == r9 && *sz == r8) {
                Some((_, _, p, pr)) => {
                    if *p != payload { *p = payload; *pr = prior; true } else { false }
                }
                None => { seen.push((r9, r8, payload, prior)); true }
            }
        };
        if changed {
            STORE_LOGS.fetch_add(1, Ordering::Relaxed);
            let mut f = [0f32; 4];
            for i in 0..4 { f[i] = f32::from_bits(u32::from_le_bytes([payload[i*4], payload[i*4+1], payload[i*4+2], payload[i*4+3]])); }
            let mut pf = [0f32; 4];
            for i in 0..4 { pf[i] = f32::from_bits(u32::from_le_bytes([prior[i*4], prior[i*4+1], prior[i*4+2], prior[i*4+3]])); }
            crate::log(&format!("smh: store id={} size={} payload={} prior={} f=[{:.4},{:.4},{:.4},{:.4}] pf=[{:.4},{:.4},{:.4},{:.4}]",
                r9, r8, hex_bytes(&payload as *const _ as usize, nbytes), hex_bytes(&prior as *const _ as usize, nbytes),
                f[0], f[1], f[2], f[3], pf[0], pf[1], pf[2], pf[3]));
        }
    }
    if orig != 0 {
        let f: unsafe extern "system" fn(usize, usize, u32, u32) = std::mem::transmute(orig);
        f(rcx, rdx, r8, r9);
    }
}

pub unsafe fn install(image: usize) -> Result<(), String> {
    if INSTALLED.load(Ordering::SeqCst) { return Ok(()); }
    let mut at = hook::near_page(image).ok_or("no free page near image")?;
    // 0x2BD6520: push r15; push r14; push r13; push r12; push rsi; push rdi; push rbp; push rbx (12 bytes)
    hook::detour(&mut at, image + 0x2BD6520, &[0x41,0x57,0x41,0x56,0x41,0x55,0x41,0x54,0x56,0x57,0x55,0x53],
                 sim_apply_hook as *const () as usize, false, &ORIG_SIM, &PATCHES)?;
    // 0x4E89380: push r14; push rsi; push rdi; push rbx; sub rsp, 0x28 (9 bytes)
    hook::detour(&mut at, image + 0x4E89380, &[0x41,0x56,0x56,0x57,0x53,0x48,0x83,0xEC,0x28],
                 store_hook as *const () as usize, false, &ORIG_STORE, &PATCHES)?;
    INSTALLED.store(true, Ordering::SeqCst);
    crate::log("smh: diagnostic hooks installed (sim apply + param store)");
    Ok(())
}

pub fn teardown() {
    if !INSTALLED.swap(false, Ordering::SeqCst) { return; }
    let n = unsafe { hook::undo_detours(&PATCHES) };
    crate::log(&format!("smh: diagnostic hooks removed ({n})"));
}
