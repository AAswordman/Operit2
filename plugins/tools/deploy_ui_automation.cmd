@echo off
setlocal
"%~dp0..\..\.venv\Scripts\python.exe" "%~dp0sync_plugin_packages.py" --package automatic_ui_base --android %*
set "result=%errorlevel%"
if not "%result%"=="0" pause
exit /b %result%
