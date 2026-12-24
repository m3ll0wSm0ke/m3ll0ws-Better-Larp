-- Better Larp's benchmark (the launcher's Benchmark tab): the scenes of the optimization plan, the same in every run.
-- A scene is logged as "bench: <scene> start" / "bench: <scene> end" so the frame log can be cut there.
-- By m3ll0w, GPL-3.0-or-later, like the launcher.
local CAR = '0x6CA96923A869BA29'
local SECONDS = 150
local LASTS = { record = 380, fight = 330, story = 200 }

local function log(s) print('bench: ' .. s) end

-- As synctest does: from 800 m while the place loads, then lower and lower, else let down from 6 m.
local function toGround(ped, x, y)
    local function at(h) SetEntityCoords(ped, x, y, h) end
    FreezeEntityPosition(ped, true)
    local deadline = GetGameTimer() + 8000
    while GetGameTimer() < deadline do
        at(800.0) RequestCollisionAtCoord(x, y, 800.0) Wait(100)
        local found, gz = GetGroundZFor_3dCoord(x, y, 1000.0)
        if found and gz and gz > -50.0 then at(gz + 1.0) FreezeEntityPosition(ped, false) return gz end
    end
    for _, h in ipairs({ 150.0, 100.0, 60.0, 35.0, 20.0, 10.0 }) do
        at(h)
        local stepEnd = GetGameTimer() + 1500
        while GetGameTimer() < stepEnd do
            RequestCollisionAtCoord(x, y, h) Wait(100)
            local found, gz = GetGroundZFor_3dCoord(x, y, h + 50.0)
            if found and gz and gz > -50.0 then at(gz + 1.0) FreezeEntityPosition(ped, false) return gz end
        end
    end
    at(6.0) FreezeEntityPosition(ped, false)
    return nil
end

local scenes = {}

scenes.drive = function(ped, h)
    local c = GetEntityCoords(ped)
    local veh = CreateVehicle(CAR, c.x, c.y, c.z + 0.5, h)
    for _ = 1, 50 do if veh and veh ~= 0 then break end Wait(100) end
    if not veh or veh == 0 then log('drive: no car') return end
    SetEntityInvincible(veh, true)
    SetPedIntoVehicle(ped, veh, -1)
    Wait(1500)
    -- the game's own driver: fast, overtaking, through traffic (style 786988 = no stop at lights, swerve)
    -- This game's own natives (ids from the native table): to the beach spawn 6 km away (city streets, then the
    -- freeway) at 45 m/s, rushed (lights ignored, overtakes).
    Citizen.InvokeNative(0x9A6288581D5D55D0, ped, veh, -2283.9, -5936.5, 2.9, 70.0, 1, 0, 1074528293, 10.0, 1.0) -- TASK_VEHICLE_DRIVE_TO_COORD
    Citizen.InvokeNative(0x82CE26F7A3647B42, ped, 70.0)                       -- SET_DRIVE_TASK_CRUISE_SPEED
    log('drive: task given, in car ' .. tostring(GetVehiclePedIsIn(ped, false)))
end

-- The drive once, longer, its path written down five times a second (tools/drive/makepath.py makes path.lua of it).
scenes.record = function(ped, h)
    scenes.drive(ped, h)
    CreateThread(function()
        local till = GetGameTimer() + LASTS.record * 1000
        while GetGameTimer() < till do
            local v = GetVehiclePedIsIn(PlayerPedId(), false)
            if v and v ~= 0 then
                local c = GetEntityCoords(v)
                log(('p %.2f %.2f %.2f'):format(c.x, c.y, c.z))
            end
            Wait(200)
        end
    end)
end

-- The recorded streets again, driven as wildly as it goes, and exactly the same in every run (owner, 2026-12-22:
-- "really fast, using nitros, driving crazy and unpredictably ... so the runs still match"). STUNTS is a list of
-- moves made once from a fixed seed; each is a function of the time since the start, nothing else. The car is put
-- on the path each frame, without collisions, so traffic (all of it there) cannot stop it.
local KMH, NITRO = 150.0, 270.0
local function stunts(len)
    local seed = 20261222
    local function rnd(a, b) seed = (seed * 1103515245 + 12345) % 2147483648 return a + (b - a) * (seed / 2147483648) end
    local out, d = {}, 60.0
    local kinds = { 'nitro', 'weave', 'nitro', 'brake', 'drift', 'nitro', 'spin', 'weave', 'uturn' }
    while d < len - 200.0 do
        local k = kinds[math.floor(rnd(1, #kinds + 0.999))]
        out[#out + 1] = { k = k, d = d, len = (k == 'nitro' and rnd(180, 420)) or (k == 'uturn' and 120.0) or rnd(60, 160), a = rnd(0.6, 1.0), s = rnd(0, 1) < 0.5 and -1 or 1 }
        d = d + out[#out].len + rnd(10, 60)
    end
    return out
end
-- The whole ride worked out before it starts: every 20 ms the distance along the path, the shift to the side and the
-- turn of the car against the road.
local function plan(len)
    local T, list, i, d, v, dir, back = {}, stunts(len), 1, 0.0, 0.0, 1, 0.0
    local dt = 0.02
    while d < len and #T < SECONDS * 50 do
        local m = list[i]
        while m and d > m.d + m.len do i = i + 1 m = list[i] end
        local want, side, yaw, k = KMH / 3.6, 0.0, 0.0, 0.0
        if m and d >= m.d then
            k = (d - m.d) / m.len
            local hump = math.sin(math.pi * k)
            if m.k == 'nitro' then want = NITRO / 3.6 side = m.s * 1.2 * math.sin(2 * math.pi * k)
            elseif m.k == 'weave' then want = 45.0 side = m.s * 3.4 * m.a * math.sin(6 * math.pi * k) * hump yaw = m.s * 16.0 * math.cos(6 * math.pi * k) * hump
            elseif m.k == 'brake' then want = 5.0 yaw = m.s * 25.0 * hump
            elseif m.k == 'drift' then want = 28.0 yaw = m.s * 70.0 * m.a * hump side = -m.s * 2.0 * hump
            elseif m.k == 'spin' then want = 20.0 yaw = m.s * 360.0 * k
            elseif m.k == 'uturn' and not m.done then
                m.done = true back = 110.0 -- turns round, tears back 110 m, turns again
            end
        end
        if back > 0.0 then
            dir = -1 want = 38.0 back = back - v * dt
            if back <= 0.0 then dir = 1 v = 6.0 end
        end
        local acc = want > v and (m and m.k == 'nitro' and 22.0 or 11.0) or -26.0
        v = math.abs(want - v) < math.abs(acc * dt) and want or v + acc * dt
        if dir < 0 then d = math.max(0.0, d - v * dt) else d = d + v * dt end
        T[#T + 1] = { d, side, yaw + (dir < 0 and 180.0 or 0.0), v * dir, m and d >= m.d and m.k or '' }
    end
    return T
end
-- Pictures are taken where the ride first passes these (tools/drive/cam.py), the same places in every run.
local SHOTS = { 330, 700, 1180, 1500, 2050, 2580, 2800, 3380, 3900, 4600 }
-- Where the crash ride runs into cars (owner, 2026-12-22: "U should also crash into other cars sometimes"): two are put
-- on the road there while we are 220 m away, and our car can touch things from 12 m before them to 14 m after.
local HITS = { 260, 640, 1080, 1460, 1900, 2380, 2700, 3180, 3700, 4300 }
local lastCar
-- The drive's part ends when the drive does (about 83 s), not after a fixed time.
local rideDone = false
scenes.crash = function(ped) scenes.ride(ped, nil, true) end
scenes.ride = function(ped, _, crashing)
    rideDone = false
    if lastCar then pcall(DeleteEntity, lastCar) lastCar = nil Wait(500) end
    local n = #PATH
    local at, len = { 0.0 }, 0.0
    for i = 2, n do
        local a, b = PATH[i - 1], PATH[i]
        len = len + math.sqrt((b[1] - a[1]) ^ 2 + (b[2] - a[2]) ^ 2 + (b[3] - a[3]) ^ 2)
        at[i] = len
    end
    local T = plan(len)
    local c = GetEntityCoords(ped)
    local veh = CreateVehicle(CAR, c.x, c.y, c.z + 0.5, 0.0)
    for _ = 1, 50 do if veh and veh ~= 0 then break end Wait(100) end
    if not veh or veh == 0 then log('ride: no car') return end
    SetEntityInvincible(veh, true)
    SetPedIntoVehicle(ped, veh, -1)
    Wait(1500)
    lastCar = veh
    Citizen.InvokeNative(0xF6BAC47309907DF6, veh, false, false, false) -- SET_ENTITY_COLLISION
    local wrecks, nextHit, touching = {}, 1, false
    local function pointAt(d)
        local i = 1
        while i < n - 1 and at[i + 1] <= d do i = i + 1 end
        local a, b = PATH[i], PATH[i + 1]
        local k = (d - at[i]) / (at[i + 1] - at[i])
        return a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, a[3] + (b[3] - a[3]) * k, math.deg(math.atan(-(b[1] - a[1]), b[2] - a[2]))
    end
    local function crashes(d)
        local at1 = HITS[nextHit]
        if at1 and d > at1 - 220.0 then
            nextHit = nextHit + 1
            CreateThread(function()
                local cars = {}
                for _, off in ipairs({ 0.0, 7.0 }) do
                    local x, y, z, h = pointAt(at1 + off)
                    local c = CreateVehicle(CAR, x, y, z + 0.3, h + (off > 0 and 60.0 or 180.0))
                    for _ = 1, 50 do if c and c ~= 0 then break end Wait(50) end
                    if c and c ~= 0 then cars[#cars + 1] = c end
                end
                log(('crash %d: %d cars at %d m'):format(at1, #cars, at1))
                wrecks[#wrecks + 1] = cars
                Wait(12000)
                for _, c in ipairs(cars) do pcall(DeleteEntity, c) end
            end)
        end
        local near = false
        for i = 1, nextHit - 1 do if d > HITS[i] - 12.0 and d < HITS[i] + 14.0 then near = true end end
        if near ~= touching then
            touching = near
            Citizen.InvokeNative(0xF6BAC47309907DF6, veh, near, near, false)
            if near then log(('crash: hit at %.0f m'):format(d)) end
        end
    end
    local top = 0.0
    for _, t in ipairs(T) do top = math.max(top, t[4]) end
    log(('ride: path %.0f m, %d s, %.0f m reached, top %.0f km/h'):format(len, #T // 50, T[#T][1], top * 3.6))
    CreateThread(function()
        local t0, i, turn, said, shot = GetGameTimer(), 1, nil, nil, 1
        -- The launcher's drive is the first part of the ride (its seconds, 83): the car stops there.
        local stopAt = (LASTS.ride or SECONDS) * 1000
        while GetGameTimer() - t0 < stopAt do
            local f = (GetGameTimer() - t0) / 20.0 + 1.0
            local j = math.floor(f)
            if j >= #T then break end
            local p, q, k = T[j], T[j + 1], f - j
            local d = p[1] + (q[1] - p[1]) * k
            while i < n - 1 and at[i + 1] <= d do i = i + 1 end
            while i > 1 and at[i] > d do i = i - 1 end
            local a, b = PATH[i], PATH[i + 1]
            local seg = at[i + 1] - at[i]
            local r = (d - at[i]) / seg
            local dx, dy, dz = (b[1] - a[1]) / seg, (b[2] - a[2]) / seg, (b[3] - a[3]) / seg
            local s = p[2] + (q[2] - p[2]) * k
            local road = math.deg(math.atan(-dx, dy))
            -- the nose follows the road without a jerk at each point, and swings round in the U-turns
            local want = road + p[3]
            if not turn then turn = want end
            turn = turn + (((want - turn) + 180.0) % 360.0 - 180.0) * 0.25
            Citizen.InvokeNative(0x53E25C7ADC65CCAE, veh, a[1] + (b[1] - a[1]) * r - dy * -s, a[2] + (b[2] - a[2]) * r - dx * s, a[3] + (b[3] - a[3]) * r, false, false, false, 0.0)
            SetEntityHeading(veh, turn % 360.0)
            Citizen.InvokeNative(0x91692E90E3664484, veh, dx * p[4], dy * p[4], dz * p[4])
            if crashing then crashes(d) end
            if SHOTS[shot] and d >= SHOTS[shot] then log('shot ' .. shot) shot = shot + 1 end
            if p[5] ~= said then said = p[5] log(('ride %s at %.0f m, %.0f km/h'):format(said == '' and 'on' or said, d, p[4] * 3.6)) end
            Wait(0)
        end
        log(('ride: done at %.0f s'):format((GetGameTimer() - t0) / 1000))
        rideDone = true
    end)
end

scenes.foot = function(ped)
    TaskWanderStandard(ped, 10.0, 10)
end

-- This game's natives (ids from the native table): wanted level 4 (police cars, cops, helicopters), and an
-- explosion in a ring 20-35 m around us every 6 s (cars burn, people panic). The angles repeat each run.
local function wanted()
    pcall(Citizen.InvokeNative, 0x11DC91E6D75B42D3, 5)                   -- SET_MAX_WANTED_LEVEL
    pcall(Citizen.InvokeNative, 0x88C97E5E37D82C5F, PlayerId(), 4)       -- VI_RAISE_PLAYER_WANTED_LEVEL (player)
    pcall(Citizen.InvokeNative, 0x88C97E5E37D82C5F, PlayerPedId(), 4)    -- the same, on the ped
end
local boom = 0
local function explode()
    boom = boom + 1
    local p = GetEntityCoords(PlayerPedId())
    local a = math.rad((boom * 137) % 360); local r = 20.0 + (boom % 4) * 5.0
    if boom % 2 == 0 then
        pcall(Citizen.InvokeNative, 0x6256DACF8290A709, p.x + math.cos(a) * r, p.y + math.sin(a) * r, p.z, 7, 1.0, true, false, 1.0) -- ADD_EXPLOSION
    else
        pcall(Citizen.InvokeNative, 0x9B2B2FE927B56E85, PlayerPedId(), p.x + math.cos(a) * r, p.y + math.sin(a) * r, p.z, 7, 1.0, true, false, 1.0) -- ADD_OWNED_EXPLOSION (ours: a crime)
    end
end
scenes.combat = function(ped) wanted() explode() end
local tick = { combat = function(n) if n % 2 == 0 then wanted() end explode() end }
-- A fight as the story has them: police level 3, then 4; we run between two places of one street; every 12 s a car near us blows up (at 100 s
-- three one after another) and burns, two fires in the street from 70 s on. The same script each time, in a street cleared before.
-- One of ours put there. (Never GET_CLOSEST_VEHICLE: it reads cars whose data is not loaded, faults inside the game with its lock held, and the game
-- stands until its own watchdog ends it: two sessions lost, 2026-12-22.)
local function near(x, y, z)
    local c = CreateVehicle(CAR, x, y, z + 0.5, (x * 7.0) % 360.0)
    for _ = 1, 40 do if c and c ~= 0 then break end Wait(50) end
    return c, 'ours'
end
local HOME
scenes.story = function(ped, h)
    HOME = GetEntityCoords(ped)
    pcall(Citizen.InvokeNative, 0x6D738559B1B46693, PlayerId())                      -- CLEAR_PLAYER_WANTED_LEVEL
    pcall(Citizen.InvokeNative, 0x15882A4EC477D569, HOME.x, HOME.y, HOME.z, 90.0, 0)  -- CLEAR_AREA
    pcall(Citizen.InvokeNative, 0x11DC91E6D75B42D3, 5)                               -- SET_MAX_WANTED_LEVEL
    local function level(n) for _, w in ipairs({ PlayerId(), PlayerPedId() }) do pcall(Citizen.InvokeNative, 0x88C97E5E37D82C5F, w, n) end end
    local function blow(k)
        local a = math.rad((k * 137) % 360); local r = 14.0 + (k % 3) * 6.0; local p = GetEntityCoords(PlayerPedId())
        local v, whose = near(p.x + math.cos(a) * r, p.y + math.sin(a) * r, p.z)
        if v and v ~= 0 then
            Wait(300)
            local ok = pcall(Citizen.InvokeNative, 0x13A896288A231261, v, true, false, 0) -- EXPLODE_VEHICLE
            log(('story: car %d blown up (%s) %s'):format(k, whose, tostring(ok)))
        end
    end
    CreateThread(function()
        local t0 = GetGameTimer(); local s = function() return (GetGameTimer() - t0) / 1000 end
        level(3)
        local k, nextCar, nextRun, fires, chain = 0, 10.0, 6.0, false, false
        while s() < LASTS.story do
            local now = s()
            if now >= nextCar then k = k + 1 nextCar = nextCar + 12.0 level(now > 40.0 and 4 or 3) blow(k) end
            if not chain and now >= LASTS.story * 0.5 then chain = true for _ = 1, 3 do k = k + 1 blow(k) Wait(900) end end
            if now >= nextRun then
                nextRun = nextRun + 15.0
                local there = math.floor(now / 15.0) % 2 == 0
                local a = math.rad(h or 0.0)
                pcall(Citizen.InvokeNative, 0x8705C177A43BB734, PlayerPedId(), HOME.x + (there and -math.sin(a) * 28.0 or 0.0), HOME.y + (there and math.cos(a) * 28.0 or 0.0), HOME.z, 3.0, 0, false, 0, 0.0) -- TASK_GO_TO_COORD_ANY_MEANS
            end
            if not fires and now >= LASTS.story * 0.35 then
                fires = true
                for i = 1, 2 do
                    local a = math.rad(i * 160.0)
                    log('story: fire ' .. tostring(pcall(Citizen.InvokeNative, 0xFBAFC777947C9E81, HOME.x + math.cos(a) * 10.0, HOME.y + math.sin(a) * 10.0, HOME.z, 3.0, 0, 60.0, 0))) -- START_SCRIPT_FIRE
                end
            end
            Wait(200)
        end
        pcall(Citizen.InvokeNative, 0x6D738559B1B46693, PlayerId())
        pcall(Citizen.InvokeNative, 0x42BDE8F724C70DB8, HOME.x, HOME.y, HOME.z, 120.0) -- STOP_FIRE_IN_RANGE
        pcall(Citizen.InvokeNative, 0x15882A4EC477D569, HOME.x, HOME.y, HOME.z, 120.0, 0)
    end)
end
scenes.fight, tick.fight = scenes.combat, tick.combat -- the same, long enough to switch settings back and forth in it

RegisterNetEvent('bench:go')
AddEventHandler('bench:go', function(scene, spot, seconds)
    -- How long this time (the launcher's fight parts); the events of a fight come at the same share of it.
    if tonumber(seconds) then LASTS[scene] = tonumber(seconds) end
    local x, y, _, h = spot:match('([^,]+),([^,]+),([^,]+),([^,]+)')
    x, y, h = tonumber(x), tonumber(y), tonumber(h) or 0.0
    local ped = PlayerPedId()
    local gz = toGround(ped, x, y)
    log(('%s: at %.1f %.1f ground %s'):format(scene, x, y, tostring(gz)))
    SetEntityInvincible(ped, true)
    Wait(8000) -- the street around us loads
    local f = scenes[scene]
    if not f then log('unknown scene ' .. tostring(scene)) return end
    log(scene .. ' start')
    local ok, err = pcall(f, PlayerPedId(), h)
    if not ok then log(scene .. ' failed: ' .. tostring(err)) end
    local t0 = GetGameTimer()
    while GetGameTimer() - t0 < (LASTS[scene] or SECONDS) * 1000 and not (scene == 'ride' and rideDone) do
        Wait(scene == 'ride' and 250 or 5000)
        local okw, wl = pcall(Citizen.InvokeNative, 0xF6740262543ACD06, PlayerId())
        if scene == 'combat' then
            local _, w2 = pcall(Citizen.InvokeNative, 0xF6740262543ACD06, PlayerPedId())
            local _, sc = pcall(Citizen.InvokeNative, 0xB7E09B7422A029FE, PlayerId())
            local _, g1 = pcall(Citizen.InvokeNative, 0xDBCDB3C91E3F52B3, PlayerId(), 0)
            log(('combat wanted %s ped %s score %s greater0 %s'):format(tostring(okw and wl), tostring(w2), tostring(sc), tostring(g1)))
        end
        local p = GetEntityCoords(PlayerPedId())
        local v = GetVehiclePedIsIn(PlayerPedId(), false)
        if scene ~= 'ride' then log(('%s at %.0f %.0f %.0f speed %.0f km/h'):format(scene, p.x, p.y, p.z, (GetEntitySpeed((v and v ~= 0) and v or PlayerPedId()) or 0) * 3.6)) end
        if scene == 'drive' or scene == 'record' then Citizen.InvokeNative(0x82CE26F7A3647B42, PlayerPedId(), 70.0) end
        if tick[scene] then local ok, err = pcall(tick[scene], math.floor((GetGameTimer() - t0) / 5000)) if not ok then log(scene .. ' tick: ' .. tostring(err)) end end
    end
    log(scene .. ' end')
end)


