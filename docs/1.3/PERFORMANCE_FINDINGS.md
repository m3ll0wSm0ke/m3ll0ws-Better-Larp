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

### Lead L1: DLSS 5 costs about 3 ms a frame on PC A: NOT SUPPORTED by S3 (see F4)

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

## Session S3: PC A, 2026-12-21 06:35-07:04 UTC (29 min free play, recorder on): extended play

Settings as S2 (DLSS Quality, preset L, frame generation off). DLSS 5 on, but paused for GPU memory pressure
06:51:21-06:56:25 and from 07:00:00. Card clock off. Sources: `logs/play.log.err.prev` (as of 07:04),
`perf-captures/2026-12-21_01-37-45`.

- 333 gameplay windows (1665 s): **31.4 fps**; 148 under 30, 28 under 25, 2 under 20 (worst 17.5 fps).
- Per 5 minutes: 30.9, 28.6, 28.8, 31.1, 38.0, 30.6 fps: no steady decline; the places differ.
- Game private memory 17.9 GB (06:42) -> 19.2 GB (07:03), about +65 MB a minute; 8.3 GB of RAM still free at the end.
- Card memory 5.9-6.6 GB of a 6.8 GB budget (87-95 %) all session; DLSS 5 paused twice for it after 15 minutes.

### Finding F4: fps follows the scene's draw count; DLSS 5 on or off makes little difference (S2 + S3)

Windows grouped by draws per frame (DLSS 5 state from the log's pause/resume lines):

| draws/frame | S2 on | S3 on | S3 off |
|---|---|---|---|
| < 3,000 | 37.4 (15) | 39.7 (53) | 36.6 (30) |
| 3,000-5,000 | 30.2 (14) | 28.6 (30) | 30.8 (47) |
| 5,000-7,000 | 31.6 (19) | 29.9 (49) | 28.7 (25) |
| 7,000-9,000 | 28.7 (32) | 28.3 (81) | 26.0 (6) |
| 9,000+ | 25.8 (13) | 25.8 (12) | - |

fps (windows). At the same draw count DLSS 5 changes fps by 1-3 in either direction, inside the scatter. The earlier
lead L1 came from comparing different places. What sets the frame rate on PC A at DLSS Quality is how much the scene
draws: about 26 fps at 9,000+ draws, near 40 under 3,000. Whether each draw costs CPU time (translating and submitting
it) or GPU time is the next question: it needs the card clock (`LARP_CARD_CLOCK`, `LARP_CARD_TIMES`, see "How to
measure"). GPU use by nvidia-smi was about 80 % in S2, not 99 %, which leans toward the CPU side; not proven.

## Session S4: PC A, 2026-12-21 07:04-07:12 UTC (recorder on)

Settings at the start as S3 (DLSS Quality, DLSS 5 on). Sources: `logs/play.log.err` (as of 07:12),
`perf-captures/2026-12-21_02-05-49`. 79 gameplay windows, 16.2 fps: 26-32 fps until 07:08:37, then 0.5-6 fps until
the game was closed at 07:12:22.

### Finding F5: after card memory goes over budget, the game can stay at ~5 fps with memory back under budget

Order of events (log):
- 07:08:35 DLSS 5 turned off in F10. 07:08:40 upscaler set to DLAA (scale 1.0): the game's frame reset makes its
  targets at 1920x1072 (alias pool 2585 MB own + 1009 MB shared, up from 1860 + 771 at Quality) and the DLSS feature
  takes 450 MB. Card memory 105 % of budget; textures thinned to level 4 of 4.
- 07:09:49-07:10:20 the player went to Performance, DLAA again, then Quality. Peak 8531 MB of a 6806 MB budget.
- From 07:10:42 card memory is 75-84 % of budget (5.4-5.8 GB) with Quality again, but every window until the end is
  5.5-6 fps (~170 ms frames), for 100 s.

GPU while stuck (nvidia-smi): **99 % busy but 60-65 W (140 W in normal play), memory controller 5-8 % (26 %),
temperature falling from 78 C to 58 C.** CPU and disk normal (busiest thread 82 %, page reads 94/s). A GPU that is
"busy" without drawing power or using its own memory is waiting: the likely cause is resources it uses every frame
that now sit in system memory, read across PCIe. "PC's shared with the card in use" rose only 1101 -> 1135 MB, so
the size of what moved is not known from this.

Same pattern as F1 (S1, 06:05:57-06:06:08: memory back at 89 %, frames still ~182 ms), where it came back after the
game made its targets once more.

Relevant code: `larp-gpu residency.rs` gives render targets, depth, frame generation surfaces and card buffer heaps
WDDM priority HIGH so that under pressure Windows evicts cold streamed textures first, but `decide` turns that off on
cards under 10 GB (`heaps::low_end`), so on 8 GB cards, the ones under pressure, it is off (S4 log:
`residency: ... on=false mode=Auto dedicated_mb=7949`). From upstream 0.7.0; no reason written down here or upstream.

Test (next): `LARP_RESIDENCY_PRIORITY = "1"` in `[overrides]`, the same steps (Quality, DLAA, back to Quality) three
times each with it off and on; does fps come back once memory is under budget; normal play fps the same?
Also to look at: whether the engine can move what was evicted back (`EnqueueMakeResident`) once memory is free.

## Session S5: PC A, 2026-12-21 08:15-08:34 UTC (recorder on): F5 test with `LARP_RESIDENCY_PRIORITY = "1"`

Test copy `lmb.toml` `[overrides]`: `LARP_RESIDENCY_PRIORITY = "1"`, `LARP_CARD_CLOCK = "1"`, `LARP_CARD_TIMES = "1"`
(log: `residency: ... on=true mode=On`, `card_times=true`). DLSS Quality, frame generation off. Sources:
`logs/play.log.err` (as of 08:34), `perf-captures/2026-12-21_03-15-00`. 3.5 min free play, then 26 upscaler changes
(DLAA, Quality, Balanced, Performance, DLSS and DLSS Ray Reconstruction), more than the three asked for.

Normal play before the first change, by draws a frame (windows with no reset or over-budget event, fps >= 15),
next to S3 (priorities off; S3 mixed DLSS 5 on and off):

| draws/frame | S3 fps (n) | S5 fps (n) |
|---|---|---|
| 3-7k | 29.7 (151) | 29.5 (41) |
| 7-9k | 28.1 (87) | 26.5 (37) |
| 9k+ | 25.8 (12) | 25.8 (20) |

No clear cost in normal play; 7-9k is 1.6 fps lower on a much smaller sample, and the routes differ.

Recovery after going over budget. Each time the upscaler went back to a smaller scale and the game made its targets
again (`targets-replaced`), fps came back:

| over budget from | back to normal play | wait after targets replaced |
|---|---|---|
| 08:19:12 | 08:19:45 | ~5 s |
| 08:21:07 | 08:21:28 | none |
| 08:21:51 | 08:22:58 | ~10 s |
| 08:25:16 | 08:25:54 | ~10 s |
| 08:26:01 | 08:26:23 | ~6 s |
| 08:27:00 | 08:28:55 | ~10 s (after several targets-replaced in a row) |
| 08:29:22 | 08:29:46 | ~6 s |
| 08:30:22 (DLAA + Ray Reconstruction) | **not by the end** | 08:32:49-08:33:00 targets replaced, memory 6160/6832 MB (90 %), still 6.4-7.3 fps for 85 s until 08:34:28, then another change and the game was closed at 08:34:35 |

So 7 of 8 came back within about 10 s of the targets being made again, and 1 stayed stuck like S4. In S4 (priorities
off) the one case stayed stuck 100 s; in S1 (off) it came back after the targets were made again. **The priorities
look like they help, but this is too few cases on one PC to call it a fix**, and they did not stop the stuck case.

What the card does while stuck (new with `LARP_CARD_TIMES`, the zone report every ~5 s):

| | normal (08:18:1x) | stuck (08:22:0x) | stuck (08:33:0x) |
|---|---|---|---|
| card time a frame | 24 ms | 382 ms | 186 ms |
| "list start, before a draw or dispatch" | small | 68.7 ms | 34.3 ms |
| depth textures and their twins | small | 24.5 ms | 12.3 ms |
| single compute shaders | < 1 ms each | 10-35 ms each | 4-13 ms each |
| nvidia-smi | 82-91 %, 133 W, memory 22 % | 98-99 %, 65 W, memory 6-8 % | 99 %, 63 W, memory 6 % |

Everything is 10-30 times slower at once, at low power and a nearly idle memory controller: consistent with the
resources it reads every frame sitting in system memory (read over PCIe), not with any one heavy pass. Still a
hypothesis: there is no direct view of where each resource sits.

What pushes it over budget: changing the scale makes the game build a new set of targets while the old ones are
still alive, plus a new DLSS feature (`dlss-rebuild` events), so the peak is old + new: up to 8686 MB of 6832 at
08:32:38 when two changes came close together. DLAA (scale 1.0), and DLAA with Ray Reconstruction most of all, does
not fit an 8 GB card here even on its own.

Next:
1. Make the stuck case come back: when memory is back under budget after a reset, ask Windows to bring the title's
   heaps and targets back to the card (`MakeResident`/`EnqueueMakeResident` on what `residency.rs` already tracks),
   then measure the same steps with and without.
2. Decide with m3ll0w whether priorities on by default for 8 GB cards are wanted (S5 suggests yes, no cost seen).
3. Lower the peak: an upscaler change could let the old targets go before the new ones are made, or the launcher
   and F10 could warn that DLAA does not fit 8 GB cards. Ask m3ll0w first (F1: why the reset exists).
