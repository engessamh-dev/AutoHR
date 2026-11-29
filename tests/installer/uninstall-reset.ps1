# End-to-end check of "Delete the application data" in the NSIS uninstaller.
# Runs ONLY on a throwaway Windows (GitHub Actions runner) with invented data. It installs,
# uninstalls and deletes %APPDATA%\CNSArch of the account running it.
param(
  [Parameter(Mandatory)] [string] $Installer,      # the new CNSArch_x.y.z_x64-setup.exe
  [string] $OldInstaller = ""                      # optional: 1.1.1 installer, to show the old bug
)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "Refusing to run outside GitHub Actions: this deletes CNSArch data." }

$AppFolder  = Join-Path $env:APPDATA "CNSArch"
$InstallDir = Join-Path $env:LOCALAPPDATA "CNSArch"
$Exe        = Join-Path $InstallDir "CNSArch.exe"
$Port       = 9333
$Root       = Join-Path $env:RUNNER_TEMP "cnsarch-fake"
$DataRoot   = Join-Path $Root "Data-Folder"
$BackupRoot = Join-Path $Root "Backup-Folder"
$Cdp        = Join-Path $PSScriptRoot "cdp.mjs"
$failures   = @()

# Tauri passes its own browser arguments, so the WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS variable
# alone is ignored. The per-executable WebView2 policy is honoured; set it for this runner only.
$policy = "HKCU:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item -Path $policy -Force | Out-Null
New-ItemProperty -Path $policy -Name "CNSArch.exe" -Value "--remote-debugging-port=$Port" -PropertyType String -Force | Out-Null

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
function Invoke-App([string] $command, [string] $jsonArgs = "{}") {
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$Port"
  $process = Start-Process -FilePath $Exe -PassThru
  try {
    $out = & node $Cdp $Port $command $jsonArgs
    if ($LASTEXITCODE -ne 0) { Show-Diagnostics $process; throw "cdp.mjs failed for $command" }
    return ($out | Select-Object -Last 1 | ConvertFrom-Json)
  } finally {
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    Get-Process CNSArch -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 2
  }
}
function Show-Diagnostics($process) {
  Write-Host "--- diagnostics ---"
  $process.Refresh()
  Write-Host "process exited: $($process.HasExited) code: $(if ($process.HasExited) { $process.ExitCode })"
  Get-Process CNSArch, msedgewebview2 -ErrorAction SilentlyContinue | Format-Table Id, ProcessName, MainWindowTitle -AutoSize | Out-String | Write-Host
  Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object LocalPort -ge 9000 | Format-Table LocalAddress, LocalPort, OwningProcess -AutoSize | Out-String | Write-Host
  Get-ChildItem (Join-Path $AppFolder "Logs") -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "== $($_.FullName)"; Get-Content $_.FullName -Tail 30 | Write-Host }
  Get-WinEvent -FilterHashtable @{ LogName = "Application"; Level = 2; StartTime = (Get-Date).AddMinutes(-5) } -MaxEvents 5 -ErrorAction SilentlyContinue | Format-List TimeCreated, ProviderName, Message | Out-String | Write-Host
  $wv = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -ErrorAction SilentlyContinue
  Write-Host "WebView2 runtime: $($wv.pv)"
}
function StartupState { (Invoke-App "cmd_get_startup_status").state }
function Reset-All {
  Get-Process CNSArch -ErrorAction SilentlyContinue | Stop-Process -Force
  if (Test-Path (Join-Path $InstallDir "uninstall.exe")) { Uninstall @() }
  Remove-Item $AppFolder -Recurse -Force -ErrorAction SilentlyContinue
  Get-ChildItem $env:APPDATA -Filter "CNSArch-removed-*" -Directory -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
  Remove-Item $Root -Recurse -Force -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $Root | Out-Null
}
function SetUp-Fresh {
  $state = StartupState
  Check ($state -eq "needs_setup") "fresh install opens the first-run setup (got '$state')"
  $setupArgs = @{ dataRoot = $DataRoot; backupRoot = $BackupRoot } | ConvertTo-Json -Compress
  $result = Invoke-App "cmd_complete_setup" $setupArgs
  Check ($result.state -eq "ready") "setup with invented folders completes"
  Check (Test-Path (Join-Path $DataRoot "database.db")) "database created in the chosen data folder"
  Check (Test-Path (Join-Path $AppFolder "config.json")) "config.json written under %APPDATA%\CNSArch"
  Set-Content (Join-Path $DataRoot "fake-employee-file.txt") "invented test data"
}

if ($OldInstaller -and (Test-Path $OldInstaller)) {
  Step "Before the fix: 1.1.1 uninstaller with 'Delete the application data'"
  Reset-All
  Install $OldInstaller
  SetUp-Fresh
  Uninstall @("/DELETEAPPDATA")
  $kept = Test-Path (Join-Path $AppFolder "config.json")
  Write-Host ("1.1.1 left config.json behind: {0} (this is the reported bug)" -f $kept)
}

Step "1. Plain uninstall keeps everything"
Reset-All
Install $Installer
SetUp-Fresh
Uninstall @()
Check (Test-Path (Join-Path $AppFolder "config.json")) "config.json kept"
Check (Test-Path (Join-Path $DataRoot "database.db")) "data folder kept"
Install $Installer
$state = StartupState
Check ($state -eq "ready") "reinstall goes to sign-in (got '$state')"

Step "2. Update (/UPDATE) with the box ticked keeps everything"
Uninstall @("/UPDATE", "/DELETEAPPDATA")
Check (Test-Path (Join-Path $AppFolder "config.json")) "config.json kept on update"
Install $Installer
$state = StartupState
Check ($state -eq "ready") "after update still signs in (got '$state')"

Step "3. Uninstall with 'Delete the application data' resets to first run"
Uninstall @("/DELETEAPPDATA")
Check (-not (Test-Path $AppFolder)) "%APPDATA%\CNSArch removed"
Check (Test-Path (Join-Path $DataRoot "database.db")) "chosen data folder untouched (database.db)"
Check (Test-Path (Join-Path $DataRoot "fake-employee-file.txt")) "chosen data folder untouched (files)"
Check (Test-Path $BackupRoot) "chosen backup folder untouched"
Install $Installer
$state = StartupState
Check ($state -eq "needs_setup") "reinstall opens the first-run setup (got '$state')"

Step "4. Old layout (database inside %APPDATA%\CNSArch) is moved aside, not deleted"
Uninstall @()
Remove-Item $AppFolder -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $AppFolder "Data") | Out-Null
Copy-Item (Join-Path $DataRoot "database.db") (Join-Path $AppFolder "database.db")
Set-Content (Join-Path $AppFolder "Data\fake-attachment.txt") "invented test data"
Install $Installer
$state = StartupState
Check ($state -eq "ready") "old layout is picked up before uninstall (got '$state')"
Uninstall @("/DELETEAPPDATA")
$moved = Get-ChildItem $env:APPDATA -Filter "CNSArch-removed-*" -Directory | Select-Object -First 1
Check (-not (Test-Path $AppFolder)) "%APPDATA%\CNSArch no longer in use"
Check ($null -ne $moved) "folder renamed to CNSArch-removed-*"
if ($moved) {
  Write-Host "moved to $($moved.FullName)"
  Check (Test-Path (Join-Path $moved.FullName "database.db")) "old database kept in the renamed folder"
  Check (Test-Path (Join-Path $moved.FullName "Data\fake-attachment.txt")) "old attachments kept in the renamed folder"
}
Install $Installer
$state = StartupState
Check ($state -eq "needs_setup") "reinstall opens the first-run setup (got '$state')"

Reset-All
if ($failures.Count) { Write-Host "`n$($failures.Count) check(s) failed:"; $failures | ForEach-Object { Write-Host " - $_" }; exit 1 }
Write-Host "`nAll checks passed." -ForegroundColor Green
