@echo off
rem Reads everything the receiver tells over the network into one JSON file
rem in the current folder. Double-click, or: denon_scan.bat 192.168.1.50
setlocal
set "DENON_SCAN_HOST=%~1"
if not defined DENON_SCAN_HOST set /p "DENON_SCAN_HOST=IP address of the receiver: "
rem The address reaches PowerShell as environment, never as source text.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0denon_scan.ps1"
set "SCAN_STATUS=%errorlevel%"
pause
exit /b %SCAN_STATUS%
