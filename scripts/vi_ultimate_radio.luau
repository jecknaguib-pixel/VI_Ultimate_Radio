-- VI Ultimate Radio by vzlslvt - in-game menu (VISE + ui_kit).
-- Opens with F8 (or the gamepad combo from gui_pad in vi_ultimate_radio.toml).
-- The native vi_ultimate_radio.asi publishes viradio:state and accepts viradio:cmd.

local UI = require("ui_kit")
local Draw = require("ui_kit_draw")

local state = {
    source = "",
    label = "",
    mode = "auto",
    station = "VZLSLVT RADIO",
    title = "",
    artist = "",
    status = "idle",
    hotkey = "F8",
    pad = "LB+DPAD_UP",
    autostart = true,
    pause_on_start = true,
    vol_car = 100,
    vol_portable = 100,
    in_car = false,
    volume = 100,
    sources = {},
}

local KEY_OPTIONS = { "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F5", "F4", "F3", "OFF" }
local PAD_OPTIONS = { "LB+DPAD_UP", "LB+DPAD_DOWN", "LB+DPAD_LEFT", "LB+DPAD_RIGHT", "RB+DPAD_UP", "LS", "RS", "OFF" }
local GROUP_TITLES = {
    desktop = "Desktop apps",
    browser = "Browsers (SoundCloud, YouTube Music, VK, any web player)",
    ["local"] = "Local players (MP3 / FLAC / other files)",
    custom = "Custom players (vi_ultimate_radio.toml)",
}

local function send(payload: { [string]: any })
    if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.emit) == "function" then
        pcall(vise.events.emit, "viradio:cmd", payload)
    end
end

local function find_option(options: { string }, value: string): number
    for i, v in ipairs(options) do
        if v == value then return i end
    end
    return 1
end

local function now_line(): string
    if state.title == nil or state.title == "" then
        local label = if state.label ~= nil and state.label ~= "" then state.label else "no source"
        return label .. " (" .. (state.status or "idle") .. ")"
    end
    local artist = if state.artist ~= nil and state.artist ~= "" then " - " .. state.artist else ""
    return state.title .. artist
end

local function help_topic(label: string, body: string): any
    return UI.action(label, nil, { desc = body })
end

local page: any = nil
local sources_list: any = nil
local settings_list: any = nil
local help_list: any = nil

local function build_sources_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info("Author", "by vzlslvt  -  0.3.0"))
    table.insert(rows, UI.info(state.station or "VI Ultimate Radio", state.status or "idle"))
    table.insert(rows, UI.info("Source", (state.label or "not selected") .. (state.mode == "auto" and "  [auto]" or "")))
    table.insert(rows, UI.info("Volume", tostring(state.volume or 100) .. "%" .. (state.in_car and "  [car]" or "  [on foot]")))
    table.insert(rows, UI.action("Now playing", nil, { desc = now_line() }))

    table.insert(rows, UI.header("Transport"))
    table.insert(rows, UI.action("Play", function() send({ cmd = "play" }) end))
    table.insert(rows, UI.action("Pause", function() send({ cmd = "pause" }) end))
    table.insert(rows, UI.action("Next track", function() send({ cmd = "next" }) end))
    table.insert(rows, UI.action("Previous track", function() send({ cmd = "prev" }) end))
    table.insert(rows, UI.action("Launch / open app", function() send({ cmd = "launch", source = state.source }) end))

    table.insert(rows, UI.header("Source"))
    table.insert(rows, UI.action("Auto - follow active player", function()
        send({ cmd = "select", source = "auto" })
    end, { desc = "Automatically pick the active player in Windows. Playing sessions win over paused ones." }))

    local groups = { "desktop", "browser", "local", "custom" }
    local by_group: { [string]: { any } } = { desktop = {}, browser = {}, ["local"] = {}, custom = {} }
    for _, s in ipairs(state.sources or {}) do
        local g = if by_group[s.group] ~= nil then s.group else "desktop"
        table.insert(by_group[g], s)
    end
    for _, g in ipairs(groups) do
        if #by_group[g] > 0 then
            table.insert(rows, UI.header(GROUP_TITLES[g] or g))
            for _, s in ipairs(by_group[g]) do
                local mark = if s.current then "  *" else ""
                local status = if s.running then "" else "  (not running)"
                table.insert(rows, UI.action(s.label .. mark .. status, function()
                    send({ cmd = "select", source = s.id })
                end, { desc = "Use " .. s.label .. " for the VI Ultimate Radio station." }))
            end
        end
    end
    return rows
end

local function build_settings_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info("Author", "by vzlslvt  -  0.3.0"))
    table.insert(rows, UI.toggle("Autostart player", state.autostart, function(v)
        send({ cmd = "set", key = "autostart", value = if v then "true" else "false" })
    end, { desc = "Start the selected app when the game starts, if it is not running. Desktop apps and local players are launched; browsers are never auto-launched. Playback begins only on first use." }))
    table.insert(rows, UI.toggle("Pause on game start", state.pause_on_start, function(v)
        send({ cmd = "set", key = "pause_on_start", value = if v then "true" else "false" })
    end, { desc = "Pause a player that was already playing when the world loads." }))
    table.insert(rows, UI.choice("Menu key", KEY_OPTIONS, find_option(KEY_OPTIONS, state.hotkey), function(text)
        send({ cmd = "set", key = "gui_hotkey", value = text })
    end))
    table.insert(rows, UI.choice("Menu pad combo", PAD_OPTIONS, find_option(PAD_OPTIONS, state.pad), function(text)
        send({ cmd = "set", key = "gui_pad", value = text })
    end))
    table.insert(rows, UI.header("Station volume"))
    table.insert(rows, UI.slider("Radio volume in a car", { min = 0, max = 100, step = 5, value = state.vol_car or 100, format = "%d%%",
        desc = "Volume of every radio station heard in the player's own car, native stations included, and of the car radio left playing after you get out. Does not change the game's radio volume setting or NPC/world radios. Tap Ctrl+Up / Ctrl+Down for 5%; hold for 0.5 s for a smooth sweep (0-100 in 2.5 s). On a gamepad hold the radio wheel and use LT / RT the same way." }, function(v)
        send({ cmd = "volume", car = true, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider("On-foot volume (this station)", { min = 0, max = 100, step = 5, value = state.vol_portable or 100, format = "%d%%",
        desc = "VI Ultimate Radio station volume outside a vehicle when the car radio is not playing it. Tap Ctrl+Up / Ctrl+Down for 5%; hold for 0.5 s for a smooth sweep (0-100 in 2.5 s). On a gamepad hold the radio wheel and use LT / RT the same way." }, function(v)
        send({ cmd = "volume", car = false, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.info("Config file", "plugins/vi_ultimate_radio.toml"))
    return rows
end

local function build_help_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.header("About"))
    table.insert(rows, help_topic("VI Ultimate Radio - by vzlslvt",
        "One station on the radio wheel for every player on the PC.\n\nVersion 0.3.0."))
    table.insert(rows, UI.header("How to choose"))
    table.insert(rows, help_topic("Browsers",
        "For SoundCloud, YouTube Music, VK or any web player, choose the browser where it plays. The whole browser's audio is captured."))
    table.insert(rows, help_topic("Local players",
        "Play MP3 / FLAC files in a desktop player that shows Windows media controls: Windows Media Player, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer or Winamp. Pick that player here."))
    table.insert(rows, help_topic("Auto",
        "Use Auto when you switch players often: VI Ultimate Radio follows the playing media session."))
    table.insert(rows, help_topic("Spotify local files",
        "Spotify local files get the same loudness normalization as streamed songs."))
    table.insert(rows, help_topic("Custom player",
        "If your player is not listed, add custom_sources in vi_ultimate_radio.toml: id|Label|exe.exe|smtc-id. It then appears in the Custom players group."))
    table.insert(rows, UI.header("Controls"))
    table.insert(rows, help_topic("Menu",
        "Press " .. state.hotkey .. " on the keyboard, or " .. state.pad .. " on the gamepad, to open this menu.\n\nOn the radio wheel the station is called " .. (state.station or "VI Ultimate Radio") .. "."))
    table.insert(rows, help_topic("Track skip",
        "Next / previous track: Ctrl+Right / Ctrl+Left on the keyboard, or hold the radio wheel (d-pad left) and press B / X on a gamepad (Circle / Square on DualSense or DualShock 4). Works while the station is playing."))
    table.insert(rows, help_topic("Switching sources",
        "When you pick another source, the previous player is paused first, then the new one starts and is captured immediately. The selected source is saved for future launches; a desktop app or local player is launched automatically at game start, browsers are never auto-launched."))
    table.insert(rows, UI.header("Volume"))
    table.insert(rows, help_topic("Station volume",
        "Car level (0-100%): volume of every radio station heard in your own car, including the game's native stations, and of your car radio left playing after you get out. It does not change the game's radio volume setting and does not affect NPC cars or other radios in the world.\n\nOn-foot level (0-100%): VI Ultimate Radio station volume outside a vehicle when your car radio is not playing it.\n\nKeyboard: Ctrl+Up / Ctrl+Down - tap for a 5% step; hold for 0.5 s to start a smooth sweep (0-100 in 2.5 s).\nGamepad: hold the radio wheel (d-pad left; Q or CapsLock in a car, Left on foot) and use LT / RT the same way.\n\nBoth levels are also in Settings. The thin bar under the radio track-name panel appears with the radio wheel and fades in/out over 0.5 s; volume changes outside the wheel also show it briefly."))
    return rows
end

local function rebuild()
    if sources_list ~= nil then sources_list:set_rows(build_sources_rows()) end
    if settings_list ~= nil then settings_list:set_rows(build_settings_rows()) end
    if help_list ~= nil then help_list:set_rows(build_help_rows()) end
end

local function apply_state(payload: any)
    if type(payload) ~= "table" then return end
    if type(payload.source) == "string" then state.source = payload.source end
    if type(payload.label) == "string" then state.label = payload.label end
    if type(payload.mode) == "string" then state.mode = payload.mode end
    if type(payload.station) == "string" then state.station = payload.station end
    if type(payload.title) == "string" then state.title = payload.title end
    if type(payload.artist) == "string" then state.artist = payload.artist end
    if type(payload.status) == "string" then state.status = payload.status end
    if type(payload.hotkey) == "string" and payload.hotkey ~= "" then state.hotkey = payload.hotkey end
    if type(payload.pad) == "string" and payload.pad ~= "" then state.pad = payload.pad end
    if type(payload.autostart) == "boolean" then state.autostart = payload.autostart end
    if type(payload.pause_on_start) == "boolean" then state.pause_on_start = payload.pause_on_start end
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
    local vn = tonumber(payload.volume)
    if vn ~= nil then state.volume = math.floor(vn) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
    if type(payload.sources) == "table" then state.sources = payload.sources end
    if sources_list ~= nil and not UI.is_open(page) then rebuild() end
end

page = UI.page({ title = "VI Ultimate Radio", tabs = {} })
sources_list = page:add_tab({ name = "Menu", rows = {} })
settings_list = page:add_tab({ name = "Settings", rows = {} })
help_list = page:add_tab({ name = "Help", rows = {} })
rebuild()

-- The volume bar is shown while the radio wheel is open and fades in/out over 0.5 s. Volume changes outside the
-- wheel (Ctrl+Up/Down, F8 sliders) also show it briefly (1.5 s) as before; changes made while the wheel is open
-- rely on the wheel state so the bar hides as soon as the wheel closes.
local BAR_FADE = 0.5
local volume_bar = { value = 100, alpha = 0, show_until = -1, time = 0, wheel_open = false, suppress_until = -1 }

local function apply_volume_event(payload: any)
    if type(payload) ~= "table" then return end
    local v = tonumber(payload.volume)
    if v == nil then return end
    v = math.clamp(v, 0, 100)
    volume_bar.value = v
    if not volume_bar.wheel_open and volume_bar.time >= volume_bar.suppress_until then
        volume_bar.show_until = volume_bar.time + 1.5
    end
    state.volume = math.floor(v)
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
end

local function apply_wheel_event(payload: any)
    if type(payload) ~= "table" then return end
    local open = payload.open == true
    volume_bar.wheel_open = open
    volume_bar.show_until = -1
    if not open then volume_bar.suppress_until = volume_bar.time + 0.35 end
    local v = tonumber(payload.volume)
    if v ~= nil then
        volume_bar.value = math.clamp(v, 0, 100)
        state.volume = math.floor(volume_bar.value)
    end
    local vc = tonumber(payload.vol_car)
    if vc ~= nil then state.vol_car = math.floor(vc) end
    local vp = tonumber(payload.vol_portable)
    if vp ~= nil then state.vol_portable = math.floor(vp) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
end

if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.on) == "function" then
    vise.events.on("viradio:state", apply_state)
    vise.events.on("viradio:volume", apply_volume_event)
    vise.events.on("viradio:wheel", apply_wheel_event)
end
send({ cmd = "emit" })

-- Thin fully rounded volume bar under the radio track-name panel (no background plate).
UI.hud(function(dt: number)
    volume_bar.time += dt
    local target = if volume_bar.wheel_open or volume_bar.time <= volume_bar.show_until then 1 else 0
    local step = dt / BAR_FADE
    if volume_bar.alpha < target then
        volume_bar.alpha = math.min(target, volume_bar.alpha + step)
    elseif volume_bar.alpha > target then
        volume_bar.alpha = math.max(target, volume_bar.alpha - step)
    end
    if volume_bar.alpha <= 0.001 then return end
    local w, h = 300, 6
    local x, y = UI.anchor("top", w, h, 320)
    Draw.set_alpha(volume_bar.alpha)
    Draw.round_rect(x, y, w, h, h / 2, { 255, 255, 255, 0.22 })
    local fw = w * math.clamp(volume_bar.value / 100, 0, 1)
    if fw > 0 then
        Draw.round_rect(x, y, fw, h, math.min(h / 2, fw / 2), { 245, 245, 245, 0.95 })
    end
    Draw.set_alpha(1)
end)

local function pad_down(combo: string): boolean
    if combo == nil or combo == "" or combo == "OFF" then return false end
    if type(vise) ~= "table" or type(vise.input) ~= "table" or type(vise.input.pad_is_down) ~= "function" then
        return false
    end
    for part in string.gmatch(combo, "[^+]+") do
        local name = part:match("^%s*(.-)%s*$")
        if name ~= "" then
            local ok, down = pcall(vise.input.pad_is_down, name)
            if not ok or down ~= true then return false end
        end
    end
    return true
end

local function key_down(name: string): boolean
    if name == nil or name == "" or name == "OFF" then return false end
    if type(vise) ~= "table" or type(vise.input) ~= "table" or type(vise.input.is_down) ~= "function" then
        return false
    end
    local ok, down = pcall(vise.input.is_down, name)
    return ok and down == true
end

local prev_key, prev_pad = false, false
local function toggle_menu()
    if page == nil then return end
    if UI.is_open(page) then
        UI.toggle_open(page)
    else
        rebuild()
        UI.toggle_open(page)
    end
end

vise.on_tick(function(dt: number)
    local k = key_down(state.hotkey)
    local p = pad_down(state.pad)
    if (k and not prev_key) or (p and not prev_pad) then
        toggle_menu()
    end
    prev_key, prev_pad = k, p
    UI.tick(dt)
end)
