<p align="center">
  <img src="assets/banner.png" alt="VI Ultimate Radio — by vzlslvt" width="100%">
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Русский</b>
</p>

<p align="center">
  <a href="https://github.com/jecknaguib-pixel/VI_Ultimate_Radio/releases/latest"><img src="https://img.shields.io/github/v/release/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&label=release&color=ff4fb0" alt="Последний релиз"></a>
  <img src="https://img.shields.io/badge/6%20%2F%20VI-1.0.2.1-ffb45e?style=for-the-badge" alt="6 / VI сборка 1.0.2.1">
  <img src="https://img.shields.io/badge/platform-Windows%20x64-27a9ff?style=for-the-badge" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/jecknaguib-pixel/VI_Ultimate_Radio?style=for-the-badge&color=8b5cf6" alt="Лицензия MIT"></a>
</p>

Одна станция на радио в **6 / VI** для Яндекс Музыки, Spotify, Apple Music, Deezer, Tidal, VK Музыки, Twitch, Microsoft Edge, Google Chrome, Firefox, Opera, Brave, Яндекс Браузера, Vivaldi, Windows Media Player, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer, Winamp и своих источников через `custom_sources` — всё через одну станцию на колесе радио. Автор — **vzlslvt**.

## Требования

- Windows 10/11 x64.
- 6 / VI, сборка **1.0.2.1**, запуск через Larp / Vodka.
- **VISE 0.7.1+** с `vise-luau.asi` и `scripts/lib/ui_kit.luau` (через него работает меню F8).

## Установка

1. Удалите из `plugins` старые `yandex_radio*.asi`, `yandex_radio.toml`, `vi_radio.asi`, `vi_radio.toml`, а из `scripts` — `vi_radio.luau`.
2. Скопируйте в `plugins`:
   - `vi_ultimate_radio.asi`
   - `vi_ultimate_radio.toml`
3. Скопируйте в `scripts`:
   - `vi_ultimate_radio.luau`
4. Запустите игру через VISE.

Громкость станции по умолчанию — 100% и в машине, и пешком; уровни сохраняются раздельно в `vi_ultimate_radio_level.txt` и `vi_ultimate_radio_portable_level.txt` рядом с DLL.

## Управление

| Действие | Клавиатура | Геймпад |
| --- | --- | --- |
| Меню VI Ultimate Radio | **F8** (`gui_hotkey`) | **LB + D-pad вверх** (`gui_pad`) |
| Громкость станции | **Ctrl + ↑ / Ctrl + ↓** — нажатие: шаг 5%; удержание 0.5 с: плавное изменение (0–100 за 2.5 с) | Удерживать меню радио (D-pad влево; в машине также Q / CapsLock, пешком ←) + **LT / RT** — та же механика нажатия/удержания |
| Следующий / предыдущий трек | **Ctrl + → / Ctrl + ←** (пока играет станция) | Удерживать **D-pad влево** + **B / X** (XInput) или **Circle / Square** (DualSense, DualShock 4) |

Индикатор громкости — тонкая полностью закруглённая полоска под панелью названия трека. Он появляется вместе с меню радио и плавно исчезает за 0.5 с при его закрытии (появление тоже за 0.5 с). При изменении громкости вне меню (`Ctrl+↑ / Ctrl+↓` или ползунки F8) полоска, как и раньше, ненадолго появляется на 1.5 с.

В меню **F8** три вкладки:

- **Menu** — текущий источник, трек и громкость; выбор источника; Play / Pause / Next / Previous; запуск приложения.
- **Settings** — автозапуск, пауза при старте, клавиша и комбинация меню, громкость радио в машине (все станции) и громкость станции пешком.
- **Help** — краткие подсказки по источникам, громкости и управлению.

## Источники

Встроенные источники (ID используется в `source` / `source_order` или `custom_sources`, а также выбирается в меню F8):

- **Десктопные приложения:** Яндекс Музыка (`yandex`), Spotify (`spotify`), Apple Music (`apple`), Deezer (`deezer`), Tidal (`tidal`), VK Музыка (`vk`), Twitch (`twitch`).
- **Браузеры:** Microsoft Edge (`edge`), Google Chrome (`chrome`), Firefox (`firefox`), Opera (`opera`), Brave (`brave`), Яндекс Браузер (`yandexbrowser`), Vivaldi (`vivaldi`). Через браузер работают SoundCloud, YouTube Music, VK и любой другой веб-плеер.
- **Локальные плееры:** Windows Media Player (`wmp`), AIMP (`aimp`), foobar2000 (`foobar`), MusicBee (`musicbee`), VLC (`vlc`), MPC-HC (`mpc-hc`), MPC-BE (`mpc-be`), PotPlayer (`potplayer`), Winamp (`winamp`). MP3, FLAC и другие форматы, которые плеер отдаёт в медиасессию Windows (SMTC).

Выбор источника — вручную или `source = "auto"` (приоритет — `source_order`). Источник, выбранный в меню **F8**, сохраняется в `source` в `vi_ultimate_radio.toml` и используется в следующих запусках; если это десктопное приложение или локальный плеер и он не запущен при старте игры, мод сам запустит его, как Яндекс Музыку. Браузеры автоматически не запускаются. Выбор **Auto** возвращает автоматический режим (его предпочтительный источник — `autostart_source`). Если плеера нет в списке, добавьте его в `vi_ultimate_radio.toml`:

```toml
# id | название | exe через запятую | фрагменты app-id медиасессии через запятую
custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

Несколько своих источников разделяйте `;`. После этого плеер появится в группе **Custom players** (изменения подхватываются после перезапуска игры).

## Как работает

- Мод загружается в процесс игры как ASI-плагин VISE; файлы игры не изменяются.
- Звук выбранного плеера захватывается через Windows process loopback, само приложение приглушается на время эфира, а после выхода из игры громкость возвращается (есть guard на случай аварийного выхода).
- Захваченный звук идёт через игровой радиотракт: работают игровая громкость радио, затухание с расстоянием и эффекты станций. Уровень «пешком» 0–100% масштабирует захваченный звук этой станции вне машины, когда её не играет радиоприёмник машины.
- **Громкость радио в машине для всех станций:** пока вы в машине игрока, уровень «в машине» 0–100% масштабирует радиоприёмник (эмиттер) только этой машины — и ванильные станции игры, и VI Ultimate Radio. Внутриигровая настройка громкости радио не меняется, NPC-машины и другие радио в мире не затрагиваются. Машина, из которой вы вышли с работающим радио, сохраняет свою громкость на любом расстоянии и при возвращении; масштабируется только приёмник вашей машины.
- **Автозапуск** открывает выбранное приложение при старте игры, если его нет (десктопные приложения и локальные плееры; браузеры автоматически не запускаются); музыка не играет во время загрузки. Воспроизведение начинается при первом включении станции; громкость приложения снижается, и мод дожидается завершения плавного изменения громкости Windows до старта, поэтому громкого всплеска нет. Если у свежезапущенного приложения ещё нет медиасессии, мод ненадолго переводит фокус в его главное окно, один раз нажимает клавишу play/pause, сразу приглушает звук при появлении аудиосессии и возвращает фокус игре; пока существующая сессия лишь мигает между треками, клавиша не повторяется.
- Пока игра проигрывает станцию на любом приёмнике — в том числе в машине рядом — звук продолжает идти; если машина снова становится слышна, воспроизведение возобновляется.
- **Смена источника** в F8: предыдущий плеер сначала ставится на паузу, затем его громкость возвращается, и только после этого включается новый источник.
- Команды идут через Windows SMTC напрямую выбранной медиасессии, без глобальных медиаклавиш.

## Ограничения

- Браузер захватывается целиком: звук с других вкладок того же браузера тоже попадёт в эфир. Для SoundCloud / YouTube Music лучше выбрать браузер, где играет только нужный плеер.
- Локальные файлы работают через плеер, который публикует медиасессию Windows. Нормализация громкости локальных файлов и список артистов из UI Automation сделаны только для Spotify; для остальных плееров метаданные берутся из медиасессии, звук идёт как есть.
- Если плеер не показывает медиасессию Windows и не реагирует на однократное нажатие play/pause, один раз запустите воспроизведение в самом приложении.

## Файлы рядом с DLL

- `vi_ultimate_radio.toml` — настройки (создаётся/правится вручную или из F8 → Settings).
- `vi_ultimate_radio_level.txt`, `vi_ultimate_radio_portable_level.txt` — громкость радио в машине (все станции) и громкость станции пешком.
- `vi_ultimate_radio.log` — лог для диагностики.
- `vi_ultimate_radio_volume.txt` — сохранённая громкость приложения на случай аварийного выхода.

## Конфигурация `vi_ultimate_radio.toml`

```toml
source = "auto"                 # auto | yandex | spotify | edge | chrome | ... | aimp | wmp (выбор в F8 сохраняется сюда)
source_order = "yandex,spotify,edge,chrome,firefox,opera,brave,yandexbrowser,vivaldi,apple,deezer,tidal,vk,twitch,wmp,aimp,foobar,musicbee,vlc,mpc-hc,mpc-be,potplayer,winamp"
station_name = "VZLSLVT RADIO"
gui_hotkey = "F8"               # клавиша меню (F3..F12)
gui_pad = "LB+DPAD_UP"          # комбинация геймпада (OFF отключает)
autostart = true                # запускать выбранное приложение при старте игры; браузеры не запускаются
autostart_source = "yandex"     # предпочтительный источник при source = "auto"
pause_on_start = true           # ставить на паузу то, что играло до входа в мир
continuous_playback = false     # не ставить на паузу при уходе с нашей станции
world_radios = true            # играть на любом приёмнике, где игра проигрывает станцию (машина рядом, радио в мире, наушники)
controller_skip = true          # переключение треков с геймпада (удерживать меню радио + B / X)
keyboard_skip = true            # переключение треков с клавиатуры (Ctrl+Right / Ctrl+Left)
station_volume = true           # управление громкостью станции (Ctrl+Up/Down и LT/RT)
car_volume_all_stations = true  # громкость в машине регулирует все станции в машине игрока (не NPC/мир и не настройку игры)
album_art = false               # обложка трека вместо иконки станции на колесе
volume_db = 0.0                 # общий уровень станции относительно станций игры, дБ (-20..10)
normalize_local_files = true    # нормализация локальных файлов Spotify
local_files_lufs = -14.0        # целевая громкость нормализации
# custom_sources = "myplayer|My Player|myplayer.exe|myplayer"
```

## Сборка

Нужны Rust 1.100.1 и линкер MinGW-w64 (`w64devkit`):

```powershell
rustup target add x86_64-pc-windows-gnu
$env:PATH = "<w64devkit>\bin;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "<w64devkit>\bin\gcc.exe"
cd asi
cargo build --release --target x86_64-pc-windows-gnu
```

Результат `asi/target/x86_64-pc-windows-gnu/release/vi_ultimate_radio.dll` переименовать в `vi_ultimate_radio.asi`. Тесты: `cargo test --release --lib --target x86_64-pc-windows-gnu`.

## Лицензия

- **vzlslvt** — автор VI Ultimate Radio; MIT (`LICENSES/VI-Ultimate-Radio-MIT.txt`).
- Проект использует открытый MIT-код **c4k3ss** (`LICENSE`) и идеи **MAARRIIK** (`LICENSES/VI-Yandex-Music-Radio-MIT.txt`); подробности — в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
