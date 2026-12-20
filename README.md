<p align="center">
  <img src="assets/banner.png" alt="VI Ultimate Radio — by vzlslvt" width="100%">
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/jecknaguib-pixel/VI_Ultimate_Radio/releases/latest"><img src="https://img.shields.io/github/v/release/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&label=release&color=ff4fb0" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/6%20%2F%20VI-1.0.2.1-ffb45e?style=for-the-badge" alt="6 / VI build 1.0.2.1">
  <img src="https://img.shields.io/badge/platform-Windows%20x64-27a9ff?style=for-the-badge" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&color=8b5cf6" alt="MIT License"></a>
</p>

One radio station in **6 / VI** for Yandex Music, Spotify, Apple Music, Deezer, Tidal, VK Music, Twitch, Microsoft Edge, Google Chrome, Firefox, Opera, Brave, Yandex Browser, Vivaldi, Windows Media Player, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer, Winamp and custom players — all through one station on the radio wheel. Made by **vzlslvt**.

## Requirements

- Windows 10/11 x64.
- 6 / VI build **1.0.2.1**, launched through Larp / Vodka.
- **VISE 0.7.1+** with `vise-luau.asi` and `scripts/lib/ui_kit.luau` (the F8 menu runs through it).

## Installation

1. Remove old files: `yandex_radio*.asi`, `yandex_radio.toml`, `vi_radio.asi`, `vi_radio.toml` from `plugins`; `vi_radio.luau` from `scripts`.
2. Copy to `plugins`:
   - `vi_ultimate_radio.asi`
   - `vi_ultimate_radio.toml`
3. Copy to `scripts`:
   - `vi_ultimate_radio.luau`
4. Launch the game through VISE.

Station volume starts at 100% for both car and on foot; the two levels are saved separately in `vi_ultimate_radio_level.txt` and `vi_ultimate_radio_portable_level.txt` next to the DLL.

## Controls

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| VI Ultimate Radio menu | **F8** (`gui_hotkey`) | **LB + D-pad Up** (`gui_pad`) |
| Station volume | **Ctrl + ↑ / Ctrl + ↓** — tap: 5% step; hold 0.5 s: smooth sweep (0–100 in 2.5 s) | Hold the radio wheel open (D-pad Left; in a car also Q / CapsLock, on foot ←) + **LT / RT** — same tap / hold mechanics |
| Next / previous track | **Ctrl + → / Ctrl + ←** (while the station is playing) | Hold **D-pad Left** + **B / X** (XInput) or **Circle / Square** (DualSense, DualShock 4) |

The volume bar is a thin, fully rounded pill under the radio track-name panel. It appears together with the radio wheel and fades out over 0.5 s when the wheel closes (fade-in is also 0.5 s). Volume changes made outside the wheel (Ctrl+↑ / Ctrl+↓ or the F8 sliders) also show it briefly (1.5 s).

The **F8** menu has three tabs:

- **Menu** — current source, track and volume; source selection; Play / Pause / Next / Previous; launch the app.
- **Settings** — autostart, pause on start, menu key and combo, radio volume in a car (all stations) and on-foot station volume.
- **Help** — short notes on sources, volume and controls.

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

## How it works

- The mod loads into the game process as a VISE ASI plugin; game files are not modified.
- The selected player's audio is captured with Windows process loopback, the app itself is muted while on air, and its volume is restored when you exit the game (a guard handles crashes).
- Captured audio goes through the game's radio path: the game's radio volume, distance falloff and station effects apply. The on-foot 0–100% level scales this station's captured audio outside a vehicle when your car radio is not playing it.
- **Car radio volume for every station:** while you are in the player's vehicle, the 0–100% car level scales the radio emitter of that vehicle only — the game's native stations and VI Ultimate Radio alike. It does not change the in-game radio volume setting and does not affect NPC cars or other radios in the world. A car you leave with the radio still playing keeps its car-level volume at any distance and when you come back; only your own vehicle's emitter is scaled.
- **Autostart** opens the selected app when the game starts if it is not running (desktop apps and local players; browsers are never auto-launched); nothing plays during loading. Playback starts when the station is first used, and the app volume is lowered and its ramp is allowed to finish before playback so there is no loud start. If a freshly started app has no media session yet, the mod briefly focuses its main window, sends the play/pause key once, lowers its audio as soon as it appears and returns focus to the game; the key is never repeated while an existing session only flickers between tracks.
- While the game keeps playing the station at any receiver — including a car left nearby — the audio keeps running; it resumes if the car becomes audible again.
- **Switching sources** in F8 pauses the previous player first, then restores its volume, and only then starts the new source.
- Commands go directly to the selected Windows SMTC session instead of global media keys.

## Limitations

- A browser is captured as a whole: audio from other tabs of the same browser goes on air too. For SoundCloud / YouTube Music, use a browser playing only the player you need.
- Local files work through a player that publishes a Windows media session. Loudness normalization for local files and the UI Automation artist list are Spotify-only; other players provide metadata from the media session and their audio is played as is.
- If a player has not exposed a Windows media session and does not react to the one-time play key, start playback in that app once.

## Files next to the DLL

- `vi_ultimate_radio.toml` — settings (edit manually or via F8 → Settings).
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
album_art = false               # track cover instead of the station icon on the wheel
volume_db = 0.0                 # overall station level relative to game stations, dB (-20..10)
normalize_local_files = true    # Spotify local file loudness normalization
local_files_lufs = -14.0        # normalization target
# custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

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
