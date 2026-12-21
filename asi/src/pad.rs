//! Controller / keyboard skip + station volume hotkeys.
//!
//! Skip: hold d-pad left (the radio wheel) and press B for the next song, X to go back (Circle and Square on a
//! DualSense or DualShock 4); on the keyboard Ctrl+Right is next and Ctrl+Left is previous. Read straight from the
//! controller, only while the game window is in front: through XInput (as larp reads it), or, for those two, which
//! are not XInput devices and which vodka reads over HID, from their HID reports (hidpad.rs). link.rs acts on a
//! press only while the game plays our station. `controller_skip = false` / `keyboard_skip = false` in
//! vi_ultimate_radio.toml turn the respective skip off.
//!
//! Station volume (`station_volume = true`, default): Ctrl+Up / Ctrl+Down (any time in the game) and LT/RT (while
//! the radio wheel is held open: controller d-pad left, or Left arrow on a keyboard) change the current context's
//! level. A tap applies a 5% step for precise adjustment; holding for 0.5 s
//! starts a smooth Windows-style ramp (the remaining 95% takes 2.5 s, so 0..100 takes 2.5 s after the offset) until
//! released. Levels are kept per context (car / on foot) by volume.rs, which also applies the gain and saves the
//! files. The game sees the buttons too.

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
    GetAsyncKeyState, VK_CONTROL, VK_DOWN, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

// XINPUT_GAMEPAD wButtons (hidpad.rs reports a DualSense or DualShock 4 in the same layout)
pub(crate) const DPAD_LEFT: u16 = 0x0004;
pub(crate) const B: u16 = 0x2000;
pub(crate) const X: u16 = 0x4000;
/// A press waits this long for link.rs (a busy tick can take a moment); older ones are dropped, never acted on late.
const FRESH: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(10);
/// The radio wheel counts as open only after the hold key has been down this long: a single tap (left turn
/// signal) or a double tap (the game's own radio on/off switch) must not flash the HUD hints.
const WHEEL_HOLD: Duration = Duration::from_millis(200);
/// An empty controller slot is slow to ask (XInput); empty ones are looked at this often.
const SCAN: Duration = Duration::from_secs(2);

/// Analog trigger thresholds with hysteresis: an axis hovering around one threshold must not chatter into repeated
/// taps. Down at >= ON, up again only below OFF.
const TRIGGER_ON: u8 = 80;
const TRIGGER_OFF: u8 = 40;
/// Per tap / trigger press: one 5% step for precise adjustment.
const TAP_STEP: u8 = 5;
/// Holding starts the smooth ramp after this offset (like the Windows volume keys).
const HOLD_DELAY: Duration = Duration::from_millis(500);
/// Holding ramp speed: after the immediate 5% tap, the remaining 95% takes 2.5 s (38% per second), so a full
/// 0..100 sweep takes 2.5 s after the 0.5 s offset.
const RAMP_RATE: f32 = 38.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skip { Next, Previous }

/// One reading of a pad: XInput button bits and analog trigger values (0..255, hidpad.rs maps the same layout).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Sample { pub buttons: u16, pub lt: u8, pub rt: u8 }

static STOP: AtomicBool = AtomicBool::new(false);
static SKIP_ENABLED: AtomicBool = AtomicBool::new(true);
static KEYBOARD_SKIP_ENABLED: AtomicBool = AtomicBool::new(true);
static VOLUME_ENABLED: AtomicBool = AtomicBool::new(true);
/// The radio wheel hold (D-pad left, or the keyboard wheel key for the current context) is down while the
/// game window is in front: the HUD volume bar follows this (link.rs turns changes into viradio:wheel events).
static WHEEL_OPEN: AtomicBool = AtomicBool::new(false);

/// True while the player holds the radio wheel open (same condition the LT/RT volume uses).
pub fn radio_wheel_open() -> bool { WHEEL_OPEN.load(Ordering::Relaxed) }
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

pub fn start(skip_on: bool, volume_on: bool, keyboard_skip_on: bool) {
    let mut t = match THREAD.lock() { Ok(t) => t, Err(_) => return };
    // an unload has begun (vi_link_stop): nothing new starts (checked under the lock stop() takes)
    if t.is_some() || crate::QUIT.load(Ordering::SeqCst) { return; }
    SKIP_ENABLED.store(skip_on, Ordering::SeqCst);
    KEYBOARD_SKIP_ENABLED.store(keyboard_skip_on, Ordering::SeqCst);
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
fn note_enabled(last: u16, now: u16, front: bool, enabled: bool) {
    if !front || !enabled { return; }
    let new: Vec<Skip> = skips(last, now).collect();
    if new.is_empty() { return; }
    let mut p = presses();
    p.retain(|(t, _)| t.elapsed() < FRESH); // none taken (the link thread gone): no pile-up
    p.extend(new.into_iter().map(|s| (Instant::now(), s)));
}

fn note(last: u16, now: u16, front: bool) {
    note_enabled(last, now, front, SKIP_ENABLED.load(Ordering::Relaxed));
}

/// Ctrl+Right / Ctrl+Left mapped onto the gamepad skip chord (d-pad left + B / X), so the same edge detection
/// skips once per press and never repeats while the chord is held.
fn keyboard_chord(ctrl: bool, right: bool, left: bool) -> u16 {
    if !ctrl { return 0; }
    DPAD_LEFT | if right { B } else { 0 } | if left { X } else { 0 }
}

/// Trigger + keyboard state for station volume; polls one reading per pad thread loop.
#[derive(Default)]
/// Station volume hold state: a press applies one small tap step; after HOLD_DELAY the level ramps smoothly at
/// RAMP_RATE percent per second (0..100 in 2.5 s) until released. The file is saved once when the hold ends.
struct Hold {
    dir: i8,
    who_up: &'static str,
    who_down: &'static str,
    pressed_at: Option<Instant>,
    ramp_started: Option<Instant>,
    ramp_base: f32,
    last_level: u8,
    start_level: u8,
}

impl Hold {
    const fn new(who_up: &'static str, who_down: &'static str) -> Self {
        Hold { dir: 0, who_up, who_down, pressed_at: None, ramp_started: None, ramp_base: 0.0, last_level: 0, start_level: 0 }
    }

    fn finish(&mut self) {
        if self.dir != 0 && self.ramp_started.is_some() {
            let who = if self.dir > 0 { self.who_up } else { self.who_down };
            crate::volume::finish_hold(who, self.start_level);
        }
        self.dir = 0;
        self.pressed_at = None;
        self.ramp_started = None;
    }

    fn set_dir(&mut self, dir: i8, now: Instant) {
        if dir == self.dir { return; }
        self.finish();
        self.dir = dir;
        if dir != 0 {
            let who = if dir > 0 { self.who_up } else { self.who_down };
            let start = crate::volume::current();
            crate::volume::change(dir > 0, TAP_STEP, who);
            let level = crate::volume::current();
            self.start_level = start;
            self.last_level = level;
            self.pressed_at = Some(now);
            self.ramp_started = None;
        }
    }

    fn poll(&mut self, dir: i8, now: Instant) {
        if dir != self.dir { self.set_dir(dir, now); }
        if dir == 0 { return; }
        let Some(pressed) = self.pressed_at else { return; };
        if now.duration_since(pressed) < HOLD_DELAY { return; }
        let ramp_start = match self.ramp_started {
            Some(t) => t,
            None => {
                self.ramp_base = crate::volume::current() as f32;
                self.ramp_started = Some(now);
                now
            }
        };
        let elapsed = now.duration_since(ramp_start).as_secs_f32();
        let target = (self.ramp_base + dir as f32 * RAMP_RATE * elapsed).clamp(0.0, 100.0);
        let level = target.round() as u8;
        if level != self.last_level {
            crate::volume::set_live(level);
            self.last_level = level;
        }
    }
}

/// Bass boost hotkeys (Ctrl+Shift+Up / Ctrl+Shift+Down): tap = 1 dB step, hold = repeat every 150 ms after a
/// 400 ms offset. The config is written when the key is released (taps save immediately).
struct BoostHold {
    dir: i8,
    start: f32,
    pressed_at: Option<Instant>,
    next_repeat: Option<Instant>,
}

impl BoostHold {
    const fn new() -> Self { BoostHold { dir: 0, start: 0.0, pressed_at: None, next_repeat: None } }

    fn finish(&mut self) {
        if self.dir != 0 {
            let who = if self.dir > 0 { "Ctrl+Shift+Up" } else { "Ctrl+Shift+Down" };
            crate::bass::finish_boost_hold(who, self.start);
        }
        self.dir = 0;
        self.pressed_at = None;
        self.next_repeat = None;
    }

    fn poll(&mut self, dir: i8, now: Instant) {
        if dir != self.dir {
            self.finish();
            self.dir = dir;
            if dir != 0 {
                self.start = crate::bass::boost_db();
                let old = self.start;
                let new = crate::bass::set_boost_level(old + dir as f32);
                if (new - old).abs() > 0.001 {
                    let who = if dir > 0 { "Ctrl+Shift+Up" } else { "Ctrl+Shift+Down" };
                    let saved = crate::bass::save_boost_config();
                    crate::log(&format!("bass: {who} boost {old:+.1} -> {new:+.1} dB (saved={saved})"));
                }
                let t = now + Duration::from_millis(400);
                self.pressed_at = Some(now);
                self.next_repeat = Some(t);
            }
        } else if dir != 0 {
            if self.next_repeat.is_some_and(|t| now >= t) {
                crate::bass::set_boost_level(crate::bass::boost_db() + dir as f32);
                self.next_repeat = Some(now + Duration::from_millis(150));
            }
        }
    }
}

struct VolumeKeys {
    key_hold: Hold,
    pad_hold: Hold,
    boost_hold: BoostHold,
    lt_down: bool,
    rt_down: bool,
    suppress_lt: bool,
    suppress_rt: bool,
    wheel_active: bool,
    /// When the wheel hold key went down; the wheel counts as open only after WHEEL_HOLD so a quick tap
    /// (turn signal) or the game's double-tap radio on/off does not flash the HUD.
    wheel_since: Option<Instant>,
}

impl Default for VolumeKeys {
    fn default() -> Self {
        VolumeKeys { key_hold: Hold::new("Ctrl+Up", "Ctrl+Down"), pad_hold: Hold::new("RT", "LT"),
                     boost_hold: BoostHold::new(),
                     lt_down: false, rt_down: false, suppress_lt: false, suppress_rt: false, wheel_active: false,
                     wheel_since: None }
    }
}

/// Raw trigger reading with hysteresis: down at >= TRIGGER_ON, up again only below TRIGGER_OFF.
fn track_trigger(down: &mut bool, suppress: &mut bool, raw: u8) {
    if *down {
        if raw < TRIGGER_OFF { *down = false; *suppress = false; }
    } else if raw >= TRIGGER_ON {
        *down = true;
    }
}

impl VolumeKeys {
    /// Radio-wheel open/close edge. A trigger already held when the wheel opens is ignored until it is released
    /// and pressed again while the wheel stays open.
    fn note_wheel_state(&mut self, active: bool) {
        if active && !self.wheel_active {
            if self.lt_down { self.suppress_lt = true; }
            if self.rt_down { self.suppress_rt = true; }
        }
        self.wheel_active = active;
    }

    fn poll(&mut self, cur: Sample, front: bool, baseline: bool, now: Instant) {
        let ctrl = key_down(VK_CONTROL);
        let shift = key_down(VK_SHIFT);
        // The game's radio wheel is held D-pad left; on a keyboard (larp/vodka layout, DpadLeft = Left) that is the
        // Left arrow key, in a car and on foot alike. Ctrl/Shift chords (Ctrl+Left = previous track) are excluded.
        let left_key = key_down(VK_LEFT) && !ctrl && !shift;
        let radio_key = cur.buttons & DPAD_LEFT != 0 || left_key;
        if !radio_key || !front {
            self.wheel_since = None;
        } else if self.wheel_since.is_none() {
            self.wheel_since = Some(now);
        }
        let active = front && crate::image_base() != 0 && radio_key
            && self.wheel_since.is_some_and(|t| now.duration_since(t) >= WHEEL_HOLD);
        WHEEL_OPEN.store(active, Ordering::Relaxed);
        // Bass boost hotkeys (Ctrl+Shift+Up / Ctrl+Shift+Down) work whenever the game is in front, independent of
        // the volume keys' toggle; the volume chord excludes Shift so the two never fire together.
        let b_up = front && ctrl && shift && key_down(VK_UP);
        let b_down = front && ctrl && shift && key_down(VK_DOWN);
        let boost_dir = if b_up && !b_down { 1 } else if b_down && !b_up { -1 } else { 0 };
        self.boost_hold.poll(boost_dir, now);
        if !VOLUME_ENABLED.load(Ordering::Relaxed) {
            self.key_hold.set_dir(0, now);
            self.pad_hold.set_dir(0, now);
            self.lt_down = false;
            self.rt_down = false;
            self.suppress_lt = false;
            self.suppress_rt = false;
            self.wheel_active = false;
            self.wheel_since = None;
            return;
        }
        // Controller triggers: tap = TAP_STEP; hold = smooth ramp after HOLD_DELAY. Only while the radio wheel is
        // held open (controller D-pad left, or the game's keyboard wheel hold keys for the current context).
        if baseline {
            // A trigger already down when a controller connects is not a new press until released.
            self.lt_down = cur.lt >= TRIGGER_ON;
            self.rt_down = cur.rt >= TRIGGER_ON;
            self.suppress_lt = self.lt_down;
            self.suppress_rt = self.rt_down;
        }
        track_trigger(&mut self.lt_down, &mut self.suppress_lt, cur.lt);
        track_trigger(&mut self.rt_down, &mut self.suppress_rt, cur.rt);
        self.note_wheel_state(active);
        let lt_down = self.lt_down && !self.suppress_lt;
        let rt_down = self.rt_down && !self.suppress_rt;
        let pad_dir = if active && !(lt_down && rt_down) {
            if lt_down { -1 } else if rt_down { 1 } else { 0 }
        } else { 0 };
        self.pad_hold.poll(pad_dir, now);

        // Keyboard Ctrl+Up / Ctrl+Down: same mechanics, any time in the game (Shift belongs to the bass boost chord).
        let up = front && ctrl && !shift && key_down(VK_UP);
        let down = front && ctrl && !shift && key_down(VK_DOWN);
        let key_dir = if up && !down { 1 } else if down && !up { -1 } else { 0 };
        self.key_hold.poll(key_dir, now);
    }
}

fn run() {
    let xi = xinput();
    if SKIP_ENABLED.load(Ordering::Relaxed) {
        match xi { Some(_) => log("pad: hold d-pad left (radio wheel) and press B = next song, X = previous"),
                   None => log("pad: XInput not found (a DualSense or DualShock 4 is still read over HID)") }
        log("pad: a DualSense or DualShock 4: hold d-pad left and press Circle = next song, Square = previous");
    }
    if KEYBOARD_SKIP_ENABLED.load(Ordering::Relaxed) {
        log("pad: Ctrl+Right / Ctrl+Left = next / previous track");
    }
    if VOLUME_ENABLED.load(Ordering::Relaxed) {
        log("volume: Ctrl+Up / Ctrl+Down = station volume (tap 5%; hold 0.5 s then smooth, 0-100 in 2.5 s)");
        log("volume: hold the radio wheel (d-pad left or Left arrow) + LT/RT = station volume (tap 5%, hold to sweep)");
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
    let mut key_last: u16 = 0;
    while !STOP.load(Ordering::SeqCst) {
        let now = Instant::now();
        let scan = now >= next_scan;
        if scan { next_scan = now + SCAN; }
        let front = game_in_front();
        if KEYBOARD_SKIP_ENABLED.load(Ordering::Relaxed) {
            let keys = keyboard_chord(key_down(VK_CONTROL), key_down(VK_RIGHT), key_down(VK_LEFT));
            if keys != key_last {
                note_enabled(key_last, keys, front, true);
                key_last = keys;
            }
        }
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

    #[test]
    fn keyboard_ctrl_right_and_left_skip_once_per_press() {
        let k = |ctrl, right, left| keyboard_chord(ctrl, right, left);
        assert_eq!(skips(0, k(false, true, false)).count(), 0);                // Right alone: the game's
        assert_eq!(skips(0, k(true, true, false)).collect::<Vec<_>>(), vec![Skip::Next]);
        assert_eq!(skips(0, k(true, false, true)).collect::<Vec<_>>(), vec![Skip::Previous]);
        assert_eq!(skips(k(true, true, false), k(true, true, false)).count(), 0); // held: once, not every poll
        assert_eq!(skips(k(true, true, false), k(true, true, true)).collect::<Vec<_>>(), vec![Skip::Previous]);
        assert_eq!(skips(k(true, true, false), k(true, false, false)).count(), 0); // release: no repeat
    }

    #[test]
    fn trigger_held_before_the_radio_wheel_opens_is_ignored_until_released() {
        // RT held while driving (wheel closed), then the wheel opens: suppressed, no immediate volume change.
        let mut v = VolumeKeys::default();
        track_trigger(&mut v.rt_down, &mut v.suppress_rt, 220);
        v.note_wheel_state(false);
        v.note_wheel_state(true);
        assert!(v.rt_down && v.suppress_rt);
        // Release and press again while the wheel is open: a normal press now counts.
        track_trigger(&mut v.rt_down, &mut v.suppress_rt, 0);
        assert!(!v.rt_down && !v.suppress_rt);
        track_trigger(&mut v.rt_down, &mut v.suppress_rt, 220);
        v.note_wheel_state(true);
        assert!(v.rt_down && !v.suppress_rt);
        // A trigger pressed after the wheel is already open is never suppressed.
        let mut w = VolumeKeys::default();
        w.note_wheel_state(true);
        track_trigger(&mut w.lt_down, &mut w.suppress_lt, 220);
        w.note_wheel_state(true);
        assert!(w.lt_down && !w.suppress_lt);
        // LT and RT are tracked independently; closing and reopening the wheel suppresses a still-held trigger.
        let mut u = VolumeKeys::default();
        track_trigger(&mut u.lt_down, &mut u.suppress_lt, 220);
        u.note_wheel_state(true);
        u.note_wheel_state(false);
        u.note_wheel_state(true);
        assert!(u.lt_down && u.suppress_lt && !u.rt_down && !u.suppress_rt);
    }
}
