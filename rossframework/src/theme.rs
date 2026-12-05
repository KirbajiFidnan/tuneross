//! 9-slice skin and color-token theme system.
//!
//! Pure data types: color tokens, atlas region definitions, per-state skins,
//! and a [`ThemeManager`] that resolves named themes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const BUILTIN_THEME_NAME: &str = "Dark";

/// Neutral tint for nine-slice skin meshes: atlas pixels are rendered as-is.
pub const SKIN_TINT: egui::Color32 = egui::Color32::WHITE;

/// Converts a straight-alpha `[r, g, b, a]` token to [`egui::Color32`].
pub fn rgba32(c: [u8; 4]) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn list_bg_default() -> [u8; 4] {
    [28, 30, 34, 255]
}

fn list_stripe_bg_default() -> [u8; 4] {
    [32, 34, 38, 255]
}

fn text_primary_default() -> [u8; 4] {
    [214, 217, 222, 255]
}

fn text_muted_default() -> [u8; 4] {
    [142, 148, 158, 255]
}

/// Core UI color tokens shared across the top bar, dockable panels, lists, and viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThemeColors {
    pub clear_color: [u8; 4],
    pub canvas_border: [u8; 4],
    pub selection_fill: [u8; 4],
    pub selection_stroke: [u8; 4],

    pub panel_bg: [u8; 4],
    pub panel_header_bg: [u8; 4],
    pub panel_border: [u8; 4],
    pub selection_bg_fill: [u8; 4],
    pub selection_stroke_color: [u8; 4],

    #[serde(default = "list_bg_default")]
    pub list_bg: [u8; 4],
    #[serde(default = "list_stripe_bg_default")]
    pub list_stripe_bg: [u8; 4],
    #[serde(default = "text_primary_default")]
    pub text_primary: [u8; 4],
    #[serde(default = "text_muted_default")]
    pub text_muted: [u8; 4],
}

impl ThemeColors {
    pub fn clear_color32(&self) -> egui::Color32 { rgba32(self.clear_color) }
    pub fn canvas_border32(&self) -> egui::Color32 { rgba32(self.canvas_border) }
    pub fn selection_fill32(&self) -> egui::Color32 { rgba32(self.selection_fill) }
    pub fn selection_stroke32(&self) -> egui::Color32 { rgba32(self.selection_stroke) }
    pub fn panel_bg32(&self) -> egui::Color32 { rgba32(self.panel_bg) }
    pub fn panel_header_bg32(&self) -> egui::Color32 { rgba32(self.panel_header_bg) }
    pub fn panel_border32(&self) -> egui::Color32 { rgba32(self.panel_border) }
    pub fn selection_bg_fill32(&self) -> egui::Color32 { rgba32(self.selection_bg_fill) }
    pub fn selection_stroke_color32(&self) -> egui::Color32 { rgba32(self.selection_stroke_color) }
    pub fn list_bg32(&self) -> egui::Color32 { rgba32(self.list_bg) }
    pub fn list_stripe_bg32(&self) -> egui::Color32 { rgba32(self.list_stripe_bg) }
    pub fn text_primary32(&self) -> egui::Color32 { rgba32(self.text_primary) }
    pub fn text_muted32(&self) -> egui::Color32 { rgba32(self.text_muted) }
    pub fn disabled_row_scrim32(&self) -> egui::Color32 {
        let [r, g, b, _] = self.panel_bg;
        egui::Color32::from_rgba_unmultiplied(r / 2, g / 2, b / 2, 45)
    }

    /// Clear color as normalized `[r, g, b, a]` floats for wgpu render passes.
    pub fn clear_color_f64(&self) -> [f64; 4] {
        [
            self.clear_color[0] as f64 / 255.0,
            self.clear_color[1] as f64 / 255.0,
            self.clear_color[2] as f64 / 255.0,
            self.clear_color[3] as f64 / 255.0,
        ]
    }
}

/// An atlas region definition: where one skin state lives in the atlas PNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NineSliceSource {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub corner_size: u32,
}

/// The 9 regions a [`NineSliceSource`] divides into, in atlas pixel space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NineSlice {
    pub top_left: egui::Rect,
    pub top_center: egui::Rect,
    pub top_right: egui::Rect,
    pub middle_left: egui::Rect,
    pub center: egui::Rect,
    pub middle_right: egui::Rect,
    pub bottom_left: egui::Rect,
    pub bottom_center: egui::Rect,
    pub bottom_right: egui::Rect,
}

impl NineSlice {
    pub fn from_source(source: &NineSliceSource, atlas_size: (u32, u32)) -> Self {
        let max_w = atlas_size.0.saturating_sub(source.x);
        let max_h = atlas_size.1.saturating_sub(source.y);
        let w = source.width.min(max_w);
        let h = source.height.min(max_h);
        let corner = source.corner_size.min(w / 2).min(h / 2);

        let (x, y) = (source.x as f32, source.y as f32);
        let (w, h) = (w as f32, h as f32);
        let c = corner as f32;
        let rect = |x0: f32, y0: f32, w0: f32, h0: f32| {
            egui::Rect::from_min_size(egui::pos2(x0, y0), egui::vec2(w0, h0))
        };

        Self {
            top_left: rect(x, y, c, c),
            top_center: rect(x + c, y, w - 2.0 * c, c),
            top_right: rect(x + w - c, y, c, c),
            middle_left: rect(x, y + c, c, h - 2.0 * c),
            center: rect(x + c, y + c, w - 2.0 * c, h - 2.0 * c),
            middle_right: rect(x + w - c, y + c, c, h - 2.0 * c),
            bottom_left: rect(x, y + h - c, c, c),
            bottom_center: rect(x + c, y + h - c, w - 2.0 * c, c),
            bottom_right: rect(x + w - c, y + h - c, c, c),
        }
    }
}

/// Widget interaction state a skin can be drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SkinState {
    Normal,
    Hover,
    Pressed,
    Disabled,
}

/// A 9-slice skin: one atlas PNG plus a [`NineSliceSource`] per state.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Skin {
    pub atlas_path: String,
    pub normal: NineSliceSource,
    pub hover: NineSliceSource,
    pub pressed: NineSliceSource,
    pub disabled: NineSliceSource,
}

impl Skin {
    pub fn source_for(&self, state: SkinState) -> &NineSliceSource {
        match state {
            SkinState::Normal => &self.normal,
            SkinState::Hover => &self.hover,
            SkinState::Pressed => &self.pressed,
            SkinState::Disabled => &self.disabled,
        }
    }
}

/// A named theme: colors plus optional named 9-slice skins.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Theme {
    pub name: String,
    pub version: String,
    pub colors: ThemeColors,
    pub skins: HashMap<String, Skin>,
}

impl Theme {
    pub fn default_dark() -> Self {
        Self {
            name: BUILTIN_THEME_NAME.to_string(),
            version: "1.0.0".to_string(),
            colors: ThemeColors {
                clear_color: [26, 27, 30, 255],
                canvas_border: [58, 61, 68, 255],
                selection_fill: [128, 142, 162, 36],
                selection_stroke: [128, 142, 162, 255],
                panel_bg: [35, 37, 41, 255],
                panel_header_bg: [44, 46, 51, 255],
                panel_border: [58, 61, 68, 255],
                selection_bg_fill: [64, 73, 86, 255],
                selection_stroke_color: [128, 142, 162, 255],
                list_bg: list_bg_default(),
                list_stripe_bg: list_stripe_bg_default(),
                text_primary: text_primary_default(),
                text_muted: text_muted_default(),
            },
            skins: HashMap::new(),
        }
    }

    pub fn skin(&self, name: &str) -> Option<&Skin> {
        self.skins.get(name)
    }
}

#[derive(Debug)]
pub enum ThemeError {
    Io(std::io::Error),
    Parse(serde_json::Error),
    AtlasLoad(String),
    NotFound(String),
}

impl std::fmt::Display for ThemeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "theme I/O error: {e}"),
            Self::Parse(e) => write!(f, "theme JSON parse error: {e}"),
            Self::AtlasLoad(m) => write!(f, "theme atlas load error: {m}"),
            Self::NotFound(name) => write!(f, "theme not found: {name}"),
        }
    }
}

impl std::error::Error for ThemeError {}

pub fn load_atlas_with_size(path: &Path) -> Result<(Vec<u8>, (u32, u32)), ThemeError> {
    let img = image::open(path).map_err(|e| ThemeError::AtlasLoad(e.to_string()))?;
    let rgba = img.to_rgba8();
    let dims = rgba.dimensions();
    Ok((rgba.into_raw(), dims))
}

pub fn load_theme_from_dir(dir: &Path) -> Result<Theme, ThemeError> {
    let json_path = dir.join("theme.json");
    let bytes = std::fs::read(&json_path).map_err(ThemeError::Io)?;
    serde_json::from_slice(&bytes).map_err(ThemeError::Parse)
}

#[derive(Debug, Clone)]
pub struct ThemeManager {
    current: Theme,
    theme_dir: Option<PathBuf>,
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeManager {
    pub fn new() -> Self {
        Self { current: Theme::default_dark(), theme_dir: None }
    }

    pub fn with_theme(theme: Theme, theme_dir: Option<PathBuf>) -> Self {
        Self { current: theme, theme_dir }
    }

    pub fn current(&self) -> &Theme { &self.current }
    pub fn current_mut(&mut self) -> &mut Theme { &mut self.current }
    pub fn theme_dir(&self) -> Option<&Path> { self.theme_dir.as_deref() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_slice_clamps_degenerate_corners() {
        let src = NineSliceSource { x: 0, y: 0, width: 10, height: 10, corner_size: 20 };
        let ns = NineSlice::from_source(&src, (10, 10));
        assert_eq!(ns.top_left.width(), 5.0);
        assert_eq!(ns.center.width(), 0.0);
    }

    #[test]
    fn default_dark_theme_has_valid_clear_color() {
        let theme = Theme::default_dark();
        let clear = theme.colors.clear_color_f64();
        assert!((clear[3] - 1.0).abs() < 1e-6);
    }
}
