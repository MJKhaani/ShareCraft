# Native Windows 11 x64 MSIX preview, unsigned unless an explicit signing
# certificate is selected. No certificate generation or trust-store changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$Logo = (Join-Path $PSScriptRoot '../../resources/logo.png'),
    [string]$Output = 'windows-msix',
    [ValidatePattern('^\d+\.\d+\.\d+\.\d+$')][string]$Version = '0.1.0.0',
    [string]$Publisher = 'CN=ShareCraft Development',
    [string]$CertificateThumbprint,
    [string]$TimestampUrl
)
$ErrorActionPreference = 'Stop'
function Check-Native { if ($LASTEXITCODE -ne 0) { throw "Native command failed: $LASTEXITCODE" } }
$exe = (Resolve-Path -LiteralPath $Executable).Path
$logoPath = (Resolve-Path -LiteralPath $Logo).Path
if ((Split-Path $exe -Leaf) -ine 'sharecraft-desktop.exe') { throw 'Expected native sharecraft-desktop.exe' }
$parsedVersion = [version]$Version
if ($parsedVersion.Major -lt 1 -and $parsedVersion.Minor -eq 0 -and $parsedVersion.Build -eq 0 -and $parsedVersion.Revision -eq 0) { throw 'Package version must not be zero' }
if (@($parsedVersion.Major,$parsedVersion.Minor,$parsedVersion.Build,$parsedVersion.Revision) | Where-Object { $_ -gt 65535 }) { throw 'MSIX version components must be at most 65535' }
$certificate = $null
if ($TimestampUrl -and (-not $CertificateThumbprint -or $TimestampUrl -notmatch '^https://[^\s]+
if ($CertificateThumbprint) {
    if ($CertificateThumbprint -notmatch '^[0-9a-fA-F]{40}$') { throw 'Invalid certificate thumbprint' }
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
    if (-not $certificate.HasPrivateKey -or $certificate.Subject -cne $Publisher) {
        throw 'Signing certificate must have a private key and match the package publisher'
    }
}
$null = New-Item -ItemType Directory -Path $Output -Force
$outputPath = (Resolve-Path -LiteralPath $Output).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("sharecraft-msix-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
try {
    $layout = Join-Path $work 'layout'
    $assets = Join-Path $layout 'Assets'
    $null = New-Item -ItemType Directory -Path $assets -Force
    Add-Type -AssemblyName System.Drawing
    $source = [Drawing.Image]::FromFile($logoPath)
    try {
        $sizes = @{ 'StoreLogo.png'=50; 'Square150x150Logo.png'=150; 'Square44x44Logo.png'=44; 'Icon256.png'=256 }
        foreach ($name in $sizes.Keys) {
            $size = $sizes[$name]
            $bitmap = [Drawing.Bitmap]::new($size,$size,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.Clear([Drawing.Color]::Transparent)
                $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $scale = [Math]::Min($size / $source.Width, $size / $source.Height)
                $width = [int][Math]::Round($source.Width * $scale)
                $height = [int][Math]::Round($source.Height * $scale)
                $graphics.DrawImage($source,[Drawing.Rectangle]::new([int](($size-$width)/2),[int](($size-$height)/2),$width,$height))
                $bitmap.Save((Join-Path $assets $name),[Drawing.Imaging.ImageFormat]::Png)
            } finally { $graphics.Dispose(); $bitmap.Dispose() }
        }
    } finally { $source.Dispose() }
    # A Windows ICO with one PNG-compressed 256x256 icon.
    $icon = Join-Path $work 'ShareCraft.ico'
    $png = [IO.File]::ReadAllBytes((Join-Path $assets 'Icon256.png'))
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($icon))
    try {
        $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]1)
        $writer.Write([byte]0); $writer.Write([byte]0); $writer.Write([byte]0); $writer.Write([byte]0)
        $writer.Write([uint16]1); $writer.Write([uint16]32)
        $writer.Write([uint32]$png.Length); $writer.Write([uint32]22); $writer.Write($png)
    } finally { $writer.Dispose() }
    $build = Join-Path $work 'build'
    & cmake -S $PSScriptRoot -B $build -A x64 "-DSHARECRAFT_ICON=$icon"
    Check-Native
    & cmake --build $build --config Release
    Check-Native
    & ctest --test-dir $build -C Release --output-on-failure
    Check-Native
    Copy-Item -LiteralPath $exe -Destination (Join-Path $layout 'sharecraft-desktop.exe')
    Copy-Item -LiteralPath (Join-Path $build 'Release/ShareCraftCommand.dll') -Destination $layout
    $template = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Package.appxmanifest.in') -Raw
    $manifest = $template.Replace('@PUBLISHER@',[Security.SecurityElement]::Escape($Publisher)).Replace('@VERSION@',$Version)
    [IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'),$manifest,[Text.UTF8Encoding]::new($false))
    $sdkRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $sdk = Get-ChildItem -LiteralPath $sdkRoot -Directory |
        Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' -and (Test-Path (Join-Path $_.FullName 'x64/makeappx.exe')) } |
        Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
    if (-not $sdk) { throw 'Windows SDK MakeAppx not found' }
    $makeappx = Join-Path $sdk.FullName 'x64/makeappx.exe'
    $package = Join-Path $outputPath 'ShareCraft-x64.msix'
    # Build and verify in the private work directory before publishing.
    $candidate = Join-Path $work 'ShareCraft-x64.msix'
    & $makeappx pack /d $layout /p $candidate /o
    Check-Native
    # Native SDK validation remains enabled (no /nv).
    if ($certificate) {
        $signtool = Join-Path $sdk.FullName 'x64/signtool.exe'
        $signArgs = @('sign','/sha1',$CertificateThumbprint,'/fd','SHA256')
        if ($TimestampUrl) { $signArgs += @('/tr',$TimestampUrl,'/td','SHA256') }
        & $signtool @signArgs $candidate
        Check-Native
        $verifyArgs = @('verify','/pa')
        if ($TimestampUrl) { $verifyArgs += '/tw' }
        & $signtool @verifyArgs $candidate
        Check-Native
    } else {
        Write-Warning 'Unsigned development MSIX. Sign with a trusted publisher certificate before installation.'
    }
    # Stage on the output volume; replace only after successful SDK validation/signing.
    $staged = Join-Path $outputPath ('.ShareCraft-' + [Guid]::NewGuid().ToString('N') + '.msix')
    try {
        Copy-Item -LiteralPath $candidate -Destination $staged
        if ([IO.File]::Exists($package)) { [IO.File]::Replace($staged,$package,$null) }
        else { [IO.File]::Move($staged,$package) }
    } finally {
        if ([IO.File]::Exists($staged)) { [IO.File]::Delete($staged) }
    }
    Write-Output $package
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
)) { throw 'Timestamping requires a certificate and HTTPS timestamp URL' }
if ($CertificateThumbprint) {
    if ($CertificateThumbprint -notmatch '^[0-9a-fA-F]{40}$') { throw 'Invalid certificate thumbprint' }
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
    if (-not $certificate.HasPrivateKey -or $certificate.Subject -cne $Publisher) {
        throw 'Signing certificate must have a private key and match the package publisher'
    }
}
$null = New-Item -ItemType Directory -Path $Output -Force
$outputPath = (Resolve-Path -LiteralPath $Output).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("sharecraft-msix-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
try {
    $layout = Join-Path $work 'layout'
    $assets = Join-Path $layout 'Assets'
    $null = New-Item -ItemType Directory -Path $assets -Force
    Add-Type -AssemblyName System.Drawing
    $source = [Drawing.Image]::FromFile($logoPath)
    try {
        $sizes = @{ 'StoreLogo.png'=50; 'Square150x150Logo.png'=150; 'Square44x44Logo.png'=44; 'Icon256.png'=256 }
        foreach ($name in $sizes.Keys) {
            $size = $sizes[$name]
            $bitmap = [Drawing.Bitmap]::new($size,$size,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.Clear([Drawing.Color]::Transparent)
                $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $scale = [Math]::Min($size / $source.Width, $size / $source.Height)
                $width = [int][Math]::Round($source.Width * $scale)
                $height = [int][Math]::Round($source.Height * $scale)
                $graphics.DrawImage($source,[Drawing.Rectangle]::new([int](($size-$width)/2),[int](($size-$height)/2),$width,$height))
                $bitmap.Save((Join-Path $assets $name),[Drawing.Imaging.ImageFormat]::Png)
            } finally { $graphics.Dispose(); $bitmap.Dispose() }
        }
    } finally { $source.Dispose() }
    # A Windows ICO with one PNG-compressed 256x256 icon.
    $icon = Join-Path $work 'ShareCraft.ico'
    $png = [IO.File]::ReadAllBytes((Join-Path $assets 'Icon256.png'))
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($icon))
    try {
        $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]1)
        $writer.Write([byte]0); $writer.Write([byte]0); $writer.Write([byte]0); $writer.Write([byte]0)
        $writer.Write([uint16]1); $writer.Write([uint16]32)
        $writer.Write([uint32]$png.Length); $writer.Write([uint32]22); $writer.Write($png)
    } finally { $writer.Dispose() }
    $build = Join-Path $work 'build'
    & cmake -S $PSScriptRoot -B $build -A x64 "-DSHARECRAFT_ICON=$icon"
    Check-Native
    & cmake --build $build --config Release
    Check-Native
    & ctest --test-dir $build -C Release --output-on-failure
    Check-Native
    Copy-Item -LiteralPath $exe -Destination (Join-Path $layout 'sharecraft-desktop.exe')
    Copy-Item -LiteralPath (Join-Path $build 'Release/ShareCraftCommand.dll') -Destination $layout
    $template = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Package.appxmanifest.in') -Raw
    $manifest = $template.Replace('@PUBLISHER@',[Security.SecurityElement]::Escape($Publisher)).Replace('@VERSION@',$Version)
    [IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'),$manifest,[Text.UTF8Encoding]::new($false))
    $sdkRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $sdk = Get-ChildItem -LiteralPath $sdkRoot -Directory |
        Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' -and (Test-Path (Join-Path $_.FullName 'x64/makeappx.exe')) } |
        Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
    if (-not $sdk) { throw 'Windows SDK MakeAppx not found' }
    $makeappx = Join-Path $sdk.FullName 'x64/makeappx.exe'
    $package = Join-Path $outputPath 'ShareCraft-x64.msix'
    # Build and verify in the private work directory before publishing.
    $candidate = Join-Path $work 'ShareCraft-x64.msix'
    & $makeappx pack /d $layout /p $candidate /o
    Check-Native
    # Native SDK validation remains enabled (no /nv).
    if ($certificate) {
        $signtool = Join-Path $sdk.FullName 'x64/signtool.exe'
        & $signtool sign /sha1 $CertificateThumbprint /fd SHA256 $candidate
        Check-Native
        & $signtool verify /pa $candidate
        Check-Native
    } else {
        Write-Warning 'Unsigned development MSIX. Sign with a trusted publisher certificate before installation.'
    }
    # Stage on the output volume; replace only after successful SDK validation/signing.
    $staged = Join-Path $outputPath ('.ShareCraft-' + [Guid]::NewGuid().ToString('N') + '.msix')
    try {
        Copy-Item -LiteralPath $candidate -Destination $staged
        if ([IO.File]::Exists($package)) { [IO.File]::Replace($staged,$package,$null) }
        else { [IO.File]::Move($staged,$package) }
    } finally {
        if ([IO.File]::Exists($staged)) { [IO.File]::Delete($staged) }
    }
    Write-Output $package
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
