# Development-only fixture. Trust is changed exclusively on an isolated hosted
# runner for the install/upgrade/removal test; no private key leaves the runner.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [Parameter(Mandatory=$true)][string]$Version,
    [string]$Output = 'development-msix'
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This temporary trust/install test requires an isolated GitHub-hosted runner'
}
$publisher = 'CN=ShareCraft Development'
function Get-DevelopmentInstall {
    @(Get-AppxPackage -Name 'ShareCraft.Desktop' | Where-Object { $_.Publisher -ceq $publisher })
}
if (@(Get-DevelopmentInstall).Count -gt 0) { throw 'Refusing to modify a pre-existing ShareCraft development installation' }
$null = New-Item -ItemType Directory -Force -Path $Output
$outputPath = (Resolve-Path -LiteralPath $Output).Path
$work = Join-Path $outputPath ('.sharecraft-dev-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
$bundle = Join-Path $work 'bundle'
$null = New-Item -ItemType Directory -Path $bundle
$cert = $null
$trusted = $false
try {
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $publisher -CertStoreLocation 'Cert:\CurrentUser\My' -KeyAlgorithm RSA -KeyLength 2048 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable -NotAfter (Get-Date).AddDays(90)
    $publicCert = Join-Path $bundle 'ShareCraft-Development.cer'
    $null = Export-Certificate -Cert $cert -FilePath $publicCert -Type CERT
    $trust = "Cert:\LocalMachine\TrustedPeople\$($cert.Thumbprint)"
    if (Test-Path -LiteralPath $trust) { throw 'Unexpected pre-existing trust entry' }
    $trusted = $true
    $null = Import-Certificate -FilePath $publicCert -CertStoreLocation 'Cert:\LocalMachine\TrustedPeople'
    if (-not (Test-Path -LiteralPath $trust)) { throw 'Temporary certificate trust was not established' }

    $builder = Join-Path $PSScriptRoot 'build-msix.ps1'
    $installer = Join-Path $PSScriptRoot 'install-msix.ps1'
    & $builder -Executable $Executable -Output $bundle -Version $Version -Publisher $publisher -CertificateThumbprint $cert.Thumbprint
    $current = Join-Path $bundle 'ShareCraft-x64.msix'
    $currentVersion = [version]$Version
    $oldVersion = [version]'0.0.0.1'
    $family = $null
    if ($currentVersion -gt $oldVersion) {
        $oldDirectory = Join-Path $work 'older'
        & $builder -Executable $Executable -Output $oldDirectory -Version ($oldVersion.ToString()) -Publisher $publisher -CertificateThumbprint $cert.Thumbprint
        $older = Join-Path $oldDirectory 'ShareCraft-x64.msix'
        & $installer -Package $older -Publisher $publisher -LegacySendTo -Confirm:$false
        $old = @(Get-DevelopmentInstall)
        if ($old.Count -ne 1 -or [version]$old[0].Version -ne $oldVersion) { throw 'Development fixture installation failed' }
        $family = $old[0].PackageFamilyName
    }
    & $installer -Package $current -Publisher $publisher -Confirm:$false
    $installed = @(Get-DevelopmentInstall)
    if ($installed.Count -ne 1 -or [version]$installed[0].Version -ne $currentVersion) { throw 'Development package installation/upgrade failed' }
    if ($family -and $installed[0].PackageFamilyName -ne $family) { throw 'Upgrade changed package family' }
    if (-not (Test-Path -LiteralPath (Join-Path $installed[0].InstallLocation 'ShareCraftCommand.dll'))) { throw 'Installed shell command payload missing' }
    if (-not $family) { & $installer -Action EnableSendTo -Publisher $publisher -Confirm:$false }
    if ((& $installer -Action Status -Publisher $publisher).SendTo -ne 'Enabled') { throw 'Legacy Send To did not survive installation' }
    & $installer -Action DisableSendTo -Publisher $publisher -Confirm:$false
    if ((& $installer -Action Status -Publisher $publisher).SendTo -ne 'Disabled') { throw 'Legacy Send To did not disable' }
    & $installer -Action EnableSendTo -Publisher $publisher -Confirm:$false
    if ($family) {
        $rejected = $false
        try { & $installer -Package $older -Publisher $publisher -WhatIf }
        catch { if ($_.Exception.Message -notlike '*Refusing to replace it with older package*') { throw }; $rejected = $true }
        if (-not $rejected) { throw 'MSIX downgrade not rejected' }
    }
    & $installer -Action Remove -Publisher $publisher -Confirm:$false
    if (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath('SendTo')) 'ShareCraft (MSIX).lnk')) { throw 'Legacy shortcut left after uninstall' }
    if (@(Get-DevelopmentInstall).Count -ne 0) { throw 'Development package removal failed' }

    Copy-Item -LiteralPath $installer -Destination $bundle
    @'
ShareCraft Windows x64 DEVELOPMENT package (minimum build 19041)
This is a self-signed, short-lived test package, NOT a publicly trusted release.
Verify the artifact and public certificate SHA256 from a trusted source before
trusting it. See docs/RELEASE_SIGNING.md for installation and cleanup steps.
After trust is configured, run ./install-msix.ps1 -LegacySendTo to install
classic Send To on Windows 10, Server 2022 or Windows 11. Use -Action Remove to
remove the app and shortcut. The primary menu requires Windows 11.
Only the PUBLIC certificate is included. The private key is not exportable.
Use a disposable Windows test machine. Never import this certificate into
Trusted Root Certification Authorities. Trust only the exact leaf in Trusted
People and remove that trust when testing ends. Each build has a fresh key.
'@ | Set-Content -LiteralPath (Join-Path $bundle 'DEVELOPMENT-README.txt') -Encoding ascii
    $lines = foreach ($file in Get-ChildItem -LiteralPath $bundle -File | Sort-Object Name) {
        ('{0}  {1}' -f (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $file.Name)
    }
    $lines | Set-Content -LiteralPath (Join-Path $bundle 'SHA256SUMS') -Encoding ascii
    $archive = Join-Path $work 'development.zip'
    Compress-Archive -Path (Join-Path $bundle '*') -DestinationPath $archive
    $destination = Join-Path $outputPath 'sharecraft-desktop-windows-x86_64-development.zip'
    # PowerShell converts $null to an empty backup path for string parameters.
    if ([IO.File]::Exists($destination)) { [IO.File]::Replace($archive,$destination,[System.Management.Automation.Language.NullString]::Value) }
    else { [IO.File]::Move($archive,$destination) }
    Write-Output $destination
} finally {
    # Remove the test registration before removing its exact temporary trust.
    try {
        foreach ($installed in @(Get-DevelopmentInstall)) { Remove-AppxPackage -Package $installed.PackageFullName }
    } finally {
        try {
            if ($trusted -and (Test-Path -LiteralPath $trust)) { Remove-Item -LiteralPath $trust -Force }
        } finally {
            try {
                if ($cert) { Remove-Item -LiteralPath ("Cert:\CurrentUser\My\" + $cert.Thumbprint) -DeleteKey -Force }
            } finally {
                Remove-Item -LiteralPath $work -Recurse -Force
            }
        }
    }
}
