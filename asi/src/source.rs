//! Media sources for VI Ultimate Radio: one station, many players.
//!
//! A source is a media app (Yandex Music, Spotify, browser players such as
//! YouTube Music or SoundCloud, and a few desktop services). Each source lists
//! the executable names whose process tree carries its audio and the
//! SourceAppUserModelId fragments of its Windows media session. The link
//! thread picks the active source from `vi_ultimate_radio.toml` (or from the in-game
//! menu), then link/beat/inject use the selected source for commands, audio
//! capture and session volume.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use windows::Media::Control::GlobalSystemMediaTransportControlsSession as Session;

pub struct SourceDef {
    pub id: &'static str,
    pub label: &'static str,
    /// Menu group: "desktop", "browser" or "local".
    pub group: &'static str,
    /// Lowercase executable names whose process tree carries this source's audio.
    pub exes: &'static [&'static str],
    /// Lowercase fragments matched against SMTC SourceAppUserModelId.
    pub smtc: &'static [&'static str],
}

/// Built-in media sources. Order is the default auto priority; Yandex Music
/// stays first because it was the original station of this project, followed
/// by Spotify, browsers and local players.
pub static BUILTIN: &[SourceDef] = &[
    SourceDef {
        id: "yandex", label: "Yandex Music", group: "desktop",
        exes: &["яндекс музыка.exe", "yandex music.exe", "yandexmusic.exe"],
        smtc: &["ru.yandex.desktop.music", "a025c540.yandex.music", "yandex music", "yandexmusic"],
    },
    SourceDef {
        id: "spotify", label: "Spotify", group: "desktop",
        exes: &["spotify.exe"], smtc: &["spotify"],
    },
    SourceDef {
        id: "apple", label: "Apple Music", group: "desktop",
        exes: &["applemusic.exe", "itunes.exe", "music.exe"],
        smtc: &["applemusic", "apple music", "itunes", "appleinc.applemusic"],
    },
    SourceDef {
        id: "deezer", label: "Deezer", group: "desktop",
        exes: &["deezer.exe"], smtc: &["deezer"],
    },
    SourceDef {
        id: "tidal", label: "Tidal", group: "desktop",
        exes: &["tidal.exe"], smtc: &["tidal"],
    },
    SourceDef {
        id: "vk", label: "VK Music", group: "desktop",
        exes: &["vkmusic.exe", "vk music.exe", "vkмузыка.exe"],
        smtc: &["vkmusic", "vk music", "vk.music", "com.vk", "vk.com"],
    },
    SourceDef {
        id: "twitch", label: "Twitch", group: "desktop",
        exes: &["twitch.exe"], smtc: &["twitch"],
    },
    SourceDef {
        id: "edge", label: "Microsoft Edge", group: "browser",
        exes: &["msedge.exe"], smtc: &["msedge", "microsoftedge", "microsoft edge"],
    },
    SourceDef {
        id: "chrome", label: "Google Chrome", group: "browser",
        exes: &["chrome.exe"], smtc: &["chrome"],
    },
    SourceDef {
        id: "firefox", label: "Firefox", group: "browser",
        exes: &["firefox.exe"], smtc: &["firefox"],
    },
    SourceDef {
        id: "opera", label: "Opera", group: "browser",
        exes: &["opera.exe"], smtc: &["opera"],
    },
    SourceDef {
        id: "brave", label: "Brave", group: "browser",
        exes: &["brave.exe"], smtc: &["brave"],
    },
    SourceDef {
        id: "yandexbrowser", label: "Yandex Browser", group: "browser",
        exes: &["browser.exe"], smtc: &["yandexbrowser", "yandex.browser", "yandex browser"],
    },
    SourceDef {
        id: "vivaldi", label: "Vivaldi", group: "browser",
        exes: &["vivaldi.exe"], smtc: &["vivaldi"],
    },
    SourceDef {
        id: "wmp", label: "Windows Media Player", group: "local",
        exes: &["music.ui.exe", "microsoft.media.player.exe", "wmplayer.exe"],
        smtc: &["zunemusic", "microsoft.media.player", "wmplayer", "windows media player", "media player"],
    },
    SourceDef {
        id: "aimp", label: "AIMP", group: "local",
        exes: &["aimp.exe"], smtc: &["aimp"],
    },
    SourceDef {
        id: "foobar", label: "foobar2000", group: "local",
        exes: &["foobar2000.exe"], smtc: &["foobar2000", "foobar"],
    },
    SourceDef {
        id: "musicbee", label: "MusicBee", group: "local",
        exes: &["musicbee.exe"], smtc: &["musicbee"],
    },
    SourceDef {
        id: "vlc", label: "VLC", group: "local",
        exes: &["vlc.exe"], smtc: &["vlc"],
    },
    SourceDef {
        id: "mpc-hc", label: "MPC-HC", group: "local",
        exes: &["mpc-hc64.exe", "mpc-hc.exe"], smtc: &["mpc-hc", "media player classic"],
    },
    SourceDef {
        id: "mpc-be", label: "MPC-BE", group: "local",
        exes: &["mpc-be64.exe", "mpc-be.exe"], smtc: &["mpc-be"],
    },
    SourceDef {
        id: "potplayer", label: "PotPlayer", group: "local",
        exes: &["potplayer64.exe", "potplayermini64.exe", "potplayer.exe", "potplayermini.exe"],
        smtc: &["potplayer"],
    },
    SourceDef {
        id: "winamp", label: "Winamp", group: "local",
        exes: &["winamp.exe"], smtc: &["winamp"],
    },
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static OVERRIDE: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));
static CONFIG: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

/// Built-in sources plus `custom_sources` from vi_ultimate_radio.toml. Custom entries
/// are parsed in `init()` after the config is loaded; calling `all_sources`
/// before init returns only the built-in table (and never caches an empty one).
static CUSTOM: LazyLock<Mutex<Vec<&'static SourceDef>>> = LazyLock::new(|| Mutex::new(Vec::new()));

pub fn all_sources() -> Vec<&'static SourceDef> {
    let mut v: Vec<&'static SourceDef> = BUILTIN.iter().collect();
    if let Ok(c) = CUSTOM.lock() { v.extend(c.iter().copied()); }
    v
}

fn parse_custom_sources(cfg: &str) -> Vec<&'static SourceDef> {
    let mut out: Vec<&'static SourceDef> = Vec::new();
    let Some(spec) = value_in(cfg, "custom_sources") else { return out };
    for item in spec.split(';') {
        let parts: Vec<&str> = item.split('|').map(|p| p.trim()).collect();
        if parts.len() < 4 { continue; }
        let id = parts[0].to_ascii_lowercase();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') { continue; }
        if BUILTIN.iter().any(|d| d.id.eq_ignore_ascii_case(&id)) || out.iter().any(|d| d.id == id) { continue; }
        let label: &'static str = Box::leak(parts[1].to_string().into_boxed_str());
        let exes: Vec<&'static str> = parts[2].split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty())
            .map(|x| &*Box::leak(x.into_boxed_str())).collect();
        let smtc: Vec<&'static str> = parts[3].split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty())
            .map(|x| &*Box::leak(x.into_boxed_str())).collect();
        if exes.is_empty() || smtc.is_empty() { continue; }
        let id: &'static str = &*Box::leak(id.into_boxed_str());
        let def = SourceDef {
            id, label, group: "custom",
            exes: Box::leak(exes.into_boxed_slice()),
            smtc: Box::leak(smtc.into_boxed_slice()),
        };
        out.push(Box::leak(Box::new(def)));
    }
    out
}

/// `key = value` from vi_ultimate_radio.toml: comments and surrounding whitespace
/// dropped, one pair of surrounding quotes removed. None if absent.
pub fn config_value(key: &str) -> Option<String> {
    let cfg = CONFIG.lock().ok()?.clone();
    value_in(&cfg, key)
}

pub fn value_in(toml: &str, key: &str) -> Option<String> {
    for raw in toml.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else { continue };
        if !k.trim().eq_ignore_ascii_case(key) { continue; }
        let v = v.trim();
        let v = if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\''))) {
            &v[1..v.len() - 1]
        } else { v };
        return Some(v.to_string());
    }
    None
}

pub fn config_bool(key: &str, default: bool) -> bool {
    match config_value(key).map(|v| v.to_ascii_lowercase()) {
        Some(v) if matches!(v.as_str(), "true" | "on" | "yes" | "1") => true,
        Some(v) if matches!(v.as_str(), "false" | "off" | "no" | "0") => false,
        _ => default,
    }
}

pub fn config_num(key: &str) -> Option<f64> {
    config_value(key).and_then(|v| v.parse().ok())
}

pub fn station_name() -> String {
    config_value("station_name")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "VZLSLVT RADIO".to_string())
}

pub fn init() {
    let text = std::fs::read_to_string(crate::our_dir().join("vi_ultimate_radio.toml")).unwrap_or_default();
    if let Ok(mut c) = CONFIG.lock() { *c = text.clone(); }
    let custom = parse_custom_sources(&text);
    if let Ok(mut c) = CUSTOM.lock() { *c = custom; }
    let mode = value_in(&text, "source").unwrap_or_else(|| "auto".to_string());
    if mode.eq_ignore_ascii_case("auto") {
        set_current("yandex");
    } else if find(&mode).is_some() {
        set_current(&mode);
    } else {
        set_current("yandex");
    }
}

pub fn find(id: &str) -> Option<&'static SourceDef> {
    all_sources().into_iter().find(|s| s.id.eq_ignore_ascii_case(id))
}

pub fn index_of(id: &str) -> usize {
    all_sources().iter().position(|s| s.id.eq_ignore_ascii_case(id)).unwrap_or(0)
}

pub fn set_current(id: &str) {
    CURRENT.store(index_of(id), Ordering::SeqCst);
}

pub fn current() -> &'static SourceDef {
    let all = all_sources();
    let i = CURRENT.load(Ordering::SeqCst).min(all.len().saturating_sub(1));
    all[i]
}

pub fn current_id() -> &'static str { current().id }
pub fn label() -> &'static str { current().label }
pub fn is_spotify() -> bool { current().id == "spotify" }
pub fn is_yandex() -> bool { current().id == "yandex" }

/// Configured source mode: `auto` or a source id. A menu selection overrides
/// the file until the game restarts (or until auto is selected again).
pub fn requested_mode() -> String {
    if let Ok(ov) = OVERRIDE.lock() {
        if let Some(id) = ov.as_ref() {
            if find(id).is_some() { return id.clone(); }
        }
    }
    let mode = config_value("source").unwrap_or_else(|| "auto".to_string());
    if mode.eq_ignore_ascii_case("auto") || find(&mode).is_some() { mode } else { "auto".to_string() }
}

pub fn set_override(id: Option<&str>) {
    if let Ok(mut ov) = OVERRIDE.lock() {
        *ov = id.filter(|s| !s.eq_ignore_ascii_case("auto")).map(|s| s.to_string());
    }
}

pub fn auto_order() -> Vec<&'static SourceDef> {
    let order = config_value("source_order").unwrap_or_default();
    let mut out = Vec::new();
    for id in order.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(d) = find(id) {
            if !out.iter().any(|x: &&SourceDef| x.id == d.id) { out.push(d); }
        }
    }
    for d in all_sources() {
        if !out.iter().any(|x| x.id == d.id) { out.push(d); }
    }
    out
}

/// Source that owns this media session, if its AUMID or app id is known.
pub fn session_source(session: &Session) -> Option<&'static SourceDef> {
    let id = session.SourceAppUserModelId().ok()?.to_string().to_ascii_lowercase();
    session_id_source(&id)
}

pub fn session_id_source(id: &str) -> Option<&'static SourceDef> {
    let low = id.to_ascii_lowercase();
    // Yandex Music wins over Yandex Browser fragments.
    if low.contains("yandex") && (low.contains("desktop.music") || low.contains("yandex.music") || low.contains("yandexmusic") || low.contains("yandex music")) {
        return find("yandex");
    }
    for d in auto_order() {
        if d.smtc.iter().any(|p| low.contains(p)) { return Some(d); }
    }
    None
}

pub fn session_matches(session: &Session, source_id: &str) -> bool {
    let id = session.SourceAppUserModelId().ok().map(|s| s.to_string().to_ascii_lowercase()).unwrap_or_default();
    match_session_id(&id, source_id)
}

pub fn match_session_id(id_low: &str, source_id: &str) -> bool {
    if source_id == "auto" {
        session_id_source(id_low).is_some()
    } else if let Some(d) = find(source_id) {
        if d.id == "yandex" && id_low.contains("yandex") && (id_low.contains("browser") || id_low == "browser.exe") { return false; }
        if d.id == "yandexbrowser" && id_low.contains("music") { return false; }
        d.smtc.iter().any(|p| id_low.contains(p))
    } else {
        false
    }
}

pub fn is_selected_exe(name: &[u16]) -> bool {
    let name = String::from_utf16_lossy(name).to_lowercase();
    let sel = current();
    sel.exes.iter().any(|e| e.to_lowercase() == name)
}

pub fn is_selected_session(session: &Session) -> bool {
    session_matches(session, current_id())
}

pub fn exe_matches(id: &str, name: &[u16]) -> bool {
    let name = String::from_utf16_lossy(name).to_lowercase();
    find(id).map(|d| d.exes.iter().any(|e| e.to_lowercase() == name)).unwrap_or(false)
}

// ---- process / launch helpers -------------------------------------------

fn process_snapshot() -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap as isize == -1 { return out; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// True if any process of the requested source is running.
pub fn is_running(id: &str) -> bool {
    let Some(d) = find(id) else { return false };
    process_snapshot().iter().any(|(_, _, n)| d.exes.iter().any(|e| *e == n))
}

/// Every known source that currently has a process, from one process snapshot.
pub fn running_sources() -> Vec<&'static str> {
    let procs = process_snapshot();
    all_sources().iter().filter(|d| procs.iter().any(|(_, _, n)| d.exes.iter().any(|e| e.to_lowercase() == *n))).map(|d| d.id).collect()
}

fn format_config_line(key: &str, value: &str) -> String {
    let low = value.to_ascii_lowercase();
    if matches!(low.as_str(), "true" | "false") || low.parse::<f64>().is_ok() {
        format!("{key} = {value}\n")
    } else {
        format!("{key} = \"{value}\"\n")
    }
}

/// Replace (or append) one `key = value` line in vi_ultimate_radio.toml and update the
/// in-memory config, so the menu can change settings without a restart.
pub fn set_config(key: &str, value: &str) -> bool {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { return false; }
    let clean: String = value.chars().filter(|c| *c != '\n' && *c != '\r').collect();
    let path = crate::our_dir().join("vi_ultimate_radio.toml");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut out = String::new();
    let mut wrote = false;
    for raw in old.lines() {
        let t = raw.trim();
        let is_key = t.split_once('=').map(|(k, _)| k.trim().eq_ignore_ascii_case(key)).unwrap_or(false);
        if is_key {
            if !wrote {
                out.push_str(&format_config_line(key, &clean));
                wrote = true;
            }
        } else {
            out.push_str(raw);
            out.push('\n');
        }
    }
    if !wrote { out.push_str(&format_config_line(key, &clean)); }
    if std::fs::write(&path, out).is_err() { return false; }
    if let Ok(mut c) = CONFIG.lock() {
        let mut lines: Vec<String> = c.lines().map(|l| l.to_string()).collect();
        let mut found = false;
        for line in lines.iter_mut() {
            let is_key = line.trim().split_once('=').map(|(k, _)| k.trim().eq_ignore_ascii_case(key)).unwrap_or(false);
            if is_key {
                *line = format_config_line(key, &clean).trim_end().to_string();
                found = true;
                break;
            }
        }
        if !found { lines.push(format_config_line(key, &clean).trim_end().to_string()); }
        *c = lines.join("\n");
    }
    true
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn reg_string(root: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let key = wide_z(subkey);
    let val = value.map(wide_z);
    let mut size: u32 = 4096 * 2;
    let mut buf = vec![0u16; 4096];
    let rc = unsafe {
        RegGetValueW(root, key.as_ptr(), val.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null()),
                     RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
    };
    if rc != 0 || size < 2 { return None; }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn parse_command_exe(cmd: &str) -> String {
    let t = cmd.trim();
    if let Some(rest) = t.strip_prefix('"') {
        if let Some(end) = rest.find('"') { return rest[..end].to_string(); }
    }
    t.split_whitespace().next().unwrap_or("").to_string()
}

fn local_app_data() -> String {
    std::env::var("LOCALAPPDATA").unwrap_or_default()
}
fn app_data() -> String {
    std::env::var("APPDATA").unwrap_or_default()
}

/// Best-effort executable locator for a source (registry App Paths / protocol
/// registration / known install folders). Returns an existing file path.
pub fn find_exe(id: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut candidates: Vec<String> = Vec::new();
    match id {
        "yandex" => {
            for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(c) = reg_string(root, "Software\\Classes\\yandexmusic\\shell\\open\\command", None) {
                    candidates.push(parse_command_exe(&c));
                }
                if let Some(c) = reg_string(root, "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\YandexMusic.exe", None) {
                    candidates.push(c);
                }
            }
            let local = local_app_data();
            if let Ok(rd) = std::fs::read_dir(format!("{local}\\Programs\\YandexMusic")) {
                let mut best: Option<(u64, String)> = None;
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    let low = name.to_ascii_lowercase();
                    if !low.ends_with(".exe") || low.contains("uninstall") || low.contains("卸载") { continue; }
                    let sz = ent.metadata().map(|m| m.len()).unwrap_or(0);
                    if best.as_ref().map_or(true, |(b, _)| sz > *b) { best = Some((sz, ent.path().to_string_lossy().to_string())); }
                }
                if let Some((_, p)) = best { candidates.push(p); }
            }
        }
        "spotify" => {
            for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(c) = reg_string(root, "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Spotify.exe", None) {
                    candidates.push(c);
                }
            }
            candidates.push(format!("{}\\Spotify\\Spotify.exe", app_data()));
            candidates.push(format!("{}\\Microsoft\\WindowsApps\\Spotify.exe", local_app_data()));
        }
        "apple" => {
            for name in ["AppleMusic.exe", "iTunes.exe", "Music.exe"] {
                if let Some(c) = reg_string(HKEY_LOCAL_MACHINE, &format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{name}"), None) {
                    candidates.push(c);
                }
            }
            candidates.push(format!("{}\\Programs\\Apple Music\\AppleMusic.exe", local_app_data()));
        }
        "deezer" => {
            candidates.push(format!("{}\\Programs\\Deezer\\Deezer.exe", local_app_data()));
            candidates.push(format!("{}\\Microsoft\\WindowsApps\\Deezer.exe", local_app_data()));
        }
        "tidal" => candidates.push(format!("{}\\Programs\\TIDAL\\TIDAL.exe", local_app_data())),
        "aimp" => {
            for base in [format!("{}\\Programs", local_app_data()), r"C:\Program Files".to_string(), r"C:\Program Files (x86)".to_string()] {
                if let Ok(rd) = std::fs::read_dir(&base) {
                    for ent in rd.flatten() {
                        let p = ent.path().join("AIMP.exe");
                        if p.is_file() { candidates.push(p.to_string_lossy().to_string()); }
                    }
                }
            }
            if let Some(c) = reg_string(HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\AIMP.exe", None) { candidates.push(c); }
        }
        "foobar" => candidates.push(format!("{}\\Programs\\foobar2000\\foobar2000.exe", local_app_data())),
        "musicbee" => {
            candidates.push(format!("{}\\Programs\\MusicBee\\MusicBee.exe", local_app_data()));
            candidates.push(r"C:\Program Files (x86)\MusicBee\MusicBee.exe".to_string());
        }
        "vlc" => {
            candidates.push(r"C:\Program Files\VideoLAN\VLC\vlc.exe".to_string());
            candidates.push(r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe".to_string());
        }
        "mpc-hc" => candidates.push(r"C:\Program Files\MPC-HC\mpc-hc64.exe".to_string()),
        "mpc-be" => {
            candidates.push(r"C:\Program Files\MPC-BE x64\mpc-be64.exe".to_string());
            candidates.push(r"C:\Program Files\MPC-BE\mpc-be64.exe".to_string());
            candidates.push(r"C:\Program Files (x86)\MPC-BE\mpc-be.exe".to_string());
        }
        "vk" => {
            candidates.push(format!("{}\\Programs\\VK Music\\VK Music.exe", local_app_data()));
            candidates.push(format!("{}\\Programs\\VK Music\\vkmusic.exe", local_app_data()));
        }
        "twitch" => candidates.push(format!("{}\\Programs\\Twitch\\Twitch.exe", local_app_data())),
        "potplayer" => candidates.push(r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe".to_string()),
        "winamp" => candidates.push(r"C:\Program Files (x86)\Winamp\winamp.exe".to_string()),
        "wmp" => {
            candidates.push(r"C:\Program Files\Windows Media Player\wmplayer.exe".to_string());
            candidates.push(r"C:\Program Files (x86)\Windows Media Player\wmplayer.exe".to_string());
        }
        _ => {
            if let Some(d) = find(id) {
                if let Some(exe) = d.exes.first() {
                    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                        if let Some(c) = reg_string(root, &format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}"), None) {
                            candidates.push(c);
                        }
                    }
                }
            }
        }
    }
    candidates.into_iter().find(|p| !p.is_empty() && std::path::Path::new(p).is_file())
}

/// Start an app in its normal window state (never left minimized in a half-shown state);
/// the focus watcher hands focus back to the game if the freshly started app steals it.
fn launch_app(exe: &str) -> bool {
    use windows_sys::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe_w = wide(exe);
    let mut cmd = format!("\"{exe}\"");
    let mut cmd_w: Vec<u16> = cmd.encode_utf16().collect();
    cmd_w.push(0);
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    si.dwFlags = windows_sys::Win32::System::Threading::STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_SHOWNORMAL as u16;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(exe_w.as_ptr(), cmd_w.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, 0,
                       std::ptr::null(), std::ptr::null(), &si, &mut pi)
    };
    cmd.clear();
    if ok == 0 { return false; }
    unsafe {
        windows_sys::Win32::Foundation::CloseHandle(pi.hThread);
        windows_sys::Win32::Foundation::CloseHandle(pi.hProcess);
    }
    true
}

/// Start the source application minimized if configured and not running.
pub fn ensure_autostart() {
    if !config_bool("autostart", true) { return; }
    let mode = config_value("source").unwrap_or_else(|| "auto".to_string());
    let id = if !mode.eq_ignore_ascii_case("auto") && find(&mode).is_some() {
        find(&mode).map(|d| d.id.to_string()).unwrap_or(mode)
    } else if let Some(d) = config_value("autostart_source").and_then(|p| find(&p)) {
        d.id.to_string()
    } else {
        "yandex".to_string()
    };
    if let Some(d) = find(&id) {
        if d.group == "browser" {
            crate::log(&format!("autostart: {id} is a browser; not launching it"));
            return;
        }
    }
    if is_running(&id) { return; }
    match find_exe(&id) {
        Some(exe) => {
            if launch_app(&exe) {
                crate::log(&format!("autostart: {id} was not running; launched (no playback until first use)"));
                tame_launched(&id, 8000);
            } else {
                crate::log(&format!("autostart: could not launch {id} ({exe})"));
            }
        }
        None => {
            if id == "yandex" { crate::log("autostart: Yandex Music executable not found"); }
            else { crate::log(&format!("autostart: {id} executable not found")); }
        }
    }
}

/// Launch a source from the menu (or when its session has not appeared yet).
pub fn launch(id: &str) -> bool {
    if is_running(id) { return true; }
    match find_exe(id) {
        Some(exe) => {
            let ok = launch_app(&exe);
            crate::log(&format!("launch: {id} -> {} ({exe})", if ok { "started" } else { "failed" }));
            if ok { tame_launched(&id, 4000); }
            ok
        }
        None => {
            crate::log(&format!("launch: {id} executable not found"));
            false
        }
    }
}

/// Minimal JSON string escaping for our state/event payloads.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---- window focus / launch helpers (autostart and first-session poke) ----

fn source_pids_for(id: &str) -> Vec<u32> {
    let Some(d) = find(id) else { return Vec::new() };
    let names: Vec<String> = d.exes.iter().map(|e| e.to_lowercase()).collect();
    process_snapshot().into_iter().filter(|(_, _, n)| names.iter().any(|e| e == n)).map(|(pid, _, _)| pid).collect()
}

fn top_windows_for_pids(pids: &[u32]) -> Vec<isize> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Found { pids: Vec<u32>, out: Vec<isize> }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut Found);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if !f.pids.contains(&pid) { return 1; }
        if !GetWindow(h, GW_OWNER).is_null() { return 1; }
        if GetWindowTextLengthW(h) <= 0 { return 1; }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
        if class == "Chrome_WidgetWin_1" || IsWindowVisible(h) != 0 {
            f.out.push(h as isize);
        }
        1
    }
    let mut f = Found { pids: pids.to_vec(), out: Vec::new() };
    if f.pids.is_empty() { return Vec::new(); }
    unsafe { EnumWindows(Some(each), &mut f as *mut Found as LPARAM); }
    f.out
}

/// The largest visible top-level window of this process (the game window).
pub fn game_window() -> Option<isize> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Found { pid: u32, best: isize, area: i64 }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut Found);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid != f.pid || IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() { return 1; }
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut rc) == 0 { return 1; }
        let area = (rc.right - rc.left).max(0) as i64 * (rc.bottom - rc.top).max(0) as i64;
        if area > f.area { f.area = area; f.best = h as isize; }
        1
    }
    let mut f = Found { pid: std::process::id(), best: 0, area: -1 };
    unsafe { EnumWindows(Some(each), &mut f as *mut Found as LPARAM); }
    if f.best != 0 { Some(f.best) } else { None }
}

fn set_foreground(h: isize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if h == 0 { return false; }
    unsafe {
        let hw = h as HWND;
        if IsWindow(hw) == 0 { return false; }
        if IsIconic(hw) != 0 { ShowWindow(hw, SW_RESTORE); std::thread::sleep(std::time::Duration::from_millis(60)); }
        if IsWindowVisible(hw) == 0 { ShowWindow(hw, SW_SHOW); std::thread::sleep(std::time::Duration::from_millis(60)); }
        SetForegroundWindow(hw);
        std::thread::sleep(std::time::Duration::from_millis(90));
        if GetForegroundWindow() == hw { return true; }
        keybd_event(VK_MENU as u8, 0, 0, 0);
        std::thread::sleep(std::time::Duration::from_millis(20));
        SetForegroundWindow(hw);
        std::thread::sleep(std::time::Duration::from_millis(20));
        keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
        std::thread::sleep(std::time::Duration::from_millis(90));
        GetForegroundWindow() == hw
    }
}

pub fn restore_game_focus() -> bool {
    match game_window() { Some(g) => set_foreground(g), None => false }
}

/// The largest visible titled top-level window of the app (its main window; hidden Chromium helpers are skipped).
fn main_window_for_pids(pids: &[u32]) -> Option<isize> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Found { pids: Vec<u32>, best: isize, area: i64 }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let f = &mut *(lp as *mut Found);
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if !f.pids.contains(&pid) || !GetWindow(h, GW_OWNER).is_null() || GetWindowTextLengthW(h) <= 0 { return 1; }
        if IsWindowVisible(h) == 0 { return 1; }
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut rc) == 0 { return 1; }
        let area = (rc.right - rc.left).max(0) as i64 * (rc.bottom - rc.top).max(0) as i64;
        if area > f.area { f.area = area; f.best = h as isize; }
        1
    }
    let mut f = Found { pids: pids.to_vec(), best: 0, area: -1 };
    if f.pids.is_empty() { return None; }
    unsafe { EnumWindows(Some(each), &mut f as *mut Found as LPARAM); }
    if f.best != 0 { Some(f.best) } else { top_windows_for_pids(pids).into_iter().next() }
}

/// Start playback in a freshly running app that has never published a media session:
/// briefly focus its main window, press K (Yandex Music's play/pause hotkey) and give
/// focus back to the game. link.rs calls it only while the app runs without a session
/// and our station wants audio; existing sessions that merely flicker are not poked.
pub fn poke_source(id: &str) -> bool {
    let pids = source_pids_for(id);
    if pids.is_empty() { return false; }
    let Some(win) = main_window_for_pids(&pids) else {
        crate::log(&format!("poke: {id} has no visible main window"));
        return false;
    };
    let game = game_window();
    if !set_foreground(win) {
        crate::log(&format!("poke: could not focus {id}'s window"));
        restore_game_focus();
        return false;
    }
    std::thread::sleep(std::time::Duration::from_millis(180));
    let fg = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let mut fgpid = 0u32;
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, &mut fgpid); }
    if !pids.contains(&fgpid) {
        crate::log(&format!("poke: {id}'s window did not take focus"));
        restore_game_focus();
        return false;
    }
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        let mut inputs: [INPUT; 2] = std::mem::zeroed();
        inputs[0].r#type = INPUT_KEYBOARD;
        inputs[0].Anonymous.ki.wVk = 0;
        inputs[0].Anonymous.ki.wScan = 0x25; // PC scancode of K
        inputs[0].Anonymous.ki.dwFlags = KEYEVENTF_SCANCODE;
        inputs[1] = inputs[0];
        inputs[1].Anonymous.ki.dwFlags = KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP;
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    if let Some(g) = game { set_foreground(g); } else { restore_game_focus(); }
    crate::log(&format!("first use: pressed K in {id} to start playback (no session yet)"));
    true
}

/// Source that should lead the auto mode: the configured explicit source,
/// else `autostart_source`, else Yandex Music.
pub fn preferred_source() -> String {
    let mode = config_value("source").unwrap_or_else(|| "auto".to_string());
    if !mode.eq_ignore_ascii_case("auto") {
        if let Some(d) = find(&mode) { return d.id.to_string(); }
    }
    if let Some(d) = config_value("autostart_source").and_then(|p| find(&p)) {
        return d.id.to_string();
    }
    "yandex".to_string()
}

/// After launching a player, give focus back to the game if the freshly
/// started app takes it. It never minimizes or otherwise touches the app's
/// windows, and it stops as soon as the game has kept focus for a moment, so
/// opening the app yourself is never fought.
fn tame_launched(id: &str, wait_ms: u64) {
    let id = id.to_string();
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let end = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
        let mut seen_app = false;
        let mut calm_since: Option<std::time::Instant> = None;
        while std::time::Instant::now() < end {
            let pids = source_pids_for(&id);
            if !pids.is_empty() {
                if !seen_app { seen_app = !top_windows_for_pids(&pids).is_empty(); }
                let fg = unsafe { GetForegroundWindow() };
                let mut fgpid = 0u32;
                if !fg.is_null() { unsafe { GetWindowThreadProcessId(fg, &mut fgpid); } }
                if pids.contains(&fgpid) && fg != std::ptr::null_mut() {
                    // the freshly started app took focus: hand it back to the game once
                    calm_since = None;
                    restore_game_focus();
                    crate::log(&format!("autostart: {id} took focus; returned to the game"));
                } else if let Some(g) = game_window() {
                    if fg as isize == g {
                        if seen_app {
                            let t = *calm_since.get_or_insert_with(std::time::Instant::now);
                            // stable for a moment after the window appeared: no late focus grab expected
                            if t.elapsed() >= std::time::Duration::from_millis(1400) { break; }
                        }
                    } else if seen_app {
                        // the user switched to some other window themselves: do not interfere
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(70));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_reads_values_and_comments() {
        let t = "# c\nsource = \"auto\"\nautostart = true\npause_on_start=false # x\nstation_name = 'VZLSLVT RADIO'\n";
        assert_eq!(value_in(t, "source").as_deref(), Some("auto"));
        assert_eq!(value_in(t, "pause_on_start").as_deref(), Some("false"));
        assert_eq!(value_in(t, "station_name").as_deref(), Some("VZLSLVT RADIO"));
    }

    #[test]
    fn known_sessions_map_to_sources() {
        assert_eq!(session_id_source("ru.yandex.desktop.music").map(|s| s.id), Some("yandex"));
        assert_eq!(session_id_source("A025C540.Yandex.Music_vfvw9svesycw6!App").map(|s| s.id), Some("yandex"));
        assert_eq!(session_id_source("Spotify.exe").map(|s| s.id), Some("spotify"));
        assert_eq!(session_id_source("MSEdge").map(|s| s.id), Some("edge"));
        assert_eq!(session_id_source("Chrome").map(|s| s.id), Some("chrome"));
        assert_eq!(session_id_source("Firefox").map(|s| s.id), Some("firefox"));
    }
}
