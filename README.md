<div align="center">

<img src="assets/kuro-icon-256.png" alt="Kuro Terminal" width="96" />

# Kuro Terminal

**Ultra-fast native Rust GPU terminal emulator for Windows 11.**  
Direct2D &middot; DirectWrite &middot; DirectComposition &middot; ConPTY &middot; Kitty/Sixel Graphics &middot; Windows Default Terminal

<p>
  <img src="https://img.shields.io/badge/Rust-2024-2b5cff?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/Windows_11-x64-0a1022?style=for-the-badge&logo=windows11&logoColor=b8fad5" alt="Windows 11 x64" />
  <img src="https://img.shields.io/badge/GPU-Direct2D_+_DirectComposition-5c87ff?style=for-the-badge" alt="Direct2D + DirectComposition" />
  <img src="https://img.shields.io/badge/License-MIT-ff7247?style=for-the-badge" alt="MIT License" />
</p>

<p>
  <a href="#features">Features</a> &middot;
  <a href="#quick-install">Quick Install</a> &middot;
  <a href="#themes--customization">Themes</a> &middot;
  <a href="#hotkeys">Hotkeys</a> &middot;
  <a href="#build-from-source">Build</a> &middot;
  <a href="#architecture">Architecture</a>
</p>

<br />

<img src="assets/preview.png" alt="Kuro Terminal — Anta Cobalt theme with Kitty graphics and Starship prompt" width="100%" />

</div>

---

## macOS port (Apple Silicon)

This fork adds a native AppKit / SwiftTerm port in [`macos/`](macos/README.md). The original Windows Rust implementation remains unchanged. The macOS port is an independent adaptation; it is not an official upstream release. See the [macOS build and usage guide](macos/README.md).

---

## Showcase

<table>
  <tr>
    <td width="50%" align="center">
      <img src="assets/preview-settings.png" alt="Live Customization Drawer" />
      <br />
      <strong>Live Customization Drawer (<kbd>Ctrl</kbd>+<kbd>,</kbd>)</strong><br />
      <sub>Instant hot-reload themes, accents, Acrylic/Mica glass, wallpaper picker &amp; typography</sub>
    </td>
    <td width="50%" align="center">
      <img src="assets/preview-split.png" alt="Adaptive Split Panes" />
      <br />
      <strong>Split Panes &amp; Multi-Shell</strong><br />
      <sub>Git Bash + PowerShell 7 side-by-side with exact pane sizing and Kitty images</sub>
    </td>
  </tr>
</table>

---

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>&#9889; Native GPU Engine</h3>
      <ul>
        <li>Pure Rust + Win32 with <strong>Direct2D</strong>, <strong>DirectWrite</strong>, and <strong>DirectComposition</strong> — no Electron, no WebView.</li>
        <li>Triple-buffered non-blocking flip with reactive animation timers (<strong>0% idle CPU</strong>).</li>
        <li>Coalesced <code>PeekNamedPipe</code> ConPTY reader + 128 KB pipes eliminate 1-byte burst stalls.</li>
        <li>Smooth 180ms cubic maximize/restore, DPI-aware edge resizing, and persistent window geometry.</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <h3>&#127912; Kitty &amp; Sixel Graphics</h3>
      <ul>
        <li>Native <strong>Kitty Graphics Protocol</strong> (<code>kitty-direct</code>, inline PNG/RGB/RGBA, zlib) and <strong>Sixel</strong> decoded directly to GPU bitmaps.</li>
        <li>Image placements anchored by absolute logical row across resizes and scrollback.</li>
        <li>Built-in <code>XTVERSION</code>, <code>CSI 14t</code>, <code>CSI 16t</code>, and <code>OSC 10/11</code> replies with zero startup wait.</li>
      </ul>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>&#128640; Bash-First &amp; Fish-Style UX</h3>
      <ul>
        <li>Auto-detects <strong>Git Bash</strong>, <strong>PowerShell 7</strong>, <strong>Windows PowerShell</strong>, <strong>CMD</strong>, and <strong>WSL</strong> with instant shell switcher pills.</li>
        <li>Zero-overhead GPU ghost-text <strong>autosuggestions</strong> from Bash &amp; PowerShell history (<code>0 ms</code> shell startup cost).</li>
        <li>Scrollback search (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>), Command Palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>), <kbd>Ctrl</kbd>+Click links/paths, Drag &amp; Drop, and inline tab rename.</li>
      </ul>
    </td>
    <td width="50%" valign="top">
      <h3>&#128421;&#65039; Full Windows 11 Integration</h3>
      <ul>
        <li>Implements <code>ITerminalHandoff</code> v1/v2/v3 COM delegation to act as the <strong>system-wide Windows 11 Default Terminal</strong>.</li>
        <li>Native Windows 11 Search &amp; Taskbar <strong>Jump List actions</strong> (Run as Admin, Git Bash, PowerShell, CMD, Appearance Settings).</li>
        <li>Explorer right-click <code>Open Kuro here</code> and positional folder launch (<code>kuro.exe "D:\Work"</code>).</li>
      </ul>
    </td>
  </tr>
</table>

---

## Themes &amp; Customization

Press <kbd>Ctrl</kbd>+<kbd>,</kbd> anytime to open the slide-over customization drawer, or edit `~/.config/kuro/config.toml` directly with live hot-reload.

| Theme | Background | Surface | Accent | Highlight |
| :--- | :---: | :---: | :---: | :---: |
| **Anta Cobalt** *(default)* | `#0a1022` | `#121d38` | `#2b5cff` | `#ff7247` |
| **Ink Crimson** | `#121113` | `#1f1d22` | `#d13862` | `#f24e7b` |
| **Catppuccin Mocha** | `#11111b` | `#1e1e2e` | `#cba6f7` | `#f5c2e7` |
| **Teto Rose** | `#131118` | `#221c29` | `#f38ba8` | `#ff9ebb` |
| **Tokyo Night** | `#131521` | `#1a1d2e` | `#7aa2f7` | `#bb9af7` |
| **Obsidian Neon** | `#0a0a0d` | `#15151a` | `#00e5a0` | `#4dffca` |

> [!TIP]
> You can override any theme's accent with 6 instant swatches, switch glass backdrop (`Acrylic`, `Mica`, `Tabbed`, `Solid`), pick a custom background wallpaper (aspect-ratio cover crop, never stretched), and tune font size, padding, opacity, and cursor glow live.

---

## Quick Install

Download **`Kuro-v0.1.0-win64.zip`** from [**Releases**](https://github.com/MozzarellaCheesee/kuro-terminal/releases/latest), extract it, and double-click **`Install-Kuro.bat`**:

1. **Per-user install (no Admin required):** installs `kuro.exe`, Start Menu &amp; Desktop shortcuts, Windows 11 Search Jump List actions, User `PATH`, and Explorer `Open Kuro here`.
2. **Optional Linux-like Bash pack:** 1-click setup for `Git Bash`, `JetBrainsMono Nerd Font`, `Starship`, `Fastfetch`, `eza`, `bat`, `ripgrep`, `fd`, `zoxide`, `fzf`, `bottom`, `yazi`, and `Anta Cobalt` dotfiles *(existing configs are safely backed up as `*.kuro.bak`)*.
3. **Optional System Default Terminal:** prompts UAC once to install the local signed MSIX so `Win+R -> cmd`, `.bat` files, and console apps open directly inside Kuro.

<details>
<summary><strong>Scripted Install, Default Terminal Setup &amp; Clean Uninstall</strong></summary>

<br />

**Silent install (no prompts):**
```powershell
powershell -ExecutionPolicy Bypass -File .\Install-Kuro.ps1 -NonInteractive
```

**Install with full Bash + Rust CLI pack:**
```powershell
powershell -ExecutionPolicy Bypass -File .\Install-Kuro.ps1 -WithShellPack
```

**Set as Windows 11 System Default Terminal (run in Admin PowerShell):**
```powershell
powershell -ExecutionPolicy Bypass -File .\msix\Install-DefaultTerminal.ps1
```
> Revert anytime via **Windows Settings &rarr; System &rarr; For developers &rarr; Terminal**.

**Uninstall cleanly (restores Windows Terminal delegation):**
```powershell
powershell -ExecutionPolicy Bypass -File .\Uninstall-Kuro.ps1
```

</details>

---

## Hotkeys

| Shortcut | Action |
| :--- | :--- |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Toggle live customization drawer |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Open Command Palette |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | Search scrollback (<kbd>Enter</kbd> next, <kbd>Shift</kbd>+<kbd>Enter</kbd> prev, <kbd>Esc</kbd> close) |
| <kbd>Tab</kbd> / <kbd>&rarr;</kbd> / <kbd>End</kbd> | Accept autosuggestion (<kbd>Ctrl</kbd>+<kbd>&rarr;</kbd> accept next word) |
| <kbd>Ctrl</kbd>+Click | Open URL or local file path |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> / <kbd>W</kbd> | New tab / close active pane or tab |
| <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> / <kbd>S</kbd> | Split pane vertically / horizontally |
| <kbd>Alt</kbd>+<kbd>&larr;</kbd> <kbd>&uarr;</kbd> <kbd>&darr;</kbd> <kbd>&rarr;</kbd> | Move focus between split panes |
| Double-click tab | Rename tab inline |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>1</kbd>&ndash;<kbd>9</kbd> | Switch tabs |
| <kbd>Ctrl</kbd>+<kbd>=</kbd> / <kbd>-</kbd> / <kbd>0</kbd> | Zoom font in / out / reset |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> | Copy when text is selected, otherwise send `SIGINT` |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> / <kbd>V</kbd> or Right-Click | Copy / paste |

---

## Build from Source

### Prerequisites
- **Windows 11** (x64)
- **Rust** (`x86_64-pc-windows-msvc`)
- **Windows 10/11 SDK** (`rc.exe`; plus `makeappx.exe` and `signtool.exe` for MSIX packaging)

### Compile, Test &amp; Package

```powershell
# Run unit test suite
cargo test

# Build optimized release binary
cargo build --release

# Build signed MSIX + shareable release ZIP (dist\Kuro-v0.1.0-win64.zip)
powershell -ExecutionPolicy Bypass -File .\dist\build-dist.ps1
```

---

## Architecture

```mermaid
flowchart LR
    Shell["Bash / pwsh / cmd / WSL"] <--> ConPTY["ConPTY (OpenConsole)"]
    Handoff["Windows 11 ITerminalHandoff"] --> ConPTY
    ConPTY --> Coalescer["PeekNamedPipe Coalescer"]
    Coalescer --> GFX["GraphicsInterceptor (Kitty / Sixel)"]
    GFX --> Term["alacritty_terminal Grid"]
    GFX --> GPU["Direct2D + DirectWrite + DirectComposition"]
    Term --> GPU
    Suggest["History SuggestEngine"] --> GPU
    Config["config.toml Hot-Reload"] --> GPU
```

<details>
<summary><strong>Source Layout</strong></summary>

```text
src/
  main.rs        Win32 window loop, animations, hotkeys, drag & drop, search, palette
  renderer.rs    Direct2D / DirectWrite / DirectComposition renderer & settings drawer
  terminal.rs    alacritty_terminal wrapper, VT query replies, link detection, selection
  conpty.rs      ConPTY wrapper (OpenConsole conpty.dll + PeekNamedPipe coalescing)
  graphics.rs    Kitty Graphics & Sixel stream interceptor + GPU image anchoring
  handoff.rs     Windows 11 ITerminalHandoff v1/v2/v3 COM server
  jumplist.rs    Windows 11 Search & Taskbar Jump List registration
  suggest.rs     Zero-startup-cost history autosuggestion engine
  layout.rs      Tab & binary split-pane layout manager
  config.rs      TOML config, 6 themes, live hot-reload, shell auto-detection
assets/          App icons, MSIX tile logos, README screenshots
dist/            Installer, uninstaller, release packager, bundled shell dotfiles
msix/            Windows 11 Default Terminal MSIX manifest & signing script
vendor/conpty/   MIT-licensed Microsoft OpenConsole ConPTY runtime
```

</details>

---

## License

Licensed under the [MIT License](LICENSE).  
Bundled `conpty.dll` and `OpenConsole.exe` are redistributed from [Microsoft Windows Terminal](https://github.com/microsoft/terminal) under the MIT License (see [vendor/conpty/NOTICE.txt](vendor/conpty/NOTICE.txt)).
