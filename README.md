<p align="center">
  <img src="assets/banner.png" alt="VI Ultimate Radio — by vzlslvt" width="100%">
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/jecknaguib-pixel/VI_Ultimate_Radio/releases/latest"><img src="https://img.shields.io/github/v/release/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&label=release&color=ff4fb0" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/version-1.1.5-ff4fb0?style=for-the-badge" alt="Version 1.1.5">
  <img src="https://img.shields.io/badge/6%20%2F%20VI-1.0.2.1-ffb45e?style=for-the-badge" alt="6 / VI build 1.0.2.1">
  <img src="https://img.shields.io/badge/platform-Windows%20x64-27a9ff?style=for-the-badge" alt="Windows x64">
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-custom%20%C2%B7%20ask%20first-8b5cf6?style=for-the-badge" alt="VI Ultimate Radio License"></a>
</p>

One radio station in **6/VI** — **VZLSLVT RADIO** — for Yandex Music, Spotify, Apple Music, Deezer, Tidal, VK Music, Twitch, browsers, local players and custom players, all through one station on the radio wheel. Made by **vzlslvt**.

> **Setup is done in the F8 menu** (gamepad: **LB + D-pad Up**). The mod needs tuning for your music taste: start with **Threshold**, **Strength**, **Suspension %**, **Fast buzz**, **Deform %** and **Bass boost** in **F8 → Bass** — every row has a short hint with its default. Language, volume, hints and sources are in **F8 → Settings / Sources**.

Discord: **eazelin** — questions, bug reports and suggestions.

## Features

- **One station on the radio wheel** for the selected player (desktop apps, browsers, local players); switching sources, next / previous track, autostart and a station volume for car and on foot.
- **Bass effects for VI Ultimate Radio** in the player's car (or on foot near it): body panels flex with the bass, the car and camera shake, fast buzz rattles the panels, and a low-shelf bass boost adds weight. Native stations, NPC cars and world radios are never touched.
- **Body deformation**: roof, bonnet, boot, doors, wings and bumpers flex in four response groups and return to shape when the bass stops. The bass offset is stripped around the game's collision, damage, solver and transform steps, so real collision damage stays as the game made it and is never baked into the panels or part transforms.
- **Frame generation friendly**: with DLSS-G, FSR FG or XeSS FG loaded, the shake and panel flex switch to a slower low-frequency profile tied to the base frame rate (safe for 2x-6x), and the car body bounces in the track's BPM; **F8 -> Bass -> Suspension, %** sets the visual body heave strength (25-125%, default 100%; vertex-only, moves the whole visual body — outer panels, glass and lights — together; no physics forces — a parked car is kept simulated by the game's physics activation native, not by a force, so suspension never adds to bumps or stresses door latches).
- **F8 menu** (English / Русский): Menu, Settings, Bass, Controls, Help, Sources. The menu blocks game input while open; the radio wheel shows a volume bar and a short controls window for new players.
- **Works with VISE**: one ASI + one Lua script, no game files modified.

## F8 → Bass

| Row | Default | What it does | Higher / Lower |
| --- | --- | --- | --- |
| Bass shake | On | Shake car body and camera from the station's bass | On: body and camera shake; Off: no shake |
| Threshold, % | 20% | Bass drive where the effects start | Higher: only loud bass reacts (100% = off); Lower: even quiet bass reacts (0% = gate open) |
| Strength, % | 85% | Shake strength at full bass | Higher: stronger (max 100%); Lower: weaker, 0% off |
| Suspension, % | 100% | Visual beat-synced body heave on the bass (vertex-only, moves the whole visual body shell including glass and lights; no physics forces; doors and bumps are untouched) | Higher: stronger heave (up to 125%); Lower: calmer (minimum 25%; disabled by the global Bass shake switch, Body deform off or deform_susp = false) |
| Fast buzz, % | 60% | Fast body/panel buzz, camera flutter and bumper rattle | Higher: more frequent and stronger; Lower: smoother, 0% off |
| Motion blur | On | Game motion blur while the camera shakes | On: camera motion smears; Off: no motion blur |
| Bass boost, dB | 0 dB | Low-shelf boost with a limiter | Higher: more low end, up to +12 dB; Lower: less, 0 dB off |
| Body deform | On | Body panels flex with the bass | On: roof, bonnet, doors breathe; Off: body stays rigid |
| Deform, % | 75% | How deep the panels flex | Higher: deeper, up to ~2.5 cm on the roof at 100%; Lower: subtler, 0% off |

Response groups (peak at 100% deform / 100% strength): roof 25 mm (2 Hz), doors / wings 20 mm (6 Hz), bonnet / boot 15 mm (4 Hz), bumpers 10 mm (8 Hz). With frame generation active the modal frequencies follow the base frame rate at lower ratios so linear frame interpolation can follow them. The panels follow the sustained bass level (long notes keep them deflected) and bounce on onsets; deformation reacts on the next game frame and pulses with the track's BPM. The suspension heave is a damped spring (2 Hz, 12 mm target at 100% / 100% suspension) that moves the whole visual body (panels, glass, lights) together on the beat and settles softly when the bass stops.

## Controls

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| VI Ultimate Radio menu | **F8** (`gui_hotkey`) | **LB + D-pad Up** (`gui_pad`) |
| Station volume | **Ctrl + ↑ / Ctrl + ↓** — tap: 5%; hold 0.5 s: smooth sweep | Hold the radio wheel open (**D-pad Left** or **Left arrow**) + **LT / RT** |
| Next / previous track | **Ctrl + → / Ctrl + ←** | Hold **D-pad Left** + **B / X** (XInput) or **Circle / Square** (DualSense, DualShock 4) |
| Bass boost | **Ctrl + Shift + ↑ / Ctrl + Shift + ↓** — tap: 1 dB; hold repeats | — |

The volume bar appears with the radio wheel and fades out over 0.5 s after it closes. The controls window in the radio wheel and the volume bar can be switched off in **F8 → Settings**. The full shortcut list is in **F8 → Controls**.

## Sources

- **Desktop apps:** Yandex Music (`yandex`), Spotify (`spotify`), Apple Music (`apple`), Deezer (`deezer`), Tidal (`tidal`), VK Music (`vk`), Twitch (`twitch`).
- **Browsers:** Microsoft Edge (`edge`), Google Chrome (`chrome`), Firefox (`firefox`), Opera (`opera`), Brave (`brave`), Yandex Browser (`yandexbrowser`), Vivaldi (`vivaldi`) — any web player works through its browser.
- **Local players:** Windows Media Player (`wmp`), AIMP (`aimp`), foobar2000 (`foobar`), MusicBee (`musicbee`), VLC (`vlc`), MPC-HC (`mpc-hc`), MPC-BE (`mpc-be`), PotPlayer (`potplayer`), Winamp (`winamp`).
- **Custom players:** add `custom_sources = "id|Label|exe.exe|smtc-fragment"` in `vi_ultimate_radio.toml` (separate several with `;`).
- **Any running app:** **F8 → Sources → Any running app...** lists running programs with a window or sound — pick the one that is playing, even if the player is not in the list. Its sound goes through the station; play/pause/skip buttons work only when the app has a Windows media session.

A source picked in **F8** is saved to `source` and used on the next launches; desktop apps and local players are auto-launched if needed (browsers and a picked process are never auto-launched). **Auto** prefers the source you used last (or `autostart_source` / `source_order`) when it is running, and otherwise follows a playing session.

## Installation

1. Remove old files: `yandex_radio*.asi`, `yandex_radio.toml`, `vi_radio.asi`, `vi_radio.toml` from `plugins`; `vi_radio.luau` from `scripts`.
2. Copy `vi_ultimate_radio.asi` and `vi_ultimate_radio.toml` to `plugins`.
3. Copy `vi_ultimate_radio.luau` and `vi_ultimate_radio_font.png` (Cyrillic font for the Russian menu) to `scripts`.
4. Launch the game through VISE.

**Updating from 1.1.x:** replace `plugins/vi_ultimate_radio.asi` and `scripts/vi_ultimate_radio.luau`; no new files are needed. New config keys (`bass_fg_fix`, `bass_susp_strength`, `deform_susp`) default to on / 100% / on with an old config. Settings and saved volumes are kept. From **1.0.0pr / 0.3.0**: also copy `scripts/vi_ultimate_radio_font.png`; new config keys default to on and old configs keep working.

## Requirements

- Windows 10/11 x64.
- 6/VI build **1.0.2.1**, launched through Larp / Vodka.
- **VISE 0.7.1+** with `vise-luau.asi` and `scripts/lib/ui_kit.luau` (the F8 menu runs through it).

## How it works

- The mod loads as a VISE ASI plugin; game files are not modified. The selected player's audio is captured with Windows process loopback and goes through the game's radio path; the app is muted while on air and its volume is restored on exit (a small exit guard survives crash or hard exit).
- Bass effects are computed only from VI Ultimate Radio's own audio blocks and applied only while the station is heard from the player's car (or nearby on foot, fading with distance).
- Body deformation hooks the game's own vehicle deformation container update: the bass offset is added after the solver and removed at the next update entry; the guard hooks strip the offset before each guarded game call (secondary solver, collision handler, damage sync, transform pass, snapshot and owner follow-ups) and re-apply it after, on any thread, so real collision damage and part transforms stay clean (a guard that cannot be installed is logged). The mod applies no forces at all; a parked car is kept simulated by the game's own physics activation native. On foot near the car the effects keep working and fade with distance; when the bass stops the body is restored cleanly.

## Limitations

- A browser is captured as a whole: audio from other tabs of the same browser goes on air too.
- Local files work through a player that publishes a Windows media session; Spotify-only extras are local-file loudness normalization and the UI Automation artist list.
- Body deformation affects the player's current car for the session and is not saved to the config. A panoramic glass roof is a separate render part and does not flex.
- If a player has not exposed a Windows media session and does not react to the one-time play key, start playback in that app once.

## Files next to the DLL

- `vi_ultimate_radio.toml` — settings (edit manually or via F8).
- `vi_ultimate_radio_level.txt`, `vi_ultimate_radio_portable_level.txt` — car (all stations) and on-foot station volume.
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
world_radios = true             # keep playing at any receiver the game plays the station at
controller_skip = true          # gamepad track skipping (hold radio wheel + B / X)
keyboard_skip = true            # keyboard track skipping (Ctrl+Right / Ctrl+Left)
station_volume = true           # station volume controls (Ctrl+Up/Down and LT/RT)
volume_bar = true               # volume bar under the track name while the radio wheel is open
wheel_help = true               # controls window in the radio wheel (new players)
car_volume_all_stations = true  # car level regulates every station in the player's own car
bass_shake = true               # bass shakes the player's car body and camera
bass_motion_blur = true         # keep full gameplay motion blur allowed while the camera shakes
bass_shake_threshold = 20       # 0-100: bass drive below this does not react (100 = off)
bass_shake_strength = 85        # 0-100: shake strength
bass_shake_buzz = 60            # 0-100: fast frame-rate-adaptive body/panel buzz (0 = off)
bass_susp_strength = 100        # 25-125: visual beat-synced body heave (vertex-only, no physics force; 100 = default, 25 = minimum)
deform_susp = true              # apply the visual suspension heave to all visual body vertices (panels + glass/lights)
bass_boost_db = 0.0             # low-shelf bass boost 0..12 dB with limiter
lang = "en"                     # F8 menu language: en | ru
album_art = false               # track cover instead of the station icon on the wheel
volume_db = 0.0                 # overall station level relative to game stations, dB (-20..10)
normalize_local_files = true    # Spotify local file loudness normalization
local_files_lufs = -14.0        # normalization target
# custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

Body deformation (**Body deform** and **Deform, %**) is adjusted in **F8 → Bass** for the current session; the other bass keys above, including **Suspension, %**, are saved to the config.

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

- **vzlslvt** — author of VI Ultimate Radio; the project's own code and assets are under the **VI Ultimate Radio License** ([LICENSE.md](LICENSE.md)): play and share the original freely; forks, modifications and any other use only with the author's written permission and full visible credit (including inside the mod's F8 menu); commercial use only by separate written agreement with the author.
- The project uses open-source MIT code by **c4k3ss** (`LICENSES/VI-Ultimate-Radio-Base-Engine-MIT.txt`) and ideas by **MAARRIIK** (`LICENSES/VI-Yandex-Music-Radio-MIT.txt`); see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
