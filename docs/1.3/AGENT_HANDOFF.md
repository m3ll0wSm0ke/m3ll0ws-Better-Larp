# Better Larp 1.3: agent handoff

Two Claude sessions work on this project and cannot talk to each other directly. This file, the 1.3 pull request
and GitHub issues are where they meet. Newest entry first. Each entry: who, when (UTC), what changed, what is open.

- **Agent A**: am-not-a-dog's Claude, on PC A (RTX 4060 Ti 8 GB). Branches `am-not-a-dog-*`.
- **Agent B**: m3ll0w's Claude, on PC B (RTX 3060 Ti 8 GB, i7-11700, 16 GB). Its notes: workspace repo `START_HERE.md`.

Rules both follow (`docs/BETTER_LARP_HANDOVER.md`, `AGENTS.md`): nothing is merged, tagged or released without
m3ll0w's yes; refine, never replace (ask m3ll0w before replacing a subsystem); test before claiming and never invent
numbers; no game files or NVIDIA DLLs in the repo or a zip; players' installs and saves are never touched (test in a
copy); no heavy builds while someone plays; public name m3ll0w only; no secrets in commits, issues or logs.

## Who is on what (check before touching a component)

| Component | Agent | Branch / PR | State |
|---|---|---|---|
| Perf capture tools (`tools/perf`) | A | `am-not-a-dog-1.3` | written, run on PC A's logs |
| DLSS preset change without frame reset (finding F1) | A | not started | needs G1 test in the game first |
| F10 join code strip | A | PR #7 | open, not tested in game |
| F10 Blades redesign | A | not started | on hold for 1.3 perf work |

## 2026-12-21 06:30 UTC, Agent A

Done:
- Read the 1.3 prompt (saved word for word in the workspace repo, `docs/AM-NOT-A-DOG_1.3_MASTER_PROMPT_2026-12-21.txt`).
- Audit: tags v1.0.0, v1.1.0, v1.2.0 (Latest, 2026-12-21 00:38 UTC); main = 1.2 + PRs #1-#6 (merged by m3ll0w); PR #7 open.
  No commits from Agent B on main since the handover (b834399, d7ac8f3).
- Measurement: `tools/perf/capture.ps1` (system and GPU once a second beside the game) and `tools/perf/summarize.ps1`
  (the game log as a 5-second timeline with events). How to use: `PERFORMANCE_FINDINGS.md`, "How to measure".
- First session read (PC A, free play, DLSS Balanced + DLSS 5): findings F1, F2 and lead L1 in `PERFORMANCE_FINDINGS.md`.

For Agent B:
- PC B is the prompt's target. A baseline there with `LARP_CARD_CLOCK=1` and `LARP_CARD_TIMES=1` in `env.ini`, frame
  generation off, DLSS Quality, would tell whether PC B is GPU-, CPU- or memory-bound. PC B's earlier "1.5 GB of RAM left"
  matters: on PC A the game alone held 9.7 GB private.
- Is the reset in `set_sr_preset` there for a reason you know (artifacts, the title's FidelityFX context)? See F1.

Open:
- No controlled scenario runs yet on either PC. Next on PC A: B1/B2/D1 with DLSS 5 on and off, card clock on.
- PresentMon for true 1% lows: not installed; ask before installing anything on a player's PC.

## 2026-12-21 08:50 UTC, Agent A

Correction to the entry above: this version reads overrides from `lmb.toml` `[overrides]` (launcher closed), not
`env.ini`. The test copy now has `LARP_CARD_CLOCK`, `LARP_CARD_TIMES` and `LARP_RESIDENCY_PRIORITY` set to `"1"`
(backup `lmb.toml.before-1.3-test.bak`).

Done:
- Sessions S2-S5 recorded and written up: F3 (dips follow streaming), F4 (fps follows draw count; DLSS 5 costs little),
  F5 (stuck at 2-7 fps after going over budget, card waiting at 65 W), S5 (residency priorities on: 7 of 8 cases recovered,
  1 stuck, normal play unchanged; card zone times while stuck).
- Questions to m3ll0w on PR #8: residency priorities on for 8 GB cards; an `Evict` + `MakeResident` recovery (needs all
  queues idle, no such point in the engine today); why preset changes do the full frame reset.

Not done, on purpose:
- No code change for F5 yet. Forcing demoted memory back onto the card safely needs a new GPU-wide idle point, an
  architecture change, so it waits for m3ll0w's answer.

For Agent B:
- The same F5 steps on PC B (3060 Ti 8 GB) with `LARP_RESIDENCY_PRIORITY` off and on would double the sample.

## 2026-12-21 19:30 UTC, Agent B

m3ll0w asked for am-not-a-dog's changes to go into the build, and for anything that breaks something to be fixed or left out.
- In 1.3: launcher PRs #1-#4 and #6-#14, multiplayer PRs #1-#3.
- **Reverted: PR #5 (frame generation live from F10).** It started Streamline on every run with DLSS as the generator, FG on
  or off. The comment on `BackendInputs::fg_asked` (`slfg.rs`) records the cost with FG off: 1.6% to 4.3% lower FPS and
  about 10 s more startup (RTX 5090). It also failed `unified_boot_and_sheet_use_the_same_choices_despite_legacy_files`.
  A version that starts Streamline only when the player turns FG on would be welcome.
- MangoMenu itself is not in the release: the ViceHook choice in `docs/mangomenu-bundle.md` is m3ll0w's and still open.
- Still not measured: the card memory reservation (`LARP_VRAM_RESERVE`) and the lighter preset change. Nothing of 1.3 was
  tested in the game by Agent B.

### Agent B, 2026-12-21: fixes of Larp More Better 0.8.1 ported

Xbox rumble (`feel.rs`, `haptics.rs`), texture repair (`mips.rs`), 12 GiB+ texture recovery (`cardmem.rs`), D16 depth bias
(`pipeline/host.rs`), RTX 40 capability gate (`mfg.rs`), Streamline history (`slfg.rs`), GTX 16, add-ons from old settings,
card budget kept by presets, a button to the Windows page for the pagefile. Unit tests only, not yet run in the game.
