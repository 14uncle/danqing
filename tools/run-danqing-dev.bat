@echo off
rem @author 十四叔
rem @date 2026/12/08
rem
rem 丹青框架 showcase 本机启动器 —— 替代 RustRover 的 debug 启动。
rem
rem 用法（双击，或在任意目录 cmd 里调用）：
rem     tools\run-danqing-dev.bat                      debug 构建后拉起 danqing-showcase（默认）
rem     tools\run-danqing-dev.bat release              release 构建后拉起
rem     tools\run-danqing-dev.bat minimal              指定其它 example（minimal / mem_probe / rasterize_logo）
rem     tools\run-danqing-dev.bat release minimal      release 构建指定 example
rem
rem 为什么要有它：
rem   1) showcase 用相对路径读 assets\ 与 target\tmp，必须在仓库根启动；
rem   2) cargo 只认「当前目录向上找 Cargo.toml」，从农场根跑会直接报错；
rem   3) rustup 目录 override 按 CWD 生效 —— 这里统一 cd 到仓库根。
rem
rem 注意：example 的 windows_subsystem 只在 release 生效 —— debug 构建保留控制台，
rem       env_logger 输出直接可见，适合验收时看日志。

chcp 65001 >nul
setlocal

rem 解析参数：release 是开关，其余任何参数视为 example target 名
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

rem 切到仓库根（本脚本在 tools\ 下）
cd /d "%~dp0.."

echo [run-dev] cargo build %BUILD_ARGS% --example %EXAMPLE%
cargo build %BUILD_ARGS% --example %EXAMPLE%
if errorlevel 1 (
    echo.
    echo [run-dev] 构建失败，未启动。
    pause
    exit /b 1
)

set "EXE=%CD%\target\%TARGET%\examples\%EXAMPLE%.exe"
if not exist "%EXE%" (
    echo [run-dev] 找不到 %EXE%
    pause
    exit /b 1
)

echo [run-dev] 启动 %EXE%
start "" "%EXE%"
