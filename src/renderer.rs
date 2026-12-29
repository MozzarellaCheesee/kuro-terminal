use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::time::Instant;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap1, ID2D1DeviceContext,
    ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{Interface, PCWSTR};
use windows_numerics::Vector2;

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

use crate::config::{ACCENT_SWATCHES, BackdropMode, Config, CursorStyle, Rgba, ThemePalette};
use crate::layout::{RectF, TabManager};
use crate::terminal::{SearchMatch, TerminalPane};

pub const TITLEBAR_H: f32 = 42.0;
pub const DRAWER_W: f32 = 330.0;

pub struct OverlayState<'a> {
    pub drawer_open: bool,
    pub is_maximized: bool,
    pub hover_hit: UiHit,
    pub cursor_visible: bool,
    pub window_focused: bool,
    pub ghost_suffix: Option<&'a str>,
    pub renaming_tab: Option<(usize, &'a str)>,
    pub search_open: bool,
    pub search_query: &'a str,
    pub search_matches: &'a [SearchMatch],
    pub search_active: usize,
    pub palette_open: bool,
    pub palette_query: &'a str,
    pub palette_items: &'a [(String, String)],
    pub palette_selected: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiHit {
    None,
    DragBar,
    Tab(usize),
    TabClose(usize),
    NewTab,
    ProfileChip(usize),
    SplitPane,
    ToggleSettings,
    WinMin,
    WinMax,
    WinClose,
    SearchPrev,
    SearchNext,
    SearchClose,
    PaletteBackdrop,
    PaletteItem(usize),
    DrawerTheme(usize),
    DrawerAccent(usize),
    DrawerAccentReset,
    DrawerBackdrop(usize),
    DrawerOpacityMinus,
    DrawerOpacityPlus,
    DrawerFontMinus,
    DrawerFontPlus,
    DrawerPaddingMinus,
    DrawerPaddingPlus,
    DrawerWallpaperPick,
    DrawerWallpaperClear,
    DrawerBgOpacityMinus,
    DrawerBgOpacityPlus,
    DrawerCursorStyle,
    DrawerCursorGlow,
    DrawerDefaultShell(usize),
    DrawerOpenConfig,
    Pane(u64),
}

#[derive(Clone, Copy)]
pub struct HitRegion {
    pub rect: RectF,
    pub hit: UiHit,
}

fn to_d2d_color(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub struct Renderer {
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    d2d: ID2D1DeviceContext,
    dwrite: IDWriteFactory,
    swap_chain: IDXGISwapChain1,
    _dcomp_dev: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    target_bitmap: Option<ID2D1Bitmap1>,
    brush: ID2D1SolidColorBrush,

    font_regular: IDWriteTextFormat,
    font_bold: IDWriteTextFormat,
    font_italic: IDWriteTextFormat,
    font_ui: IDWriteTextFormat,
    font_ui_bold: IDWriteTextFormat,
    font_ui_sm: IDWriteTextFormat,

    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub glyph_h: f32,

    bitmap_cache: HashMap<(u64, u32), ID2D1Bitmap1>,
    wallpaper_path: String,
    wallpaper_bmp: Option<ID2D1Bitmap1>,
    pub hit_regions: Vec<HitRegion>,

    // Smooth 60/120fps GPU animation state (0% idle CPU via reactive timer)
    drawer_t: f32,
    tab_ind_x: f32,
    tab_ind_w: f32,
    tab_ind_init: bool,
    cursor_x: f32,
    cursor_y: f32,
    cursor_pane: u64,
    cursor_init: bool,
    was_animating: bool,
    last_frame: Instant,
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32, cfg: &Config) -> windows::core::Result<Self> {
        unsafe {
            let mut d3d_opt: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_opt),
                None,
                None,
            )?;
            let d3d = d3d_opt.unwrap();
            let dxgi_dev: IDXGIDevice = d3d.cast()?;
            let dxgi_adapter = dxgi_dev.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let w = width.max(64);
            let h = height.max(64);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&d3d, &desc, None)?;

            let dcomp_dev: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;
            let dcomp_target = dcomp_dev.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_dev.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_dev.Commit()?;

            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D1_FACTORY_OPTIONS::default()),
            )?;
            let d2d_dev = d2d_factory.CreateDevice(&dxgi_dev)?;
            let d2d = d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            d2d.SetDpi(dpi, dpi);

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let brush = d2d.CreateSolidColorBrush(&to_d2d_color(Rgba::new(1.0, 1.0, 1.0, 1.0)), None)?;

            let (font_regular, font_bold, font_italic, cell_w, cell_h, glyph_h) =
                Self::build_term_fonts(&dwrite, &cfg.font_family, cfg.font_size, cfg.line_height)?;
            let font_ui = Self::create_font(&dwrite, "Segoe UI", 10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL)?;
            let font_ui_bold = Self::create_font(&dwrite, "Segoe UI", 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL)?;
            let font_ui_sm = Self::create_font(&dwrite, "Segoe UI", 9.25, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL)?;
            for f in [&font_ui, &font_ui_bold, &font_ui_sm] {
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }

            let mut r = Self {
                _d3d: d3d,
                _d2d_factory: d2d_factory,
                d2d,
                dwrite,
                swap_chain,
                _dcomp_dev: dcomp_dev,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                target_bitmap: None,
                brush,
                font_regular,
                font_bold,
                font_italic,
                font_ui,
                font_ui_bold,
                font_ui_sm,
                width: w,
                height: h,
                dpi,
                cell_w,
                cell_h,
                glyph_h,
                bitmap_cache: HashMap::new(),
                wallpaper_path: String::new(),
                wallpaper_bmp: None,
                hit_regions: Vec::with_capacity(64),
                drawer_t: 0.0,
                tab_ind_x: 0.0,
                tab_ind_w: 0.0,
                tab_ind_init: false,
                cursor_x: 0.0,
                cursor_y: 0.0,
                cursor_pane: 0,
                cursor_init: false,
                was_animating: false,
                last_frame: Instant::now(),
            };
            r.bind_backbuffer()?;
            r.reload_wallpaper(&cfg.background_image);
            Ok(r)
        }
    }

    fn create_font(
        dwrite: &IDWriteFactory,
        family: &str,
        pt: f32,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
    ) -> windows::core::Result<IDWriteTextFormat> {
        unsafe {
            let fam_w = to_wide(family);
            let loc_w = to_wide("en-US");
            let dip_size = pt * (96.0 / 72.0);
            let fmt = dwrite.CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                weight,
                style,
                DWRITE_FONT_STRETCH_NORMAL,
                dip_size,
                PCWSTR(loc_w.as_ptr()),
            )?;
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            Ok(fmt)
        }
    }

    fn resolve_font_family(dwrite: &IDWriteFactory, preferred: &str) -> String {
        unsafe {
            let mut coll = None;
            if dwrite.GetSystemFontCollection(&mut coll, false).is_ok() {
                if let Some(coll) = coll {
                    for cand in [
                        preferred,
                        "JetBrainsMono NF",
                        "JetBrainsMono NFM",
                        "CaskaydiaCove NF",
                        "Cascadia Mono",
                        "Consolas",
                    ] {
                        if cand.trim().is_empty() {
                            continue;
                        }
                        let w = to_wide(cand);
                        let mut idx = 0u32;
                        let mut exists = windows::core::BOOL(0);
                        if coll.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                            return cand.to_string();
                        }
                    }
                }
            }
        }
        "Consolas".to_string()
    }

    fn build_term_fonts(
        dwrite: &IDWriteFactory,
        family: &str,
        pt: f32,
        line_height: f32,
    ) -> windows::core::Result<(IDWriteTextFormat, IDWriteTextFormat, IDWriteTextFormat, f32, f32, f32)> {
        let resolved = Self::resolve_font_family(dwrite, family);
        let reg = Self::create_font(dwrite, &resolved, pt, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL)?;
        let bold = Self::create_font(dwrite, &resolved, pt, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL)?;
        let ital = Self::create_font(dwrite, &resolved, pt, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC)?;

        // Measure 10 monospace 'M' glyphs for exact cell metrics
        unsafe {
            let sample: Vec<u16> = "MMMMMMMMMM".encode_utf16().collect();
            let layout = dwrite.CreateTextLayout(&sample, &reg, 4096.0, 256.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let cw = (m.width / 10.0).max(5.0);
            let gh = m.height.max(10.0);
            // Keep cell_h tightly aligned with glyph height so rounded powerline pills match flush!
            let ch = (gh * line_height.clamp(1.0, 1.35)).round().max(gh);
            Ok((reg, bold, ital, cw, ch, gh))
        }
    }

    pub fn update_fonts(&mut self, cfg: &Config) {
        if let Ok((r, b, i, cw, ch, gh)) =
            Self::build_term_fonts(&self.dwrite, &cfg.font_family, cfg.font_size, cfg.line_height)
        {
            self.font_regular = r;
            self.font_bold = b;
            self.font_italic = i;
            self.cell_w = cw;
            self.cell_h = ch;
            self.glyph_h = gh;
        }
        self.reload_wallpaper(&cfg.background_image);
    }

    pub fn reload_wallpaper(&mut self, path: &str) {
        if self.wallpaper_path == path {
            return;
        }
        self.wallpaper_path = path.to_string();
        self.wallpaper_bmp = None;
        if path.trim().is_empty() {
            return;
        }
        if let Ok(img) = image::open(path) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let mut bgra = Vec::with_capacity((w * h * 4) as usize);
            for px in rgba.as_raw().chunks_exact(4) {
                let a = px[3] as u32;
                bgra.push((px[2] as u32 * a / 255) as u8);
                bgra.push((px[1] as u32 * a / 255) as u8);
                bgra.push((px[0] as u32 * a / 255) as u8);
                bgra.push(px[3]);
            }
            self.wallpaper_bmp = self.upload_bgra(w, h, &bgra);
        }
    }

    fn bind_backbuffer(&mut self) -> windows::core::Result<()> {
        unsafe {
            self.d2d.SetTarget(None);
            self.target_bitmap = None;
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.d2d.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.d2d.SetTarget(&bmp);
            self.target_bitmap = Some(bmp);
            Ok(())
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi: f32) {
        let w = width.max(64);
        let h = height.max(64);
        self.width = w;
        self.height = h;
        self.dpi = dpi;
        unsafe {
            self.d2d.SetTarget(None);
            self.target_bitmap = None;
            self.d2d.SetDpi(dpi, dpi);
            if self
                .swap_chain
                .ResizeBuffers(3, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0))
                .is_ok()
            {
                let _ = self.bind_backbuffer();
            }
        }
    }

    pub fn dip_size(&self) -> (f32, f32) {
        let scale = (self.dpi / 96.0).max(1.0);
        (self.width as f32 / scale, self.height as f32 / scale)
    }

    pub fn terminal_area(&self, _drawer_open: bool) -> RectF {
        let (w, h) = self.dip_size();
        RectF {
            x: 0.0,
            y: TITLEBAR_H,
            w: w.max(100.0),
            h: (h - TITLEBAR_H).max(60.0),
        }
    }

    fn upload_bgra(&self, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap1> {
        if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
            return None;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            self.d2d
                .CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bgra.as_ptr() as *const _), w * 4, &props)
                .ok()
        }
    }

    fn fill_rect(&self, r: RectF, color: Rgba) {
        unsafe {
            self.brush.SetColor(&to_d2d_color(color));
            self.d2d.FillRectangle(&d2d_rect(r), &self.brush);
        }
    }

    fn fill_round_rect(&self, r: RectF, radius: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(r),
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    fn stroke_round_rect(&self, r: RectF, radius: f32, width: f32, color: Rgba) {
        unsafe {
            self.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(r),
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d.DrawRoundedRectangle(&rr, &self.brush, width, None);
        }
    }

    fn draw_text_aligned(&self, text: &str, r: RectF, color: Rgba, bold: bool, small: bool, center: bool) {
        unsafe {
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.brush.SetColor(&to_d2d_color(color));
            let fmt = if small {
                &self.font_ui_sm
            } else if bold {
                &self.font_ui_bold
            } else {
                &self.font_ui
            };
            let _ = fmt.SetTextAlignment(if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            // Tiny -0.5 DIP optical baseline shift keeps Segoe UI optically centered inside pill buttons
            let draw_r = RectF { x: r.x, y: r.y - 0.5, w: r.w, h: r.h };
            self.d2d.DrawText(
                &wide,
                fmt,
                &d2d_rect(draw_r),
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_text_ui(&self, text: &str, r: RectF, color: Rgba, bold: bool, small: bool) {
        self.draw_text_aligned(text, r, color, bold, small, false);
    }

    fn draw_text_center(&self, text: &str, r: RectF, color: Rgba, bold: bool, small: bool) {
        self.draw_text_aligned(text, r, color, bold, small, true);
    }

    fn draw_icon_minus(&self, r: RectF, half: f32, stroke: f32, color: Rgba) {
        unsafe {
            let cx = r.x + r.w * 0.5;
            let cy = (r.y + r.h * 0.5).round() + 0.5;
            self.brush.SetColor(&to_d2d_color(color));
            self.d2d.DrawLine(pt(cx - half, cy), pt(cx + half, cy), &self.brush, stroke, None);
        }
    }

    fn draw_icon_plus(&self, r: RectF, half: f32, stroke: f32, color: Rgba) {
        unsafe {
            let cx = (r.x + r.w * 0.5).round() + 0.5;
            let cy = (r.y + r.h * 0.5).round() + 0.5;
            self.brush.SetColor(&to_d2d_color(color));
            self.d2d.DrawLine(pt(cx - half, cy), pt(cx + half, cy), &self.brush, stroke, None);
            self.d2d.DrawLine(pt(cx, cy - half), pt(cx, cy + half), &self.brush, stroke, None);
        }
    }

    fn draw_icon_close(&self, r: RectF, half: f32, stroke: f32, color: Rgba) {
        unsafe {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            self.brush.SetColor(&to_d2d_color(color));
            self.d2d.DrawLine(pt(cx - half, cy - half), pt(cx + half, cy + half), &self.brush, stroke, None);
            self.d2d.DrawLine(pt(cx + half, cy - half), pt(cx - half, cy + half), &self.brush, stroke, None);
        }
    }

    fn draw_icon_maximize(&self, r: RectF, half: f32, stroke: f32, color: Rgba) {
        unsafe {
            let cx = (r.x + r.w * 0.5).round();
            let cy = (r.y + r.h * 0.5).round();
            self.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - half + 0.5,
                    top: cy - half + 0.5,
                    right: cx + half - 0.5,
                    bottom: cy + half - 0.5,
                },
                radiusX: 1.8,
                radiusY: 1.8,
            };
            self.d2d.DrawRoundedRectangle(&rr, &self.brush, stroke, None);
        }
    }

    fn draw_icon_restore(&self, r: RectF, stroke: f32, color: Rgba) {
        unsafe {
            let cx = (r.x + r.w * 0.5).round();
            let cy = (r.y + r.h * 0.5).round();
            self.brush.SetColor(&to_d2d_color(color));
            // Front square (lower-left)
            let front = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 5.0 + 0.5,
                    top: cy - 3.0 + 0.5,
                    right: cx + 3.0 - 0.5,
                    bottom: cy + 5.0 - 0.5,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d.DrawRoundedRectangle(&front, &self.brush, stroke, None);
            // Back square top + right L-bracket (upper-right)
            self.d2d.DrawLine(pt(cx - 2.5, cy - 4.5), pt(cx + 4.5, cy - 4.5), &self.brush, stroke, None);
            self.d2d.DrawLine(pt(cx + 4.5, cy - 4.5), pt(cx + 4.5, cy + 2.5), &self.brush, stroke, None);
        }
    }

    fn draw_icon_split(&self, r: RectF, color: Rgba) {
        unsafe {
            let cx = (r.x + r.w * 0.5).round();
            let cy = (r.y + r.h * 0.5).round();
            self.brush.SetColor(&to_d2d_color(color));
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 6.0 + 0.5,
                    top: cy - 5.0 + 0.5,
                    right: cx + 6.0 - 0.5,
                    bottom: cy + 5.0 - 0.5,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            self.d2d.DrawRoundedRectangle(&rr, &self.brush, 1.3, None);
            self.d2d.DrawLine(pt(cx + 0.5, cy - 4.5), pt(cx + 0.5, cy + 4.5), &self.brush, 1.25, None);
        }
    }

    fn draw_brand_mark(&self, r: RectF, accent: Rgba, fg: Rgba) {
        unsafe {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            // Crisp ">_" vector prompt emblem inside brand badge
            self.brush.SetColor(&to_d2d_color(accent));
            self.d2d.DrawLine(pt(cx - 6.2, cy - 3.6), pt(cx - 1.6, cy), &self.brush, 1.9, None);
            self.d2d.DrawLine(pt(cx - 1.6, cy), pt(cx - 6.2, cy + 3.6), &self.brush, 1.9, None);
            self.brush.SetColor(&to_d2d_color(fg));
            self.d2d.DrawLine(pt(cx + 0.8, cy + 3.4), pt(cx + 6.2, cy + 3.4), &self.brush, 1.9, None);
        }
    }

    fn draw_icon_gear(&self, r: RectF, color: Rgba) {
        unsafe {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            self.brush.SetColor(&to_d2d_color(color));
            let outer = D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 4.5, radiusY: 4.5 };
            let inner = D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 1.8, radiusY: 1.8 };
            self.d2d.DrawEllipse(&outer, &self.brush, 1.5, None);
            self.d2d.DrawEllipse(&inner, &self.brush, 1.2, None);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sa, ca) = ang.sin_cos();
                self.d2d.DrawLine(
                    pt(cx + ca * 4.8, cy + sa * 4.8),
                    pt(cx + ca * 7.1, cy + sa * 7.1),
                    &self.brush,
                    1.7,
                    None,
                );
            }
        }
    }

    fn resolve_color(c: Color, ansi: &[Rgba; 16], fg_default: Rgba, bg_default: Rgba, muted: Rgba, cursor: Rgba) -> Rgba {
        match c {
            Color::Spec(rgb) => Rgba::from_rgb_u8(rgb.r, rgb.g, rgb.b),
            Color::Named(n) => match n {
                NamedColor::Foreground | NamedColor::BrightForeground => fg_default,
                NamedColor::DimForeground => muted,
                NamedColor::Background => bg_default,
                NamedColor::Cursor => cursor,
                NamedColor::Black | NamedColor::DimBlack => ansi[0],
                NamedColor::Red | NamedColor::DimRed => ansi[1],
                NamedColor::Green | NamedColor::DimGreen => ansi[2],
                NamedColor::Yellow | NamedColor::DimYellow => ansi[3],
                NamedColor::Blue | NamedColor::DimBlue => ansi[4],
                NamedColor::Magenta | NamedColor::DimMagenta => ansi[5],
                NamedColor::Cyan | NamedColor::DimCyan => ansi[6],
                NamedColor::White | NamedColor::DimWhite => ansi[7],
                NamedColor::BrightBlack => ansi[8],
                NamedColor::BrightRed => ansi[9],
                NamedColor::BrightGreen => ansi[10],
                NamedColor::BrightYellow => ansi[11],
                NamedColor::BrightBlue => ansi[12],
                NamedColor::BrightMagenta => ansi[13],
                NamedColor::BrightCyan => ansi[14],
                NamedColor::BrightWhite => ansi[15],
            },
            Color::Indexed(idx) => {
                if (idx as usize) < 16 {
                    ansi[idx as usize]
                } else if idx < 232 {
                    let v = idx - 16;
                    let r = (v / 36) % 6;
                    let g = (v / 6) % 6;
                    let b = v % 6;
                    let to_u8 = |x: u8| if x == 0 { 0 } else { 55 + x * 40 };
                    Rgba::from_rgb_u8(to_u8(r), to_u8(g), to_u8(b))
                } else {
                    let gray = 8 + (idx - 232) * 10;
                    Rgba::from_rgb_u8(gray, gray, gray)
                }
            }
        }
    }

    pub fn render(&mut self, mgr: &TabManager, cfg: &Config, ov: &OverlayState<'_>) -> bool {
        let raw_dt = self.last_frame.elapsed().as_secs_f32();
        let dt = if self.was_animating { raw_dt.clamp(0.001, 0.033) } else { 0.016 };
        self.last_frame = Instant::now();

        let drawer_target = if ov.drawer_open { 1.0 } else { 0.0 };
        let drawer_diff = drawer_target - self.drawer_t;
        let mut animating = false;
        if drawer_diff.abs() > 0.003 {
            let step = (dt * 7.5).min(1.0);
            self.drawer_t = if drawer_diff > 0.0 {
                (self.drawer_t + step).min(1.0)
            } else {
                (self.drawer_t - step).max(0.0)
            };
            animating = true;
        } else {
            self.drawer_t = drawer_target;
        }
        let drawer_ease = 1.0 - (1.0 - self.drawer_t).powi(3);

        let pal = cfg.palette();
        let ansi = pal.ansi_rgba();
        let bg_solid = Rgba::from_hex(&pal.background);
        let bg_alpha = if cfg.backdrop == BackdropMode::Solid { 1.0 } else { cfg.opacity };
        let bg_glass = bg_solid.with_alpha(bg_alpha);
        let fg_default = Rgba::from_hex(&pal.foreground);
        let surface = Rgba::from_hex(&pal.surface);
        let surface_hover = Rgba::from_hex(&pal.surface_hover);
        let muted = Rgba::from_hex(&pal.muted);
        let accent = Rgba::from_hex(&pal.accent);
        let accent_bright = Rgba::from_hex(&pal.accent_bright);
        let border = Rgba::from_hex(&pal.border);
        let selection_col = Rgba::from_hex(&pal.selection).with_alpha(0.75);

        let (win_w, win_h) = self.dip_size();
        self.hit_regions.clear();

        unsafe {
            self.d2d.BeginDraw();
            self.d2d.Clear(Some(&to_d2d_color(bg_glass)));

            // Optional translucent wallpaper background (aspect-ratio-preserving cover crop, right-biased for side art)
            if let Some(ref bmp) = self.wallpaper_bmp {
                let sz = bmp.GetSize();
                let dst_w = win_w.max(1.0);
                let dst_h = (win_h - TITLEBAR_H).max(1.0);
                let img_aspect = (sz.width / sz.height.max(1.0)).max(0.01);
                let dst_aspect = dst_w / dst_h;
                let src = if img_aspect > dst_aspect {
                    let crop_w = sz.height * dst_aspect;
                    let left = (sz.width - crop_w).max(0.0);
                    D2D_RECT_F { left, top: 0.0, right: sz.width, bottom: sz.height }
                } else {
                    let crop_h = sz.width / dst_aspect;
                    let top = ((sz.height - crop_h) * 0.5).max(0.0);
                    D2D_RECT_F { left: 0.0, top, right: sz.width, bottom: (top + crop_h).min(sz.height) }
                };
                let dest = D2D_RECT_F { left: 0.0, top: TITLEBAR_H, right: win_w, bottom: win_h };
                self.d2d.DrawBitmap(
                    bmp,
                    Some(&dest),
                    cfg.background_image_opacity,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&src),
                    None,
                );
            }

            // 1. Custom Kuro Glass Titlebar + Animated Pill Tabs
            if self.draw_titlebar(mgr, cfg, &pal, win_w, ov.hover_hit, ov.drawer_open, ov.is_maximized, ov.renaming_tab, dt) {
                animating = true;
            }

            // 2. Terminal Panes + Search Highlights + Scrollbar + Ghost-Text + Smooth Cursor
            let term_area = self.terminal_area(ov.drawer_open);
            let layout = mgr.active_layout(term_area);
            let multi_pane = layout.len() > 1;
            let active_pane_id = mgr.active_pane_id();

            for (pane_id, rect) in &layout {
                self.hit_regions.push(HitRegion {
                    rect: *rect,
                    hit: UiHit::Pane(*pane_id),
                });
                if let Some(pane) = mgr.panes.get(pane_id) {
                    let is_active = Some(*pane_id) == active_pane_id;
                    let pane_ghost = if is_active && ov.window_focused && !ov.search_open && !ov.palette_open {
                        ov.ghost_suffix
                    } else {
                        None
                    };
                    let pane_matches = if is_active && ov.search_open { ov.search_matches } else { &[] };
                    if self.draw_pane(
                        pane,
                        *rect,
                        cfg,
                        &pal,
                        &ansi,
                        fg_default,
                        bg_solid,
                        muted,
                        selection_col,
                        accent,
                        accent_bright,
                        border,
                        is_active,
                        multi_pane,
                        ov.cursor_visible && ov.window_focused && is_active && !ov.search_open && !ov.palette_open,
                        pane_ghost,
                        pane_matches,
                        ov.search_active,
                        dt,
                    ) {
                        animating = true;
                    }
                }
            }

            // 3. Smooth Slide-Over Customization Drawer (Ctrl+,)
            if self.drawer_t > 0.002 {
                self.fill_rect(
                    RectF { x: 0.0, y: TITLEBAR_H, w: win_w, h: win_h - TITLEBAR_H },
                    Rgba::new(0.0, 0.0, 0.0, 0.22 * drawer_ease),
                );
                let drawer_rect = RectF {
                    x: win_w - DRAWER_W * drawer_ease,
                    y: TITLEBAR_H,
                    w: DRAWER_W,
                    h: win_h - TITLEBAR_H,
                };
                self.draw_settings_drawer(drawer_rect, cfg, &pal, surface, surface_hover, fg_default, muted, accent, accent_bright, border, ov.hover_hit);
            }

            // 4. Floating Scrollback Search Bar (Ctrl+Shift+F)
            if ov.search_open {
                self.draw_search_bar(win_w, ov, surface, surface_hover, fg_default, muted, accent, accent_bright, border);
            }

            // 5. Floating Command Palette Modal (Ctrl+Shift+P)
            if ov.palette_open {
                self.draw_command_palette(win_w, win_h, ov, surface, surface_hover, fg_default, muted, accent, accent_bright, border);
            }

            let _ = self.d2d.EndDraw(None, None);
            let _ = self.swap_chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
        }
        self.was_animating = animating;
        animating
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_titlebar(
        &mut self,
        mgr: &TabManager,
        cfg: &Config,
        pal: &ThemePalette,
        win_w: f32,
        hover: UiHit,
        drawer_open: bool,
        is_maximized: bool,
        renaming_tab: Option<(usize, &str)>,
        dt: f32,
    ) -> bool {
        let bg = Rgba::from_hex(&pal.background).with_alpha((cfg.opacity + 0.08).min(1.0));
        let surface = Rgba::from_hex(&pal.surface);
        let surface_hover = Rgba::from_hex(&pal.surface_hover);
        let fg = Rgba::from_hex(&pal.foreground);
        let muted = Rgba::from_hex(&pal.muted);
        let accent = Rgba::from_hex(&pal.accent);
        let accent_bright = Rgba::from_hex(&pal.accent_bright);
        let border = Rgba::from_hex(&pal.border);

        // Layered custom header surface + subtle top bevel & bottom hairline
        self.fill_rect(RectF { x: 0.0, y: 0.0, w: win_w, h: TITLEBAR_H }, bg);
        self.fill_rect(RectF { x: 0.0, y: 0.0, w: win_w, h: 1.0 }, fg.with_alpha(0.06));
        self.fill_rect(RectF { x: 0.0, y: TITLEBAR_H - 1.0, w: win_w, h: 1.0 }, border.with_alpha(0.55));

        // Right cluster: sleek rounded pill window controls + vertical divider + Settings + Split
        let close_r = RectF { x: win_w - 42.0, y: 7.0, w: 34.0, h: 28.0 };
        let max_r = RectF { x: close_r.x - 37.0, y: 7.0, w: 34.0, h: 28.0 };
        let min_r = RectF { x: max_r.x - 37.0, y: 7.0, w: 34.0, h: 28.0 };
        let sep_x = min_r.x - 9.0;
        let gear_r = RectF { x: sep_x - 38.0, y: 7.0, w: 30.0, h: 28.0 };
        let split_r = RectF { x: gear_r.x - 34.0, y: 7.0, w: 30.0, h: 28.0 };

        // Subtle separator between action icons and window buttons
        self.fill_rect(RectF { x: sep_x, y: 13.0, w: 1.0, h: 16.0 }, border.with_alpha(0.55));

        // Split Pane button (one-click vertical split)
        if hover == UiHit::SplitPane {
            self.fill_round_rect(split_r, 7.0, surface_hover);
        }
        self.draw_icon_split(split_r, if hover == UiHit::SplitPane { fg } else { muted });
        self.hit_regions.push(HitRegion { rect: split_r, hit: UiHit::SplitPane });

        // Settings button (vector gear dead-center inside button)
        let gear_bg = if drawer_open {
            accent.with_alpha(0.28)
        } else if hover == UiHit::ToggleSettings {
            surface_hover
        } else {
            Rgba::new(0.0, 0.0, 0.0, 0.0)
        };
        self.fill_round_rect(gear_r, 7.0, gear_bg);
        if drawer_open {
            self.stroke_round_rect(gear_r, 7.0, 1.0, accent);
        }
        self.draw_icon_gear(gear_r, if drawer_open { accent_bright } else if hover == UiHit::ToggleSettings { fg } else { muted });
        self.hit_regions.push(HitRegion { rect: gear_r, hit: UiHit::ToggleSettings });

        // Rounded pill Min / Max(or Restore) / Close vector buttons
        for (r, hit, is_close) in [
            (min_r, UiHit::WinMin, false),
            (max_r, UiHit::WinMax, false),
            (close_r, UiHit::WinClose, true),
        ] {
            if hover == hit {
                let c = if is_close { accent } else { surface_hover };
                self.fill_round_rect(r, 7.0, c);
            }
            let txt_c = if hover == hit {
                Rgba::new(1.0, 1.0, 1.0, 1.0)
            } else {
                muted
            };
            match hit {
                UiHit::WinMin => self.draw_icon_minus(r, 4.8, 1.3, txt_c),
                UiHit::WinMax => {
                    if is_maximized {
                        self.draw_icon_restore(r, 1.25, txt_c);
                    } else {
                        self.draw_icon_maximize(r, 4.8, 1.25, txt_c);
                    }
                }
                UiHit::WinClose => self.draw_icon_close(r, 4.5, 1.4, txt_c),
                _ => {}
            }
            self.hit_regions.push(HitRegion { rect: r, hit });
        }

        // Left Kuro Signature Brand Badge (`>_` pill)
        let brand_r = RectF { x: 10.0, y: 8.0, w: 26.0, h: 26.0 };
        self.fill_round_rect(brand_r, 7.0, surface.with_alpha(0.92));
        self.stroke_round_rect(brand_r, 7.0, 1.1, accent.with_alpha(0.75));
        self.draw_brand_mark(brand_r, accent_bright, fg);
        self.hit_regions.push(HitRegion { rect: brand_r, hit: UiHit::ToggleSettings });

        // Pill Tabs with active status dot + sliding bottom accent bar
        let mut x = 44.0;
        let max_tabs_right = split_r.x - 215.0;
        let tab_count = mgr.tabs.len().max(1);
        let tab_w = ((max_tabs_right - x - 36.0) / tab_count as f32).clamp(96.0, 156.0);

        let mut active_tab_rect: Option<RectF> = None;
        for i in 0..mgr.tabs.len() {
            let active = i == mgr.active_tab;
            let tr = RectF { x, y: 7.0, w: tab_w, h: 28.0 };
            let bg_t = if active {
                surface
            } else if hover == UiHit::Tab(i) || hover == UiHit::TabClose(i) {
                surface_hover.with_alpha(0.72)
            } else {
                Rgba::new(0.0, 0.0, 0.0, 0.0)
            };
            let is_renaming = renaming_tab.map_or(false, |(idx, _)| idx == i);
            self.fill_round_rect(tr, 8.0, bg_t);
            if is_renaming {
                self.stroke_round_rect(tr, 8.0, 1.3, accent_bright);
            } else if active {
                self.stroke_round_rect(tr, 8.0, 1.0, border.with_alpha(0.65));
            }
            if active {
                active_tab_rect = Some(tr);
                self.fill_round_rect(
                    RectF { x: tr.x + 10.0, y: tr.y + 11.0, w: 6.0, h: 6.0 },
                    3.0,
                    accent_bright,
                );
            }

            let title: String = if let Some((_, buf)) = renaming_tab.filter(|(idx, _)| *idx == i) {
                format!("{}|", buf.chars().take(12).collect::<String>())
            } else {
                mgr.tab_title(i).chars().take(13).collect()
            };
            let txt_x = if active { tr.x + 21.0 } else { tr.x + 12.0 };
            self.draw_text_ui(
                &title,
                RectF { x: txt_x, y: tr.y, w: (tr.x + tr.w - 26.0 - txt_x).max(20.0), h: tr.h - 1.0 },
                if active { fg } else { muted },
                active,
                false,
            );

            // Tab close button (dead-center vector X)
            let cr = RectF { x: tr.x + tr.w - 24.0, y: tr.y + 4.0, w: 20.0, h: 20.0 };
            if active || hover == UiHit::Tab(i) || hover == UiHit::TabClose(i) {
                if hover == UiHit::TabClose(i) {
                    self.fill_round_rect(cr, 5.0, accent.with_alpha(0.35));
                }
                self.draw_icon_close(cr, 3.5, 1.35, if hover == UiHit::TabClose(i) { fg } else { muted });
            }
            self.hit_regions.push(HitRegion { rect: tr, hit: UiHit::Tab(i) });
            self.hit_regions.push(HitRegion { rect: cr, hit: UiHit::TabClose(i) });

            x += tab_w + 5.0;
        }

        // Smooth sliding crimson indicator under active tab
        let mut tab_anim = false;
        if let Some(tr) = active_tab_rect {
            let tx = tr.x + 10.0;
            let tw = tr.w - 20.0;
            if !self.tab_ind_init {
                self.tab_ind_x = tx;
                self.tab_ind_w = tw;
                self.tab_ind_init = true;
            } else {
                let k = 1.0 - (-dt * 24.0).exp();
                self.tab_ind_x += (tx - self.tab_ind_x) * k;
                self.tab_ind_w += (tw - self.tab_ind_w) * k;
                if (tx - self.tab_ind_x).abs() > 0.35 || (tw - self.tab_ind_w).abs() > 0.35 {
                    tab_anim = true;
                } else {
                    self.tab_ind_x = tx;
                    self.tab_ind_w = tw;
                }
            }
            self.fill_round_rect(
                RectF { x: self.tab_ind_x, y: tr.y + tr.h - 2.0, w: self.tab_ind_w, h: 2.0 },
                1.0,
                accent_bright,
            );
        }

        // '+' new tab button (dead-center vector plus)
        let plus_r = RectF { x, y: 7.0, w: 28.0, h: 28.0 };
        if hover == UiHit::NewTab {
            self.fill_round_rect(plus_r, 7.0, surface_hover);
        }
        self.draw_icon_plus(plus_r, 4.8, 1.6, accent_bright);
        self.hit_regions.push(HitRegion { rect: plus_r, hit: UiHit::NewTab });
        x += 34.0;

        // Unified Recessed Segmented Shell Switcher Bar (`[ bash | pwsh | cmd | wsl ]`)
        let shown_profs = cfg.profiles.len().min(4);
        let pill_w = 44.0;
        let seg_pad = 3.0;
        let seg_gap = 2.0;
        let seg_total_w = seg_pad * 2.0 + shown_profs as f32 * pill_w + (shown_profs.saturating_sub(1)) as f32 * seg_gap;
        if shown_profs > 0 && x + seg_total_w + 16.0 < split_r.x {
            let track_r = RectF { x, y: 8.0, w: seg_total_w, h: 26.0 };
            self.fill_round_rect(track_r, 8.0, surface.with_alpha(0.45));
            self.stroke_round_rect(track_r, 8.0, 1.0, border.with_alpha(0.45));
            let mut px = x + seg_pad;
            for (pi, prof) in cfg.profiles.iter().take(shown_profs).enumerate() {
                let pr = RectF { x: px, y: track_r.y + 2.0, w: pill_w, h: 22.0 };
                let is_hov = hover == UiHit::ProfileChip(pi);
                let is_def = cfg.default_profile.eq_ignore_ascii_case(&prof.name);
                if is_hov {
                    self.fill_round_rect(pr, 5.5, surface_hover);
                } else if is_def {
                    self.fill_round_rect(pr, 5.5, accent.with_alpha(0.18));
                }
                self.draw_text_center(
                    &prof.name,
                    pr,
                    if is_hov { fg } else if is_def { accent_bright } else { muted },
                    is_def,
                    true,
                );
                self.hit_regions.push(HitRegion { rect: pr, hit: UiHit::ProfileChip(pi) });
                px += pill_w + seg_gap;
            }
            x += seg_total_w + 8.0;
        }

        // Remaining empty strip is window drag bar
        if x < split_r.x {
            self.hit_regions.push(HitRegion {
                rect: RectF { x, y: 0.0, w: split_r.x - x, h: TITLEBAR_H },
                hit: UiHit::DragBar,
            });
        }
        tab_anim
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &mut self,
        pane: &TerminalPane,
        rect: RectF,
        cfg: &Config,
        pal: &ThemePalette,
        ansi: &[Rgba; 16],
        fg_default: Rgba,
        bg_default: Rgba,
        muted: Rgba,
        selection_col: Rgba,
        accent: Rgba,
        accent_bright: Rgba,
        border: Rgba,
        is_active: bool,
        multi_pane: bool,
        draw_cursor: bool,
        ghost_suffix: Option<&str>,
        search_matches: &[SearchMatch],
        search_active: usize,
        dt: f32,
    ) -> bool {
        unsafe {
            self.d2d.PushAxisAlignedClip(&d2d_rect(rect), D2D1_ANTIALIAS_MODE_ALIASED);
        }

        if multi_pane {
            let bcol = if is_active { accent.with_alpha(0.65) } else { border.with_alpha(0.4) };
            self.stroke_round_rect(
                RectF { x: rect.x + 1.0, y: rect.y + 1.0, w: rect.w - 2.0, h: rect.h - 2.0 },
                4.0,
                if is_active { 1.5 } else { 1.0 },
                bcol,
            );
        }

        let origin_x = rect.x + cfg.padding_x;
        let origin_y = rect.y + cfg.padding_y;
        let cw = self.cell_w;
        let ch = self.cell_h;
        let cursor_col = Rgba::from_hex(&pal.cursor);

        // Lock terminal snapshot
        let term = pane.term.lock();
        let history_size = term.grid().history_size();
        let content = term.renderable_content();
        let display_offset = content.display_offset as i32;
        let sel = content.selection;
        let cursor = content.cursor;
        let screen_lines = term.screen_lines();

        // Collect only non-empty/styled visible cells grouped by row for fast batched rendering
        struct RowCell {
            col: usize,
            c: char,
            fg: Rgba,
            bg: Option<Rgba>,
            bold: bool,
            italic: bool,
            underline: bool,
            strike: bool,
            selected: bool,
        }

        let mut rows_cells: Vec<Vec<RowCell>> = (0..screen_lines).map(|_| Vec::new()).collect();
        for cell in content.display_iter {
            let vis_row = cell.point.line.0 + display_offset;
            if vis_row < 0 || (vis_row as usize) >= screen_lines {
                continue;
            }
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let selected = sel.map_or(false, |s| {
                s.contains_cell(
                    &cell,
                    cursor.point,
                    alacritty_terminal::term::RenderableCursor {
                        shape: cursor.shape,
                        point: cursor.point,
                    }
                    .shape,
                )
            });
            let default_bg = matches!(cell.bg, Color::Named(NamedColor::Background));
            if (cell.c == ' ' || cell.c == '\0')
                && default_bg
                && !selected
                && !flags.intersects(Flags::INVERSE | Flags::UNDERLINE | Flags::STRIKEOUT)
            {
                continue;
            }
            let mut fg = Self::resolve_color(cell.fg, ansi, fg_default, bg_default, muted, cursor_col);
            let mut bg = if default_bg {
                None
            } else {
                Some(Self::resolve_color(cell.bg, ansi, fg_default, bg_default, muted, cursor_col))
            };
            if flags.contains(Flags::INVERSE) {
                let old_fg = fg;
                fg = bg.unwrap_or(bg_default);
                bg = Some(old_fg);
            }
            if flags.contains(Flags::DIM) {
                fg = fg.with_alpha(0.62);
            }
            rows_cells[vis_row as usize].push(RowCell {
                col: cell.point.column.0,
                c: cell.c,
                fg,
                bg,
                bold: flags.contains(Flags::BOLD),
                italic: flags.contains(Flags::ITALIC),
                underline: flags.contains(Flags::UNDERLINE),
                strike: flags.contains(Flags::STRIKEOUT),
                selected,
            });
        }
        drop(term);

        // Pass 1: cell backgrounds & selection rects (align vertically with glyph box so powerline pills sit flush)
        let bg_pad = ((ch - self.glyph_h) * 0.5).max(0.0);
        for (r_idx, row) in rows_cells.iter().enumerate() {
            let y = origin_y + r_idx as f32 * ch;
            for cell in row {
                let x = origin_x + cell.col as f32 * cw;
                if cell.selected {
                    self.fill_rect(RectF { x, y, w: cw + 0.5, h: ch + 0.5 }, selection_col);
                } else if let Some(b) = cell.bg {
                    self.fill_rect(
                        RectF { x, y: y + bg_pad, w: cw + 0.5, h: self.glyph_h + 0.5 },
                        b,
                    );
                }
            }
        }

        // Pass 1.5: Scrollback Search Match Highlights (Ctrl+Shift+F)
        for (mi, m) in search_matches.iter().enumerate() {
            let vis_row = m.line + display_offset;
            if vis_row < 0 || (vis_row as usize) >= screen_lines {
                continue;
            }
            let mx = origin_x + m.col as f32 * cw;
            let my = origin_y + vis_row as f32 * ch + bg_pad;
            let mw = (m.len as f32 * cw).max(cw);
            let col = if mi == search_active {
                accent_bright.with_alpha(0.65)
            } else {
                Rgba::from_hex("#e6c18a").with_alpha(0.35)
            };
            self.fill_round_rect(RectF { x: mx - 1.0, y: my, w: mw + 2.0, h: self.glyph_h }, 3.0, col);
        }

        // Pass 2: Kitty / Sixel GPU images (locked to abs_row across resizes & smooth scrollback!)
        {
            let gfx = pane.graphics.lock();
            for pl in &gfx.placements {
                let vis_row = crate::graphics::visual_row_for(pl.abs_row, history_size, display_offset);
                if !crate::graphics::is_placement_visible(vis_row, pl.rows, screen_lines) {
                    continue;
                }
                let key = (pane.id, pl.image_id);
                if !self.bitmap_cache.contains_key(&key) {
                    if let Some(img) = gfx.images.get(&pl.image_id) {
                        if let Some(bmp) = self.upload_bgra(img.width, img.height, &img.bgra) {
                            self.bitmap_cache.insert(key, bmp);
                        }
                    }
                }
                if let Some(bmp) = self.bitmap_cache.get(&key) {
                    let bx = origin_x + pl.col as f32 * cw;
                    let by = origin_y + vis_row as f32 * ch;
                    let box_w = pl.cols as f32 * cw;
                    let box_h = pl.rows as f32 * ch;
                    // Preserve exact aspect ratio inside target cell box!
                    let (dw, dh) = if let Some(img) = gfx.images.get(&pl.image_id) {
                        let aspect = img.width as f32 / img.height.max(1) as f32;
                        let target_aspect = box_w / box_h.max(1.0);
                        if aspect > target_aspect {
                            (box_w, box_w / aspect)
                        } else {
                            (box_h * aspect, box_h)
                        }
                    } else {
                        (box_w, box_h)
                    };
                    let dest = D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + dw,
                        bottom: by + dh,
                    };
                    unsafe {
                        self.d2d.DrawBitmap(
                            bmp,
                            Some(&dest),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    }
                }
            }
        }

        // Pass 3: Batched DirectWrite text runs per row (zero per-run heap allocs, fast path for ASCII)
        let mut run = String::with_capacity(128);
        let mut wide = Vec::<u16>::with_capacity(128);
        for (r_idx, row) in rows_cells.iter().enumerate() {
            let y = origin_y + r_idx as f32 * ch;
            let mut i = 0;
            while i < row.len() {
                if row[i].c == ' ' || row[i].c == '\0' {
                    i += 1;
                    continue;
                }
                let start_col = row[i].col;
                let fg = row[i].fg;
                let bold = row[i].bold;
                let italic = row[i].italic;
                let underline = row[i].underline;
                let strike = row[i].strike;

                run.clear();
                let mut has_non_ascii = false;
                let mut expected_col = start_col;
                while i < row.len()
                    && row[i].col == expected_col
                    && row[i].c != '\0'
                    && row[i].bold == bold
                    && row[i].italic == italic
                    && (row[i].fg.r - fg.r).abs() < 0.004
                    && (row[i].fg.g - fg.g).abs() < 0.004
                    && (row[i].fg.b - fg.b).abs() < 0.004
                    && (row[i].fg.a - fg.a).abs() < 0.01
                {
                    // Flush before non-ASCII symbols/Nerd Font glyphs so each wide glyph aligns to its cell!
                    if !row[i].c.is_ascii() && !run.is_empty() {
                        break;
                    }
                    run.push(row[i].c);
                    let was_non_ascii = !row[i].c.is_ascii();
                    if was_non_ascii {
                        has_non_ascii = true;
                    }
                    expected_col += 1;
                    i += 1;
                    if was_non_ascii {
                        break;
                    }
                }

                let x = origin_x + start_col as f32 * cw;
                let y_glyph = y + bg_pad;
                let run_w = (expected_col - start_col) as f32 * cw;
                wide.clear();
                wide.extend(run.encode_utf16());
                let fmt = if bold {
                    &self.font_bold
                } else if italic {
                    &self.font_italic
                } else {
                    &self.font_regular
                };
                let draw_opts = if has_non_ascii {
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
                } else {
                    D2D1_DRAW_TEXT_OPTIONS_NONE
                };
                unsafe {
                    self.brush.SetColor(&to_d2d_color(fg));
                    self.d2d.DrawText(
                        &wide,
                        fmt,
                        &D2D_RECT_F {
                            left: x,
                            top: y_glyph,
                            right: x + run_w + cw * 2.0,
                            bottom: y_glyph + self.glyph_h + 4.0,
                        },
                        &self.brush,
                        draw_opts,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if underline {
                    self.fill_rect(RectF { x, y: y + ch - 2.0, w: run_w, h: 1.0 }, fg);
                }
                if strike {
                    self.fill_rect(RectF { x, y: y + ch * 0.5, w: run_w, h: 1.0 }, fg);
                }
            }
        }

        // Pass 3.5: Inline GPU Ghost-Text Command Autosuggestion (Fish/Warp style)
        let vis_cursor_row = cursor.point.line.0 + display_offset;
        if let Some(ghost) = ghost_suffix {
            if !ghost.is_empty() && vis_cursor_row >= 0 && (vis_cursor_row as usize) < screen_lines {
                let gx = origin_x + cursor.point.column.0 as f32 * cw;
                let gy = origin_y + vis_cursor_row as f32 * ch + bg_pad;
                let max_x = (rect.x + rect.w - cfg.padding_x).max(gx);
                let avail_cols = ((max_x - gx) / cw).floor().max(0.0) as usize;
                if avail_cols > 0 {
                    let clipped: String = ghost.chars().take(avail_cols).collect();
                    let wide: Vec<u16> = clipped.encode_utf16().collect();
                    unsafe {
                        self.brush.SetColor(&to_d2d_color(muted.with_alpha(0.56)));
                        self.d2d.DrawText(
                            &wide,
                            &self.font_italic,
                            &D2D_RECT_F {
                                left: gx,
                                top: gy,
                                right: max_x + cw,
                                bottom: gy + self.glyph_h + 4.0,
                            },
                            &self.brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
        }

        // Pass 4: Smoothly Gliding Cursor (Neovide/Ghostty lerp with instant snap on jumps)
        let mut cursor_anim = false;
        if draw_cursor {
            if vis_cursor_row >= 0 && (vis_cursor_row as usize) < screen_lines {
                let target_x = origin_x + cursor.point.column.0 as f32 * cw;
                let target_y = origin_y + vis_cursor_row as f32 * ch;
                let big_jump = (target_y - self.cursor_y).abs() > ch * 4.0
                    || (target_x - self.cursor_x).abs() > cw * 40.0;
                if !self.cursor_init || self.cursor_pane != pane.id || big_jump {
                    self.cursor_x = target_x;
                    self.cursor_y = target_y;
                    self.cursor_pane = pane.id;
                    self.cursor_init = true;
                } else {
                    let k = 1.0 - (-dt * 30.0).exp();
                    self.cursor_x += (target_x - self.cursor_x) * k;
                    self.cursor_y += (target_y - self.cursor_y) * k;
                    if (target_x - self.cursor_x).abs() > 0.35 || (target_y - self.cursor_y).abs() > 0.35 {
                        cursor_anim = true;
                    } else {
                        self.cursor_x = target_x;
                        self.cursor_y = target_y;
                    }
                }

                let cx = self.cursor_x;
                let cy = self.cursor_y;
                let c_rect = match cfg.cursor_style {
                    CursorStyle::Beam => RectF { x: cx, y: cy + 2.0, w: 2.0, h: ch - 4.0 },
                    CursorStyle::Block => RectF { x: cx, y: cy + 1.0, w: cw, h: ch - 2.0 },
                    CursorStyle::Underline => RectF { x: cx, y: cy + ch - 3.0, w: cw, h: 2.5 },
                };
                if cfg.cursor_glow {
                    self.fill_round_rect(
                        RectF { x: c_rect.x - 3.0, y: c_rect.y - 2.0, w: c_rect.w + 6.0, h: c_rect.h + 4.0 },
                        4.0,
                        accent_bright.with_alpha(0.28),
                    );
                }
                self.fill_round_rect(
                    c_rect,
                    1.0,
                    if cfg.cursor_style == CursorStyle::Block {
                        accent_bright.with_alpha(0.55)
                    } else {
                        accent_bright
                    },
                );
            }
        }

        // Pass 5: Sleek Scrollbar Indicator when scrolled into history
        if history_size > 0 && display_offset > 0 {
            let total = (history_size + screen_lines) as f32;
            let track_h = (rect.h - 16.0).max(24.0);
            let thumb_h = ((screen_lines as f32 / total) * track_h).clamp(24.0, track_h * 0.6);
            let frac = 1.0 - (display_offset as f32 / history_size as f32).clamp(0.0, 1.0);
            let thumb_y = rect.y + 8.0 + frac * (track_h - thumb_h);
            self.fill_round_rect(
                RectF { x: rect.x + rect.w - 7.0, y: thumb_y, w: 4.0, h: thumb_h },
                2.0,
                accent_bright.with_alpha(0.55),
            );
        }

        unsafe {
            self.d2d.PopAxisAlignedClip();
        }
        cursor_anim
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_search_bar(
        &mut self,
        win_w: f32,
        ov: &OverlayState<'_>,
        surface: Rgba,
        surface_hover: Rgba,
        fg: Rgba,
        muted: Rgba,
        accent: Rgba,
        accent_bright: Rgba,
        border: Rgba,
    ) {
        let bw = 330.0f32.min(win_w - 24.0);
        let bh = 34.0;
        let bx = (win_w - bw - 14.0).max(12.0);
        let by = TITLEBAR_H + 10.0;
        let bar = RectF { x: bx, y: by, w: bw, h: bh };
        self.fill_round_rect(
            RectF { x: bx + 2.0, y: by + 3.0, w: bw, h: bh },
            8.0,
            Rgba::new(0.0, 0.0, 0.0, 0.35),
        );
        self.fill_round_rect(bar, 8.0, surface.with_alpha(0.97));
        self.stroke_round_rect(bar, 8.0, 1.1, accent.with_alpha(0.8));
        self.hit_regions.push(HitRegion { rect: bar, hit: UiHit::None });

        let close_r = RectF { x: bx + bw - 28.0, y: by + 5.0, w: 24.0, h: 24.0 };
        let next_r = RectF { x: close_r.x - 25.0, y: by + 5.0, w: 24.0, h: 24.0 };
        let prev_r = RectF { x: next_r.x - 25.0, y: by + 5.0, w: 24.0, h: 24.0 };
        let cnt_r = RectF { x: prev_r.x - 50.0, y: by, w: 48.0, h: bh };
        let inp_r = RectF { x: bx + 12.0, y: by, w: (cnt_r.x - bx - 14.0).max(40.0), h: bh };

        if ov.search_query.is_empty() {
            self.draw_text_ui("Find in scrollback...", inp_r, muted.with_alpha(0.75), false, false);
        } else {
            let txt = format!("{}|", ov.search_query);
            self.draw_text_ui(&txt, inp_r, fg, false, false);
        }

        let count_txt = if ov.search_matches.is_empty() {
            if ov.search_query.is_empty() { String::new() } else { "0/0".into() }
        } else {
            format!("{}/{}", ov.search_active + 1, ov.search_matches.len())
        };
        self.draw_text_center(&count_txt, cnt_r, if ov.search_matches.is_empty() { muted } else { accent_bright }, true, true);

        for (r, hit, label) in [
            (prev_r, UiHit::SearchPrev, "▲"),
            (next_r, UiHit::SearchNext, "▼"),
        ] {
            if ov.hover_hit == hit {
                self.fill_round_rect(r, 5.0, surface_hover);
            }
            self.draw_text_center(label, r, if ov.hover_hit == hit { fg } else { muted }, false, true);
            self.hit_regions.push(HitRegion { rect: r, hit });
        }
        if ov.hover_hit == UiHit::SearchClose {
            self.fill_round_rect(close_r, 5.0, accent.with_alpha(0.4));
        }
        self.draw_icon_close(close_r, 3.6, 1.35, if ov.hover_hit == UiHit::SearchClose { fg } else { muted });
        self.hit_regions.push(HitRegion { rect: close_r, hit: UiHit::SearchClose });
        let _ = border;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_command_palette(
        &mut self,
        win_w: f32,
        win_h: f32,
        ov: &OverlayState<'_>,
        surface: Rgba,
        surface_hover: Rgba,
        fg: Rgba,
        muted: Rgba,
        accent: Rgba,
        accent_bright: Rgba,
        border: Rgba,
    ) {
        let full = RectF { x: 0.0, y: TITLEBAR_H, w: win_w, h: win_h - TITLEBAR_H };
        self.fill_rect(full, Rgba::new(0.0, 0.0, 0.0, 0.36));
        self.hit_regions.push(HitRegion { rect: full, hit: UiHit::PaletteBackdrop });

        let pw = 450.0f32.min(win_w - 32.0);
        let visible_rows = ov.palette_items.len().min(8);
        let row_h = 30.0;
        let ph = 46.0 + (visible_rows.max(1) as f32) * row_h + 10.0;
        let px = ((win_w - pw) * 0.5).max(16.0);
        let py = (TITLEBAR_H + 34.0).min((win_h - ph - 16.0).max(TITLEBAR_H + 8.0));
        let card = RectF { x: px, y: py, w: pw, h: ph };

        self.fill_round_rect(
            RectF { x: px + 4.0, y: py + 6.0, w: pw, h: ph },
            11.0,
            Rgba::new(0.0, 0.0, 0.0, 0.45),
        );
        self.fill_round_rect(card, 10.0, surface.with_alpha(0.98));
        self.stroke_round_rect(card, 10.0, 1.2, accent.with_alpha(0.75));
        self.hit_regions.push(HitRegion { rect: card, hit: UiHit::None });

        // Input row
        let inp = RectF { x: px + 14.0, y: py + 6.0, w: pw - 28.0, h: 32.0 };
        if ov.palette_query.is_empty() {
            self.draw_text_ui("Type a command, theme, or shell...", inp, muted.with_alpha(0.8), false, false);
        } else {
            let txt = format!("{}|", ov.palette_query);
            self.draw_text_ui(&txt, inp, fg, true, false);
        }
        self.fill_rect(RectF { x: px + 10.0, y: py + 42.0, w: pw - 20.0, h: 1.0 }, border.with_alpha(0.6));

        let mut ry = py + 48.0;
        if ov.palette_items.is_empty() {
            self.draw_text_center("No matching commands", RectF { x: px + 12.0, y: ry, w: pw - 24.0, h: row_h }, muted, false, true);
        } else {
            for (idx, (label, shortcut)) in ov.palette_items.iter().take(8).enumerate() {
                let rr = RectF { x: px + 8.0, y: ry, w: pw - 16.0, h: row_h - 2.0 };
                let hit = UiHit::PaletteItem(idx);
                let is_sel = idx == ov.palette_selected;
                let bg = if is_sel {
                    accent.with_alpha(0.28)
                } else if ov.hover_hit == hit {
                    surface_hover
                } else {
                    Rgba::new(0.0, 0.0, 0.0, 0.0)
                };
                self.fill_round_rect(rr, 6.0, bg);
                if is_sel {
                    self.stroke_round_rect(rr, 6.0, 1.0, accent_bright.with_alpha(0.75));
                }
                self.draw_text_ui(
                    label,
                    RectF { x: rr.x + 12.0, y: rr.y, w: rr.w - 116.0, h: rr.h },
                    if is_sel { fg } else { fg.with_alpha(0.9) },
                    is_sel,
                    false,
                );
                if !shortcut.is_empty() {
                    self.draw_text_center(
                        shortcut,
                        RectF { x: rr.x + rr.w - 104.0, y: rr.y, w: 96.0, h: rr.h },
                        if is_sel { accent_bright } else { muted },
                        false,
                        true,
                    );
                }
                self.hit_regions.push(HitRegion { rect: rr, hit });
                ry += row_h;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_drawer(
        &mut self,
        r: RectF,
        cfg: &Config,
        _pal: &ThemePalette,
        surface: Rgba,
        surface_hover: Rgba,
        fg: Rgba,
        muted: Rgba,
        accent: Rgba,
        accent_bright: Rgba,
        border: Rgba,
        hover: UiHit,
    ) {
        // Soft drop shadow along the left edge so the floating drawer separates cleanly from text
        self.fill_rect(RectF { x: r.x - 10.0, y: r.y, w: 10.0, h: r.h }, Rgba::new(0.0, 0.0, 0.0, 0.28));
        self.fill_rect(r, surface.with_alpha(0.96));
        self.fill_rect(RectF { x: r.x, y: r.y, w: 1.0, h: r.h }, border);
        // Absorb clicks on drawer background so they never leak into underlying terminal pane
        self.hit_regions.push(HitRegion { rect: r, hit: UiHit::None });

        let x = r.x + 16.0;
        let w = r.w - 32.0;
        let mut y = r.y + 14.0;

        self.draw_text_ui("Kuro Customization", RectF { x, y, w, h: 22.0 }, fg, true, false);
        y += 22.0;
        self.draw_text_ui("Live hot-reload • ~/.config/kuro/config.toml", RectF { x, y, w, h: 16.0 }, muted, false, true);
        y += 22.0;

        // 1. Theme Presets
        self.draw_text_ui("THEME", RectF { x, y, w, h: 15.0 }, muted, true, true);
        y += 18.0;
        for (idx, preset) in ThemePalette::presets().iter().enumerate() {
            let active = cfg.theme.eq_ignore_ascii_case(&preset.name);
            let br = RectF { x, y, w, h: 22.0 };
            let hit = UiHit::DrawerTheme(idx);
            let bg = if active {
                accent.with_alpha(0.22)
            } else if hover == hit {
                surface_hover
            } else {
                Rgba::from_hex(&preset.background).with_alpha(0.6)
            };
            self.fill_round_rect(br, 6.0, bg);
            if active {
                self.stroke_round_rect(br, 6.0, 1.2, accent);
            }
            self.fill_round_rect(
                RectF { x: br.x + 9.0, y: br.y + 6.0, w: 10.0, h: 10.0 },
                5.0,
                Rgba::from_hex(&preset.accent),
            );
            self.draw_text_ui(&preset.name, RectF { x: br.x + 26.0, y: br.y, w: w - 36.0, h: br.h }, fg, active, true);
            self.hit_regions.push(HitRegion { rect: br, hit });
            y += 25.0;
        }

        y += 4.0;
        // 2. Accent Color Swatches + Reset
        self.draw_text_ui("ACCENT", RectF { x, y, w: 60.0, h: 22.0 }, muted, true, true);
        let mut sx = x + 64.0;
        for (idx, hex) in ACCENT_SWATCHES.iter().enumerate() {
            let sr = RectF { x: sx, y: y + 2.0, w: 18.0, h: 18.0 };
            let hit = UiHit::DrawerAccent(idx);
            let active = cfg.accent_override.eq_ignore_ascii_case(hex);
            self.fill_round_rect(sr, 9.0, Rgba::from_hex(hex));
            if active || hover == hit {
                self.stroke_round_rect(
                    RectF { x: sr.x - 2.0, y: sr.y - 2.0, w: sr.w + 4.0, h: sr.h + 4.0 },
                    11.0,
                    1.5,
                    if active { Rgba::new(1.0, 1.0, 1.0, 0.95) } else { fg.with_alpha(0.6) },
                );
            }
            self.hit_regions.push(HitRegion { rect: sr, hit });
            sx += 26.0;
        }
        let reset_r = RectF { x: x + w - 48.0, y, w: 48.0, h: 22.0 };
        let reset_active = cfg.accent_override.is_empty();
        self.fill_round_rect(
            reset_r,
            5.0,
            if hover == UiHit::DrawerAccentReset {
                surface_hover
            } else if reset_active {
                accent.with_alpha(0.28)
            } else {
                border.with_alpha(0.35)
            },
        );
        self.draw_text_center("Auto", reset_r, fg, reset_active, true);
        self.hit_regions.push(HitRegion { rect: reset_r, hit: UiHit::DrawerAccentReset });
        y += 30.0;

        // 3. Glass Backdrop
        self.draw_text_ui("BACKDROP", RectF { x, y, w, h: 15.0 }, muted, true, true);
        y += 18.0;
        let bw = (w - 12.0) / 4.0;
        for (idx, mode) in BackdropMode::ALL.iter().enumerate() {
            let br = RectF { x: x + idx as f32 * (bw + 4.0), y, w: bw, h: 26.0 };
            let hit = UiHit::DrawerBackdrop(idx);
            let active = cfg.backdrop == *mode;
            self.fill_round_rect(br, 6.0, if active { accent } else if hover == hit { surface_hover } else { border.with_alpha(0.35) });
            self.draw_text_center(
                mode.label(),
                br,
                if active { Rgba::new(1.0, 1.0, 1.0, 1.0) } else { fg },
                active,
                true,
            );
            self.hit_regions.push(HitRegion { rect: br, hit });
        }
        y += 34.0;

        // 4. Stepper rows: Opacity / Font Size / Padding
        for (label, val_txt, h_minus, h_plus) in [
            ("Opacity", format!("{}%", (cfg.opacity * 100.0).round() as i32), UiHit::DrawerOpacityMinus, UiHit::DrawerOpacityPlus),
            ("Font Size", format!("{:.1} pt", cfg.font_size), UiHit::DrawerFontMinus, UiHit::DrawerFontPlus),
            ("Padding", format!("{} px", cfg.padding_x as i32), UiHit::DrawerPaddingMinus, UiHit::DrawerPaddingPlus),
        ] {
            self.draw_text_ui(label, RectF { x, y, w: 110.0, h: 24.0 }, fg, false, false);
            let m_r = RectF { x: x + w - 124.0, y, w: 26.0, h: 24.0 };
            let p_r = RectF { x: x + w - 26.0, y, w: 26.0, h: 24.0 };
            let v_r = RectF { x: m_r.x + m_r.w, y, w: p_r.x - (m_r.x + m_r.w), h: 24.0 };
            self.fill_round_rect(m_r, 6.0, if hover == h_minus { accent } else { surface_hover });
            self.fill_round_rect(p_r, 6.0, if hover == h_plus { accent } else { surface_hover });
            self.draw_icon_minus(m_r, 4.5, 1.6, fg);
            self.draw_icon_plus(p_r, 4.5, 1.6, fg);
            self.draw_text_center(&val_txt, v_r, accent_bright, true, false);
            self.hit_regions.push(HitRegion { rect: m_r, hit: h_minus });
            self.hit_regions.push(HitRegion { rect: p_r, hit: h_plus });
            y += 30.0;
        }

        y += 4.0;
        // 5. Wallpaper Picker + Background Opacity
        self.draw_text_ui("WALLPAPER", RectF { x, y, w, h: 15.0 }, muted, true, true);
        y += 18.0;
        let pick_w = w - 68.0;
        let pick_r = RectF { x, y, w: pick_w, h: 26.0 };
        let clr_r = RectF { x: x + pick_w + 6.0, y, w: 62.0, h: 26.0 };
        let wp_label = if cfg.background_image.trim().is_empty() {
            "Pick Image...".to_string()
        } else {
            let name = std::path::Path::new(&cfg.background_image)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Wallpaper");
            let short: String = name.chars().take(20).collect();
            short
        };
        self.fill_round_rect(pick_r, 6.0, if hover == UiHit::DrawerWallpaperPick { accent } else { surface_hover });
        self.draw_text_ui(&wp_label, RectF { x: pick_r.x + 10.0, y: pick_r.y, w: pick_w - 16.0, h: pick_r.h }, fg, false, true);
        self.fill_round_rect(clr_r, 6.0, if hover == UiHit::DrawerWallpaperClear { accent } else { border.with_alpha(0.35) });
        self.draw_text_center("Clear", clr_r, if hover == UiHit::DrawerWallpaperClear { fg } else { muted }, false, true);
        self.hit_regions.push(HitRegion { rect: pick_r, hit: UiHit::DrawerWallpaperPick });
        self.hit_regions.push(HitRegion { rect: clr_r, hit: UiHit::DrawerWallpaperClear });
        y += 32.0;

        self.draw_text_ui("BG Opacity", RectF { x, y, w: 110.0, h: 24.0 }, fg, false, false);
        let bm_r = RectF { x: x + w - 124.0, y, w: 26.0, h: 24.0 };
        let bp_r = RectF { x: x + w - 26.0, y, w: 26.0, h: 24.0 };
        let bv_r = RectF { x: bm_r.x + bm_r.w, y, w: bp_r.x - (bm_r.x + bm_r.w), h: 24.0 };
        self.fill_round_rect(bm_r, 6.0, if hover == UiHit::DrawerBgOpacityMinus { accent } else { surface_hover });
        self.fill_round_rect(bp_r, 6.0, if hover == UiHit::DrawerBgOpacityPlus { accent } else { surface_hover });
        self.draw_icon_minus(bm_r, 4.5, 1.6, fg);
        self.draw_icon_plus(bp_r, 4.5, 1.6, fg);
        self.draw_text_center(
            &format!("{}%", (cfg.background_image_opacity * 100.0).round() as i32),
            bv_r,
            accent_bright,
            true,
            false,
        );
        self.hit_regions.push(HitRegion { rect: bm_r, hit: UiHit::DrawerBgOpacityMinus });
        self.hit_regions.push(HitRegion { rect: bp_r, hit: UiHit::DrawerBgOpacityPlus });
        y += 34.0;

        // 6. Cursor Style & Glow
        let cs_r = RectF { x, y, w: (w - 8.0) * 0.5, h: 26.0 };
        let cg_r = RectF { x: x + cs_r.w + 8.0, y, w: cs_r.w, h: 26.0 };
        self.fill_round_rect(cs_r, 6.0, if hover == UiHit::DrawerCursorStyle { surface_hover } else { border.with_alpha(0.35) });
        self.draw_text_center(&format!("Cursor: {}", cfg.cursor_style.label()), cs_r, fg, false, true);
        self.fill_round_rect(cg_r, 6.0, if cfg.cursor_glow { accent.with_alpha(0.35) } else { border.with_alpha(0.35) });
        self.draw_text_center(if cfg.cursor_glow { "Glow: ON" } else { "Glow: OFF" }, cg_r, fg, cfg.cursor_glow, true);
        self.hit_regions.push(HitRegion { rect: cs_r, hit: UiHit::DrawerCursorStyle });
        self.hit_regions.push(HitRegion { rect: cg_r, hit: UiHit::DrawerCursorGlow });
        y += 34.0;

        // 7. Default Shell
        self.draw_text_ui("DEFAULT SHELL", RectF { x, y, w, h: 15.0 }, muted, true, true);
        y += 18.0;
        let count = cfg.profiles.len().clamp(1, 4);
        let sw = (w - 4.0 * (count - 1) as f32) / count as f32;
        for (idx, prof) in cfg.profiles.iter().take(4).enumerate() {
            let sr = RectF { x: x + idx as f32 * (sw + 4.0), y, w: sw, h: 26.0 };
            let hit = UiHit::DrawerDefaultShell(idx);
            let active = cfg.default_profile.eq_ignore_ascii_case(&prof.name);
            self.fill_round_rect(sr, 6.0, if active { accent } else if hover == hit { surface_hover } else { border.with_alpha(0.35) });
            self.draw_text_center(&prof.name, sr, if active { Rgba::new(1.0, 1.0, 1.0, 1.0) } else { fg }, active, true);
            self.hit_regions.push(HitRegion { rect: sr, hit });
        }
        y += 34.0;

        // 8. Open config.toml button
        let open_r = RectF { x, y, w, h: 28.0 };
        self.fill_round_rect(open_r, 7.0, if hover == UiHit::DrawerOpenConfig { accent } else { surface_hover });
        self.draw_text_center("Edit config.toml", open_r, fg, true, false);
        self.hit_regions.push(HitRegion { rect: open_r, hit: UiHit::DrawerOpenConfig });
    }

    pub fn hit_test(&self, dip_x: f32, dip_y: f32) -> UiHit {
        // Iterate reverse so top-most overlays (close button, drawer) win over parent rects
        for region in self.hit_regions.iter().rev() {
            if region.rect.contains(dip_x, dip_y) {
                return region.hit;
            }
        }
        UiHit::None
    }
}
