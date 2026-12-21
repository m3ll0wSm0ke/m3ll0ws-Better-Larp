# Better Larp 1.3 roadmap

Goal (1.3 prompt): at least 30 rendered fps in demanding scenes wherever achievable, no recurring drops into the
mid-20s, steady frame pacing, no memory stutter, no loss of Series S quality, DLSS Quality kept, frame generation off
for every measurement. Published only with m3ll0w's yes.

## Already in main since 1.2 (merged by m3ll0w)
- #1 Latency mode row (Off / Reflex / Reflex + Boost / Frame Warp).
- #2 Updates no longer fail when a launcher or the server is still open.
- #3 The NVIDIA shader heap button says why it does nothing.
- #4 DLSS 5 no longer blocks renaming files (settings were lost on every restart).
- #5 Frame generation turns on live from F10.
- #6 DLSS 5 is made only with room for it and let go before the card is full.

## Open pull requests
- #7 Multiplayer join code at the top of F10 (not tested in game).

## Planned for 1.3
| Item | Owner | State |
|---|---|---|
| Baselines on PC A and PC B (scenario matrix, card clock on, FG off, DLSS Quality) | A, B | PC A: one free-play session read |
| F1: DLSS preset change without a frame reset | A | proposed |
| L1: DLSS 5 cost on 8 GB cards; decide the default or the advice | A | lead only |
| System RAM: 9.7 GB private for the game on a 16 GB PC; find what holds it | open | not started |
| True 1% lows (PresentMon) | open | ask before installing |
| m3ll0w's open items: SUN_RR / raw reflections port, benchmark route, police P1-P4 | B | from the handover |

## Release criteria (from the prompt, section 11)
- [ ] Launcher builds; runtime builds; automated tests pass (larp-gpu has 10 failures that were there in 1.1 and 1.2; none new)
- [ ] Install test on a copy; update test 1.2 -> 1.3 on a copy; rollback test; SHA-256 checked
- [ ] Settings and saves preserved
- [ ] DLSS Quality works; frame generation off by default
- [ ] Scenario matrix run before and after on at least one PC, results in PERFORMANCE_FINDINGS.md
- [ ] Every change in OPTIMIZATION_CHANGELOG.md with before/after
- [ ] Release notes and CHANGELOG
- [ ] m3ll0w's yes to publish
