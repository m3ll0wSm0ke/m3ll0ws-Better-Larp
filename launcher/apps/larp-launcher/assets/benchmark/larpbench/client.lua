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
-- The same ride with the camera turned as a player turns it: to where the road goes next, and four times all the way round.
-- (Its angle is where it stands behind the car; the launcher hands the "bench: pad: ..." lines to the scripted controller.)
scenes.look = function(ped) LASTS.ride = LASTS.look scenes.ride(ped, nil, false, true) end
local ROUND = { 12.0, 32.0, 52.0, 70.0 }
local function looker()
    local rx, round, turned, last, off, frames = 0.0, 1, nil, nil, 0.0, 0
    local function stick(v)
        v = math.floor(v * 10 + 0.5) / 10
        if v ~= rx then rx = v log(('pad: stick r %.1f 0'):format(v)) end
    end
    return function(t, c, ax, ay)
        local cam = GetGameplayCamCoord()
        local at = math.deg(math.atan(-(c.x - cam.x), c.y - cam.y))
        local by = last and (at - last + 180.0) % 360.0 - 180.0 or 0.0
        last = at
        if ROUND[round] and t >= ROUND[round] then
            if not turned then turned = 0.0 log(('ride: looks all the way round at %.0f s'):format(t)) end
            turned = turned + by
            stick(1.0)
            if math.abs(turned) >= 350.0 or t > ROUND[round] + 9.0 then
                log(('ride: turned %.0f degrees by %.1f s'):format(turned, t))
                round, turned = round + 1, nil
            end
            return
        end
        local err = (math.deg(math.atan(-(ax - c.x), ay - c.y)) - at + 180.0) % 360.0 - 180.0
        off, frames = off + math.abs(err), frames + 1
        stick(math.abs(err) < 5.0 and 0.0 or (err > 0 and -1.0 or 1.0) * math.max(0.3, math.min(1.0, math.abs(err) / 40.0)))
    end, function() stick(0.0) log(('ride: camera %.0f degrees from the road ahead on average'):format(off / math.max(1, frames))) end
end
scenes.ride = function(ped, _, crashing, looking)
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
        local look, looked if looking then look, looked = looker() end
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
            if look then
                local ax, ay = pointAt(math.max(0.0, math.min(len, d + (p[4] < 0 and -1.0 or 1.0) * math.max(15.0, math.min(55.0, math.abs(p[4]) * 1.0)))))
                look((GetGameTimer() - t0) / 1000, GetEntityCoords(veh), ax, ay)
            end
            if SHOTS[shot] and d >= SHOTS[shot] then log('shot ' .. shot) shot = shot + 1 end
            if p[5] ~= said then said = p[5] log(('ride %s at %.0f m, %.0f km/h'):format(said == '' and 'on' or said, d, p[4] * 3.6)) end
            Wait(0)
        end
        if looked then looked() end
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
-- A fight as the story has them: three stars until the first officers are down, then six to the end; we run between two places of one street, aim and shoot at the police and struggle free when one grabs us (fighter); every 12 s a car near us blows up (at 100 s
-- three one after another) and burns, two fires in the street from 70 s on. The same script each time, in a street cleared before.
-- One of ours put there. (Never GET_CLOSEST_VEHICLE: it reads cars whose data is not loaded, faults inside the game with its lock held, and the game
-- stands until its own watchdog ends it: two sessions lost, 2026-12-22.)
local function near(x, y, z)
    local c = CreateVehicle(CAR, x, y, z + 0.5, (x * 7.0) % 360.0)
    for _ = 1, 40 do if c and c ~= 0 then break end Wait(50) end
    return c, 'ours'
end
local HOME
-- The player in the fight, played as a person would: with the controller. Each "bench: pad: ..." line is handed to the engine's
-- scripted controller by the launcher. The camera turns to where we run or to the nearest officer; we aim and shoot; when an
-- officer holds us, we struggle. An arrest takes the player to a police station, and the rest of the part would measure that.
local GUN, COP = 'WEAPONSPEC_AUTORIFLE_ASSAULT_DEFAULT', 0xA49E591C
local function police(ped)
    local c, seen, out = GetEntityCoords(ped), { [ped] = true }, {}
    for r = 0, 4 do for k = 0, 9 do
        local a, d = math.rad(k * 36 + r * 17), 6.0 + r * 11.0
        local ok, f, who = pcall(GetClosestPed, c.x + math.cos(a) * d, c.y + math.sin(a) * d, c.z, 5.0 + r * 2.5, true, true, Citizen.PointerValueEntity(), true, true, true, true)
        if ok and f and who and who ~= 0 and not seen[who] then
            seen[who] = true
            if GetPedRelationshipGroupHash(who) & 0xffffffff == COP then
                local w = GetEntityCoords(who)
                out[#out + 1] = { ped = who, far = math.sqrt((w.x - c.x) ^ 2 + (w.y - c.y) ^ 2), dead = IsEntityDead(who) }
            end
        end
    end end
    table.sort(out, function(a, b) return a.far < b.far end)
    return out
end
-- An officer's head (bone 21030), or where a standing one has it.
local function head(who)
    local b = GetEntityCoords(who)
    local ok, h = pcall(GetWorldPositionOfEntityBone, who, GetPedBoneIndex(who, 21030))
    if ok and h and math.abs(h.x - b.x) + math.abs(h.y - b.y) + math.abs(h.z - b.z) < 2.5 then return h.x, h.y, h.z end
    return b.x, b.y, b.z + 0.55
end
-- How far a place is from the crosshair (the middle of the picture), in degrees to the left and up; nothing when it is not in view.
local function fromCrosshair(x, y, z)
    local ok, seen, sx, sy = pcall(GetScreenCoordFromWorldCoord, x, y, z, Citizen.PointerValueFloat(), Citizen.PointerValueFloat())
    if not ok or not seen or seen == 0 or not sx or sx < 0.0 or sx > 1.0 or sy < 0.0 or sy > 1.0 then return end
    local fov = GetFinalRenderedCamFov()
    return (0.5 - sx) * fov * 16.0 / 9.0, (0.5 - sy) * fov
end
local STEPS = { ly = 'stick l 0 %.1f', lt = 'trigger l %.0f', rt = 'trigger r %.0f' }
local six, storyDone -- the fight is at six stars; it is over
local function fighter(going, h)
    local ped, pid = PlayerPedId(), PlayerId()
    SetStaminaDepletionMultiplier(ped, 0.0)
    if not IsPedCarryingWeapon(ped, GetHashKey(GUN)) then -- (a second one would hang on our back)
        local ok, no = GiveWeaponToPed(ped, GUN, 9000)
        if not ok then log('story: no rifle: ' .. tostring(no)) end
    end
    SetPedInfiniteAmmoClip(ped, true)
    local held = { rx = 0, ry = 0, ly = 0, lt = 0, rt = 0 }
    local function hold(want)
        local out = {}
        local rx, ry = math.floor((want.rx or 0) * 10 + 0.5) / 10, math.floor((want.ry or 0) * 10 + 0.5) / 10
        if rx ~= held.rx or ry ~= held.ry then held.rx, held.ry = rx, ry out[1] = ('stick r %.1f %.1f'):format(rx, ry) end
        for _, k in ipairs({ 'ly', 'lt', 'rt' }) do
            local v = math.floor((want[k] or 0) * 10 + 0.5) / 10
            if v ~= held[k] then held[k] = v out[#out + 1] = STEPS[k]:format(v) end
        end
        if #out > 0 then log('pad: ' .. table.concat(out, '; ')) end
    end
    local t0, look, press, target, dead, was = GetGameTimer(), 0, 0, nil, {}, nil
    local near, shot, since, seen, first = {}, {}, 0, 0, nil
    local n = { shots = 0, aim = 0, on = 0, dead = 0, heads = 0, grabs = 0, frames = 0 }
    local fx, fy = -math.sin(math.rad(h or 0.0)) * 28.0, math.cos(math.rad(h or 0.0)) * 28.0
    while going() do
        local now = GetGameTimer()
        local e, me, cam = (now - t0) / 1000, GetEntityCoords(ped), GetGameplayCamCoord()
        if math.abs(me.x - HOME.x) + math.abs(me.y - HOME.y) > 200.0 then log(('story: ARRESTED at %.0f s'):format(e)) break end
        if now >= look then
            look, near = now + 300, {}
            -- (Asked for until it is in our hands: just out of a hold, once is not enough.)
            if GetPedCurrentHeldWeapon(ped) & 0xffffffff ~= GetHashKey(GUN) & 0xffffffff then
                SetCurrentPedWeapon(ped, GetHashKey(GUN), true, 0, false, false, 0)
            end
            RestorePedStamina(ped, 100.0) -- never out of breath: an officer's hold is broken only with some left
            for _, p in ipairs(police(ped)) do
                if not p.dead then near[#near + 1] = p p.clear = HasEntityClearLosToEntity(ped, p.ped, true, true) p.foot = not IsPedInAnyVehicle(p.ped, false, false, false) end
            end
            -- Whoever shoots at us and can be seen, the nearest first; then whoever can be seen. One until he is down, eight seconds at most.
            local best, rank
            for _, p in ipairs(near) do
                local r = (now - (shot[p.ped] or -9999) < 2500 and 0 or 100) + (p.clear and 0 or 1000) + p.far
                if p.ped == target and p.clear and now - since < 8000 then r = -1 end
                if not rank or r < rank then best, rank = p.ped, r end
            end
            if best ~= target then target, since = best, now end
        end
        for _, p in ipairs(near) do if DoesEntityExist(p.ped) then
            if IsPedShooting(p.ped) then shot[p.ped] = now end
            if IsEntityDead(p.ped) and not dead[p.ped] then 
                dead[p.ped] = true n.dead = n.dead + 1
                local ok, by = pcall(PedWasKilledByHeadshot, p.ped)
                local okb, hit, bone = pcall(GetPedLastDamageBone, p.ped, Citizen.PointerValueInt())
                if ok and by and by ~= 0 or okb and hit and bone == 21030 then n.heads = n.heads + 1 end
                log(('story: officer down at %.1f s, %.0f m away, hit last in bone %s, by us %s'):format(e, p.far, tostring(okb and bone), tostring(GetPedSourceOfDeath and GetPedSourceOfDeath(p.ped) == ped)))
            end
        end end
        if target and (not DoesEntityExist(target) or IsEntityDead(target)) then target, look = nil, 0 end
        local grabbed = GetPedIsBeingGrappled(ped)
        grabbed = grabbed and grabbed ~= 0
        if grabbed ~= was then
            was, press = grabbed, 0
            if grabbed then n.grabs = n.grabs + 1 end
            log(('story: %s at %.1f s'):format(grabbed and 'GRABBED' or 'free', e))
        end
        -- Three stars until the officers who came are down and nobody is left for two seconds (ten seconds from the first one's
        -- arrival at least, thirty at most; they take about half a minute to come).
        if near[1] then seen, first = now, first or now end
        if not six and (first and now - first > 10000 and (n.dead > 0 and now - seen > 2000 or now - first > 30000) or e > 75.0) then
            six = true
            log(('story: six stars at %.1f s, %d police down, %d left'):format(e, n.dead, #near))
            log('story fight')
        end
        if grabbed then
            hold({})
            if now >= press then
                -- (X: the button the game asks for, again and again; a keyboard shows it as Space.)
                press = now + 110
                log('pad: press X 50')
            end
        else
            -- The head at six stars; before that the chest first, the head of one who still stands after 2.5 s (their vests hold).
            local high = six or now - since > 2500
            local run, want = e % 15.0 < 2.0 or not target, {}
            local there = math.floor(e / 15.0) % 2 == 0
            local gx, gy = HOME.x + (there and fx or 0.0), HOME.y + (there and fy or 0.0)
            local gz = me.z + 0.6
            if not run then 
                if high then gx, gy, gz = head(target)
                else local b = GetEntityCoords(target) gx, gy, gz = b.x, b.y, b.z + 0.35 end
            end
            -- The camera's own angles are not to be had here, but where it stands is, and it looks past a point 0.6 m above
            -- and 0.5 m to the right of our middle (measured on pictures: the crosshair is there).
            local function flat(x, y) return math.sqrt(x * x + y * y) end
            local back, reach = flat(me.x - cam.x, me.y - cam.y), flat(gx - cam.x, gy - cam.y)
            local side = math.deg(math.asin(math.min(0.9, 0.52 / math.max(0.6, back))))
            local err = (math.deg(math.atan(-(gx - cam.x), gy - cam.y)) - math.deg(math.atan(-(me.x - cam.x), me.y - cam.y)) + side + 180.0) % 360.0 - 180.0
            local up = math.deg(math.atan(gz - cam.z, math.max(1.0, reach))) - math.deg(math.atan(me.z + 0.6 - cam.z, math.max(0.6, back)))
            -- (That is near enough to turn by; once the target is in view, the picture itself says how far off we are.)
            if not run then
                local left, above = fromCrosshair(gx, gy, gz)
                if left then err, up = left, above end
            end
            local far, off = flat(gx - me.x, gy - me.y), math.abs(err)
            local function push(by, full, least) return (by > 0 and 1.0 or -1.0) * math.max(least, math.min(1.0, math.abs(by) / full)) end
            local fine = high and 0.3 or 0.8
            if off > (run and 6.0 or fine) and (far > 3.0 or not run) then want.rx = push(-err, held.lt > 0 and 12.0 or 16.0, 0.3) end
            if math.abs(up) > (run and 6.0 or fine) then want.ry = push(up, 20.0, 0.3) end
            if run then want.ly = far > 3.0 and off < 60.0 and 1.0 or 0.0
            else
                -- (Turned round first, then aimed: the camera is slow while aiming.)
                if off < 30.0 or held.lt > 0 and off < 55.0 then want.lt = 1.0 end
                local ok, hit, who = pcall(GetEntityPlayerIsFreeAimingAt, pid, Citizen.PointerValueEntity())
                local on = ok and hit and who and who ~= 0
                if on then n.on = n.on + 1 end
                -- As far off as still hits: 30 cm round the head, half a metre round the chest, in degrees at this distance.
                local room = math.max(0.7, math.deg(math.atan(high and 0.3 or 0.5, math.max(2.0, far))))
                local good = off < room and math.abs(up) < room or on and (not high or math.abs(up) < room)
                if want.lt and good then want.rt = (high and now % 500 < 320 or not high and now % 850 < 600) and 1.0 or 0.0 end -- (bursts)
            end
            hold(want)
        end
        n.frames = n.frames + 1
        if IsPedShooting(ped) then n.shots = n.shots + 1 end
        if IsPlayerFreeAiming(pid) then n.aim = n.aim + 1 end
        Wait(0)
    end
    hold({})
    log(('story: we fought: %d shots, aiming %d%% of the time, on someone %d%% of that, %d police down (%d by headshot), grabbed %d times'):format(n.shots, 100 * n.aim // math.max(1, n.frames), 100 * n.on // math.max(1, n.aim), n.dead, n.heads, n.grabs))
end
scenes.story = function(ped, h)
    HOME = GetEntityCoords(ped)
    pcall(Citizen.InvokeNative, 0x6D738559B1B46693, PlayerId())                      -- CLEAR_PLAYER_WANTED_LEVEL
    pcall(Citizen.InvokeNative, 0x15882A4EC477D569, HOME.x, HOME.y, HOME.z, 90.0, 0)  -- CLEAR_AREA
    pcall(Citizen.InvokeNative, 0x11DC91E6D75B42D3, 6)                               -- SET_MAX_WANTED_LEVEL
    local function level(n) for _, w in ipairs({ PlayerId(), PlayerPedId() }) do pcall(Citizen.InvokeNative, 0x88C97E5E37D82C5F, w, n) end end
    -- Never more than n: what we do to the police would raise it by itself.
    local function stars(n) pcall(Citizen.InvokeNative, 0x11DC91E6D75B42D3, n) level(n) end
    six, storyDone = false, false
    -- The officers of the fight before would make its first seconds different each time.
    stars(0)
    local gone = 0
    for _ = 1, 6 do
        pcall(Citizen.InvokeNative, 0x6D738559B1B46693, PlayerId())
        for _, p in ipairs(police(PlayerPedId())) do pcall(DeleteEntity, p.ped) gone = gone + 1 end
        Wait(500)
    end
    pcall(ResetPlayerArrestState, PlayerId())
    log(('story: %d officers of before sent away'):format(gone))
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
        stars(3)
        CreateThread(function() fighter(function() return not storyDone end, h) end)
        local last = 0.0
        while not six and s() < 90.0 do
            if s() - last > 4.0 then last = s() stars(3) end
            Wait(50)
        end
        t0 = GetGameTimer()
        local k, nextCar, nextStar, fires, chain = 0, 10.0, 0.0, false, false
        while s() < LASTS.story do
            local now = s()
            if now >= nextStar then nextStar = now + 4.0 stars(6) end
            if now >= nextCar then k = k + 1 nextCar = nextCar + 12.0 blow(k) end
            if not chain and now >= LASTS.story * 0.5 then chain = true for _ = 1, 3 do k = k + 1 blow(k) Wait(900) end end
            if not fires and now >= LASTS.story * 0.35 then
                fires = true
                for i = 1, 2 do
                    local a = math.rad(i * 160.0)
                    log('story: fire ' .. tostring(pcall(Citizen.InvokeNative, 0xFBAFC777947C9E81, HOME.x + math.cos(a) * 10.0, HOME.y + math.sin(a) * 10.0, HOME.z, 3.0, 0, 60.0, 0))) -- START_SCRIPT_FIRE
                end
            end
            Wait(200)
        end
        storyDone = true
        pcall(Citizen.InvokeNative, 0x11DC91E6D75B42D3, 0) -- no stars until the next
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
    local fight = scene == 'story'
    while (fight and not storyDone or not fight and GetGameTimer() - t0 < (LASTS[scene] or SECONDS) * 1000) and not ((scene == 'ride' or scene == 'look') and rideDone) do
        Wait((scene == 'ride' or scene == 'look' or fight) and 250 or 5000)
        local okw, wl = pcall(Citizen.InvokeNative, 0xF6740262543ACD06, PlayerId())
        if scene == 'combat' then
            local _, w2 = pcall(Citizen.InvokeNative, 0xF6740262543ACD06, PlayerPedId())
            local _, sc = pcall(Citizen.InvokeNative, 0xB7E09B7422A029FE, PlayerId())
            local _, g1 = pcall(Citizen.InvokeNative, 0xDBCDB3C91E3F52B3, PlayerId(), 0)
            log(('combat wanted %s ped %s score %s greater0 %s'):format(tostring(okw and wl), tostring(w2), tostring(sc), tostring(g1)))
        end
        local p = GetEntityCoords(PlayerPedId())
        local v = GetVehiclePedIsIn(PlayerPedId(), false)
        if scene ~= 'ride' and scene ~= 'look' and not fight then log(('%s at %.0f %.0f %.0f speed %.0f km/h'):format(scene, p.x, p.y, p.z, (GetEntitySpeed((v and v ~= 0) and v or PlayerPedId()) or 0) * 3.6)) end
        if scene == 'drive' or scene == 'record' then Citizen.InvokeNative(0x82CE26F7A3647B42, PlayerPedId(), 70.0) end
        if tick[scene] then local ok, err = pcall(tick[scene], math.floor((GetGameTimer() - t0) / 5000)) if not ok then log(scene .. ' tick: ' .. tostring(err)) end end
    end
    log(scene .. ' end')
end)


