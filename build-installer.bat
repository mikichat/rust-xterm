@echo off
rem Builds the release exe and the Windows installer, and can publish both to GitHub.
rem
rem   build-installer.bat                 build with the version of the latest GitHub release
rem   build-installer.bat 0.2.0           build as 0.2.0 (use this for a new release)
rem   build-installer.bat publish         build, then create GitHub release v<version> with both files
rem   build-installer.bat 0.2.0 publish   same, with an explicit version
rem
rem Output in dist\:
rem   SimpleXterm-<version>-setup-x64.exe     installer (Inno Setup)
rem   SimpleXterm-<version>-portable-x64.exe  plain exe, no install needed
rem
rem Needs Rust (MSVC) and Inno Setup 6 (winget install JRSoftware.InnoSetup).
rem publish also needs the GitHub CLI (winget install GitHub.cli) and gh auth login.
setlocal
cd /d "%~dp0"

rem Name of the published files; installer\shellstation.iss uses the same name.
set "OUTNAME=SimpleXterm"

set "NEWVER="
set "PUBLISH="
:parse_args
if "%~1"=="" goto args_done
if /i "%~1"=="publish" (set "PUBLISH=1") else (set "NEWVER=%~1")
shift
goto parse_args
:args_done

rem Accept "v0.2.0" as well as "0.2.0" (version numbers never contain a letter v).
if defined NEWVER set "NEWVER=%NEWVER:v=%"

rem Version: command line argument first, then the newest GitHub release, then Cargo.toml.
set "NEWVER_SRC=command line"
if defined NEWVER goto have_version

set "GHTAG="
where gh >nul 2>&1 && for /f "delims=" %%T in ('gh release view --json tagName --jq .tagName 2^>nul') do set "GHTAG=%%T"
if defined GHTAG (
  set "NEWVER=%GHTAG:v=%"
)
if defined NEWVER (
  set "NEWVER_SRC=latest GitHub release"
  goto have_version
)

rem Fall back to the first 'version = "x.y.z"' line in Cargo.toml ([package] section).
rem Splitting on "=" and space leaves "0.1.0" in token 2; %%~V strips the quotes.
for /f "tokens=2 delims== " %%V in ('findstr /b /c:"version" Cargo.toml') do if not defined NEWVER set "NEWVER=%%~V"
if not defined NEWVER set "NEWVER=0.1.0"
set "NEWVER_SRC=Cargo.toml"

:have_version
set "VERSION=%NEWVER%"
echo Version: %VERSION%  (from %NEWVER_SRC%)

if not defined PUBLISH goto preflight_done
echo Checking the GitHub publish requirements...

where gh >nul 2>&1
if errorlevel 1 (
  echo [ERROR] GitHub CLI ^(gh^) not found. Install: winget install GitHub.cli
  exit /b 1
)
gh auth status >nul 2>&1
if errorlevel 1 (
  echo [ERROR] gh is not logged in. Run: gh auth login
  exit /b 1
)
gh release view "v%VERSION%" >nul 2>&1
if not errorlevel 1 (
  echo [ERROR] GitHub release v%VERSION% already exists. Pass a new version: build-installer.bat 0.2.0 publish
  exit /b 1
)
set "DIRTY="
for /f "delims=" %%S in ('git status --porcelain --untracked-files=no') do set "DIRTY=1"
if defined DIRTY (
  echo [ERROR] There are uncommitted changes. Commit and push them first, so the release matches the code on GitHub.
  exit /b 1
)
set "PUSHED="
for /f "delims=" %%B in ('git branch -r --contains HEAD 2^>nul') do set "PUSHED=1"
if not defined PUSHED (
  echo [ERROR] The current commit is not on GitHub yet. Run: git push
  exit /b 1
)
set "SHA="
for /f %%H in ('git rev-parse HEAD') do set "SHA=%%H"
:preflight_done

set "ISCC="
for %%P in (ISCC.exe) do if not "%%~$PATH:P"=="" set "ISCC=%%~$PATH:P"
if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC (
  echo [ERROR] Inno Setup 6 ^(ISCC.exe^) not found. Install: winget install JRSoftware.InnoSetup
  exit /b 1
)

echo.
echo Building the release exe...
rem The version is built into the program for the update check.
set "SHELLSTATION_VERSION=%VERSION%"
cargo build --release
if errorlevel 1 (
  echo [ERROR] cargo build failed.
  exit /b 1
)

echo.
echo Building the installer...
"%ISCC%" /Q "/DAppVersion=%VERSION%" installer\shellstation.iss
if errorlevel 1 (
  echo [ERROR] Inno Setup compile failed.
  exit /b 1
)

if not exist dist mkdir dist
copy /y "target\release\shellstation.exe" "dist\%OUTNAME%-%VERSION%-portable-x64.exe" >nul
if errorlevel 1 (
  echo [ERROR] Could not copy the portable exe to dist.
  exit /b 1
)

if not defined PUBLISH goto done

echo.
echo Publishing v%VERSION% to GitHub at commit %SHA:~0,7%...
gh release create "v%VERSION%" "dist\%OUTNAME%-%VERSION%-setup-x64.exe" "dist\%OUTNAME%-%VERSION%-portable-x64.exe" --target %SHA% --title "%OUTNAME% %VERSION%" --generate-notes
if errorlevel 1 (
  echo [ERROR] gh release create failed. The local build is still in dist.
  exit /b 1
)

:done
echo.
echo Done: dist\%OUTNAME%-%VERSION%-setup-x64.exe
echo       dist\%OUTNAME%-%VERSION%-portable-x64.exe
endlocal
