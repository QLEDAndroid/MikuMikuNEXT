<#
.SYNOPSIS
  Check & Recheck Verification Gate runner for MikuMikuNEXT.
#>
param(
    [string]$Milestone = "M0"
)

$ErrorActionPreference = "Stop"
$useRtk = [bool](Get-Command "rtk" -ErrorAction SilentlyContinue)

function Run-Cmd([string]$cmd, [string[]]$argsList) {
    Write-Host ">> $cmd $($argsList -join ' ')" -ForegroundColor Cyan
    if ($useRtk) {
        & rtk $cmd @argsList
    } else {
        & $cmd @argsList
    }
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Gate $Milestone FAILED at: $cmd $($argsList -join ' ')"
        exit $LASTEXITCODE
    }
}

Write-Host "=== Verify Gate: $Milestone ===" -ForegroundColor Green
Run-Cmd "cargo" @("fmt", "--all", "--", "--check")
Run-Cmd "cargo" @("clippy", "--workspace", "--all-targets", "--", "-D", "warnings")
Run-Cmd "cargo" @("test", "--workspace")
Write-Host "=== Gate $Milestone PASSED ===" -ForegroundColor Green
