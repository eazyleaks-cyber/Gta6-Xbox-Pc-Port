@echo off
setlocal EnableExtensions DisableDelayedExpansion
if not "%~1"=="" if /i not "%~1"=="pareto-residency" (
  echo Usage: Play-VIctory.cmd pareto-residency 1>&2
  exit /b 2
)
if not defined EZ_COMPAT_GAME_DIR set "EZ_COMPAT_GAME_DIR=%~dp0..\GTA6.Xbox.v1.0.2.1"
if not exist "%EZ_COMPAT_GAME_DIR%\game_scarlett_master.exe" (
  echo Set EZ_COMPAT_GAME_DIR to the folder of your own legally obtained copy, containing game_scarlett_master.exe. 1>&2
  exit /b 2
)
set "runner=%~dp0victory-3d-rtx-pareto-residency.exe"
if not exist "%runner%" set "runner=%~dp0target\release\ez-compat.exe"
if not exist "%runner%" (
  echo Extract the Windows release or run cargo build --release --locked -p ez-compat. 1>&2
  exit /b 2
)
if not defined EZ_COMPAT_AMBIENT_AIR set "EZ_COMPAT_AMBIENT_AIR=1.5"
if not defined EZ_COMPAT_CACHE_DIR set "EZ_COMPAT_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not defined EZ_COMPAT_TEXTURE_NO_WAIT set "EZ_COMPAT_TEXTURE_NO_WAIT=1"
if not defined EZ_COMPAT_RELAY set "EZ_COMPAT_RELAY=2"
if not defined EZ_COMPAT_WIDE_BACK set "EZ_COMPAT_WIDE_BACK=1"
if not defined EZ_COMPAT_CARD_REHASH_RUNS set "EZ_COMPAT_CARD_REHASH_RUNS=1"
if not defined EZ_COMPAT_JOIN_COPIES set "EZ_COMPAT_JOIN_COPIES=1"
if not defined EZ_COMPAT_INDIRECT_WINDOW set "EZ_COMPAT_INDIRECT_WINDOW=1"
if not defined EZ_COMPAT_RELAY_COPY set "EZ_COMPAT_RELAY_COPY=1"
if not defined EZ_COMPAT_CARD_STEPS set "EZ_COMPAT_CARD_STEPS=2"
if not defined EZ_COMPAT_INDIRECT_BATCH set "EZ_COMPAT_INDIRECT_BATCH=2"
if not defined EZ_COMPAT_MAP_THREADS set "EZ_COMPAT_MAP_THREADS=1"
if not defined EZ_COMPAT_CARD_AWAKE set "EZ_COMPAT_CARD_AWAKE=1"
if not defined EZ_COMPAT_SHOW_AFTER set "EZ_COMPAT_SHOW_AFTER=1"
if not defined EZ_COMPAT_AMBIENT set "EZ_COMPAT_AMBIENT=0.8"
if not defined EZ_COMPAT_THIN set "EZ_COMPAT_THIN=1"
if not defined EZ_COMPAT_JOIN_PARTS set "EZ_COMPAT_JOIN_PARTS=8"
if not defined EZ_COMPAT_UPLOAD_AHEAD set "EZ_COMPAT_UPLOAD_AHEAD=1"
if not defined EZ_COMPAT_LEVELS_ON_DEMAND set "EZ_COMPAT_LEVELS_ON_DEMAND=1"
if not defined EZ_COMPAT_CARD_BUFFERS_MIN_KB set "EZ_COMPAT_CARD_BUFFERS_MIN_KB=64"
if not defined EZ_COMPAT_LOG if not defined RUST_LOG set "EZ_COMPAT_LOG=warn"
"%runner%" run "%EZ_COMPAT_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
exit /b %errorlevel%
