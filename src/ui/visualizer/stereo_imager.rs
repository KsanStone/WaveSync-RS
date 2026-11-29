use crate::sound::peaking::{
    PeakComputer, PeakSettings, hold_smooth_falloff::HoldSmoothFalloffPeakComputer,
};
use crate::ui::aa_line::{AaLines, LineScratch, Target};
use crate::ui::gradient::Gradient;
use crate::ui::gradient_texture::{GRADIENT_RESOLUTION, GradientTexture};
use crate::{
    deref_arc, impl_settings,
    sound::{
        AudioChannel,
        audio_service::AudioService,
        scale_to_db,
        smoothing::{FloatArraySmoother, multiplicative_smoother::MultiplicativeSmoother},
    },
    ui::{
        VERTEX_2D_BUFFER_LAYOUT, create_pipeline,
        plot::{Axis, PlotData, PolarPlotData},
        uniform_bindings,
        visualizer::visualizer_widget::Visualizer,
    },
    wavesync::{WaveSyncAppData, WaveSyncVisuals},
};
use egui::{Color32, PaintCallback, PaintCallbackInfo, Rect};
use egui::{Pos2, Ui};
use egui_wgpu::{
    CallbackTrait,
    wgpu::{self, BufferAddress, util::DeviceExt},
};
use serde::{Deserialize, Serialize};
use std::{
    f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, SQRT_2},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64},
    },
    time::Instant,
};
use std::{ops::Add, sync::atomic::Ordering};

deref_arc!(StereoImagerVisualizer);

const DIRECTION_BINS: usize = 65;
const MAX_SAMPLES_TO_READ_PER_FRAME: usize = 8192;

pub struct Inner {
    audio_service: AudioService,
    settings_open: AtomicBool,
    #[allow(dead_code)]
    data: Arc<RwLock<WaveSyncAppData>>,
    bin_data: Mutex<[f32; DIRECTION_BINS]>,
    last_written: AtomicU64,
    last_draw: Mutex<Instant>,
    render_resources: Mutex<Option<RenderResources>>,
    scratch: Mutex<StereoScratch>,
    smoother: Mutex<Option<Box<dyn FloatArraySmoother>>>,
    lr_balance: Mutex<f32>,
}

#[derive(Default)]
struct StereoScratch {
    peak_uniform_uploads: crate::ui::uniform_upload::UniformUploads,
    uniform_uploads: crate::ui::uniform_upload::UniformUploads,
    left: Vec<f32>,
    right: Vec<f32>,
    vertices: Vec<[f32; 2]>,
    line: LineScratch,
    peak_computer: HoldSmoothFalloffPeakComputer,
    peak_values: Vec<f32>,
    peak_vertices: Vec<[f32; 2]>,
    peak_line: LineScratch,
    fill_vertices: Vec<[f32; 2]>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StereoImagerVisualizerSettings {
    #[serde(default)]
    pub peaks: PeakSettings,
    smoothing_factor: f32,
}

impl Default for StereoImagerVisualizerSettings {
    fn default() -> Self {
        Self {
            peaks: PeakSettings::default(),
            smoothing_factor: 0.8,
        }
    }
}

struct RenderResources {
    gradient: GradientTexture,
    line: AaLines,
    peak_line: AaLines,
    fill_vertex_buffer: wgpu::Buffer,
    fill_uniform_buffer: wgpu::Buffer,
    fill_bind_group: wgpu::BindGroup,
    fill_pipeline: wgpu::RenderPipeline,
}

impl StereoImagerVisualizer {
    pub fn new(audio_service: AudioService, data: Arc<RwLock<WaveSyncAppData>>) -> Self {
        let mut smoother = MultiplicativeSmoother::new();
        smoother.set_factor(0.95);
        Self(Arc::new(Inner {
            audio_service,
            settings_open: Default::default(),
            data,
            last_written: Default::default(),
            last_draw: Mutex::new(Instant::now()),
            smoother: Mutex::new(Some(Box::new(smoother))),
            render_resources: Default::default(),
            scratch: Default::default(),
            bin_data: Mutex::new([0.0; DIRECTION_BINS]),
            lr_balance: Mutex::new(0.0),
        }))
    }
}

impl Visualizer for StereoImagerVisualizer {
    fn min_canvas_size(&self) -> egui::Vec2 {
        egui::vec2(64.0, 32.0)
    }

    fn get_plot_data(&self) -> PlotData {
        let balance = self.0.lr_balance.lock().unwrap().clamp(-1.0, 1.0);
        PlotData::Polar(
            PolarPlotData::new()
                .with_radius(1.0)
                .with_radial_lines(
                    vec![0.0, FRAC_PI_2, FRAC_PI_4, FRAC_PI_2 + FRAC_PI_4, PI],
                    Some(
                        vec!["", "C", "R", "L", ""]
                            .into_iter()
                            .map(|s| s.to_string())
                            .collect(),
                    ),
                )
                .with_viewport(Rect::from_min_max(
                    Pos2::new(-1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                ))
                .with_bottom_axis(Axis::linear(-1.0, 1.0).highlight(vec![balance])),
        )
    }

    fn error_message(&self, canvas_size: egui::Vec2) -> Option<String> {
        if let Some(error) = self.size_error(canvas_size) {
            return Some(error);
        }
        if self.audio_service.get_active_audio_channels() < 2 {
            Some("StereoImager requires at least 2 channels".into())
        } else {
            None
        }
    }

    fn get_draw_callback(&self, rect: Rect, visuals: &WaveSyncVisuals) -> Option<PaintCallback> {
        Some(egui_wgpu::Callback::new_paint_callback(
            rect,
            StereoImagerVisualizerCallback {
                visualizer: self.clone(),
                gradient: visuals.stereo_gradient(),
                color_end: visuals.stereo_color(),
                highlight_color: visuals.stereo_color().lerp_to_gamma(Color32::WHITE, 0.10),
            },
        ))
    }

    impl_settings!("StereoImager Settings", ui, this, {
        let settings = &mut this.data.write().unwrap().stereo_imager_settings;
        settings.peaks.draw_ui(ui);
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Smoothing factor: ");
            ui.add(egui::Slider::new(&mut settings.smoothing_factor, 0.0..=1.0).text("Smoothing"));
        });
    });
}

struct StereoImagerVisualizerCallback {
    gradient: Gradient,
    visualizer: StereoImagerVisualizer,
    color_end: Color32,
    highlight_color: Color32,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FillUniforms {
    gradient_center: [f32; 2],
    gradient_radius: f32,
    _padding: f32, // Padding to make the struct size a multiple of 16 bytes
}

impl CallbackTrait for StereoImagerVisualizerCallback {
    fn prepare(
        &self,
        device: &egui_wgpu::wgpu::Device,
        queue: &egui_wgpu::wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut egui_wgpu::wgpu::CommandEncoder,
        _callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<egui_wgpu::wgpu::CommandBuffer> {
        profiling::scope!("stereo_imager.prepare");
        let mut resources = self.visualizer.render_resources.lock().unwrap();

        if resources.is_none() {
            let fill_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stereo_imager_fill_buffer"),
                size: ((DIRECTION_BINS * 3) * size_of::<f32>() * 2) as BufferAddress,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

            let grad_fill_shader = GradientTexture::shader(
                device,
                "radial fill",
                include_str!("../../../shader/radial_gradient_fill.wgsl"),
            );
            let fill_uniform_buffer =
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("waveform_uniform_buffer"),
                    contents: bytemuck::cast_slice(&[FillUniforms {
                        gradient_center: [0.5, 0.5],
                        gradient_radius: 0.5,
                        _padding: 0.0,
                    }]),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

            let (fill_bind_group_layout, fill_bind_group) =
                uniform_bindings(device, 0, &fill_uniform_buffer, "waveform");

            let gradient = GradientTexture::new(device, GRADIENT_RESOLUTION);
            let fill_pipeline_layout =
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("stereoimager fill layout"),
                    bind_group_layouts: &[Some(&fill_bind_group_layout), Some(&gradient.layout)],
                    immediate_size: 0,
                });

            self.visualizer.scratch.lock().unwrap().uniform_uploads = Default::default();
            self.visualizer.scratch.lock().unwrap().peak_uniform_uploads = Default::default();
            *resources = Some(RenderResources {
                line: AaLines::new(device, DIRECTION_BINS * 2, Target::Color),
                peak_line: AaLines::new(device, DIRECTION_BINS * 2, Target::Color),
                fill_vertex_buffer: fill_buffer,
                fill_uniform_buffer,
                fill_bind_group,
                gradient,
                fill_pipeline: create_pipeline(
                    device,
                    &grad_fill_shader,
                    &fill_pipeline_layout,
                    wgpu::PrimitiveTopology::TriangleList,
                    &[VERTEX_2D_BUFFER_LAYOUT],
                    "stereo_imager_fill_pipeline",
                ),
            });
        }

        if let Some(resources) = resources.as_ref() {
            resources.gradient.update(queue, &self.gradient);
        }
        vec![]
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        render_pass: &mut egui_wgpu::wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        profiling::scope!("stereo_imager.paint");
        let resources = self.visualizer.render_resources.lock().unwrap();
        let plot_data = self.visualizer.get_plot_data().expect_polar();
        if let Some(resources) = resources.as_ref() {
            let last_written = self.visualizer.last_written.load(Ordering::Relaxed);
            let written = self.visualizer.audio_service.get_samples_written();
            let to_read = written
                .saturating_sub(last_written)
                .min(MAX_SAMPLES_TO_READ_PER_FRAME as u64);
            self.visualizer
                .last_written
                .store(written, Ordering::Relaxed);

            if self.visualizer.audio_service.get_active_audio_channels() == 1 {
                return;
            }

            let mut scratch = self.visualizer.scratch.lock().unwrap();
            let StereoScratch {
                uniform_uploads,
                peak_uniform_uploads,
                left: l_samples,
                right: r_samples,
                vertices,
                line,
                peak_computer,
                peak_values,
                peak_vertices,
                peak_line,
                fill_vertices: tri_vertices,
            } = &mut *scratch;
            self.visualizer.audio_service.get_samples_aligned_into(
                AudioChannel::Left,
                to_read as usize,
                0,
                to_read as usize,
                l_samples,
            );
            self.visualizer.audio_service.get_samples_aligned_into(
                AudioChannel::Right,
                to_read as usize,
                0,
                to_read as usize,
                r_samples,
            );
            let actual_read = l_samples.len().min(r_samples.len());

            // Rotate the samples by 45deg
            for i in 0..actual_read {
                let l = l_samples[i];
                let r = r_samples[i];
                l_samples[i] = (l + r) / SQRT_2; // vertical
                r_samples[i] = (l - r) / SQRT_2; // horizontal
            }

            // Convert to polar coordinates
            let mut bin_data = self.visualizer.bin_data.lock().unwrap();
            if actual_read != 0 {
                bin_data.fill(0.0);
            }

            for i in 0..actual_read {
                let mut m = l_samples[i];
                let mut s = r_samples[i];

                if m < 0.0 {
                    // Flip the point back up, so that we achieve a semicircle instead of a full circle
                    m = -m;
                    s = -s;
                }

                let angle = s.atan2(m); // angle in radians
                let magnitude = (m * m + s * s).sqrt(); // magnitude

                // Compute bin index, -pi/2 <= angle <= pi/2, so we need to map it to 0..DIRECTION_BINS
                // and handle fp32 shenanigans by clamping the value to 0..DIRECTION_BINS-1
                // assuming 3 bins,
                // angle = -pi/2 -> bin_index = 0
                // boundry = -pi/6
                // angle = 0 -> bin_index = 1
                // boundry = pi/6
                // angle = pi/2 -> bin_index = 2

                let bin_index = ((angle + std::f32::consts::FRAC_PI_2) / std::f32::consts::PI
                    * DIRECTION_BINS as f32)
                    .floor() as usize;
                let bin_index = bin_index.min(DIRECTION_BINS - 1);

                bin_data[bin_index] += magnitude;
            }

            if actual_read != 0 {
                // Maximum value one bin can have if ALL the samples are in that bin
                // The value can technically be bigger, but we care more about the direction than the actual magnitude, so we scale it up a bit
                // to have the magnitude be weasier to read.
                let window_weight = actual_read as f32 * 0.3;
                let window_weight_inverse = 1.0 / window_weight;
                bin_data
                    .iter_mut()
                    .for_each(|x| *x = (*x * window_weight_inverse).clamp(0.0, 1.0));
            }

            let delta_t = self.visualizer.last_draw.lock().unwrap().elapsed();
            *self.visualizer.last_draw.lock().unwrap() = Instant::now();

            let mut smoother = self.visualizer.smoother.lock().unwrap();
            let smoother = smoother.as_mut().expect("Smoother should be initialized");
            smoother.set_factor(
                self.visualizer
                    .data
                    .read()
                    .unwrap()
                    .stereo_imager_settings
                    .smoothing_factor,
            );
            let smooth_data = smoother.smooth_data(delta_t.as_secs_f32(), &*bin_data);

            // compute the left-right balance as a weighted average of the bin data, where the left bins are negative and the right bins are positive
            // TODO proper calculation of the balance, this is just a rough estimate
            let mut balance = 0.0;
            for (i, bin_value) in smooth_data.iter().enumerate().take(DIRECTION_BINS) {
                let bin_position =
                    (i as f32 - DIRECTION_BINS as f32 / 2.0) / (DIRECTION_BINS as f32 / 2.0);
                balance += bin_value * bin_position;
            }

            let mut lr_balance = self.visualizer.lr_balance.lock().unwrap();
            *lr_balance = balance;

            let settings_guard = self.visualizer.data.read().unwrap();
            let peak_settings = &settings_guard.stereo_imager_settings.peaks;
            peak_vertices.clear();
            if peak_settings.enabled {
                peak_settings.configure(peak_computer);
                peak_values.clear();
                peak_values.extend(
                    smooth_data
                        .iter()
                        .map(|v| scale_to_db(*v).clamp(-70.0, 0.0)),
                );
                let peaks = peak_computer.compute_peaks(delta_t.as_secs_f32(), peak_values);
                for (i, value) in peaks.iter().enumerate() {
                    let magnitude = (*value + 70.0) / 70.0;
                    let start = plot_data.gl_pos(i as f32 / DIRECTION_BINS as f32 * PI, magnitude);
                    let end =
                        plot_data.gl_pos((i + 1) as f32 / DIRECTION_BINS as f32 * PI, magnitude);
                    peak_vertices.extend_from_slice(&[[start.x, start.y], [end.x, end.y]]);
                }
            } else {
                peak_computer.reset();
            }

            // Compute boundry verts
            // The point is to have a pair of verticies for each bin,
            // aligned exactly as described above in the binning process.
            let gl_center = plot_data.gl_center_pos();
            crate::resize_scratch!(*vertices, DIRECTION_BINS * 2, [0.0, 0.0]);

            for i in 0..DIRECTION_BINS {
                let angle_bin_start = (i as f32 / DIRECTION_BINS as f32) * PI;
                let angle_bin_end = ((i + 1) as f32 / DIRECTION_BINS as f32) * PI;

                const MIN_DB: f32 = 70.0;
                let magnitude =
                    scale_to_db(smooth_data[i]).clamp(-MIN_DB, 0.0).add(MIN_DB) / MIN_DB;

                let pos_start = plot_data.gl_pos(angle_bin_start, magnitude);
                let pos_end = plot_data.gl_pos(angle_bin_end, magnitude);

                vertices[i * 2] = [pos_start.x, pos_start.y];
                vertices[i * 2 + 1] = [pos_end.x, pos_end.y];
            }

            // Draw the fill as a triangle list.
            crate::resize_scratch!(*tri_vertices, DIRECTION_BINS * 3, [0.0, 0.0]);
            for i in 0..DIRECTION_BINS {
                tri_vertices[i * 3] = [gl_center.x, gl_center.y];
                tri_vertices[i * 3 + 1] = vertices[2 * i];
                tri_vertices[i * 3 + 2] = vertices[2 * i + 1];
            }

            crate::profile_upload!(
                "upload.geometry",
                "stereo_imager.fill_vertex_buffer",
                callback_resources
                    .get::<crate::ui::staged_upload::StagedUploads>()
                    .expect("staging uploads")
                    .write(
                        &resources.fill_vertex_buffer,
                        bytemuck::cast_slice(tri_vertices),
                    )
            );
            crate::upload_uniform_if_changed!(
                staged * uniform_uploads,
                "stereo_imager.fill_uniform_buffer",
                callback_resources
                    .get::<crate::ui::staged_upload::StagedUploads>()
                    .expect("staging uploads"),
                &resources.fill_uniform_buffer,
                bytemuck::bytes_of(&FillUniforms {
                    gradient_center: [gl_center.x, gl_center.y],
                    gradient_radius: plot_data.gl_radius(plot_data.radius),
                    _padding: 0.0,
                })
            );

            render_pass.set_bind_group(0, &resources.fill_bind_group, &[]);
            render_pass.set_bind_group(1, &resources.gradient.bind_group, &[]);
            render_pass.set_vertex_buffer(0, resources.fill_vertex_buffer.slice(..));
            render_pass.set_pipeline(&resources.fill_pipeline);
            render_pass.draw(0..tri_vertices.len() as u32, 0..1);

            let viewport = [
                info.viewport.width() * info.pixels_per_point,
                info.viewport.height() * info.pixels_per_point,
            ];
            line.polyline(vertices, viewport);
            resources.line.upload_staged(
                callback_resources.get().expect("staging uploads"),
                &line.segments,
            );
            resources.line.configure_staged(
                callback_resources.get().expect("staging uploads"),
                uniform_uploads,
                self.color_end.to_normalized_gamma_f32(),
                viewport,
            );
            resources.line.draw(render_pass, line.segments.len());
            if peak_settings.enabled {
                peak_line.polyline(peak_vertices, viewport);
                resources.peak_line.upload_staged(
                    callback_resources.get().expect("staging uploads"),
                    &peak_line.segments,
                );
                resources.peak_line.configure_staged(
                    callback_resources.get().expect("staging uploads"),
                    peak_uniform_uploads,
                    self.highlight_color.to_normalized_gamma_f32(),
                    viewport,
                );
                resources
                    .peak_line
                    .draw(render_pass, peak_line.segments.len());
            }
        }
    }
}
