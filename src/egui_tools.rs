use egui::Context;
use egui_wgpu::wgpu::{
    CommandBuffer, CommandEncoder, Device, Queue, StoreOp, TextureFormat, TextureView,
};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use egui_winit::State;
use winit::event::WindowEvent;
use winit::window::Window;

pub struct EguiRenderer {
    state: State,
    pub renderer: Renderer,
}

impl EguiRenderer {
    pub(crate) fn staged_uploads(&self) -> &crate::ui::staged_upload::StagedUploads {
        self.renderer
            .callback_resources
            .get()
            .expect("staging uploads")
    }
    pub fn context(&self) -> &Context {
        self.state.egui_ctx()
    }

    pub fn new(
        device: &Device,
        output_color_format: TextureFormat,
        output_depth_format: Option<TextureFormat>,
        msaa_samples: u32,
        window: &Window,
    ) -> EguiRenderer {
        let egui_context = Context::default();
        // App updates consume frame state and should run once per redraw.
        egui_context.options_mut(|options| options.max_passes = std::num::NonZeroUsize::MIN);

        let egui_state = State::new(
            egui_context,
            egui::viewport::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(2 * 1024), // default dimension is 2048
        );
        let mut egui_renderer = Renderer::new(
            device,
            output_color_format,
            RendererOptions {
                depth_stencil_format: output_depth_format,
                msaa_samples,
                ..Default::default()
            },
        );
        egui_renderer
            .callback_resources
            .insert(crate::ui::staged_upload::StagedUploads::new(device));

        EguiRenderer {
            state: egui_state,
            renderer: egui_renderer,
        }
    }

    pub fn handle_input(&mut self, window: &Window, event: &WindowEvent) {
        let _ = self.state.on_window_event(window, event);
    }

    pub fn ppp(&mut self, v: f32) {
        self.context().set_pixels_per_point(v);
    }

    pub fn run_frame(
        &mut self,
        window: &Window,
        build_ui: impl FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        profiling::scope!("egui.run_frame");
        let raw_input = self.state.take_egui_input(window);
        self.context().run_ui(raw_input, build_ui)
    }

    pub fn draw(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        window: &Window,
        window_surface_view: &TextureView,
        screen_descriptor: &ScreenDescriptor,
        full_output: egui::FullOutput,
    ) -> Vec<CommandBuffer> {
        {
            profiling::scope!("egui.platform_output");
            self.state
                .handle_platform_output(window, full_output.platform_output);
        }
        let tris = {
            profiling::scope!("egui.tessellate");
            self.state
                .egui_ctx()
                .tessellate(full_output.shapes, full_output.pixels_per_point)
        };
        {
            profiling::scope!("egui.texture_uploads");
            for (id, deltas) in &full_output.textures_delta.set {
                for delta in deltas {
                    self.renderer.update_texture(device, queue, *id, delta);
                }
            }
        }
        self.renderer
            .callback_resources
            .get::<crate::ui::staged_upload::StagedUploads>()
            .unwrap()
            .begin(device);
        let callback_commands = {
            profiling::scope!("egui.update_buffers_and_prepare_callbacks");
            self.renderer
                .update_buffers(device, queue, encoder, &tris, screen_descriptor)
        };
        profiling::scope!("egui.render_and_paint_callbacks");
        let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: window_surface_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            label: Some("egui main render pass"),
            occlusion_query_set: None,
            multiview_mask: None,
        });

        self.renderer
            .render(&mut rpass.forget_lifetime(), &tris, screen_descriptor);
        for x in &full_output.textures_delta.free {
            self.renderer.free_texture(x)
        }

        callback_commands
    }
}
