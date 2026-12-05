# Rossframework

Reusable desktop creative-application UI shell built on **Rust + egui + wgpu + winit**.

Designed for DAWs, pixel/vector editors, node tools, and studio utilities that want a crisp, flat, low-glare dark workspace out of the box.

## What's Included

- **Dockable & Floatable Panel Engine (`panel_dock`):** Dock panels to Left, Right, or Bottom edges, drag them out to float, drag them back to dock, resize splitters, and host scrollable/zoomable nested surfaces (`nest`).
- **3-Slice Fixed Top Bar (`top_bar`):**
  1. Application-defined dropdown **Menu Bar**
  2. **Middle Bar** with a custom left-side tool/transport slot and a right-aligned nearest-neighbor **Banner**
  3. Multi-document **Project Tab Bar** with dirty markers and `+` button
- **Style & Theme System (`style`, `theme`, `panels`):**
  - 7 built-in low-contrast dark presets (`Ash`, `Amber`, `Emerald`, `Slate`, `Rose`, `Ash'n Blood`, `Terminal`)
  - Built-in floating **Style Editor** panel (presets, live color pickers, corner rounding, spacing, JSON save/load)
  - Built-in floating **Banner Picker** panel
  - Automatic per-app persistence under `<config>/<app_id>/style.json`
- **Embedded NerdFont Icons (`icons`) & Pro Widgets (`widgets`):** Bundled JetBrainsMono NerdFont glyphs and `pro_slider`.
- **Single-Call Shell Runner (`run`, `RossApp`, `AppConfig`):** Full `winit + wgpu + egui` event loop and low-latency renderer.

## Quick Start

Run the included studio demo:

```sh
cargo run --example studio_demo
```

Use in another Rust project (e.g. a DAW or art tool):

```toml
[dependencies]
rossframework = { path = "../Rossframework" }
```

Implement `rossframework::RossApp` and call `rossframework::run(AppConfig::default(), MyApp::new())`.
