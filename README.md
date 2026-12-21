<p align="center">
  <img src="assets/banner.png" alt="VI Ultimate Radio — by vzlslvt" width="100%">
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/jecknaguib-pixel/VI_Ultimate_Radio/releases/latest"><img src="https://img.shields.io/github/v/release/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&label=release&color=ff4fb0" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/version-1.0.0pr-ff4fb0?style=for-the-badge" alt="Version 1.0.0pr">
  <img src="https://img.shields.io/badge/6%20%2F%20VI-1.0.2.1-ffb45e?style=for-the-badge" alt="6 / VI build 1.0.2.1">
  <img src="https://img.shields.io/badge/platform-Windows%20x64-27a9ff?style=for-the-badge" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&color=8b5cf6" alt="MIT License"></a>
</p>

One radio station in **6/VI** for Yandex Music, Spotify, Apple Music, Deezer, Tidal, VK Music, Twitch, Microsoft Edge, Google Chrome, Firefox, Opera, Brave, Yandex Browser, Vivaldi, Windows Media Player, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer, Winamp and custom players — all through one station on the radio wheel. Made by **vzlslvt**.

**1.0.0pr is the big bass update.** The station's bass now moves the car itself: the body panels of your car physically flex and breathe with the bass, the car and camera shake, fast buzz rattles the panels, and a low-shelf bass boost adds weight. The **F8** menu was rebuilt around this: every setting explains what it does, its default value and what raising or lowering it changes.

## What's new in 1.0.0pr

- **Body deformation from bass** — the main feature: the cosmetic body panels of the player's car flex with the bass of VI Ultimate Radio (roof, bonnet, boot, doors, wings, bumpers) and return to their exact original shape when the bass stops. Real collision damage is never touched. Toggle and strength are in **F8 → Bass**.
- **Bass shake system** — a genre-agnostic low-frequency analyzer (three bands + STFT spectral flux) drives a vertical car body shake, a secondary camera shake, a frame-rate-adaptive **Fast buzz** layer and **Motion blur** while the camera shakes.
- **Bass boost** — low-shelf boost 0…+12 dB with a block peak limiter, in **F8 → Bass** or **Ctrl+Shift+↑ / Ctrl+Shift+↓**.
- **Redesigned F8 menu** — five tabs (Menu, Settings, Bass, Help, Sources), English / Русский, short descriptions with **Default** and **Higher / Lower** (or **On / Off**) for every row; long descriptions no longer get clipped.
- **Fixes** — frame rate stays smooth with the bass effects active; switching tabs with **E** no longer changes the selected row's value; the browser/player volume is now restored after exiting the game under **Larp More Better** as well.

## Bass body deformation

Everything in this and the following bass sections works only for **VI Ultimate Radio** audio while you are in the player's car; native stations, NPC cars and world radios are never touched.

- **What flexes** — the cosmetic body panels of the player's car: roof, bonnet, boot, all four doors, four wings and front/rear bumpers (13 panels). Glass, mechanical parts, wheels and the interior are not touched.
- **How it moves** — the mod hooks the game's own vehicle deformation container (the CPU vertex pipeline that the game's deformation solver writes into) for the player's car. After the solver runs, a bass-envelope-driven offset is added to the vertices of those panels: the roof and bonnet press down slightly and the sides draw in a little, then spring back. The motion is a second-order modal response (9 Hz, damping 0.12) driven by the 20 Hz bass envelope, so the panels breathe smoothly with the bass instead of jittering every frame. Amplitude follows the bass level and the **Deform, %** slider (up to ~5–6 cm at 100%; the default 80% gives about 3–4 cm on the roof and bonnet).
- **Publishing to the render mesh** — the mod remembers its own per-vertex delta, subtracts it before adding the next one, and lets the game's normal dirty-mask / copy / upload path publish the changed vertices to the render mesh about 8 times per second (every 120 ms). That is smooth enough for a 9 Hz flex and keeps the frame rate intact; while the deformation is active the game keeps the last committed copy between uploads.
- **Clean restore** — when the bass stops, **Body deform** is turned off or you leave the car, the added offsets are removed and the body returns to its exact original shape. Real collision damage is never modified: the mod only adds and removes its own offset on top of the current vertices.
- **Where to tune it** — **F8 → Bass**:
  - **Body deform** — on/off, default **On**. Off leaves the body rigid and removes any active offset immediately.
  - **Deform, %** — how deep the panels flex, 0–100 in 5% steps, default **80%**. Higher: deeper, up to ~6 cm at 100%. Lower: subtler; 0% turns it off. The toggle and strength apply to the current session.

## Bass shake, camera, buzz and boost

- **Analyzer** — the final 48 kHz audio blocks are filtered into three bands (kick 28–90 Hz, bass line 60–170 Hz, sub-bass 22–55 Hz). A 2048-point Hann STFT every 256 samples (~187.5 frames/s) adds SuperFlux-style log-magnitude spectral flux over the low bins (~23–211 Hz), comparing each frame with the 3-bin frequency maximum from two hops back to reject vibrato and slow glides. Flux is normalised by a trailing median/mean threshold; a running ~6 s average normalises energy across quiet and loud masters, blended with an absolute dBFS level. The result is a smoothed sustained `energy` (25 ms attack / 250 ms release) and a fast `punch` envelope (20 ms attack / 70 ms release) for kicks and 808 hits.
- **Car body shake** — zero-mean vertical forces at the centre of mass of the player's vehicle (`ENTITY::APPLY_FORCE_TO_ENTITY`, scaled by mass) move the body on its suspension straight up and down (no pitch/roll torque). Intensity follows the bass level and kick punch, scaled by **Threshold** and **Strength**. A separate **Fast buzz** layer (0–100%, default 70%) adds fast body/panel vibration at a frequency tied to the actual frame rate (`~0.44 × FPS`, clamped to 9–24 Hz) so it stays below Nyquist instead of aliasing, and adds a light fast flutter to the camera amplitude.
- **Camera shake** — one `SHAKE_SCRIPT_GLOBAL` entry (`default_third_person_recoil_shake`) is started once and its amplitude is changed smoothly through `_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE` (no re-shake every frame, no FOV-zoom jumps, separate from the game's own explosion/recoil camera shakes). It fades out before stopping and pauses while the F8 page is open.
- **Motion blur** — while the bass shakes the camera, **Motion blur** keeps the gameplay camera's motion blur allowance at full strength (`SET_GAMEPLAY_CAM_MAX_MOTION_BLUR_STRENGTH_THIS_UPDATE`), so the physical camera motion smears naturally. Turn it off to leave the game's own motion blur untouched.
- **Bass boost** — a low-shelf boost (90 Hz low-pass side signal, 0…+12 dB) on VI Ultimate Radio audio, followed by a block peak limiter that keeps the boosted block under 0 dBFS. Change it in **F8 → Bass** or tap/hold **Ctrl+Shift+↑ / Ctrl+Shift+↓** (1 dB per tap, hold repeats after 0.4 s).

**F8 → Bass** rows, defaults and what they change:

| Row | Default | What it does | Higher / Lower |
| --- | --- | --- | --- |
| Bass shake | On | Shake car body and camera from the station's bass | On: body and camera shake; Off: no shake |
| Threshold, % | 15% | Bass level where the shake starts | Higher: only loud bass shakes; Lower: shakes at quieter bass |
| Strength, % | 85% | Shake strength at full bass | Higher: stronger (max 100%); Lower: weaker, 0% off |
| Fast buzz, % | 70% | Fast body/panel buzz over the shake | Higher: more frequent and stronger; Lower: smoother, 0% off |
| Motion blur | On | Game motion blur while the camera shakes | On: camera motion smears; Off: no motion blur |
| Bass boost, dB | 0 dB | Low-shelf boost with a limiter | Higher: more low end, up to +12 dB; Lower: less, 0 dB off |
| Body deform | On | Body panels flex with the bass | On: roof, bonnet, doors breathe; Off: body stays rigid |
| Deform, % | 80% | How deep the panels flex | Higher: deeper, up to ~6 cm at 100%; Lower: subtler, 0% off |

Reference defaults: the analyzer bands (sub-bass 22–55 Hz, kick 28–90 Hz) sit in the usual 20–80 Hz tactile bass-shaker range and below the 80 Hz THX crossover; the 15% threshold equals about −43 dBFS on the −48…−12 dBFS bass scale (a noise gate that keeps quiet rumble from triggering the shake); strength 85% leaves 15% headroom below the 100% limit (gain staging without clipping); fast buzz 70% keeps the high-frequency layer moderate so it does not turn into a harsh drone; bass boost 0 dB is unity gain (the +10 dB LFE figure is a film-mix headroom standard, not a music setting); deformation 80% leaves headroom below the 100% maximum (~3–4 cm instead of ~5–6 cm).

All bass settings except the deformation toggle and strength live in `vi_ultimate_radio.toml` (`bass_shake`, `bass_motion_blur`, `bass_shake_threshold`, `bass_shake_strength`, `bass_shake_buzz`, `bass_boost_db`) and in **F8 → Bass**. Every row in F8 shows its default value and what raising or lowering it changes.

## F8 menu

The **F8** menu has five tabs (English / Русский — switch the language in **Settings**, it is saved to the config):

- **Menu** — current source, track and volume; Play / Pause / Next / Previous; launch the player; shortcuts to Bass and Settings.
- **Settings** — menu language, autostart, pause on start, menu key and gamepad combo, station volume (in car for all stations, on foot for this station), debug log.
- **Bass** — the eight bass rows in the table above: shake, threshold, strength, fast buzz, motion blur, bass boost, body deformation and its strength.
- **Help** — short topics: sources, controls, volume, bass, boost, deformation and defaults.
- **Sources** — Auto plus the list of built-in and custom players.

Every row shows a short description on the right, then **Default: …**, then what **Higher / Lower** (for sliders) or **On / Off** (for toggles) changes. The **E** / **Q** keys switch tabs; switching tabs never changes the selected row's value.

## Controls

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| VI Ultimate Radio menu | **F8** (`gui_hotkey`) | **LB + D-pad Up** (`gui_pad`) |
| Station volume | **Ctrl + ↑ / Ctrl + ↓** — tap: 5% step; hold 0.5 s: smooth sweep (0–100 in 2.5 s) | Hold the radio wheel open (D-pad Left; in a car also Q / CapsLock, on foot ←) + **LT / RT** — same tap / hold mechanics |
| Next / previous track | **Ctrl + → / Ctrl + ←** (while the station is playing) | Hold **D-pad Left** + **B / X** (XInput) or **Circle / Square** (DualSense, DualShock 4) |
| Bass boost | **Ctrl + Shift + ↑ / Ctrl + Shift + ↓** — tap: 1 dB; hold repeats after 0.4 s | — |

The volume bar is a thin, fully rounded pill under the radio track-name panel. It appears together with the radio wheel and fades out over 0.5 s when the wheel closes (fade-in is also 0.5 s). Volume changes made outside the wheel (Ctrl+↑ / Ctrl+↓ or the F8 sliders) also show it briefly (1.5 s).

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
4. Launch the game through VISE.

**Updating from 0.3.0:** replace `plugins/vi_ultimate_radio.asi` and `scripts/vi_ultimate_radio.luau`. The new `vi_ultimate_radio.toml` keys (`bass_shake`, `bass_motion_blur`, `bass_shake_threshold`, `bass_shake_strength`, `bass_shake_buzz`, `bass_boost_db`, `lang`) default to on/15/85/70/0/en even with an old config; copy the new `vi_ultimate_radio.toml` if you want the comments. Your saved volume levels are kept.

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
car_volume_all_stations = true  # car level regulates every station in the player's own car (not NPC/world, not the game's radio setting)
bass_shake = true               # bass shakes the player's car body and camera (VI Ultimate Radio only)
bass_motion_blur = true         # keep full gameplay motion blur allowed while the camera shakes
bass_shake_threshold = 15       # 0-100: bass below this does not shake
bass_shake_strength = 85        # 0-100: shake intensity (car body + camera)
bass_shake_buzz = 70            # 0-100: fast frame-rate-adaptive body/panel buzz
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
