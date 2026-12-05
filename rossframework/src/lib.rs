//! Rossframework — reusable desktop creative-app UI shell on egui + wgpu + winit.

pub use egui;

pub mod app;
pub mod banners;
pub mod icons;
pub mod input_capture;
pub mod panel_dock;
pub mod panels;
pub mod renderer;
pub mod style;
pub mod theme;
pub mod top_bar;
pub mod widgets;

pub use app::{run, AppConfig, RossApp, RossContext};
pub use panel_dock::{
    ButtonStyle, DockAction, DockManager, DockSide, PanelChrome, PanelContent, PanelId,
    PanelMetadata, PanelPlacement, PanelSpec,
};
pub use style::{StyleColors, StylePreset, UiStyle};
pub use theme::{Theme, ThemeColors};
pub use top_bar::{DocumentTab, MenuEntry, MenuSpec, TopBarEvent, TopBarHost, TOP_BAR_HEIGHT};
