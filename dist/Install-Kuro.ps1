<#
.SYNOPSIS
  Installs Kuro Terminal for the current user (no Administrator rights required).
  Flags:
    -WithShellPack            Install Git Bash + JetBrainsMono NF + Starship + Fastfetch + Rust CLI tools + Anta Cobalt dotfiles (with .bak backup).
    -RegisterDefaultTerminal  Elevate once via UAC to install KuroTerminal.msix as system-wide Windows 11 Default Terminal.
    -NonInteractive           Skip interactive [Y/N] prompts (used for scripted installs).
#>
param(
    [switch]$WithShellPack,
    [switch]$RegisterDefaultTerminal,
    [switch]$NonInteractive
)
$ErrorActionPreference = 'Stop'

function Backup-And-WriteLf([string]$Dst, [string]$Content) {
    $parent = Split-Path -Parent $Dst
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    if (Test-Path -LiteralPath $Dst) {
        $bak = "$Dst.kuro.bak"
        if (-not (Test-Path -LiteralPath $bak)) {
            Copy-Item -LiteralPath $Dst -Destination $bak -Force
        }
    }
    $lf = $Content.Replace("`r`n", "`n")
    [System.IO.File]::WriteAllText($Dst, $lf, (New-Object System.Text.UTF8Encoding($false)))
}

function Install-JetBrainsMonoNerdFont {
    $fontsDir = Join-Path $env:LOCALAPPDATA 'Microsoft\Windows\Fonts'
    $existing = Get-ChildItem -LiteralPath $fontsDir -Filter 'JetBrainsMono*NerdFont*.ttf' -ErrorAction SilentlyContinue
    if ($existing) {
        Write-Host " - JetBrainsMono Nerd Font already installed"
        return
    }
    Write-Host " - Downloading JetBrainsMono Nerd Font (per-user, no admin)..."
    New-Item -ItemType Directory -Force -Path $fontsDir | Out-Null
    $tmpZip = Join-Path $env:TEMP 'Kuro-JetBrainsMonoNF.zip'
    $tmpDir = Join-Path $env:TEMP 'Kuro-JetBrainsMonoNF'
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/ryanoasis/nerd-fonts/releases/latest/download/JetBrainsMono.zip' -OutFile $tmpZip
        if (Test-Path -LiteralPath $tmpDir) { Remove-Item -LiteralPath $tmpDir -Recurse -Force }
        Expand-Archive -LiteralPath $tmpZip -DestinationPath $tmpDir -Force
        $regPath = 'HKCU:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts'
        if (-not (Test-Path -LiteralPath $regPath)) { New-Item -Path $regPath -Force | Out-Null }
        $installed = 0
        Get-ChildItem -LiteralPath $tmpDir -Filter 'JetBrainsMonoNerdFont-*.ttf' | ForEach-Object {
            $dest = Join-Path $fontsDir $_.Name
            Copy-Item -LiteralPath $_.FullName -Destination $dest -Force
            $valName = "$($_.BaseName) (TrueType)"
            Set-ItemProperty -LiteralPath $regPath -Name $valName -Value $dest -Type String
            $installed++
        }
        Write-Host " - Installed $installed JetBrainsMono Nerd Font styles"
    } catch {
        Write-Warning "Could not download Nerd Font automatically ($($_.Exception.Message)). Kuro will fall back to Cascadia Mono / Consolas."
    } finally {
        Remove-Item -LiteralPath $tmpZip -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$srcDir  = $PSScriptRoot
$instDir = Join-Path $env:LOCALAPPDATA 'Programs\Kuro'
New-Item -ItemType Directory -Force -Path $instDir | Out-Null

foreach ($file in @('kuro.exe', 'conpty.dll', 'OpenConsole.exe')) {
    $src = Join-Path $srcDir $file
    if (-not (Test-Path -LiteralPath $src)) { throw "Missing required file: $src" }
    Copy-Item -LiteralPath $src -Destination (Join-Path $instDir $file) -Force
}

$kuroExe = Join-Path $instDir 'kuro.exe'

# Add to User PATH if absent
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($null -eq $userPath) { $userPath = '' }
$parts = $userPath -split ';' | Where-Object { $_ -ne '' }
if ($parts -notcontains $instDir) {
    [Environment]::SetEnvironmentVariable('Path', ($parts + $instDir) -join ';', 'User')
}

# Create Start Menu & Desktop shortcuts with embedded Kuro icon
$wsh = New-Object -ComObject WScript.Shell
$shortcuts = @(
    (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Kuro Terminal.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Kuro Terminal.lnk')
)
foreach ($lnkPath in $shortcuts) {
    $sc = $wsh.CreateShortcut($lnkPath)
    $sc.TargetPath = $kuroExe
    $sc.WorkingDirectory = $env:USERPROFILE
    $sc.IconLocation = "$kuroExe,0"
    $sc.Description = 'Kuro Terminal - Native Rust GPU Terminal'
    $sc.Save()
}

# Register Explorer right-click "Open Kuro here" & Windows 11 Search/Taskbar Jump List ("Actions")
Start-Process -FilePath $kuroExe -ArgumentList '--install-context-menu' -Wait
Start-Process -FilePath $kuroExe -ArgumentList '--register-jumplist' -Wait

Write-Host ""
Write-Host "Kuro Terminal installed to: $instDir"
Write-Host " - Start Menu + Desktop shortcuts + Search Jump List actions registered"
Write-Host " - Explorer right-click 'Open Kuro here' registered"

# Optional interactive prompts when double-clicking Install-Kuro.bat
$doShellPack = $WithShellPack.IsPresent
$doDefaultTerm = $RegisterDefaultTerminal.IsPresent
if (-not $NonInteractive -and -not $doShellPack -and (Test-Path -LiteralPath (Join-Path $srcDir 'dotfiles'))) {
    Write-Host ""
    $ans = Read-Host "Install full Linux-like Bash pack + JetBrainsMono Nerd Font + Anta Cobalt theme configs? [Y/n]"
    if ([string]::IsNullOrWhiteSpace($ans) -or $ans -match '^[Yy]') { $doShellPack = $true }
}

if ($doShellPack) {
    Write-Host ""
    Write-Host "Setting up full Bash + Nerd Font + Anta Cobalt shell pack..."
    $winget = Get-Command winget -ErrorAction SilentlyContinue
    if ($winget) {
        $pkgs = @(
            'Git.Git',
            'Starship.Starship',
            'Fastfetch-cli.Fastfetch',
            'eza-community.eza',
            'sharkdp.bat',
            'BurntSushi.ripgrep.MSVC',
            'sharkdp.fd',
            'ajeetdsouza.zoxide',
            'junegunn.fzf',
            'Clement.bottom',
            'sxyazi.yazi'
        )
        foreach ($id in $pkgs) {
            Write-Host " - Checking/installing $id ..."
            winget install --id $id -e --silent --accept-package-agreements --accept-source-agreements | Out-Null
        }
    } else {
        Write-Warning "winget not found; install Git for Windows manually for Git Bash."
    }

    Install-JetBrainsMonoNerdFont

    $dotDir = Join-Path $srcDir 'dotfiles'
    if (Test-Path -LiteralPath $dotDir) {
        foreach ($pair in @(
            @('bashrc',       (Join-Path $env:USERPROFILE '.bashrc')),
            @('bash_profile', (Join-Path $env:USERPROFILE '.bash_profile')),
            @('inputrc',      (Join-Path $env:USERPROFILE '.inputrc')),
            @('starship.toml',(Join-Path $env:USERPROFILE '.config\starship.toml'))
        )) {
            $s = Join-Path $dotDir $pair[0]
            if (Test-Path -LiteralPath $s) {
                $content = [System.IO.File]::ReadAllText($s, [System.Text.Encoding]::UTF8)
                Backup-And-WriteLf $pair[1] $content
            }
        }

        $ffDir = Join-Path $env:USERPROFILE '.config\fastfetch'
        New-Item -ItemType Directory -Force -Path $ffDir | Out-Null
        $avatarDst = Join-Path $ffDir 'avatar.png'
        $avatarSrc = Join-Path $dotDir 'avatar.png'
        if (-not (Test-Path -LiteralPath $avatarDst) -and (Test-Path -LiteralPath $avatarSrc)) {
            Copy-Item -LiteralPath $avatarSrc -Destination $avatarDst -Force
        }
        $ffSrc = Join-Path $dotDir 'fastfetch.jsonc'
        if (Test-Path -LiteralPath $ffSrc) {
            $ffRaw = [System.IO.File]::ReadAllText($ffSrc, [System.Text.Encoding]::UTF8)
            $avatarForward = $avatarDst.Replace('\', '/')
            Backup-And-WriteLf (Join-Path $ffDir 'config.jsonc') ($ffRaw.Replace('__AVATAR_PATH__', $avatarForward))
        }
        Write-Host " - Deployed Bash/Starship/Fastfetch configs (existing files backed up as *.kuro.bak)"
    }
}

$msixScript = Join-Path $srcDir 'msix\Install-DefaultTerminal.ps1'
if (-not $NonInteractive -and -not $doDefaultTerm -and (Test-Path -LiteralPath $msixScript)) {
    Write-Host ""
    $ans2 = Read-Host "Set Kuro as Windows 11 system-wide Default Terminal (triggers Admin UAC once)? [y/N]"
    if ($ans2 -match '^[Yy]') { $doDefaultTerm = $true }
}

if ($doDefaultTerm -and (Test-Path -LiteralPath $msixScript)) {
    Start-Process powershell -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$msixScript`""
} elseif (Test-Path -LiteralPath $msixScript) {
    Write-Host ""
    Write-Host "Optional - set Kuro as system-wide Windows 11 Default Terminal (run in Admin PowerShell):"
    Write-Host "  powershell -ExecutionPolicy Bypass -File `"$msixScript`""
}

Write-Host ""
Write-Host "Ready! Hotkeys: Ctrl+, (Themes/Wallpaper) | Ctrl+Shift+P (Commands) | Ctrl+Shift+F (Find)"
