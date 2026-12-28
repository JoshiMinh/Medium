# Copyright © 2026 StackBase Inc. All rights reserved.
# Temporary: times the app at several commits, to find what made it slow on Windows.
#Requires -Version 7
$env:MEDIUM_SOFTWARE_GPU = '1'
$media = "$env:RUNNER_TEMP\diagnose"
New-Item -ItemType Directory -Force $media | Out-Null
$ffmpeg = "$env:RUNNER_TEMP\$env:FFMPEG_TOOL\bin\ffmpeg.exe"
& $ffmpeg -v error -y -f lavfi -i sine=duration=20 "$media\song.flac"
& $ffmpeg -v error -y -f lavfi -i testsrc2=size=640x360:rate=30:duration=20 -pix_fmt yuv420p "$media\video.mp4"
& $ffmpeg -v error -y -f lavfi -i testsrc2=size=640x360 -frames:v 1 "$media\picture.png"
$cases = [ordered]@{ none = @(); song = @("$media\song.flac"); video = @("$media\video.mp4"); picture = @("$media\picture.png") }

# The bad one first, then the last good one, then session 1 step by step.
foreach ($commit in 'ce5a9a8', '82936c4', '17231df', '4aa8066', '02fea0b', '1f18d6e', '10c11e0') {
    git checkout -q --force $commit
    cargo build -q -p medium --locked 2>&1 | Out-Null
    if ($LASTEXITCODE) { Write-Host "RESULT $commit does not build"; continue }
    foreach ($name in $cases.Keys) {
        $arguments = @('--background', '--stats', '--exit-after', '3') + $cases[$name]
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $run = Start-Process target\debug\medium.exe -ArgumentList $arguments -PassThru -NoNewWindow `
            -RedirectStandardOutput "$media\out.txt" -RedirectStandardError "$media\err.txt"
        $ended = $run.WaitForExit(120000)
        if (-not $ended) { $run.Kill() }
        Write-Host ("RESULT {0} {1}: {2:N1} s{3}" -f $commit, $name, $clock.Elapsed.TotalSeconds, $(if ($ended) { '' } else { ' (killed)' }))
        Get-Content "$media\out.txt", "$media\err.txt" | ForEach-Object { Write-Host "    $_" }
    }
}
