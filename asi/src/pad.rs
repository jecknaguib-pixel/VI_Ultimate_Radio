//! Controller skip + station volume hotkeys.
//!
//! Skip: hold d-pad left (the radio wheel) and press B for the next song, X to go back (Circle and Square on a
//! DualSense or DualShock 4). Read straight from the controller, only while the game window is in front: through
//! XInput (as larp reads it), or, for those two, which are not XInput devices and which vodka reads over HID,
//! from their HID reports (hidpad.rs). link.rs acts on a press only while the game plays our station.
//! `controller_skip = false` in vi_ultimate_radio.toml turns the skip off.
//!
//! Station volume (`station_volume = true`, default): Ctrl+Up / Ctrl+Down change the current context's level by 5%
//! (hold to repeat); LT/RT change it by 10% while the radio wheel is held open (controller d-pad left, or the
//! keyboard wheel hold keys used by the game: Q / CapsLock in a car, Left on foot). Levels are kept per context
//! (car / on foot) by volume.rs, which also applies the gain and saves the files. The game sees the buttons too.

use crate::log;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CAPITAL, VK_CONTROL, VK_DOWN, VK_LEFT, VK_Q, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

// XINPUT_GAMEPAD wButtons (hidpad.rs reports a DualSense or DualShock 4 in the same layout)
pub(crate) const DPAD_LEFT: u16 = 0x0004;
pub(crate) const B: u16 = 0x2000;
pub(crate) const X: u16 = 0x4000;
/// A press waits this long for link.rs (a busy tick can take a moment); older ones are dropped, never acted on late.
const FRESH: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(10);
/// An empty controller slot is slow to ask (XInput); empty ones are looked at this often.
const SCAN: Duration = Duration::from_secs(2);

const TRIGGER_THRESHOLD: u8 = 64;
const PAD_VOLUME_STEP: u8 = 10;
const KEY_VOLUME_STEP: u8 = 5;
const VOLUME_HOLD: Duration = Duration::from_millis(300);
const VOLUME_REPEAT: Duration = Duration::from_millis(100);
const KEY_VOLUME_HOLD: Duration = Duration::from_millis(350);
const KEY_VOLUME_REPEAT: Duration = Duration::from_millis(110);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skip { Next, Previous }

/// One reading of a pad: XInput button bits and analog trigger values (0..255, hidpad.rs maps the same layout).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Sample { pub buttons: u16, pub lt: u8, pub rt: u8 }

static STOP: AtomicBool = AtomicBool::new(false);
static SKIP_ENABLED: AtomicBool = AtomicBool::new(true);
static VOLUME_ENABLED: AtomicBool = AtomicBool::new(true);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static PRESSES: Mutex<Vec<(Instant, Skip)>> = Mutex::new(Vec::new());

/// XINPUT_STATE
#[repr(C)]
#[derive(Default)]
struct State { packet: u32, buttons: u16, lt: u8, rt: u8, lx: i16, ly: i16, rx: i16, ry: i16 }
type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;

fn presses() -> std::sync::MutexGuard<'static, Vec<(Instant, Skip)>> { PRESSES.lock().unwrap_or_else(|p| p.into_inner()) }

/// The presses waiting for link.rs, oldest first, with when each was made; each is handed out once.
pub fn take() -> Vec<(Instant, Skip)> {
    presses().drain(..).filter(|(t, _)| fresh(*t)).collect()
}

/// A press made at `t` may still be acted on (link.rs checks again right before it skips).
pub fn fresh(t: Instant) -> bool { t.elapsed() < FRESH }

/// A press is waiting (link.rs then ticks at once).
pub fn pending() -> bool { presses().iter().any(|(t, _)| fresh(*t)) }

pub fn start(skip_on: bool, volume_on: bool) {
    let mut t = match THREAD.lock() { Ok(t) => t, Err(_) => return };
    // an unload has begun (vi_link_stop): nothing new starts (checked under the lock stop() takes)
    if t.is_some() || crate::QUIT.load(Ordering::SeqCst) { return; }
    SKIP_ENABLED.store(skip_on, Ordering::SeqCst);
    VOLUME_ENABLED.store(volume_on, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    match std::thread::Builder::new().name("vi_ultimate_radio pad".into()).spawn(run) {
        Ok(h) => { *t = Some(h); }
        Err(e) => log(&format!("pad: thread spawn failed: {e}")),
    }
}

/// Stop the thread and wait for it (up to 5 s). true = gone.
pub fn stop() -> bool {
    STOP.store(true, Ordering::SeqCst);
    let h = match THREAD.lock() { Ok(mut t) => t.take(), Err(_) => return false };
    let Some(h) = h else { return true };
    use std::os::windows::io::AsRawHandle;
    if unsafe { WaitForSingleObject(h.as_raw_handle() as _, 5000) } != WAIT_OBJECT_0 {
        log("pad: thread did not stop within 5 s");
        if let Ok(mut t) = THREAD.lock() { *t = Some(h); }
        return false;
    }
    let _ = h.join();
    true
}

/// XInput, loaded here (no import of ours, so no load failure where it is missing); run() frees it when it ends.
fn xinput() -> Option<(HMODULE, GetState)> {
    for name in ["xinput1_4.dll", "xinput9_1_0.dll"] {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let m = LoadLibraryW(w.as_ptr());
            if m.is_null() { continue; }
            if let Some(f) = GetProcAddress(m, b"XInputGetState\0".as_ptr()) {
                return Some((m, std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(f)));
            }
            FreeLibrary(m);
        }
    }
    None
}

/// The foreground window belongs to this process (the game), so a press meant for another window is not taken.
fn game_in_front() -> bool {
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() { return false; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        pid == std::process::id()
    }
}

fn key_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

/// The skips a controller's new reading asks for: X / B pressed since the last one (`last`), with d-pad left held.
fn skips(last: u16, now: u16) -> impl Iterator<Item = Skip> {
    let down = now & !last;
    let held = now & DPAD_LEFT != 0;
    [(B, Skip::Next), (X, Skip::Previous)].into_iter().filter(move |&(bit, _)| held && down & bit != 0).map(|(_, s)| s)
}

/// Queues the skips a new reading asks for (only while the game window is in front).
fn note(last: u16, now: u16, front: bool) {
    if !front || !SKIP_ENABLED.load(Ordering::Relaxed) { return; }
    let new: Vec<Skip> = skips(last, now).collect();
    if new.is_empty() { return; }
    let mut p = presses();
    p.retain(|(t, _)| t.elapsed() < FRESH); // none taken (the link thread gone): no pile-up
    p.extend(new.into_iter().map(|s| (Instant::now(), s)));
}

/// Trigger + keyboard state for station volume; polls one reading per pad thread loop.
#[derive(Default)]
struct VolumeKeys {
    prev: Sample,
    have_prev: bool,
    lt_repeat: Option<Instant>,
    rt_repeat: Option<Instant>,
    key_up_prev: bool,
    key_down_prev: bool,
    key_up_repeat: Option<Instant>,
    key_down_repeat: Option<Instant>,
}

impl VolumeKeys {
    fn poll(&mut self, cur: Sample, front: bool, baseline: bool, now: Instant) {
        if !VOLUME_ENABLED.load(Ordering::Relaxed) {
            self.lt_repeat = None;
            self.rt_repeat = None;
            self.key_up_prev = false;
            self.key_down_prev = false;
            self.key_up_repeat = None;
            self.key_down_repeat = None;
            self.prev = cur;
            self.have_prev = true;
            return;
        }
        if baseline || !self.have_prev {
            self.prev = cur;
            self.have_prev = true;
            self.lt_repeat = None;
            self.rt_repeat = None;
        } else {
            // Radio wheel held open: controller d-pad left, or the game's keyboard wheel hold keys for the context.
            let in_car = crate::volume::in_car();
            let radio_key = cur.buttons & DPAD_LEFT != 0
                || if in_car { key_down(VK_Q) || key_down(VK_CAPITAL) } else { key_down(VK_LEFT) };
            let active = front && crate::image_base() != 0 && radio_key;
            let now_lt = cur.lt >= TRIGGER_THRESHOLD;
            let now_rt = cur.rt >= TRIGGER_THRESHOLD;
            if !active || (now_lt && now_rt) {
                self.lt_repeat = None;
                self.rt_repeat = None;
            } else {
                if !now_lt { self.lt_repeat = None; }
                if !now_rt { self.rt_repeat = None; }
                let was_lt = self.prev.lt >= TRIGGER_THRESHOLD;
                let was_rt = self.prev.rt >= TRIGGER_THRESHOLD;
                if now_lt && !was_lt && !now_rt {
                    if crate::volume::change(false, PAD_VOLUME_STEP, "LT") { self.lt_repeat = Some(now + VOLUME_HOLD); }
                } else if now_rt && !was_rt && !now_lt {
                    if crate::volume::change(true, PAD_VOLUME_STEP, "RT") { self.rt_repeat = Some(now + VOLUME_HOLD); }
                } else if now_lt && !now_rt {
                    if let Some(at) = self.lt_repeat {
                        if now >= at {
                            if crate::volume::change(false, PAD_VOLUME_STEP, "LT") { self.lt_repeat = Some(now + VOLUME_REPEAT); }
                            else { self.lt_repeat = None; }
                        }
                    }
                } else if now_rt && !now_lt {
                    if let Some(at) = self.rt_repeat {
                        if now >= at {
                            if crate::volume::change(true, PAD_VOLUME_STEP, "RT") { self.rt_repeat = Some(now + VOLUME_REPEAT); }
                            else { self.rt_repeat = None; }
                        }
                    }
                }
            }
            self.prev = cur;
        }
        // Ctrl+Up / Ctrl+Down: station volume 5% per step, hold to repeat, any time in the game.
        let ctrl = key_down(VK_CONTROL);
        let up = front && ctrl && key_down(VK_UP);
        let down = front && ctrl && key_down(VK_DOWN);
        if !up { self.key_up_repeat = None; }
        if !down { self.key_down_repeat = None; }
        if up && down {
            self.key_up_repeat = None;
            self.key_down_repeat = None;
        } else if up && !self.key_up_prev {
            if crate::volume::change(true, KEY_VOLUME_STEP, "Ctrl+Up") { self.key_up_repeat = Some(now + KEY_VOLUME_HOLD); }
        } else if down && !self.key_down_prev {
            if crate::volume::change(false, KEY_VOLUME_STEP, "Ctrl+Down") { self.key_down_repeat = Some(now + KEY_VOLUME_HOLD); }
        } else if up {
            if let Some(at) = self.key_up_repeat {
                if now >= at {
                    if crate::volume::change(true, KEY_VOLUME_STEP, "Ctrl+Up") { self.key_up_repeat = Some(now + KEY_VOLUME_REPEAT); }
                    else { self.key_up_repeat = None; }
                }
            }
        } else if down {
            if let Some(at) = self.key_down_repeat {
                if now >= at {
                    if crate::volume::change(false, KEY_VOLUME_STEP, "Ctrl+Down") { self.key_down_repeat = Some(now + KEY_VOLUME_REPEAT); }
                    else { self.key_down_repeat = None; }
                }
            }
        }
        self.key_up_prev = up;
        self.key_down_prev = down;
    }
}

fn run() {
    let xi = xinput();
    if SKIP_ENABLED.load(Ordering::Relaxed) {
        match xi { Some(_) => log("pad: hold d-pad left (radio wheel) and press B = next song, X = previous"),
                   None => log("pad: XInput not found (a DualSense or DualShock 4 is still read over HID)") }
        log("pad: a DualSense or DualShock 4: hold d-pad left and press Circle = next song, Square = previous");
    }
    if VOLUME_ENABLED.load(Ordering::Relaxed) {
        log("volume: Ctrl+Up / Ctrl+Down = station volume (5%, hold to repeat)");
        log("volume: hold the radio wheel (d-pad left; Q/CapsLock in a car, Left on foot) + LT/RT = station volume (10%)");
    }
    let mut last = [Sample::default(); 4];
    let mut connected = [false; 4];
    // a DualSense or DualShock 4 is not an XInput device and vodka reads it over HID (hidpad.rs); read here only
    // while no XInput pad is connected, or a pad seen both ways would skip twice for one press
    let mut hid: Option<crate::hidpad::Hid> = None;
    let mut hid_last: Option<Sample> = None; // the latest HID reading, kept while the pad reports nothing new
    let mut hid_err = String::new();
    let mut next_scan = Instant::now();
    let mut vol = VolumeKeys::default();
    while !STOP.load(Ordering::SeqCst) {
        let now = Instant::now();
        let scan = now >= next_scan;
        if scan { next_scan = now + SCAN; }
        let front = game_in_front();
        let mut cur = Sample::default();
        let mut baseline = false;
        if let Some((_, get)) = xi {
            for i in 0..4 {
                if !connected[i] && !scan { continue; }
                let mut s = State::default();
                let ok = unsafe { get(i as u32, &mut s) } == 0;
                let reading = if ok { Sample { buttons: s.buttons, lt: s.lt, rt: s.rt } } else { Sample::default() };
                if ok != connected[i] {
                    log(&format!("pad: controller {} {}", i + 1, if ok { "connected" } else { "gone" }));
                    connected[i] = ok;
                    // the first reading is the baseline: buttons already down then (held through a reconnect, or at
                    // start) are not new presses and a trigger held then is not a volume step
                    last[i] = reading;
                    if ok {
                        cur.buttons |= reading.buttons;
                        cur.lt = cur.lt.max(reading.lt);
                        cur.rt = cur.rt.max(reading.rt);
                    }
                    baseline = true;
                    continue;
                }
                if ok {
                    note(last[i].buttons, reading.buttons, front);
                    cur.buttons |= reading.buttons;
                    cur.lt = cur.lt.max(reading.lt);
                    cur.rt = cur.rt.max(reading.rt);
                    last[i] = reading;
                }
            }
        }
        if connected.iter().any(|&c| c) {
            if let Some(h) = hid.take() {
                log(&format!("pad: an XInput controller is connected; the {} is no longer read over HID", h.name()));
                hid_last = None;
                baseline = true;
            }
        } else {
            if hid.is_none() && scan {
                match crate::hidpad::Hid::open() {
                    Ok(Some(h)) => { hid = Some(h); hid_last = None; hid_err.clear(); baseline = true; }
                    Ok(None) => hid_err.clear(),
                    Err(e) => if e != hid_err { log(&format!("pad: controller found but not readable: {e}")); hid_err = e; },
                }
            }
            if let Some(h) = hid.as_mut() {
                match h.poll() {
                    Ok(Some(reading)) => {
                        if let Some(prev) = hid_last { note(prev.buttons, reading.buttons, front); }
                        else { baseline = true; }
                        hid_last = Some(reading);
                        cur = reading;
                    }
                    Ok(None) => { cur = hid_last.unwrap_or_default(); }
                    Err(()) => { log(&format!("pad: the {} is gone", h.name())); hid = None; hid_last = None; baseline = true; }
                }
            }
        }
        vol.poll(cur, front, baseline, now);
        std::thread::sleep(POLL);
    }
    drop(hid); // cancels its pending read and closes the device before the DLL can be unloaded
    if let Some((module, _)) = xi { unsafe { FreeLibrary(module); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x_and_b_skip_only_with_dpad_left_held() {
        let v = |last, now| skips(last, now).collect::<Vec<_>>();
        assert_eq!(v(0, X), vec![]);                                   // X alone: the game's
        assert_eq!(v(DPAD_LEFT, DPAD_LEFT | X), vec![Skip::Previous]);
        assert_eq!(v(DPAD_LEFT, DPAD_LEFT | B), vec![Skip::Next]);
        assert_eq!(v(0, DPAD_LEFT | X), vec![Skip::Previous]);             // both in the same poll
        assert_eq!(v(DPAD_LEFT | X, DPAD_LEFT | X), vec![]);           // held: once, not every poll
        assert_eq!(v(X, DPAD_LEFT | X), vec![]);                       // X first, then the wheel: not a new press
        assert_eq!(v(DPAD_LEFT, DPAD_LEFT | X | B), vec![Skip::Next, Skip::Previous]);
    }
}
