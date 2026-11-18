#Requires -Version 7
<#
.SYNOPSIS
Builds the Microsoft Store upload file (target\msix\MTunnel_<version>.msixupload).

.PARAMETER Architectures
Package architectures to build: x64, x86, arm64. Each needs its Rust target and MSVC libraries.

.PARAMETER Version
Four-part package version. Defaults to the workspace version in Cargo.toml plus ".0".
#>
param(
    [ValidateSet("x64", "x86", "arm64")]
    [string[]]$Architectures = @("x64", "x86"),
    [string]$Version
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root "target\msix"

function Invoke-Native {
    param([string]$File, [string[]]$Arguments)
    & $File @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$(Split-Path $File -Leaf) failed with exit code $LASTEXITCODE" }
}

if (-not $Version) {
    $cargo = Get-Content (Join-Path $root "Cargo.toml") -Raw
    if ($cargo -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"(\d+\.\d+\.\d+)"') {
        throw "Could not read the workspace version from Cargo.toml."
    }
    $Version = "$($Matches[1]).0"
}
if ($Version -notmatch '^\d+\.\d+\.\d+\.0$') {
    throw "Version must have four parts ending in .0 (Store requirement): $Version"
}

$sdkBin = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*" -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName "x64\makeappx.exe") } |
    Sort-Object { [version]$_.Name } |
    Select-Object -Last 1
if (-not $sdkBin) { throw "Windows SDK packaging tools (makeappx.exe) were not found." }
$makeappx = Join-Path $sdkBin.FullName "x64\makeappx.exe"
$makepri = Join-Path $sdkBin.FullName "x64\makepri.exe"

$triples = @{ x64 = "x86_64-pc-windows-msvc"; x86 = "i686-pc-windows-msvc"; arm64 = "aarch64-pc-windows-msvc" }

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
$packages = New-Item -ItemType Directory -Force (Join-Path $out "packages")
$priConfig = Join-Path $out "priconfig.xml"
Invoke-Native $makepri @("createconfig", "/cf", $priConfig, "/dq", "en-US", "/pv", "10.0.0", "/o")

$manifest = Get-Content (Join-Path $PSScriptRoot "AppxManifest.xml") -Raw

foreach ($arch in $Architectures) {
    $triple = $triples[$arch]
    Write-Host "== $arch ($triple)"
    Invoke-Native "cargo" @("build", "--release", "-p", "mtunnel-reactor", "--target", $triple, "--manifest-path", (Join-Path $root "Cargo.toml"))

    $release = Join-Path $root "target\$triple\release"
    $stage = New-Item -ItemType Directory -Force (Join-Path $out "stage\$arch")
    Copy-Item (Join-Path $release "mtunnel-reactor.exe"), (Join-Path $release "tunnel.exe") $stage
    Copy-Item (Join-Path $PSScriptRoot "Assets") $stage -Recurse
    $manifest.Replace("{VERSION}", $Version).Replace("{ARCH}", $arch) |
        Set-Content (Join-Path $stage "AppxManifest.xml") -Encoding utf8NoBOM

    Invoke-Native $makepri @("new", "/pr", $stage, "/cf", $priConfig, "/mn", (Join-Path $stage "AppxManifest.xml"), "/of", (Join-Path $stage "resources.pri"), "/o")
    Invoke-Native $makeappx @("pack", "/d", $stage, "/p", (Join-Path $packages "MTunnel_${Version}_$arch.msix"), "/o")
}

$bundle = Join-Path $out "MTunnel_$Version.msixbundle"
Invoke-Native $makeappx @("bundle", "/d", $packages, "/p", $bundle, "/bv", $Version, "/o")

$upload = Join-Path $out "MTunnel_$Version.msixupload"
$zip = [System.IO.Path]::ChangeExtension($upload, ".zip")
Compress-Archive -Path $bundle -DestinationPath $zip -Force
Move-Item $zip $upload -Force

Write-Host "Store upload: $upload"
