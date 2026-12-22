<p align="center">
  <img src="assets/banner.png" alt="VI Ultimate Radio — by vzlslvt" width="100%">
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/jecknaguib-pixel/VI_Ultimate_Radio/releases/latest"><img src="https://img.shields.io/github/v/release/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&label=release&color=ff4fb0" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/version-1.1.2-ff4fb0?style=for-the-badge" alt="Version 1.1.2">
  <img src="https://img.shields.io/badge/6%20%2F%20VI-1.0.2.1-ffb45e?style=for-the-badge" alt="6 / VI build 1.0.2.1">
  <img src="https://img.shields.io/badge/platform-Windows%20x64-27a9ff?style=for-the-badge" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&color=8b5cf6" alt="MIT License"></a>
</p>

One radio station in **6/VI** for Yandex Music, Spotify, Apple Music, Deezer, Tidal, VK Music, Twitch, Microsoft Edge, Google Chrome, Firefox, Opera, Brave, Yandex Browser, Vivaldi, Windows Media Player, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer, Winamp and custom players — all through one station on the radio wheel. Made by **vzlslvt**.

**1.1.2 is the big bass update.** The station's bass now moves the car itself: cosmetic body panels flex and breathe with the bass in four response groups, the car and camera shake, fast buzz rattles the panels, and a low-shelf bass boost adds weight. A new bass analyzer drives it with sub / kick / low-mid / click envelopes, onset flux and tempo / beat detection, body deformation auto-calibrates to every car, and the **F8** menu has a **Controls** tab plus on-screen radio-wheel hints.

## What's new in 1.1.2

- **Body deformation from bass** — cosmetic body panels of the player's car (roof, bonnet, boot, doors, wings, bumpers) flex with the bass in four response groups (2 / 4 / 6 / 8 Hz), each driven by its own analyzer band, and return to their exact original shape when the bass stops. Real collision damage is never touched. Toggle and depth are in **F8 → Bass** (default 75%, up to ~2 cm on the roof at 100%).
- **Per-car auto-calibration** — for every car the mod checks how many panel vertices each group really covers, fills weak or missing groups with a geometry fallback, lifts the strongest vertex to the full target amplitude (capped gain), reroutes the drive of groups a car does not have, and verifies at runtime that each driven group actually moves — all done once per car plus cheap counters in the existing vertex loop, with no FPS cost. The log prints the per-car calibration (`deform weights: ... | roof n=... gain=... peak=...mm`) and per-group movement (`g_moved`, `g_cm`).
- **New bass analyzer** — fast sub / kick / low-mid / click band envelopes, a short-window STFT with HPSS onset flux, a click trigger that still fires under continuous bass, and tempo / beat detection; events at ~60 Hz, with 0–100 ranges and defaults retuned for it (Threshold 20%, Strength 85%, Fast buzz 60%).
- **Bass shake system** — vertical car body shake, a secondary camera shake, a frame-rate-adaptive **Fast buzz** layer and **Motion blur** while the camera shakes; **Bass boost** (0…+12 dB with a limiter) in **F8 → Bass** or **Ctrl+Shift+↑ / Ctrl+Shift+↓**.
- **Redesigned F8 menu** — six tabs (Menu, Settings, Bass, Controls, Help, Sources), English / Русский, short descriptions with **Default** and **Higher / Lower** (or **On / Off**) for every row; long descriptions no longer get clipped.
- **Controls tab and on-screen hints** — **F8 → Controls** lists every keyboard and gamepad shortcut; a small controls window with keyboard and gamepad columns appears in the radio wheel for new players (switch it off in **Settings → Wheel controls**), and the volume bar can be turned off in **Settings → Volume bar**; the volume bar fades out over 0.5 s after the wheel closes.
- **Fixes in 1.1.2** — the deformation weights are now built from the mesh's **bind-pose** vertices (with a plausibility check and fallback), so collision damage no longer shifts the bounding box and changes which panels flex; weights are cached per car layout, so re-activation after a short bass gap no longer rebuilds them (no 8–11 ms hitches and no weight jumps); the Lua silence release timeout is raised to 5 s and the vehicle validity check is debounced, so brief bass gaps no longer release and re-arm the deformation.
- **Fixes in 1.1.1** — fixed a rare crash in the deformation handler (an uninitialised container pointer could stop the bass/deformation event stream mid-session, freezing the volume bar and disabling shake/deformation until restart); the **F8** menu now blocks all game control actions (gameplay and frontend, with the same native VISE's own menu uses) so the game receives no input while it is open; the radio wheel works from both the gamepad (D-pad Left) and the keyboard (Left arrow); the volume bar has a watchdog and a 500 ms heartbeat and can no longer stick; the `bass: analyze` CPU metric is fixed; frame rate stays smooth with the bass effects active; switching tabs with **E** no longer changes the selected row's value; the browser/player volume is restored after exiting the game under **Larp More Better** as well; the Cyrillic font atlas is included in the archive, so Russian works in the F8 menu and hints.

## Bass body deformation

Everything in this and the following bass sections works only for **VI Ultimate Radio** audio while you are in the player's car; native stations, NPC cars and world radios are never touched.

- **What flexes** — the cosmetic body panels of the player's car: roof, bonnet, boot, all four doors, four wings and front/rear bumpers (13 panels). Glass, mechanical parts, wheels and the interior are not touched.
- **How it moves** — the mod hooks the game's own vehicle deformation container (the CPU vertex pipeline that the game's deformation solver writes into) for the player's car. After the solver runs, an offset is added to the panel vertices. The weight is a pure function of the vertex position in the car's local space: the container stores some vertices several times (the body shell and the side slabs), and every copy gets exactly the same offset, so seams stay welded. The weight fades to zero at every panel's own edges and attachment points (pillars, wheel arches, sills, grille, glass edges) — only the panel interiors flex.
- **Four response groups**, each with its own modal oscillator and its own driver from the analyzer, so the panels react differently to different parts of the bass:
  - **roof** — 2.0 Hz, damping 0.55: slow swells of the sub-bass band and the beat pulse; peak 20 mm at 100%;
  - **bonnet / boot** — 4.0 Hz, damping 0.35: mix of sub/kick swells, kick punch and the beat; peak 12 mm;
  - **doors / wings** — 6.0 Hz, damping 0.20: the kick band and its onsets; peak 16 mm;
  - **bumpers** — 8.0 Hz, damping 0.12: the click/onset transient, scaled by **Fast buzz**; peak 8 mm.
  The panels oscillate around their rest shape (up/down, in/out). Amplitude = **Deform %**^1.5 × (0.55 + 0.45 × **Strength %**): at the defaults (75% / 85%) the roof peaks at ~12 mm, doors ~9 mm, bonnet/boot ~7 mm, bumpers ~5 mm; at 100% / 100% — 20 / 16 / 12 / 8 mm.
- **Publishing to the render mesh** — the mod remembers its own per-vertex delta, subtracts it before adding the next one, and lets the game's normal dirty-mask / copy / upload path publish the changed vertices to the render mesh every 40 ms (25 times per second). That is smooth for the fastest 8 Hz group and keeps the frame rate intact; while the deformation is active the game keeps the last committed copy between uploads.
- **Clean restore** — when the bass stops, **Body deform** is turned off, you leave the car, change cars or unload the mod, the offsets are removed and the body returns to its exact original shape (including the previous car when you switch vehicles). The game's deformation container is created once per vehicle with a single tiny 1.0 raw-damage event on the bonnet (invisible, no dent); the deformation itself never changes real collision damage.
- **Where to tune it** — **F8 → Bass**:
  - **Body deform** — on/off, default **On**. Off leaves the body rigid and removes any active offset immediately.
  - **Deform, %** — how deep the panels flex, 0–100 in 5% steps, default **75%**. Higher: deeper, up to ~2 cm on the roof at 100%. Lower: subtler; 0% turns it off. **Strength, %** scales it too (see the formula above). The toggle and depth apply to the current session.

## Bass shake, camera, buzz and boost

- **Analyzer** — the final 48 kHz audio blocks are analysed on the audio thread:
  - four band-pass filters (sub 20–60 Hz, kick 60–120 Hz, low-mid 120–250 Hz, click 1–6 kHz), each with a fast envelope follower (3–15 ms attack, 45–180 ms release) mapped on dBFS scales (sub −44…−15, kick / low-mid −44…−14, click −42…−14 dBFS);
  - **click transient** — the fast click band minus its 0.25 s average, gated by low-end presence: kick and hat clicks still register when the bass is a continuous wall, while cymbals in bass-less passages do not trigger;
  - **onset flux** — a 1024-point Hann STFT every 128 samples (~375 hops/s, 21 ms window, 47 Hz bins) with a light HPSS step (subtract the 5-bin frequency median to keep percussive energy) and two-hop SuperFlux log-magnitude flux over 47–234 Hz; a trailing 64-hop (171 ms) median/mean threshold turns the excess (ratio 1.8–5.0) into the `punch` envelope (8 ms attack / 60 ms release);
  - **sustained energy** — sub/kick/low-mid RMS levels blended with a ~6 s running-mean relative term and absolute dBFS, 25 ms attack / 250 ms release;
  - **tempo / beat** — autocorrelation of the onset history (4.1 s, lags of 200–110 BPM, updated every 0.34 s) gives BPM and confidence; a beat clock fires a decaying beat pulse re-synced by strong onsets.
  The bass drive is the maximum of the band levels (click weighted 0.6); the analyzer publishes sub, kick, low-mid, click, punch, beat, BPM and confidence, and events go to the menu / shake / deformation at ~60 Hz.
- **Car body shake** — zero-mean vertical forces at the centre of mass of the player's vehicle (`ENTITY::APPLY_FORCE_TO_ENTITY`, scaled by mass) move the body on its suspension straight up and down (no pitch/roll torque). Intensity follows the bass drive above **Threshold**, scaled by **Strength** squared. A separate **Fast buzz** layer (0–100%, default 60%) adds fast body/panel vibration at a frequency tied to the actual frame rate (`~0.44 × FPS`, clamped to 9–24 Hz) so it stays below Nyquist instead of aliasing, adds a light fast flutter to the camera amplitude and scales the bumper deformation.
- **Camera shake** — one `SHAKE_SCRIPT_GLOBAL` entry (`default_third_person_recoil_shake`) is started once and its amplitude is changed smoothly through `_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE` (no re-shake every frame, no FOV-zoom jumps, separate from the game's own explosion/recoil camera shakes). It fades out before stopping and pauses while the F8 page is open.
- **Motion blur** — while the bass shakes the camera, **Motion blur** keeps the gameplay camera's motion blur allowance at full strength (`SET_GAMEPLAY_CAM_MAX_MOTION_BLUR_STRENGTH_THIS_UPDATE`), so the physical camera motion smears naturally. Turn it off to leave the game's own motion blur untouched.
- **Bass boost** — a low-shelf boost (90 Hz low-pass side signal, 0…+12 dB) on VI Ultimate Radio audio, followed by a block peak limiter that keeps the boosted block under 0 dBFS. Change it in **F8 → Bass** or tap/hold **Ctrl+Shift+↑ / Ctrl+Shift+↓** (1 dB per tap, hold repeats after 0.4 s).

**F8 → Bass** rows, defaults and what they change:

| Row | Default | What it does | Higher / Lower |
| --- | --- | --- | --- |
| Bass shake | On | Shake car body and camera from the station's bass | On: body and camera shake; Off: no shake |
| Threshold, % | 20% | Bass drive where the effects start | Higher: only loud bass reacts (100% = off); Lower: even quiet bass reacts (0% = gate open) |
| Strength, % | 85% | Shake strength at full bass (squared: 85% ≈ 72% of full amplitude) | Higher: stronger (max 100%); Lower: weaker, 0% off |
| Fast buzz, % | 60% | Fast body/panel buzz, camera flutter and bumper rattle | Higher: more frequent and stronger; Lower: smoother, 0% off |
| Motion blur | On | Game motion blur while the camera shakes | On: camera motion smears; Off: no motion blur |
| Bass boost, dB | 0 dB | Low-shelf boost with a limiter | Higher: more low end, up to +12 dB; Lower: less, 0 dB off |
| Body deform | On | Body panels flex with the bass | On: roof, bonnet, doors breathe; Off: body stays rigid |
| Deform, % | 75% | How deep the panels flex (with Strength) | Higher: deeper, up to ~2 cm on the roof at 100%; Lower: subtler, 0% off |

Reference defaults: the analyzer bands (sub 20–60 Hz, kick 60–120 Hz) sit in the usual 20–80 Hz tactile bass-shaker range and below the 80 Hz THX crossover; **Threshold 20%** is the noise gate on the composite bass drive (the dBFS anchors and the 6 s AGC live inside the analyzer, so the slider stays perceptual across quiet and loud masters: 0% lets even a quiet rumble through, 100% turns the effects off); **Strength 85%** is squared (≈ 72% of the full amplitude, ~28% headroom to the 100% limit — gain staging without clipping); **Fast buzz 60%** keeps the fast layer moderate so it does not turn into a harsh drone; **Bass boost 0 dB** is unity gain (the +10 dB LFE figure is a film-mix headroom standard, not a music setting); **Deform 75%** is ^1.5 (≈ 65% of the depth, roof ~12 mm at peak instead of 20 mm — a visible but still plausible flex).

All bass settings except the deformation toggle and depth live in `vi_ultimate_radio.toml` (`bass_shake`, `bass_motion_blur`, `bass_shake_threshold`, `bass_shake_strength`, `bass_shake_buzz`, `bass_boost_db`) and in **F8 → Bass**. Every row in F8 shows its default value and what raising or lowering it changes.

## F8 menu

The **F8** menu has six tabs (English / Русский — switch the language in **Settings**, it is saved to the config):

- **Menu** — current source, track and volume; Play / Pause / Next / Previous; launch the player; shortcuts to Bass, Controls and Settings.
- **Settings** — menu language, autostart, pause on start, menu key and gamepad combo, station volume (in car for all stations, on foot for this station), on-screen hints (**Volume bar** and **Wheel controls**), debug log.
- **Bass** — the eight bass rows in the table above: shake, threshold, strength, fast buzz, motion blur, bass boost, body deformation and its strength.
- **Controls** — every current mod shortcut, grouped by keyboard and gamepad, with a short explanation of each action on the right.
- **Help** — short topics: sources, controls, volume, bass, boost, deformation and defaults.
- **Sources** — Auto plus the list of built-in and custom players.

Every row shows a short description on the right, then **Default: …**, then what **Higher / Lower** (for sliders) or **On / Off** (for toggles) changes. The **E** / **Q** keys switch tabs; switching tabs never changes the selected row's value.

## Controls

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| VI Ultimate Radio menu | **F8** (`gui_hotkey`) | **LB + D-pad Up** (`gui_pad`) |
| Station volume | **Ctrl + ↑ / Ctrl + ↓** — tap: 5% step; hold 0.5 s: smooth sweep (0–100 in 2.5 s) | Hold the radio wheel open (**D-pad Left**, or **Left arrow** on a keyboard) + **LT / RT** — same tap / hold mechanics |
| Next / previous track | **Ctrl + → / Ctrl + ←** (while the station is playing) | Hold **D-pad Left** + **B / X** (XInput) or **Circle / Square** (DualSense, DualShock 4) |
| Bass boost | **Ctrl + Shift + ↑ / Ctrl + Shift + ↓** — tap: 1 dB; hold repeats after 0.4 s | — |

The volume bar is a thin, fully rounded pill under the radio track-name panel. It appears together with the radio wheel and fades out over 0.5 s after the wheel closes (fade-in is also 0.5 s). Volume changes made outside the wheel (Ctrl+↑ / Ctrl+↓ or the F8 sliders) also show it briefly (1.5 s). It can be switched off in **F8 → Settings → Volume bar**.

For new players a small **controls window** is shown on the right while the radio wheel is open, with both keyboard and gamepad columns: **Ctrl+Up / Ctrl+Down** or wheel + **LT / RT** (volume), **Ctrl+Right / Ctrl+Left** or wheel + **B / X** (next / previous track), and the mod menu key/combo (**F8** / **LB+DPAD_UP**). It opens with the radio wheel from either input (**D-pad Left** on a gamepad or **Left arrow** on a keyboard). Switch it off in **F8 → Settings → Wheel controls**. The full list of shortcuts is always available in **F8 → Controls**.

## Station volume and radio volume in the car

- **Station volume** starts at 100% for both car and on foot; the two levels are saved separately in `vi_ultimate_radio_level.txt` and `vi_ultimate_radio_portable_level.txt` next to the DLL, and both are in **F8 → Settings**.
- **Car volume for every station:** while you are in the player's vehicle, the 0–100% **In car** level scales the radio emitter of that vehicle only — the game's native stations and VI Ultimate Radio alike. It does not change the in-game radio volume setting and does not affect NPC cars or other radios in the world. A car you leave with the radio still playing keeps its car-level volume at any distance and when you come back; only your own vehicle's emitter is scaled. Set `car_volume_all_stations = false` to return to the old our-station-only behaviour.
- **On foot:** the **On foot** level controls VI Ultimate Radio outside a vehicle when your car radio is not playing it; native stations on foot keep their own volume.

## Sources

Built-in sources (use the ID in `source` / `source_order` or `custom_sources`, or pick the player in the F8 menu):

- **Desktop apps:** Yandex Music (`yandex`), Spotify (`spotify`), Apple Music (`apple`), Deezer (`deezer`), Tidal (`tidal`), VK Music (`vk`), Twitch (`twitch`).
- **Browsers:** Microsoft Edge (`edge`), Google Chrome (`chrome`), Firefox (`firefox`), Opera (`opera`), Brave (`brave`), Yandex Browser (`yandexbrowser`), Vivaldi (`vivaldi`). Any web player works through its browser: SoundCloud, YouTube Music, VK and others.
- **Local players:** Windows Media Player (`wmp`), AIMP (`aimp`), foobar2000 (`foobar`), MusicBee (`musicbee`), VLC (`vlc`), MPC-HC (`mpc-hc`), MPC-BE (`mpc-be`), PotPlayer (`potplayer`), Winamp (`winamp`). MP3, FLAC and other formats the player exposes to Windows media controls (SMTC).

Pick a source manually or use `source = "auto"` (priority comes from `source_order`). A source picked in the **F8** menu is saved to `source` in `vi_ultimate_radio.toml` and used on the next launches; if that desktop app or local player is not running when the game starts, it is launched automatically, just like Yandex Music. Browsers are never auto-launched. Choosing **Auto** returns to automatic selection (its preferred source is `autostart_source`). If your player is not listed, add it in `vi_ultimate_radio.toml`:

```toml
# id | label | exe names (comma separated) | SMTC app-id fragments (comma separated)
custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

Separate several custom sources with `;`. The player then appears in the **Custom players** group (changes are picked up after restarting the game).

## Installation

1. Remove old files: `yandex_radio*.asi`, `yandex_radio.toml`, `vi_radio.asi`, `vi_radio.toml` from `plugins`; `vi_radio.luau` from `scripts`.
2. Copy to `plugins`:
   - `vi_ultimate_radio.asi`
   - `vi_ultimate_radio.toml`
3. Copy to `scripts`:
   - `vi_ultimate_radio.luau`
   - `vi_ultimate_radio_font.png` (Cyrillic font atlas for the Russian menu and hints)
4. Launch the game through VISE.

**Updating from 1.1.1 / 1.1.0:** replace `plugins/vi_ultimate_radio.asi` and `scripts/vi_ultimate_radio.luau`; no new config keys. Your settings and saved volume levels are kept.

**Updating from 1.0.0pr:** replace `plugins/vi_ultimate_radio.asi` and `scripts/vi_ultimate_radio.luau`, and copy `scripts/vi_ultimate_radio_font.png` (Russian text needs it). The new `vi_ultimate_radio.toml` keys (`volume_bar`, `wheel_help`) default to on; copy the new `vi_ultimate_radio.toml` if you want the comments.

**Updating from 0.3.0:** also copy `scripts/vi_ultimate_radio_font.png`; the new `vi_ultimate_radio.toml` keys (`bass_shake`, `bass_motion_blur`, `bass_shake_threshold`, `bass_shake_strength`, `bass_shake_buzz`, `bass_boost_db`, `lang`, `volume_bar`, `wheel_help`) default to on/20/85/60/0/en/on/on even with an old config.

## Requirements

- Windows 10/11 x64.
- 6/VI build **1.0.2.1**, launched through Larp / Vodka.
- **VISE 0.7.1+** with `vise-luau.asi` and `scripts/lib/ui_kit.luau` (the F8 menu runs through it).

## How it works

- The mod loads into the game process as a VISE ASI plugin; game files are not modified.
- The selected player's audio is captured with Windows process loopback, the app itself is muted while on air, and its volume is restored when you exit the game. A small exit guard waits for the game process and puts the player's volume back even after a crash or a hard exit; it is started outside the game's job object (through the desktop shell), so it also survives launchers that run the game in a kill-on-close job such as **Larp More Better**.
- Captured audio goes through the game's radio path: the game's radio volume, distance falloff and station effects apply. The on-foot 0–100% level scales this station's captured audio outside a vehicle when your car radio is not playing it.
- **Bass effects** are computed only from VI Ultimate Radio's own 48 kHz output blocks on the audio thread and are applied only while the station is heard from the player's car (or the remembered car nearby); the game's audio engine, native stations and the in-game radio volume setting are never changed.
- **Autostart** opens the selected app when the game starts if it is not running (desktop apps and local players; browsers are never auto-launched); nothing plays during loading. Playback starts when the station is first used, and the app volume is lowered and its ramp is allowed to finish before playback so there is no loud start. If a freshly started app has no media session yet, the mod briefly focuses its main window, sends the play/pause key once, lowers its audio as soon as it appears and returns focus to the game; the key is never repeated while an existing session only flickers between tracks.
- While the game keeps playing the station at any receiver — including a car left nearby — the audio keeps running; it resumes if the car becomes audible again.
- **Switching sources** in F8 pauses the previous player first, then restores its volume, and only then starts the new source.
- Commands go directly to the selected Windows SMTC session instead of global media keys.

## Limitations

- A browser is captured as a whole: audio from other tabs of the same browser goes on air too. For SoundCloud / YouTube Music, use a browser playing only the player you need.
- Local files work through a player that publishes a Windows media session. Loudness normalization for local files and the UI Automation artist list are Spotify-only; other players provide metadata from the media session and their audio is played as is.
- If a player has not exposed a Windows media session and does not react to the one-time play key, start playback in that app once.
- Bass shake, fast buzz, motion blur and body deformation apply only to VI Ultimate Radio in the player's car; native stations, NPC cars and world radios never shake or deform. Body deformation affects the player's current car for the session; it is not saved to the config.

## Files next to the DLL

- `vi_ultimate_radio.toml` — settings (edit manually or via F8 → Settings / Bass).
- `vi_ultimate_radio_level.txt`, `vi_ultimate_radio_portable_level.txt` — radio volume in a car (all stations) and on-foot station volume.
- `vi_ultimate_radio.log` — diagnostic log.
- `vi_ultimate_radio_volume.txt` — saved app volume in case of a crash.

## Configuration `vi_ultimate_radio.toml`

```toml
source = "auto"                 # auto | yandex | spotify | edge | chrome | ... | aimp | wmp (F8 saves your pick here)
source_order = "yandex,spotify,edge,chrome,firefox,opera,brave,yandexbrowser,vivaldi,apple,deezer,tidal,vk,twitch,wmp,aimp,foobar,musicbee,vlc,mpc-hc,mpc-be,potplayer,winamp"
station_name = "VZLSLVT RADIO"
gui_hotkey = "F8"               # menu key (F3..F12)
gui_pad = "LB+DPAD_UP"          # gamepad combo (OFF disables)
autostart = true                # start the selected app at game start; browsers are never auto-launched
autostart_source = "yandex"     # preferred source when source = "auto"
pause_on_start = true           # pause whatever was playing when the world loads
continuous_playback = false     # do not pause when leaving our station
world_radios = true             # keep playing at any receiver the game plays the station at (car nearby, world radio, headphones)
controller_skip = true          # gamepad track skipping (hold radio wheel + B / X)
keyboard_skip = true            # keyboard track skipping (Ctrl+Right / Ctrl+Left)
station_volume = true           # station volume controls (Ctrl+Up/Down and LT/RT)
volume_bar = true               # thin volume bar under the track name while the radio wheel is open
wheel_help = true               # small controls window in the radio wheel (new players)
car_volume_all_stations = true  # car level regulates every station in the player's own car (not NPC/world, not the game's radio setting)
bass_shake = true               # bass shakes the player's car body and camera (VI Ultimate Radio only)
bass_motion_blur = true         # keep full gameplay motion blur allowed while the camera shakes
bass_shake_threshold = 20       # 0-100: bass drive below this does not react (100 = off)
bass_shake_strength = 85        # 0-100: shake strength (squared: 85 ~ 72% of full amplitude)
bass_shake_buzz = 60            # 0-100: fast frame-rate-adaptive body/panel buzz (0 = off)
bass_boost_db = 0.0             # low-shelf bass boost 0..12 dB with limiter (Ctrl+Shift+Up/Down)
lang = "en"                     # F8 menu language: en | ru (also switchable in F8 -> Settings)
album_art = false               # track cover instead of the station icon on the wheel
volume_db = 0.0                 # overall station level relative to game stations, dB (-20..10)
normalize_local_files = true    # Spotify local file loudness normalization
local_files_lufs = -14.0        # normalization target
# custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

Body deformation (**Body deform** and **Deform, %**) is adjusted in **F8 → Bass** for the current session; the bass shake and boost keys above are saved to the config.

## Building

Requires Rust 1.100.1 and the MinGW-w64 (`w64devkit`) linker:

```powershell
rustup target add x86_64-pc-windows-gnu
$env:PATH = "<w64devkit>\bin;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "<w64devkit>\bin\gcc.exe"
cd asi
cargo build --release --target x86_64-pc-windows-gnu
```

Rename `asi/target/x86_64-pc-windows-gnu/release/vi_ultimate_radio.dll` to `vi_ultimate_radio.asi`. Tests: `cargo test --release --lib --target x86_64-pc-windows-gnu`.

## License

- **vzlslvt** — author of VI Ultimate Radio; MIT (`LICENSES/VI-Ultimate-Radio-MIT.txt`).
- The project uses open-source MIT code by **c4k3ss** (`LICENSE`) and ideas by **MAARRIIK** (`LICENSES/VI-Yandex-Music-Radio-MIT.txt`); see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
