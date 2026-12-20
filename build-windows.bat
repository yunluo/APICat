@echo off
rem Build the APICat desktop app for Windows x64 - no PowerShell required.
rem Usage:   build-windows.bat [target]
rem          build-windows.bat -v [target]   (show every rustc invocation)
rem With no target, the build runs for the host triple directly, and the
rem artifact is copied to dist\APICat.exe, the only delivery path.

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

rem Root = the folder containing this script.
set "ROOT=%~dp0"
cd /d "%ROOT%"

if "%TARGET%"=="" (
    echo [1/3] Compiling: cargo build --release %VERBOSE% -p apicat-gui
    echo ---------------------------------------------------------------
    cargo build --release %VERBOSE% -p apicat-gui
) else (
    echo [1/3] Compiling: cargo build --release %VERBOSE% -p apicat-gui --target %TARGET%
    echo ---------------------------------------------------------------
    cargo build --release %VERBOSE% -p apicat-gui --target %TARGET%
)
if %errorlevel% neq 0 (
    echo.
    echo [build] FAILED with exit code %errorlevel%
    exit /b %errorlevel%
)

echo ---------------------------------------------------------------
echo [2/3] Packaging: copy the binary into dist\ as APICat.exe
if not exist "dist" mkdir "dist"
if "%TARGET%"=="" (
    set "OUT=%ROOT%target\release"
) else (
    set "OUT=%ROOT%target\%TARGET%\release"
)
if not exist "%OUT%\apicat.exe" (
    echo Missing build artifact: %OUT%\apicat.exe
    exit /b 1
)
rem The filesystem keeps the old lowercase name on a plain copy, so delete first.
del /q "%ROOT%dist\APICat.exe" 2> nul
copy /Y "%OUT%\apicat.exe" "%ROOT%dist\APICat.exe" > nul
echo Copied %OUT%\apicat.exe -^> %ROOT%dist\APICat.exe

echo ---------------------------------------------------------------
echo [3/3] Artifacts written to %ROOT%dist
dir "%ROOT%dist\*.exe" | findstr /i "apicat"
endlocal
pause