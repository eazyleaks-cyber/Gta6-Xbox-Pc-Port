# Starts the title on an NVIDIA card with the Series S settings measured on an RTX 5070 (about 18-22 fps, no device loss).
#   scripts\play-nvidia.ps1 -Exe <path of your own copy's executable>
# -NoSmoothMotion  run target\<build>\ez-compat.exe itself. By default a copy named victory_sm.exe is started instead,
#                  so a Smooth Motion profile set for that exe in the NVIDIA App applies every time.
# -SeriesX         the Series X profile instead (slower: about 7 fps at half scale)
# -Quality         fewer stretched/jumping bodies and less rainbow skin, at about 13 fps instead of about 20
# -RayTracing      keep the title's ray-tracing passes (off by default: see below)
# -Build           target\diag (the default, the build all measurements are of) or target\release
#                  (the release build ignores the ray-tracing skip list: EZ_COMPAT_SKIP_PIPELINES is a diagnostics switch)
# -More            other settings: -More @{EZ_COMPAT_PANEL='1'}
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$NoSmoothMotion,
    [switch]$SeriesX,
    [switch]$Quality,
    [switch]$RayTracing,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$settings = @{
    # This fork's play set (scripts\play.ps1, not -Safe): the speed set.
    EZ_COMPAT_TEXTURE_NO_WAIT = '1'; EZ_COMPAT_RELAY = '2'; EZ_COMPAT_CARD_STEPS = '2'
    EZ_COMPAT_WIDE_BACK = '1'; EZ_COMPAT_CARD_REHASH_RUNS = '1'
    EZ_COMPAT_JOIN_COPIES = '1'; EZ_COMPAT_INDIRECT_WINDOW = '1'; EZ_COMPAT_RELAY_COPY = '1'
    EZ_COMPAT_INDIRECT_BATCH = '2'; EZ_COMPAT_MAP_THREADS = '1'; EZ_COMPAT_TITLE_PRIORITIES = '0'; EZ_COMPAT_CARD_AWAKE = '1'
    EZ_COMPAT_SHOW_AFTER = '1'; EZ_COMPAT_AMBIENT = '0.8'; EZ_COMPAT_D3D12_DRED = 'light'; EZ_COMPAT_SKIP_PIPELINES = 'none'
    EZ_COMPAT_THIN = '1'; EZ_COMPAT_JOIN_PARTS = '8'; EZ_COMPAT_UPLOAD_AHEAD = '1'
    # Cheap picture fixes, on in both sets:
    # - Overbright views: without rays the light probes keep the sky's light indoors. The fog is bounded by 1.5 times
    #   the light around, and what the title left by 2 times the estimate (was 4; ambient.rs).
    EZ_COMPAT_AMBIENT_AIR = '1.5'; EZ_COMPAT_AMBIENT_MOST = '2'
    # - Black blobs: a NaN a shader writes is made 0 before blur and the temporal upscaler spread it (emit/lower.rs).
    EZ_COMPAT_NAN_SCRUB = '1'
    # Wait for new shaders rather than skip their draws (a hitch the first time a place is seen). Each pipeline is
    # waited for at most once (EZ_COMPAT_PIPELINE_WAIT_ONCE, on by default): one that takes longer no longer stops the
    # picture in every frame it is in view (pipeline/make.rs).
    EZ_COMPAT_PIPELINE_WAIT_MS = '10000'
    # NVIDIA caps the shader-visible view heap at 1,000,000: without more dynamic slots thousands of draws a frame
    # are dropped (descriptor/host.rs dynamic_slots).
    EZ_COMPAT_DYNAMIC_SLOTS = '524288'
    # Half render scale with the title's own upscaler (Series S needs it with a scale below 1; ez-compat-loader hooks.rs).
    EZ_COMPAT_RENDER_SCALE = '0.5'; EZ_COMPAT_OWN_UPSCALER = '1'
    # Ray walks end at the root while the structure builder is off (emit/intersect.rs).
    EZ_COMPAT_BVH_MISS = '1'
    # Memory compares on the card instead of the CPU: 11 -> about 22 fps on Series S.
    EZ_COMPAT_CARD_BUFFERS_MIN_MB = '1'; EZ_COMPAT_CARD_BUFFERS_MB = '1536'
    # Series S presents the interface as a second plane: laid over the game (compose.rs), else black before gameplay.
    EZ_COMPAT_COMPOSE = '1'
}
# Ray tracing mostly off. The structure builder cannot run on NVIDIA (its 64-lane programs are refused; upstream
# Marvisak/VIctory pull request 2311), so every ray misses, and the passes that turn misses into light made rooms go
# white depending on the view angle. rt_off_hashes.txt lists the 1,000 CS_RaytracingResolve and 34 traced-shadow
# shaders, which are skipped. The screen-probe and visibility traces keep running: skipping those too left their
# outputs as garbage (rainbow glitter everywhere).
$rtList = Join-Path $PSScriptRoot 'rt_off_hashes.txt'
if (-not $RayTracing -and (Test-Path $rtList)) {
    $settings.EZ_COMPAT_SKIP_PIPELINES = (Get-Content $rtList -Raw).Trim()
}
if ($Quality) {
    # Stretched/jumping bodies: relay stage 1 and no card steps (avatarmanz/VIctory-7900XTX issue 13,
    # fxceless/victory-fork issue 89). Rainbow skin: texture refreshes wait for the runtime's remapping.
    # Costs about 7 fps (the submitting thread waits about 30 ms a frame for the card).
    $settings.EZ_COMPAT_RELAY = '1'; $settings.EZ_COMPAT_CARD_STEPS = '0'; $settings.EZ_COMPAT_TEXTURE_NO_WAIT = '0'
}
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

$victory = Join-Path $PSScriptRoot "..\target\$Build\ez-compat.exe"
if (-not (Test-Path $victory)) { Write-Host "No $victory. Build it first (README.md)."; return }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; return }
if (-not $NoSmoothMotion) {
    # A copy under the name the NVIDIA App's Smooth Motion profile is set for, refreshed when the build changes.
    $sm = Join-Path (Split-Path $victory) 'victory_sm.exe'
    if (-not (Test-Path $sm) -or (Get-Item $sm).LastWriteTime -lt (Get-Item $victory).LastWriteTime) {
        Copy-Item $victory $sm -Force
    }
    $victory = $sm
}
# (Other settings left over in this window go; where your files are stays.)
$paths = 'EZ_COMPAT_CONFIG', 'EZ_COMPAT_GAME_DIR', 'EZ_COMPAT_CACHE_DIR', 'EZ_COMPAT_DATA_DIR'
Get-ChildItem Env:EZ_COMPAT_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
$runArgs = @('run', $Exe, '--execute')
if (-not $SeriesX) { $runArgs += @('--console', 'series-s') }
Push-Location (Join-Path $PSScriptRoot '..')   # victory.toml is looked for here
try { & $victory @runArgs } finally { Pop-Location }
