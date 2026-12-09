@echo off
rem Build the Bruno desktop app for Windows x64 - no PowerShell required.
rem Usage:   build-windows.bat [target]
rem          build-windows.bat -v [target]   (show every rustc invocation)

setlocal enabledelayedexpansion
set "VERBOSE="
set "TARGET="
:parse
if "%~1"=="" goto run
if /i "%~1"=="-v" (
    set "VERBOSE=-v"
) else (
    set "TARGET=%~1"
)
shift
goto parse
:run
if "%TARGET%"=="" set "TARGET=x86_64-pc-windows-msvc"

rem Root = the folder containing this script.
set "ROOT=%~dp0"
cd /d "%ROOT%"

echo [1/3] Compiling: cargo build --release %VERBOSE% -p bruno-gui --target %TARGET%
echo ---------------------------------------------------------------
cargo build --release %VERBOSE% -p bruno-gui --target %TARGET%
if %errorlevel% neq 0 (
    echo.
    echo [build] FAILED with exit code %errorlevel%
    exit /b %errorlevel%
)

echo ---------------------------------------------------------------
echo [2/3] Packaging: copy bruno.exe into dist\
if not exist "dist" mkdir "dist"
set "OUT=%ROOT%target\%TARGET%\release"
if not exist "%OUT%\bruno.exe" (
    echo Missing build artifact: %OUT%\bruno.exe
    exit /b 1
)
copy /Y "%OUT%\bruno.exe" "%ROOT%dist\bruno.exe" > nul
echo Copied %OUT%\bruno.exe -^> %ROOT%dist\bruno.exe

echo ---------------------------------------------------------------
echo [3/3] Artifacts written to %ROOT%dist
dir "%ROOT%dist\*.exe" | findstr /i "bruno"
endlocal