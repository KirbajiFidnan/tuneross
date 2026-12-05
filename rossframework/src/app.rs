//! Desktop application shell: winit + wgpu + egui runner.

use std::sync::Arc;

use egui::{vec2, Rect};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::banners::{find_banner, load_banner_image, scan_banners};
use crate::icons::configure_fonts;
use crate::input_capture::{InputCapture, SurfaceId};
use crate::panel_dock::{AtlasCache, DockAction, DockManager, PanelChrome, PanelId};
use crate::panels::{
    banner_picker_panel_spec, style_panel_spec, BannerPickerEvent, BannerPickerHost, BannerThumbItem, StyleEvent, StyleHost,
    BANNER_PICKER_PANEL_ID, STYLE_PANEL_ID,
};
use crate::renderer::{configure_low_latency_surface, RendererState};
use crate::style::{user_style_path, UiStyle};
use crate::theme::{Theme, ThemeColors};
use crate::top_bar::{split_frame, TopBarEvent, TopBarHost};

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub app_id: String,
    pub window_title: String,
    pub initial_size: [f32; 2],
    pub min_size: [f32; 2],
    pub default_banner: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            app_id: "rossframework".to_owned(),
            window_title: "Rossframework Studio".to_owned(),
            initial_size: [1440.0, 900.0],
            min_size: [960.0, 600.0],
            default_banner: None,
        }
    }
}

pub struct RossContext<'a> {
    pub ctx: &'a egui::Context,
    pub dock: &'a mut DockManager,
    pub top_bar: &'a mut TopBarHost,
    pub style: &'a UiStyle,
    pub theme: &'a Theme,
    open_style_requested: &'a mut bool,
    open_banner_requested: &'a mut bool,
}

impl<'a> RossContext<'a> {
    pub fn open_style_panel(&mut self) { *self.open_style_requested = true; }
    pub fn open_banner_picker(&mut self) { *self.open_banner_requested = true; }
}

pub trait RossApp {
    fn setup(&mut self, ctx: &mut RossContext<'_>);
    fn update(&mut self, _ctx: &mut RossContext<'_>) {}
    fn top_bar_middle_left(&mut self, _ui: &mut egui::Ui, _chrome: &PanelChrome<'_>) {}
    fn central_viewport(&mut self, ui: &mut egui::Ui, rect: Rect, colors: &ThemeColors);
    fn on_top_bar_event(&mut self, _event: TopBarEvent, _ctx: &mut RossContext<'_>) {}
    fn on_dock_action(&mut self, _action: DockAction, _ctx: &mut RossContext<'_>) {}
}

struct ShellRunner<A: RossApp> {
    config: AppConfig,
    app: A,
    setup_done: bool,
    ctx: egui::Context,
    renderer: Option<RendererState>,
    egui_state: Option<egui_winit::State>,
    window: Option<Arc<Window>>,
    dock: DockManager,
    top_bar: TopBarHost,
    input_capture: InputCapture,
    atlas_cache: AtlasCache,
    theme: Theme,
    style: UiStyle,
    style_host: StyleHost,
    banner_picker_host: BannerPickerHost,
    banner_texture: Option<egui::TextureHandle>,
    banner_thumbs: Vec<egui::TextureHandle>,
    last_body_rect: Rect,
}

impl<A: RossApp> ShellRunner<A> {
    fn new(config: AppConfig, app: A) -> Self {
        let ctx = egui::Context::default();
        configure_fonts(&ctx);
        let mut style = UiStyle::load_user_or_default(&config.app_id);
        if style.banner.is_none() {
            style.banner = config.default_banner.clone();
        }
        let mut theme = Theme::default_dark();
        style.apply_to_theme_colors(&mut theme.colors);
        style.apply_to_egui(&ctx);
        let style_host = StyleHost::new(&config.app_id, style.clone());
        let banner_picker_host = BannerPickerHost::new();
        Self {
            config,
            app,
            setup_done: false,
            ctx,
            renderer: None,
            egui_state: None,
            window: None,
            dock: DockManager::new(),
            top_bar: TopBarHost::new(),
            input_capture: InputCapture::new(),
            atlas_cache: AtlasCache::new(),
            theme,
            style,
            style_host,
            banner_picker_host,
            banner_texture: None,
            banner_thumbs: Vec::new(),
            last_body_rect: Rect::from_min_size(egui::pos2(0.0, 102.9), vec2(1280.0, 620.0)),
        }
    }

    fn apply_style(&mut self, new_style: UiStyle, persist: bool) {
        let banner_changed = self.style.banner != new_style.banner;
        self.style = new_style;
        self.style.apply_to_theme_colors(&mut self.theme.colors);
        self.style.apply_to_egui(&self.ctx);
        self.style_host.set_style(self.style.clone());
        if banner_changed {
            self.reload_active_banner();
        }
        if persist {
            if let Some(path) = user_style_path(&self.config.app_id) {
                let _ = self.style.save_to_file(&path);
            }
        }
    }

    fn reload_active_banner(&mut self) {
        self.banner_texture = None;
        self.top_bar.set_banner(None);
        self.style_host.set_banner_preview(None);
        let Some(spec) = self.style.banner.clone() else { return; };
        let Some(entry) = find_banner(&self.config.app_id, &spec) else { return; };
        if let Ok((img, size)) = load_banner_image(&entry.path) {
            let handle = self.ctx.load_texture(
                format!("ross-banner-{}", entry.name),
                img,
                egui::TextureOptions::NEAREST,
            );
            let pair = (handle.id(), size);
            self.top_bar.set_banner(Some(pair));
            self.style_host.set_banner_preview(Some(pair));
            self.banner_texture = Some(handle);
        }
    }

    fn refresh_banner_picker_items(&mut self) {
        self.banner_thumbs.clear();
        let entries = scan_banners(&self.config.app_id);
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            if let Ok((img, size)) = load_banner_image(&entry.path) {
                let handle = self.ctx.load_texture(
                    format!("ross-banner-thumb-{}", entry.name),
                    img,
                    egui::TextureOptions::NEAREST,
                );
                items.push(BannerThumbItem { name: entry.name, texture: handle.id(), size });
                self.banner_thumbs.push(handle);
            }
        }
        self.banner_picker_host.set_items(items, self.style.banner.clone());
    }

    fn open_style_panel(&mut self) {
        let id = PanelId::new(STYLE_PANEL_ID);
        if self.dock.placement(id).is_some() {
            self.dock.raise_floating(id);
            return;
        }
        let rect = Rect::from_center_size(self.last_body_rect.center(), vec2(420.0, 420.0));
        let spec = style_panel_spec(&self.style_host, rect);
        let _ = self.dock.add_spec(spec);
    }

    fn open_banner_picker(&mut self) {
        self.refresh_banner_picker_items();
        let id = PanelId::new(BANNER_PICKER_PANEL_ID);
        if self.dock.placement(id).is_some() {
            self.dock.raise_floating(id);
            return;
        }
        let rect = Rect::from_center_size(self.last_body_rect.center(), vec2(400.0, 360.0));
        let spec = banner_picker_panel_spec(&self.banner_picker_host, rect);
        let _ = self.dock.add_spec(spec);
    }

    fn process_builtin_panel_events(&mut self) {
        for event in self.style_host.take_events() {
            match event {
                StyleEvent::SelectPreset(preset) => {
                    let mut next = preset.style();
                    next.banner = self.style.banner.clone();
                    self.apply_style(next, true);
                }
                StyleEvent::UpdateStyle(next) => self.apply_style(next, true),
                StyleEvent::OpenBannerPicker => self.open_banner_picker(),
                StyleEvent::SaveFile(path) => match self.style.save_to_file(&path) {
                    Ok(()) => self.style_host.set_status("Saved style file"),
                    Err(e) => self.style_host.set_status(e),
                },
                StyleEvent::LoadFile(path) => match UiStyle::load_from_file(&path) {
                    Ok(loaded) => {
                        self.apply_style(loaded, true);
                        self.style_host.set_status("Loaded style file");
                    }
                    Err(e) => self.style_host.set_status(e),
                },
                StyleEvent::OpenSaveDialog | StyleEvent::OpenLoadDialog => {
                    if let Some(path) = user_style_path(&self.config.app_id) {
                        let _ = self.style.save_to_file(&path);
                        self.style_host.set_status("Saved to default user style path");
                    }
                }
            }
        }
        for event in self.banner_picker_host.take_events() {
            match event {
                BannerPickerEvent::Selected(name) => {
                    let mut next = self.style.clone();
                    next.banner = name;
                    self.apply_style(next, true);
                    self.banner_picker_host.set_items(
                        self.banner_picker_host.items.borrow().clone(),
                        self.style.banner.clone(),
                    );
                }
                BannerPickerEvent::Refresh | BannerPickerEvent::ImportBanner => {
                    self.refresh_banner_picker_items();
                }
            }
        }
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.clone() else { return; };
        let Some(egui_state) = self.egui_state.as_mut() else { return; };

        let raw_input = egui_state.take_egui_input(&window);
        let mut open_style = false;
        let mut open_banner = false;

        let mut full_output = self.ctx.run_ui(raw_input, |ui| {
            let screen = ui.ctx().content_rect();
            let (top_rect, body_rect) = split_frame(screen);
            self.last_body_rect = body_rect;

            if !self.setup_done {
                self.setup_done = true;
                let mut rctx = RossContext {
                    ctx: ui.ctx(),
                    dock: &mut self.dock,
                    top_bar: &mut self.top_bar,
                    style: &self.style,
                    theme: &self.theme,
                    open_style_requested: &mut open_style,
                    open_banner_requested: &mut open_banner,
                };
                self.app.setup(&mut rctx);
            }

            {
                let mut rctx = RossContext {
                    ctx: ui.ctx(),
                    dock: &mut self.dock,
                    top_bar: &mut self.top_bar,
                    style: &self.style,
                    theme: &self.theme,
                    open_style_requested: &mut open_style,
                    open_banner_requested: &mut open_banner,
                };
                self.app.update(&mut rctx);
            }

            let pointer = ui.ctx().input(|i| i.pointer.hover_pos());
            let target = pointer.map(|p| self.dock.surface_at(p, body_rect).map(SurfaceId::Panel).unwrap_or(SurfaceId::Canvas));
            self.input_capture.set_target(target);

            let rounding = self.style.clamped_rounding();

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(self.theme.colors.clear_color32()))
                .show(ui, |ui| {
                    let canvas_rect = self.dock.central_rect(body_rect);
                    let mut canvas_ui = ui.new_child(egui::UiBuilder::new().max_rect(canvas_rect));
                    canvas_ui.set_clip_rect(canvas_rect);
                    self.app.central_viewport(&mut canvas_ui, canvas_rect, &self.theme.colors);

                    let chrome = PanelChrome {
                        colors: &self.theme.colors,
                        theme: &self.theme,
                        atlases: Some(&self.atlas_cache),
                        capture: &self.input_capture,
                        surface: SurfaceId::Canvas,
                        rounding,
                    };
                    let mut dock_ui = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
                    dock_ui.set_clip_rect(body_rect);
                    self.dock.show_inside(&mut dock_ui, &chrome);
                    self.top_bar.ui(ui, top_rect, &self.theme.colors, |left_ui| {
                        self.app.top_bar_middle_left(left_ui, &chrome);
                    });
                });
        });

        egui_state.handle_platform_output(&window, full_output.platform_output);
        self.process_builtin_panel_events();

        for event in self.top_bar.take_events() {
            if matches!(event, TopBarEvent::OpenBannerPicker) {
                open_banner = true;
            } else {
                let mut rctx = RossContext {
                    ctx: &self.ctx,
                    dock: &mut self.dock,
                    top_bar: &mut self.top_bar,
                    style: &self.style,
                    theme: &self.theme,
                    open_style_requested: &mut open_style,
                    open_banner_requested: &mut open_banner,
                };
                self.app.on_top_bar_event(event, &mut rctx);
            }
        }

        for action in self.dock.drain_actions() {
            match action {
                DockAction::ClosePanel(id)
                    if id.raw() == STYLE_PANEL_ID || id.raw() == BANNER_PICKER_PANEL_ID =>
                {
                    let _ = self.dock.remove_spec(id);
                }
                other => {
                    let mut rctx = RossContext {
                        ctx: &self.ctx,
                        dock: &mut self.dock,
                        top_bar: &mut self.top_bar,
                        style: &self.style,
                        theme: &self.theme,
                        open_style_requested: &mut open_style,
                        open_banner_requested: &mut open_banner,
                    };
                    self.app.on_dock_action(other, &mut rctx);
                }
            }
        }

        if open_style { self.open_style_panel(); }
        if open_banner { self.open_banner_picker(); }

        let paint_jobs = self.ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        if let Some(renderer) = self.renderer.as_mut() {
            let _ = renderer.render_frame(&window, &paint_jobs, &full_output.textures_delta, self.theme.colors.clear_color32());
        }
        full_output.textures_delta.clear();
    }
}

impl<A: RossApp> ApplicationHandler for ShellRunner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() { return; }
        let attrs = WindowAttributes::default()
            .with_title(self.config.window_title.clone())
            .with_inner_size(LogicalSize::new(self.config.initial_size[0] as f64, self.config.initial_size[1] as f64))
            .with_min_inner_size(LogicalSize::new(self.config.min_size[0] as f64, self.config.min_size[1] as f64));
        let window = Arc::new(event_loop.create_window(attrs).expect("Failed to create window"));
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(event_loop.owned_display_handle())));
        let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_window(&window).unwrap()) }.expect("Failed to create wgpu surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .or_else(|_| pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: true,
            ..Default::default()
        })))
        .expect("Failed to find GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rossframework-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            trace: wgpu::Trace::Off,
        })).expect("Failed to create wgpu device");
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("Surface config unavailable");
        configure_low_latency_surface(&mut config);
        surface.configure(&device, &config);
        let renderer = RendererState::new(device, queue, surface, config);
        let egui_state = egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &window, None, None, None);
        self.window = Some(window.clone());
        self.renderer = Some(renderer);
        self.egui_state = Some(egui_state);
        self.reload_active_banner();
        window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        if let (Some(window), Some(egui_state)) = (self.window.as_ref(), self.egui_state.as_mut()) {
            let response = egui_state.on_window_event(window, &event);
            if response.repaint { window.request_redraw(); }
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(renderer) = self.renderer.as_mut() { renderer.resize(new_size.width, new_size.height); }
                if let Some(window) = self.window.as_ref() { window.request_redraw(); }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
                if let Some(window) = self.window.as_ref() { window.request_redraw(); }
            }
            _ => {}
        }
    }
}

pub fn run<A: RossApp + 'static>(config: AppConfig, app: A) {
    let event_loop = EventLoop::new().expect("Failed to create event loop");
    let mut runner = ShellRunner::new(config, app);
    event_loop.run_app(&mut runner).expect("Event loop exited with error");
}

impl<A: RossApp> Drop for ShellRunner<A> {
    fn drop(&mut self) {
        self.renderer = None;
        self.egui_state = None;
        self.window = None;
    }
}
