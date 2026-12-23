# m3ll0w's Better Larp

A modified version of [Larp More Better](https://github.com/larp-more-better/larp-more-better) 0.8.1, a Windows compatibility runtime for Xbox Series (GDK) titles, with its own **m3ll0w's Better Larp Launcher**.

> **Status: early.** It is a complete, standalone build: engine, launcher and runtimes in one folder. You do not need Larp More Better installed.

**No game files are included.** You need your own legally owned copy of the title. This is an unofficial fan project, not affiliated with or endorsed by Rockstar Games, Take-Two or the Larp More Better team.

## What is different

- **A new launcher in 2.0.** Clear glass over the picture, everything in seven tabs, each preset explained with the one that fits your PC marked, and a short explanation when you rest on a setting. Mouse, keyboard or controller. The in-game menu (F2, F10 or Start + Select) looks and works the same way.
- **Multiplayer** with friends, by a short join code.
- **Better ray tracing** as one switch on every preset: cleaner reflections on RTX cards, from 8 GB on.
- **Update and roll back in the launcher.** The Versions page lists every release. The last three versions you replace stay on your PC, so going back works offline. Downloads are checked by SHA-256 before anything changes.
- **Your files stay yours.** Switching versions leaves saves, `lmb.toml`, and mods you added, edited or removed as they are.
- **Frame generation is off in every preset**, in the launcher and in the F10 menu. The goal is a steady 30 really rendered frames per second on 8 GB cards. You can still turn it on.
- **Fixes described in the official hotfix notes, written again here** because that source was not published: video memory filling up on smaller cards, flickering sand, "Match monitor" using 4K, the XeSS frame generation setting, and L3 + R3 blocking the special ability.
- **Nothing to add by hand.** DLSS (upscaling, ray reconstruction, frame generation), Reflex, FSR and XeSS with frame generation are in the download, and frame warp is built into the engine. RTX 20 and 30 cards need a mod for DLSS frame generation: the launcher downloads it when you turn that on, from [its author](https://github.com/dashdogy/MFG-Unlocker). Mods go in `bin\mods`.
- **Your own look.** Swap the files in the `artwork` folder: `launcher_hero.png` (or `.jpg`) fills the background and `icon.ico` is used for the desktop shortcut. Pictures in `artwork\slides` take turns behind the launcher.

## Install

1. Download `Better-Larp-<version>.zip` from [Releases](https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp/releases).
2. Extract it into a new, empty folder.
3. Run `Better-Larp-Launcher.exe`, choose the folder of your own copy of the title and press Play.

F9 shows the FPS counter, F10 opens the settings. Later versions install from the Versions tab.

## Build it yourself

Windows 10 or 11, Visual Studio 2022 Build Tools with C++, the Windows SDK and Rust (the version is pinned in `rust-toolchain.toml`).

```powershell
git clone -c core.autocrlf=false https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp
cd m3ll0ws-Better-Larp\launcher
cargo test --locked --release --workspace
cargo build --locked --release -p larp-launcher
cd ..
cargo build --locked --profile dist -p larp
```

Keep `core.autocrlf=false`: converted line endings break the signed files.

## Credits and licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Nearly all of this is the work of the Larp More Better and larp-frontier authors: see [CREDITS.md](CREDITS.md) and the [original README](docs/LARP_MORE_BETTER_README.md).
