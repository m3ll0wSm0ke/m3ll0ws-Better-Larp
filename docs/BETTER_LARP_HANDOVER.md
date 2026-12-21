# m3ll0w's Better Larp: handover for a collaborator's Claude

Read this first if you are a Claude (or a person) helping m3ll0w with **m3ll0w's Better Larp**: a GTA VI (Xbox Series
GDK title on PC) launcher and engine based on Larp More Better, with co-op multiplayer built on VI:MP. Last updated
2026-12-20, release 1.2.

## What exists and where

| Part | What it is | Where |
|---|---|---|
| Launcher + engine | Rust workspace (this repo): `larp.exe` engine, `launcher/apps/larp-launcher` (Better-Larp-Launcher.exe), `crates/larp-gpu` (DLSS, FG, samplers), `crates/larp-hle` (input, settings, the F10 menu) | GitHub `m3ll0wSm0ke/m3ll0ws-Better-Larp`, branch `main` (m3ll0w's working branch is `multiplayer`, pushed as `main` at each release) |
| Multiplayer mod | VI:MP fork: C++ client `vimp.asi` (`client/`), Rust server, protocol and network bench (`server/`, `proto/`, `tools/netbench/`) | private GitHub `m3ll0wSm0ke/better-larp-multiplayer`, branch `main` (m3ll0w's local branch `unbound`). Its source also ships in every release zip under `multiplayer\source` |
| Workspace | build and release tools (`tools/release_zip.py`, `tools/m1_*.sh`), packaging, docs, roadmap | private GitHub `m3ll0wSm0ke/better-larp-workspace`, branch `main`. Clone it, then clone the other two inside it as `launcher/` and `mod/` (its .gitignore leaves them out): that is the layout its scripts expect |
| Releases | the zip players install; the launcher updates itself from these | GitHub Releases of this repo. Only m3ll0w publishes |

Upstream: Larp More Better at `git.gtahub.st/larp-more-better/larp-more-better` (tag `v0.8.0` is its newest release).
We do **not** merge it wholesale (151 conflicts, and it would undo our fixes): we port one improvement at a time, each
tested. What was taken and why: section "1.2" below.

## Releases so far (newest first)

- **1.2**: from LMB 0.8.0: sharper DLSS textures (full mip bias, 16x anisotropic; `LARP_TEXTURE_BIAS=nyquist` opt-in),
  launcher checks for Memory Integrity / VBS / Power Saver (advice only, never changes Windows; ours does not
  false-warn when VBS is configured but not running), DualSense haptics over Bluetooth + PS5 haptic feel. Network
  bench now draws cars as the game does; the 300 ms car prediction stays (measured).
- **1.1**: launcher back on the GPU renderer (real blur forced the CPU path), shared clock 2x more accurate, a crash's
  last log lines always reach the host.
- **1.0**: "Better 1.0" name, Better-Larp-Launcher.exe, What's new + System health tabs, DLSS 5 fixes, the mod's menu
  holds the game's input, pause-menu Map in multiplayer.

## Not done yet (good places to help)

1. From LMB 0.8.0, needing someone in the game to check: `LARP_SUN_RR` (sun shadows for Ray Reconstruction), raw
   reflections for RR, frame-generation multiplier + latency mode controls, the benchmark route.
2. Multiplayer: two-PC test of rows marked Untested (pushing a parked car, traffic lights, voices), then collisions
   (two players' cars, car vs player on foot, players pushing, standing on a car).
3. Police and world objects (doors, fire, loose objects); activities (races) as Lua/JS resources.

## Rules (from m3ll0w, all of them apply to you too)

- **Refine, never replace.** Improve the existing multiplayer, launcher and engine. No rewrites or competing systems.
  Each change: a reason, a compatibility check, a measured or tested benefit. Ask m3ll0w before replacing a subsystem.
- **Never publish.** No GitHub Releases, tags or pushes to `main` without m3ll0w's yes and an exact summary of what
  changed. Work on your own branch and open a pull request.
- **Test before you claim.** Run the tests (below); say plainly what was not tested (anything in the game needs
  someone playing it: a person or Claude, scripted test runs included; see the workspace's docs/TESTING_IN_GAME.md). Never invent numbers.
- **No game files** in the repo, zips or messages. **No NVIDIA DLLs or the DLSS 5 model** in a zip: the launcher
  downloads the model. Check a license before copying code (this project is GPL-3.0-or-later).
- **Never change Windows security settings** (VBS, Memory Integrity, Defender) or make permanent system changes on
  anyone's PC without asking.
- **Public name is m3ll0w** only. No real names, emails or private details in commits, docs or release notes.
- **Players' installs and saves are never touched**: test in a copy of the install.
- Commit often with clear messages; save a feature request word for word in `docs/` before building it.

## Build and test (Windows, Rust stable from `rust-toolchain.toml`, Visual Studio Build Tools)

```bash
# Launcher tests (from launcher/ in this repo); skip the two that need a real legacy cache
cargo test --release --locked -p larp-launcher -p larp-ui -- --skip legacy_cache::tests::root_link --skip legacy_cache::tests::top_level
# Launcher screens without a game: renders 12 PNGs + smoke.txt (renderer) + cut.txt (cut-off texts, should be empty)
target/release/larp-launcher.exe --gui-smoke <out-dir>
# Engine crates
cargo test --release --locked -p larp-gpu --lib     # 10 tests fail on 1.1 and 1.2 alike (pre-existing, not yours)
cargo test --release --locked -p larp-hle --lib -- gameinput::
# Engine release build (fat LTO, takes ~7 min at 4 jobs)
cargo build --profile dist -p larp
```

Multiplayer (from the workspace, with `mod/` cloned inside it): `cargo test --release --locked -p vimp-server -p
vimp-proto -p vimp-netbench` in `mod/`; the C++ client: `tools/m1_build_client.ps1 -Jobs 2` (67 test programs); the
network tests `tools/m0_net_tests.sh`; the network bench `vimp-netbench --phase0 --profile bad --players 16` (see
`mod/docs/NETBENCH.md`). The workspace's `START_HERE.md` is m3ll0w's own running handover: read its "Resume here".

## How m3ll0w's Claude works (match it)

- Claude Code with Opus as the default model; it implements, tests and documents itself.
- Long builds run in the background and are watched; heavy work never runs while someone is playing (check for
  `larp.exe` first).
- Before a release: all tests, a launcher smoke render, the zip checked, the update tested on a copy of an install.
- Handover kept current: when you stop, write where you are and what's next at the top of your branch's notes, so
  the next session (yours or m3ll0w's) continues without asking.
