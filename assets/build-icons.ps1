# Builds medium.ico, medium.icns and medium.png from logo.svg. Needs ImageMagick (magick).
$ErrorActionPreference = 'Stop'
$temp = Join-Path ([System.IO.Path]::GetTempPath()) "medium-icons-$PID"
New-Item -ItemType Directory -Force $temp | Out-Null

function Export-Png([int]$size, [string]$target, [double]$scale = 1, [string]$source = (Join-Path $PSScriptRoot 'logo.svg')) {
    $inner = [int][Math]::Round($size * $scale)
    magick -background none $source -resize "${inner}x${inner}" -gravity center -extent "${size}x${size}" "PNG32:$target"
    if ($LASTEXITCODE) { throw "magick failed for $target" }
}

function Write-BigEndian($stream, [int]$value) {
    $bytes = [BitConverter]::GetBytes($value)
    [Array]::Reverse($bytes)
    $stream.Write($bytes, 0, 4)
}

# Stores the pictures of 128 pixels and more as PNG inside an .ico file. ImageMagick leaves some of
# them uncompressed, which is most of the file, and the program carries it. The pixels stay the same.
function Compress-IcoPictures([string]$path) {
    $icon = [System.IO.File]::ReadAllBytes($path)
    $count = [BitConverter]::ToUInt16($icon, 4)
    $pictures = foreach ($i in 0..($count - 1)) {
        $entry = 6 + 16 * $i
        $size = [BitConverter]::ToUInt32($icon, $entry + 8)
        $at = [BitConverter]::ToUInt32($icon, $entry + 12)
        $data = [byte[]]::new($size)
        [Array]::Copy($icon, $at, $data, 0, $size)
        # A width of 0 means 256. A PNG starts with the byte 0x89.
        $large = $icon[$entry] -eq 0 -or $icon[$entry] -ge 128
        if ($large -and $data[0] -ne 0x89) {
            $png = Join-Path $temp "entry-$i.png"
            magick "${path}[$i]" -strip "PNG32:$png"
            if ($LASTEXITCODE) { throw "magick failed for $path" }
            $data = [System.IO.File]::ReadAllBytes($png)
        }
        @{ Head = $icon[$entry..($entry + 7)]; Data = $data }
    }
    # A 6-byte header, then 16 bytes per picture: 8 that stay, its size and its position.
    $out = [System.IO.MemoryStream]::new()
    $writer = [System.IO.BinaryWriter]::new($out)
    $writer.Write($icon, 0, 6)
    $at = 6 + 16 * $count
    foreach ($picture in $pictures) {
        $writer.Write([byte[]]$picture.Head)
        $writer.Write([uint32]$picture.Data.Length)
        $writer.Write([uint32]$at)
        $at += $picture.Data.Length
    }
    foreach ($picture in $pictures) { $writer.Write([byte[]]$picture.Data) }
    [System.IO.File]::WriteAllBytes($path, $out.ToArray())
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
    Compress-IcoPictures (Join-Path $PSScriptRoot 'medium.ico')

    # The icon of files that Windows opens with Medium: the logo without its tile, as large as it
    # fits, with a dark edge so that it shows on light backgrounds too.
    $logo = Get-Content -Raw (Join-Path $PSScriptRoot 'logo.svg')
    $bare = $logo -replace '(?s)\s*<!-- Background tile -->\s*<path[^>]*/>', '' `
        -replace 'viewBox="[^"]*"', 'viewBox="168 179 814 814"' `
        -replace '(<path fill="#(?:FAFAFA|D4D4D8|A1A1AA)")', '$1 stroke="#27272A" stroke-width="28" stroke-linejoin="round"'
    if ($bare -eq $logo -or $bare.Contains('Background tile')) { throw 'logo.svg no longer has the expected tile' }
    $bareFile = Join-Path $temp 'file.svg'
    [System.IO.File]::WriteAllText($bareFile, $bare)
    $fileInputs = foreach ($s in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
        $file = Join-Path $temp "file-$s.png"
        Export-Png $s $file 1 $bareFile
        $file
    }
    magick $fileInputs (Join-Path $PSScriptRoot 'medium-file.ico')
    if ($LASTEXITCODE) { throw 'magick failed for medium-file.ico' }
    Compress-IcoPictures (Join-Path $PSScriptRoot 'medium-file.ico')

    # The images of the Windows setup: the tall one of its first and last page, and the small one at
    # the top of the others. Three sizes each, for the scales of screens. BMP, which every version
    # of Inno Setup reads.
    $images = Join-Path $PSScriptRoot '..\packaging\windows\images'
    New-Item -ItemType Directory -Force $images | Out-Null
    # With forward slashes, because ImageMagick takes a backslash in a font's path for a mark.
    $fonts = (Resolve-Path (Join-Path $PSScriptRoot '..\crates\ui\ui\fonts')).Path -replace '\\', '/'
    foreach ($scale in 1, 1.5, 2) {
        $wide, $high, $tile = [int](164 * $scale), [int](314 * $scale), [int](96 * $scale)
        $badge = Join-Path $temp "badge-$tile.png"
        Export-Png $tile $badge
        magick -size "${wide}x${high}" 'xc:#18181B' $badge -gravity north -geometry "+0+$([int](64 * $scale))" -composite `
            -font "$fonts/Inter-SemiBold.ttf" -fill '#FAFAFA' -pointsize ([int](26 * $scale)) `
            -annotate "+0+$([int](180 * $scale))" 'Medium' `
            -font "$fonts/Inter-Regular.ttf" -fill '#B4B4BC' -pointsize ([int](12 * $scale)) `
            -annotate "+0+$([int](222 * $scale))" "Video, music`nand pictures" `
            "BMP3:$(Join-Path $images "wizard-$wide.bmp")"
        if ($LASTEXITCODE) { throw 'magick failed for the setup image' }

        # A square without round corners, so that it needs no see-through parts.
        $small = [int](55 * $scale)
        $badge = Join-Path $temp "small-$small.png"
        Export-Png $small $badge
        magick -size "${small}x${small}" 'xc:#27272A' $badge -composite "BMP3:$(Join-Path $images "wizard-small-$small.bmp")"
        if ($LASTEXITCODE) { throw 'magick failed for the small setup image' }
    }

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
