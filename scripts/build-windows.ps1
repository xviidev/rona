<#
.SYNOPSIS
    Build & package Rona Desktop (Windows x64) menjadi aplikasi siap pakai.
.DESCRIPTION
    Mengonfigurasi FFMPEG_DIR & LIBCLANG_PATH secara otomatis, mengompilasi rona-app
    dalam mode --release, menyalin Rona.exe beserta runtime DLL FFmpeg (in-process
    ffmpeg-next) ke folder dist/, membuat arsip portabel .zip, dan opsional membuat
    shortcut Desktop.
.EXAMPLE
    .\scripts\build-windows.ps1
    .\scripts\build-windows.ps1 -FfmpegDir "D:\dev\ffmpeg" -CreateShortcut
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

Write-Host "========================================" -ForegroundColor Cyan
Write-Host "  Rona Desktop - Windows Release Build  " -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan

# 1. Validasi Cargo / Rust toolchain
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "Cargo tidak ditemukan di PATH. Install Rust toolchain dari https://rustup.rs terlebih dahulu."
}

# 2. Deteksi & atur FFMPEG_DIR (root SDK yang berisi include/ & lib/ & bin/) serta LIBCLANG_PATH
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
        # Jika pengguna menunjuk langsung ke subfolder bin/, naik satu level ke root SDK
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
    throw "FFmpeg SDK (folder berisi include/ & lib/) tidak ditemukan. Set FFMPEG_DIR atau berikan -FfmpegDir `"D:\dev\ffmpeg`"."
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

Write-Host "  FFMPEG_DIR   : $env:FFMPEG_DIR" -ForegroundColor Gray
if ($env:LIBCLANG_PATH) {
    Write-Host "  LIBCLANG_PATH: $env:LIBCLANG_PATH" -ForegroundColor Gray
}

# 3. Baca versi dari Cargo.toml
$CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
$Version = "0.1.0"
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
}
Write-Host "[1/5] Versi Rona: v$Version" -ForegroundColor Gray

# 4. Opsional jalankan unit test sebelum build release
if (-not $SkipTests) {
    Write-Host "[2/5] Menjalankan unit test (rona-app)..." -ForegroundColor Yellow
    & cargo test -p rona-app --quiet
    if ($LASTEXITCODE -ne 0) {
        throw "Unit test gagal. Gunakan -SkipTests hanya jika ingin melewati verifikasi."
    }
} else {
    Write-Host "[2/5] Melewati unit test (-SkipTests)." -ForegroundColor DarkGray
}

# 5. Build biner release teroptimasi (tanpa jendela konsol hitam di Windows)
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

# 6. Siapkan folder distribusi siap pakai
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

# Bundel runtime DLL FFmpeg (in-process ffmpeg-next) dari $FfmpegBinDir
$BundledDllCount = 0
if (Test-Path $FfmpegBinDir) {
    $DllFiles = Get-ChildItem -Path $FfmpegBinDir -Filter "*.dll" -File
    foreach ($dll in $DllFiles) {
        Copy-Item -Force $dll.FullName (Join-Path $AppDir $dll.Name)
        $BundledDllCount++
    }
}
if ($BundledDllCount -gt 0) {
    Write-Host "      + Bundled $BundledDllCount FFmpeg runtime DLL dari $FfmpegBinDir" -ForegroundColor Green
} else {
    Write-Host "      ! Tidak ada file .dll di $FfmpegBinDir. Pastikan FFmpeg shared DLL tersedia di folder Rona.exe atau PATH." -ForegroundColor DarkYellow
}

# Buat file README singkat di dalam paket
$ReadmeText = @"
Rona v$Version (Windows x64 Portable)
=====================================

Cara Menjalankan:
  Klik ganda Rona.exe untuk membuka aplikasi.

Catatan Media & Export Video:
  - Rona menggunakan backend media FFmpeg in-process (libavcodec/libavformat/libswscale/libswresample).
  - Pastikan semua file *.dll FFmpeg yang dibundel tetap berada di folder yang sama dengan Rona.exe.
"@
Set-Content -Path (Join-Path $AppDir "README.txt") -Value $ReadmeText -Encoding UTF8

# 7. Buat arsip ZIP portabel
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
