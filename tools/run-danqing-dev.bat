@echo off
rem @author ShiSiShu
rem @date 2026/12/08
rem
rem Danqing framework showcase launcher - replaces RustRover's debug run.
rem
rem Usage (double-click, or call from any cmd directory):
rem     tools\run-danqing-dev.bat                 build debug, launch danqing-showcase (default)
rem     tools\run-danqing-dev.bat release         build release, launch
rem     tools\run-danqing-dev.bat minimal         run another example (minimal / mem_probe / rasterize_logo)
rem     tools\run-danqing-dev.bat release minimal build release for the given example
rem
rem Why this script exists:
rem   1) showcase reads assets\ and target\tmp via relative paths, so CWD must be the repo root;
rem   2) cargo resolves Cargo.toml from the current directory upward; running from the farm
rem      root fails outright;
rem   3) the rustup directory override applies per working directory - cd to repo root here.
rem
rem ENCODING: THIS FILE MUST STAY PURE ASCII. cmd.exe parses .bat lines with the system
rem code page (936 here); UTF-8 Chinese in a .bat corrupts line parsing - rem lines get
rem executed as commands and fragments show up as "not recognized" errors (2026-12-08).
rem chcp 65001 inside the file does NOT affect the parser. Do not reintroduce Chinese here.
rem
rem Note: examples use windows_subsystem only in release - the debug build keeps its
rem console, so env_logger output is visible while testing.

setlocal

rem Args: "release" is a switch; anything else is an example target name.
set "RAW_EXAMPLE=%~1"
if /i "%~1"=="release" set "RAW_EXAMPLE=%~2"
if /i "%~1"=="debug" set "RAW_EXAMPLE=%~2"
set "EXAMPLE=danqing-showcase"
if not "%RAW_EXAMPLE%"=="" set "EXAMPLE=%RAW_EXAMPLE%"

set "TARGET=debug"
set "BUILD_ARGS="
if /i "%~1"=="release" (
    set "TARGET=release"
    set "BUILD_ARGS=--release"
)

rem Switch to the repo root (this script lives in tools\).
cd /d "%~dp0.."

rem Pin the farm's windows-gnu toolchain explicitly (2026-12-15): an inherited
rem RUSTUP_TOOLCHAIN (IDE) or a worktree without a rustup directory override
rem otherwise falls back to the msvc default, which fails with "link.exe not
rem found" on this machine (no Visual Studio Build Tools installed).
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu"

echo [run-dev] cargo build %BUILD_ARGS% --example %EXAMPLE%
cargo build %BUILD_ARGS% --example %EXAMPLE%
if errorlevel 1 (
    echo.
    echo [run-dev] build failed, not launched.
    pause
    exit /b 1
)

set "EXE=%CD%\target\%TARGET%\examples\%EXAMPLE%.exe"
if not exist "%EXE%" (
    echo [run-dev] executable not found: %EXE%
    pause
    exit /b 1
)

echo [run-dev] launching %EXE%
start "" "%EXE%"
