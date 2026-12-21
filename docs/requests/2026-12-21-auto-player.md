# Request: skip the start screen (am-not-a-dog, 2026-12-21)

Saved word for word before building:

> Can you make it so the game skips the screen where it waits for account or player to be pressed and juat instantly goes into player option

> Skip the menu after loading pipelines that ask for either account or player when loading into server

> This is someone elses screenshot of the menu im talking about it happens on single and multiplayer game launches  I want it to auto press player (typically A) or skip this screen all together

The screen: plain grey, "ACCOUNT PICKER (Y)  PLAYER (A)" in the bottom right corner, after the pipeline counter.

Built: `crates/larp-hle/src/modules/gameinput/engage.rs` (`LARP_AUTO_PLAYER`).
