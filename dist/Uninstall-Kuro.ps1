<#
.SYNOPSIS
  Cleanly removes Kuro Terminal, shortcuts, Explorer context menu, MSIX package, and restores Windows Terminal delegation.
#>
$ErrorActionPreference = 'Continue'

$instDir = Join-Path $env:LOCALAPPDATA 'Programs\Kuro'
$kuroExe = Join-Path $instDir 'kuro.exe'

if (Test-Path -LiteralPath $kuroExe) {
    Start-Process -FilePath $kuroExe -ArgumentList '--uninstall-context-menu' -Wait
} else {
    Remove-Item -Path 'HKCU:\Software\Classes\Directory\Background\shell\Kuro' -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path 'HKCU:\Software\Classes\Directory\shell\Kuro' -Recurse -Force -ErrorAction SilentlyContinue
}

foreach ($lnk in @(
    (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Kuro Terminal.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Kuro Terminal.lnk')
)) {
    Remove-Item -LiteralPath $lnk -Force -ErrorAction SilentlyContinue
}

# Remove User PATH entry
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($userPath) {
    $filtered = ($userPath -split ';' | Where-Object { $_ -ne '' -and $_ -ne $instDir }) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $filtered, 'User')
}

# Remove MSIX if installed and restore Windows Terminal delegation
Get-AppxPackage -Name 'Kuro.Terminal' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue
$reg = 'HKCU:\Console\%%Startup'
if (Test-Path -LiteralPath $reg) {
    Set-ItemProperty -LiteralPath $reg -Name 'DelegationConsole'  -Value '{2EACA947-7F5F-4CFA-BA87-8F7FBEEFBE69}' -Type String -ErrorAction SilentlyContinue
    Set-ItemProperty -LiteralPath $reg -Name 'DelegationTerminal' -Value '{E12CFF52-A866-4C77-9A90-F570A7AA2C6B}' -Type String -ErrorAction SilentlyContinue
}

if (Test-Path -LiteralPath $instDir) {
    Remove-Item -LiteralPath $instDir -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "Kuro Terminal uninstalled. User config kept at: $env:USERPROFILE\.config\kuro\config.toml"
