# EZ VI

**EZ VI** (by **Official Eazy**) is a Windows D3D12 translation runtime, desktop launcher, and embedded dashboard shell built to run the Xbox build on PC with hardware-aware presets, save management, and modern upscaling and frame generation.

---

## Features

### Dual-Engine Architecture
- **Primary Engine (Default on NVIDIA RTX)** — High-throughput D3D12 runtime bundled with DLSS (`310.9.16.0`), FidelityFX FSR (`4.1.2` / `4.0.2`), custom compute shader replacements, and Radeon glass-prepass bypass support.
- **Compatibility Mode (Fallback & Radeon Path)** — Broad-compatibility D3D12 runtime featuring driver/heap profile integration, unaligned raw descriptor handling, port/submit guards, texture residency tuning, and shader skip lists.

### EZ VI Launcher
- **Auto Hardware Presets** — Detects GPU vendor, VRAM tier (`<= 4 GB` up to `20+ GB`), system RAM, and display resolution to configure console profile, resolution scale, shadow/texture budgets, LOD scale, upscaler, and frame generation automatically.
- **NVIDIA & AMD Upscaling / Frame Generation**
  - **NVIDIA RTX:** DLSS Super Resolution + 2x DLSS Frame Generation on RTX 40+ (`>= 8 GB` VRAM).
  - **AMD Radeon:** FidelityFX FSR upscaling across all VRAM tiers + 2x FSR Frame Generation on `>= 8 GB` VRAM.
- **Save Manager** — Built-in `Saves` tab for one-click backup and restore of local save slots.
- **1-Click `2 GB Heap` Pill** — Applies the driver/heap profile directly from the launcher status bar.
- **Embedded Dashboard Mode** — Supports `--direct --parent-hwnd --bottom-inset` for seamless hosting inside the Xbox 360 dashboard shell.

---

## AMD Radeon Profiling (Contributors)
If a Radeon GPU hits a bottleneck on a specific pass:
1. Capture a frame in **Radeon GPU Profiler (RGP)** (`GPUOpen-Tools/radeon_gpu_profiler`).
2. Identify the stalling compute shader hash.
3. Add the hash to the shader skip list or drop an RDNA-tuned DXIL replacement into `bin/shader-replace`.

---

## Building & Signing

```powershell
# Launcher syntax check & portable package
node --check main.js
npx electron-builder --win portable dir --config.directories.output=dist-build

# Authenticode self-signing (generates/uses ezvi-codesign.cer)
npm run sign
```

To trust the self-signed certificate locally, run as Administrator:
```powershell
Import-Certificate -FilePath .\ezvi-codesign.cer -CertStoreLocation Cert:\LocalMachine\Root
```
