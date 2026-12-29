$ErrorActionPreference = 'Stop'
Install-ChocolateyPackage -PackageName 'medium' -FileType 'exe' `
    -SilentArgs '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-' `
    -Url64bit 'https://github.com/JoshiMinh/Medium/releases/download/v1.0.0/Medium-1.0.0-setup.exe' `
    -Checksum64 'aafa5229ec167612c20ae21b8f0b1f78d091da35b51cc337452eb143b387cf53' -ChecksumType64 'sha256'
