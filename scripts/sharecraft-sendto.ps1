# Opt-in, per-user Explorer Send To or Startup registration. Does not modify defaults,
# registry associations, execution policy, or system-wide directories.
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [ValidateSet('Install','Remove')][string]$Action = 'Install',
    [ValidateSet('SendTo','Login')][string]$Destination = 'SendTo',
    [string]$Executable = (Join-Path $PSScriptRoot 'sharecraft-desktop.exe')
)
$ErrorActionPreference = 'Stop'
if ($Destination -eq 'Login') {
    $marker = 'ShareCraft managed login shortcut v1'
    $sendTo = [Environment]::GetFolderPath([Environment+SpecialFolder]::Startup)
} else {
    $marker = 'ShareCraft managed Send To shortcut v1'
    $sendTo = [Environment]::GetFolderPath([Environment+SpecialFolder]::SendTo)
}
if ([string]::IsNullOrWhiteSpace($sendTo) -or -not (Test-Path -LiteralPath $sendTo -PathType Container)) {
    throw 'Current user integration directory unavailable.'
}
$link = Join-Path $sendTo 'ShareCraft.lnk'
$shell = New-Object -ComObject WScript.Shell
if (Test-Path -LiteralPath $link) {
    $item = Get-Item -LiteralPath $link -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Refusing to replace an unexpected integration path.'
    }
    $existing = $shell.CreateShortcut($link)
    if ($existing.Description -cne $marker) {
        throw 'ShareCraft.lnk exists but is not managed by this installer. It was left untouched.'
    }
}
if ($Action -eq 'Remove') {
    if ((Test-Path -LiteralPath $link) -and $PSCmdlet.ShouldProcess($link,'Remove managed shortcut')) {
        Remove-Item -LiteralPath $link
    }
    return
}
$item = Get-Item -LiteralPath $Executable
if ($item.PSIsContainer -or $item.Name -ine 'sharecraft-desktop.exe') {
    throw 'Select the extracted sharecraft-desktop.exe file.'
}
if ($PSCmdlet.ShouldProcess($link,"Install per-user ShareCraft $Destination shortcut")) {
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = $item.FullName
    $shortcut.Arguments = if ($Destination -eq 'Login') { '' } else { '--' }
    $shortcut.WorkingDirectory = $item.DirectoryName
    $shortcut.Description = $marker
    $shortcut.Save()
    Write-Output "ShareCraft $Destination shortcut installed. Identity unlock and explicit transfer approval still required."
}
