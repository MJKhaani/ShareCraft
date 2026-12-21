# GitHub-hosted Windows runner only; an explicit trusted signing PFX is required.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [Parameter(Mandatory=$true)][string]$Version,
    [Parameter(Mandatory=$true)][string]$Output
)
$ErrorActionPreference = 'Stop'
foreach ($name in @('SHARECRAFT_WINDOWS_PFX_BASE64','SHARECRAFT_WINDOWS_PFX_PASSWORD','SHARECRAFT_WINDOWS_PUBLISHER','SHARECRAFT_WINDOWS_TIMESTAMP_URL')) {
    if (-not [Environment]::GetEnvironmentVariable($name)) { throw "Missing signing configuration: $name" }
}
if ($env:SHARECRAFT_WINDOWS_TIMESTAMP_URL -notmatch '^https://[^\s]+$') { throw 'An HTTPS RFC3161 timestamp service is required' }
$work = Join-Path ([IO.Path]::GetTempPath()) ('sharecraft-sign-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
$pfx = Join-Path $work 'signer.pfx'
$existing = @(Get-ChildItem Cert:\CurrentUser\My | ForEach-Object { $_.Thumbprint })
$imported = @()
try {
    [IO.File]::WriteAllBytes($pfx,[Convert]::FromBase64String($env:SHARECRAFT_WINDOWS_PFX_BASE64))
    $password = ConvertTo-SecureString $env:SHARECRAFT_WINDOWS_PFX_PASSWORD -AsPlainText -Force
    Remove-Item Env:SHARECRAFT_WINDOWS_PFX_BASE64,Env:SHARECRAFT_WINDOWS_PFX_PASSWORD
    $data = Get-PfxData -FilePath $pfx -Password $password
    $leaf = @($data.EndEntityCertificates)
    if ($leaf.Count -ne 1 -or $leaf[0].Subject -cne $env:SHARECRAFT_WINDOWS_PUBLISHER -or $existing -contains $leaf[0].Thumbprint) {
        throw 'PFX must contain a single new signing certificate matching the configured publisher'
    }
    $imported = @(Import-PfxCertificate -FilePath $pfx -Password $password -CertStoreLocation Cert:\CurrentUser\My)
    Remove-Item -LiteralPath $pfx -Force
    $cert = Get-Item -LiteralPath ("Cert:\CurrentUser\My\" + $leaf[0].Thumbprint)
    if (-not $cert.HasPrivateKey) { throw 'Signing private key is not available' }
    & (Join-Path $PSScriptRoot 'build-msix.ps1') -Executable $Executable -Output $Output -Version $Version -Publisher $env:SHARECRAFT_WINDOWS_PUBLISHER -CertificateThumbprint $cert.Thumbprint -TimestampUrl $env:SHARECRAFT_WINDOWS_TIMESTAMP_URL
    # Verify manifest identity and downgrade policy without modifying the OS.
    & (Join-Path $PSScriptRoot 'install-msix.ps1') -Package (Join-Path $Output 'ShareCraft-x64.msix') -Publisher $env:SHARECRAFT_WINDOWS_PUBLISHER -WhatIf
} finally {
    # Only remove new certificates on the disposable runner. Never add trust roots.
    foreach ($cert in @(Get-ChildItem Cert:\CurrentUser\My | Where-Object { $existing -notcontains $_.Thumbprint })) {
        if ($cert.HasPrivateKey) { Remove-Item -LiteralPath $cert.PSPath -DeleteKey -Force }
        else { Remove-Item -LiteralPath $cert.PSPath -Force }
    }
    Remove-Item -LiteralPath $work -Recurse -Force
}
