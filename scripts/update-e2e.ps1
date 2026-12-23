# Pulse's update policy, end to end, the way a user gets it: a test build installed as
# "Pulse Test" (per user, like Pulse), a feed on 127.0.0.1 signed with a throwaway key, and
# Pulse doing everything itself. For GitHub-hosted Windows runners only (the Update workflow):
# it installs and uninstalls "Pulse Test" and starts it many times.
#
# Each case has its own settings folder (and so its own updater folder, <settings>\update).
#   1. A feed whose signature is for another file, with Ask me and a click: nothing installed.
#   2. Off: no request at all; Check now (the test switch --check-now) looks once and keeps nothing.
#   3. Ask me: a newer version is shown and nothing is downloaded or installed.
#   4. Install automatically: after a check the newer setup is kept for the next start, the
#      "ready" notice is asked for once, and nothing installs while Pulse runs.
#   5. A kept setup that changed is discarded at the next start and never run.
#   6. An install at start that fails: the old Pulse starts again and says so, and that version is
#      never tried again by itself, not at that start and not at the next one.
#   7. A click (--install-update) installs with a progress bar and Pulse comes back.
#   8. The install at the next start: silent (/S), before the panel shows, Pulse comes back with
#      its arguments, and "Pulse updated to <new>." is asked for once.
#   9. Update notifications off: the update is still kept and installed, and no notice is asked for.
#  10. An uninstall removes the updater's folder (the log, a kept setup) and keeps the settings.
#
#   pwsh -File scripts\update-e2e.ps1 -Old <x.y.z> -New <x.y.z> -SetupDir <folder> -FeedDir <folder>
param(
  [Parameter(Mandatory)] [string]$Old,
  [Parameter(Mandatory)] [string]$New,
  [Parameter(Mandatory)] [string]$SetupDir,
  [Parameter(Mandatory)] [string]$FeedDir
)
$ErrorActionPreference = "Stop"
if ($env:GITHUB_ACTIONS -ne "true") {
  Write-Output "update-e2e.ps1 installs and starts a test Pulse: it runs on GitHub-hosted runners only."
  exit 2
}

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class E2E {
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  // A visible window of the process on the screen (the panel is created off screen, hidden).
  public static bool Shows(uint pid) {
    bool found = false;
    EnumWindows((h, p) => {
      uint q; GetWindowThreadProcessId(h, out q);
      if (q == pid && IsWindowVisible(h)) {
        RECT r; GetWindowRect(h, out r);
        if (r.R > -30000 && r.B > -30000 && r.R - r.L > 50) { found = true; return false; }
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@

$name = "Pulse Test"
$dir = Join-Path $env:LOCALAPPDATA "Programs\$name"
$exe = Join-Path $dir "$name.exe"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$setupLog = Join-Path $env:TEMP "$name setup.log"
$root = Join-Path $env:RUNNER_TEMP "pulse-update-e2e"
$serverLog = Join-Path $root "server.log"
New-Item -ItemType Directory -Force $root | Out-Null

function Ours { @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath -ieq $exe) }) }
function Installed { (Get-ItemProperty -Path $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion }
function Fail([string]$why) { throw "FAILED: $why" }
# Runs one case to its end: a failure is reported and the next case still runs, each on a
# stopped Pulse.
$results = [ordered]@{}
function Case([string]$what, [scriptblock]$body) {
  Write-Output ""
  Write-Output "=== $what"
  try {
    & $body
    $results[$what] = "passed"
    Write-Output "passed: $what"
  } catch {
    $results[$what] = "$_"
    Write-Output "FAILED: $what ($_)"
  } finally {
    try { StopAll } catch { Write-Output "$_" }
  }
}

function InstallOld {
  $setup = Start-Process -FilePath (Join-Path $SetupDir "$name-$Old-setup.exe") -ArgumentList "/S", "/NORUN" -PassThru
  $setup.WaitForExit()
  if ($setup.ExitCode -ne 0) { Fail "installing ${Old}: exit $($setup.ExitCode)" }
  if ((Installed) -ne $Old) { Fail "installed $(Installed), expected $Old" }
}

# A settings folder of its own; $json (or none: every default) as settings.json.
function NewCase([string]$case, [string]$json) {
  $s = Join-Path $root $case
  New-Item -ItemType Directory -Force $s | Out-Null
  if ($json) { Set-Content -Path (Join-Path $s "settings.json") -Value $json }
  return $s
}

# Starts the installed Pulse Test with the feed at /<feed>/pulse-windows.json.
function StartPulse([string]$settings, [string]$feed, [string[]]$arguments, [switch]$Show) {
  $env:PULSE_UPDATE_FEED = "http://127.0.0.1:8765/$feed/pulse-windows.json"
  $env:PULSE_SETTINGS_DIR = $settings
  $env:PULSE_INSTANCE_NAME = "pulse-update-e2e"
  $env:PULSE_AUTOSTART_NAME = "Pulse Update E2E"
  if ($Show) { $env:PULSE_SHOW = "1" } else { Remove-Item env:PULSE_SHOW -ErrorAction SilentlyContinue }
  try {
    # Not -Wait: Pulse keeps running, and a setup it starts starts Pulse again.
    return Start-Process -FilePath $exe -ArgumentList $arguments -PassThru
  } finally {
    Remove-Item env:PULSE_SHOW -ErrorAction SilentlyContinue
  }
}

function StopAll {
  Ours | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  $end = (Get-Date).AddSeconds(15)
  while ((Ours).Count -gt 0 -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 200 }
  if ((Ours).Count -gt 0) { Fail "Pulse Test did not stop" }
}

function UpdateLog([string]$settings) {
  $f = Join-Path $settings "update\update.log"
  if (Test-Path $f) { return (Get-Content -Raw $f) } else { return "" }
}
function Kept([string]$settings) { @(Get-ChildItem (Join-Path $settings "update") -Filter "Pulse-*-setup.exe" -ErrorAction SilentlyContinue) }
# Requests the feed server saw for a path.
function Requests([string]$path) {
  if (-not (Test-Path $serverLog)) { return 0 }
  return @(Select-String -Path $serverLog -SimpleMatch "GET $path" -ErrorAction SilentlyContinue).Count
}
# Runs of the newer setup (the setup logs each run with its command line).
function SetupRuns([string]$version) {
  if (-not (Test-Path $setupLog)) { return @() }
  return @(Select-String -Path $setupLog -SimpleMatch "$name $version setup (" | ForEach-Object { $_.Line })
}
function WaitFor([scriptblock]$ok, [int]$seconds, [string]$what) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) {
    if (& $ok) { return }
    Start-Sleep -Milliseconds 500
  }
  Fail "timed out after $seconds s waiting for: $what"
}
function Alive($p, [string]$what) { if ($p.HasExited) { Fail "$what (Pulse exited, code $($p.ExitCode))" } }
function ShowLog([string]$settings) { Write-Output "--- update.log"; Write-Output (UpdateLog $settings) }

$server = Start-Process -FilePath python -ArgumentList "-u", "-m", "http.server", "8765", "--bind", "127.0.0.1", "--directory", "`"$FeedDir`"" -PassThru -RedirectStandardError $serverLog -RedirectStandardOutput (Join-Path $root "server.out")
try {
  WaitFor { try { (Invoke-WebRequest -UseBasicParsing "http://127.0.0.1:8765/good/pulse-windows.json").StatusCode -eq 200 } catch { $false } } 20 "the feed server"
  InstallOld
  Write-Output "Installed $name $Old at $exe"

  Case "1. A bad signature, Ask me, a click: nothing installed" {
  $s = NewCase "bad" '{"updates":"ask"}'
  $p = StartPulse $s "bad" @("--install-update", "--e2e")
  Start-Sleep -Seconds 25
  Alive $p "a bad signature"
  if ((Installed) -ne $Old) { Fail "a bad signature installed $(Installed)" }
  if ((SetupRuns $New).Count -ne 0) { Fail "a setup of $New ran on a bad signature" }
  if ((Kept $s).Count -ne 0) { Fail "a bad download was kept" }
  }

  Case "2. Off: no request; Check now looks once" {
  $s = NewCase "off" '{"updates":"off"}'
  $before = Requests "/off/"
  # Every feed points at the same /setup.exe, which case 1 fetched: count from here.
  $setups = Requests "/setup.exe"
  $p = StartPulse $s "off" @("--e2e")
  Start-Sleep -Seconds 15
  Alive $p "Off"
  if ((Requests "/off/") -ne $before) { Fail "Off made $((Requests '/off/') - $before) request(s) to the feed" }
  StopAll
  $p = StartPulse $s "off" @("--check-now", "--e2e")
  WaitFor { (Requests "/off/") -gt $before -and (UpdateLog $s) -match "available $([regex]::Escape($New))" } 30 "Check now to find $New"
  Start-Sleep -Seconds 6
  Alive $p "Check now with Off"
  if ((Kept $s).Count -ne 0) { Fail "Check now with Off kept a setup" }
  if ((Requests "/setup.exe") -ne $setups) { Fail "Check now with Off downloaded the setup" }
  if ((Installed) -ne $Old) { Fail "Check now with Off installed $(Installed)" }
  }

  Case "3. Ask me: shown, nothing downloaded or installed" {
  $s = NewCase "ask" '{"updates":"ask"}'
  $setups = Requests "/setup.exe"
  $p = StartPulse $s "ask" @("--e2e")
  WaitFor { (UpdateLog $s) -match "available $([regex]::Escape($New))" } 30 "Ask me to find $New"
  Start-Sleep -Seconds 8
  Alive $p "Ask me"
  if ((Kept $s).Count -ne 0) { Fail "Ask me kept a setup" }
  if ((Requests "/setup.exe") -ne $setups) { Fail "Ask me downloaded the setup" }
  if ((SetupRuns $New).Count -ne 0) { Fail "Ask me ran a setup" }
  }

  Case "4. Install automatically: kept after a check, never installed while running" {
  $s = NewCase "auto" ""
  $p = StartPulse $s "good" @("--e2e")
  WaitFor { (Kept $s).Count -eq 1 -and (UpdateLog $s) -match "staged $([regex]::Escape($New))" } 60 "the newer setup to be kept"
  WaitFor { (UpdateLog $s) -match "notice (sent|refused): Pulse $([regex]::Escape($New)) is ready\. It installs the next time Pulse starts\." } 20 "the ready notice"
  Start-Sleep -Seconds 10
  Alive $p "Install automatically, while running"
  if ((Installed) -ne $Old) { Fail "installed while running: $(Installed)" }
  if ((SetupRuns $New).Count -ne 0) { Fail "a setup ran while Pulse was running" }
  if ((Kept $s)[0].Name -ne "Pulse-$New-setup.exe") { Fail "kept $((Kept $s)[0].Name)" }
  ShowLog $s
  }

  Case "5. A kept setup that changed is discarded at the next start and never run" {
  # What case 4 kept.
  $s = Join-Path $root "auto"
  if ((Kept $s).Count -ne 1) { Fail "nothing kept by case 4" }
  $kept = (Kept $s)[0].FullName
  $bytes = [System.IO.File]::ReadAllBytes($kept)
  $bytes[4096] = $bytes[4096] -bxor 1
  [System.IO.File]::WriteAllBytes($kept, $bytes)
  # A feed that is not there, so nothing is kept again meanwhile.
  $p = StartPulse $s "gone" @("--e2e")
  Start-Sleep -Seconds 12
  Alive $p "a changed kept setup"
  if ((Kept $s).Count -ne 0) { Fail "the changed setup was not discarded" }
  if ((UpdateLog $s) -notmatch "discarded the kept $([regex]::Escape($New))") { ShowLog $s; Fail "no word of the discard" }
  if ((SetupRuns $New).Count -ne 0) { Fail "the changed setup ran" }
  if ((Installed) -ne $Old) { Fail "installed $(Installed)" }
  }

  Case "6. An install at start that fails is never tried again by itself" {
  $s = NewCase "failed" ""
  $p = StartPulse $s "good" @("--e2e")
  WaitFor { (Kept $s).Count -eq 1 } 60 "the setup to be kept again"
  StopAll
  # Hold the installed exe the way a scanner might: readable and runnable, never renamed.
  $lock = [System.IO.File]::Open($exe, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
  try {
    $p = StartPulse $s "good" @("--e2e")
    WaitFor { (SetupRuns $New).Count -ge 1 } 60 "the install at start"
    WaitFor { Select-String -Path $setupLog -SimpleMatch "Not installed" -Quiet } 90 "the setup to fail"
    WaitFor { Ours | Where-Object { $_.ProcessId -ne $p.Id -and $_.CommandLine -notmatch '--quit' } } 60 "the old Pulse to start again"
    WaitFor { (UpdateLog $s) -match "failed at start $([regex]::Escape($New))" } 30 "the old Pulse to note the failure"
  } finally {
    $lock.Close()
  }
  # The restarted copy checks again at once: the failed version is neither kept nor installed.
  Start-Sleep -Seconds 20
  if ((SetupRuns $New).Count -ne 1) { Fail "the failed version ran $((SetupRuns $New).Count) times" }
  if ((Installed) -ne $Old) { Fail "installed $(Installed)" }
  WaitFor { (Kept $s).Count -eq 0 } 20 "the failed version's setup to be removed"
  if ((Ours).Count -ne 1) { Fail "$((Ours).Count) copies of Pulse are running" }
  StopAll
  # The next sign-in: still not tried.
  $p = StartPulse $s "good" @("--e2e")
  Start-Sleep -Seconds 20
  Alive $p "the start after a failed install"
  if ((SetupRuns $New).Count -ne 1) { Fail "the failed version was tried again at the next start" }
  ShowLog $s
  }

  Case "7. A click installs with a progress bar, and Pulse comes back with its arguments" {
  InstallOld
  $s = NewCase "click" '{"updates":"ask"}'
  $p = StartPulse $s "good" @("--install-update", "--e2e", "`"two words`"")
  $back = $null
  WaitFor {
    if ((Installed) -ne $New) { return $false }
    # Not the setup's own `--quit` request, which runs the old exe for a moment.
    $script:back = Ours | Where-Object { $_.ProcessId -ne $p.Id -and $_.CommandLine -notmatch '--quit' } | Select-Object -First 1
    return [bool]$script:back
  } 180 "the click's install and restart"
  if (-not $p.HasExited) { Fail "the Pulse that started the update is still running" }
  $line = $script:back.CommandLine
  Write-Output "Updated to $New; Pulse started again: $line"
  if ($line -notmatch '--e2e' -or $line -notmatch '"two words"') { Fail "the restart lost the arguments: $line" }
  if ($line -match '--install-update') { Fail "the restart kept the test switch: $line" }
  # @(): one run comes back as a bare string, whose [-1] is its last letter.
  $last = @(SetupRuns $New)[-1]
  if ($last -notmatch '/P /UPDATE /R /ARGS') { Fail "a click's setup ran as: $last" }
  if (Test-Path "$exe.old") { Fail "$exe.old was left behind" }
  }

  Case "8. Install automatically: silent, at the next start, before the panel shows" {
  InstallOld
  $s = NewCase "silent" ""
  $p = StartPulse $s "good" @("--e2e")
  WaitFor { (Kept $s).Count -eq 1 } 60 "the newer setup to be kept"
  StopAll
  $runs = (SetupRuns $New).Count
  # PULSE_SHOW=1 shows the panel at once on any other start; here the install comes first.
  $p = StartPulse $s "good" @("--e2e", "`"two words`"") -Show
  $end = (Get-Date).AddSeconds(20)
  while (-not $p.HasExited -and (Get-Date) -lt $end) {
    if ([E2E]::Shows([uint32]$p.Id)) { Fail "the panel showed before the install at start" }
    Start-Sleep -Milliseconds 50
  }
  if (-not $p.HasExited) { Fail "Pulse did not leave for the install at start" }
  $script:back = $null
  WaitFor {
    if ((Installed) -ne $New) { return $false }
    $script:back = Ours | Where-Object { $_.CommandLine -notmatch '--quit' } | Select-Object -First 1
    return [bool]$script:back
  } 180 "the install at start and the restart"
  if (Test-Path $setupLog) { Write-Output "--- $setupLog"; Get-Content $setupLog }
  $ran = @(SetupRuns $New)
  if ($ran.Count -ne $runs + 1) { Fail "the setup ran $($ran.Count - $runs) times" }
  if ($ran[-1] -notmatch ' /S /UPDATE /R /ARGS ') { Fail "not a silent install: $($ran[-1])" }
  $line = $script:back.CommandLine
  if ($line -notmatch '--e2e' -or $line -notmatch '"two words"') { Fail "the restart lost the arguments: $line" }
  WaitFor { (UpdateLog $s) -match "notice (sent|refused): Pulse updated to $([regex]::Escape($New))\." } 30 "the updated notice"
  # The setup may still be closing when the new Pulse starts: removed within seconds.
  WaitFor { (Kept $s).Count -eq 0 } 30 "the installed setup to be removed"
  if (Test-Path "$exe.old") { Fail "$exe.old was left behind" }
  StopAll
  # Once only.
  $p = StartPulse $s "good" @("--e2e")
  Start-Sleep -Seconds 8
  Alive $p "the second start of $New"
  $said = ([regex]::Matches((UpdateLog $s), "Pulse updated to $([regex]::Escape($New))\.")).Count
  if ($said -ne 1) { Fail "the updated notice was asked for $said times" }
  ShowLog $s
  }

  Case "9. Update notifications off: the update is kept and installed, and no notice is asked for" {
  InstallOld
  $s = NewCase "quiet" '{"update_notices":false}'
  $p = StartPulse $s "good" @("--e2e")
  WaitFor { (Kept $s).Count -eq 1 } 60 "the newer setup to be kept"
  WaitFor { (UpdateLog $s) -match "notice off: Pulse $([regex]::Escape($New)) is ready\." } 20 "the ready notice to be held back"
  if ((UpdateLog $s) -match "notice (sent|refused)") { Fail "a notice was asked for with Update notifications off" }
  StopAll
  # The install at the next start still happens, and its notice is held back too.
  $p = StartPulse $s "good" @("--e2e")
  WaitFor {
    if ((Installed) -ne $New) { return $false }
    return [bool](Ours | Where-Object { $_.CommandLine -notmatch '--quit' } | Select-Object -First 1)
  } 180 "the install at start and the restart"
  WaitFor { (UpdateLog $s) -match "notice off: Pulse updated to $([regex]::Escape($New))\." } 30 "the updated notice to be held back"
  if ((UpdateLog $s) -match "notice (sent|refused)") { Fail "a notice was asked for with Update notifications off" }
  ShowLog $s
  }

  # Last, because it removes "Pulse Test". The cases above keep the updater's folder in their own
  # settings folders, so the one an installed copy uses is filled by hand here.
  Case "10. Uninstall removes the updater's folder and keeps the settings" {
  InstallOld
  $local = Join-Path $env:LOCALAPPDATA $name
  $roaming = Join-Path $env:APPDATA $name
  New-Item -ItemType Directory -Force (Join-Path $local "update"), $roaming | Out-Null
  Set-Content -Path (Join-Path $local "update\update.log") -Value "a line"
  Set-Content -Path (Join-Path $local "update\Pulse-$New-setup.exe") -Value "a kept setup"
  Set-Content -Path (Join-Path $roaming "settings.json") -Value "{}"
  # The uninstaller goes on in a copy of itself, so its own exit says nothing.
  Start-Process -FilePath (Join-Path $dir "Uninstall.exe") -ArgumentList "/S"
  WaitFor { -not (Test-Path $uninstallKey) } 60 "the uninstall entry to go"
  WaitFor { -not (Test-Path $local) } 20 "the updater's folder to go ($local)"
  if (-not (Test-Path (Join-Path $roaming "settings.json"))) { Fail "a silent uninstall removed the settings" }
  Remove-Item -Recurse $roaming
  }

  Write-Output ""
  Write-Output "=== Summary"
  $results.GetEnumerator() | ForEach-Object { Write-Output ("{0,-8} {1}" -f $(if ($_.Value -eq "passed") { "passed" } else { "FAILED" }), $_.Key) }
  $failed = @($results.Values | Where-Object { $_ -ne "passed" }).Count
  if ($failed) { throw "$failed of $($results.Count) update cases failed" }
  Write-Output "All $($results.Count) update cases passed."
} finally {
  Ours | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
  $un = Join-Path $dir "Uninstall.exe"
  if (Test-Path $un) {
    $u = Start-Process -FilePath $un -ArgumentList "/S" -PassThru
    $u.WaitForExit()
  }
}
