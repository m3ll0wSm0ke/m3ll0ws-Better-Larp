# larp-more-better v0.6.3

General-purpose Windows x64 compatibility and translation runtime for Xbox Series (GDK) titles.

[Download for Windows x64](https://github.com/larp-more-better/larp-more-better/releases/download/v0.6.3/larp-more-better-v0.6.3-universal.zip) | [Release notes](https://git.gtahub.st/larp-more-better/larp-more-better/releases/tag/v0.6.3) | [GitHub mirror](https://github.com/larp-more-better/larp-more-better/releases/tag/v0.6.3) | [GPL-3.0 corresponding source](https://git.gtahub.st/larp-more-better/larp-more-better/archive/v0.6.3.zip) | [Credits and build lineage](CREDITS.md)

> **No proprietary title files or copyrighted game assets are included.** You must supply your own legally owned Xbox Series (GDK) title directory.

## Upgrading from v0.6.0, v0.6.1 or v0.6.2

**Extract v0.6.3 into a fresh folder or delete your old `bin\shader-replace\` folder.** v0.6.3 ships no `bin\shader-replace\` folder and translates every shader natively. If you extract over an older install, the old folder stays behind and its `.dxil` files keep loading, overriding the native v0.6.3 shaders and holding back native v0.6 RT/GI performance. After extracting into a fresh folder, copy your `data\` saves, `game-dir.txt`, `options.ini`, `bindings.ini` and `env.ini` from the old install. An old `options.ini` that says `shader_replace = on` or `auto` is fine: with no `bin\shader-replace\` folder, both use native translation.

**v0.6.3 rebuilds the shader cache once.** It keeps the `cache-v06` folder, but the native shader compiler changed, so the first launch recompiles shaders into it.

## Upgrading from v0.5.x

**v0.6.x uses a new shader cache.** Extract it into a fresh folder and copy your `data\` saves, `game-dir.txt`, `options.ini`, `bindings.ini` and `env.ini` from the old install. Skip `cache-w5-experimental\`. Its shader files are incompatible. The first launch builds `cache-v06` in `%LOCALAPPDATA%\larp-epoch3-frontier\cache-v06\` or in the install folder under `<install>\cache-v06\`. The parallel precompiler saves shader data to four packfiles named `shaders.data`, `shaders.index`, `blobs.data` and `blobs.index`. After checking your saves and settings, you can use **Help & Tools** in Desktop Launcher to remove the old shader cache.

## What's new in v0.6.3

- **RTX 20, 30 and 40-series black sky bars and black blotches fixed natively.** The fault was in the native translation of `CS_SortRayTiles` (`a1bf269d5b19f025`), a ray-tile radix sort and of its sibling radix sort (`b1317a69b11072be`). The histogram scan that follows each lane-divergent list loop now goes through shared memory instead of wave operations, so it gives the same result whether or not the lanes have reconverged. Each list loop's iteration limit now leaves through the loop's own exit instead of ending the shader early. Group-indexed shared-memory accesses past the program's allocation now follow the console GPU's rule: reads give 0 and writes are dropped, so they no longer touch the translator's own scratch memory.
- **Frame generation flicker safety.** Three barrier and heap shortcuts are now off by default: `LARP_HEAP_PASS_CLAIM`, `LARP_DEEP_BARRIERS` and `LARP_COPY_BATCH_BARRIERS`. The engine uses the conservative D3D12 barriers and refreshes the descriptor heap one frame at a time, which guards against the tree and barrier flicker some players saw with frame generation on. `launcher.cmd`, Desktop Launcher and the engine itself now share these defaults.
- **No more `bin\shader-replace\`.** The v0.5.3 shader pack is gone from the package. Every shader is translated natively, so skies and the world render cleanly on RTX 20, 30 and 40-series cards, the native v0.6 ray-traced lighting and GI programs (including `ScreenProbes_TraceRays`) run at their native v0.6 speed instead of their older pack versions and the download is smaller. `options.ini` ships with `shader_replace = auto`, which uses native translation while `bin\shader-replace\` is absent and still loads `.dxil` files you add there yourself.
- **One-time shader cache rebuild.** The native shader compiler changed, so the first launch recompiles shaders into `cache-v06` once.

Thanks to **zecadinha** and **skodar** for helping track down and verify the RTX 40-series shader issue.

## What's new in v0.6.2

- **Controller menu chord off by default.** Start and Select now reach the game at once, with no wait. To open the menu from a controller again, turn on **Controller Menu Chord** in F10 > **Controls**. Start+Select then opens it, with a short wait on each press. F10 always opens it.
- **Native shader compiler fixes.** The four tiled shadow classifier programs now add up only live lanes and read packed tile flags as 32-bit values. Compute groups that run as a single wave on NVIDIA now wait at the merge point after shared-memory writes, so later reads see those writes. Where the bundled v0.5.3 pack had its own hand-fixed version of a program, that version was used while the pack was on. The first launch rebuilt `cache-v06` once.
- **`shader_replace` defaults to `auto`.** In both Desktop Launcher and `launcher.cmd`, `auto` loads `bin\shader-replace\` whenever that folder holds `.dxil` files and otherwise translates natively. `on` and `off` work as before and an explicit `LARP_SHADER_REPLACE` in `env.ini` still wins.
- **Tiled shadows switch.** `LARP_TILED_SHADOWS=stripped` in `env.ini` strips the 12 tiled shadow programs. The v0.5.3 pack replaced one of them and the pack's version won while the pack was on. Without the switch, hosts other than native Windows NVIDIA (for example NVIDIA under Wine or Proton) take the same tiled shadow path as v0.6.0 again. v0.6.1 had moved them to the stripped forms.

## What's new in v0.6.1

- **F10 Quick Side Panel and HUD.** The F10 panel and the in-game HUD draw again when frames go through a dedicated present queue and on 10-bit (HDR10) displays. Menu navigation wraps from the last row to the first and back.
- **Performance HUD.** The HUD now defaults to **Compact** in the top-left corner. It shows the presented FPS including generated frames, the frame generator actually running (DLSS, XeSS, Skodar or FSR), 1% LOW and CPU frame time in ms. Press **F9** to cycle the HUD and **Shift+F9** for the classic detailed counter.
- **Tree tessellation off by default.** `tree_tessellation_enabled = default` now means off, so trees stay untessellated unless you set it to `on`. The PS5 Pro and High End PC presets and the Desktop Launcher's built-in presets set `tree_tessellation_enabled = off`. Tessellated trees could flicker and add heavy GPU load. Turn it back on in F10 if you want it. The change applies after a restart.
- **Tiled shadows switch.** `LARP_TILED_SHADOWS=stripped` in `env.ini` now strips the tiled shadow programs as intended.
- **Bundled shader pack.** v0.6.1 and v0.6.2 shipped the v0.5.3 shader pack in `bin\shader-replace\` (291 files), on by default. v0.6.3 removes it.

## First install

Extract into a new folder and open `larp-launcher.exe`. Select your legally owned Xbox Series (GDK) title directory (containing `MicrosoftGame.config` or the title executable). Choose **PS5 Pro** (or another hardware profile) and click **Play**. PS5 Pro starts at your monitor's native resolution with uncapped FPS and DLSS Ray Reconstruction on Balanced. Press **F10** for the live-only Quick Side Panel or **Shift+F10** for the Classic Menu. Press **Ctrl+F12** in-game to save a privacy-scrubbed local bug repro bundle. **Performance > Memory mode** offers **Auto** and **Low RAM**. You can also configure and launch with `launcher.cmd`.

## What's new in v0.6.0

- **Native shader translation and memory.** Every shader can translate natively. Four precompile workers can each run four compiler threads. Shaders use a compact cache pack and lower memory overhead, saving roughly 1.2 GB of VRAM in testing. 8 GB and 10 GB GPUs move from a 2,880 MiB streaming cap up to 4,000 MiB (keeping Series S at its full 3,977 MiB native pool) with the WDDM spill guard active across 7 to 17 GiB cards to prevent late textures and shadow dropouts. Low-memory tuning adjusts automatically on supported systems.
- **Mirrors and portal reflections.** Fixed black planar and interior mirrors by restoring shader constant bindings across split lighting passes and guarding missing reflection inputs (#22). Experimental ray tracing stays strictly opt-in and off by default even in recommended top-end PC settings so interior mirrors do not over-brighten.
- **Intel hybrid CPUs and pacing.** Switched Intel hybrid CPUs to free core placement (`LARP_CORES=free`) by default to improve frame pacing and keep vertex skinning clean. Set `LARP_CORES=tiers` to opt into three-tier placement. Particle and visibility shader fixes also resolve stretched geometry artifacts (#67, #88).
- **Graphics and stability.** Runtime now rides out WDDM driver paging stalls with bounded watchdog heartbeats and immediate spill trims. It logs readable corrupted-archive errors on resource fixup misses and safely returns empty instead of trapping on title pool exhaustion. Late-paging textures recover by retrying bindless descriptor publication and invalidating staged SRVs. DLAA texture mip-bias is capped no sharper than Quality to prevent dirty/shimmering textures at ultrawide and native resolutions (#46). DLSS Frame Generation receives accurate HDR10 color metadata. Ray Reconstruction uses separate configuration state from Super Resolution with improved hit-distance inputs. Fixed submerged-volume and terrain column flicker (#90) and missing directional sun shadows in four-way lighting (#125). Bounded texture paging waits under heavy VRAM pressure (#120, #128) and deferred WDDM spill trimming to fix a mip-drain deadlock (#128, #130). Whole-refresh VSync pacing supports 30 FPS at 60 Hz (#133). Fixed half-resolution UI draws (#122) and 16-bit typed shader buffer reads (#100).
- **Desktop Launcher and ultrawide.** Added native `5120x2160` ultrawide support across Desktop Launcher, F10, settings, HUD staging and cutscene letterbox removal (#124). Hover feedback is immediate, settings include plain-language descriptions and **Niche Options** is searchable. The PS5 Pro setting previously labeled **Ray tracing Off** now reads **RT denoiser tuning** with **Default (stock)** selected. Monitor-native and uncapped preset defaults remain editable in F10 (#45, #124). Built-in RTX 40 unlock enables 3x to 6x DLSS Multi Frame Generation by default (#101). MFG Unlocker detects `bin\winmm.dll` and preserves selected 3x through 6x modes. XeSS Frame Generation controls appear when the required Intel libraries are installed (#127). Multi-adapter systems query Streamline on the high-performance GPU with kernel HAGS detection (#112). A Windows Developer Mode notice surfaces when frame generation is enabled.
- **Input, bug bundles and compatibility.** Press **Ctrl+F12** in-game to write a local privacy-scrubbed bug repro bundle (screenshot, location, latest committed save with companion saves, configs and logs). Mixed input defaults to on. Button icons follow keyboard, Xbox or PlayStation input live (#66). PlayStation controllers keep slots and resume after reconnects (#83). USB DualSense plays Pad-group sounds through its speaker (#132). Vehicle actions bound to the handbrake key work at the wheel (#114). TrueKeys detection has a bounded startup window (#117), F10 reliably disables mouse and keyboard passthrough (#86) and digital-only gamepads support partial trigger pressure (#79). Added vehicle pedal binding aliases (#77), fixed input profile fallback (#95) and improved save discovery and one-pass import from legacy external installations (#113). The plugin loader skips macOS `._*` sidecar files.

## Graphics and launcher settings

- **NVIDIA drivers.** Use a current driver. Older versions can cause crashes, DLSS or Frame Generation errors and visual artifacts.
- **Reflex 2 Frame Warp** is experimental and off by default. To test it on supported hardware, choose DLSS Frame Generation at 3x or 4x, enable Reflex 2 Frame Warp on the NVIDIA tab and restart. It can cause stutters, visual artifacts or crashes.
- **DLSS 5** is experimental and can cause visual artifacts, stutters or crashes.
- **Experimental ray tracing** is opt-in and off by default (including in recommended top-end PC settings) because it can over-brighten some interior mirrors.

Preset shortcuts apply their preset on first launch, when you switch presets or when the preset file changes. Repeat launches with the same preset preserve your F10 edits.

The launcher selects `bin\larp-znver5.exe` on AMD Zen 5 and `bin\larp.exe` on other supported x86-64-v3 CPUs. To select a binary manually, set `LARP_CPU_VARIANT = znver5` or `LARP_CPU_VARIANT = x86-64-v3` in `env.ini`.

## Integrity and credits

larp-frontier is the base repository for larp-more-better and was built by CuddlyBlanket (https://git.gtahub.st/cuddlyblanket/larp-frontier) under GPL-3.0-or-later.

This is the source tree for the engine, with the specific commit e605cbd and the larp-launcher source as well.

[CREDITS.md](CREDITS.md) contains some information about larp-frontier and its base commit as well as some commands to reproduce the engine and the launcher.

Each windows archive has some text files with it as well such as BUILD.txt and SHA256SUMS.txt. There are also some other files related to licensing and a release notes file. See [LICENSE](LICENSE), [THIRD-PARTY.txt](packaging/frontier-launcher/THIRD-PARTY.txt) and [docs/releases.md](docs/releases.md).

Full engine source is at the repository root (`Cargo.toml`, `crates/`, `apps/`) and the Desktop Launcher (`larp-launcher.exe`) source is in [`launcher/`](launcher/).
