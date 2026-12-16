@echo off
setlocal EnableExtensions

set "APP_DIR=%~dp0"
set "APP_EXE=%APP_DIR%scpice-app.exe"
set "REG_KEY=HKCU\Software\Microsoft\Windows\CurrentVersion\Run"
set "REG_NAME=ScpiceAutoUpdate"

if /I "%~1"=="remove" goto :uninstall
if /I "%~1"=="uninstall" goto :uninstall
if /I "%~1"=="--remove" goto :uninstall

set "REG_STATUS=BELUM TERPASANG"
reg query "%REG_KEY%" /v "%REG_NAME%" >nul 2>&1
if not errorlevel 1 set "REG_STATUS=SUDAH TERPASANG"

set "WATCH_STATUS=TIDAK BERJALAN"
powershell -NoProfile -NonInteractive -Command "$p = Get-CimInstance Win32_Process -Filter \"Name='scpice-app.exe'\" -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -like '*--watch*' }; if ($p) { exit 0 } else { exit 1 }" >nul 2>&1
if not errorlevel 1 set "WATCH_STATUS=BERJALAN"

cls
echo ==========================================
echo   scpice Auto-Update (Registry)
echo ==========================================
echo Status Registry : %REG_STATUS%
echo Status Watcher  : %WATCH_STATUS%
echo.
echo [1] Install / Perbarui Auto-Update ke Registry
echo [2] Uninstall Auto-Update dari Registry
echo.
choice /C 12 /N /M "Pilih opsi (1/2): "
if errorlevel 2 goto :uninstall
if errorlevel 1 goto :install
exit /b 0

:install
if not exist "%APP_EXE%" (
    call :popup "scpice Auto-Update" "File scpice-app.exe tidak ditemukan di folder yang sama dengan auto_update.bat." "Error"
    exit /b 1
)

reg add "%REG_KEY%" /v "%REG_NAME%" /t REG_SZ /d "\"%APP_EXE%\" --watch" /f >nul 2>&1
if errorlevel 1 (
    call :popup "scpice Auto-Update" "Gagal memasang auto-update ke Registry." "Error"
    exit /b 1
)

start "" "%APP_EXE%" --watch
call :popup "scpice Auto-Update" "Perubahan berhasil diaplikasikan. Auto-update scpice telah dipasang ke Registry dan watcher sedang berjalan." "Information"
exit /b 0

:uninstall
reg delete "%REG_KEY%" /v "%REG_NAME%" /f >nul 2>&1
powershell -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process -Filter \"Name='scpice-app.exe'\" -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -like '*--watch*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }" >nul 2>&1
call :popup "scpice Auto-Update" "Perubahan berhasil diaplikasikan. Auto-update scpice telah dihapus dari Registry." "Information"
exit /b 0

:popup
set "POP_TITLE=%~1"
set "POP_MSG=%~2"
set "POP_ICON=%~3"
powershell -NoProfile -NonInteractive -WindowStyle Hidden -Command "Add-Type -AssemblyName System.Windows.Forms; [void][System.Windows.Forms.MessageBox]::Show($env:POP_MSG, $env:POP_TITLE, [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::%POP_ICON%, [System.Windows.Forms.MessageBoxDefaultButton]::Button1, [System.Windows.Forms.MessageBoxOptions]::DefaultDesktopOnly)"
exit /b 0
