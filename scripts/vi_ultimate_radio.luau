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
    bass_shake = true,
    bass_motion_blur = true,
    bass_shake_threshold = 30,
    bass_shake_strength = 50,
    bass_shake_buzz = 60,
    bass_boost_db = 0,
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
local BASS_TAB = 3 -- tabs: 1 Menu, 2 Settings, 3 Bass, 4 Help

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
local bass_list: any = nil
local help_list: any = nil

local function build_sources_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info("Author", "by vzlslvt  -  0.4.0"))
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
    end, { desc = "Automatically pick the active player." }))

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
                end, { desc = "Use " .. s.label .. " for this station." }))
            end
        end
    end
    return rows
end

local function build_settings_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info("Author", "by vzlslvt  -  0.4.0"))
    table.insert(rows, UI.toggle("Autostart player", state.autostart, function(v)
        send({ cmd = "set", key = "autostart", value = if v then "true" else "false" })
    end, { desc = "Start the selected app at game start." }))
    table.insert(rows, UI.toggle("Pause on game start", state.pause_on_start, function(v)
        send({ cmd = "set", key = "pause_on_start", value = if v then "true" else "false" })
    end, { desc = "Pause a player that was already playing." }))
    table.insert(rows, UI.choice("Menu key", KEY_OPTIONS, find_option(KEY_OPTIONS, state.hotkey), function(text)
        send({ cmd = "set", key = "gui_hotkey", value = text })
    end))
    table.insert(rows, UI.choice("Menu pad combo", PAD_OPTIONS, find_option(PAD_OPTIONS, state.pad), function(text)
        send({ cmd = "set", key = "gui_pad", value = text })
    end))
    table.insert(rows, UI.header("Station volume"))
    table.insert(rows, UI.slider("Radio volume in a car, %", { min = 0, max = 100, step = 5, value = state.vol_car or 100, format = "%d",
        desc = "Volume of every radio station in your own car." }, function(v)
        send({ cmd = "volume", car = true, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider("On-foot volume (this station), %", { min = 0, max = 100, step = 5, value = state.vol_portable or 100, format = "%d",
        desc = "VI Ultimate Radio volume outside a car." }, function(v)
        send({ cmd = "volume", car = false, value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.header("Bass"))
    table.insert(rows, UI.action("Bass shake & boost", function()
        if page ~= nil then page:set_tab(BASS_TAB) end
    end, { desc = "Open the Bass tab: shake, blur, boost." }))
    table.insert(rows, UI.info("Config file", "plugins/vi_ultimate_radio.toml"))
    return rows
end

local function build_bass_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.info("Author", "by vzlslvt  -  0.4.0"))
    table.insert(rows, UI.header("Bass shake"))
    table.insert(rows, UI.toggle("Shake car from bass", state.bass_shake, function(v)
        send({ cmd = "set", key = "bass_shake", value = if v then "true" else "false" })
    end, { desc = "Shake the car body and camera from bass." }))
    table.insert(rows, UI.slider("Bass threshold, %", { min = 0, max = 100, step = 5, value = state.bass_shake_threshold or 30, format = "%d",
        desc = "Bass level needed before shaking starts." }, function(v)
        send({ cmd = "set", key = "bass_shake_threshold", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider("Shake strength, %", { min = 0, max = 100, step = 5, value = state.bass_shake_strength or 50, format = "%d",
        desc = "How strongly full bass shakes car and camera." }, function(v)
        send({ cmd = "set", key = "bass_shake_strength", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.slider("Fast buzz, %", { min = 0, max = 100, step = 5, value = state.bass_shake_buzz or 60, format = "%d",
        desc = "Fast body/panel buzz from bass (0 = off)." }, function(v)
        send({ cmd = "set", key = "bass_shake_buzz", value = tostring(math.floor(v)) })
    end))
    table.insert(rows, UI.toggle("Motion blur", state.bass_motion_blur, function(v)
        send({ cmd = "set", key = "bass_motion_blur", value = if v then "true" else "false" })
    end, { desc = "Keep motion blur allowed while the camera shakes." }))
    table.insert(rows, UI.header("Bass boost"))
    table.insert(rows, UI.slider("Bass boost, dB", { min = 0, max = 12, step = 1, value = state.bass_boost_db or 0, format = "+%d",
        desc = "Low-shelf bass boost (0 to +12 dB) with limiter." }, function(v)
        send({ cmd = "set", key = "bass_boost_db", value = string.format("%.1f", v) })
    end))
    table.insert(rows, UI.info("Boost hotkeys", "Ctrl+Shift+Up / Down"))
    table.insert(rows, UI.info("Config file", "plugins/vi_ultimate_radio.toml"))
    return rows
end

local function build_help_rows(): { any }
    local rows: { any } = {}
    table.insert(rows, UI.header("About"))
    table.insert(rows, help_topic("VI Ultimate Radio - by vzlslvt",
        "One station on the radio wheel for every player on the PC. Version 0.4.0."))
    table.insert(rows, UI.header("How to choose"))
    table.insert(rows, help_topic("Browsers",
        "For SoundCloud, YouTube Music, VK or any web player, choose the browser where it plays. The whole browser's audio is captured."))
    table.insert(rows, help_topic("Local players",
        "Play MP3 / FLAC files in a desktop player with Windows media controls: WMP, AIMP, foobar2000, MusicBee, VLC, MPC-HC, MPC-BE, PotPlayer or Winamp. Pick it in Menu."))
    table.insert(rows, help_topic("Auto",
        "Use Auto when you switch players often: VI Ultimate Radio follows the playing media session."))
    table.insert(rows, help_topic("Spotify local files",
        "Spotify local files get the same loudness normalization as streamed songs."))
    table.insert(rows, help_topic("Custom player",
        "If your player is not listed, add custom_sources in vi_ultimate_radio.toml: id|Label|exe.exe|smtc-id. It appears under Custom players."))
    table.insert(rows, UI.header("Controls"))
    table.insert(rows, help_topic("Menu",
        "Press " .. state.hotkey .. " on the keyboard, or " .. state.pad .. " on the gamepad, to open this menu. On the radio wheel the station is called " .. (state.station or "VI Ultimate Radio") .. "."))
    table.insert(rows, help_topic("Track skip",
        "Ctrl+Right / Ctrl+Left on the keyboard, or hold the radio wheel (d-pad left) and press B / X on a gamepad (Circle / Square on DualSense)."))
    table.insert(rows, help_topic("Switching sources",
        "Picking another source pauses the previous player first, then starts and captures the new one. The choice is saved; desktop and local players autostart at game start, browsers never do."))
    table.insert(rows, UI.header("Volume"))
    table.insert(rows, help_topic("Station volume",
        "Car level: every radio station in your own car, including the car radio left playing after you get out. On foot: VI Ultimate Radio outside your car. Not NPC/world radios."))
    table.insert(rows, help_topic("Volume keys",
        "Keyboard: Ctrl+Up / Ctrl+Down - tap 5%, hold 0.5 s for a smooth sweep. Gamepad: hold the radio wheel (d-pad left; Q or CapsLock in a car, Left on foot) and use LT / RT."))
    table.insert(rows, help_topic("Volume bar",
        "The thin bar under the radio track-name panel fades in/out over 0.5 s with the radio wheel; volume changes outside the wheel show it briefly."))
    table.insert(rows, UI.header("Bass"))
    table.insert(rows, help_topic("Bass shake",
        "VI Ultimate Radio low frequencies (our station only) rumble the car body and shake the camera smoothly while you are in the car. Settings are in the Bass tab."))
    table.insert(rows, help_topic("Bass boost",
        "Lifts low frequencies of VI Ultimate Radio audio +0 to +12 dB with a limiter. Keyboard: Ctrl+Shift+Up / Ctrl+Shift+Down - tap 1 dB; hold repeats. Also in the Bass tab."))
    return rows
end

local function rebuild()
    if sources_list ~= nil then sources_list:set_rows(build_sources_rows()) end
    if settings_list ~= nil then settings_list:set_rows(build_settings_rows()) end
    if bass_list ~= nil then bass_list:set_rows(build_bass_rows()) end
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
    if type(payload.bass_shake) == "boolean" then state.bass_shake = payload.bass_shake end
    if type(payload.bass_motion_blur) == "boolean" then state.bass_motion_blur = payload.bass_motion_blur end
    local bt = tonumber(payload.bass_shake_threshold)
    if bt ~= nil then state.bass_shake_threshold = math.floor(bt) end
    local bs = tonumber(payload.bass_shake_strength)
    if bs ~= nil then state.bass_shake_strength = math.floor(bs) end
    local bz = tonumber(payload.bass_shake_buzz)
    if bz ~= nil then state.bass_shake_buzz = math.floor(bz) end
    local bb = tonumber(payload.bass_boost_db)
    if bb ~= nil then state.bass_boost_db = math.floor(bb) end
    if type(payload.in_car) == "boolean" then state.in_car = payload.in_car end
    if type(payload.sources) == "table" then state.sources = payload.sources end
    if sources_list ~= nil and not UI.is_open(page) then rebuild() end
end

page = UI.page({ title = "VI Ultimate Radio", tabs = {} })
sources_list = page:add_tab({ name = "Menu", rows = {} })
settings_list = page:add_tab({ name = "Settings", rows = {} })
bass_list = page:add_tab({ name = "Bass", rows = {} })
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

-- Bass shake (VI Ultimate Radio only, while in the player's car):
--  * native (bass.rs) sends `amount` 0..1 (threshold/strength applied) and `punch` 0..1 (kick/808 hit envelope) ~20 Hz;
--  * on every tick the script smooths both, then
--      - rocks the car body with gentle zero-mean local forces (heave, pitch/roll torque, small buzz/rattle) through
--        ENTITY::APPLY_FORCE_TO_ENTITY (external force, scaled by mass);
--      - drives a single camMetadata shake smoothly: SHAKE_SCRIPT_GLOBAL is started once, then its amplitude is
--        changed via _SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE (no re-shake every frame, no interference with the game's
--        own gameplay-camera crash/explosion shakes) and stopped after the amplitude has faded out;
--      - keeps full gameplay motion blur allowed while shaking, so the camera motion smears naturally.
local TAU = 6.283185307179586
local SHAKE_HASH = -2113511969      -- JOAAT32 0x82065DDF: default_third_person_recoil_shake (confirmed in VI data)
local CAM_BASE = 0.50               -- camera amplitude weight at the smoothed bass level
local CAM_PUNCH = 0.45              -- extra camera amplitude weight on a kick/808 punch
local CAM_MAX = 0.50                -- hard amplitude cap (keeps max strength comfortable and away from FOV-like extremes)
local BODY_MAX_ACCEL = 4.5          -- peak body-shake acceleration, m/s^2 at strength 100% / full bass (scaled by mass)
local BODY_OFFSET_X = 0.55          -- local lateral force offset for roll rocking, metres
local BODY_OFFSET_Y = 0.70          -- local longitudinal force offset for pitch rocking, metres
local FORCE_EXTERNAL = 2
local CAM_BUZZ_DEPTH = 0.16         -- fast camera amplitude flutter at Fast buzz 100%
local BODY_BUZZ_HEAVE = 0.36        -- fast vertical buzz weight relative to the main heave
local BODY_BUZZ_OFFSET = 0.12       -- fast offset rattle (metres) for roll/pitch buzz

local bass_shake = {
    target = 0, cur = 0,
    punch_target = 0, punch = 0,
    cam_amp = 0, body_amp = 0,
    clock = 0, last_event = -10,
    cam_started = false, cam_retry_at = 0,
    buzz_phase = 0, buzz_sin = 0, buzz_cos = 1, fps_est = 30,
    warned = false, body_warned = false,
}

local function apply_bass_event(payload: any)
    if type(payload) ~= "table" then return end
    local a = tonumber(payload.amount)
    if a == nil then return end
    bass_shake.target = math.clamp(a, 0, 1)
    bass_shake.punch_target = math.clamp(tonumber(payload.punch) or 0, 0, 1)
    bass_shake.last_event = bass_shake.clock
end

if type(vise) == "table" and type(vise.events) == "table" and type(vise.events.on) == "function" then
    vise.events.on("viradio:state", apply_state)
    vise.events.on("viradio:volume", apply_volume_event)
    vise.events.on("viradio:wheel", apply_wheel_event)
    vise.events.on("viradio:bass", apply_bass_event)
end
if type(vise) == "table" and type(vise.on_unload) == "function" then
    vise.on_unload(function()
        if bass_shake.cam_started and type(vise.native) == "table" and type(vise.native.call) == "function" then
            pcall(vise.native.call, "CAMERA::STOP_SCRIPT_GLOBAL_SHAKING", "b->", true)
        end
        bass_shake.cam_started = false
    end)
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

local function natives_ready(): boolean
    if type(vise) ~= "table" or type(vise.native) ~= "table" then return false end
    if type(vise.native.call) ~= "function" or type(vise.native.available) ~= "function" then return false end
    local ok, ready = pcall(vise.native.available)
    return ok and ready == true
end

local function update_camera_shake(dt: number)
    local amp_target = math.clamp(bass_shake.cur * (CAM_BASE + CAM_PUNCH * bass_shake.punch), 0.0, CAM_MAX)
    bass_shake.cam_amp += (amp_target - bass_shake.cam_amp) * math.min(1, dt * 8.0)
    if amp_target <= 0.001 and bass_shake.cam_amp < 0.004 then bass_shake.cam_amp = 0.0 end
    if not natives_ready() then return end
    if UI.is_open(page) then return end
    local buzz = math.clamp((state.bass_shake_buzz or 60) / 100, 0, 1)
    local active = bass_shake.cam_amp > 0.006
    -- Fast amplitude flutter on top of the smooth shake: frame-rate-adaptive, so it stays below Nyquist.
    local amp = math.clamp(bass_shake.cam_amp * (1.0 + CAM_BUZZ_DEPTH * buzz * bass_shake.buzz_sin), 0.002, CAM_MAX)
    if active then
        if state.bass_motion_blur then
            -- Full motion blur allowed for this update; the smooth camera shake supplies the actual motion.
            pcall(vise.native.call, "CAMERA::SET_GAMEPLAY_CAM_MAX_MOTION_BLUR_STRENGTH_THIS_UPDATE", "f32->", 1.0)
        end
        local ok, shaking = pcall(vise.native.call, "CAMERA::IS_SCRIPT_GLOBAL_SHAKING", "->b")
        if not bass_shake.cam_started then
            if bass_shake.clock >= bass_shake.cam_retry_at then
                pcall(vise.native.call, "CAMERA::SHAKE_SCRIPT_GLOBAL", "i32,f32->", SHAKE_HASH, amp)
                local ok2, sh2 = pcall(vise.native.call, "CAMERA::IS_SCRIPT_GLOBAL_SHAKING", "->b")
                if ok2 and sh2 == true then
                    bass_shake.cam_started = true
                else
                    bass_shake.cam_retry_at = bass_shake.clock + 0.5
                    if not bass_shake.warned then
                        bass_shake.warned = true
                        if type(vise.log) == "function" then vise.log("vi_ultimate_radio: SHAKE_SCRIPT_GLOBAL had no effect (metadata hash)") end
                    end
                end
            end
        elseif ok and shaking ~= true and bass_shake.clock >= bass_shake.cam_retry_at then
            -- The metadata shake finished while the bass is still active: start it again (with a small backoff).
            pcall(vise.native.call, "CAMERA::SHAKE_SCRIPT_GLOBAL", "i32,f32->", SHAKE_HASH, amp)
            bass_shake.cam_retry_at = bass_shake.clock + 0.10
        end
        if bass_shake.cam_started then
            pcall(vise.native.call, "CAMERA::_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE", "f32->", amp)
        end
    elseif bass_shake.cam_started then
        pcall(vise.native.call, "CAMERA::_SET_SCRIPT_GLOBAL_SHAKE_AMPLITUDE", "f32->", 0.0)
        pcall(vise.native.call, "CAMERA::STOP_SCRIPT_GLOBAL_SHAKING", "b->", true)
        bass_shake.cam_started = false
    end
end

local function update_body_shake(dt: number)
    local drive = math.clamp(bass_shake.cur * (0.75 + 0.55 * bass_shake.punch), 0.0, 1.0)
    bass_shake.body_amp += (drive - bass_shake.body_amp) * math.min(1, dt * 8.0)
    if drive <= 0.001 and bass_shake.body_amp < 0.004 then bass_shake.body_amp = 0.0 end
    if bass_shake.body_amp <= 0.005 then return end
    if not natives_ready() then return end
    -- The F8 page pauses the world behind it: do not feed forces into a frozen physics step.
    if UI.is_open(page) then return end
    local handle_valid = vise.native.handle_valid
    if type(handle_valid) ~= "function" then return end
    local ok_p, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_p then return end
    local ok_hp, ped_ok = pcall(handle_valid, ped)
    if not ok_hp or not ped_ok then return end
    local ok_v, veh = pcall(vise.native.call, "PED::GET_VEHICLE_PED_IS_USING", "h,b->h", ped, false)
    if not ok_v then return end
    local ok_hv, veh_ok = pcall(handle_valid, veh)
    if not ok_hv or not veh_ok then return end
    local ok_ex, exists = pcall(vise.native.call, "ENTITY::DOES_ENTITY_EXIST", "h->b", veh)
    if not ok_ex or exists ~= true then return end

    local t = bass_shake.clock
    local a = bass_shake.body_amp * BODY_MAX_ACCEL
    local buzz = math.clamp((state.bass_shake_buzz or 60) / 100, 0, 1)
    local bz, bz2 = bass_shake.buzz_sin, bass_shake.buzz_cos
    -- Zero-mean slow heave + frame-rate-adaptive fast buzz (buzz_hz = ~0.44 * FPS, 9..24 Hz).
    local heave = 0.52 * math.sin(TAU * 3.1 * t)
        + 0.30 * math.sin(TAU * 5.8 * t + 0.9)
        + 0.18 * math.sin(TAU * 8.4 * t + 2.1)
        + BODY_BUZZ_HEAVE * buzz * bz
    local fz = a * heave
    local fx = a * (0.10 * math.sin(TAU * 6.5 * t + 0.3) + 0.06 * buzz * bz2)
    local fy = a * (0.05 * math.sin(TAU * 7.2 * t + 1.7) + 0.04 * buzz * bz)
    -- The local offset makes the vertical force rock the body: lateral offset -> roll, longitudinal -> pitch.
    local ox = BODY_OFFSET_X * math.sin(TAU * 3.7 * t + 0.5) + BODY_BUZZ_OFFSET * buzz * bz2
    local oy = BODY_OFFSET_Y * math.sin(TAU * 3.2 * t) + BODY_BUZZ_OFFSET * buzz * bz
    local ok_force = pcall(vise.native.call, "ENTITY::APPLY_FORCE_TO_ENTITY", "h,i32,v3,v3,i32,b,b,b,b,b->",
        veh, FORCE_EXTERNAL, fx, fy, fz, ox, oy, 0.0, 0, true, true, true, false, true)
    if not ok_force and not bass_shake.body_warned then
        bass_shake.body_warned = true
        if type(vise.log) == "function" then vise.log("vi_ultimate_radio: APPLY_FORCE_TO_ENTITY failed") end
    end
end

local function update_bass_shake(dt: number)
    bass_shake.clock += dt
    if bass_shake.clock - bass_shake.last_event > 0.35 then
        bass_shake.target = 0
        bass_shake.punch_target = 0
    end
    -- Smooth, beat-preserving envelopes: no instant steps from the 20 Hz event stream.
    local cur_rate = if bass_shake.target > bass_shake.cur then 5.5 else 2.8
    bass_shake.cur += (bass_shake.target - bass_shake.cur) * math.min(1, dt * cur_rate)
    if bass_shake.target <= 0.001 and bass_shake.cur < 0.004 then bass_shake.cur = 0.0 end
    local punch_rate = if bass_shake.punch_target > bass_shake.punch then 14.0 else 6.0
    bass_shake.punch += (bass_shake.punch_target - bass_shake.punch) * math.min(1, dt * punch_rate)
    if bass_shake.punch_target <= 0.001 and bass_shake.punch < 0.004 then bass_shake.punch = 0.0 end
    -- Fast buzz phase: frequency tracks the actual frame rate (VISE ticks once per game frame), so the
    -- high-frequency layer stays below Nyquist both at ~27 fps and at 60 fps.
    local fps = if dt > 0.001 then 1.0 / dt else bass_shake.fps_est
    bass_shake.fps_est += (fps - bass_shake.fps_est) * math.min(1, dt * 2.0)
    local buzz_hz = math.clamp(bass_shake.fps_est * 0.44, 9.0, 24.0)
    bass_shake.buzz_phase = (bass_shake.buzz_phase + TAU * buzz_hz * dt) % TAU
    bass_shake.buzz_sin = math.sin(bass_shake.buzz_phase)
    bass_shake.buzz_cos = math.cos(bass_shake.buzz_phase)
    update_camera_shake(dt)
    update_body_shake(dt)
end

vise.on_tick(function(dt: number)
    local k = key_down(state.hotkey)
    local p = pad_down(state.pad)
    if (k and not prev_key) or (p and not prev_pad) then
        toggle_menu()
    end
    prev_key, prev_pad = k, p
    update_bass_shake(dt)
    UI.tick(dt)
end)
