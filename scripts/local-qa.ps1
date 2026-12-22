<#
.SYNOPSIS
  Full-Aspect Automated QA Suite for MikuMikuNEXT.
  Runs Physics-Short (Snow/PDAFT/YYB/Elsa), Timestep-Parity (30Hz vs 60Hz),
  Shader-5Pack Pixel Audit (white spec clipping / solid-white missing tex),
  and IK/Sidecar (`import-emd` no-placeholder + visible=false) checks.
  Exits non-zero on any failure.
#>
param(
    [string]$Tag = "m4-dev",
    [switch]$SkipDownload,
    [switch]$IncludeDeep,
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

if ([string]::IsNullOrWhiteSpace($Motion)) {
    $motionDir = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Motion"
    $preferred = Join-Path $motionDir "PV759 - Yellow\30fps Motion T Pose.vmd"
    if (Test-Path $preferred) {
        $Motion = $preferred
    } elseif (Test-Path $motionDir) {
        $firstVmd = Get-ChildItem -Path $motionDir -Filter "*.vmd" -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($firstVmd) { $Motion = $firstVmd.FullName }
    }
}

$models = @(
    @{ Name = "Miku_Hatsune.pmd";    Path = "D:\Aniamtion\MikuMikuNEXT\tools\legacy-mmd\MikuMikuDance_v932x64\UserFile\Model\Miku_Hatsune.pmd"; UseMotion = $false },
    @{ Name = "PDAFT_Miku.pmx";      Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\PDAFT Default Miku\PDAFT Miku.pmx"; UseMotion = $false },
    @{ Name = "YYB_Miku_10th.pmx";   Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\YYB Hatsune Miku_10th\YYB Hatsune Miku_10th_v1.02.pmx"; UseMotion = $true },
    @{ Name = "Snow_Miku_2022.pmx";  Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\Sour Snow Miku 2022\Sour Snow Miku 2022.pmx"; UseMotion = $false },
    @{ Name = "KH3_Elsa.pmx";        Path = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\KH3 Elsa\Elsa.pmx"; UseMotion = $false }
)

$rows = @()
$anyFailed = $false

Write-Host "`n=== [1/4] Physics-Short QA ===" -ForegroundColor Cyan
foreach ($m in $models) {
    if (-not (Test-Path $m.Path)) {
        Write-Host "Skipping missing model: $($m.Path)" -ForegroundColor Yellow
        continue
    }
    $outDir = Join-Path "qa_out" ($m.Name -replace '[^a-zA-Z0-9_.-]', '_')
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $qaArgs = @("qa", "--model", $m.Path, "--frames", "150", "--hz", "60", "--out-dir", $outDir, "--snapshot-frames", "0,149", "--width", "640", "--height", "480", "--overlay", "false")
    if ($m.UseMotion -and -not [string]::IsNullOrWhiteSpace($Motion) -and (Test-Path $Motion)) {
        $qaArgs += @("--motion", $Motion)
    }
    & $mmnExe @qaArgs
    $exitCode = $LASTEXITCODE
    $reportPath = Join-Path $outDir "report.json"
    if (Test-Path $reportPath) {
        $r = Get-Content $reportPath -Raw -Encoding UTF8 | ConvertFrom-Json
        $fpsOk = $true
        if ($m.Name -eq "PDAFT_Miku.pmx" -and $r.effective_fps -lt 55.0) { $fpsOk = $false }
        if ($m.Name -eq "YYB_Miku_10th.pmx" -and $r.effective_fps -lt 25.0) { $fpsOk = $false }
        $ok = ($r.passed -and $exitCode -eq 0 -and $r.nan_or_inf_bones -eq 0 -and $r.max_locked_joint_stretch -le 1.50 -and $fpsOk)
        if (-not $ok) { $anyFailed = $true }
        $rows += [PSCustomObject]@{
            Suite  = "Physics-Short"
            Target = $m.Name
            Detail = "FPS=$([math]::Round($r.effective_fps,1)) phys=$([math]::Round($r.physics_ms_avg,2))ms max_phys=$([math]::Round($r.max_frame_phys_ms,2))ms drift=$([math]::Round($r.max_bone_drift_ratio,2)) stretch=$([math]::Round($r.max_locked_joint_stretch,4)) NaN=$($r.nan_or_inf_bones)"
            Status = if ($ok) { "PASS" } else { "FAIL" }
        }
    } else {
        $anyFailed = $true
        $rows += [PSCustomObject]@{ Suite = "Physics-Short"; Target = $m.Name; Detail = "missing report.json"; Status = "FAIL" }
    }
}

Write-Host "`n=== [2/4] Timestep-Parity (30Hz vs 60Hz PDAFT) ===" -ForegroundColor Cyan
$pdaftPath = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\PDAFT Default Miku\PDAFT Miku.pmx"
if (Test-Path $pdaftPath) {
    $d30 = "qa_out\parity_30"; $d60 = "qa_out\parity_60"
    New-Item -ItemType Directory -Force -Path $d30, $d60 | Out-Null
    & $mmnExe qa --model $pdaftPath --frames 60 --hz 30 --out-dir $d30 --snapshot-frames 0 --overlay false | Out-Null
    $e30 = $LASTEXITCODE
    & $mmnExe qa --model $pdaftPath --frames 120 --hz 60 --out-dir $d60 --snapshot-frames 0 --overlay false | Out-Null
    $e60 = $LASTEXITCODE
    $r30 = Get-Content (Join-Path $d30 "report.json") -Raw -Encoding UTF8 | ConvertFrom-Json
    $r60 = Get-Content (Join-Path $d60 "report.json") -Raw -Encoding UTF8 | ConvertFrom-Json
    $driftDelta = [math]::Abs($r30.max_bone_drift_ratio - $r60.max_bone_drift_ratio)
    $ok = ($e30 -eq 0 -and $e60 -eq 0 -and $driftDelta -le 0.35 -and $r30.nan_or_inf_bones -eq 0 -and $r60.nan_or_inf_bones -eq 0)
    if (-not $ok) { $anyFailed = $true }
    $rows += [PSCustomObject]@{
        Suite  = "Timestep-Parity"
        Target = "PDAFT 30Hz vs 60Hz"
        Detail = "drift30=$([math]::Round($r30.max_bone_drift_ratio,3)) drift60=$([math]::Round($r60.max_bone_drift_ratio,3)) delta=$([math]::Round($driftDelta,3))"
        Status = if ($ok) { "PASS" } else { "FAIL" }
    }
}

Write-Host "`n=== [3/4] Shader-5Pack Pixel Audit ===" -ForegroundColor Cyan
$packs = @("raycast", "pdaft-ft", "pdmm-toon", "pjsk-sekai", "pdx-f2nd")
if (Test-Path $pdaftPath) {
    $sDir = "qa_out\shader_audit"
    New-Item -ItemType Directory -Force -Path $sDir | Out-Null
    foreach ($pk in $packs) {
        $png = Join-Path $sDir "$pk.png"
        & $mmnExe snapshot --model $pdaftPath --shader $pk --width 640 --height 480 --out $png | Out-Null
        $se = $LASTEXITCODE
        $auditJson = & $mmnExe qa-suite --image $png --max-white-pct 12.0
        $ae = $LASTEXITCODE
        $a = $auditJson | ConvertFrom-Json
        $chk = $a.checks[0]
        $ok = ($se -eq 0 -and $ae -eq 0 -and $chk.passed)
        if (-not $ok) { $anyFailed = $true }
        $rows += [PSCustomObject]@{
            Suite  = "Shader-5Pack"
            Target = $pk
            Detail = "fg=$($chk.fg_pixels) white_clip=$($chk.white_clip_pct)%"
            Status = if ($ok) { "PASS" } else { "FAIL" }
        }
    }
}

Write-Host "`n=== [4/4] IK / Sidecar (import-emd) Audit ===" -ForegroundColor Cyan
$elsaPath = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\KH3 Elsa\Elsa.pmx"
$elsaEmd = "D:\Aniamtion\MikuMikuDanceE_v932x64\UserFile\Model\KH3 Elsa\material ray.emd"
if ((Test-Path $elsaPath) -and (Test-Path $elsaEmd)) {
    $matOut = "qa_out\elsa_audit.mmnmat"
    & $mmnExe import-emd --emd $elsaEmd --model $elsaPath --out $matOut | Out-Null
    $ie = $LASTEXITCODE
    $auditJson = & $mmnExe qa-suite --mmnmat $matOut
    $ae = $LASTEXITCODE
    $a = $auditJson | ConvertFrom-Json
    $chk = $a.checks[0]
    $ok = ($ie -eq 0 -and $ae -eq 0 -and $chk.passed -and $chk.hidden_count -ge 11)
    if (-not $ok) { $anyFailed = $true }
    $rows += [PSCustomObject]@{
        Suite  = "IK/Sidecar"
        Target = "Elsa import-emd"
        Detail = "entries=$($chk.entries) hidden=$($chk.hidden_count) placeholders=$($chk.placeholders.Count)"
        Status = if ($ok) { "PASS" } else { "FAIL" }
    }
}

if ($IncludeDeep -and (Test-Path $pdaftPath) -and (Test-Path $Motion)) {
    Write-Host "`n=== [Opt] Physics-Deep+Recovery (PDAFT 3602f) ===" -ForegroundColor Cyan
    $deepDir = "qa_out\pdaft_deep"
    New-Item -ItemType Directory -Force -Path $deepDir | Out-Null
    & $mmnExe qa --model $pdaftPath --motion $Motion --frames 3602 --hz 30 --out-dir $deepDir --snapshot-frames "1163,1334,2248,3097,3601" --overlay false
    $de = $LASTEXITCODE
    $rd = Get-Content (Join-Path $deepDir "report.json") -Raw -Encoding UTF8 | ConvertFrom-Json
    $ok = ($de -eq 0 -and $rd.passed -and $rd.nan_or_inf_bones -eq 0 -and $rd.max_locked_joint_stretch -le 1.50)
    if (-not $ok) { $anyFailed = $true }
    $rows += [PSCustomObject]@{
        Suite  = "Physics-Deep"
        Target = "PDAFT 3602f"
        Detail = "max_phys=$([math]::Round($rd.max_frame_phys_ms,2))ms stretch=$([math]::Round($rd.max_locked_joint_stretch,4)) NaN=$($rd.nan_or_inf_bones)"
        Status = if ($ok) { "PASS" } else { "FAIL" }
    }
}

Write-Host "`n=== MikuMikuNEXT Full-Aspect QA Scorecard ===" -ForegroundColor Cyan
$rows | Format-Table -AutoSize

if ($anyFailed) { exit 1 }
