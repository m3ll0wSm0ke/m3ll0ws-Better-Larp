# MangoMenu in Better Larp

am-not-a-dog asked for MangoMenu (by Lorkydey, MIT, F11) to ship with Better Larp. Its pages then also show inside
M3LL0W'S BETTER LARP MENU (multiplayer PR #3, `client/mango.h`). This file is the release step; nothing here is
built by the repo's own tools.

## Source

- Fork: https://github.com/am-not-a-dog/MangoMenu, branch `larp-bridge`, commit `129c335`. This is Lorkydey's
  MangoMenu 1.1.0-beta.24 plus the bridge: `include/larp_menu.h`, `src/larp_bridge.inc`, and a test in `tests/menu.cpp`.
- The bridge exports `larp_menu_abi`, `larp_menu_read`, `larp_menu_send` and `larp_menu_hold`. Everything else is
  Lorkydey's, unchanged.

## Build

On Windows, with Visual Studio 2022 Build Tools (C++):

```powershell
git clone -b larp-bridge https://github.com/am-not-a-dog/MangoMenu
cd MangoMenu
git checkout 129c335
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

`build.ps1` runs MangoMenu's offline tests (they must print `PASS larp bridge: ...` under all three hosts). It then
writes `out\MangoMenu-1.1.0-beta.24-win64.zip` and its `.sha256`.

## What goes in the release

From the zip's `mods\` folder, into the release's mods folder:
- `MangoMenu.asi`;
- the `MangoMenu\` folder (settings, themes, objects).

Also:
- MangoMenu's `LICENSE` and `NOTICE.md`, beside the other third-party licences;
- a line in `CREDITS.md` (below).

## For m3ll0w to decide

1. **ViceHook.** MangoMenu ships its own `ViceHook.dll`, and its 3D previews read through it. The multiplayer client
   ships one too.
   - In a session, the session program keeps a ViceHook from the player's mods only when it also serves VI:MP
     (`sessionmods::hook_serves`). Otherwise it sets it aside for that game, and Mango's previews may not work there.
   - Which ViceHook goes in the release: Mango's (if it serves VI:MP), VI:MP's, or both in their own folders.
2. **Which mods folder.** `bin\mods` (the player's own mods, kept in sessions) or `mods`.
3. **Updates.** Pin a new commit of the fork when Lorkydey releases a new beta. The bridge has to be merged again.
   Lorkydey could also be asked to take the bridge upstream.

Not tested: MangoMenu in the game with Better Larp. Only its offline tests and the one menu's preview scenes ran.

## Credit text (for `packaging/frontier-launcher/THIRD-PARTY.txt` once it ships)

```text
MangoMenu (https://github.com/Lorkydey/MangoMenu), MIT License, Copyright (c) Lorkydey and the MangoMenu contributors:
the F11 menu in mods\MangoMenu.asi, built from https://github.com/am-not-a-dog/MangoMenu (commit 129c335), which adds
a bridge (include/larp_menu.h) so its pages also show in M3LL0W'S BETTER LARP MENU.
```
