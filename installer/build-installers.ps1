#Requires -Version 5.1
<#
.SYNOPSIS
    Build the MicMuteRs GPUI installers (WiX 3.14 MSI and NSIS setup).

.DESCRIPTION
    Produces, from target\release\micmute-gpui.exe:

        target\release\bundle\msi\MicMuteRs-GPUI_<version>_x64_en-US.msi
        target\release\bundle\nsis\MicMuteRs-GPUI_<version>_x64-setup.exe

    The version is read from the [package] section of Cargo.toml. Neither
    toolchain is bundled with the repository; see Resolve-WixToolset and
    Resolve-Nsis for the lookup order.

.PARAMETER SkipMsi
    Do not build the MSI.

.PARAMETER SkipNsis
    Do not build the NSIS setup executable.

.EXAMPLE
    cargo build --release
    .\installer\build-installers.ps1
#>
[CmdletBinding()]
param(
    [switch]$SkipMsi,
    [switch]$SkipNsis
)

$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ExecutablePath = Join-Path $RepoRoot 'target\release\micmute-gpui.exe'
$IconPath = Join-Path $RepoRoot 'assets\mic_white.ico'
$BundleDir = Join-Path $RepoRoot 'target\release\bundle'
$MsiOutputDir = Join-Path $BundleDir 'msi'
$NsisOutputDir = Join-Path $BundleDir 'nsis'
$IntermediateDir = Join-Path $RepoRoot 'target\installer-obj'
$ProductName = 'MicMuteRs GPUI'

function Get-CargoVersion {
    param([Parameter(Mandatory)][string]$ManifestPath)

    $inPackageSection = $false
    foreach ($line in Get-Content -LiteralPath $ManifestPath) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^\[(?<section>[^\]]+)\]$') {
            $inPackageSection = $Matches['section'] -eq 'package'
            continue
        }
        if ($inPackageSection -and $trimmed -match '^version\s*=\s*"(?<version>[^"]+)"') {
            return $Matches['version']
        }
    }
    throw "Could not find 'version = `"...`"' in the [package] section of $ManifestPath."
}

function Resolve-WixToolset {
    $candidates = @()
    if ($env:WIX) {
        $candidates += $env:WIX
        $candidates += (Join-Path $env:WIX 'bin')
    }
    $onPath = Get-Command 'candle.exe' -ErrorAction SilentlyContinue
    if ($onPath) { $candidates += (Split-Path -Parent $onPath.Source) }
    if ($env:LOCALAPPDATA) { $candidates += (Join-Path $env:LOCALAPPDATA 'tauri\WixTools314') }

    foreach ($directory in $candidates) {
        if (-not $directory) { continue }
        $candle = Join-Path $directory 'candle.exe'
        $light = Join-Path $directory 'light.exe'
        if ((Test-Path -LiteralPath $candle) -and (Test-Path -LiteralPath $light)) {
            return [pscustomobject]@{
                Directory = $directory
                Candle    = $candle
                Light     = $light
            }
        }
    }

    throw "WiX 3.14 (candle.exe + light.exe) was not found. Set `$env:WIX to the WiX directory (with or without a bin subdirectory), add it to PATH, or place the Tauri WiX tools in $env:LOCALAPPDATA\tauri\WixTools314."
}

function Resolve-Nsis {
    $candidates = @()
    if ($env:NSIS_DIR) { $candidates += $env:NSIS_DIR }
    $onPath = Get-Command 'makensis.exe' -ErrorAction SilentlyContinue
    if ($onPath) { $candidates += (Split-Path -Parent $onPath.Source) }
    if (${env:ProgramFiles(x86)}) { $candidates += (Join-Path ${env:ProgramFiles(x86)} 'NSIS') }
    if ($env:ProgramFiles) { $candidates += (Join-Path $env:ProgramFiles 'NSIS') }
    if ($env:LOCALAPPDATA) { $candidates += (Join-Path $env:LOCALAPPDATA 'tauri\NSIS') }

    foreach ($directory in $candidates) {
        if (-not $directory) { continue }
        $makensis = Join-Path $directory 'makensis.exe'
        if (Test-Path -LiteralPath $makensis) {
            return [pscustomobject]@{
                Directory = $directory
                MakeNsis  = $makensis
            }
        }
    }

    throw "NSIS (makensis.exe) was not found. Set `$env:NSIS_DIR, add makensis.exe to PATH, install NSIS to '$env:ProgramFiles\NSIS' / '${env:ProgramFiles(x86)}\NSIS', or place the Tauri NSIS tools in $env:LOCALAPPDATA\tauri\NSIS."
}

function Invoke-NativeTool {
    param(
        [Parameter(Mandatory)][string]$FilePath,
        [Parameter(Mandatory)][string[]]$Arguments,
        [Parameter(Mandatory)][string]$Description
    )

    Write-Host "==> $Description"
    Write-Host "    $FilePath $($Arguments -join ' ')"
    & $FilePath @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Description failed with exit code $LASTEXITCODE."
    }
}

function Write-Artifact {
    param([Parameter(Mandatory)][string]$Path)

    $file = Get-Item -LiteralPath $Path
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ''
    Write-Host "    $($file.FullName)"
    Write-Host ("    {0:N0} bytes" -f $file.Length)
    Write-Host "    SHA-256 $hash"
}

try {
    if ($SkipMsi -and $SkipNsis) {
        Write-Host 'Both -SkipMsi and -SkipNsis were given; nothing to do.'
        exit 0
    }

    if (-not (Test-Path -LiteralPath $ExecutablePath)) {
        throw "Release executable not found: $ExecutablePath`nRun 'cargo build --release' first."
    }
    if (-not (Test-Path -LiteralPath $IconPath)) {
        throw "Installer icon not found: $IconPath"
    }

    $version = Get-CargoVersion -ManifestPath (Join-Path $RepoRoot 'Cargo.toml')
    if ($version -notmatch '^\d+\.\d+\.\d+$') {
        throw "Unsupported package version '$version': the installers need a plain major.minor.patch version."
    }
    Write-Host "MicMuteRs GPUI $version"

    $artifacts = @()

    if (-not $SkipMsi) {
        $wix = Resolve-WixToolset
        Write-Host "WiX:   $($wix.Directory)"
        New-Item -ItemType Directory -Force -Path $MsiOutputDir, $IntermediateDir | Out-Null

        $wixObjectPath = Join-Path $IntermediateDir 'main.wixobj'
        $msiPath = Join-Path $MsiOutputDir "MicMuteRs-GPUI_${version}_x64_en-US.msi"

        # No WixUI dialog set is referenced by main.wxs, so WixUIExtension is not
        # needed (and no license RTF is required).
        Invoke-NativeTool -FilePath $wix.Candle -Description 'candle (WiX compiler)' -Arguments @(
            '-nologo'
            '-arch', 'x64'
            '-ext', 'WixUtilExtension'
            "-dVersion=$version"
            "-dProductName=$ProductName"
            "-dExePath=$ExecutablePath"
            "-dIconPath=$IconPath"
            '-out', $wixObjectPath
            (Join-Path $PSScriptRoot 'wix\main.wxs')
        )

        Invoke-NativeTool -FilePath $wix.Light -Description 'light (WiX linker)' -Arguments @(
            '-nologo'
            '-ext', 'WixUtilExtension'
            '-out', $msiPath
            '-pdbout', (Join-Path $IntermediateDir 'main.wixpdb')
            $wixObjectPath
        )

        $artifacts += $msiPath
    }

    if (-not $SkipNsis) {
        $nsis = Resolve-Nsis
        Write-Host "NSIS:  $($nsis.Directory)"
        New-Item -ItemType Directory -Force -Path $NsisOutputDir | Out-Null

        $setupPath = Join-Path $NsisOutputDir "MicMuteRs-GPUI_${version}_x64-setup.exe"

        Invoke-NativeTool -FilePath $nsis.MakeNsis -Description 'makensis (NSIS compiler)' -Arguments @(
            '/V2'
            "/DVERSION=$version"
            "/DEXE_PATH=$ExecutablePath"
            "/DOUT_FILE=$setupPath"
            "/DICON=$IconPath"
            (Join-Path $PSScriptRoot 'nsis\installer.nsi')
        )

        $artifacts += $setupPath
    }

    Write-Host ''
    Write-Host 'Installers:'
    foreach ($artifact in $artifacts) {
        Write-Artifact -Path $artifact
    }
}
catch {
    Write-Host ''
    Write-Host "ERROR: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
