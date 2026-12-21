# Better Larp 1.3: performance findings

Measured only. Every number names its session, settings and source. "Lead" = seen once, not yet repeated under
controlled conditions. Frame rates are rendered frames (frame generation was off in every session here).

## PCs

| PC | GPU | CPU | RAM | Who plays |
|---|---|---|---|---|
| A (am-not-a-dog) | RTX 4060 Ti 8 GB, driver 621.47 | i9-10900F (10 cores, 20 threads) | 32 GB; one NVMe SSD (ADATA SX8200 Pro), pagefile 8.5 GB | am-not-a-dog |
| B (m3ll0w) | RTX 3060 Ti 8 GB | i7-11700 | 16 GB DDR4-3200 | m3ll0w |

The 1.3 prompt's hardware list is PC B. Nothing below was measured on PC B yet; m3ll0w's earlier notes say 21-28
real fps with about 1.5 GB of RAM left there (workspace START_HERE, 2026-12-19).

## How to measure (both PCs)

1. In the install's `lmb.toml`, with the launcher closed (an open launcher saves over the file):
   ```
   [overrides]
   LARP_CARD_CLOCK = "1"
   LARP_CARD_TIMES = "1"
   ```
   Not `env.ini`: this version reads overrides from `lmb.toml` (`env.ini` is the legacy path; tried in S2, ignored).
   Adds the card's busy share and its time by kind of work to the frame lines (timestamps only; nothing waits on them).
2. Before starting the game: `powershell -ExecutionPolicy Bypass -File tools\perf\capture.ps1 -Out <folder>`
   (waits for larp.exe; GPU, CPU per core, RAM, commit, pagefile, disk, larp.exe memory once a second; stops with the game).
3. Afterwards: `powershell -ExecutionPolicy Bypass -File tools\perf\summarize.ps1 -Log <install>\logs\play.log.err -Out timeline.csv`
   One row per 5-second frame line: fps, ms, CPU preparing, draws, card busy, present-interval percentiles, Reflex
   sleep, card memory, events.
4. Write down the settings (F10: upscaler and quality, DLSS preset, DLSS 5, frame generation) and the route.

Limits: the game logs present-interval percentiles per 5-second window, not every frame. A true 1% low or a global
P99 needs PresentMon (not installed on PC A yet; see the roadmap). Reflex sleep is a hint, not proof: a long sleep
means the CPU was ahead and waited for the GPU.

## Scenario matrix (from the 1.3 prompt; same start, camera and settings each time, problem ones three times)

| Id | Scenario | Route / how | PC A | PC B |
|---|---|---|---|---|
| A1 | Interior, standing still, camera turn | | not yet | not yet |
| A2 | Walking in and out of a building | | not yet | not yet |
| B1 | Walking a populated street | | not yet | not yet |
| B2 | Normal driving through traffic | | not yet | not yet |
| C1 | Fast driving between dense and sparse areas | | not yet | not yet |
| D1 | Downtown, busy intersection, heavy traffic | | not yet | not yet |
| E1 | Night | | not yet | not yet |
| E2 | Rain / weather change | | not yet | not yet |
| F1 | 20-30 min free play (memory growth, VRAM, spikes over time) | | not yet | not yet |
| G1 | Changing a "Resets frame" setting in F10 (see F1 below) | | seen once | not yet |

## Session S1: PC A, 2026-12-21 06:01-06:09 UTC (free play, not a scenario run)

Build: launcher main 14d5a9a + local test branches (PR #1-#7). Settings from `lmb.toml`: DLSS, **Balanced**
(render 1120x624 of 1920x1080), DLSS preset default then J/K/L, **DLSS 5 neural rendering on**, frame generation off,
Reflex on, texture detail full. No card clock (busy share unknown). Source: the install's `logs/play.log.err`.

- Gameplay (windows with 500+ draws): 72 windows, 360 s, **31.3 fps frame-weighted**, slowest 1.1 fps, fastest 40.1.
- Windows under 30 fps: 15 of 72; under 25: 8; under 20: 7 (all 7 are the F1 and F2 events below).
- CPU-side preparing 1.5-3.5 ms in steady play; 5,000-10,000 draws per frame.
- Card memory in steady play 5.3-5.8 GB of a 6.8 GB budget (78-85 %).
- The game process: 9.7 GB private and resident (06:07:34), on a 32 GB PC.

### Lead L1: DLSS 5 costs about 3 ms a frame on PC A (needs a controlled A/B)

Same session, different places (not controlled):

| Stretch (UTC) | DLSS 5 | windows | fps (frame-weighted) | draws/frame avg | windows < 30 fps |
|---|---|---|---|---|---|
| 06:03:11-06:05:33 | on | 29 | 32.9 | 7041 | 6 |
| 06:06:13-06:07:34 | off (paused for memory) | 17 | 36.8 | 6679 | 0 |
| 06:07:44-06:09:10 | on | 18 | 33.5 | 6576 | 1 |

The windows near 28-29 fps had Reflex sleeping 9-12 ms before each game tick: the CPU was ahead, waiting for the
GPU. Next: the same spot with DLSS 5 on and off, card clock on, three times each.

### Finding F1: changing the DLSS preset in F10 gave 30 s at 1-5 fps (seen once, cause traced in code)

06:05:35-06:06:08 UTC. The player stepped the preset default -> J -> K -> L.

1. `set_sr_preset` (larp-gpu `dlss.rs`) sets `BOOT_RESET_PENDING`, so each step asks the game for a full frame
   reset: it makes its FidelityFX context and every render target again (the alias pool, 744 MB), and the DLSS feature
   is made twice per step (log: 6 "feature made" in 11 s, +85 to +287 MB each).
2. Card memory went 5464 -> 7765 MB against a 6922 MB budget (112 %). DLSS 5 paused; textures thinned to level 4 of 4;
   one pipeline took 902 ms in the driver with 219,202 page faults.
3. At 06:05:57 the old targets were let go (6067 MB, 89 %), but frames stayed at ~182 ms until the game replaced its
   targets again at 06:06:08. Hypothesis (not proven): what Windows moved to system memory while over budget stayed
   there until it was made again.

The dispatch already makes the feature again when the preset differs (`dlss.rs`, `matches_feature`: `f.preset ==
wanted_preset`), so the full reset may not be needed for a preset change. Upstream LMB 0.8.0 keeps the reset and adds
a "taken preset", so it is deliberate there; the reason is not written down. Proposed fix, to be tested in the game
before it ships: a preset change remakes only the DLSS feature (no frame reset), one step at a time. Test: G1, three
times each way, card memory and fps across the change.

### Finding F2: DLSS 5 resuming costs one slow window

06:07:39: DLSS 5 resumed after the memory pressure; that window was 17.5 fps (57 ms), the feature took 151 MB.
Expected (a feature is made); worth hiding behind a menu or a loading screen only if it repeats in normal play.

## Session S2: PC A, 2026-12-21 06:25-06:34 UTC (free play, recorder on)

Settings: DLSS **Quality** (1280x720 into 1920x1080), preset L, **DLSS 5 on the whole time**, frame generation off,
Reflex boost, frame rate unlimited, started through the Multiplayer page. Card clock was NOT on (`env.ini` is not read
by this version; see "How to measure"). Sources: `logs/play.log.err.prev`, `perf-captures/2026-12-21_01-24-57`.

- Gameplay: 93 windows (465 s), **30.5 fps frame-weighted**; 49 windows under 30, 10 under 25, 1 under 20
  (10.9 fps at 06:27:19, with one pipeline creation of 4410 ms).
- GPU (nvidia-smi, 1 s): 78-91 % busy in the 25-30 fps stretch, 2715 MHz, P0, 75 C, ~135 W; 7.4 of 8.2 GB used.
  Card memory by the game's count 6.0-6.1 GB of a 6.6-6.8 GB budget (about 90 %).
- CPU: all 20 threads 67 % on average; busiest thread 81 % on average; larp.exe about 12 cores' worth.
- RAM: the game's private memory 12.9 GB at the start of play, 17-18.8 GB after; 9-10 GB of the 32 GB stayed free;
  the pagefile held 121 MB (1.4 %). Commit 32 GB of a 40 GB limit.

### Finding F3: the dips line up with streaming, not with the GPU or the disk (PC A, medium confidence)

Each 5-second game window joined with the recorder's seconds in it:

| Windows | count | hard page reads/s | disk read | read latency | busiest CPU thread | GPU busy |
|---|---|---|---|---|---|---|
| fast (32+ fps) | 27 | 1013 | 4.0 MB/s | 0.23 ms | 78 % | 80 % |
| mid (28-32) | 39 | 1573 | 6.2 MB/s | 0.25 ms | 80 % | 83 % |
| slow (< 28) | 24 | 4383 | 17.3 MB/s | 0.23 ms | 88 % | 79 % |

- The pagefile is nearly unused, so the page reads are the game's data read through mapped files: streaming.
- The disk keeps up (latency unchanged at 0.23 ms); the GPU is no busier in slow windows.
- The busiest CPU thread rises, and the slow pipeline creations (144-4410 ms in the driver) fall in slow windows.
- Hypothesis: when new areas stream in, the CPU-side work of taking them in (textures made, pipelines made,
  translation) takes time from the frame. Next: card clock on (to get the GPU's own frame time), and the engine's own
  counters per window (textures made, pipelines made) next to fps. GPU-side, the steady 28-32 fps stretches have Reflex
  sleeping 8-17 ms, so the GPU sets the pace there (DLSS 5 on: lead L1).
