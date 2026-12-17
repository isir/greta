@echo off
rem Launches Greta (Modular) with a configuration.
rem
rem   run <alias>       configuration bin\Configurations\Minimal\<alias>.xml
rem                     (e.g. run minimal-visual, run minimal-headless)
rem   run <file.xml>    any configuration, path relative to bin\ or absolute
rem   run               lists the aliases
rem
rem Java: %JAVA_HOME%\bin\java.exe if JAVA_HOME is set, otherwise java from the PATH.
rem       Greta targets JDK 8.
rem uv (needed by AzureTTS, which runs its Python worker with uv): must be on the PATH.
setlocal EnableExtensions

set "BIN=%~dp0bin"
set "MINIMAL=%BIN%\Configurations\Minimal"

if "%~1"=="" goto usage

rem --- resolve the configuration (alias, or path relative to bin\, or absolute) ---
set "CONFIG="
if exist "%MINIMAL%\%~1.xml" set "CONFIG=%MINIMAL%\%~1.xml"
if not defined CONFIG if exist "%BIN%\%~1" set "CONFIG=%BIN%\%~1"
if not defined CONFIG if exist "%~f1" set "CONFIG=%~f1"
if not defined CONFIG (
    echo Unknown configuration: %~1
    echo.
    goto usage
)

rem --- Java ---
set "JAVA=java"
if defined JAVA_HOME set "JAVA=%JAVA_HOME%\bin\java.exe"
"%JAVA%" -version 2>&1 | findstr /r /c:"version .1\.8\." >nul
if errorlevel 1 (
    echo Warning: Greta targets JDK 8. Java in use:
    "%JAVA%" -version 2>&1 | findstr /i "version"
    echo Point JAVA_HOME to a JDK 8 ^(see BUILD.md^).
    echo.
)

rem --- uv (AzureTTS) ---
where uv >nul 2>&1
if errorlevel 1 (
    echo Warning: uv not found on the PATH ^(AzureTTS will not work^). See BUILD.md.
    echo.
)

rem --- Modular.jar compiled? ---
if not exist "%BIN%\Modular.jar" (
    echo bin\Modular.jar is missing: compile first with  ant -f build-all.xml
    exit /b 1
)

echo Configuration: %CONFIG%
cd /d "%BIN%"
"%JAVA%" -Dfile.encoding=UTF-8 -jar Modular.jar "%CONFIG%"
exit /b %errorlevel%

:usage
echo Usage: run ^<alias^> ^| run ^<config.xml^>
echo.
echo Available aliases:
for %%F in ("%MINIMAL%\*.xml") do echo   %%~nF
exit /b 1
