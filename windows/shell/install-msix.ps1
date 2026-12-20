# Install a signed, trusted ShareCraft package for the current user.
# Windows enforces the package signature and publisher trust.
[CmdletBinding(SupportsShouldProcess=$true)]
param(
    [ValidateSet('Install','Remove','Status')][string]$Action = 'Install',
    [string]$Package = (Join-Path $PSScriptRoot 'ShareCraft-x64.msix'),
    [string]$Publisher = 'CN=ShareCraft Development'
)
$ErrorActionPreference = 'Stop'
function Get-ShareCraftPackages {
    Get-AppxPackage -Name 'ShareCraft.Desktop' | Where-Object { $_.Publisher -ceq $Publisher }
}
if ($Action -eq 'Status') {
    $packages = @(Get-ShareCraftPackages)
    if ($packages.Count -eq 0) {
        [pscustomobject]@{ Installed = $false; Publisher = $Publisher; Version = $null; PackageFullName = $null }
    } else {
        foreach ($item in $packages) {
            [pscustomobject]@{ Installed = $true; Publisher = $item.Publisher; Version = $item.Version; PackageFullName = $item.PackageFullName }
        }
    }
    return
}
if ($Action -eq 'Remove') {
    foreach ($item in @(Get-ShareCraftPackages)) {
        if ($PSCmdlet.ShouldProcess($item.PackageFullName,'Remove ShareCraft MSIX registration')) {
            Remove-AppxPackage -Package $item.PackageFullName
        }
    }
    return
}
$path = (Resolve-Path -LiteralPath $Package).Path
# Inspect the manifest, refuse a different identity/publisher before installing.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($path)
try {
    $entry = $zip.GetEntry('AppxManifest.xml')
    if (-not $entry -or $entry.Length -gt 65536 -or -not $zip.GetEntry('AppxSignature.p7x')) {
        throw 'Package is unsigned or has no valid manifest. A trusted signature is required.'
    }
    $reader = [IO.StreamReader]::new($entry.Open())
    try {
        $settings = [System.Xml.XmlReaderSettings]::new()
        $settings.DtdProcessing = [System.Xml.DtdProcessing]::Prohibit
        $settings.XmlResolver = $null
        $settings.MaxCharactersInDocument = 65536
        $xmlReader = [System.Xml.XmlReader]::Create($reader,$settings)
        try {
            $manifest = [System.Xml.XmlDocument]::new()
            $manifest.XmlResolver = $null
            $manifest.Load($xmlReader)
        } finally { $xmlReader.Dispose() }
    } finally { $reader.Dispose() }
    if ($manifest.Package.Identity.Name -cne 'ShareCraft.Desktop' -or
        $manifest.Package.Identity.Publisher -cne $Publisher -or
        $manifest.Package.Identity.ProcessorArchitecture -cne 'x64') {
        throw 'Unexpected package identity, publisher or architecture'
    }
    $incomingVersion = [version]$manifest.Package.Identity.Version
    if ($incomingVersion.Revision -lt 0) { throw 'MSIX must have a four-part version' }
} finally { $zip.Dispose() }
$installed = @(Get-ShareCraftPackages | Sort-Object { [version]$_.Version } -Descending)
if ($installed.Count -gt 0 -and [version]$installed[0].Version -gt $incomingVersion) {
    throw "ShareCraft $($installed[0].Version) is already installed. Refusing to replace it with older package $incomingVersion."
}
if ($PSCmdlet.ShouldProcess($path,'Install ShareCraft MSIX')) {
    Add-AppxPackage -Path $path
}
