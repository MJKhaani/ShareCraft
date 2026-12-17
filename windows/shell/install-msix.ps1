# Install a signed, trusted ShareCraft package for the current user.
# Windows enforces the package signature and publisher trust.
[CmdletBinding(SupportsShouldProcess=$true)]
param(
    [ValidateSet('Install','Remove')][string]$Action = 'Install',
    [string]$Package = (Join-Path $PSScriptRoot 'ShareCraft-x64.msix'),
    [string]$Publisher = 'CN=ShareCraft Development'
)
$ErrorActionPreference = 'Stop'
if ($Action -eq 'Remove') {
    $installed = @(Get-AppxPackage -Name 'ShareCraft.Desktop' | Where-Object { $_.Publisher -ceq $Publisher })
    foreach ($item in $installed) {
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
    try { [xml]$manifest = $reader.ReadToEnd() } finally { $reader.Dispose() }
    if ($manifest.Package.Identity.Name -cne 'ShareCraft.Desktop' -or
        $manifest.Package.Identity.Publisher -cne $Publisher -or
        $manifest.Package.Identity.ProcessorArchitecture -cne 'x64') {
        throw 'Unexpected package identity, publisher or architecture'
    }
} finally { $zip.Dispose() }
if ($PSCmdlet.ShouldProcess($path,'Install ShareCraft MSIX')) {
    Add-AppxPackage -Path $path
}
