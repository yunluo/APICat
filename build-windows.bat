@echo off
rem Build the Bruno desktop app for Windows x64 - no PowerShell required.
rem Usage: build-windows.bat [target]   (default: x86_64-pc-windows-msvc)

setlocal
set "TARGET=%~1"
if "%TARGET%"=="" set "TARGET=x86_64-pc-windows-msvc"

rem Root = the folder containing this script.
set "ROOT=%~dp0"
cd /d "%ROOT%"

echo Building Bruno for %TARGET% (release)...
cargo build --release -p bruno-gui --target %TARGET%
if %errorlevel% neq 0 (
    echo.
    echo Build failed.
    exit /b %errorlevel%
)

if not exist "dist" mkdir "dist"
set "OUT=%ROOT%target\%TARGET%\release"
if not exist "%OUT%\bruno.exe" (
    echo Missing build artifact: %OUT%\bruno.exe
    exit /b 1
)
copy /Y "%OUT%\bruno.exe" "%ROOT%dist\bruno.exe" > nul

echo.
echo Artifacts written to %ROOT%dist
dir "%ROOT%dist\*.exe" | findstr /i "bruno"
endlocal