<#
.SYNOPSIS
    Build & package Rona Desktop (Windows x64) menjadi aplikasi siap pakai.
.DESCRIPTION
    Mengompilasi rona-app dalam mode --release, menyalin Rona.exe ke folder dist/,
    membundel ffmpeg.exe & ffprobe.exe (jika tersedia di tools/ffmpeg atau PATH),
    membuat arsip portabel .zip, dan opsional membuat shortcut Desktop.
.EXAMPLE
    .\scripts\build-windows.ps1
    .\scripts\build-windows.ps1 -CreateShortcut
    .\scripts\build-windows.ps1 -NoZip -SkipTests
#>
[CmdletBinding()]
param(
    [switch]$SkipTests,
    [switch]$NoZip,
    [switch]$CreateShortcut,
    [string]$FfmpegDir = "",
    [int]$Jobs = 0
)

$ErrorActionPreference = "Stop"
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

Write-Host "========================================" -ForegroundColor Cyan
Write-Host "  Rona Desktop - Windows Release Build  " -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan

# 1. Validasi Cargo / Rust toolchain
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "Cargo tidak ditemukan di PATH. Install Rust toolchain dari https://rustup.rs terlebih dahulu."
}

# 2. Baca versi dari Cargo.toml
$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
$Version = "0.1.0"
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
}
Write-Host "[1/5] Versi Rona: v$Version" -ForegroundColor Gray

# 3. Opsional jalankan unit test sebelum build release
if (-not $SkipTests) {
    Write-Host "[2/5] Menjalankan unit test (rona-app)..." -ForegroundColor Yellow
    & cargo test -p rona-app --quiet
    if ($LASTEXITCODE -ne 0) {
        throw "Unit test gagal. Gunakan -SkipTests hanya jika ingin melewati verifikasi."
    }
} else {
    Write-Host "[2/5] Melewati unit test (-SkipTests)." -ForegroundColor DarkGray
}

# 4. Build biner release teroptimasi (tanpa jendela konsol hitam di Windows)
if ($Jobs -le 0) {
    $TotalRamGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
    if ($TotalRamGb -le 10) {
        $Jobs = 2
    } elseif ($TotalRamGb -le 18) {
        $Jobs = 4
    }
}

$BuildArgs = @("build", "--release", "-p", "rona-app")
if ($Jobs -gt 0) {
    $BuildArgs += @("-j", "$Jobs")
    Write-Host "[3/5] Mengompilasi rona-app (--release, -j $Jobs)..." -ForegroundColor Yellow
} else {
    Write-Host "[3/5] Mengompilasi rona-app (--release)..." -ForegroundColor Yellow
}
& cargo @BuildArgs
if ($LASTEXITCODE -ne 0) {
    throw "Cargo release build gagal."
}

$BuiltExe = Join-Path $RepoRoot "target\release\rona-app.exe"
if (-not (Test-Path $BuiltExe)) {
    throw "Biner tidak ditemukan di: $BuiltExe"
}

# 5. Siapkan folder distribusi siap pakai
$DistRoot = Join-Path $RepoRoot "dist"
$PkgName = "Rona-v$Version-win64"
$AppDir = Join-Path $DistRoot $PkgName

Write-Host "[4/5] Mengemas aplikasi ke $AppDir ..." -ForegroundColor Yellow
if (Test-Path $AppDir) {
    Remove-Item -Recurse -Force $AppDir
}
New-Item -ItemType Directory -Force -Path $AppDir | Out-Null

# Salin executable utama sebagai Rona.exe
$OutExe = Join-Path $AppDir "Rona.exe"
Copy-Item -Force $BuiltExe $OutExe

# Deteksi & bundel ffmpeg.exe + ffprobe.exe agar video decode/export langsung jalan
function Find-MediaTool([string]$ToolName) {
    if ($FfmpegDir -and (Test-Path (Join-Path $FfmpegDir $ToolName))) {
        return (Join-Path $FfmpegDir $ToolName)
    }
    $LocalTools = Join-Path $RepoRoot "tools\ffmpeg\$ToolName"
    if (Test-Path $LocalTools) {
        return $LocalTools
    }
    $Cmd = Get-Command $ToolName -ErrorAction SilentlyContinue
    if ($Cmd -and $Cmd.Source -and (Test-Path $Cmd.Source)) {
        return $Cmd.Source
    }
    return $null
}

$FfmpegPath = Find-MediaTool "ffmpeg.exe"
$FfprobePath = Find-MediaTool "ffprobe.exe"

if ($FfmpegPath) {
    Copy-Item -Force $FfmpegPath (Join-Path $AppDir "ffmpeg.exe")
    Write-Host "      + Bundled ffmpeg.exe ($FfmpegPath)" -ForegroundColor Green
} else {
    Write-Host "      ! ffmpeg.exe tidak ditemukan di tools\ffmpeg atau PATH (video export membutuhkan FFmpeg di PATH atau folder Rona.exe)." -ForegroundColor DarkYellow
}

if ($FfprobePath) {
    Copy-Item -Force $FfprobePath (Join-Path $AppDir "ffprobe.exe")
    Write-Host "      + Bundled ffprobe.exe ($FfprobePath)" -ForegroundColor Green
} else {
    Write-Host "      ! ffprobe.exe tidak ditemukan di tools\ffmpeg atau PATH." -ForegroundColor DarkYellow
}

# Buat file README singkat di dalam paket
$ReadmeText = @"
Rona v$Version (Windows x64 Portable)
=====================================

Cara Menjalankan:
  Klik ganda Rona.exe untuk membuka aplikasi.

Catatan Media & Export Video:
  - Jika ffmpeg.exe & ffprobe.exe sudah ada di folder ini, video preview & export langsung siap pakai.
  - Jika belum dibundel, pastikan FFmpeg tersedia di PATH Windows atau salin ffmpeg.exe & ffprobe.exe ke folder yang sama dengan Rona.exe.
"@
Set-Content -Path (Join-Path $AppDir "README.txt") -Value $ReadmeText -Encoding UTF8

# 6. Buat arsip ZIP portabel
$ZipPath = Join-Path $DistRoot "$PkgName.zip"
if (-not $NoZip) {
    Write-Host "[5/5] Membuat paket portabel $ZipPath ..." -ForegroundColor Yellow
    if (Test-Path $ZipPath) {
        Remove-Item -Force $ZipPath
    }
    Compress-Archive -Path (Join-Path $AppDir "*") -DestinationPath $ZipPath -CompressionLevel Optimal
} else {
    Write-Host "[5/5] Melewati pembuatan ZIP (-NoZip)." -ForegroundColor DarkGray
}

# Opsional: Buat shortcut Desktop
if ($CreateShortcut) {
    $Desktop = [Environment]::GetFolderPath("Desktop")
    $ShortcutPath = Join-Path $Desktop "Rona.lnk"
    $WshShell = New-Object -ComObject WScript.Shell
    $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $OutExe
    $Shortcut.WorkingDirectory = $AppDir
    $Shortcut.IconLocation = "$OutExe,0"
    $Shortcut.Description = "Rona Desktop Studio v$Version"
    $Shortcut.Save()
    Write-Host "      + Shortcut dibuat di Desktop: $ShortcutPath" -ForegroundColor Green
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
