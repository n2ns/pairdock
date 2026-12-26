# Run after "npm run tauri bundle -- -b nsis", passing the rendered NSIS
# directory and makensis.exe. Test only a private copy with redirected paths.
param(
    [Parameter(Mandatory)][string]$Rendered,
    [Parameter(Mandatory)][string]$MakeNsis
)
$ErrorActionPreference = "Stop"
$root = Join-Path ([IO.Path]::GetTempPath()) ("PairDock test " + [guid]::NewGuid().ToString("N"))
$key = "Software\PairDockTest_" + [guid]::NewGuid().ToString("N")
$registry = "HKCU:\$key"
$old = "$root\Local\PairDock"
$new = "$root\Local\Programs\PairDock"
$uninstall = "$registry\Uninstall\PairDock"
$run = "$registry\Run"
$machine = "$registry\MachineRun"

function Assert-Test($condition, $description) {
    if (!$condition) { throw "Failed: $description" }
}
function Invoke-Setup($path, $arguments) {
    $p = Start-Process -FilePath $path -ArgumentList $arguments -Wait -PassThru
    Assert-Test ($p.ExitCode -eq 0) "installer exited with $($p.ExitCode)"
}

try {
    Copy-Item -LiteralPath $Rendered -Destination $root -Recurse
    New-Item -ItemType Directory -Path "$root\Menu", "$root\Desktop" | Out-Null
    Copy-Item "$PSScriptRoot\..\src-tauri\windows\installer.nsh" $root
    foreach ($file in Get-ChildItem $root -Recurse -File -Include *.nsi,*.nsh) {
        $s = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
        $s = $s -replace '(?m)^!include ".*\\windows\\installer.nsh"', '!include "installer.nsh"'
        $s = $s -replace '(?m)^!define INSTALLWEBVIEW2MODE ".*"', '!define INSTALLWEBVIEW2MODE ""'
        $s = $s.Replace('!addplugindir "${ADDITIONALPLUGINSPATH}"', '')
        $s = $s.Replace('p 0x80000002, w "${PAIRDOCK_RUN}"', 'p 0x80000001, w "' + $key + '\MachineRun"')
        $s = $s.Replace('HKLM "${PAIRDOCK_RUN}"', 'HKCU "' + $key + '\MachineRun"')
        $s = $s.Replace('Software\Microsoft\Windows\CurrentVersion\Uninstall', "$key\Uninstall")
        $s = $s.Replace('Software\Microsoft\Windows\CurrentVersion\Run', "$key\Run")
        $s = $s.Replace('Software\${MANUFACTURER}', "$key\Publisher")
        $s = $s.Replace('$LOCALAPPDATA', "$root\Local").Replace('$APPDATA', "$root\Roaming")
        $s = $s.Replace('$SMPROGRAMS', "$root\Menu").Replace('$DESKTOP', "$root\Desktop")
        Set-Content -LiteralPath $file.FullName -Value $s -Encoding UTF8
    }
    $script = Get-Content "$root\installer.nsi" -Raw
    Assert-Test ($script.Contains('!include "installer.nsh"') -and
        $script.Contains("!define WINDOWSUNINSTKEY `"$key\Uninstall`"") -and
        $script.Contains("!define MANUKEY `"$key\Publisher`"") -and
        $script.Contains('!define INSTALLMODE "currentUser"')) "isolated installer"
    $hooks = Get-Content "$root\installer.nsh" -Raw
    Assert-Test ($hooks.Contains("!define PAIRDOCK_RUN `"$key\Run`"") -and
        $hooks.Contains("HKCU `"$key\MachineRun`"") -and
        $hooks -notmatch '(?m)^\s*[^;\r\n].*(HKLM|0x80000002)') "isolated startup entries"
    & $MakeNsis /V2 "$root\installer.nsi"
    Assert-Test ($LASTEXITCODE -eq 0) "NSIS build"
    $setup = "$root\nsis-output.exe"
    $shell = New-Object -ComObject WScript.Shell
    Invoke-Setup $setup "/S /D=$old"
    Assert-Test (Test-Path "$old\pairdock.exe") "explicit install directory"
    New-Item $run -Force | Out-Null
    New-Item $machine -Force | Out-Null
    Set-ItemProperty $machine PairDock "$old\pairdock.exe --minimized"
    Set-ItemProperty $run PairDock "`"$old\pairdock.exe`" --minimized"
    Set-Content "$old\personal.txt" "preserve"
    Invoke-Setup $setup "/P /UPDATE"
    Assert-Test (!(Test-Path "$old\pairdock.exe") -and (Test-Path "$old\personal.txt")) "legacy cleanup"
    Assert-Test ((Get-ItemProperty $run).PairDock -eq "`"$new\pairdock.exe`" --minimized") "startup"
    Assert-Test ((Get-ItemProperty $machine).PairDock -eq "`"$new\pairdock.exe`" --minimized") "machine startup"
    Assert-Test ((Get-ItemProperty $uninstall).UninstallString -eq "`"$new\uninstall.exe`"") "uninstaller"
    foreach ($dir in 'Menu','Desktop') {
        Assert-Test ($shell.CreateShortcut("$root\$dir\PairDock.lnk").TargetPath -eq "$new\pairdock.exe") "$dir shortcut"
    }
    Invoke-Setup "$new\uninstall.exe" "/S _?=$new"
    Assert-Test (!(Test-Path "$new\pairdock.exe") -and !(Test-Path $uninstall) -and !(Get-ItemProperty $run).PairDock) "uninstall"
    Assert-Test (!(Get-ItemProperty $machine).PairDock) "machine startup removal"
    Invoke-Setup $setup "/S"
    Assert-Test ((Test-Path "$new\pairdock.exe") -and !(Get-ItemProperty $run).PairDock) "fresh install"
    Invoke-Setup "$new\uninstall.exe" "/S _?=$new"
    $custom = "$root\User location"
    Invoke-Setup $setup "/S /D=$custom"
    Invoke-Setup $setup "/S /UPDATE"
    Assert-Test ((Test-Path "$custom\pairdock.exe") -and !(Test-Path "$new\pairdock.exe")) "custom path on upgrade"
    Invoke-Setup "$custom\uninstall.exe" "/S _?=$custom"
    Remove-Item -LiteralPath "$new\uninstall.exe" -Force
    [IO.Directory]::Delete($new)
    foreach ($alias in $new, "$root\Explicit alias") {
        Invoke-Setup $setup "/S /D=$old"
        New-Item -ItemType Junction -Path $alias -Target $old | Out-Null
        try {
            if ($alias -eq $new) { Invoke-Setup $setup "/S /UPDATE" }
            else { Invoke-Setup $setup "/S /UPDATE /D=$alias" }
            Assert-Test ((Test-Path "$alias\pairdock.exe") -and (Test-Path "$alias\uninstall.exe")) "junction $alias"
            Invoke-Setup "$alias\uninstall.exe" "/S _?=$alias"
        } finally {
            if (Test-Path $alias) { [IO.Directory]::Delete($alias) }
        }
    }
    Write-Output "PairDock NSIS installation tests passed"
} finally {
    if (Test-Path $registry) { Remove-Item -LiteralPath $registry -Recurse -Force }
    if (Test-Path $root) { Remove-Item -LiteralPath $root -Recurse -Force }
}
