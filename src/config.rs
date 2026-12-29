use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackdropMode {
    Acrylic,
    Mica,
    Tabbed,
    Solid,
}

impl BackdropMode {
    pub const ALL: [BackdropMode; 4] = [
        BackdropMode::Acrylic,
        BackdropMode::Mica,
        BackdropMode::Tabbed,
        BackdropMode::Solid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BackdropMode::Acrylic => "Acrylic",
            BackdropMode::Mica => "Mica",
            BackdropMode::Tabbed => "Tabbed",
            BackdropMode::Solid => "Solid",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    Beam,
    Block,
    Underline,
}

impl CursorStyle {
    pub fn label(self) -> &'static str {
        match self {
            CursorStyle::Beam => "Beam",
            CursorStyle::Block => "Block",
            CursorStyle::Underline => "Underline",
        }
    }

    pub fn next(self) -> Self {
        match self {
            CursorStyle::Beam => CursorStyle::Block,
            CursorStyle::Block => CursorStyle::Underline,
            CursorStyle::Underline => CursorStyle::Beam,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_rgb_u8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn from_hex(hex: &str) -> Self {
        let s = hex.trim().trim_start_matches('#');
        if s.len() >= 6 {
            let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(18);
            let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(17);
            let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(19);
            let a = if s.len() >= 8 {
                u8::from_str_radix(&s[6..8], 16).unwrap_or(255) as f32 / 255.0
            } else {
                1.0
            };
            Self {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a,
            }
        } else {
            Self::new(0.07, 0.07, 0.08, 1.0)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemePalette {
    pub name: String,
    pub background: String,
    pub surface: String,
    pub surface_hover: String,
    pub foreground: String,
    pub muted: String,
    pub accent: String,
    pub accent_bright: String,
    pub cursor: String,
    pub selection: String,
    pub border: String,
    pub ansi: [String; 16],
}

impl ThemePalette {
    pub fn presets() -> Vec<ThemePalette> {
        vec![
            // 0: Anta Cobalt — exact palette sampled from "Anta ni" cobalt MV art
            ThemePalette {
                name: "Anta Cobalt".into(),
                background: "#0a1022".into(),
                surface: "#121d38".into(),
                surface_hover: "#1c2d54".into(),
                foreground: "#e2ecdf".into(),
                muted: "#6e84ad".into(),
                accent: "#2b5cff".into(),
                accent_bright: "#5c87ff".into(),
                cursor: "#5c87ff".into(),
                selection: "#1c3880".into(),
                border: "#233868".into(),
                ansi: [
                    "#152242".into(), "#e8532a".into(), "#7de3b5".into(), "#ffc870".into(),
                    "#3b6cff".into(), "#8a78ff".into(), "#80e5df".into(), "#dce8db".into(),
                    "#4c6391".into(), "#ff7247".into(), "#b8fad5".into(), "#ffe099".into(),
                    "#6994ff".into(), "#b0a3ff".into(), "#aef5ee".into(), "#f4faf5".into(),
                ],
            },
            // 1: Ink Crimson — palette sampled from crimson avatar
            ThemePalette {
                name: "Ink Crimson".into(),
                background: "#121113".into(),
                surface: "#1f1d22".into(),
                surface_hover: "#2d2a31".into(),
                foreground: "#dadbdc".into(),
                muted: "#8a878d".into(),
                accent: "#d13862".into(),
                accent_bright: "#f24e7b".into(),
                cursor: "#f24e7b".into(),
                selection: "#5a2437".into(),
                border: "#363436".into(),
                ansi: [
                    "#262428".into(), "#d13862".into(), "#8fc9a3".into(), "#e6c18a".into(),
                    "#7da6d9".into(), "#c96b96".into(), "#7ec4c4".into(), "#dadbdc".into(),
                    "#58545c".into(), "#f24e7b".into(), "#a8deb8".into(), "#f5d6a6".into(),
                    "#9bc0ee".into(), "#e88bb4".into(), "#9edbdb".into(), "#f5f5f7".into(),
                ],
            },
            // 1: Catppuccin Mocha
            ThemePalette {
                name: "Catppuccin Mocha".into(),
                background: "#11111b".into(),
                surface: "#1e1e2e".into(),
                surface_hover: "#313244".into(),
                foreground: "#cdd6f4".into(),
                muted: "#7f849c".into(),
                accent: "#cba6f7".into(),
                accent_bright: "#f5c2e7".into(),
                cursor: "#cba6f7".into(),
                selection: "#45475a".into(),
                border: "#313244".into(),
                ansi: [
                    "#45475a".into(), "#f38ba8".into(), "#a6e3a1".into(), "#f9e2af".into(),
                    "#89b4fa".into(), "#f5c2e7".into(), "#94e2d5".into(), "#bac2de".into(),
                    "#585b70".into(), "#f38ba8".into(), "#a6e3a1".into(), "#f9e2af".into(),
                    "#89b4fa".into(), "#f5c2e7".into(), "#94e2d5".into(), "#a6adc8".into(),
                ],
            },
            // 2: Teto Rose
            ThemePalette {
                name: "Teto Rose".into(),
                background: "#131118".into(),
                surface: "#221c29".into(),
                surface_hover: "#322738".into(),
                foreground: "#e8e4ee".into(),
                muted: "#958aa0".into(),
                accent: "#f38ba8".into(),
                accent_bright: "#ff9ebb".into(),
                cursor: "#f38ba8".into(),
                selection: "#4a2c3a".into(),
                border: "#382936".into(),
                ansi: [
                    "#2a2232".into(), "#f38ba8".into(), "#a6e3a1".into(), "#f9e2af".into(),
                    "#89b4fa".into(), "#f5c2e7".into(), "#94e2d5".into(), "#dad5e2".into(),
                    "#5a4c66".into(), "#ff7597".into(), "#b8f0b4".into(), "#fce8bf".into(),
                    "#9fc5ff".into(), "#ffd0f0".into(), "#a8ede2".into(), "#ffffff".into(),
                ],
            },
            // 3: Tokyo Night
            ThemePalette {
                name: "Tokyo Night".into(),
                background: "#131521".into(),
                surface: "#1a1d2e".into(),
                surface_hover: "#272c42".into(),
                foreground: "#c0caf5".into(),
                muted: "#6b7394".into(),
                accent: "#7aa2f7".into(),
                accent_bright: "#bb9af7".into(),
                cursor: "#7aa2f7".into(),
                selection: "#2e3c64".into(),
                border: "#292e42".into(),
                ansi: [
                    "#15161e".into(), "#f7768e".into(), "#9ece6a".into(), "#e0af68".into(),
                    "#7aa2f7".into(), "#bb9af7".into(), "#7dcfff".into(), "#a9b1d6".into(),
                    "#414868".into(), "#f7768e".into(), "#9ece6a".into(), "#e0af68".into(),
                    "#7aa2f7".into(), "#bb9af7".into(), "#7dcfff".into(), "#c0caf5".into(),
                ],
            },
            // 4: Obsidian Neon
            ThemePalette {
                name: "Obsidian Neon".into(),
                background: "#0a0a0d".into(),
                surface: "#15151a".into(),
                surface_hover: "#22222b".into(),
                foreground: "#e4e4eb".into(),
                muted: "#707080".into(),
                accent: "#00e5a0".into(),
                accent_bright: "#4dffca".into(),
                cursor: "#00e5a0".into(),
                selection: "#173d32".into(),
                border: "#262630".into(),
                ansi: [
                    "#1b1b22".into(), "#ff4d6d".into(), "#00e5a0".into(), "#ffd166".into(),
                    "#4ea8de".into(), "#c77dff".into(), "#48bfe3".into(), "#d8d8e2".into(),
                    "#4a4a58".into(), "#ff6b86".into(), "#4dffca".into(), "#ffe08c".into(),
                    "#72bfff".into(), "#db9eff".into(), "#72d4f0".into(), "#ffffff".into(),
                ],
            },
        ]
    }

    pub fn by_name(name: &str) -> ThemePalette {
        Self::presets()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .unwrap_or_else(|| Self::presets().remove(0))
    }

    pub fn ansi_rgba(&self) -> [Rgba; 16] {
        let mut out = [Rgba::new(1.0, 1.0, 1.0, 1.0); 16];
        for (i, hex) in self.ansi.iter().enumerate() {
            out[i] = Rgba::from_hex(hex);
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellProfile {
    pub name: String,
    pub command: String,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub accent_override: String,
    pub backdrop: BackdropMode,
    pub opacity: f32,
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub cursor_glow: bool,
    pub initial_cols: u16,
    pub initial_rows: u16,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_w: Option<i32>,
    pub window_h: Option<i32>,
    pub background_image: String,
    pub background_image_opacity: f32,
    pub default_profile: String,
    pub profiles: Vec<ShellProfile>,
    pub custom_palette: Option<ThemePalette>,
}

pub const ACCENT_SWATCHES: [&str; 6] = [
    "#2b5cff", // Anta Cobalt
    "#d13862", // Crimson
    "#cba6f7", // Mauve
    "#f38ba8", // Rose
    "#00e5a0", // Neon Mint
    "#ff6b3d", // Ember Blush
];

pub fn detect_profiles() -> (String, Vec<ShellProfile>) {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
    let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut profiles = Vec::new();

    // 1. Git Bash (auto-detect common install locations + PATH)
    let bash_candidates = [
        r"C:\Program Files\Git\bin\bash.exe".to_string(),
        r"C:\Program Files (x86)\Git\bin\bash.exe".to_string(),
        format!(r"{}\Programs\Git\bin\bash.exe", local_app),
    ];
    if let Some(p) = bash_candidates.iter().find(|p| std::path::Path::new(p).exists()) {
        profiles.push(ShellProfile {
            name: "bash".into(),
            command: format!(r#""{}" -i"#, p),
            cwd: Some(home.clone()),
        });
    }

    // 2. PowerShell 7 (MSIX or Program Files)
    let pwsh_candidates = [
        format!(r"{}\Microsoft\WindowsApps\pwsh.exe", local_app),
        r"C:\Program Files\PowerShell\7\pwsh.exe".to_string(),
    ];
    if let Some(p) = pwsh_candidates.iter().find(|p| std::path::Path::new(p).exists()) {
        profiles.push(ShellProfile {
            name: "pwsh".into(),
            command: format!(r#""{}" -NoLogo"#, p),
            cwd: Some(home.clone()),
        });
    } else if std::path::Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe").exists() {
        profiles.push(ShellProfile {
            name: "ps".into(),
            command: r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -NoLogo".into(),
            cwd: Some(home.clone()),
        });
    }

    // 3. Command Prompt (always present on Windows)
    profiles.push(ShellProfile {
        name: "cmd".into(),
        command: r"C:\Windows\System32\cmd.exe".into(),
        cwd: Some(home.clone()),
    });

    // 4. WSL if available
    if std::path::Path::new(r"C:\Windows\System32\wsl.exe").exists() {
        profiles.push(ShellProfile {
            name: "wsl".into(),
            command: r"C:\Windows\System32\wsl.exe ~".into(),
            cwd: Some(home),
        });
    }

    let default_name = profiles.first().map(|p| p.name.clone()).unwrap_or_else(|| "cmd".into());
    (default_name, profiles)
}

impl Default for Config {
    fn default() -> Self {
        let (default_profile, profiles) = detect_profiles();
        Self {
            theme: "Anta Cobalt".into(),
            accent_override: String::new(),
            backdrop: BackdropMode::Acrylic,
            opacity: 0.88,
            font_family: "JetBrainsMono NF".into(),
            font_size: 11.5,
            line_height: 1.16,
            padding_x: 20.0,
            padding_y: 14.0,
            cursor_style: CursorStyle::Beam,
            cursor_blink: true,
            cursor_glow: true,
            initial_cols: 112,
            initial_rows: 29,
            window_x: None,
            window_y: None,
            window_w: None,
            window_h: None,
            background_image: String::new(),
            background_image_opacity: 0.22,
            default_profile,
            profiles,
            custom_palette: None,
        }
    }
}

impl Config {
    pub fn config_path() -> PathBuf {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join(".config").join("kuro").join("config.toml")
    }

    pub fn load_or_create() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = toml::from_str::<Config>(&raw) {
                cfg.sanitize();
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn sanitize(&mut self) {
        self.opacity = self.opacity.clamp(0.35, 1.0);
        self.font_size = self.font_size.clamp(8.0, 28.0);
        self.line_height = self.line_height.clamp(1.0, 1.8);
        self.padding_x = self.padding_x.clamp(4.0, 64.0);
        self.padding_y = self.padding_y.clamp(4.0, 64.0);
        self.background_image_opacity = self.background_image_opacity.clamp(0.0, 0.85);
        if self.profiles.is_empty() {
            self.profiles = Self::default().profiles;
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let content = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, content).map_err(|e| e.to_string())
    }

    pub fn palette(&self) -> ThemePalette {
        let mut pal = if let Some(ref custom) = self.custom_palette {
            custom.clone()
        } else {
            ThemePalette::by_name(&self.theme)
        };
        if self.accent_override.starts_with('#') && self.accent_override.len() >= 7 {
            pal.accent = self.accent_override.clone();
            pal.accent_bright = self.accent_override.clone();
            pal.cursor = self.accent_override.clone();
        }
        pal
    }

    pub fn resolve_profile(&self, name: Option<&str>) -> ShellProfile {
        let target = name.unwrap_or(&self.default_profile);
        if let Some(p) = self.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(target)) {
            return p.clone();
        }
        self.profiles[0].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_profiles_always_has_valid_default_and_cmd() {
        let (def, profs) = detect_profiles();
        assert!(!profs.is_empty());
        assert!(profs.iter().any(|p| p.name == "cmd"));
        assert!(profs.iter().any(|p| p.name == def));
    }

    #[test]
    fn accent_override_updates_accent_and_cursor() {
        let mut cfg = Config::default();
        cfg.accent_override = "#00e5a0".into();
        let pal = cfg.palette();
        assert_eq!(pal.accent, "#00e5a0");
        assert_eq!(pal.cursor, "#00e5a0");
    }
}
