<#
.SYNOPSIS
  Builds Pulse-<version>-setup.exe with NSIS from a built pulse-native.exe.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1 -Exe C:\build\release\pulse-native.exe -Out C:\build\dist

.EXAMPLE
  # A test installer that uses another name everywhere (folder, shortcut, uninstall key, settings folder),
  # so it never touches a real Pulse install:
  ... -File scripts\build-installer.ps1 -Exe <exe> -Out <folder> -TestName "Pulse Test"

  -Makensis  path to makensis.exe (default: %LOCALAPPDATA%\tauri\NSIS, an installed NSIS, or one on PATH)
  -TestVersion  test installers only (with -TestName): the version the installer claims, instead
             of the workspace version (CI's update test offers the same exe as a newer version)

  A release installer (no -TestName) is refused when the exe would not update itself safely:
  one built without the updater key (PULSE_KEY in apps/native/src/update.rs), or one built with
  the test-updates feature (a throwaway key, plain HTTP on this computer).
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$TestName = "",
    [string]$Makensis = "",
    [string]$TestVersion = ""
)
$ErrorActionPreference = "Stop"

$repo = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path -LiteralPath $Exe)) { throw "exe not found: $Exe" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path

if (-not $Makensis) {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "tauri\NSIS\makensis.exe"),
        "C:\Program Files (x86)\NSIS\makensis.exe"
    )
    $Makensis = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $Makensis) {
        $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
        if ($cmd) { $Makensis = $cmd.Source }
    }
}
if (-not $Makensis -or -not (Test-Path -LiteralPath $Makensis)) { throw "makensis.exe not found; pass -Makensis" }

# The workspace version, from the root Cargo.toml.
$toml = Get-Content -LiteralPath (Join-Path $repo "Cargo.toml") -Raw
if ($toml -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"(\d+\.\d+\.\d+)"') { throw "workspace version not found in Cargo.toml" }
$version = $Matches[1]
if ($TestVersion) {
    if (-not $TestName) { throw "-TestVersion is for test installers only (give -TestName too)" }
    if ($TestVersion -notmatch '^\d+\.\d+\.\d+$') { throw "-TestVersion must be x.y.z: $TestVersion" }
    $version = $TestVersion
}

# A release installer ships what every installed copy updates from: never an exe that cannot
# check its updates' signatures, or one that trusts a test key or plain HTTP.
if (-not $TestName) {
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($Exe))
    $refusals = [ordered]@{
        "pulse-update: no updater key compiled in"          = "it has no updater key (set PULSE_KEY in apps/native/src/update.rs, see docs/RELEASING.md 'Updates')"
        "n8-update: loopback-http test feature compiled in" = "it was built with the test-updates feature"
    }
    foreach ($marker in $refusals.Keys) {
        if ($text.Contains($marker)) { throw "refusing to build a release installer from $($Exe): $($refusals[$marker])" }
    }
}

$name = if ($TestName) { $TestName } else { "Pulse" }
$outFile = Join-Path $Out "$name-$version-setup.exe"
if (Test-Path -LiteralPath $outFile) { Remove-Item -LiteralPath $outFile }

# NSIS opens file names relative to the script folder or absolute; a UNC repo path is fine for File.
$nsisArgs = @(
    "/V2",
    "/DPRODUCT_NAME=$name",
    "/DVERSION=$version",
    "/DVERSION_4=$version.0",
    "/DEXE_SRC=$Exe",
    "/DOUT_FILE=$outFile",
    "/DREPO_ROOT=$repo",
    (Join-Path $repo "installer\pulse.nsi")
)
& $Makensis @nsisArgs
if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }

$size = (Get-Item -LiteralPath $outFile).Length
Write-Output "built $outFile ($size bytes)"
