# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Builds the package for the Microsoft Store, target\package\Medium-<version>.msix, from what
# build.ps1 left in target\package\Medium, so run that first. The Store signs it.
#
# Name, Publisher and PublisherDisplayName are on the "Product identity" page of the product in
# Partner Center, and DisplayName is the name reserved there. The Store takes no other values.
# Needs ImageMagick and the Windows SDK.

#Requires -Version 7
param(
    [string]$Name = 'StackBase.Medium',
    [string]$Publisher = 'CN=StackBase',
    [string]$PublisherDisplayName = 'StackBase',
    [string]$DisplayName = 'Medium'
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
Set-Location $root

$package = "$root\target\package"
if (-not (Test-Path "$package\Medium\medium.exe")) { throw 'Run packaging\windows\build.ps1 first.' }

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $makeappx) { throw 'makeappx is missing: install the Windows SDK.' }

$folder = "$package\store"
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
Copy-Item -Recurse "$package\Medium" $folder
# What only the installer registers: the thumbnails and the command for terminals.
Remove-Item "$folder\medium_thumbnails.dll", "$folder\medium-file.ico", "$folder\medium.com" -ErrorAction Ignore
Set-Content "$folder\store.txt" 'The Microsoft Store keeps this copy up to date.' -Encoding utf8

New-Item -ItemType Directory -Force "$folder\assets" | Out-Null
$logos = @{ StoreLogo = 50; Square44x44Logo = 44; Square150x150Logo = 150; FileLogo = 256 }
foreach ($logo in $logos.GetEnumerator()) {
    $size = "$($logo.Value)x$($logo.Value)"
    magick -background none "$root\assets\logo.svg" -resize $size "PNG32:$folder\assets\$($logo.Key).png"
}

$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -EQ 'medium' | Select-Object -ExpandProperty version
$types = (cargo run --release --quiet -p medium-core --example file-types -- store) -join "`n"

$manifest = Get-Content -Raw -Encoding utf8 "$PSScriptRoot\store\AppxManifest.xml"
$values = @{
    Name = $Name; Publisher = $Publisher; DisplayName = $DisplayName
    PublisherDisplayName = $PublisherDisplayName
    # The Store keeps the fourth number for itself.
    Version = "$version.0"
}
foreach ($value in $values.GetEnumerator()) {
    $manifest = $manifest.Replace("{$($value.Key)}", [Security.SecurityElement]::Escape($value.Value))
}
Set-Content "$folder\AppxManifest.xml" $manifest.Replace('{FileTypes}', $types) -Encoding utf8

$made = "$package\Medium-$version.msix"
& $makeappx.FullName pack /o /d $folder /p $made | Out-Null
'{0} ({1:N1} MB)' -f $made, ((Get-Item $made).Length / 1MB)
