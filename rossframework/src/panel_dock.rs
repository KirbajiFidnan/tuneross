//! Dockable and floatable panel engine.
//!
//! Supports docking panels to the left, right, or bottom edges, dragging them
//! out to float, dragging them back to dock, resizing splitters, and rendering
//! scrollable/zoomable nested surfaces (`nest`).

#[cfg(test)]
mod demo;
mod geometry;
pub mod nest;
pub mod preview;
pub mod skin;
mod state;
mod view;

pub use geometry::drag_outside_threshold;
pub use nest::{
    nest_is_usable, nest_viewport, Component, ComponentPlacement, NestContent, NestMode,
    NestReset, NestResetHandle, NestView,
};
pub use preview::{PreviewControls, PreviewFeed, PreviewImage};
pub use skin::{AtlasCache, ButtonStyle, PanelChrome, SkinAtlas};
pub use state::{
    DockAction, DockError, DockManager, DockSide, PanelContent, PanelHeaderAction, PanelId,
    PanelMetadata, PanelPlacement, PanelSpec,
};
pub use view::FLOATING_PANEL_CHROME_HEIGHT;
