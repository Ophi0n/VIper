@echo off
setlocal
set "VIPER_PERFORMANCE=heap-pass,tex-ahead,gpu-upload"
call "%~dp0series-s.cmd" %*
