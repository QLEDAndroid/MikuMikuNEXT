<#
.SYNOPSIS
  Offloads compiling & milestone gate checks to GitHub Actions (zero local target/ bloat).
  Requires GitHub CLI (`gh`) authenticated via `gh auth login`.
#>
param(
    [switch]$DownloadArtifact,
    [string]$OutDir = "out\ci-build"
)

$ErrorActionPreference = "Stop"
if (-not (Get-Command "gh" -ErrorAction SilentlyContinue)) {
    Write-Error "GitHub CLI (gh) not found. Install via: winget install GitHub.cli"
    exit 1
}

Write-Host "Triggering Windows CI & Milestone Gate on GitHub Actions..." -ForegroundColor Cyan
gh workflow run ci-windows.yml -f build_release=true
Start-Sleep -Seconds 4

$runId = gh run list --workflow=ci-windows.yml --limit 1 --json databaseId --jq '.[0].databaseId'
Write-Host "Watching GitHub Actions run #$runId ..." -ForegroundColor Cyan
gh run watch $runId --exit-status

if ($DownloadArtifact) {
    if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    gh run download $runId --name MikuMikuNEXT-windows-x64 --dir $OutDir
    Write-Host "Downloaded Windows binaries to $OutDir" -ForegroundColor Green
}
