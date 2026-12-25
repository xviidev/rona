@echo off
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-windows.ps1" %*
if errorlevel 1 (
    echo.
    echo [ERROR] Build Evetry Studio gagal. Periksa pesan error di atas.
    pause
    exit /b 1
)
echo.
pause
