<#
.SYNOPSIS
  Builds the self-contained shareable release archive dist\Kuro-v0.1.0-win64.zip.
#>
$ErrorActionPreference = 'Stop'

$root    = Split-Path -Parent $PSScriptRoot
$exe     = Join-Path $root 'target\release\kuro.exe'
$version = '0.1.0'
$bundle  = Join-Path $PSScriptRoot "Kuro-v$version-win64"
$zipPath = Join-Path $PSScriptRoot "Kuro-v$version-win64.zip"

if (-not (Test-Path -LiteralPath $exe)) { throw "Missing release binary: $exe" }

# 1. Build signed MSIX + .cer without admin rights
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'msix\package-and-install.ps1') -BuildOnly
if ($LASTEXITCODE -ne 0) { throw "MSIX build failed" }

# 2. Bundle canonical dotfiles from dist\dotfiles (never pull machine-local files)
$dotSrc = Join-Path $PSScriptRoot 'dotfiles'

# 3. Assemble clean bundle folder
if (Test-Path -LiteralPath $bundle) { Remove-Item -LiteralPath $bundle -Recurse -Force }
$msixOut = Join-Path $bundle 'msix'
$dotOut  = Join-Path $bundle 'dotfiles'
New-Item -ItemType Directory -Force -Path $msixOut, $dotOut | Out-Null

Copy-Item -LiteralPath $exe -Destination (Join-Path $bundle 'kuro.exe')
foreach ($bin in @('conpty.dll', 'OpenConsole.exe')) {
    Copy-Item -LiteralPath (Join-Path $root "vendor\conpty\$bin") -Destination (Join-Path $bundle $bin)
}
foreach ($script in @('Install-Kuro.bat', 'Install-Kuro.ps1', 'Uninstall-Kuro.ps1')) {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $script) -Destination (Join-Path $bundle $script)
}
Copy-Item -Path "$dotSrc\*" -Destination $dotOut -Force

Copy-Item -LiteralPath (Join-Path $root 'target\KuroTerminal.msix') -Destination (Join-Path $msixOut 'KuroTerminal.msix')
Copy-Item -LiteralPath (Join-Path $root 'target\KuroTerminalLocal.cer') -Destination (Join-Path $msixOut 'KuroTerminalLocal.cer')
Copy-Item -LiteralPath (Join-Path $root 'msix\package-and-install.ps1') -Destination (Join-Path $msixOut 'Install-DefaultTerminal.ps1')
Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination (Join-Path $bundle 'README.md')

Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
Compress-Archive -Path "$bundle\*" -DestinationPath $zipPath -CompressionLevel Optimal -Force

$info = Get-Item -LiteralPath $zipPath
Write-Host ("Built release bundle: {0} ({1:N2} MB)" -f $info.FullName, ($info.Length / 1MB))
