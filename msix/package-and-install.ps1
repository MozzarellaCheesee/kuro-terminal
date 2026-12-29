<#
.SYNOPSIS
  Builds and/or installs Kuro Terminal MSIX so Windows 11 routes console apps to Kuro.
  -BuildOnly packs and self-signs target\KuroTerminal.msix + target\KuroTerminalLocal.cer without Administrator rights.
  Running without -BuildOnly requires Administrator rights to trust the local certificate and register Default Terminal.
#>
param(
    [switch]$BuildOnly
)
$ErrorActionPreference = 'Stop'

function Find-SdkTool([string]$Name) {
    $kits = 'C:\Program Files (x86)\Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kits) {
        $found = Get-ChildItem -LiteralPath $kits -Directory |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName "x64\$Name" } |
            Where-Object { Test-Path -LiteralPath $_ } |
            Select-Object -First 1
        if ($found) { return $found }
    }
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    throw "Windows SDK tool not found: $Name"
}

$scriptDir = $PSScriptRoot
$localMsix = Join-Path $scriptDir 'KuroTerminal.msix'
$localCer  = Join-Path $scriptDir 'KuroTerminalLocal.cer'

if ($BuildOnly -or -not (Test-Path -LiteralPath $localMsix)) {
    $root = Split-Path -Parent $scriptDir
    $exe  = Join-Path $root 'target\release\kuro.exe'
    if (-not (Test-Path -LiteralPath $exe)) { throw "Build release first: cargo build --release" }

    $makeappx = Find-SdkTool 'makeappx.exe'
    $signtool = Find-SdkTool 'signtool.exe'

    $stage  = Join-Path $root 'target\msix-stage'
    $assets = Join-Path $stage 'Assets'
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $assets, (Join-Path $stage 'Public') | Out-Null

    Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'kuro.exe')
    foreach ($bin in @('conpty.dll', 'OpenConsole.exe')) {
        $src = Join-Path $root "vendor\conpty\$bin"
        if (Test-Path -LiteralPath $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $stage $bin) }
    }
    Copy-Item -LiteralPath (Join-Path $scriptDir 'AppxManifest.xml') -Destination (Join-Path $stage 'AppxManifest.xml')

    foreach ($icon in @('StoreLogo.png', 'Square44x44Logo.png', 'Square150x150Logo.png')) {
        $srcIcon = Join-Path $root "assets\$icon"
        if (-not (Test-Path -LiteralPath $srcIcon)) { throw "Missing icon asset: $srcIcon" }
        Copy-Item -LiteralPath $srcIcon -Destination (Join-Path $assets $icon)
    }

    $localMsix = Join-Path $root 'target\KuroTerminal.msix'
    $localCer  = Join-Path $root 'target\KuroTerminalLocal.cer'
    Remove-Item -LiteralPath $localMsix -Force -ErrorAction SilentlyContinue
    $out = & $makeappx pack /d $stage /p $localMsix /o 2>&1
    if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE):`n$($out -join "`n")" }

    # Create or reuse user-scoped self-signed code signing certificate (no admin required to sign)
    $subject = 'CN=KuroTerminalLocal'
    $cert = Get-ChildItem Cert:\CurrentUser\My |
        Where-Object { $_.Subject -eq $subject -and $_.HasPrivateKey } |
        Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Type Custom -Subject $subject -KeyUsage DigitalSignature `
            -FriendlyName 'Kuro Terminal Local Signing' -CertStoreLocation 'Cert:\CurrentUser\My' `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    }
    Export-Certificate -Cert $cert -FilePath $localCer -Force | Out-Null
    $sout = & $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $localMsix 2>&1
    if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE):`n$($sout -join "`n")" }

    if ($BuildOnly) {
        Write-Host "Built signed MSIX: $localMsix"
        exit 0
    }
}

# Installation phase requires Administrator once to trust the self-signed certificate
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    throw "Run this script from an Administrator PowerShell window to install the MSIX certificate and register Default Terminal."
}

if (Test-Path -LiteralPath $localCer) {
    Import-Certificate -FilePath $localCer -CertStoreLocation 'Cert:\LocalMachine\Root' | Out-Null
}
Get-AppxPackage -Name 'Kuro.Terminal' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue
Add-AppxPackage -Path $localMsix

# Register Kuro as Windows 11 Default Terminal (OpenConsole remains ConPTY host, Kuro hosts the UI)
$reg = 'HKCU:\Console\%%Startup'
if (-not (Test-Path -LiteralPath $reg)) { New-Item -Path $reg -Force | Out-Null }
Set-ItemProperty -LiteralPath $reg -Name 'DelegationConsole'  -Value '{2EACA947-7F5F-4CFA-BA87-8F7FBEEFBE69}' -Type String
Set-ItemProperty -LiteralPath $reg -Name 'DelegationTerminal' -Value '{8A3F4C1E-9B2D-4E7A-A1C5-6D8E2F3B9A10}' -Type String

Write-Host "Kuro Terminal MSIX installed and set as Windows 11 Default Terminal."
Write-Host "Revert anytime: Windows Settings -> System -> For developers -> Terminal"
