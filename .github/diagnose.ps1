# Copyright © 2026 StackBase Inc. All rights reserved.
# Temporary: times a song with parts of the drawing switched off.
#Requires -Version 7
$env:MEDIUM_SOFTWARE_GPU = '1'
$media = "$env:RUNNER_TEMP\diagnose"
New-Item -ItemType Directory -Force $media | Out-Null
$ffmpeg = "$env:RUNNER_TEMP\$env:FFMPEG_TOOL\bin\ffmpeg.exe"
& $ffmpeg -v error -y -f lavfi -i sine=duration=20 "$media\song.flac"

function Set-Part($file, $old, $new) {
    $full = (Resolve-Path $file).Path
    $text = [IO.File]::ReadAllText($full).Replace("`r`n", "`n")
    $old = $old.Replace("`r`n", "`n")
    $new = $new.Replace("`r`n", "`n")
    if (-not $text.Contains($old)) { throw "not in $file : $old" }
    [IO.File]::WriteAllText($full, $text.Replace($old, $new))
}
$shadow = { Set-Part crates/ui/ui/main.slint 'drop-shadow-blur: 24px;' 'drop-shadow-blur: 0px;'
            Set-Part crates/ui/ui/main.slint 'drop-shadow-color: #00000059;' 'drop-shadow-color: transparent;' }
$round = { Set-Part crates/ui/ui/music.slint 'border-radius: self.width / 2;
        background: (i' 'background: (i' }
$bars = { Set-Part crates/ui/ui/music.slint 'for level[i] in root.levels: Rectangle {' 'for level[i] in []: Rectangle {
        property <float> level;' }
$variants = [ordered]@{ asis = @(); noshadow = @($shadow); squarebars = @($round); nobars = @($bars); neither = @($shadow, $round) }

foreach ($variant in $variants.Keys) {
    git checkout -q --force HEAD -- crates
    foreach ($change in $variants[$variant]) { & $change }
    $built = cargo build -q -p medium --locked 2>&1
    if ($LASTEXITCODE) { Write-Host "RESULT $variant does not build"; $built | ForEach-Object { Write-Host $_ }; continue }
    foreach ($seconds in 1) {
        $arguments = @('--background', '--stats', '--exit-after', "$seconds", "$media\song.flac")
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $run = Start-Process target\debug\medium.exe -ArgumentList $arguments -PassThru -NoNewWindow `
            -RedirectStandardOutput "$media\out.txt" -RedirectStandardError "$media\err.txt"
        $printed = $null
        while (-not $run.WaitForExit(200) -and $clock.Elapsed.TotalSeconds -lt 300) {
            if ($null -eq $printed -and (Get-Item "$media\out.txt").Length) { $printed = $clock.Elapsed.TotalSeconds }
        }
        if (-not $run.HasExited) { $run.Kill() }
        Get-Content "$media\out.txt", "$media\err.txt" | Where-Object { $_ -match "interface|shaders|art|position|window|warn" } | ForEach-Object { Write-Host "    $variant | $_" }
        Write-Host ("RESULT {0} exit-after {1}: {2:N1} s, stats printed at {3:N1} s" -f $variant, $seconds, $clock.Elapsed.TotalSeconds, $printed)
    }
}
git checkout -q --force HEAD -- crates
