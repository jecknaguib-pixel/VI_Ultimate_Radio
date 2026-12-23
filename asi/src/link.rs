//! Step 5: the Spotify link in-process (replaces tools/radio_link.py). One thread of ours polls every 0.5 s:
//! - the game: our station is current (radio object +0xF60 == clone) and the radio is on (+0x1000); after that, for as
//!   long as the game goes on playing it (the car left running, a cutscene; see OWN_AT_MS); and with
//!   `world_radios = true` in vi_ultimate_radio.toml (off by default: it is the player's own Spotify), whenever the game is
//!   running wave players of our station at all (a radio in the world tuned to it; see game_plays_us);
//! - Spotify desktop through the Windows media session API (GlobalSystemMediaTransportControls, the same API
//!   tools/spotify_ctl.py uses; no Spotify keys): plays while our station is on, pauses when the player leaves it
//!   (only if it was playing for us), and puts each new title/artists into the wheel's song text (songs::set_song);
//!   its play state also gates the in-car dancing (dance::MUSIC);
//! - item 3 (inject.rs): while our station plays and the wave player hook is in, Spotify's own output is lowered to
//!   -80 dB and its captured audio goes through the game. Leaving the station, Spotify keeps playing (lowered) for
//!   GRACE, so a short gap (the game briefly not playing it, scrolling away and back on the wheel) is bridged and
//!   coming back is instant; then it is paused and its volume put back. The game state is checked every 50 ms.
//! - `continuous_playback = true` in vi_ultimate_radio.toml (issue #20): once the station has played, Spotify never pauses for
//!   leaving it; it plays on lowered (heard nowhere) like a live station, until the game exits. The exit guard
//!   (inject.rs) pauses it then, before its volume comes back, unless it is to be handed back playing (below).
//! - Spotify already playing on the PC when the game world loads: paused once (`pause_on_start`, the default), so it
//!   only plays through the station. With `pause_on_start = false` in vi_ultimate_radio.toml it is left alone, and a Spotify
//!   that was playing before the station took it is handed back playing (after HANDBACK_GRACE) when the player leaves.
//! Unload: tools/inject.py calls vi_link_stop first, which waits until the thread has fully exited; DLL code must not
//! be running on any thread when FreeLibrary unmaps it.
use crate::game::*;
use crate::{log, songs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_collections::IVectorView;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

static STOP: AtomicBool = AtomicBool::new(false);
/// After the player leaves our station Spotify plays on (lowered, inaudible) this long before it is paused. Short: the
/// song moves on unheard meanwhile (30 s skipped half a minute of a song each time the wheel passed the station).
const GRACE: Duration = Duration::from_secs(5);
/// Same, for a Spotify handed back playing (pause_on_start = false): shorter, or leaving the car would be GRACE of silence.
const HANDBACK_GRACE: Duration = Duration::from_secs(2);
/// pause_on_start: only a Spotify seen playing this soon after the link starts (the world just loaded) is paused.
const START_CHECK: Duration = Duration::from_secs(15);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn start() {
    let mut t = match THREAD.lock() { Ok(t) => t, Err(_) => return };
    if t.is_some() { return; }
    STOP.store(false, Ordering::SeqCst);
    match std::thread::Builder::new().name("vi_ultimate_radio link".into()).spawn(run) {
        Ok(h) => { *t = Some(h); log("link: thread started"); }
        Err(e) => log(&format!("link: thread spawn failed: {e}")),
    }
}

/// Stop the DLL's threads before an unload: the start-up thread (it may still be waiting for the game, see
/// lib.rs wait_ready), the beat thread (beat.rs) and the link thread; waits up to 10 s / 5 s. 0 = both gone, 1 = something still runs (do not
/// unload then).
#[no_mangle]
pub unsafe extern "system" fn vi_link_stop(_: *const u64) -> u32 {
    crate::QUIT.store(true, Ordering::SeqCst);
    let t0 = Instant::now();
    while crate::RUNNING.load(Ordering::SeqCst) {
        if t0.elapsed() > Duration::from_secs(10) { log("link: start-up thread did not stop within 10 s"); return 1; }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(100)); // its last instructions after clearing RUNNING

    if !crate::files::stop() { return 1; }
    if !crate::pad::stop() { return 1; }
    if !crate::beat::stop() { return 1; }
    STOP.store(true, Ordering::SeqCst);
    // the link thread stops pad + files again on its way out (it may have started them); one that timed out there is
    // handed back and still runs: then no unload. Checked after the link thread is gone, here and on a retry
    let children = || if crate::pad::stop() && crate::files::stop() { 0 } else { 1 };
    let h = match THREAD.lock() { Ok(mut t) => t.take(), Err(_) => return 1 };
    let Some(h) = h else { return children() };
    use std::os::windows::io::AsRawHandle;
    if WaitForSingleObject(h.as_raw_handle() as _, 5000) != WAIT_OBJECT_0 {
        log("link: thread did not stop within 5 s");
        if let Ok(mut t) = THREAD.lock() { *t = Some(h); }
        return 1;
    }
    let _ = h.join();
    log("link: thread stopped");
    children()
}

/// DllMain detach: by now the thread must be gone (inject.py unload calls vi_link_stop first).
pub fn on_detach() {
    STOP.store(true, Ordering::SeqCst);
    if let Ok(t) = THREAD.try_lock() {
        if t.is_some() { log("link: WARNING: unloading while the link thread runs (vi_link_stop was not called)"); }
    }
}

fn status_name(s: Status) -> &'static str {
    match s.0 { 0 => "closed", 1 => "opened", 2 => "changing", 3 => "stopped", 4 => "playing", 5 => "paused", _ => "?" }
}

struct Link {
    vol: crate::inject::SourceVolume,
    car: CarRadio,
    last_stats: Instant,
    left_at: Option<Instant>, // the player left our station while the source played for it
    last_playing: bool,
    mgr: Option<Manager>,
    next_mgr_try: Instant,
    ours_playing: bool,      // Spotify was playing for our station (only then do we pause it when the player leaves)
    last_state: String,
    last_song: (String, String),
    last_err: String,
    // all the song's artists (artists.rs, Spotify's accessibility tree; the media session has the first one only)
    artists: crate::artists::Artists,
    raw: (String, String, String, i32), // the media session's title + artist + album + track number the list below belongs to
    all: Option<Vec<String>>,
    read_since: Option<Instant>,    // asking since then (the song changed); None: found or given up (read_wait)
    next_read: Instant,
    last_early: u32,
    last_carrier: u32,
    last_sid: u32,
    pause_on_start: bool,           // vi_ultimate_radio.toml, default true
    continuous: bool,               // vi_ultimate_radio.toml continuous_playback, default false
    start_check: Option<Instant>,   // pause_on_start: the one look at Spotify at game start is still due (until then)
    was_playing: bool,              // Spotify was already playing when our station took it
    loud: crate::loud::Loud,        // local files at the loudness of streamed songs
    local: Option<bool>,            // the song is a local file (None: not known yet)
    local_until: Option<Instant>,   // look for a local file's bar until then
    art: crate::art::Art,           // the album cover as the wheel icon (vi_ultimate_radio.toml album_art, default off)
    diag: crate::diag::Diag,        // issue #11's diagnostics (logging only)
    manual_pause: bool,             // the menu Pause button: do not auto-play until Play or a source change
    source_id: String,              // source used on the previous tick
    session_seen: bool,             // a media session of the current source was seen (its loss is then transient)
    session_missing_since: Option<Instant>, // when the current source's session was first missing (app still running)
    last_session: Option<Session>,  // the last media session of the current source (for an explicit Play while it is unlisted)
    ever_played: bool,              // the current source has been seen Playing in this app run (a later loss is transient)
    play_req_at: Option<Instant>,   // the last automatic start attempt (media key / window poke / Play)
    play_reqs: u32,                 // automatic start attempts for this missing-session gap
    last_wheel_open: bool,          // radio wheel hold on the previous tick (HUD volume bar visibility)
    last_wheel_sent: Instant,       // last viradio:wheel emit (heartbeat while the wheel stays open)
    last_bass_seq: u32,             // bass snapshot sequence seen on the previous tick
    bass_fresh_at: Option<Instant>, // when the bass snapshot last advanced (stale = station not playing)
    last_bass_amount: f32,          // last shake amount emitted to the Luau camera shake
    last_bass_active: bool,         // whether the bass event stream was active on the previous tick
    last_bass_emit: Instant,
    proc_cmd_said: bool,            // the picked-process source already logged that transport keys are ignored
}

static FILES_STARTED: AtomicBool = AtomicBool::new(false);

/// How long a song with no track number is looked for in Spotify's bar as a local file.
const LOCAL_LOOK: Duration = Duration::from_secs(30);

/// Asking Spotify's page again after a miss (a bar check is < 1 ms; artists.rs limits full searches to one a second).
const READ_EVERY: Duration = Duration::from_millis(250);
/// Spotify's page usually shows a new song within a second, but it can lag far longer (seen 2026-12-12 under VODKA:
/// more than 6 s after a run of quick skips, while the game was in front): after the first seconds, ask less often
/// (each full search can take up to artists.rs's 1.5 s timeout on this thread), and give up after two minutes.
const READ_FAST_FOR: Duration = Duration::from_secs(6);
const READ_SLOW_EVERY: Duration = Duration::from_secs(5);
const READ_GIVE_UP: Duration = Duration::from_secs(120);

/// `age` after the song changed: ask now, and again after the returned wait if it misses; None = stop asking.
fn read_wait(age: Duration) -> Option<Duration> {
    if age >= READ_GIVE_UP { None } else if age < READ_FAST_FOR { Some(READ_EVERY) } else { Some(READ_SLOW_EVERY) }
}

impl Link {
    fn read_due(&self) -> bool { self.read_since.is_some() && Instant::now() >= self.next_read }
}

fn run() {
    // Core Audio (inject.rs, Spotify's session volume) needs COM on this thread; WinRT works in the same MTA
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    crate::inject::start_watcher();
    let toml = std::fs::read_to_string(crate::our_dir().join("vi_ultimate_radio.toml")).unwrap_or_default();
    let lufs = toml_num(&toml, "local_files_lufs").filter(|v| (-30.0..=-5.0).contains(v)).unwrap_or(-14.0);
    let loud = crate::loud::Loud::new(toml_bool(&toml, "normalize_local_files").unwrap_or(true), lufs);
    if let Some(db) = volume_db(&toml) {
        crate::inject::set_volume_db(db);
        log(&format!("link: volume_db = {db:+.1}: the station plays {:.1} dB {} than the game's own stations", db.abs(),
            if db > 0.0 { "louder" } else { "quieter" }));
    }
    let mut l = Link { vol: crate::inject::SourceVolume::new(), car: CarRadio::default(), last_stats: Instant::now(), left_at: None,
                       last_playing: false, mgr: None, next_mgr_try: Instant::now(), ours_playing: false, last_state: String::new(),
                       last_song: (String::new(), String::new()), last_err: String::new(),
                       artists: crate::artists::Artists::new(), raw: (String::new(), String::new(), String::new(), -2), all: None, read_since: None,
                       next_read: Instant::now(), last_early: 0,
                       last_carrier: f32::NAN.to_bits(), last_sid: 0x10000, pause_on_start: true, continuous: false, start_check: None,
                       was_playing: false, loud, local: None, local_until: None,
                       art: crate::art::Art::new(toml_bool(&toml, "album_art").unwrap_or(false)), diag: crate::diag::Diag::new(),
                       manual_pause: false, source_id: String::new(), session_seen: false,
                       session_missing_since: None, last_session: None, ever_played: false, play_req_at: None, play_reqs: 0,
                       last_wheel_open: false, last_wheel_sent: Instant::now(), last_bass_seq: 0, bass_fresh_at: None, last_bass_amount: 0.0, last_bass_active: false,
                       last_bass_emit: Instant::now(), proc_cmd_said: false };
    crate::source::ensure_autostart();
    l.pause_on_start = toml_bool(&toml, "pause_on_start").unwrap_or(true);
    if l.pause_on_start { l.start_check = Some(Instant::now() + START_CHECK); } else { log(&format!("link: pause_on_start = false: {} playing outside the game is left alone", crate::source::label())); }
    l.continuous = toml_bool(&toml, "continuous_playback").unwrap_or(false);
    if l.continuous { log(&format!("link: continuous_playback = true: once the station has played, {} plays on (unheard) while you are away from it", crate::source::label())); }
    let skip_on = toml_bool(&toml, "controller_skip").unwrap_or(true);
    let key_skip_on = toml_bool(&toml, "keyboard_skip").unwrap_or(true);
    let vol_on = toml_bool(&toml, "station_volume").unwrap_or(true);
    if skip_on || key_skip_on || vol_on {
        crate::pad::start(skip_on, vol_on, key_skip_on);
        if !skip_on { log("link: controller_skip = false: no skipping from the controller"); }
        if !key_skip_on { log("link: keyboard_skip = false: no Ctrl+Right / Ctrl+Left track skipping"); }
        if !vol_on { log("link: station_volume = false: no station volume hotkeys"); }
    } else {
        log("link: controller_skip = false, keyboard_skip = false and station_volume = false: pad thread not started");
    }
    let world = toml_bool(&toml, "world_radios").unwrap_or(true);
    WORLD_RADIOS.store(world, Ordering::Relaxed);
    log(if world { "link: world_radios = true: the station's audio keeps playing while the game plays it at any receiver (car nearby, world radio, headphones)" }
        else { "link: world_radios = false: only the player's own radio plays the source" });
    while !STOP.load(Ordering::SeqCst) {
        if let Err(e) = l.tick() {
            let s = format!("{e}");
            if s != l.last_err { log(&format!("link: media session error: {s}")); l.last_err = s; }
            l.mgr = None; // ask for the manager again
        }
        // issue #11's diagnostics: after the tick, so a slow look into Spotify never holds up its controls
        if crate::source::is_spotify() { l.diag.tick(&mut l.artists); }
        // next full tick in 0.25 s (a new song is seen within that), or at once when the player tunes to / away from our
        // station, when a new song's artists are due to be asked for again, or when its cover is due to be read
        for _ in 0..5 {
            if STOP.load(Ordering::SeqCst) { break; }
            std::thread::sleep(Duration::from_millis(50));
            #[cfg(feature = "dev")] crate::rec::drain();
            crate::songs::report();
            if l.read_due() || l.art.due() || crate::pad::pending() { break; }
        }
    }
    // unload: Spotify playing for us (lowered) would come back at full volume; pause it first (not one to hand back)
    if l.ours_playing && crate::inject::installed() && !(l.was_playing && !l.pause_on_start) {
        if let Err(e) = l.pause_source() { log(&format!("link: pause on exit failed: {e}")); }
    }
    #[cfg(feature = "dev")] crate::rec::shutdown();
    // vi_link_stop stopped these before this thread, but this thread may have started them after that (its own
    // start-up above, still running when the unload came); vi_link_stop waits for this thread, so for them too
    crate::pad::stop();
    crate::files::stop();
    l.loud.file_measured(crate::files::take_done()); // the scan stopped before this thread (vi_link_stop)
    l.loud.finish();
    l.mgr = None;
    l.vol.shutdown();
    crate::inject::stop_watcher();
    drop(l);
    unsafe { windows::Win32::System::Com::CoUninitialize(); }
}

/// vi_ultimate_radio.toml `world_radios` (default true): keep playing while the game plays our station at any
/// receiver (the car nearby, a world radio or headphones), judged by fresh wave-player mixer callbacks. Off, only
/// the player's own car radio is followed.
static WORLD_RADIOS: AtomicBool = AtomicBool::new(true);

fn station_wants_audio(clone: usize, current: usize, on: bool, paused: bool) -> bool {
    clone != 0 && current == clone && on && !paused
}

#[derive(Default)]
struct RadioSample {
    selected: bool,
    other: bool,
    on: bool,
    paused: bool,
    in_car: bool,
}

const AUDIBLE_GAP: Duration = Duration::from_millis(600);
const CAR_MEMORY: Duration = Duration::from_secs(5);
/// A media session that vanishes while its app keeps running is usually a short flicker between tracks.
const SESSION_FLICKER: Duration = Duration::from_secs(5);
/// How long a session has to be gone (after playback worked) before an explicit Play is tried on the old handle.
const SESSION_STUCK: Duration = Duration::from_secs(8);
/// Minimum spacing between automatic start attempts while the source app runs without a media session.
const PLAY_RETRY: Duration = Duration::from_secs(4);
/// Automatic start attempts per missing-session gap (a media key, a window poke or an explicit Play).
const PLAY_TRIES: u32 = 15;

/// Follows the game's radio the way the first engine did: while in a car the radio fields decide; after getting
/// out, the station's wave-player mixer callbacks keep the audio alive as long as the game still plays it (the car
/// left nearby, even at 1% volume), and resume it if it becomes audible again; headphones / world radios are
/// recognised by successive fresh mixer callbacks too. A paused game preserves the association so unpausing resumes
/// immediately without forgetting the audible car.
#[derive(Default)]
struct CarRadio {
    radio_object: usize,
    last_audio: Option<Instant>,
    last_hits: u64,
    was_in_car: bool,
    last_world_audio: Option<Instant>,
    world_playing: bool,
}

impl CarRadio {
    fn wants_audio(&mut self, radio: RadioSample, hits: u64, now: Instant, world_radios: bool) -> bool {
        let fresh_audio = hits != self.last_hits;
        self.last_hits = hits;
        let car_wants_audio = self.car_wants_audio(&radio, fresh_audio, now);
        if car_wants_audio || radio.in_car || radio.paused || radio.other {
            self.last_world_audio = None;
            self.world_playing = false;
            return car_wants_audio;
        }
        if !world_radios {
            self.last_world_audio = None;
            self.world_playing = false;
            return false;
        }
        // Headphones and standalone radios can play the station without updating
        // the vehicle radio fields. Require successive mixer activity so the
        // last block from a receiver that just switched off doesn't start capture.
        let recently_playing = self.last_world_audio.is_some_and(|at| now.duration_since(at) < AUDIBLE_GAP);
        self.world_playing = recently_playing && (self.world_playing || fresh_audio);
        if fresh_audio { self.last_world_audio = Some(now); }
        self.world_playing
    }

    fn car_wants_audio(&mut self, radio: &RadioSample, fresh_audio: bool, now: Instant) -> bool {
        if radio.paused {
            // While the game is frozen the audio callbacks go quiet. Preserve the
            // car association so it can resume as soon as the mixer wakes up.
            if self.last_audio.is_some() { self.last_audio = Some(now); }
            return false;
        }
        let just_left = self.was_in_car && !radio.in_car;
        self.was_in_car = radio.in_car;
        if radio.selected {
            self.last_audio = radio.in_car.then_some(now);
            return true;
        }
        if radio.in_car {
            // Off and retune stop immediately inside the car. An emitter can
            // briefly have no station while stepping out; keep only the claim.
            if !radio.on || radio.other
                || self.last_audio.is_some_and(|at| now.duration_since(at) >= AUDIBLE_GAP)
            {
                self.last_audio = None;
            }
            return false;
        }
        if radio.other && !just_left {
            self.last_audio = None;
            return false;
        }
        let Some(last_audio) = self.last_audio else { return false; };
        if now.duration_since(last_audio) >= CAR_MEMORY {
            self.last_audio = None;
            return false;
        }
        if fresh_audio { self.last_audio = Some(now); }
        fresh_audio || now.duration_since(last_audio) < AUDIBLE_GAP
    }
}

impl Link {
    /// Publish metadata before artwork or accessibility lookups can stall this tick; enrich artists later.
    fn publish_song(&mut self, title: &str, artist: &str) {
        let song = song_text(title, artist, self.all.as_deref());
        if song != self.last_song {
            unsafe { songs::set_song(&song.0, &song.1); }
            log(&format!("link: song text -> {} / {}{}", song.0, song.1, if self.all.is_some() { " (all artists)" } else { "" }));
            self.last_song = song;
        }
    }

    fn pause_source(&mut self) -> windows::core::Result<()> {
        let src = crate::source::current_id();
        let mgr = match self.mgr.take() { Some(m) => m, None => Manager::RequestAsync()?.join()? };
        let sessions = mgr.GetSessions()?;
        for i in 0..sessions.Size()? {
            let s = sessions.GetAt(i)?;
            if crate::source::session_matches(&s, src) {
                s.TryPauseAsync()?.join()?;
                self.ours_playing = false;
                log(&format!("link: {} paused (unload)", crate::source::label()));
                break;
            }
        }
        Ok(())
    }

    /// Switch the selected source: pause every playing media session of the
    /// previous source first, then reset per-source state. True when changed.
    fn switch_source(&mut self, sessions: &IVectorView<Session>, src_now: &str) -> bool {
        if self.source_id == src_now { return false; }
        let mut had_old = false;
        let mut old_still_playing = false;
        if !self.source_id.is_empty() {
            had_old = true;
            let prev = self.source_id.clone();
            let prev_label = crate::source::find(&prev).map(|d| d.label).unwrap_or(prev.as_str());
            let mut paused = false;
            for i in 0..sessions.Size().unwrap_or(0) {
                let Ok(old_s) = sessions.GetAt(i) else { continue };
                if !crate::source::session_matches(&old_s, &prev) { continue; }
                let old_playing = old_s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok())
                    .map(|st| st == Status::Playing).unwrap_or(false);
                if !old_playing { continue; }
                match old_s.TryPauseAsync().and_then(|op| op.join()) {
                    Ok(true) => paused = true,
                    Ok(false) => { old_still_playing = true; log(&format!("link: previous source {prev_label} refused to pause")); }
                    Err(e) => { old_still_playing = true; log(&format!("link: pausing previous source {prev_label} failed: {e}")); }
                }
            }
            if paused { log(&format!("link: paused previous source {prev_label} before switching to {}", crate::source::label())); }
            log(&format!("link: source -> {} ({src_now})", crate::source::label()));
        }
        self.source_id = src_now.to_string();
        self.manual_pause = false;
        self.ours_playing = false;
        self.was_playing = false;
        self.last_playing = false;
        self.last_song = (String::new(), String::new());
        self.raw = (String::new(), String::new(), String::new(), -2);
        self.all = None;
        self.read_since = None;
        self.local = if crate::source::is_spotify() { None } else { Some(false) };
        self.local_until = Some(Instant::now() + LOCAL_LOOK);
        self.session_seen = false;
        self.session_missing_since = None;
        self.last_session = None;
        self.ever_played = false;
        self.play_req_at = None;
        self.play_reqs = 0;
        self.proc_cmd_said = false;
        if had_old && !old_still_playing {
            // The old app was paused (or already paused): its own volume can go back.
            self.vol.source_stopped();
        }
        true
    }

    fn state(&mut self, s: String) {
        if s != self.last_state { log(&format!("link: {s}")); self.last_state = s; }
    }

    /// (want audio, radio on, game paused) from the game's radio fields and the CarRadio tracker.
    fn radio_state(&mut self, image: usize) -> (bool, bool, bool) {
        let r = if image != 0 { radio_object(image) } else { 0 };
        crate::cargain::note_vehicle(r);
        if r != self.car.radio_object {
            self.car = CarRadio { radio_object: r, ..CarRadio::default() };
        }
        crate::volume::set_in_car(in_vehicle(r));
        if r == 0 { return (false, false, false); }
        let game_paused = crate::game::paused(image);
        let on = radio_on(r);
        let current = if on && !game_paused { unsafe { player_station(image, r) } } else { 0 };
        let clone = crate::setup::CLONE.load(Ordering::Relaxed);
        let sample = RadioSample {
            selected: station_wants_audio(clone, current, on, game_paused),
            other: on && current != 0 && current != clone,
            on,
            paused: game_paused,
            in_car: in_vehicle(r),
        };
        let hits = crate::inject::HITS.load(Ordering::Relaxed);
        let want = self.car.wants_audio(sample, hits, Instant::now(), WORLD_RADIOS.load(Ordering::Relaxed));
        (want, on, game_paused)
    }

    fn tick(&mut self) -> windows::core::Result<()> {
        if crate::vise_bridge::take_procs_request() { crate::vise_bridge::emit_procs(); }
        let image = crate::image_base();
        let (want, on, paused) = self.radio_state(image);
        let wheel_open = crate::pad::radio_wheel_open();
        let wheel_changed = wheel_open != self.last_wheel_open;
        // Re-emit the open state every 500 ms so a lost event can never leave the HUD bar stuck on screen.
        let wheel_heartbeat = wheel_open && self.last_wheel_sent.elapsed() >= Duration::from_millis(500);
        if wheel_changed || wheel_heartbeat {
            self.last_wheel_open = wheel_open;
            self.last_wheel_sent = Instant::now();
            crate::vise_bridge::emit_wheel_event(wheel_open);
            if wheel_changed {
                log(&format!("hud: radio wheel {}", if wheel_open { "open" } else { "closed" }));
            }
        }
        // Bass shake: our station's low-frequency envelope -> amount 0..1 for the Luau gameplay-camera shake.
        // Only while in the player's car and while the car radio is actually playing our station; stale snapshots
        // (station not playing / game paused) decay to zero.
        let bass = crate::bass::snapshot();
        if bass.seq != self.last_bass_seq {
            self.last_bass_seq = bass.seq;
            self.bass_fresh_at = Some(Instant::now());
        }
        let fresh = self.bass_fresh_at.is_some_and(|t| t.elapsed() < Duration::from_millis(120));
        let car_ours = crate::cargain::car_clone_active();
        // The station keeps playing around the car on foot too: the shake/deformation stream stays
        // alive near the car and fades with distance through `near` in Lua.
        let active = crate::bass::shake_enabled() && car_ours && fresh;
        let amount = if active {
            crate::bass::shake_amount(bass.level, crate::bass::shake_threshold(), crate::bass::shake_strength())
        } else {
            0.0
        };
        let was_shaking = self.last_bass_amount > 0.0;
        if (amount > 0.0) != was_shaking {
            log(&format!("bass: shake {} (level {:.2}, amount {:.2}, sub {:.2} kick {:.2} punch {:.2} click {:.2} bpm {:.0} conf {:.2}, in_car {}, car plays ours {})",
                if amount > 0.0 { "start" } else { "stop" }, bass.level, amount, bass.sub, bass.kick, bass.punch, bass.click, bass.bpm, bass.conf, crate::volume::in_car(), car_ours));
        }
        // Bass event stream at ~60 Hz while the station plays from the player's car (shake, camera, deformation).
        let heartbeat = active && self.last_bass_emit.elapsed() >= Duration::from_millis(16);
        let changed = (amount - self.last_bass_amount).abs() > 0.002 || active != self.last_bass_active;
        if (active || self.last_bass_active) && (heartbeat || changed) {
            let on = active && bass.level > 0.02;
            let deform_armed = crate::deform::is_armed();
            let wake_part = if deform_armed { 0 } else { crate::deform::wake_part_id() };
            crate::vise_bridge::emit_bass_event(
                amount,
                if on { bass.punch } else { 0.0 },
                if on { bass.sub } else { 0.0 },
                if on { bass.kick } else { 0.0 },
                if on { bass.lowmid } else { 0.0 },
                if on { bass.click } else { 0.0 },
                if on { bass.beat } else { 0.0 },
                if on { bass.bpm } else { 0.0 },
                if on { bass.conf } else { 0.0 },
                deform_armed, wake_part);
            self.last_bass_amount = amount;
            self.last_bass_active = active;
            self.last_bass_emit = Instant::now();
        }
        let skips = crate::pad::take(); // controller presses (pad.rs): acted on below, or dropped
        let hook = crate::inject::installed();
        let inj = hook && crate::beat::available();
        if want {
            self.left_at = None;
            self.vol.cancel_restore();
        } else if self.ours_playing && self.left_at.is_none() {
            self.left_at = Some(Instant::now());
        }
        // just left our station: the source plays on, lowered (only through the game)
        let grace_len = if self.was_playing && !self.pause_on_start { HANDBACK_GRACE } else { GRACE };
        // continuous_playback: the grace never ends while the hook is in (it ends only once a pause is confirmed)
        let grace = hook && !want && self.ours_playing
            && (self.continuous || self.left_at.map(|t| t.elapsed() < grace_len).unwrap_or(false));
        // The handback value as it will be once this tick has looked at the source (below).
        let hand_back = !self.pause_on_start && if want && !self.ours_playing { self.last_playing } else { self.was_playing };
        // Keep the app lowered while the station wants it, even if the capture is briefly restarting (!inj):
        // restoring the app's own output during a capture hiccup made it audible loudly on the desktop.
        self.vol.tick(want && hook, grace, self.last_playing, hand_back);
        self.loud.file_measured(crate::files::take_done()); // local files measured from their files (files.rs)
        let early = songs::EARLY.load(Ordering::Relaxed);
        if early != self.last_early {
            log(&format!("songs: {} retune frame(s) given our text (emitter state {}), {early} in all",
                early.wrapping_sub(self.last_early), songs::EARLY_STATE.load(Ordering::Relaxed)));
            self.last_early = early;
        }
        let sid = crate::inject::sound_id();
        if sid != self.last_sid {
            if sid <= 0xffff && self.last_sid <= 0xffff { log(&format!("inject: station sound id {:#x} -> {sid:#x}", self.last_sid)); }
            self.last_sid = sid;
        }
        let cdb = crate::inject::carrier_db();
        if crate::inject::feeding() && !cdb.is_nan() && cdb.to_bits() != self.last_carrier {
            self.last_carrier = cdb.to_bits();
            log(&format!("inject: carrier song headroom {cdb:+.2} dB, our audio raised by it"));
        }
        if let Some(s) = crate::inject::take_overlap() { log(&format!("inject: {s}")); }
        if crate::inject::feeding() && self.last_stats.elapsed() >= Duration::from_secs(30) {
            self.last_stats = Instant::now();
            log(&format!("inject: {}", crate::inject::stats()));
            if crate::cargain::installed() { log(&format!("cargain: {}", crate::cargain::stats())); }
        }
        if self.mgr.is_none() {
            if Instant::now() < self.next_mgr_try { return Ok(()); }
            self.next_mgr_try = Instant::now() + Duration::from_secs(5);
            self.mgr = Some(Manager::RequestAsync()?.join()?);
        }
        let Some(mgr) = self.mgr.clone() else { return Ok(()) };
        let sessions = mgr.GetSessions()?;
        let n = sessions.Size()?;
        let requested = crate::source::requested_mode();
        let mut picked: Option<Session> = None;
        if requested.eq_ignore_ascii_case("auto") {
            let order = crate::source::auto_order();
            let last = crate::source::last_used();
            let pref = last.clone().unwrap_or_else(crate::source::preferred_source);
            // 1) The preferred source for this user (last used, else autostart_source / source_order)
            // is running or was just launched by autostart: stay on it even if another player has a
            // session playing right now. A browser tab left playing at game start must not hijack
            // the station; the preference is per user (`last_source` / `autostart_source`), not a
            // fixed default, and auto still follows a playing session when the preferred source is
            // not running.
            if let Some(d) = crate::source::find(&pref) {
                if crate::source::is_running(d.id) || crate::source::autostart_pending(d.id) {
                    for playing_wanted in [true, false] {
                        for i in 0..n {
                            let s = sessions.GetAt(i)?;
                            if !crate::source::session_matches(&s, d.id) { continue; }
                            let playing = s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok()).map(|st| st == Status::Playing).unwrap_or(false);
                            if playing == playing_wanted { picked = Some(s); break; }
                        }
                        if picked.is_some() { break; }
                    }
                    crate::source::set_current(d.id);
                    if picked.is_some() { crate::source::remember_used(d.id); }
                }
            }
            // 2) Preferred source is not running: an actively playing registered session wins (the
            // source used last goes first, then the configured source_order).
            if picked.is_none() && !crate::source::autostart_pending(&pref) {
                let mut candidates: Vec<&'static crate::source::SourceDef> = Vec::new();
                if let Some(d) = last.as_deref().and_then(crate::source::find) { candidates.push(d); }
                for d in &order {
                    if !candidates.iter().any(|x| x.id == d.id) { candidates.push(d); }
                }
                'pick_playing: for def in &candidates {
                    for i in 0..n {
                        let s = sessions.GetAt(i)?;
                        if !crate::source::session_matches(&s, def.id) { continue; }
                        let playing = s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok()).map(|st| st == Status::Playing).unwrap_or(false);
                        if playing {
                            crate::source::set_current(def.id);
                            crate::source::remember_used(def.id);
                            picked = Some(s);
                            break 'pick_playing;
                        }
                    }
                }
            }
            // 3) No playing session: stay on the preferred source (its paused session, or wait for
            // it). Do not silently pick a paused session of another player.
            if picked.is_none() {
                if let Some(d) = crate::source::find(&pref) {
                    for i in 0..n {
                        let s = sessions.GetAt(i)?;
                        if crate::source::session_matches(&s, d.id) {
                            crate::source::set_current(d.id);
                            crate::source::remember_used(d.id);
                            picked = Some(s);
                            break;
                        }
                    }
                    if picked.is_none() {
                        crate::source::set_current(d.id);
                    }
                }
            }
        } else {
            crate::source::set_current(&requested);
            for playing_wanted in [true, false] {
                for i in 0..n {
                    let s = sessions.GetAt(i)?;
                    if !crate::source::session_matches(&s, &requested) { continue; }
                    let playing = s.GetPlaybackInfo().ok().and_then(|p| p.PlaybackStatus().ok()).map(|st| st == Status::Playing).unwrap_or(false);
                    if playing == playing_wanted { picked = Some(s); break; }
                }
                if picked.is_some() { break; }
            }
        }
        // A picked process ("Any running app" in the F8 Sources tab) without a Windows media session:
        // its own audio activity drives playback (tick_process); with a session it takes the normal path.
        let picked_id = crate::source::current_id();
        if picked.is_none() && crate::source::is_process_source(picked_id) && crate::source::is_running(picked_id) {
            return self.tick_process(&sessions, want, on, paused, hook, skips, grace);
        }
        // The selected source is running but has no media session right now.
        if picked.is_none() && crate::source::is_running(picked_id) {
            self.switch_source(&sessions, picked_id);
            let since = *self.session_missing_since.get_or_insert_with(Instant::now);
            let gap = since.elapsed();
            // A media session that was seen and vanished briefly (Yandex does this between tracks, or a
            // WinRT hiccup) is just waited out. A startup splash session ("собираем музыку для вас") can
            // vanish for minutes, so it must not block the first start forever: after SESSION_FLICKER the
            // app is asked to play instead.
            if self.session_seen && gap < SESSION_FLICKER {
                if self.ours_playing { self.vol.cancel_restore(); }
                let paused_tag = if paused { " game_paused" } else { "" };
                self.state(format!("ours={want} radio_on={on}{paused_tag} source={picked_id} session unavailable (waiting)"));
                return Ok(());
            }
            if !want {
                // still loading / station not in use: only the app runs, never start playback here
                self.state(format!("ours={want} radio_on={on} source={picked_id} waiting for app"));
                crate::ui_update("", "", "idle");
                crate::vise_bridge::emit_state_if_changed("", "", "idle");
                return Ok(());
            }
            if !inj {
                let _ = crate::vise_bridge::take_commands();
                self.state(format!("ours={want} radio_on={on} source={picked_id} waiting for capture"));
                return Ok(());
            }
            // The app runs without a listed session while our station wants audio: ask it to play.
            // Before the first confirmed playback this is the "first use" start (Yandex may still be on its
            // startup splash or have dropped the session); after playback worked, a long gap with a silent
            // capture is retried too. A system media key is never used: it toggles whichever player Windows
            // considers active (it started Spotify instead of Yandex). Instead focus the app's window briefly
            // and press its play hotkey (Yandex Music: K), plus an explicit Play on the last known handle.
            let due = self.play_req_at.map_or(true, |t| t.elapsed() >= PLAY_RETRY);
            let quiet = crate::bass::snapshot().level < 0.05;
            let mut asked = false;
            if !self.manual_pause && due && self.play_reqs < PLAY_TRIES && (!self.ever_played || gap >= SESSION_STUCK) {
                self.play_reqs += 1;
                self.play_req_at = Some(Instant::now());
                asked = true;
                self.vol.arm_for_play();
                if let Some(old) = self.last_session.clone() {
                    match old.TryPlayAsync().and_then(|op| op.join()) {
                        Ok(true) => log(&format!("link: {} accepted Play on its last session handle (no session listed)", crate::source::label())),
                        Ok(false) => {}
                        Err(e) => log(&format!("link: Play on {}'s last session handle failed: {e}", crate::source::label())),
                    }
                }
                if quiet && crate::source::poke_source(picked_id) {
                    log(&format!("link: no media session for {} after {} s; poked its window to start playback ({}/{})",
                        crate::source::label(), gap.as_secs(), self.play_reqs, PLAY_TRIES));
                }
            }
            if asked {
                // While it starts, keep lowering its audio as soon as its session appears and look for it briefly.
                for step in 0..12 {
                    std::thread::sleep(Duration::from_millis(50));
                    self.vol.lower_now(true);
                    if step % 2 == 1 {
                        if let Ok(mgr2) = Manager::RequestAsync().and_then(|op| op.join()) {
                            if let Ok(sessions2) = mgr2.GetSessions() {
                                let n2 = sessions2.Size().unwrap_or(0);
                                for i in 0..n2 {
                                    if let Ok(s) = sessions2.GetAt(i) {
                                        if crate::source::session_matches(&s, picked_id) { picked = Some(s); break; }
                                    }
                                }
                            }
                        }
                    }
                    if picked.is_some() { break; }
                }
            }
            if picked.is_none() {
                let _ = crate::vise_bridge::take_commands();
                self.state(format!("ours={want} radio_on={on} source={picked_id} waiting for session"));
                crate::vise_bridge::emit_state_if_changed("", "", "waiting for app");
                return Ok(());
            }
        }
        let Some(s) = picked else {
            // Make sure a source switch still pauses the previous player even when the
            // newly chosen source has no session or is not installed/running.
            let id = crate::source::current_id();
            let prev_was_playing = !self.source_id.is_empty() && self.source_id != id;
            self.switch_source(&sessions, id);
            self.session_seen = false;
            self.session_missing_since = None;
            self.last_session = None;
            self.ever_played = false;
            self.play_req_at = None;
            self.play_reqs = 0;
            if self.ours_playing {
                self.ours_playing = false;
                self.vol.source_stopped();
            }
            if !skips.is_empty() { log(&format!("pad: skip ignored ({} is not running)", crate::source::label())); }
            let _ = crate::vise_bridge::take_commands();
            self.start_check = None; // not running when the game started: nothing to pause
            crate::dance::MUSIC.store(false, Ordering::Relaxed);
            self.state(format!("ours={want} radio_on={on} source={id} running=false{}", if prev_was_playing { " (switched)" } else { "" }));
            crate::ui_update("", "", "not running");
            crate::vise_bridge::emit_state_if_changed("", "", "not running");
            return Ok(());
        };
        let src_now = crate::source::current_id();
        let source_changed = self.switch_source(&sessions, src_now);
        self.session_seen = true;
        self.session_missing_since = None;
        self.last_session = Some(s.clone());
        if crate::source::is_spotify() && self.loud.is_on() && !FILES_STARTED.swap(true, Ordering::SeqCst) {
            crate::files::start(self.loud.file_keys());
        }
        // menu commands (VISE bridge): direct session controls for the selected source
        for cmd in crate::vise_bridge::take_commands() {
            match cmd.as_str() {
                "play" => { self.manual_pause = false; crate::log(&format!("menu: play -> {}", crate::source::label())); }
                "pause" => { self.manual_pause = true; let _ = s.TryPauseAsync().and_then(|op| op.join()); crate::log(&format!("menu: pause -> {}", crate::source::label())); }
                "next" => { let _ = s.TrySkipNextAsync().and_then(|op| op.join()); crate::log(&format!("menu: next -> {}", crate::source::label())); }
                "prev" => { let _ = s.TrySkipPreviousAsync().and_then(|op| op.join()); crate::log(&format!("menu: previous -> {}", crate::source::label())); }
                _ => {}
            }
        }
        self.pause_on_start = crate::source::config_bool("pause_on_start", true);
        if !self.pause_on_start { self.start_check = None; }
        let status = s.GetPlaybackInfo()?.PlaybackStatus()?;
        // Opened / Changing / Closed are transient (e.g. Yandex between tracks): keep the previous state
        // instead of forcing play/pause in the middle of a transition.
        let mut playing = match status {
            Status::Playing => true,
            Status::Paused | Status::Stopped => false,
            _ => self.last_playing,
        };
        if playing { self.ever_played = true; }
        if want && hook && source_changed {
            self.vol.lower_now(playing);
        }
        // game start (pause_on_start): Spotify playing on the PC is paused once. The first look at its play state
        // decides (before anything else here can fail); a failed or refused pause is tried again until the deadline.
        if let Some(until) = self.start_check {
            if !playing || want {
                self.start_check = None;
            } else if Instant::now() >= until {
                self.start_check = None;
                log(&format!("link: {} was playing when the game started and could not be paused", crate::source::label()));
            } else if s.TryPauseAsync()?.join()? {
                self.start_check = None;
                playing = false;
                log(&format!("link: {} was playing when the game started: paused (pause_on_start = false in vi_ultimate_radio.toml keeps it playing)", crate::source::label()));
            }
        }
        // controller skip (pad.rs): only while our station plays (Spotify playing for anything else is not ours to skip)
        let mut sent = false;
        for (at, k) in skips {
            let what = if k == crate::pad::Skip::Next { "next song" } else { "previous song" };
            // checked right before each skip: the calls above (or an earlier skip) take time, the player can tune away
            if !crate::pad::fresh(at) { log(&format!("pad: {what} dropped (pressed too long ago)")); continue; }
            if !want { log("pad: skip ignored (the game is not playing our station)"); continue; }
            sent = true;
            let op = match k {
                crate::pad::Skip::Next => s.TrySkipNextAsync(),
                crate::pad::Skip::Previous => s.TrySkipPreviousAsync(),
            };
            // waited for 1 s at most (a Spotify that never answers must not hold up the volume, the station or an
            // unload); its errors stay here (the rest of the tick goes on)
            let res = op.and_then(|op| {
                let t0 = Instant::now();
                while op.Status()?.0 == 0 /* Started */ {
                    if t0.elapsed() > Duration::from_secs(1) { return Ok(None); }
                    std::thread::sleep(Duration::from_millis(20));
                }
                op.GetResults().map(Some)
            });
            match res {
                Ok(Some(true)) => log(&format!("link: {what} (controller)")),
                Ok(Some(false)) => log(&format!("link: {what} (controller): {} refused", crate::source::label())),
                Ok(None) => log(&format!("link: {what} (controller): no answer from {} within 1 s", crate::source::label())),
                Err(e) => log(&format!("link: {what} (controller) failed: {e}")),
            }
        }
        // a skip waited: `want` and `playing` above may be stale now (the player tuned away meanwhile); the rest is
        // decided by the next tick from fresh reads
        if sent { return Ok(()); }
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = props.Title()?.to_string();
        let artist = props.Artist()?.to_string();
        let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
        let track_no = props.TrackNumber().unwrap_or(-1);
        self.last_playing = playing;
        crate::dance::MUSIC.store(playing, Ordering::Relaxed); // Lucia and Jason only dance while there is music
        // the station takes the source: was it already playing? (pause_on_start = false hands it back so)
        if want && !self.ours_playing { self.was_playing = playing; }
        if want {
            self.vol.cancel_restore();
        }
        if want && playing {
            self.manual_pause = false;
            if !self.ours_playing && hook {
                // Took over a source that is already playing: lower it now and re-check briefly to catch a
                // fresh audio session / Windows volume ramp.
                self.vol.recheck_after_play();
            }
            self.ours_playing = true;
        }
        if want && !playing {
            if self.manual_pause {
                self.ours_playing = false;
            } else if !inj {
                // capture/hook is not ready: do not ask the app to play, or it would be audible directly
                self.ours_playing = false;
            } else {
                // Lower the app's own output and wait out the Windows volume ramp BEFORE asking it to play, so
                // the first audible frame is already the captured stream through the game (no 0.5 s loud leak).
                self.vol.arm_for_play();
                match s.TryPlayAsync().and_then(|op| op.join()) {
                    Ok(true) => {
                        self.ours_playing = true;
                        // catch an audio session the app may create/raise when playback starts
                        self.vol.recheck_after_play();
                    }
                    Ok(false) => {
                        self.ours_playing = false;
                        log(&format!("link: {} refused to play", crate::source::label()));
                    }
                    Err(e) => {
                        self.ours_playing = false;
                        log(&format!("link: starting playback in {} failed: {e}", crate::source::label()));
                    }
                }
            }
        } else if !want && playing && self.ours_playing && !grace {
            if self.was_playing && !self.pause_on_start {
                self.ours_playing = false; // keeps playing; its volume comes back after the handback delay
                self.vol.source_stopped();
                log(&format!("link: {} handed back playing (it was playing before the station took it)", crate::source::label()));
            } else {
                // Pause first; restore the app's own volume only once the pause is confirmed, so it can never
                // come back at full volume while still playing.
                match s.TryPauseAsync().and_then(|op| op.join()) {
                    Ok(true) => { self.ours_playing = false; self.vol.source_stopped(); }
                    Ok(false) => log(&format!("link: {} refused to pause; keeping it lowered and retrying", crate::source::label())),
                    Err(e) => log(&format!("link: pausing {} failed: {e}", crate::source::label())),
                }
            }
        } else if !want && !playing && self.ours_playing && !grace {
            self.ours_playing = false; // paused by the player after leaving: no longer ours (a later tune-in asks again)
            self.vol.source_stopped();
        } else if !want && !playing && !self.ours_playing && !grace && self.vol.has_saved() {
            self.vol.source_stopped();
        }
        if !title.is_empty() {
            // the track number too: a local file and the streamed song can share the rest (local is decided anew)
            let raw = (title.clone(), artist.clone(), album.clone(), track_no);
            if raw != self.raw {
                self.raw = raw;
                self.all = None;
                self.read_since = if crate::source::is_spotify() { Some(Instant::now()) } else { None };
                self.next_read = Instant::now();
                self.local = if crate::source::is_spotify() { None } else { Some(false) };
                self.local_until = Some(Instant::now() + LOCAL_LOOK);
                self.publish_song(&title, &artist);
            }
            let key = crate::loud::key(&title, &artist, &album);
            self.art.tick(&props, &key);
            if crate::source::is_spotify() {
            self.loud.tick(&key, &title, None); // reset before a UI Automation search can stall this thread
            let was_local = self.local;
            // a local file? (loud.rs) A streamed song has a track number (0 for local files, seen 2026-12-10) and links
            // in Spotify's bar; a local file shows there as text. Checked before the artists: a local file has no links.
            if self.local.is_none() {
                // in Spotify's list of local files (files.rs measured it from its file): with no track number, a local
                // file at once (Crashëd Dat Bitch played as streamed, 4 dB too loud, when the bar search missed it
                // after quick skips, 2026-12-12); with one, a local file tagged with one or a streamed song of the same
                // title, artist and album: the bar or the artist links tell, else the list
                let listed = self.loud.has_file(&key);
                if listed && track_no == 0 {
                    self.local = Some(true);
                } else if self.all.is_some() || (track_no != 0 && !listed) {
                    self.local = Some(false);
                } else if self.artists.local_bar(&title) == Some(true) {
                    self.local = Some(true);
                } else if self.local_until.map_or(true, |t| Instant::now() >= t) {
                    // not seen in the bar: listed, a local file; else Spotify's page unreadable: the track number decides
                    self.local = Some(listed || !self.artists.available());
                }
            }
            if self.local == Some(true) { self.read_since = None; } // no artist links to wait for
            self.loud.tick(&key, &title, self.local);
            if was_local.is_none() && self.local == Some(true) && self.loud.is_on() && !self.loud.has_file(&key) {
                crate::files::want(&key); // not measured from its file yet: next
            }
            if let Some(since) = self.read_since {
                let age = since.elapsed();
                match read_wait(age) {
                    None => {
                        self.read_since = None;
                        log(&format!("link: all artists not found for {title} in {} s (shown: {artist})", READ_GIVE_UP.as_secs()));
                    }
                    Some(wait) => if Instant::now() >= self.next_read {
                        self.next_read = Instant::now() + wait;
                        if let Some(a) = self.artists.read(&title, &artist, &album) {
                            if age >= READ_FAST_FOR { log(&format!("link: all artists of {title} found after {} s", age.as_secs())); }
                            self.all = Some(a);
                            self.read_since = None;
                        }
                    },
                }
            }
            self.publish_song(&title, &artist);
            } else {
                // other services: metadata comes from the Windows media session; keep loudness neutral
                self.loud.tick(&key, &title, Some(false));
            }
        }
        let paused_tag = if paused { " game_paused" } else { "" };
        self.state(format!("ours={want} radio_on={on}{paused_tag}{} source={} status={} {title}",
            if grace { " (grace)" } else { "" }, crate::source::current_id(), status_name(status)));
        let (st_title, st_artist) = self.last_song.clone();
        crate::ui_update(&st_title, &st_artist, status_name(status));
        crate::vise_bridge::emit_state_if_changed(&st_title, &st_artist, status_name(status));
        Ok(())
    }
}

impl Link {
    /// A picked process source (`proc`) without a Windows media session: the app's captured audio
    /// activity decides whether it plays, its main window title is shown as the track, and its sound
    /// is lowered and fed through the station like any other source. Such an app cannot be paused,
    /// started or skipped by the mod: leaving the station gives its desktop volume back.
    fn tick_process(&mut self, sessions: &IVectorView<Session>, want: bool, on: bool, paused: bool, hook: bool,
                    skips: Vec<(Instant, crate::pad::Skip)>, grace: bool) -> windows::core::Result<()> {
        let src_now = crate::source::current_id().to_string();
        let source_changed = self.switch_source(sessions, &src_now);
        self.session_seen = false;
        self.session_missing_since = None;
        self.last_session = None;
        let label = crate::source::label();
        for cmd in crate::vise_bridge::take_commands() {
            if matches!(cmd.as_str(), "play" | "pause" | "next" | "prev") && !self.proc_cmd_said {
                self.proc_cmd_said = true;
                log(&format!("link: {cmd} ignored: {label} is a picked process (control playback in the app itself)"));
            }
        }
        if !skips.is_empty() { log(&format!("pad: skip ignored ({label} is a picked process)")); }
        let playing = crate::beat::source_active();
        let status = if playing { "playing" } else { "paused" };
        if want && hook && source_changed { self.vol.lower_now(playing); }
        self.last_playing = playing;
        crate::dance::MUSIC.store(playing, Ordering::Relaxed);
        if want && !self.ours_playing { self.was_playing = playing; }
        if want { self.vol.cancel_restore(); }
        if want && playing {
            self.manual_pause = false;
            if !self.ours_playing && hook { self.vol.recheck_after_play(); }
            self.ours_playing = true;
        }
        if want && !playing {
            self.ours_playing = false; // an arbitrary app cannot be started by the mod
        } else if !want && playing && self.ours_playing && !grace {
            // A picked process without a media session cannot be paused: keep it lowered (inaudible) while
            // the station is not in use instead of letting it play out loud on the desktop. Its volume
            // comes back when the app stops/pauses, when the source changes, or when the game exits.
            if !self.proc_cmd_said {
                self.proc_cmd_said = true;
                log(&format!("link: {label} keeps playing silently (a picked process cannot be paused; volume comes back when it stops or the game exits)"));
            }
        } else if !want && !playing && self.ours_playing && !grace {
            self.ours_playing = false;
            self.vol.source_stopped();
        } else if !want && !playing && !self.ours_playing && !grace && self.vol.has_saved() {
            self.vol.source_stopped();
        }
        let title = crate::source::process_title().unwrap_or_default();
        if !title.is_empty() {
            let raw = (title.clone(), String::new(), String::new(), -1);
            if raw != self.raw {
                self.raw = raw;
                self.all = None;
                self.read_since = None;
                self.publish_song(&title, "");
            }
        }
        let paused_tag = if paused { " game_paused" } else { "" };
        self.state(format!("ours={want} radio_on={on}{paused_tag}{} source={} status={} {title}",
            if grace { " (grace)" } else { "" }, src_now, status));
        let (st_title, st_artist) = self.last_song.clone();
        crate::ui_update(&st_title, &st_artist, status);
        crate::vise_bridge::emit_state_if_changed(&st_title, &st_artist, status);
        Ok(())
    }
}

/// Immediately usable session metadata, with the full artist list substituted when it becomes available.
fn song_text(title: &str, artist: &str, all: Option<&[String]>) -> (String, String) {
    let (title, feats) = split_features(title);
    let mut artists = all.map(|a| a.to_vec()).unwrap_or_else(|| tag_artists(artist));
    add_features(&mut artists, feats, all.is_none());
    artists.retain(|a| !a.is_empty());
    (title, crate::artists::join(&artists))
}

// ---- featured artists out of the title (port of radio_link.py's FEAT_RE; byte-wise, never slices inside a char) ----

const BRACKET_WORDS: [&str; 6] = ["featuring", "feat.", "feat", "ft.", "ft", "with"];
const DASH_WORDS: [&str; 4] = ["feat.", "feat", "ft.", "ft"];
const PLAIN_WORDS: [&str; 2] = ["feat.", "ft."];

/// If `s` starts with one of `words` (ASCII, any case) followed by whitespace, the rest after that whitespace.
fn after_word<'a>(s: &'a str, words: &[&str]) -> Option<&'a str> {
    let b = s.as_bytes();
    for w in words {
        let n = w.len();
        if b.len() > n && b[..n].eq_ignore_ascii_case(w.as_bytes()) && b[n].is_ascii_whitespace() {
            return Some(s[n..].trim_start());
        }
    }
    None
}

fn is_word_char(c: Option<char>) -> bool { c.map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false) }

/// "A, B & C and D" -> [A, B, C, D] (split on ',' '&' and the word "and", like re.split(r"\s*(?:,|&|\band\b)\s*")).
pub fn split_artists(who: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in who.split([',', '&']) {
        let mut start = 0;
        for (i, _) in part.match_indices("and") {
            if i < start { continue; }
            if !is_word_char(part[..i].chars().next_back()) && !is_word_char(part[i + 3..].chars().next()) {
                out.push(part[start..i].trim().to_string()); start = i + 3;
            }
        }
        out.push(part[start..].trim().to_string());
    }
    out.retain(|a| !a.is_empty());
    out
}

/// The media session's one artist string (a local file's tag) as names, so the wheel joins them like Spotify's list:
/// "Yeat, Lil Uzi Vert" -> [Yeat, Lil Uzi Vert] ("Yeat & Lil Uzi Vert"), "A; B; C" -> "A, B & C". Left whole: a string
/// that already has "&" or the word "and" (already joined, or a name like "Earth, Wind & Fire"); a part starting with
/// "The " stays with the one before (Tyler, The Creator).
fn tag_artists(tag: &str) -> Vec<String> {
    let lower = tag.to_ascii_lowercase();
    if tag.contains('&') || split_artists(&lower.replace([',', ';'], " ")).len() > 1 { return vec![tag.to_string()]; }
    let mut out: Vec<String> = Vec::new();
    for part in tag.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        match out.last_mut() {
            Some(last) if part.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("the ")) => { last.push_str(", "); last.push_str(part); }
            _ => out.push(part.to_string()),
        }
    }
    if out.is_empty() { vec![tag.to_string()] } else { out }
}

/// Appends the featured artists not credited yet. `whole_tag`: `artists` is the media session's one artist string (a
/// local file, whose bar has no artist links, or a song whose bar was not read yet), which can hold several names
/// ("Sheck Wes, Yeat"): its names count as credited too. Spotify's artist list (not `whole_tag`) is not split: an
/// artist with a comma in the name stays one artist.
fn add_features(artists: &mut Vec<String>, feats: Vec<String>, whole_tag: bool) {
    let mut known = artists.clone();
    if whole_tag { for a in artists.iter() { known.extend(split_artists(a)); } }
    for f in feats {
        if !known.iter().any(|a| a.eq_ignore_ascii_case(&f)) { known.push(f.clone()); artists.push(f); }
    }
}

/// "vamp city (with OsamaSon)" -> ("vamp city", [OsamaSon]); "x (feat. A & B)" -> ("x", [A, B]);
/// "x - feat. A" and "x feat. A" -> ("x", [A]).
pub fn split_features(title: &str) -> (String, Vec<String>) {
    let mut t = title.to_string();
    let mut feats = Vec::new();
    // (feat. X) / [ft X] / (with X) anywhere
    let mut search = 0;
    while search < t.len() {
        let b = t.as_bytes();
        let Some(open) = b[search..].iter().position(|&c| c == b'(' || c == b'[').map(|p| p + search) else { break };
        let Some(close) = b[open + 1..].iter().position(|&c| c == b')' || c == b']').map(|p| p + open + 1) else { break };
        if let Some(rest) = after_word(t[open + 1..close].trim_start(), &BRACKET_WORDS) {
            if !rest.is_empty() {
                feats.extend(split_artists(rest));
                let mut start = open;
                while start > 0 && t.as_bytes()[start - 1].is_ascii_whitespace() { start -= 1; }
                t.replace_range(start..close + 1, "");
                search = start;
                continue;
            }
        }
        search = open + 1;
    }
    // trailing " - feat. X" / " feat. X" / " ft. X": at the start of each whitespace run, leftmost first
    let b = t.as_bytes().to_vec();
    for i in 0..b.len() {
        if !b[i].is_ascii_whitespace() || (i > 0 && b[i - 1].is_ascii_whitespace()) { continue; }
        let rest = t[i..].trim_start();
        let hit = rest.strip_prefix('-')
            .filter(|r| r.starts_with(|c: char| c.is_ascii_whitespace()))
            .and_then(|r| after_word(r.trim_start(), &DASH_WORDS))
            .or_else(|| after_word(rest, &PLAIN_WORDS));
        if let Some(who) = hit {
            if !who.is_empty() { feats.extend(split_artists(who)); t.truncate(i); break; }
        }
    }
    let t = t.trim().to_string();
    (if t.is_empty() { title.to_string() } else { t }, feats)
}

/// `key = true` / `key = false` (any spacing and case, `#` comments) in vi_ultimate_radio.toml; None = not set.
fn toml_bool(toml: &str, key: &str) -> Option<bool> {
    match toml_value(toml, key)?.as_str() { "true" => Some(true), "false" => Some(false), _ => None }
}

/// `volume_db = 4`: the station that many dB louder than the game's own stations (negative: quieter), held to
/// VOLUME_DB; None = not set (or 0, or not a number).
fn volume_db(toml: &str) -> Option<f32> {
    toml_num(toml, "volume_db").map(|v| v.clamp(VOLUME_DB.0, VOLUME_DB.1) as f32).filter(|v| *v != 0.0)
}
/// volume_db's range. The game's stations reach its output at about -23 LUFS (measured 2026-12-10), and loud songs
/// peak up to about 13 dB above their loudness: from about +10 dB the loudest would reach full scale there.
const VOLUME_DB: (f64, f64) = (-20.0, 10.0);

/// A number setting (`local_files_lufs = -14`); last line wins.
fn toml_num(toml: &str, key: &str) -> Option<f64> {
    toml_value(toml, key)?.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The value of `key = value` (comments and whitespace dropped, lowercase; the last line with the key wins).
fn toml_value(toml: &str, key: &str) -> Option<String> {
    toml.lines().rev().find_map(|l| {
        let l: String = l.split('#').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        l.strip_prefix(&format!("{}=", key.to_ascii_lowercase())).map(|v| v.trim_matches('"').trim_matches('\'').to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(s: &str) -> (String, Vec<String>) { split_features(s) }
    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }
    #[test]
    fn artists_asked_fast_then_slowly_then_not() {
        let s = Duration::from_secs;
        assert_eq!(read_wait(s(0)), Some(READ_EVERY));
        assert_eq!(read_wait(Duration::from_millis(5999)), Some(READ_EVERY));
        assert_eq!(read_wait(s(6)), Some(READ_SLOW_EVERY)); // past 6 s: still asked (it used to stop here)
        assert_eq!(read_wait(s(119)), Some(READ_SLOW_EVERY));
        assert_eq!(read_wait(s(120)), None);
    }
    #[test]
    fn title_is_available_before_artist_enrichment() {
        let initial = song_text("New song (feat. Guest)", "Lead", None);
        assert_eq!(initial, ("New song".into(), "Lead & Guest".into()));
        let full = v(&["Lead", "Producer", "Guest"]);
        let enriched = song_text("New song (feat. Guest)", "Lead", Some(&full));
        assert_eq!(enriched, ("New song".into(), "Lead, Producer & Guest".into()));
        assert_eq!(initial.0, enriched.0);
        assert_eq!(song_text("Next song", "Next artist", None), ("Next song".into(), "Next artist".into()));
    }

    #[test]
    fn settings() {
        assert_eq!(volume_db(""), None);
        assert_eq!(volume_db("volume_db = 4"), Some(4.0));
        assert_eq!(volume_db("volume_db=-6.5 # quieter"), Some(-6.5));
        assert_eq!(volume_db("volume_db = 30"), Some(10.0));
        assert_eq!(volume_db("volume_db = -99"), Some(-20.0));
        assert_eq!(volume_db("volume_db = 0"), None);
        assert_eq!(volume_db("volume_db = loud"), None);
        assert_eq!(toml_bool("", "pause_on_start"), None);
        assert_eq!(toml_bool("pause_on_start = false\n", "pause_on_start"), Some(false));
        assert_eq!(toml_bool("# radio\n  Pause_On_Start=TRUE  # yes\nauto_update = false", "pause_on_start"), Some(true));
        assert_eq!(toml_bool("# pause_on_start = false", "pause_on_start"), None);
        assert_eq!(toml_bool("pause_on_start = maybe", "pause_on_start"), None);
        assert_eq!(toml_bool("pause_on_start_x = false", "pause_on_start"), None);
        assert_eq!(toml_bool("pause_on_start = true\npause_on_start = false", "pause_on_start"), Some(false));
    }
    #[test]
    fn features() {
        assert_eq!(f("vamp city (with OsamaSon)"), ("vamp city".into(), v(&["OsamaSon"])));
        assert_eq!(f("x (feat. A & B)"), ("x".into(), v(&["A", "B"])));
        assert_eq!(f("FRANCHISE (feat. Young Thug & M.I.A.)"), ("FRANCHISE".into(), v(&["Young Thug", "M.I.A."])));
        assert_eq!(f("Dum, Dumb, and Dumber (with Young Thug & Future)"), ("Dum, Dumb, and Dumber".into(), v(&["Young Thug", "Future"])));
        assert_eq!(f("Song [ft. X, Y and Z]"), ("Song".into(), v(&["X", "Y", "Z"])));
        assert_eq!(f("Song - feat. X"), ("Song".into(), v(&["X"])));
        assert_eq!(f("Song - Feat X & Y"), ("Song".into(), v(&["X", "Y"])));
        assert_eq!(f("Song feat. X and Y"), ("Song".into(), v(&["X", "Y"])));
        assert_eq!(f("Song feat X"), ("Song feat X".into(), v(&[])));          // plain form needs the dot
        assert_eq!(f("Notfeat. X"), ("Notfeat. X".into(), v(&[])));
        assert_eq!(f("(with)"), ("(with)".into(), v(&[])));
        assert_eq!(f("Señorita (feat. Ñandú)"), ("Señorita".into(), v(&["Ñandú"])));
        assert_eq!(f("日本語 (feat. 名前) リミックス"), ("日本語 リミックス".into(), v(&["名前"])));
        assert_eq!(f("(feat. X)"), ("(feat. X)".into(), v(&["X"])));
        assert_eq!(f("Brandy (You're a Fine Girl)"), ("Brandy (You're a Fine Girl)".into(), v(&[])));
        assert_eq!(f("A (feat. Sand Man & Andy)"), ("A".into(), v(&["Sand Man", "Andy"])));
        assert_eq!(f("Remix (with X) - feat. Y"), ("Remix".into(), v(&["X", "Y"])));
        assert_eq!(f("Weird ( unclosed feat. X"), ("Weird ( unclosed".into(), v(&["X"])));
    }
    #[test]
    fn capture_requires_an_active_selected_station_and_unpaused_game() {
        let our_station = 1;
        assert!(station_wants_audio(our_station, our_station, true, false));
        assert!(!station_wants_audio(our_station, 2, true, false));
        assert!(!station_wants_audio(our_station, 0, true, false));
        assert!(!station_wants_audio(our_station, our_station, false, false));
        assert!(!station_wants_audio(our_station, our_station, true, true));
        assert!(!station_wants_audio(0, 0, true, false));
    }

    #[test]
    fn a_car_left_playing_keeps_its_radio_until_the_mixer_goes_quiet() {
        let t = Instant::now();
        let mut car = CarRadio::default();
        let driver = || RadioSample { selected: true, on: true, in_car: true, ..RadioSample::default() };
        assert!(car.wants_audio(driver(), 1, t, true));
        // On exit the game's radio flag can change before its emitter goes away.
        assert!(car.wants_audio(RadioSample { on: true, other: true, ..RadioSample::default() },
            2, t + Duration::from_millis(100), true));
        assert!(car.wants_audio(RadioSample::default(), 3, t + Duration::from_millis(400), true));
        assert!(!car.wants_audio(RadioSample::default(), 3, t + Duration::from_millis(1200), true));
        // It can be heard again while the old receiver is still known.
        assert!(car.wants_audio(RadioSample::default(), 4, t + Duration::from_secs(2), true));
        // After the receiver has gone quiet for a while, new mixer hits have no ownership.
        assert!(!car.wants_audio(RadioSample::default(), 5, t + Duration::from_secs(8), true));
        assert!(!car.wants_audio(RadioSample::default(), 6, t + Duration::from_secs(9), true));
    }

    #[test]
    fn switching_or_turning_off_the_car_radio_forgets_the_receiver() {
        let t = Instant::now();
        let driver = || RadioSample { selected: true, on: true, in_car: true, ..RadioSample::default() };
        let mut car = CarRadio::default();
        assert!(car.wants_audio(driver(), 1, t, true));
        assert!(!car.wants_audio(RadioSample { other: true, on: true, in_car: true, ..RadioSample::default() },
            2, t + Duration::from_millis(50), true));
        assert!(!car.wants_audio(RadioSample::default(), 3, t + Duration::from_millis(100), true));
        assert!(car.wants_audio(driver(), 4, t + Duration::from_millis(150), true));
        assert!(!car.wants_audio(RadioSample { in_car: true, ..RadioSample::default() },
            5, t + Duration::from_millis(200), true));
        assert!(!car.wants_audio(RadioSample::default(), 6, t + Duration::from_millis(250), true));
    }

    #[test]
    fn pausing_stops_capture_without_forgetting_the_audible_car() {
        let t = Instant::now();
        let mut car = CarRadio::default();
        assert!(car.wants_audio(RadioSample { selected: true, on: true, in_car: true, ..RadioSample::default() }, 1, t, true));
        assert!(car.wants_audio(RadioSample::default(), 2, t + Duration::from_millis(100), true));
        let menu = || RadioSample { paused: true, ..RadioSample::default() };
        assert!(!car.wants_audio(menu(), 2, t + Duration::from_millis(200), true));
        assert!(!car.wants_audio(menu(), 2, t + Duration::from_secs(12), true));
        assert!(car.wants_audio(RadioSample::default(), 3, t + Duration::from_millis(12_100), true));
    }

    #[test]
    fn a_receiver_on_foot_can_start_capture_without_a_previous_car() {
        let t = Instant::now();
        let mut radio = CarRadio::default();
        let on_foot = RadioSample::default;
        assert!(!radio.wants_audio(on_foot(), 1, t, true));
        assert!(radio.wants_audio(on_foot(), 2, t + Duration::from_millis(50), true));
        assert!(radio.wants_audio(on_foot(), 2, t + Duration::from_millis(100), true));
        assert!(!radio.wants_audio(on_foot(), 2, t + Duration::from_millis(650), true));
        assert!(!radio.wants_audio(on_foot(), 3, t + Duration::from_millis(700), true));
        assert!(radio.wants_audio(on_foot(), 4, t + Duration::from_millis(750), true));
        assert!(!radio.wants_audio(RadioSample { paused: true, ..on_foot() }, 5, t + Duration::from_millis(800), true));
        assert!(!radio.wants_audio(on_foot(), 5, t + Duration::from_millis(850), true));
    }

    #[test]
    fn walking_back_to_an_audible_car_restarts_audio() {
        let t = Instant::now();
        let mut car = CarRadio::default();
        let driver = RadioSample { selected: true, on: true, in_car: true, ..RadioSample::default() };
        assert!(car.wants_audio(driver, 1, t, true));
        // Far from the car for more than the car memory: the old receiver is forgotten.
        assert!(!car.wants_audio(RadioSample::default(), 1, t + Duration::from_secs(6), true));
        assert!(!car.wants_audio(RadioSample::default(), 1, t + Duration::from_secs(7), true));
        // Walking back: the game starts fresh wave-player callbacks; two successive hits count as audible.
        assert!(!car.wants_audio(RadioSample::default(), 2, t + Duration::from_millis(7_010), true));
        assert!(car.wants_audio(RadioSample::default(), 3, t + Duration::from_millis(7_060), true));
        // With world_radios disabled only the player's own car radio is followed.
        let mut car = CarRadio::default();
        assert!(!car.wants_audio(RadioSample::default(), 1, t, false));
        assert!(!car.wants_audio(RadioSample::default(), 2, t + Duration::from_millis(50), false));
    }
    #[test]
    fn local_file_tags_joined_like_spotify() {
        let s = |artist: &str| song_text("Song", artist, None).1;
        assert_eq!(s("Yeat, Lil Uzi Vert"), "Yeat & Lil Uzi Vert");
        assert_eq!(s("A; B; C"), "A, B & C");
        assert_eq!(s(" A ,, B "), "A & B");
        assert_eq!(s("Yeat"), "Yeat");
        assert_eq!(s("Tyler, The Creator"), "Tyler, The Creator");
        assert_eq!(s("Tyler, The Creator, Kali Uchis"), "Tyler, The Creator & Kali Uchis");
        assert_eq!(s("Earth, Wind & Fire"), "Earth, Wind & Fire");
        assert_eq!(s("Peter, Paul and Mary"), "Peter, Paul and Mary");
        assert_eq!(s("Yeat, Andy"), "Yeat & Andy"); // "and" inside a word
        assert_eq!(s("Señor, Ñandú"), "Señor & Ñandú");
        // with a feature in the title: credited once (was "Sheck Wes, Yeat" + nothing; now joined)
        assert_eq!(song_text("Song (feat. Yeat)", "Sheck Wes, Yeat", None).1, "Sheck Wes & Yeat");
        assert_eq!(song_text("Song (feat. Future)", "Yeat, Lil Uzi Vert", None).1, "Yeat, Lil Uzi Vert & Future");
        // Spotify's own list is never split
        assert_eq!(song_text("Song", "x", Some(&v(&["Tyler, The Creator", "Yeat"]))).1, "Tyler, The Creator & Yeat");
    }
    #[test]
    fn credited_once() {
        let add = |a: &[&str], feats: &[&str], whole: bool| { let mut a = v(a); add_features(&mut a, v(feats), whole); a };
        // a local file: the media session's tag already names them (was "Sheck Wes, Yeat, Sheck Wes & Yeat")
        assert_eq!(add(&["Sheck Wes, Yeat"], &["Sheck Wes", "Yeat"], true), v(&["Sheck Wes, Yeat"]));
        assert_eq!(add(&["Sheck Wes & yeat"], &["Yeat", "Travis Scott"], true), v(&["Sheck Wes & yeat", "Travis Scott"]));
        // Spotify's list: whole names only, each feature once
        assert_eq!(add(&["Tyler, The Creator"], &["Tyler", "Kali Uchis", "Kali Uchis"], false), v(&["Tyler, The Creator", "Tyler", "Kali Uchis"]));
        assert_eq!(add(&["Yeat", "Lyfestyle Corporation"], &["yeat"], false), v(&["Yeat", "Lyfestyle Corporation"]));
    }
}
