# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Compares Medium, mpv and Windows Photos on the same files: how long until the window shows, how
# much memory is used and how much processor. Close all three first, and other programs too.
#
#   pwsh -ExecutionPolicy Bypass -File tools\bench\compare.ps1 -Video film.mkv -Picture photo.jpg
#
# Use a video of a minute or longer, and pictures that Photos can open. It also runs in Windows
# PowerShell 5.1. Windows open on the screen: do not touch them while it runs.
#
# Not measured: the time until the first picture is drawn, and dropped frames. A window that shows
# sooner may still be empty, so look at the screen too. Medium keeps its history as usual.

[CmdletBinding()]
param(
    [string]$Video,
    [string]$Picture,
    [string]$Medium,
    [string]$Mpv = 'mpv.exe',
    [int]$Runs = 5,
    # How long each app is left alone before its memory is read, in seconds.
    [int]$Settle = 5,
    # How long the processor use is watched after that, in seconds.
    [int]$Watch = 10
)

$ErrorActionPreference = 'Stop'

function Find-Program([string]$given, [string[]]$places) {
    foreach ($place in @($given) + $places) {
        if (-not $place) { continue }
        $found = Get-Command $place -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($found) { return $found.Source }
    }
}

$Medium = Find-Program $Medium @(
    "$env:LOCALAPPDATA\Programs\Medium\medium.exe",
    "$env:ProgramFiles\Medium\medium.exe",
    "$PSScriptRoot\..\..\target\release\medium.exe")
$Mpv = Find-Program $Mpv @()

# The names that the processes of each app have.
$processes = @{ Medium = @('medium'); mpv = @('mpv'); Photos = @('Photos', 'Microsoft.Photos') }

function Get-App([string]$app) {
    @(Get-Process -Name $processes[$app] -ErrorAction SilentlyContinue)
}

function Stop-App([string]$app) {
    Get-App $app | Stop-Process -Force -ErrorAction SilentlyContinue
    $until = (Get-Date).AddSeconds(10)
    while ((Get-App $app).Count -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 100 }
    # Lets the system give back what the app held.
    Start-Sleep -Seconds 1
}

# Opens a file in an app, or the app alone when there is none.
function Start-App([string]$app, [string]$file) {
    switch ($app) {
        'Medium' {
            if ($file) { Start-Process $Medium -ArgumentList "`"$file`"" }
            else { Start-Process $Medium }
        }
        'mpv' {
            # Without the settings of the user, and the file stays open until the app is closed.
            $arguments = @('--no-config', '--hwdec=auto-safe', '--force-window=yes')
            if ($file) { $arguments += @('--loop-file=inf', '--image-display-duration=inf', "`"$file`"") }
            else { $arguments += '--idle=yes' }
            Start-Process $Mpv -ArgumentList $arguments
        }
        'Photos' {
            if ($file) { Start-Process "ms-photos:viewer?fileName=$([uri]::EscapeDataString($file))" }
            else { Start-Process 'ms-photos:' }
        }
    }
}

# The memory that Task Manager shows for an app, in MB.
function Get-Memory([int[]]$ids) {
    $rows = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process |
        Where-Object { $ids -contains $_.IDProcess }
    ($rows | Measure-Object -Property WorkingSetPrivate -Sum).Sum / 1MB
}

function Get-ProcessorTime([string]$app) {
    $seconds = 0.0
    foreach ($process in Get-App $app) {
        if ($process.TotalProcessorTime) { $seconds += $process.TotalProcessorTime.TotalSeconds }
    }
    $seconds
}

function Measure-Once([string]$app, [string]$file) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-App $app $file
    $shown = $null
    while (-not $shown -and $clock.Elapsed.TotalSeconds -lt 15) {
        if (Get-App $app | Where-Object { $_.MainWindowHandle -ne 0 }) {
            $shown = $clock.Elapsed.TotalMilliseconds
        }
        else { Start-Sleep -Milliseconds 5 }
    }
    Start-Sleep -Seconds $Settle
    $running = Get-App $app
    if (-not $running.Count) { throw "$app is not running. Can it open $file?" }
    $memory = Get-Memory $running.Id
    $before = Get-ProcessorTime $app
    $watched = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $Watch
    $used = (Get-ProcessorTime $app) - $before
    $processor = 100 * $used / $watched.Elapsed.TotalSeconds / [Environment]::ProcessorCount
    Stop-App $app
    [pscustomobject]@{ Shown = $shown; Memory = $memory; Processor = $processor }
}

# The middle value, which one slow run does not move.
function Get-Median($values) {
    $sorted = @($values | Where-Object { $null -ne $_ } | Sort-Object)
    if (-not $sorted.Count) { return $null }
    $half = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$half] } else { ($sorted[$half - 1] + $sorted[$half]) / 2 }
}

function Format-Number($value, [string]$format) {
    if ($null -eq $value) { 'n/a' } else { $value.ToString($format) }
}

$apps = @()
if ($Medium) { $apps += 'Medium' } else { Write-Warning 'Medium was not found. Give -Medium.' }
if ($Mpv) { $apps += 'mpv' } else { Write-Warning 'mpv was not found. Give -Mpv.' }
if (Get-AppxPackage -Name Microsoft.Windows.Photos) { $apps += 'Photos' }
else { Write-Warning 'Windows Photos is not installed.' }

foreach ($app in $apps) {
    # Never closes what the user has open.
    if ((Get-App $app).Count) { throw "Close $app first." }
}

# Photos is compared with pictures and on its own, not with videos.
$cases = @(@{ Name = 'No file'; File = $null; Apps = $apps })
if ($Video) {
    $cases += @{ Name = 'Video'; File = (Resolve-Path -LiteralPath $Video).ProviderPath
        Apps = @($apps | Where-Object { $_ -ne 'Photos' }) }
}
if ($Picture) {
    $cases += @{ Name = 'Picture'; File = (Resolve-Path -LiteralPath $Picture).ProviderPath
        Apps = $apps }
}

$results = foreach ($case in $cases) {
    foreach ($app in $case.Apps) {
        Write-Host "$($case.Name): $app"
        # The first run reads everything from the disk, so it does not count.
        $null = Measure-Once $app $case.File
        $taken = @(1..$Runs | ForEach-Object { Measure-Once $app $case.File })
        [pscustomobject]@{
            Case            = $case.Name
            App             = $app
            'Window (ms)'   = Format-Number (Get-Median $taken.Shown) 'F0'
            'Memory (MB)'   = Format-Number (Get-Median $taken.Memory) 'F0'
            'Processor (%)' = Format-Number (Get-Median $taken.Processor) 'F1'
        }
    }
}

$results | Format-Table -AutoSize
$results | Export-Csv -NoTypeInformation -Path compare-results.csv
Write-Host "Median of $Runs runs. Saved to $(Join-Path (Get-Location) 'compare-results.csv')."
