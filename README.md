# EZ VI

**EZ VI** (by **Official Eazy**) is a Windows Direct3D 12 Xbox-to-PC translation runtime built with dual engines for maximum performance and hardware compatibility.

---

## Repository Layout

- `engine-primary/` — **Primary Engine** (`ez-runtime.exe`, default on NVIDIA RTX; bundled DLSS `310.9.16.0`, FidelityFX FSR `4.1.2` / `4.0.2`, custom compute shader replacements, and Radeon glass-prepass bypass)
- `engine-compat/` — **Compatibility Mode** (`ez-compat.exe`, fallback and Radeon path; driver/heap profile integration, unaligned raw descriptor handling, port/submit guards, texture residency tuning, and shader skip lists)

---

## GPU Support

- **NVIDIA RTX:** DLSS Super Resolution + 2x DLSS Frame Generation on RTX 40+ (`>= 8 GB` VRAM), plus NVAPI driver/heap profile support.
- **AMD Radeon:** FidelityFX FSR upscaling across all VRAM tiers, 2x FSR Frame Generation on `>= 8 GB` VRAM, unaligned raw descriptor support, and `EZ_AMD_GLASS_PREPASS=0` bypass.

---

## AMD Radeon Profiling (Contributors)
If a Radeon GPU hits a bottleneck on a specific pass:
1. Capture a frame in **Radeon GPU Profiler (RGP)** (`GPUOpen-Tools/radeon_gpu_profiler`).
2. Identify the stalling compute shader hash.
3. Add the hash to the shader skip list or drop an RDNA-tuned DXIL replacement into `bin/shader-replace`.

---

## Building from Source

```powershell
# Primary Engine
cargo build --release --locked -p ez-runtime --manifest-path engine-primary/Cargo.toml

# Compatibility Mode
cargo build --release --locked -p ez-compat --manifest-path engine-compat/Cargo.toml
```
