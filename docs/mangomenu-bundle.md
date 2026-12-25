# MangoMenu in Better Larp

**Up to 2.0.7 only.** Since 2.0.8 Better Larp has a menu of its own (the MB LARP menu) and MangoMenu is no longer in it.
This page stays for whoever builds an older version.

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

## The character creator half (am-not-a-dog, 2026-12-23)

The in-game character creator (multiplayer `client/creator.h`, `ui_creator.h`) draws and takes the input in the client;
its game side (camera, dots, saved looks, face mesh, uploaded characters) lives in MangoMenu. That half is the patch
`menu/character-creator.patch` on the multiplayer repo's branch `am-not-a-dog-menu-creator-source` (source only, not
merged). It goes on the same fork commit:

```powershell
git checkout 129c335
git apply --index <multiplayer>\menu\character-creator.patch
powershell -ExecutionPolicy Bypass -File .\build.ps1    # a checkout without an out folder
```

**Licence: this changes what the release is.** Parts of the patch are GPL-3.0-or-later (named in its `THIRD_PARTY.md`),
so a `MangoMenu.asi` built with it is GPL-3.0-or-later as a whole. The release then has to:
- carry the GPL text beside `MangoMenu.asi`, and the patch's `THIRD_PARTY.md`;
- offer that build's complete source: the fork commit plus `character-creator.patch` (a zip next to the release, or a
  public link that stays up);
- keep the credit **KLVS and Z-ROX**, Modmee visible (it is in the creator's "My characters" tab: do not remove it).

The launcher, the engine and the multiplayer client are GPL-3.0-or-later already, on their own (forks of Larp More
Better / larp-frontier and of VI:MP), so the creator changes nothing for them: their sources are offered as before
(the public launcher tag, `multiplayer\source`). They reach MangoMenu only through exported functions declared in MIT
headers (`larp_creator.h`, `larp_look.h`). The release files for the creator: workspace
`docs/CREATOR_RELEASE_LICENCE_2026-12-24.md`.

Controllers: nothing in the patch reads the pad. The client does (`creator.h`): B back, LB/RB tabs, X undo, Y view,
d-pad and left stick choose and change, A press, right stick turn; with a PlayStation pad the help line says Cross,
Circle, Square, Triangle, L1, R1 (engine export `LarpPadKind`).

Not tested: the creator in the game (am-not-a-dog's note), MangoMenu with the patch built on this PC.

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
