//! Low-latency wgpu + egui_wgpu renderer backend.

pub struct RendererState {
    renderer: egui_wgpu::Renderer,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

fn egui_target_format(config: &wgpu::SurfaceConfiguration) -> wgpu::TextureFormat {
    config.format
}

pub fn configure_low_latency_surface(config: &mut wgpu::SurfaceConfiguration) {
    config.desired_maximum_frame_latency = 1;
}

impl RendererState {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    ) -> Self {
        let renderer = egui_wgpu::Renderer::new(
            &device,
            egui_target_format(&config),
            egui_wgpu::RendererOptions::default(),
        );
        Self { renderer, device, queue, surface, config }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 { return; }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn render_frame(
        &mut self,
        window: &winit::window::Window,
        paint_jobs: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        clear_color: egui::Color32,
    ) -> Result<(), ()> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 { return Ok(()); }

        let surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(st)
            | wgpu::CurrentSurfaceTexture::Suboptimal(st) => st,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.resize(size.width, size.height);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(st)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(st) => st,
                    _ => return Err(()),
                }
            }
            _ => return Err(()),
        };

        let texture_view = surface_texture.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rossframework-main"),
        });

        for (id, image_deltas) in &textures_delta.set {
            for image_delta in image_deltas {
                self.renderer.update_texture(&self.device, &self.queue, *id, image_delta);
            }
        }
        for id in &textures_delta.free {
            self.renderer.free_texture(id);
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [size.width, size.height],
            pixels_per_point: window.scale_factor() as f32,
        };

        self.renderer.update_buffers(&self.device, &self.queue, &mut encoder, paint_jobs, &screen_descriptor);

        let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rossframework-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(to_wgpu_color(clear_color)),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        let mut render_pass = render_pass.forget_lifetime();
        self.renderer.render(&mut render_pass, paint_jobs, &screen_descriptor);
        drop(render_pass);

        self.queue.submit(Some(encoder.finish()));
        window.pre_present_notify();
        self.queue.present(surface_texture);
        Ok(())
    }
}

fn to_wgpu_color(c: egui::Color32) -> wgpu::Color {
    let [r, g, b, a] = egui::Rgba::from(c).to_array();
    wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: a as f64 }
}
