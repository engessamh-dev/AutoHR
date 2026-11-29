# End-to-end check of "Delete the application data" in the NSIS uninstaller.
# Runs ONLY on a throwaway Windows (GitHub Actions runner) with invented data. It installs,
# uninstalls and deletes %APPDATA%\CNSArch of the account running it.
#
# The program decides what to show at start from files alone (paths::resolve_startup):
#   config.json in %APPDATA%\CNSArch          -> sign-in (data folder from the file)
#   else database.db in %APPDATA%\CNSArch     -> sign-in (old layout)
#   else                                      -> first-run setup
# Rust's own tests cover that function (storage.rs). This script checks what the uninstaller
# leaves on disk, and that the installed program starts.
param(
  [Parameter(Mandatory)] [string] $Installer,      # the new CNSArch_x.y.z_x64-setup.exe
  [string] $OldInstaller = ""                      # optional: 1.1.1 installer, to show the old bug
)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "Refusing to run outside GitHub Actions: this deletes CNSArch data." }

$AppFolder  = Join-Path $env:APPDATA "CNSArch"
$InstallDir = Join-Path $env:LOCALAPPDATA "CNSArch"
$Exe        = Join-Path $InstallDir "CNSArch.exe"
$Root       = Join-Path $env:RUNNER_TEMP "cnsarch-fake"
$DataRoot   = Join-Path $Root "Data-Folder"
$BackupRoot = Join-Path $Root "Backup-Folder"
$failures   = @()

function Step($text) { Write-Host "`n=== $text ===" -ForegroundColor Cyan }
function Check($ok, $text) {
  if ($ok) { Write-Host "PASS  $text" -ForegroundColor Green }
  else { Write-Host "FAIL  $text" -ForegroundColor Red; $script:failures += $text }
}
function Install($path) {
  Start-Process -FilePath $path -ArgumentList "/S" -Wait
  if (-not (Test-Path $Exe)) { throw "Install failed: $Exe missing" }
}
function Uninstall([string[]] $flags) {
  # _?= keeps the uninstaller in place so -Wait really waits for it.
  $arguments = @("/S") + $flags + @("_?=$InstallDir")
  Start-Process -FilePath (Join-Path $InstallDir "uninstall.exe") -ArgumentList $arguments -Wait
  Remove-Item (Join-Path $InstallDir "uninstall.exe") -Force -ErrorAction SilentlyContinue
  Remove-Item $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
}
# Mirrors paths::resolve_startup.
function StartupScreen {
  if (Test-Path (Join-Path $AppFolder "config.json")) { return "sign-in" }
  if (Test-Path (Join-Path $AppFolder "database.db")) { return "sign-in (old layout)" }
  return "first-run setup"
}
function Check-Starts {
  $process = Start-Process -FilePath $Exe -PassThru
  Start-Sleep -Seconds 8
  $process.Refresh()
  Check (-not $process.HasExited) "installed program starts and keeps running"
  Get-Process CNSArch -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Seconds 2
}
function Reset-All {
  Get-Process CNSArch -ErrorAction SilentlyContinue | Stop-Process -Force
  if (Test-Path (Join-Path $InstallDir "uninstall.exe")) { Uninstall @() }
  Remove-Item $AppFolder -Recurse -Force -ErrorAction SilentlyContinue
  Get-ChildItem $env:APPDATA -Filter "CNSArch-removed-*" -Directory -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
  Remove-Item $Root -Recurse -Force -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $DataRoot, (Join-Path $DataRoot "Data"), $BackupRoot | Out-Null
}
# What a finished first-run setup leaves behind, with invented content.
function Fake-Setup {
  New-Item -ItemType Directory -Force (Join-Path $AppFolder "Logs") | Out-Null
  @{ version = 1; data_root = $DataRoot; backup_root = $BackupRoot } | ConvertTo-Json | Set-Content (Join-Path $AppFolder "config.json")
  Set-Content (Join-Path $AppFolder "integrity.key") "invented"
  Set-Content (Join-Path $AppFolder "Logs\errors.log") "invented"
  Set-Content (Join-Path $DataRoot "database.db") "invented database"
  Set-Content (Join-Path $DataRoot "Data\fake-employee-file.txt") "invented test data"
  Set-Content (Join-Path $BackupRoot "fake-backup.cnsarchbak") "invented backup"
}
function Check-DataSafe {
  Check (Test-Path (Join-Path $DataRoot "database.db")) "chosen data folder untouched (database.db)"
  Check (Test-Path (Join-Path $DataRoot "Data\fake-employee-file.txt")) "chosen data folder untouched (files)"
  Check (Test-Path (Join-Path $BackupRoot "fake-backup.cnsarchbak")) "chosen backup folder untouched"
}

if ($OldInstaller -and (Test-Path $OldInstaller)) {
  Step "Before the fix: 1.1.1 uninstaller with 'Delete the application data'"
  Reset-All
  Install $OldInstaller
  Fake-Setup
  Uninstall @("/DELETEAPPDATA")
  Write-Host ("1.1.1 left config.json behind: {0}; next start shows: {1} (the reported bug)" -f (Test-Path (Join-Path $AppFolder "config.json")), (StartupScreen))
}

Step "1. Plain uninstall keeps everything"
Reset-All
Install $Installer
Check-Starts
Fake-Setup
Uninstall @()
Check (Test-Path (Join-Path $AppFolder "config.json")) "config.json kept"
Check (Test-Path (Join-Path $AppFolder "integrity.key")) "integrity.key kept"
Check-DataSafe
Check ((StartupScreen) -eq "sign-in") "next start shows sign-in"

Step "2. Update (/UPDATE) with the box ticked keeps everything"
Install $Installer
Uninstall @("/UPDATE", "/DELETEAPPDATA")
Check (Test-Path (Join-Path $AppFolder "config.json")) "config.json kept on update"
Check-DataSafe
Check ((StartupScreen) -eq "sign-in") "next start shows sign-in"

Step "3. Uninstall with 'Delete the application data' resets to first run"
Install $Installer
Uninstall @("/DELETEAPPDATA")
Check (-not (Test-Path $AppFolder)) "%APPDATA%\CNSArch removed"
Check-DataSafe
Check ((StartupScreen) -eq "first-run setup") "next start shows the first-run setup"
Install $Installer
Check-Starts

Step "4. Old layout (database inside %APPDATA%\CNSArch) is moved aside, not deleted"
Uninstall @()
Remove-Item $AppFolder -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $AppFolder "Data"), (Join-Path $AppFolder "Backups") | Out-Null
Set-Content (Join-Path $AppFolder "database.db") "invented database"
Set-Content (Join-Path $AppFolder "Data\fake-attachment.txt") "invented test data"
Set-Content (Join-Path $AppFolder "Backups\fake-backup.cnsarchbak") "invented backup"
Set-Content (Join-Path $AppFolder "integrity.key") "invented"
Check ((StartupScreen) -eq "sign-in (old layout)") "old layout signs in before uninstall"
Install $Installer
Uninstall @("/DELETEAPPDATA")
$moved = Get-ChildItem $env:APPDATA -Filter "CNSArch-removed-*" -Directory | Select-Object -First 1
Check (-not (Test-Path $AppFolder)) "%APPDATA%\CNSArch no longer in use"
Check ($null -ne $moved) "folder renamed to CNSArch-removed-*"
if ($moved) {
  Write-Host "moved to $($moved.FullName)"
  foreach ($file in "database.db", "Data\fake-attachment.txt", "Backups\fake-backup.cnsarchbak", "integrity.key") {
    Check (Test-Path (Join-Path $moved.FullName $file)) "kept in the renamed folder: $file"
  }
}
Check ((StartupScreen) -eq "first-run setup") "next start shows the first-run setup"

Reset-All
if ($failures.Count) { Write-Host "`n$($failures.Count) check(s) failed:"; $failures | ForEach-Object { Write-Host " - $_" }; exit 1 }
Write-Host "`nAll checks passed." -ForegroundColor Green
