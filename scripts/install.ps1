# Builds Quayra and installs it for the current user. No administrator rights needed.
#   .\scripts\install.ps1              build, install, and start
#   .\scripts\install.ps1 -Uninstall   remove the program; settings are kept
param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\Quayra'
$installed = Join-Path $installDir 'quayra.exe'
$wallpapers = Join-Path $installDir 'wallpapers'
$licenses = 'LICENSE', 'THIRD-PARTY-LICENSES.txt'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Quayra.lnk'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Stop-Quayra {
    # The watchdog ends by itself after bringing the taskbar back; stopping it would prevent that.
    $running = Get-CimInstance Win32_Process -Filter "Name = 'quayra.exe'" |
        Where-Object { $_.ExecutablePath -eq $installed -and $_.CommandLine -notmatch '--watch' }
    $running | ForEach-Object { Stop-Process -Id $_.ProcessId }
    $deadline = (Get-Date).AddSeconds(5)
    while ((Get-Process quayra -ErrorAction SilentlyContinue | Where-Object Path -eq $installed) -and
        (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 100
    }
}

if ($Uninstall) {
    Stop-Quayra
    Remove-ItemProperty $runKey -Name Quayra -ErrorAction SilentlyContinue
    # The name and icon of its notifications.
    Remove-Item 'HKCU:\Software\Classes\AppUserModelId\Quayra' -ErrorAction SilentlyContinue
    Remove-Item $shortcut, $installed -ErrorAction SilentlyContinue
    $licenses | ForEach-Object { Remove-Item (Join-Path $installDir $_) -ErrorAction SilentlyContinue }
    # Only the pictures that came with Quayra; the folder may hold others.
    Get-ChildItem (Join-Path $PSScriptRoot '..\assets\wallpapers') | ForEach-Object {
        Remove-Item (Join-Path $wallpapers $_.Name) -ErrorAction SilentlyContinue
    }
    if ((Test-Path $wallpapers) -and -not (Get-ChildItem $wallpapers)) { Remove-Item $wallpapers }
    if ((Test-Path $installDir) -and -not (Get-ChildItem $installDir)) { Remove-Item $installDir }
    Write-Host "Quayra is uninstalled. Your settings are still in $env:APPDATA\Quayra."
    return
}

Push-Location (Split-Path $PSScriptRoot)
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
    $built = Resolve-Path 'target\release\quayra.exe'
    $pictures = Resolve-Path 'assets\wallpapers'
    $licenseFiles = Resolve-Path $licenses
} finally {
    Pop-Location
}

Stop-Quayra
New-Item -ItemType Directory -Force $installDir | Out-Null
Copy-Item $built $installed -Force
Copy-Item $licenseFiles $installDir -Force
New-Item -ItemType Directory -Force $wallpapers | Out-Null
# Pictures of an older version. Only the ones it lists as its own; the folder may hold others.
$credits = Join-Path $wallpapers 'CREDITS.md'
if (Test-Path $credits) {
    [regex]::Matches((Get-Content $credits -Raw), '(?m)^\| `([\w-]+\.jpg)`') | ForEach-Object {
        $old = $_.Groups[1].Value
        if (-not (Test-Path (Join-Path $pictures $old))) {
            Remove-Item (Join-Path $wallpapers $old) -ErrorAction SilentlyContinue
        }
    }
}
Copy-Item (Join-Path $pictures '*') $wallpapers -Force

$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $installed
$link.WorkingDirectory = $installDir
$link.Save()

Start-Process $installed
Write-Host "Quayra is installed in $installDir and running."
