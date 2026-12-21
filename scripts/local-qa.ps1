<#
.SYNOPSIS
  Automated real-model QA & benchmark runner for MikuMikuNEXT.
  Downloads release binaries (unless -SkipDownload) and runs `mmn qa` on available local models.
#>
param(
    [string]$Tag = "m3-dev",
    [switch]$SkipDownload,
    [string]$Motion = ""
)

$ErrorActionPreference = "Stop"

if (-not $SkipDownload) {
    Write-Host "Downloading $Tag binaries via gh release download..." -ForegroundColor Cyan
    gh release download $Tag --pattern "*.exe" --clobber
}

$mmnExe = ".\mmn.exe"
if (-not (Test-Path $mmnExe)) {
    Write-Error "mmn.exe not found in current directory."
    exit 1
}

# Auto-discover a real dance VMD if -Motion was not explicitly supplied.
if ([string]::IsNullOrWhiteSpace($Motion)) {
    $motionDir = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Motion"
    $preferred = Join-Path $motionDir "mmd_PatchworkStaccato2020REMAKE_motion.vmd"
    if (Test-Path $preferred) {
        $Motion = $preferred
    } elseif (Test-Path $motionDir) {
        $firstVmd = Get-ChildItem -Path $motionDir -Filter "*.vmd" -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($firstVmd) { $Motion = $firstVmd.FullName }
    }
}
if (-not [string]::IsNullOrWhiteSpace($Motion)) {
    Write-Host "Using dance VMD for YYB Miku QA: $Motion" -ForegroundColor Cyan
}

$models = @(
    @{ Name = "Miku_Hatsune.pmd"; Path = "D:\Aniamtion\MikuMikuNEXT\tools\legacy-mmd\MikuMikuDance_v932x64\UserFile\Model\Miku_Hatsune.pmd"; UseMotion = $false },
    @{ Name = "PDAFT_Miku.pmx"; Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\PDAFT Default Miku\PDAFT Miku.pmx"; UseMotion = $false },
    @{ Name = "YYB_Miku_10th.pmx"; Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\YYB Hatsune Miku_10th\YYB Hatsune Miku_10th_v1.02.pmx"; UseMotion = $true }
)

$rows = @()
$anyFailed = $false

foreach ($m in $models) {
    if (-not (Test-Path $m.Path)) {
        Write-Host "Skipping missing model: $($m.Path)" -ForegroundColor Yellow
        continue
    }
    $outDir = Join-Path "qa_out" ($m.Name -replace '[^a-zA-Z0-9_.-]', '_')
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null

    $qaArgs = @("qa", "--model", $m.Path, "--frames", "150", "--hz", "60", "--out-dir", $outDir, "--snapshot-frames", "0,30,90,149", "--width", "960", "--height", "540", "--overlay")
    if ($m.UseMotion -and -not [string]::IsNullOrWhiteSpace($Motion) -and (Test-Path $Motion)) {
        $videoPath = Join-Path $outDir "preview.mp4"
        $qaArgs += @("--motion", $Motion, "--video", $videoPath)
    }

    & $mmnExe @qaArgs
    $exitCode = $LASTEXITCODE
    $reportPath = Join-Path $outDir "report.json"
    if (Test-Path $reportPath) {
        $r = Get-Content $reportPath -Raw -Encoding UTF8 | ConvertFrom-Json
        $status = if ($r.passed -and $exitCode -eq 0) { "PASS" } else { "FAIL" }
        if ($status -eq "FAIL") { $anyFailed = $true }
        $rows += [PSCustomObject]@{
            Model          = $m.Name
            AvgFPS         = [math]::Round($r.effective_fps, 1)
            PhysicsMs      = [math]::Round($r.physics_ms_avg, 2)
            MaxDrift       = [math]::Round($r.max_bone_drift_ratio, 3)
            LockedStretch  = [math]::Round($r.max_locked_joint_stretch, 4)
            NaNs           = $r.nan_or_inf_bones
            Adapter        = $r.adapter
            Status         = $status
        }
    } else {
        $anyFailed = $true
        $rows += [PSCustomObject]@{
            Model = $m.Name; AvgFPS = 0; PhysicsMs = 0; MaxDrift = 0; LockedStretch = 0; NaNs = -1; Adapter = ""; Status = "FAIL"
        }
    }
}

Write-Host "`n=== MikuMikuNEXT Real-Model QA Scorecard ===" -ForegroundColor Cyan
$rows | Format-Table -AutoSize

if ($anyFailed) { exit 1 }
