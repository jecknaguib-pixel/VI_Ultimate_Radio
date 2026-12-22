//! Disable every game control action while the F8 page is open.
//!
//! `PAD::DISABLE_CONTROL_ACTION(pad, hash, true)` (0x4BED290) sets the control's state to 3 and
//! zeroes its values. ui_kit calls it with `false`, which does nothing in 1.0.2.1. Instead of a
//! short hand-picked list we walk the game's control map at `input_root + 0x2C0`:
//!   +0x30 bucket count, +0x38 bucket table; bucket stride 0x90, 16 slots x 8 bytes, full key u32
//! at bucket + 0x10 + slot*8. The key list is cached so repeated calls only re-issue the disables.

use crate::game::{rb, rd, rq};
use std::sync::{LazyLock, Mutex};

const FN_INPUT_ROOT: usize = 0x0A335D0; // (0) -> input root
const FN_DISABLE_ACTION: usize = 0x04BED290; // (pad: i32, hash: u32, disable: bool) -> void
const MAP_OFF: usize = 0x2C0;
const MAP_COUNT: usize = 0x30;
const MAP_TABLE: usize = 0x38;
const BUCKET_STRIDE: usize = 0x90;
const SLOT_KEY_BASE: usize = 0x10;
const SLOT_STRIDE: usize = 8;
const SLOTS: usize = 16;

static KEYS: LazyLock<Mutex<Vec<u32>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn collect_keys(image: usize) -> Option<Vec<u32>> {
    unsafe {
        let root_fn: unsafe extern "system" fn(i32) -> usize = std::mem::transmute(image + FN_INPUT_ROOT);
        let root = root_fn(0);
        if root == 0 { return None; }
        let map = root + MAP_OFF;
        if !crate::probe::readable(map + MAP_COUNT, 0x10) { return None; }
        let count = rd(map + MAP_COUNT) as usize;
        let table = rq(map + MAP_TABLE);
        if table == 0 || count == 0 || count > 0x4000 { return None; }
        let span = count.checked_mul(BUCKET_STRIDE)?;
        // One VirtualQuery for the whole contiguous bucket table (it costs milliseconds here).
        // If the table is split across regions, fall back to per-bucket checks (rare path).
        let whole = crate::probe::readable(table, span);
        if !whole && !crate::probe::readable(table, BUCKET_STRIDE) { return None; }
        let mut keys = Vec::with_capacity(1024);
        for b in 0..count {
            let base = table + b * BUCKET_STRIDE;
            if !whole && !crate::probe::readable(base, BUCKET_STRIDE) { continue; }
            for s in 0..SLOTS {
                // Slot tag byte: high bit set = empty/tombstone; only occupied slots hold real keys.
                if rb(base + s) & 0x80 != 0 { continue; }
                let key = rd(base + SLOT_KEY_BASE + s * SLOT_STRIDE);
                if key == 0 || key == 0xffff_ffff { continue; }
                keys.push(key);
            }
        }
        Some(keys)
    }
}

pub fn block_all() {
    let image = match crate::find_image() { Some((b, _)) => b, None => return };
    let mut cache = match KEYS.lock() { Ok(g) => g, Err(_) => return };
    if cache.is_empty() {
        match collect_keys(image) {
            Some(k) if !k.is_empty() => *cache = k,
            _ => return,
        }
    }
    unsafe {
        let disable: unsafe extern "system" fn(i32, u32, u32) = std::mem::transmute(image + FN_DISABLE_ACTION);
        // Like VISE's own menu/console: groups 0 (gameplay) and 2 (frontend/game menu).
        for group in [0i32, 2] {
            for key in cache.iter() {
                disable(group, *key, 1);
            }
        }
    }
    if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::log(&format!("input: disabled {} control actions per tick (cached, groups 0 and 2)", cache.len()));
    }
}
