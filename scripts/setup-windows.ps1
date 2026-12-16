<#
.SYNOPSIS
  Sets up Windows dev environment & token-saver tools for MikuMikuNEXT.
#>
param(
    [switch]$SkipTokenSavers
)

$ErrorActionPreference = "Stop"
Write-Host "=== MikuMikuNEXT Windows Setup ===" -ForegroundColor Cyan

function Check-Tool($name, $hint) {
    if (Get-Command $name -ErrorAction SilentlyContinue) {
        Write-Host "[OK] $name found" -ForegroundColor Green
    } else {
        Write-Host "[MISSING] $name -> $hint" -ForegroundColor Yellow
    }
}

Check-Tool "rustc"  "Install from https://rustup.rs"
Check-Tool "cargo"  "Install from https://rustup.rs"
Check-Tool "cmake"  "winget install Kitware.CMake (needed for Jolt Physics in M3)"
Check-Tool "clang"  "winget install LLVM.LLVM (needed for bindgen/FFI in M3)"
Check-Tool "ffmpeg" "winget install Gyan.FFmpeg (needed for offline export in M6)"

if (-not $SkipTokenSavers) {
    if (-not (Get-Command "rtk" -ErrorAction SilentlyContinue)) {
        Write-Host "Installing RTK (Rust Token Killer)..." -ForegroundColor Cyan
        cargo install --git https://github.com/rtk-ai/rtk rtk
    } else {
        Write-Host "[OK] rtk already installed" -ForegroundColor Green
    }
    Write-Host "Tip: Optionally install Caveman proxy via: npx @caveman-ai/cli@latest" -ForegroundColor DarkGray
}

Write-Host "Running M0 workspace check..." -ForegroundColor Cyan
& "$PSScriptRoot\verify-gate.ps1" -Milestone M0
