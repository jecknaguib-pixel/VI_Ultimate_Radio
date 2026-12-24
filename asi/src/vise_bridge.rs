//! VISE event bridge: the in-game Luau menu (scripts/vi_ultimate_radio.luau) reads
//! state and sends commands through VISE's host event bus.
//!
//! The DLL exports `vise_plugin_init` (VISE ABI 1.8, events from 1.3), stores
//! the host table's `subscribe_event` / `emit_event` pointers and subscribes
//! to `viradio:cmd`. If loaded by a plain ASI loader (no VISE), the functions
//! stay dormant and the radio keeps its defaults from vi_ultimate_radio.toml.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const VISE_OK: i32 = 0;
const VISE_ABI_MAJOR: u16 = 1;
/// Only the event bus (ABI 1.3) is used by this bridge.
const VISE_ABI_MINOR: u16 = 3;
const HOST_MIN_SIZE: u32 = 128; // through emit_event at offset 120 + 8 bytes

#[repr(C)]
#[derive(Clone, Copy)]
pub struct StrView {
    data: *const u8,
    len: usize,
}
impl StrView {
    fn from_bytes(b: &'static [u8]) -> Self { Self { data: b.as_ptr(), len: b.len() } }
    fn from_str(s: &str) -> Self { Self { data: s.as_ptr(), len: s.len() } }
}

#[repr(C)]
pub struct Handle {
    pub id: u32,
    pub generation: u32,
}

#[repr(C)]
pub struct PluginInfoV1 {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub name: StrView,
    pub version: StrView,
    pub author: StrView,
}

pub type SubscribeFn = unsafe extern "C" fn(*mut c_void, StrView, EventFn, *mut c_void, *mut Handle) -> i32;
pub type UnsubscribeFn = unsafe extern "C" fn(*mut c_void, Handle) -> i32;
pub type EmitFn = unsafe extern "C" fn(*mut c_void, StrView, StrView, u32) -> i32;
pub type EventFn = unsafe extern "C" fn(*mut c_void, StrView, StrView);

static CTX: AtomicUsize = AtomicUsize::new(0);
static SUB: AtomicUsize = AtomicUsize::new(0);
static UNSUB: AtomicUsize = AtomicUsize::new(0);
static EMIT: AtomicUsize = AtomicUsize::new(0);
static SUB_HANDLE: Mutex<Option<Handle>> = Mutex::new(None);
static LAST_STATE: LazyLock<Mutex<(String, Instant)>> = LazyLock::new(|| Mutex::new((String::new(), Instant::now() - Duration::from_secs(99))));
static PENDING: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// The Lua menu asked for the running-app list ("Any running app" picker); the link thread sends it.
static PROCS_WANTED: AtomicBool = AtomicBool::new(false);

const NAME: &[u8] = b"vi_ultimate_radio";
const VERSION: &[u8] = b"1.1.5";
const AUTHOR: &[u8] = b"vzlslvt";
const EVT_CMD: &[u8] = b"viradio:cmd";

/// Exported for VISE: called when the DLL is loaded as a VISE plugin.
#[no_mangle]
pub unsafe extern "C" fn vise_plugin_init(host: *const u8, info: *mut PluginInfoV1) -> i32 {
    if host.is_null() || info.is_null() { return 1; }
    let host_size = std::ptr::read_unaligned(host as *const u32);
    let abi_major = std::ptr::read_unaligned(host.add(4) as *const u16);
    let abi_minor = std::ptr::read_unaligned(host.add(6) as *const u16);
    if host_size < HOST_MIN_SIZE || abi_major != VISE_ABI_MAJOR || abi_minor < VISE_ABI_MINOR {
        crate::log(&format!("vise: host ABI {abi_major}.{abi_minor} has no event bus; menu bridge disabled"));
        return 2;
    }
    let ctx = std::ptr::read_unaligned(host.add(8) as *const usize);
    let sub = std::ptr::read_unaligned(host.add(104) as *const usize);
    let unsub = std::ptr::read_unaligned(host.add(112) as *const usize);
    let emit = std::ptr::read_unaligned(host.add(120) as *const usize);
    CTX.store(ctx, Ordering::SeqCst);
    SUB.store(sub, Ordering::SeqCst);
    UNSUB.store(unsub, Ordering::SeqCst);
    EMIT.store(emit, Ordering::SeqCst);
    *info = PluginInfoV1 {
        size: std::mem::size_of::<PluginInfoV1>() as u32,
        abi_major: VISE_ABI_MAJOR,
        abi_minor: VISE_ABI_MINOR,
        name: StrView::from_bytes(NAME),
        version: StrView::from_bytes(VERSION),
        author: StrView::from_bytes(AUTHOR),
    };
    subscribe_cmd();
    crate::log(&format!("vise: bridge ready (ABI {abi_major}.{abi_minor})"));
    VISE_OK
}

#[no_mangle]
pub unsafe extern "C" fn vise_plugin_shutdown(_host: *const u8) {
    let unsub = UNSUB.load(Ordering::SeqCst);
    if unsub != 0 {
        if let Ok(mut h) = SUB_HANDLE.lock() {
            if let Some(handle) = h.take() {
                let f: UnsubscribeFn = std::mem::transmute(unsub);
                f(CTX.load(Ordering::SeqCst) as *mut c_void, handle);
            }
        }
    }
    // Stop every worker (link, beat, files, pad) and wait for them before VISE may unload us.
    crate::QUIT.store(true, Ordering::SeqCst);
    let _ = crate::link::vi_link_stop(std::ptr::null());
    crate::hair::restore_now("shutdown");
    crate::deform::restore("shutdown");
    CTX.store(0, Ordering::SeqCst);
    EMIT.store(0, Ordering::SeqCst);
    SUB.store(0, Ordering::SeqCst);
}

unsafe fn subscribe_cmd() {
    let sub = SUB.load(Ordering::SeqCst);
    if sub == 0 { return; }
    let f: SubscribeFn = std::mem::transmute(sub);
    let mut handle = Handle { id: 0, generation: 0 };
    let rc = f(CTX.load(Ordering::SeqCst) as *mut c_void, StrView::from_bytes(EVT_CMD), on_cmd, std::ptr::null_mut(), &mut handle);
    if rc == VISE_OK {
        if let Ok(mut h) = SUB_HANDLE.lock() { *h = Some(handle); }
        crate::log("vise: subscribed to viradio:cmd");
    } else {
        crate::log(&format!("vise: subscribe viradio:cmd returned {rc}"));
    }
}

unsafe extern "C" fn on_cmd(_user: *mut c_void, _name: StrView, payload: StrView) {
    if payload.data.is_null() || payload.len == 0 { return; }
    let s = std::slice::from_raw_parts(payload.data, payload.len);
    if let Ok(text) = std::str::from_utf8(s) {
        // A panic must never cross the FFI boundary into the host.
        let _ = std::panic::catch_unwind(|| handle_command(text));
    }
}

/// Emit a host event (safe from any thread; VISE queues it for the script tick).
pub fn emit(name: &str, payload: &str) -> bool {
    let f = EMIT.load(Ordering::SeqCst);
    if f == 0 { return false; }
    let f: EmitFn = unsafe { std::mem::transmute(f) };
    let ctx = CTX.load(Ordering::SeqCst) as *mut c_void;
    let n = StrView::from_str(name);
    let p = StrView::from_str(payload);
    unsafe { f(ctx, n, p, 0) == VISE_OK }
}

fn json_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(x) => out.push(x),
                None => {}
            }
        } else { out.push(c); }
    }
    out
}

/// Tiny JSON value getter for flat command objects: `"key": "value"` / number / bool.
pub(crate) fn json_get(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let b = s.as_bytes();
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat) {
        let mut p = from + i + pat.len();
        while p < b.len() && b[p].is_ascii_whitespace() { p += 1; }
        if p >= b.len() || b[p] != b':' { from = p; continue; }
        p += 1;
        while p < b.len() && b[p].is_ascii_whitespace() { p += 1; }
        if p >= b.len() { return None; }
        if b[p] == b'"' {
            p += 1;
            let start = p;
            let mut esc = false;
            while p < b.len() {
                let c = b[p];
                if esc { esc = false; p += 1; continue; }
                if c == b'\\' { esc = true; p += 1; continue; }
                if c == b'"' { return Some(json_unescape(&s[start..p])); }
                p += 1;
            }
            return None;
        }
        let start = p;
        while p < b.len() && !matches!(b[p], b',' | b'}' | b']') && !b[p].is_ascii_whitespace() { p += 1; }
        let v = &s[start..p];
        if v == "null" { return Some(String::new()); }
        return Some(v.to_string());
    }
    None
}

fn handle_command(payload: &str) {
    let cmd = json_get(payload, "cmd").unwrap_or_default().to_ascii_lowercase();
    let src = json_get(payload, "source").or_else(|| json_get(payload, "value")).unwrap_or_default();
    match cmd.as_str() {
        "select" => {
            if src.eq_ignore_ascii_case("auto") {
                let saved = crate::source::set_config("source", "auto");
                crate::source::set_override(None);
                crate::log(&format!("menu: source = auto (saved={saved})"));
            } else if let Some(d) = crate::source::find(&src) {
                let id = d.id.to_string();
                let saved = crate::source::set_config("source", &id);
                crate::source::set_override(Some(&id));
                // Also make it the remembered auto-mode preference, so switching back to auto
                // later starts from the source the user actually listens to.
                crate::source::remember_used(&id);
                crate::log(&format!("menu: source = {id} (saved={saved})"));
            }
        }
        "launch" => {
            let id = if src.is_empty() { crate::source::current_id().to_string() } else { src };
            crate::source::launch(&id);
        }
        "procs" => {
            PROCS_WANTED.store(true, Ordering::SeqCst);
        }
        "select_proc" => {
            let pid = json_get(payload, "pid").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
            match crate::source::select_process(pid) {
                Some(label) => {
                    crate::log(&format!("menu: process source = {label} (pid {pid}, saved)"));
                    PROCS_WANTED.store(true, Ordering::SeqCst);
                    emit_state_now();
                }
                None => crate::log(&format!("menu: select_proc: pid {pid} is not running")),
            }
        }
        "play" | "pause" | "next" | "prev" | "previous" => {
            if let Ok(mut q) = PENDING.lock() { q.push(if cmd == "previous" { "prev".into() } else { cmd }); }
        }
        "set" => {
            let key = json_get(payload, "key").unwrap_or_default();
            let value = json_get(payload, "value").unwrap_or_default();
            if !key.is_empty() {
                let ok = crate::source::set_config(&key, &value);
                let bass = crate::bass::apply_config_value(&key, &value);
                crate::log(&format!("menu: set {key} = {value} -> {ok}{}", if bass { " (live)" } else { "" }));
                if bass { emit_state_now(); }
            }
        }
        "volume" => {
            let car = json_get(payload, "car").map(|v| v == "true" || v == "1").unwrap_or(false);
            if let Some(v) = json_get(payload, "value").and_then(|v| v.trim().parse::<i32>().ok()) {
                let v = v.clamp(0, 100) as u8;
                let changed = crate::volume::set_level(car, v);
                crate::log(&format!("menu: station volume {} = {v}%{}", if car { "car" } else { "on foot" }, if changed { "" } else { " (unchanged)" }));
                emit_state_now();
            }
        }
        "emit" => { emit_state_now(); }
        "vis" => {
            // Per-frame visual glass vibration (Luau sends the same envelopes as the body shake).
            let f = |k: &str| json_get(payload, k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
            let on = json_get(payload, "on").map(|v| v == "true" || v == "1").unwrap_or(false);
            crate::glass::frame(f("a"), f("p"), f("n"), f("z"), f("r"), on);
        }
        "hair" => {
            // Scripted wind override for the GPU strand-hair simulation (see hair.rs).
            crate::hair::command(payload);
        }
        "deform_wake" => {
            let part = json_get(payload, "part").unwrap_or_default();
            let attempt = json_get(payload, "n").unwrap_or_default();
            crate::log(&format!("deform op: wake #{attempt} part {part} (Lua poke for lazy container creation)"));
        }
        "deform_probe" => {
            crate::deform::probe();
        }
        "deform_op" => {
            crate::deform::op_cmd(payload);
        }
        "deform_parts" => {
            crate::deform::send_parts();
        }
        "hair_dbg" => {
            crate::hair::debug_log();
        }
        "hair_dump" => {
            crate::smh_dbg::dump_now();
        }
        "deform_dbg" => {
            crate::deform::debug_log();
        }
        "input_block" => {
            crate::input::block_all();
        }
        _ => {}
    }
}

pub fn take_commands() -> Vec<String> {
    PENDING.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

pub fn clear_commands() {
    if let Ok(mut q) = PENDING.lock() { q.clear(); }
}

/// True once after the menu asked for the running-app list (link thread; it has COM for the audio sessions).
pub fn take_procs_request() -> bool { PROCS_WANTED.swap(false, Ordering::SeqCst) }

/// Send the running apps with a window or audio session to the "Any running app" picker (viradio:procs).
pub fn emit_procs() {
    if !has_host() { return; }
    let list = crate::source::list_processes();
    let mut json = String::from("{\"procs\":[");
    for (i, p) in list.iter().enumerate() {
        if i > 0 { json.push(','); }
        json.push_str(&format!(
            "{{\"pid\":{},\"exe\":\"{}\",\"label\":\"{}\",\"audio\":{},\"current\":{}}}",
            p.pid, crate::source::json_escape(&p.exe), crate::source::json_escape(&p.label),
            if p.audio { "true" } else { "false" }, if p.current { "true" } else { "false" }));
    }
    json.push_str("]}");
    emit("viradio:procs", &json);
}

pub fn has_host() -> bool { EMIT.load(Ordering::SeqCst) != 0 }

/// True when a frame-generation library is loaded in the game process: NVIDIA DLSS Frame
/// Generation (Streamline's nvngx_dlssg / sl.dlss_g), AMD FSR Frame Generation or Intel XeSS FG.
/// The Lua side and the deformation oscillators use it to switch to a low-frequency,
/// FG-interpolatable profile. Once detected the module stays loaded, so cache the positive result.
pub fn fg_loaded() -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    static FG_SEEN: AtomicBool = AtomicBool::new(false);
    if FG_SEEN.load(Ordering::Relaxed) { return true; }
    fn loaded(name: &str) -> bool {
        let mut w: Vec<u16> = name.encode_utf16().collect();
        w.push(0);
        unsafe { !GetModuleHandleW(w.as_ptr()).is_null() }
    }
    let found = loaded("nvngx_dlssg.dll") || loaded("sl.dlss_g.dll")
        || loaded("amd_fidelityfx_framegeneration_dx12.dll") || loaded("libxess_fg.dll");
    if found { FG_SEEN.store(true, Ordering::Relaxed); }
    found
}

/// JSON state for the Luau menu: current source, track, status, source list.
pub fn state_json(title: &str, artist: &str, status: &str) -> String {
    let cur = crate::source::current();
    let running = crate::source::running_sources();
    let mut sources = String::from("[");
    for (i, d) in crate::source::all_sources().iter().enumerate() {
        if i > 0 { sources.push(','); }
        let run = running.iter().any(|r| *r == d.id);
        sources.push_str(&format!(
            "{{\"id\":\"{}\",\"label\":\"{}\",\"group\":\"{}\",\"running\":{},\"current\":{}}}",
            d.id, crate::source::json_escape(d.label), d.group, if run { "true" } else { "false" }, if d.id == cur.id { "true" } else { "false" }));
    }
    sources.push(']');
    let mode = crate::source::requested_mode();
    format!(
        "{{\"author\":\"vzlslvt\",\"version\":\"1.1.5\",\"source\":\"{}\",\"label\":\"{}\",\"mode\":\"{}\",\"station\":\"{}\",\"title\":\"{}\",\"artist\":\"{}\",\"status\":\"{}\",\"hotkey\":\"{}\",\"pad\":\"{}\",\"autostart\":{},\"pause_on_start\":{},\"vol_car\":{},\"vol_portable\":{},\"in_car\":{},\"volume\":{},\"volume_bar\":{},\"wheel_help\":{},\"bass_shake\":{},\"bass_motion_blur\":{},\"bass_fg_fix\":{},\"frame_gen\":{},\"bass_shake_threshold\":{},\"bass_shake_strength\":{},\"bass_shake_buzz\":{},\"bass_susp_strength\":{},\"bass_boost_db\":{},\"lang\":\"{}\",\"sources\":{}}}",
        cur.id,
        crate::source::json_escape(cur.label),
        crate::source::json_escape(&mode),
        crate::source::json_escape(&crate::source::station_name()),
        crate::source::json_escape(title),
        crate::source::json_escape(artist),
        crate::source::json_escape(status),
        crate::source::json_escape(&crate::source::config_value("gui_hotkey").unwrap_or_else(|| "F8".into())),
        crate::source::json_escape(&crate::source::config_value("gui_pad").unwrap_or_else(|| "LB+DPAD_UP".into())),
        if crate::source::config_bool("autostart", true) { "true" } else { "false" },
        if crate::source::config_bool("pause_on_start", true) { "true" } else { "false" },
        crate::volume::level(true),
        crate::volume::level(false),
        if crate::volume::in_car() { "true" } else { "false" },
        crate::volume::current(),
        if crate::source::config_bool("volume_bar", true) { "true" } else { "false" },
        if crate::source::config_bool("wheel_help", true) { "true" } else { "false" },
        if crate::bass::shake_enabled() { "true" } else { "false" },
        if crate::bass::motion_blur_enabled() { "true" } else { "false" },
        if crate::source::config_bool("bass_fg_fix", true) { "true" } else { "false" },
        if fg_loaded() { "true" } else { "false" },
        crate::bass::shake_threshold(),
        crate::bass::shake_strength(),
        crate::bass::shake_buzz(),
        // Suspension cannot be turned off (minimum 25%): the pump keeps a parked car awake so the game
        // keeps calling the bass deformation update. Values above 100% boost the bounce (up to 200%).
        crate::source::config_num("bass_susp_strength").filter(|n| n.is_finite()).unwrap_or(100.0).round()
            .clamp(crate::bass::SUSP_MIN_PCT as f64, crate::bass::SUSP_MAX_PCT as f64) as i32,
        crate::bass::boost_db().round() as i32,
        crate::source::json_escape(&crate::source::config_value("lang").unwrap_or_else(|| "en".into())),
        sources)
}

/// Emit the volume event for the context being changed (`car` or on foot); the Luau HUD shows a small game-style
/// volume bar when it arrives. The F8 state is also refreshed so the menu's sliders/readout stay current.
pub fn emit_volume_event_for(car: bool) {
    if has_host() {
        let json = format!(
            "{{\"volume\":{},\"vol_car\":{},\"vol_portable\":{},\"context\":\"{}\",\"in_car\":{}}}",
            crate::volume::level(car),
            crate::volume::level(true),
            crate::volume::level(false),
            if car { "car" } else { "on_foot" },
            if crate::volume::in_car() { "true" } else { "false" });
        emit("viradio:volume", &json);
    }
}

/// Emit the current bass-shake amount (0..1) for the Luau side, which applies the game's gameplay-camera shake
/// native each tick. Sent from the link thread at ~20 Hz while active and once when it returns to zero.
pub fn emit_bass_event(amount: f32, punch: f32, sub: f32, kick: f32, lowmid: f32, click: f32, beat: f32, bpm: f32, conf: f32, deform: bool, wake: i32) {
    if has_host() {
        emit("viradio:bass", &format!(
            "{{\"amount\":{:.3},\"punch\":{:.3},\"sub\":{:.3},\"kick\":{:.3},\"lowmid\":{:.3},\"click\":{:.3},\"beat\":{:.3},\"bpm\":{:.1},\"conf\":{:.3},\"deform\":{},\"wake\":{}}}",
            amount.clamp(0.0, 1.0), punch.clamp(0.0, 1.0), sub.clamp(0.0, 1.0), kick.clamp(0.0, 1.0),
            lowmid.clamp(0.0, 1.0), click.clamp(0.0, 1.0), beat.clamp(0.0, 1.0), bpm.clamp(0.0, 300.0), conf.clamp(0.0, 1.0),
            if deform { "true" } else { "false" }, wake));
    }
}

/// Emit the radio wheel open/closed state: the Luau HUD shows the volume bar together with the radio wheel
/// (fading in/out over 0.5 s) and hides it when the wheel closes. The current level of the active context rides
/// along so the bar is right even if no volume change happens while the wheel is open.
pub fn emit_wheel_event(open: bool) {
    if has_host() {
        let json = format!(
            "{{\"open\":{},\"volume\":{},\"vol_car\":{},\"vol_portable\":{},\"in_car\":{}}}",
            if open { "true" } else { "false" },
            crate::volume::current(),
            crate::volume::level(true),
            crate::volume::level(false),
            if crate::volume::in_car() { "true" } else { "false" });
        emit("viradio:wheel", &json);
    }
}

/// Emit when the state changed, or at least every 2 s while a host exists.
pub fn emit_state_if_changed(title: &str, artist: &str, status: &str) {
    if !has_host() { return; }
    let json = state_json(title, artist, status);
    if let Ok(mut last) = LAST_STATE.lock() {
        if last.0 == json && last.1.elapsed() < Duration::from_secs(2) { return; }
        last.0 = json.clone();
        last.1 = Instant::now();
    }
    emit("viradio:state", &json);
}

pub fn emit_state_now() {
    if !has_host() { return; }
    let st = crate::log_status();
    let (t, a) = crate::last_track();
    let json = state_json(&t, &a, &st);
    if let Ok(mut last) = LAST_STATE.lock() { last.0 = json.clone(); last.1 = Instant::now(); }
    emit("viradio:state", &json);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_get_flat() {
        let s = r#"{"cmd":"select","source":"edge","n":3,"ok":true}"#;
        assert_eq!(json_get(s, "cmd").as_deref(), Some("select"));
        assert_eq!(json_get(s, "source").as_deref(), Some("edge"));
        assert_eq!(json_get(s, "n").as_deref(), Some("3"));
        assert_eq!(json_get(s, "ok").as_deref(), Some("true"));
    }
}
