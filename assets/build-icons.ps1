# Builds medium.ico, medium.icns and medium.png from logo.svg. Needs ImageMagick (magick).
$ErrorActionPreference = 'Stop'
$temp = Join-Path ([System.IO.Path]::GetTempPath()) "medium-icons-$PID"
New-Item -ItemType Directory -Force $temp | Out-Null

function Export-Png([int]$size, [string]$target, [double]$scale = 1) {
    $inner = [int][Math]::Round($size * $scale)
    magick -background none (Join-Path $PSScriptRoot 'logo.svg') -resize "${inner}x${inner}" -gravity center -extent "${size}x${size}" "PNG32:$target"
    if ($LASTEXITCODE) { throw "magick failed for $target" }
}

function Write-BigEndian($stream, [int]$value) {
    $bytes = [BitConverter]::GetBytes($value)
    [Array]::Reverse($bytes)
    $stream.Write($bytes, 0, 4)
}

try {
    # Windows
    $icoInputs = foreach ($s in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
        $file = Join-Path $temp "$s.png"
        Export-Png $s $file
        $file
    }
    magick $icoInputs (Join-Path $PSScriptRoot 'medium.ico')
    if ($LASTEXITCODE) { throw 'magick failed for medium.ico' }

    # Linux (logo.svg itself is the scalable icon)
    Export-Png 256 (Join-Path $PSScriptRoot 'medium.png')

    # macOS: the tile is 824 of 1024, with transparent padding around it.
    # An .icns file is a header followed by tagged PNG entries.
    $scale = (824 / 1024) * (1148 / 1144)
    $entries = [ordered]@{ icp4 = 16; icp5 = 32; ic11 = 32; ic12 = 64; ic07 = 128; ic13 = 256; ic08 = 256; ic14 = 512; ic09 = 512; ic10 = 1024 }
    $body = [System.IO.MemoryStream]::new()
    foreach ($e in $entries.GetEnumerator()) {
        $file = Join-Path $temp "mac-$($e.Value).png"
        Export-Png $e.Value $file $scale
        $data = [System.IO.File]::ReadAllBytes($file)
        $body.Write([System.Text.Encoding]::ASCII.GetBytes($e.Key), 0, 4)
        Write-BigEndian $body ($data.Length + 8)
        $body.Write($data, 0, $data.Length)
    }
    $icns = [System.IO.MemoryStream]::new()
    $icns.Write([System.Text.Encoding]::ASCII.GetBytes('icns'), 0, 4)
    Write-BigEndian $icns ($body.Length + 8)
    $body.WriteTo($icns)
    [System.IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'medium.icns'), $icns.ToArray())
}
finally {
    Remove-Item -Recurse -Force $temp
}
