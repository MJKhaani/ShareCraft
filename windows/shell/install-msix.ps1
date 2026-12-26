# Install a signed, trusted ShareCraft package for the current user.
# Windows enforces the package signature and publisher trust.
[CmdletBinding(SupportsShouldProcess=$true)]
param(
    [ValidateSet('Install','Remove','Status','EnableSendTo','DisableSendTo')][string]$Action = 'Install',
    [string]$Package = (Join-Path $PSScriptRoot 'ShareCraft-x64.msix'),
    [switch]$LegacySendTo,
    [string]$Publisher = 'CN=ShareCraft Development'
)
$ErrorActionPreference = 'Stop'
function Get-ShareCraftPackages {
    Get-AppxPackage -Name 'ShareCraft.Desktop' | Where-Object { $_.Publisher -ceq $Publisher }
}
# The package directory changes on upgrades. Keep this optional shortcut
# separate from portable ShareCraft.lnk and never adopt an unrelated link.
$sendDir = [Environment]::GetFolderPath([Environment+SpecialFolder]::SendTo)
function Get-LinkState($item) {
    if (-not $sendDir) { return 'Unavailable' }
    $path = Join-Path $sendDir 'ShareCraft (MSIX).lnk'
    if (-not (Test-Path -LiteralPath $path)) { return 'Disabled' }
    $file = Get-Item -LiteralPath $path -Force
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return 'Conflict' }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($path)
    if ($link.Description -cne "ShareCraft Send To $($item.PackageFamilyName)" -or $link.Arguments -cne '--') { return 'Conflict' }
    if ($link.TargetPath -ine (Join-Path $item.InstallLocation 'sharecraft-desktop.exe')) { return 'Repair' }
    return 'Enabled'
}
function Set-LinkState($item, [bool]$enable) {
    $state = Get-LinkState $item
    if ($state -in 'Conflict','Unavailable') { throw "Send To shortcut left untouched ($state)" }
    $path = Join-Path $sendDir 'ShareCraft (MSIX).lnk'
    if (-not $enable) {
        if ($state -ne 'Disabled') { Remove-Item -LiteralPath $path }
        if ((Get-LinkState $item) -ne 'Disabled') { throw 'Send To removal failed' }
        return
    }
    if ($state -eq 'Enabled') { return }
    $temp = Join-Path $sendDir ([Guid]::NewGuid().ToString('N') + '.lnk')
    try {
        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($temp)
        $link.TargetPath = Join-Path $item.InstallLocation 'sharecraft-desktop.exe'
        $link.Arguments = '--'
        $link.Description = "ShareCraft Send To $($item.PackageFamilyName)"
        $link.Save()
        if ((Get-LinkState $item) -ne $state) { throw 'Send To changed during update' }
        # PowerShell converts $null to an empty backup path for string parameters.
        if ($state -eq 'Repair') { [IO.File]::Replace($temp,$path,[System.Management.Automation.Language.NullString]::Value) }
        else { [IO.File]::Move($temp,$path) }
    } finally { if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) } }
    if ((Get-LinkState $item) -ne 'Enabled') { throw 'Send To verification failed' }
}
if ($Action -in 'EnableSendTo','DisableSendTo') {
    $items = @(Get-ShareCraftPackages)
    if ($items.Count -ne 1) { throw 'Expected one installed ShareCraft package' }
    if ($PSCmdlet.ShouldProcess($items[0].PackageFullName,$Action)) { Set-LinkState $items[0] ($Action -eq 'EnableSendTo') }
    return
}
if ($Action -eq 'Status') {
    $packages = @(Get-ShareCraftPackages)
    if ($packages.Count -eq 0) {
        [pscustomobject]@{ Installed = $false; Publisher = $Publisher; Version = $null; PackageFullName = $null }
    } else {
        foreach ($item in $packages) {
            [pscustomobject]@{ Installed = $true; Publisher = $item.Publisher; Version = $item.Version; PackageFullName = $item.PackageFullName; SendTo = (Get-LinkState $item) }
        }
    }
    return
}
if ($Action -eq 'Remove') {
    foreach ($item in @(Get-ShareCraftPackages)) {
        if ($PSCmdlet.ShouldProcess($item.PackageFullName,'Remove ShareCraft MSIX registration')) {
            if ((Get-LinkState $item) -in 'Enabled','Repair') { Set-LinkState $item $false }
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
    foreach ($file in 'ShareCraftCommand.dll','sharecraft-desktop.exe') {
        if ($zip.GetEntry($file).Length -le 0) { throw "Missing Windows payload $file" }
    }
    $clsid = '7B7DF747-6F6B-4F7C-AB37-AC9AC56BB7A1'
    $app = $manifest.Package.Applications.Application
    if ($app.Executable -ine 'sharecraft-desktop.exe' -or
        -not $app.SelectSingleNode(".//*[local-name()='Class' and @Id='$clsid' and @Path='ShareCraftCommand.dll']")) {
        throw 'Unexpected Windows Explorer COM server'
    }
    foreach ($type in '*','Directory') {
        if (-not $app.SelectSingleNode(".//*[@Category='windows.fileExplorerContextMenus']//*[local-name()='ItemType' and @Type='$type']/*[local-name()='Verb' and @Clsid='$clsid']")) {
            throw "Missing Windows 11 Explorer registration for $type"
        }
    }
    $desktop = $manifest.SelectSingleNode("//*[local-name()='TargetDeviceFamily' and @Name='Windows.Desktop']")
    if (-not $desktop) { throw 'Missing Windows.Desktop package requirement' }
    $minimum = [version]$desktop.MinVersion
    $os = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $current = [version]"10.0.$($os.CurrentBuildNumber).$($os.UBR)"
    if ($current -lt $minimum) {
        throw "ShareCraft MSIX requires Windows $minimum or newer. This system runs $current. Use the portable Windows ZIP instead."
    }
    $incomingVersion = [version]$manifest.Package.Identity.Version
    if ($incomingVersion.Revision -lt 0) { throw 'MSIX must have a four-part version' }
} finally { $zip.Dispose() }
$installed = @(Get-ShareCraftPackages | Sort-Object { [version]$_.Version } -Descending)
if ($installed.Count -gt 0 -and [version]$installed[0].Version -gt $incomingVersion) {
    throw "ShareCraft $($installed[0].Version) is already installed. Refusing to replace it with older package $incomingVersion."
}
if ($PSCmdlet.ShouldProcess($path,'Install ShareCraft MSIX')) {
    $restore = $LegacySendTo -or ($installed.Count -gt 0 -and (Get-LinkState $installed[0]) -in 'Enabled','Repair')
    Add-AppxPackage -Path $path
    $after = @(Get-ShareCraftPackages)
    if ($after.Count -ne 1 -or [version]$after[0].Version -ne $incomingVersion -or $after[0].Status -ne 'Ok') {
        throw 'ShareCraft installation verification failed'
    }
    if ($restore) { Set-LinkState $after[0] $true }
}
