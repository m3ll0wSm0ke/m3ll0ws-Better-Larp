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

## DLSS preset change without a frame reset (proposed, finding F1)
Files: `crates/larp-gpu/src/dlss.rs` (`set_sr_preset`).
Why: F1, 30 s at 1-5 fps after stepping the preset in F10 on an 8 GB card.
Hypothesis: the feature is already made again when the preset differs, so the title's full frame reset (all render
targets, 744 MB) is not needed for a preset change.
Baseline: S1, one uncontrolled event. Needs G1 three times first.
Status: proposed; not built.
