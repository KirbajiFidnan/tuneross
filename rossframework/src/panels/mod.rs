//! Built-in reusable floating panels (Style editor, Banner picker).

pub mod banner_picker;
pub mod style_panel;

pub use banner_picker::{
    banner_picker_panel_spec, BannerPickerEvent, BannerPickerHost, BannerThumbItem,
    BANNER_PICKER_PANEL_ID,
};
pub use style_panel::{style_panel_spec, StyleEvent, StyleHost, STYLE_PANEL_ID};
