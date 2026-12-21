# Better Larp 1.3: optimization changelog

Every change that is meant to make the game faster or steadier. One entry each, written when it is made and completed
when it is measured. An entry without an after-change measurement is not an improvement yet.

Template:

```
## <short name> (<branch / PR>)
Files: ...
Why (finding): ...
Hypothesis: ...
Baseline: <session, scenario, settings, numbers>
After: <same scenario and settings, numbers>
Visual comparison: ...
Regressions checked: ...
Undo: <setting, env value or revert commit>
Status: proposed | built | measured | merged | dropped (why)
```

## Measurement tools (am-not-a-dog-1.3)
Files: `tools/perf/capture.ps1`, `tools/perf/summarize.ps1`.
Why: the 1.3 prompt asks for repeatable captures; the game already logs frame lines every 5 s, but nothing lined them up
with the PC's state or listed the events in each window.
Effect on the game: none (they read only). `LARP_CARD_CLOCK` / `LARP_CARD_TIMES` in `env.ini` add GPU timestamps.
Undo: delete the scripts; remove the two lines from `env.ini`.
Status: built; run on session S1.

## DLSS preset change without a frame reset (am-not-a-dog-1.3-residency, finding F1)
Files: `crates/larp-gpu/src/dlss.rs` (`set_sr_preset`, test), `crates/larp-ingame-ui/src/settings.rs` (the row says Now).
Why: F1, 30 s at 1-5 fps after stepping the preset in F10 on an 8 GB card.
Hypothesis: the feature is already made again when the preset differs, so the title's full frame reset (all render
targets, 744 MB) is not needed for a preset change.
Evidence in the code: the evaluate already compares the feature's preset with the one asked (`matches_feature`) and
makes it again when they differ, and the Ray Reconstruction preset (`ask_rr_preset`) already changes live this way.
Baseline: S1, one uncontrolled event (30 s at 1-5 fps).
After: not measured. Needs a person to step the preset in F10 three times (G1) on the 8 GB card.
Regressions checked: larp-gpu preset tests and larp-ingame-ui tests pass. One larp-hle test fails
(`unified_boot_and_sheet_use_the_same_choices_despite_legacy_files`, case cold-streamline-on), the same on main
without this change.
Undo: revert the commit.
Status: built. Asked for by am-not-a-dog ("create lighter path"). Needs m3ll0w to merge.

## Residency priorities on by default from 7 GiB (am-not-a-dog-1.3-residency)
Files: `crates/larp-gpu/src/residency.rs` (`decide`, tests).
Why (finding): F5. When the card is over budget, the game sticks at 2-7 fps.
Hypothesis: when the card is short of memory, tagging render targets as Critical and UAVs as Elevated lets WDDM evict
the right memory, so the game recovers instead of staying stuck.
Baseline: S2-S4, priorities off (auto, which was off under 10 GiB). Over-budget cases stayed stuck.
After: S5, priorities forced on (`LARP_RESIDENCY_PRIORITY=1`), same card and scenarios. 7 of 8 over-budget cases
recovered within about 10 s of targets-replaced; one stayed stuck (DLAA + RR). Normal play was the same (3-7k draws
29.5 vs 29.7 fps).
Visual comparison: no change (priorities only decide what stays in memory).
Regressions checked: residency unit tests (20 pass). Cards of 6 GiB and less are not measured, so they keep WDDM's
default (auto stays off under 7 GiB).
Undo: `LARP_RESIDENCY_PRIORITY = "0"` in lmb.toml `[overrides]`, or revert the commit.
Status: built. Asked for by am-not-a-dog ("make default ON"). Needs m3ll0w to merge.

## Card memory reservation (am-not-a-dog-1.3-residency, finding F5)
Files: `crates/larp-gpu/src/reserve.rs` (new), `host.rs` (`set_video_memory_reservation`), `cardmem.rs` (calls it from
the memory look), `lib.rs`.
Why (finding): F5. Stuck at 2-7 fps after going over budget, even with memory back under budget. The resources read
every frame are likely left in the PC's memory.
Hypothesis: `IDXGIAdapter3::SetVideoMemoryReservation` tells Windows how much card memory the game needs. Windows
should then move less of it out, and bring it back first. This is am-not-a-dog's "allow memory swap", done without
`Evict`. Evict needs every queue idle, the engine has no such point, and evicting memory still in use would remove the
device (crash).
How: once a second at most, reserve what the game uses on the card, at most `AvailableForReservation`, in 128 MB steps.
Auto from 7 GiB, as the residency priorities; `LARP_VRAM_RESERVE` = `0`, `1` or `auto`.
Baseline: S4 and S5 stuck cases (above).
After: not measured. Needs the S5 steps again (Quality, DLAA, back) on the 8 GB card, and normal play.
Regressions checked: its own tests (3 pass). The larp-gpu lib suite has the same failures as on main (12 GPU and texture
alias tests; `uber_predicate` and the readback canary pass or fail by run). Not checked: the desktop and other programs
while the game holds the reservation (Windows bounds it with `AvailableForReservation`).
Undo: `LARP_VRAM_RESERVE = "0"` in lmb.toml `[overrides]`, or revert the commit.
Status: built, not measured. Asked for by am-not-a-dog ("allow memory swap"). Needs a measured run and m3ll0w to merge.
