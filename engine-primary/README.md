# EZ VI — Primary D3D12 Runtime (`ez-runtime`)

Official **Eazy / EZ VI** native Windows D3D12 compatibility runtime (`ez-runtime.exe`) for running Xbox Series X/S title files (`game_scarlett_master.exe`) natively on Windows.

**This repository contains no game files, code, or assets.** You must supply your own legal copy of the game. EZ VI is not affiliated with or endorsed by the game's developer or publisher.

---

## Quick Start

1. **Supply your unpacked game folder** containing `game_scarlett_master.exe` and `.rpf` archives.
2. **NVIDIA GPUs — Set the shader heap once** (from an **Administrator PowerShell**):
   ```powershell
   & "E:\EZ-VI\engine-primary\bin\ez-runtime.exe" nv-profile --mb 2048
   ```
   *(Use `--mb 1024` on 8 GB VRAM cards.)*
3. **Launch** via **EZ VI Launcher**, [launch-sixm.bat](file:///E:/EZ-VI/launch-sixm.bat), or directly:
   ```powershell
   & "E:\EZ-VI\engine-primary\bin\ez-runtime.exe" run "<GAME_DIR>\game_scarlett_master.exe" --execute --console series-x
   ```

---

## Documentation

| Guide | What It Covers |
|---|---|
| **[Setup & Quick Start](docs/setup-and-quickstart.md)** | Folder layout, `nv-profile`, VRAM presets (`series-s` / `series-x`), saves |
| **[Troubleshooting & Exit Codes](docs/troubleshooting-and-crashes.md)** | Crash codes, GPU heap limits, driver timeouts |
| **[Controls & Input](docs/controls-and-input.md)** | Raw Input KB+M, DualSense/DS4/Xbox pads, `controls.ini`, `mods\` |
| **[CLI & Environment Variables](docs/environment-variables.md)** | `ez-runtime.exe` flags and `EZ_*` switches |

---

## Credits

### Official Eazy / Cold Project VI (Original Work & Maintainers)
- **Official Eazy (`eazyleaks-cyber`)** — Founded as **Cold Project VI**, evolved into **EZ VI**: dual-engine architecture (`engine-primary` + `engine-compat`), custom `ez-runtime` + `shader-replace` DXIL builds, **EZ VI Launcher**, **EZ-VI-Site**, **SixM** multiplayer (`sixm-proto`, `sixm-server`, `sixm_client`), and live hardware integration/testing.

### Upstream Community Attribution
EZ VI also incorporates and builds upon open-source research from:

- **[VIctory](https://github.com/Marvisak/VIctory)** — original Xbox Series compatibility layer foundation.
- **[larp](https://github.com/larpcity/larp)** (`larpcity/larp` / `gamingwithhomie/larp`) & **[larp-dilih](https://github.com/RicerBoy/DropItLikeItsHot)** — community D3D12, shader translation, DirectStorage, DLSS, and audio fixes (including `#722`, `#2231`, `#2537`, `f867ab9`).
- **[larp-amd](https://github.com/iceboerg00/larp-amd)** (`iceboerg00/larp-amd`) — shadow-ray `SHIFT_STRUCTURE`, `Rule::LanePairs` 16x16 tiled shadow fix, `R32_UINT` classifier fixes, and DPI scaling fixes.
- **[Darner](https://github.com/tyr0nsur/Darner)** — world-map mouse hooks and input refinements.
- **[ReVictory-RDNA3](https://github.com/VGLALALA/ReVictory-RDNA3)** — RDNA3 compatibility and workflow research.
