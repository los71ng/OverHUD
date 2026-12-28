param(
    [switch]$SkipBuild
)

# Build OverHUD and its setup.
#
# 1) cargo build --release --offline  -> overhud.exe
# 2) copies the exe to installer\payload\overhud.exe
# 3) compiles installer\Setup.cs with the C# compiler from .NET Framework 4.x
#    (csc.exe ships with Windows 10/11) and embeds the exe as a resource
# 4) result: dist\OverHUD-Setup-1.1.9.exe (the setup is the only deliverable;
#    no portable exe is produced)
#
# Run from the project folder:  powershell -ExecutionPolicy Bypass -File .\build-setup.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if (-not $SkipBuild) {
    Write-Host '==> cargo build --release --offline'
    cargo build --release --offline
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
}

$targetDir = 'C:/Users/Public/crosshair-overlay-target/x86_64-pc-windows-gnu/release'
$exe = Join-Path $targetDir 'overhud.exe'
if (-not (Test-Path $exe)) { throw "Built exe not found: $exe" }

$payloadDir = Join-Path $root 'installer\payload'
New-Item -ItemType Directory -Force -Path $payloadDir | Out-Null
$payload = Join-Path $payloadDir 'overhud.exe'
Copy-Item $exe $payload -Force

$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) {
    $csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework\v4.0.30319\csc.exe'
}
if (-not (Test-Path $csc)) {
    throw 'C# compiler (csc.exe) from .NET Framework 4.x not found'
}

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$setup = Join-Path $dist 'OverHUD-Setup-1.1.9.exe'

Write-Host '==> Compiling the installer'
$cscArgs = @(
    '/nologo',
    '/target:winexe',
    '/platform:x64',
    '/optimize+',
    "/out:$setup",
    "/resource:$payload,OverHUDPayload",
    '/r:System.Windows.Forms.dll',
    '/r:System.Drawing.dll'
)
$icon = Join-Path $root 'assets\logo.ico'
if (Test-Path $icon) { $cscArgs += "/win32icon:$icon" }
& $csc @cscArgs (Join-Path $root 'installer\Setup.cs')
if ($LASTEXITCODE -ne 0) { throw "csc failed ($LASTEXITCODE)" }

# Only the setup installer is produced; remove an old standalone portable copy
# from the project root if one is left over.
$portable = Join-Path $root 'OverHUD.exe'
if (Test-Path $portable) { Remove-Item $portable -Force }

$setupSize = [math]::Round((Get-Item $setup).Length / 1MB, 2)
$exeSize = [math]::Round((Get-Item $exe).Length / 1MB, 2)
Write-Host "Done:"
Write-Host "  app:     $exe ($exeSize MB)"
Write-Host "  setup:   $setup ($setupSize MB)"
