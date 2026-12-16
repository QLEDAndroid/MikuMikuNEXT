<#
.SYNOPSIS
  Audits token-saver health and checks for large untracked files that bloat agent context.
#>
Write-Host "=== Token Hygiene Check ===" -ForegroundColor Cyan
if (Get-Command "rtk" -ErrorAction SilentlyContinue) {
    rtk gain
} else {
    Write-Host "[WARN] rtk not installed. Run .\scripts\setup-windows.ps1" -ForegroundColor Yellow
}

Write-Host "Checking for large files outside vendor/ and target/ (>500KB):" -ForegroundColor Cyan
Get-ChildItem -Recurse -File | Where-Object {
    $_.FullName -notmatch "\\(vendor|target|\.git)\\" -and $_.Length -gt 512KB
} | Select-Object FullName, @{Name="KB";Expression={[math]::Round($_.Length/1KB,1)}} | Format-Table -AutoSize
