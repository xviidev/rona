<#
.SYNOPSIS
    Build & package Evetry Studio Desktop + Rona MCP Server (Windows x64) siap produksi.
.DESCRIPTION
    Mengonfigurasi FFMPEG_DIR & LIBCLANG_PATH, membangun bundel frontend React/Vite via Bun,
    menjalankan unit test inti, mengompilasi aplikasi desktop Tauri (`evetry-studio`) dan
    `rona-mcp-server` dalam mode `--release`, menyalin DLL shared FFmpeg (LGPL) beserta
    atribusi lisensi ke `dist/`, dan mengemas arsip portabel `.zip`.
.EXAMPLE
    .\scripts\build-windows.ps1
    .\scripts\build-windows.ps1 -FfmpegDir "C:\ffmpeg" -CreateShortcut
    .\scripts\build-windows.ps1 -NoZip -SkipTests
#>
[CmdletBinding()]
param(
    [switch]$SkipTests,
    [switch]$NoZip,
    [switch]$CreateShortcut,
    [string]$FfmpegDir = "",
    [string]$LlvmDir = "",
    [int]$Jobs = 0
)

$ErrorActionPreference = "Stop"
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

Write-Host "=============================================" -ForegroundColor Cyan
Write-Host "  Evetry Studio (Rona v1) - Windows Release  " -ForegroundColor Cyan
Write-Host "=============================================" -ForegroundColor Cyan

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "Cargo tidak ditemukan di PATH. Install Rust toolchain dari https://rustup.rs terlebih dahulu."
}
if (-not (Get-Command bun -ErrorAction SilentlyContinue)) {
    throw "Bun tidak ditemukan di PATH. Install Bun dari https://bun.sh terlebih dahulu."
}

function Resolve-FfmpegRoot([string]$Hint) {
    $Candidates = @()
    if ($Hint) { $Candidates += $Hint }
    if ($env:FFMPEG_DIR) { $Candidates += $env:FFMPEG_DIR }
    $Candidates += @(
        (Join-Path $RepoRoot "tools\ffmpeg"),
        "D:\dev\ffmpeg",
        "C:\dev\ffmpeg",
        "C:\ffmpeg"
    )
    foreach ($c in $Candidates) {
        if (-not $c) { continue }
        $root = $c.TrimEnd('\', '/')
        if ((Split-Path $root -Leaf) -ieq "bin") {
            $parent = Split-Path $root -Parent
            if ($parent -and (Test-Path (Join-Path $parent "include"))) {
                $root = $parent
            }
        }
        if ((Test-Path (Join-Path $root "include")) -and (Test-Path (Join-Path $root "lib"))) {
            return (Resolve-Path $root).Path
        }
    }
    return $null
}

function Resolve-LibclangDir([string]$Hint) {
    $Candidates = @()
    if ($Hint) { $Candidates += $Hint }
    if ($env:LIBCLANG_PATH) { $Candidates += $env:LIBCLANG_PATH }
    $Candidates += @(
        "C:\Program Files\LLVM\bin",
        "C:\LLVM\bin"
    )
    foreach ($c in $Candidates) {
        if ($c -and (Test-Path (Join-Path $c "libclang.dll"))) {
            return (Resolve-Path $c).Path
        }
    }
    return $null
}

$ResolvedFfmpeg = Resolve-FfmpegRoot $FfmpegDir
if (-not $ResolvedFfmpeg) {
    throw "FFmpeg SDK (folder berisi include/ & lib/) tidak ditemukan. Set FFMPEG_DIR atau berikan -FfmpegDir `"C:\ffmpeg`"."
}
$env:FFMPEG_DIR = $ResolvedFfmpeg
$FfmpegBinDir = Join-Path $ResolvedFfmpeg "bin"
if (Test-Path $FfmpegBinDir) {
    $env:PATH = "$FfmpegBinDir;$env:PATH"
}

$ResolvedLlvm = Resolve-LibclangDir $LlvmDir
if ($ResolvedLlvm) {
    $env:LIBCLANG_PATH = $ResolvedLlvm
} else {
    Write-Host "      ! libclang.dll tidak ditemukan di lokasi standar; pastikan LLVM terpasang bila bindgen gagal." -ForegroundColor DarkYellow
}

$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
$Version = "0.1.0"
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
}
Write-Host "[1/6] Versi Evetry Studio: v$Version" -ForegroundColor Gray

# Build Frontend React/Vite
$StudioAppDir = Join-Path $RepoRoot "apps\evetry-studio"
Write-Host "[2/6] Membangun frontend Evetry Studio (bun run build)..." -ForegroundColor Yellow
Push-Location $StudioAppDir
try {
    & bun install --frozen-lockfile
    if ($LASTEXITCODE -ne 0) { throw "bun install gagal." }
    & bun run build
    if ($LASTEXITCODE -ne 0) { throw "bun run build gagal." }
} finally {
    Pop-Location
}

if ($Jobs -le 0) {
    $TotalRamGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
    if ($TotalRamGb -le 10) {
        $Jobs = 2
    } elseif ($TotalRamGb -le 18) {
        $Jobs = 4
    }
}
$JobArgs = @()
if ($Jobs -gt 0) { $JobArgs = @("-j", "$Jobs") }

if (-not $SkipTests) {
    Write-Host "[3/6] Menjalankan unit test workspace..." -ForegroundColor Yellow
    & cargo test --workspace --quiet @JobArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Unit test workspace gagal."
    }
} else {
    Write-Host "[3/6] Melewati unit test (-SkipTests)." -ForegroundColor DarkGray
}

$SharedTarget = Join-Path $RepoRoot "target"
$env:CARGO_TARGET_DIR = $SharedTarget

Write-Host "[4/6] Mengompilasi Evetry Studio Tauri & rona-mcp-server (--release)..." -ForegroundColor Yellow
& cargo build --release --manifest-path (Join-Path $StudioAppDir "src-tauri\Cargo.toml") @JobArgs
if ($LASTEXITCODE -ne 0) {
    throw "Build release evetry-studio gagal."
}
& cargo build --release -p rona-mcp --bin rona-mcp-server @JobArgs
if ($LASTEXITCODE -ne 0) {
    throw "Build release rona-mcp-server gagal."
}

$BuiltStudioExe = Join-Path $SharedTarget "release\evetry-studio.exe"
$BuiltMcpExe = Join-Path $SharedTarget "release\rona-mcp-server.exe"
if (-not (Test-Path $BuiltStudioExe)) {
    throw "Biner utama tidak ditemukan di: $BuiltStudioExe"
}
if (-not (Test-Path $BuiltMcpExe)) {
    throw "Biner MCP tidak ditemukan di: $BuiltMcpExe"
}

$DistRoot = Join-Path $RepoRoot "dist"
$PkgName = "EvetryStudio-v$Version-win64"
$AppDir = Join-Path $DistRoot $PkgName

Write-Host "[5/6] Mengemas distribusi ke $AppDir ..." -ForegroundColor Yellow
if (Test-Path $AppDir) {
    Remove-Item -Recurse -Force $AppDir
}
New-Item -ItemType Directory -Force -Path $AppDir | Out-Null

$OutExe = Join-Path $AppDir "EvetryStudio.exe"
Copy-Item -Force $BuiltStudioExe $OutExe
Copy-Item -Force $BuiltMcpExe (Join-Path $AppDir "rona-mcp-server.exe")

$BundledDllCount = 0
if (Test-Path $FfmpegBinDir) {
    $DllFiles = Get-ChildItem -Path $FfmpegBinDir -Filter "*.dll" -File
    foreach ($dll in $DllFiles) {
        Copy-Item -Force $dll.FullName (Join-Path $AppDir $dll.Name)
        $BundledDllCount++
    }
}
if ($BundledDllCount -gt 0) {
    Write-Host "      + Bundled $BundledDllCount FFmpeg LGPL shared DLL dari $FfmpegBinDir" -ForegroundColor Green
}

$ReadmeText = @"
Evetry Studio v$Version (Windows x64 Portable)
==============================================

Komponen:
  - EvetryStudio.exe     : Aplikasi kreatif utama (Forma & Reel, GPU WebGPU/wgpu + Vello).
  - rona-mcp-server.exe  : Server Model Context Protocol (stdio) untuk Claude Desktop, Cursor, VS Code.

Contoh menjalankan MCP Server:
  rona-mcp-server.exe --project proyek.rona --asset-dir assets --input-root media

Catatan:
  Biarkan seluruh berkas *.dll FFmpeg tetap berada di direktori yang sama dengan EvetryStudio.exe.
"@
Set-Content -Path (Join-Path $AppDir "README.txt") -Value $ReadmeText -Encoding UTF8

$LicenseText = @"
Third-Party Notices — Evetry Studio / Rona
==========================================

1. Rona / Evetry Studio Core: MIT OR Apache-2.0.
2. FFmpeg Dynamic Libraries (*.dll):
   This distribution dynamically links unmodified shared libraries from FFmpeg (https://ffmpeg.org)
   licensed under the GNU Lesser General Public License (LGPL) version 2.1 or later.
   Users may replace the bundled FFmpeg DLLs with compatible builds of their choice.
   Source code and build scripts for the bundled FFmpeg shared binaries are available at:
   https://github.com/BtbN/FFmpeg-Builds and https://ffmpeg.org/download.html
"@
Set-Content -Path (Join-Path $AppDir "THIRD_PARTY_LICENSES.txt") -Value $LicenseText -Encoding UTF8

$ZipPath = Join-Path $DistRoot "$PkgName.zip"
if (-not $NoZip) {
    Write-Host "[6/6] Membuat arsip portabel $ZipPath ..." -ForegroundColor Yellow
    if (Test-Path $ZipPath) {
        Remove-Item -Force $ZipPath
    }
    Compress-Archive -Path (Join-Path $AppDir "*") -DestinationPath $ZipPath -CompressionLevel Optimal
}

if ($CreateShortcut) {
    $Desktop = [Environment]::GetFolderPath("Desktop")
    $ShortcutPath = Join-Path $Desktop "Evetry Studio.lnk"
    $WshShell = New-Object -ComObject WScript.Shell
    $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $OutExe
    $Shortcut.WorkingDirectory = $AppDir
    $Shortcut.IconLocation = "$OutExe,0"
    $Shortcut.Description = "Evetry Studio v$Version"
    $Shortcut.Save()
}

$sw.Stop()
$ExeSizeMb = [math]::Round((Get-Item $OutExe).Length / 1MB, 2)
Write-Host ""
Write-Host "SELESAI dalam $([math]::Round($sw.Elapsed.TotalSeconds, 1)) detik!" -ForegroundColor Green
Write-Host "  Aplikasi : $OutExe ($ExeSizeMb MB)" -ForegroundColor White
if (-not $NoZip -and (Test-Path $ZipPath)) {
    $ZipSizeMb = [math]::Round((Get-Item $ZipPath).Length / 1MB, 2)
    Write-Host "  Arsip ZIP: $ZipPath ($ZipSizeMb MB)" -ForegroundColor White
}
