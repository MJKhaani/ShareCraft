$ErrorActionPreference='Stop'
Wait-Process -Id ([int]$env:SC_PID) -ErrorAction SilentlyContinue
$old=[IO.Path]::Combine($env:SC_DIR,'previous.exe')
function Start-Desktop([bool]$candidate) {
    $info=New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName=$env:SC_TARGET
    $info.UseShellExecute=$false
    if ($candidate) { $info.EnvironmentVariables['SC_STARTUP_DIR']=$env:SC_DIR }
    return [Diagnostics.Process]::Start($info)
}
$child=$null
try {
    [IO.File]::Move($env:SC_TARGET,$old)
    [IO.File]::Move($env:SC_NEW,$env:SC_TARGET)
    $child=Start-Desktop $true
    $ready=[IO.Path]::Combine($env:SC_DIR,('ready-' + $child.Id))
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (-not $child.HasExited -and $timer.Elapsed.TotalSeconds -lt 45) {
        if ([IO.File]::Exists($ready)) { break }
        Start-Sleep -Milliseconds 200
    }
    if ($child.HasExited -or -not [IO.File]::Exists($ready)) { throw 'Startup failed' }
} catch {
    if ($child -and -not $child.HasExited) {
        $child.Kill()
        if (-not $child.WaitForExit(5000)) { exit 1 }
    }
    if ([IO.File]::Exists($old)) {
        if ([IO.File]::Exists($env:SC_TARGET)) { [IO.File]::Move($env:SC_TARGET,$env:SC_NEW) }
        [IO.File]::Move($old,$env:SC_TARGET)
    }
    Start-Desktop $false | Out-Null
    exit 1
}
[IO.Directory]::Delete($env:SC_DIR,$true)
