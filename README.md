# m3ll0w's Better Larp

A modified version of [Larp More Better](https://github.com/larp-more-better/larp-more-better) 0.7.0, a Windows compatibility runtime for Xbox Series (GDK) titles, with its own **m3ll0w's Better Larp Launcher**.

> **Status: work in progress.** The launcher works. The full build (engine, launcher and everything else in one download) is not released yet.

**No game files are included.** You need your own legally owned copy of the title. This is an unofficial fan project, not affiliated with or endorsed by Rockstar Games, Take-Two or the Larp More Better team.

## What is different

- **Update and roll back in the launcher.** The Versions page lists every release. The last three versions you replace stay on your PC, so going back works offline. Downloads are checked by SHA-256 before anything changes.
- **Your files stay yours.** Switching versions leaves saves, `lmb.toml`, and mods you added, edited or removed as they are.
- **Frame generation is off in every preset**, in the launcher and in the F10 menu. The goal is a steady 30 really rendered frames per second on 8 GB cards. You can still turn it on.
- **New look.** The download comes with a background, title and desktop icon in its `artwork` folder. Swap in your own: `launcher_hero.png` (or `.jpg`) fills the background, `logo.png` is the title and `icon.ico` is used for the desktop shortcut. The GTA VI cover art and logo belong to Rockstar Games; they are not part of this source code or its licence.

## Try the launcher

Download the launcher preview from [Releases](https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp/releases), and extract it into a **copy** of a Larp More Better 0.7.0 folder. It replaces `larp-launcher.exe`.

## Build it yourself

Windows 10 or 11, Visual Studio 2022 Build Tools with C++, the Windows SDK and Rust (the version is pinned in `rust-toolchain.toml`).

```powershell
git clone -c core.autocrlf=false https://github.com/m3ll0wSm0ke/m3ll0ws-Better-Larp
cd m3ll0ws-Better-Larp\launcher
cargo test --locked --release --workspace
cargo build --locked --release -p larp-launcher
```

Keep `core.autocrlf=false`: converted line endings break the signed files.

## Credits and licence

GPL-3.0-or-later, see [LICENSE](LICENSE). Nearly all of this is the work of the Larp More Better and larp-frontier authors: see [CREDITS.md](CREDITS.md) and the [original README](docs/LARP_MORE_BETTER_README.md).
