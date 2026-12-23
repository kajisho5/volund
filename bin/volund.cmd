@echo off
setlocal
where py >nul 2>nul || (
  echo volund: Python 3.11 or newer is required: https://www.python.org/downloads/ 1>&2
  exit /b 3
)
py -3 "%~dp0volund" %*
exit /b %errorlevel%
