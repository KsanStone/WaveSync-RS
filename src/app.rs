use crate::egui_tools::EguiRenderer;
use crate::persistance::{Persistence, WINDOW_KEY};
use crate::ui::visualizer::visualizer_widget::RenderArgs;
use egui::IconData;
use egui_wgpu::wgpu::CurrentSurfaceTexture;
use egui_wgpu::{ScreenDescriptor, wgpu};
use log::{debug, info};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::event_loop::ControlFlow;
use winit::event_loop::EventLoopProxy;
use winit::monitor::MonitorHandle;
#[cfg(target_os = "windows")]
use winit::platform::windows::WindowAttributesExtWindows;
#[cfg(target_os = "windows")]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Window, WindowId};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum WindowBackground {
    #[default]
    Solid,
    Mica,
    Acrylic,
}

impl WindowBackground {
    #[cfg(target_os = "windows")]
    fn apply(self, window: &Window) {
        self.extend_dwm_frame(window);

        let result = match self {
            Self::Solid => {
                let _ = window_vibrancy::clear_mica(window);
                let _ = window_vibrancy::clear_acrylic(window);
                let _ = apply_legacy_acrylic(window, None);
                window_vibrancy::clear_blur(window).map_err(|error| error.to_string())
            }
            Self::Mica => {
                let _ = window_vibrancy::clear_blur(window);
                let _ = apply_legacy_acrylic(window, None);
                window_vibrancy::apply_mica(window, Some(true)).map_err(|error| error.to_string())
            }
            Self::Acrylic => {
                let _ = window_vibrancy::clear_mica(window);
                let _ = window_vibrancy::clear_blur(window);
                apply_legacy_acrylic(window, Some((24, 25, 34, 110)))
            }
        };

        if let Err(error) = result {
            debug!("Could not apply {self:?} window background: {error}");
        }
    }

    #[cfg(target_os = "windows")]
    fn extend_dwm_frame(self, window: &Window) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
        use windows::Win32::UI::Controls::MARGINS;

        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };

        // A negative margin tells DWM to paint its backdrop through the whole client area,
        // not only the title bar.
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        if let Err(error) =
            unsafe { DwmExtendFrameIntoClientArea(HWND(handle.hwnd.get() as _), &margins) }
        {
            debug!("Could not extend DWM frame into client area: {error}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn apply(self, _: &Window) {}

    pub fn is_translucent(self) -> bool {
        !matches!(self, Self::Solid)
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WindowCompositionAttribData {
    attribute: u32,
    data: *mut std::ffi::c_void,
    data_size: usize,
}

/// Uses the legacy acrylic compositor directly. Unlike the Windows 11 system backdrop, this is
/// the path that can be re-applied after a window loses focus, matching Windows Terminal's
/// compatibility behavior. `SetWindowCompositionAttribute` is undocumented, so failures simply
/// leave the standard system backdrop in place.
#[cfg(target_os = "windows")]
fn apply_legacy_acrylic(window: &Window, color: Option<(u8, u8, u8, u8)>) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    use windows::core::PCSTR;

    type SetWindowCompositionAttribute =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

    let handle = window.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("Window is not a Win32 window".into());
    };
    let module = unsafe { LoadLibraryA(PCSTR(c"user32.dll".as_ptr().cast())) }
        .map_err(|error| error.to_string())?;
    let proc = unsafe {
        GetProcAddress(
            module,
            PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()),
        )
    }
    .ok_or("SetWindowCompositionAttribute is unavailable")?;
    let set_attribute: SetWindowCompositionAttribute = unsafe { std::mem::transmute(proc) };

    let (r, g, b, a) = color.unwrap_or((0, 0, 0, 0));
    let mut policy = AccentPolicy {
        state: if color.is_some() { 4 } else { 0 }, // ACCENT_ENABLE_ACRYLICBLURBEHIND
        flags: 0,
        gradient_color: u32::from(r)
            | (u32::from(g) << 8)
            | (u32::from(b) << 16)
            | (u32::from(a.max(1)) << 24),
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attribute: 0x13, // WCA_ACCENT_POLICY
        data: (&mut policy as *mut AccentPolicy).cast(),
        data_size: std::mem::size_of::<AccentPolicy>(),
    };
    let success = unsafe { set_attribute(HWND(handle.hwnd.get() as _), &mut data) };
    (success != 0)
        .then_some(())
        .ok_or("SetWindowCompositionAttribute failed".into())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct FrameSettings {
    pub vsync: bool,
    pub fps_target: u32,
    /// Missing in older settings, where a nonzero target enabled the cap.
    #[serde(default)]
    pub fps_limit_enabled: Option<bool>,
}
impl Default for FrameSettings {
    fn default() -> Self {
        Self {
            vsync: true,
            fps_target: 60,
            fps_limit_enabled: Some(false),
        }
    }
}
impl FrameSettings {
    fn interval(self, refresh_millihertz: Option<u32>) -> Option<Duration> {
        let manual = self
            .fps_limit_enabled
            .unwrap_or(self.fps_target > 0)
            .then(|| self.fps_target.clamp(10, 1000) as f64);
        let monitor = refresh_millihertz
            .filter(|&rate| self.vsync && rate > 0)
            .map(|rate| f64::from(rate) / 1000.0);
        match (manual, monitor) {
            (Some(manual), Some(monitor)) => Some(manual.min(monitor)),
            (manual, monitor) => manual.or(monitor),
        }
        .map(|fps| Duration::from_secs_f64(1.0 / fps))
    }
    fn present_mode(self) -> wgpu::PresentMode {
        if self.vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        }
    }
}

fn next_frame_deadline(deadline: Instant, started: Instant, interval: Duration) -> Instant {
    let lateness = started.saturating_duration_since(deadline);
    // Preserve the schedule's phase and skip any slots missed during a stall.
    let phase = lateness.as_nanos() % interval.as_nanos();
    started + interval - Duration::from_nanos(phase as u64)
}

pub struct AppState {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface_config: wgpu::SurfaceConfiguration,
    pub surface: wgpu::Surface<'static>,
    pub scale_factor: f32,
    pub egui_renderer: EguiRenderer,
    performance: crate::performance::Performance,
}

impl AppState {
    async fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        window: &Window,
        width: u32,
        height: u32,
        present_mode: wgpu::PresentMode,
    ) -> Self {
        let power_pref = wgpu::PowerPreference::None;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: power_pref,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .expect("Failed to find an appropriate adapter");

        let adapter_info = adapter.get_info();
        info!(
            "Graphics adapter: {} ({:?})",
            adapter_info.name, adapter_info.backend
        );

        let timing_features =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        let features = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            | (adapter.features() & timing_features);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: features,
                ..Default::default()
            })
            .await
            .expect("Failed to create device");

        let swapchain_capabilities = surface.get_capabilities(&adapter);
        let alpha_mode = swapchain_capabilities
            .alpha_modes
            .iter()
            .copied()
            .find(|mode| *mode == wgpu::CompositeAlphaMode::PreMultiplied)
            .or_else(|| {
                swapchain_capabilities
                    .alpha_modes
                    .iter()
                    .copied()
                    .find(|mode| *mode == wgpu::CompositeAlphaMode::PostMultiplied)
            });
        if alpha_mode.is_none() {
            log::warn!(
                "The active graphics backend does not support a transparent window surface; supported alpha modes: {:?}",
                swapchain_capabilities.alpha_modes
            );
        }
        let selected_format = wgpu::TextureFormat::Bgra8Unorm;
        let swapchain_format = swapchain_capabilities
            .formats
            .iter()
            .find(|d| **d == selected_format)
            .expect("failed to select proper surface texture format!");

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: *swapchain_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: alpha_mode.unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };

        surface.configure(&device, &surface_config);

        let egui_renderer = EguiRenderer::new(&device, surface_config.format, None, 1, window);
        let performance = crate::performance::Performance::new(&device, &queue);
        let scale_factor = 1.0;

        let mut fonts = egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
        egui_renderer.context().set_fonts(fonts);

        Self {
            device,
            queue,
            surface,
            surface_config,
            egui_renderer,
            performance,
            scale_factor,
        }
    }

    fn resize_surface(&mut self, width: u32, height: u32) {
        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface.configure(&self.device, &self.surface_config);
    }
}

#[derive(Clone, Deserialize, Serialize, Debug)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Deserialize, Serialize, Debug)]
pub struct WindowData {
    windows: HashMap<String, WindowRect>,
}

fn window_rect_is_tiny(window_rect: &WindowRect) -> bool {
    window_rect.width < 50 || window_rect.height < 50
}

fn window_rect_is_visible(
    window_rect: &WindowRect,
    monitors: impl IntoIterator<Item = WindowRect>,
) -> bool {
    let window_left = i64::from(window_rect.x);
    let window_top = i64::from(window_rect.y);
    let window_right = window_left + i64::from(window_rect.width);
    let window_bottom = window_top + i64::from(window_rect.height);

    monitors.into_iter().any(|monitor| {
        let monitor_left = i64::from(monitor.x);
        let monitor_top = i64::from(monitor.y);
        let monitor_right = monitor_left + i64::from(monitor.width);
        let monitor_bottom = monitor_top + i64::from(monitor.height);

        window_left < monitor_right
            && window_right > monitor_left
            && window_top < monitor_bottom
            && window_bottom > monitor_top
    })
}

fn contains_window_center(bounds: &WindowRect, window: &WindowRect) -> bool {
    // Double coordinates to preserve half-pixel centers and handle negative origins.
    let center_x = 2 * i64::from(window.x) + i64::from(window.width);
    let center_y = 2 * i64::from(window.y) + i64::from(window.height);
    let left = 2 * i64::from(bounds.x);
    let top = 2 * i64::from(bounds.y);
    (left..left + 2 * i64::from(bounds.width)).contains(&center_x)
        && (top..top + 2 * i64::from(bounds.height)).contains(&center_y)
}

fn centered_monitor(window: &Window) -> Option<MonitorHandle> {
    if let Ok(position) = window.outer_position() {
        let size = window.outer_size();
        let rect = WindowRect {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        };
        if let Some(monitor) = window.available_monitors().find(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            contains_window_center(
                &WindowRect {
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                },
                &rect,
            )
        }) {
            return Some(monitor);
        }
    }
    window.current_monitor()
}

#[derive(Default)]
struct FrameTrace {
    previous: Option<(Instant, [f64; 4])>,
    window_start: Option<Instant>,
    frames: u32,
    maxima: [f64; 5],
    slowest: [f64; 5],
}

impl FrameTrace {
    fn record(&mut self, start: Instant, stages: [f64; 4]) -> bool {
        let Some((previous, previous_stages)) = self.previous.replace((start, stages)) else {
            return false;
        };
        let interval = start.duration_since(previous).as_secs_f64() * 1000.0;
        let [acquire, prepare, submit, present] = previous_stages;
        let frame = [interval, acquire, prepare, submit, present];
        if interval > self.slowest[0] {
            self.slowest = frame;
        }
        for (max, value) in self.maxima.iter_mut().zip(frame) {
            *max = max.max(value);
        }
        self.frames += 1;
        start.duration_since(*self.window_start.get_or_insert(previous)) >= Duration::from_secs(1)
    }
}

pub struct FramePulse {
    #[cfg(target_os = "windows")]
    worker: Arc<vblank::Signal>,
    #[cfg(target_os = "windows")]
    tick: Instant,
}

#[cfg(target_os = "windows")]
#[path = "vblank.rs"]
mod vblank;

pub struct App {
    instance: wgpu::Instance,
    state: Option<AppState>,
    window: Option<Arc<Window>>,
    icon_data: IconData,
    persistence: Persistence,
    handler: Box<dyn AppHandler>,
    name: &'static str,
    last_save: Instant,
    frame_trace: FrameTrace,
    window_background: WindowBackground,
    next_frame: Instant,
    frame_interval: Option<Duration>,
    monitor: Option<MonitorHandle>,
    refresh_millihertz: Option<u32>,
    monitor_checked_at: Option<Instant>,
    #[cfg(target_os = "windows")]
    pulse_proxy: EventLoopProxy<FramePulse>,
    #[cfg(target_os = "windows")]
    vblank_worker: Option<vblank::Worker>,
}

pub trait AppHandler {
    fn update(&mut self, ui: &mut egui::Ui);

    fn save(&mut self, persistence: &mut Persistence);

    fn post_egui(&mut self, args: RenderArgs);

    fn window_background(&self) -> WindowBackground;

    fn frame_settings(&self) -> FrameSettings;
}

impl App {
    pub fn new<F>(
        name: &'static str,
        icon: IconData,
        _pulse_proxy: EventLoopProxy<FramePulse>,
        handler_creator: F,
    ) -> Self
    where
        F: FnOnce(&mut Persistence) -> Box<dyn AppHandler>,
    {
        #[cfg(target_os = "windows")]
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            // WGPU's usual DXGI HWND swapchain is opaque on many Windows drivers. The OpenGL
            // backend uses a composited surface that can preserve the alpha cleared by egui.
            backends: wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        #[cfg(not(target_os = "windows"))]
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut persistence = Persistence::new(name, "WaveSync");

        Self {
            handler: handler_creator(&mut persistence),
            name,
            instance,
            state: None,
            window: None,
            icon_data: icon,
            persistence,
            last_save: Instant::now(),
            frame_trace: FrameTrace::default(),
            window_background: WindowBackground::Solid,
            next_frame: Instant::now(),
            frame_interval: None,
            monitor: None,
            refresh_millihertz: None,
            monitor_checked_at: None,
            #[cfg(target_os = "windows")]
            pulse_proxy: _pulse_proxy,
            #[cfg(target_os = "windows")]
            vblank_worker: None,
        }
    }

    async fn set_window(&mut self, window: Window) {
        let window = Arc::new(window);

        #[cfg(target_os = "windows")]
        crate::window_frame::install(&window);
        let initial_width = window.inner_size().width;
        let initial_height = window.inner_size().height;

        let surface = self
            .instance
            .create_surface(window.clone())
            .expect("Failed to create surface!");

        let state = AppState::new(
            &self.instance,
            surface,
            &window,
            initial_width,
            initial_height,
            self.handler.frame_settings().present_mode(),
        )
        .await;

        #[cfg(target_os = "windows")]
        {
            let ctx = state.egui_renderer.context();
            let icon = ctx.load_texture(
                "window_caption_icon",
                egui::ColorImage::from_rgba_unmultiplied(
                    [
                        self.icon_data.width as usize,
                        self.icon_data.height as usize,
                    ],
                    &self.icon_data.rgba,
                ),
                egui::TextureOptions::LINEAR,
            );
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("window_caption_icon"), icon));
        }
        self.window.get_or_insert(window);
        self.state.get_or_insert(state);
        self.refresh_pacing_monitor();
    }

    fn refresh_pacing_monitor(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let now = Instant::now();
        self.monitor_checked_at = Some(now);
        let monitor = centered_monitor(window);
        let refresh = monitor
            .as_ref()
            .and_then(MonitorHandle::refresh_rate_millihertz);
        if self.monitor != monitor || self.refresh_millihertz != refresh {
            #[cfg(target_os = "windows")]
            {
                self.vblank_worker = None;
            }
            self.monitor = monitor;
            self.refresh_millihertz = refresh;
            self.next_frame = now;
            self.frame_interval = None;
            self.frame_trace = FrameTrace::default();
        }
    }

    #[cfg(target_os = "windows")]
    fn sync_vblank_worker(&mut self, minimized: bool) {
        let settings = self.handler.frame_settings();
        let Some(refresh) = self.refresh_millihertz.filter(|&rate| rate > 0) else {
            self.vblank_worker = None;
            return;
        };
        let period = Duration::from_secs_f64(1000.0 / f64::from(refresh));
        if minimized || !settings.vsync || settings.interval(None).is_some_and(|cap| cap > period) {
            if self.vblank_worker.take().is_some() {
                self.next_frame = Instant::now();
                self.frame_interval = None;
            }
            return;
        }
        if self.vblank_worker.is_none()
            && let Some(name) = self.monitor.as_ref().and_then(MonitorHandle::name)
        {
            self.vblank_worker = Some(vblank::Worker::start(
                name,
                period,
                self.pulse_proxy.clone(),
            ));
        }
    }

    fn schedule_next_frame(&mut self, frame_start: Instant, interval: Option<Duration>) {
        #[cfg(target_os = "windows")]
        if let Some(worker) = self.vblank_worker.as_ref()
            && worker.is_pacing()
        {
            // The next pulse normally replaces this deadline. Keep a timer fallback
            // for an output that stops providing pulses.
            self.next_frame = frame_start + worker.period * 4;
            self.frame_interval = interval;
            return;
        }
        self.next_frame = match interval {
            Some(period) if interval == self.frame_interval => {
                next_frame_deadline(self.next_frame, frame_start, period)
            }
            Some(period) => frame_start + period,
            None => frame_start,
        };
        self.frame_interval = interval;
    }

    fn handle_resized(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            let state = self.state.as_mut().unwrap();
            if state.surface_config.width != width || state.surface_config.height != height {
                state.resize_surface(width, height);
            }
        }
    }

    fn handle_redraw(&mut self) {
        #[cfg(feature = "cpu-profiling")]
        if profiling::puffin::are_scopes_on() {
            profiling::finish_frame!();
        }
        profiling::scope!("render.frame");
        // Attempt to handle minimizing window
        if let Some(window) = self.window.as_ref()
            && let Some(min) = window.is_minimized()
            && min
        {
            return;
        }

        let window = self.window.as_ref().unwrap();
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let state = self.state.as_mut().unwrap();
        if state.surface_config.width != size.width || state.surface_config.height != size.height {
            state.resize_surface(size.width, size.height);
        }
        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: [state.surface_config.width, state.surface_config.height],
            pixels_per_point: self.window.as_ref().unwrap().scale_factor() as f32
                * state.scale_factor,
        };

        let trace_start =
            log::log_enabled!(target: "frame_timing", log::Level::Debug).then(Instant::now);
        let surface_texture = {
            profiling::scope!("wait.acquire_surface");
            state.surface.get_current_texture()
        };

        let acquire_ms = trace_start.map(|start| start.elapsed().as_secs_f64() * 1000.0);

        let (surface_texture, suboptimal) = match surface_texture {
            CurrentSurfaceTexture::Success(texture) => (texture, false),
            CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            CurrentSurfaceTexture::Outdated => {
                profiling::scope!("wgpu.recover_surface");
                state
                    .surface
                    .configure(&state.device, &state.surface_config);
                return;
            }
            CurrentSurfaceTexture::Lost => {
                profiling::scope!("wgpu.recreate_surface");
                let window = self.window.as_ref().unwrap();
                state.surface = self
                    .instance
                    .create_surface(window.clone())
                    .expect("Failed to recreate surface");
                state
                    .surface
                    .configure(&state.device, &state.surface_config);
                return;
            }
            CurrentSurfaceTexture::Timeout => {
                debug!("Surface acquisition timed out");
                return;
            }
            CurrentSurfaceTexture::Occluded => return,
            CurrentSurfaceTexture::Validation => {
                panic!("Failed to acquire surface texture due to a validation error")
            }
        };

        let surface_view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let cpu_start = Instant::now();
        let mut encoder = state
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });

        let measured = state.performance.begin(&mut encoder);
        state.egui_renderer.context().data_mut(|data| {
            data.insert_temp(egui::Id::new("performance"), state.performance.snapshot())
        });

        let window = self.window.as_ref().unwrap();

        let callback_commands = {
            state.egui_renderer.ppp(screen_descriptor.pixels_per_point);
            let output = state.egui_renderer.run_frame(window, |ui| {
                #[cfg(target_os = "windows")]
                crate::window_frame::titlebar(ui, window);
                self.handler.update(ui);
            });

            let requested_background = self.handler.window_background();
            if requested_background != self.window_background {
                requested_background.apply(window);
                self.window_background = requested_background;
            }

            let mut callback_commands = state.egui_renderer.draw(
                &state.device,
                &state.queue,
                &mut encoder,
                window,
                &surface_view,
                &screen_descriptor,
                output,
            );

            self.handler.post_egui(RenderArgs {
                staged_uploads: state.egui_renderer.staged_uploads(),
                encoder: &mut encoder,
                window,
                queue: &state.queue,
                device: &state.device,
                window_surface_view: &surface_view,
                screen_descriptor: &screen_descriptor,
            });
            callback_commands.push(state.egui_renderer.staged_uploads().finish());
            callback_commands
        };

        state.performance.end_gpu(&mut encoder, measured);
        let command_buffer = {
            profiling::scope!("wgpu.finish_encoder");
            encoder.finish()
        };
        // Submission/presentation may block on driver pacing or vsync. Measure
        // frame preparation separately so those waits do not inflate CPU work.
        let cpu_ms = cpu_start.elapsed().as_secs_f64() * 1000.0;
        let submit_start = trace_start.map(|_| Instant::now());
        {
            profiling::scope!("wgpu.submit");
            state
                .queue
                .submit(callback_commands.into_iter().chain([command_buffer]));
        }
        let submit_ms = submit_start.map(|start| start.elapsed().as_secs_f64() * 1000.0);
        state.performance.submitted(measured, cpu_ms);
        let present_start = trace_start.map(|_| Instant::now());
        {
            profiling::scope!("wait.present");
            window.pre_present_notify();
            state.queue.present(surface_texture);
        }
        if suboptimal {
            profiling::scope!("wgpu.reconfigure_surface");
            state
                .surface
                .configure(&state.device, &state.surface_config);
        }

        if let (Some(start), Some(acquire), Some(submit), Some(present_start)) =
            (trace_start, acquire_ms, submit_ms, present_start)
        {
            let present = present_start.elapsed().as_secs_f64() * 1000.0;
            if self
                .frame_trace
                .record(start, [acquire, cpu_ms, submit, present])
            {
                let monitor = self.monitor.as_ref();
                let name = monitor.as_ref().and_then(|monitor| monitor.name());
                let position = monitor.as_ref().map(|monitor| monitor.position());
                let hz = monitor
                    .as_ref()
                    .and_then(|monitor| monitor.refresh_rate_millihertz())
                    .map(|millihertz| millihertz as f64 / 1000.0);
                log::debug!(target: "frame_timing",
                    "monitor={name:?} position={position:?} hz={hz:?} size={}x{} mode={:?} target_ms={:?} frames={} ms [interval, acquire, prepare, submit, present]: max={:.2?}, prior_frame_for_longest_interval={:.2?}",
                    size.width, size.height, state.surface_config.present_mode,
                    self.frame_interval.map(|period| period.as_secs_f64() * 1000.0), self.frame_trace.frames,
                    self.frame_trace.maxima, self.frame_trace.slowest);
                self.frame_trace = FrameTrace {
                    previous: self.frame_trace.previous,
                    window_start: Some(start),
                    ..FrameTrace::default()
                };
            }
        }

        // We could have a thread that saves every 30 seconds,
        // but why bother.
        if self.last_save.elapsed().as_secs() > 30 {
            profiling::scope!("settings.save");
            self.save();
            self.last_save = Instant::now();
        }
    }

    fn save(&mut self) {
        self.handler.save(&mut self.persistence);
        // fetch the window size, and position
        let window = self.window.as_ref().unwrap();
        let size = window.inner_size();
        let position = window.outer_position();

        if size.width == 0 || size.height == 0 {
            debug!(
                "Not saving window position because size is zero: {:?}",
                size
            );
            return;
        }

        if let Ok(position) = position {
            debug!("Saving window position: {:?} {:?}", position, size);
            let window_data = WindowData {
                windows: HashMap::from([(
                    "main".into(),
                    WindowRect {
                        x: position.x,
                        y: position.y,
                        width: size.width,
                        height: size.height,
                    },
                )]),
            };
            self.persistence.set(WINDOW_KEY, &window_data);
        }
        self.persistence.save();
    }
}

impl ApplicationHandler<FramePulse> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut window_attributes = Window::default_attributes()
            .with_title(self.name)
            .with_transparent(true);
        if let Some(window_data) = self.persistence.get::<WindowData>(WINDOW_KEY)
            && let Some(window_rect) = window_data.windows.get("main")
        {
            if !window_rect_is_tiny(window_rect) {
                window_attributes = window_attributes
                    .with_inner_size(PhysicalSize::new(window_rect.width, window_rect.height));
            } else {
                debug!(
                    "Saved window size is too small, using default size instead: {:?}",
                    window_rect
                );
            }

            let monitors = event_loop.available_monitors().map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                WindowRect {
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                }
            });

            if window_rect_is_visible(window_rect, monitors) {
                debug!("Restoring window position: {:?}", window_rect);
                window_attributes = window_attributes
                    .with_position(PhysicalPosition::new(window_rect.x, window_rect.y));
            } else {
                debug!(
                    "Saved window position is outside the current monitor layout or is too small: {:?}",
                    window_rect
                );
            }
        }
        let icon = Icon::from_rgba(
            self.icon_data.rgba.clone(),
            self.icon_data.width,
            self.icon_data.height,
        )
        .unwrap();
        window_attributes = window_attributes.with_window_icon(Some(icon.clone()));

        #[cfg(target_os = "windows")]
        {
            window_attributes = window_attributes.with_taskbar_icon(Some(icon));
        }

        let window = event_loop.create_window(window_attributes).unwrap();
        let requested_background = self.handler.window_background();
        requested_background.apply(&window);
        self.window_background = requested_background;
        pollster::block_on(self.set_window(window));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let minimized = self
            .window
            .as_ref()
            .and_then(|window| window.is_minimized())
            == Some(true);
        #[cfg(target_os = "windows")]
        self.sync_vblank_worker(minimized);
        if let Some(window) = &self.window {
            if minimized {
                event_loop.set_control_flow(ControlFlow::Wait);
            } else if Instant::now() >= self.next_frame {
                window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn user_event(&mut self, _: &ActiveEventLoop, pulse: FramePulse) {
        if let Some(worker) = self.vblank_worker.as_mut()
            && worker.accepts(&pulse)
        {
            let deadline = pulse.tick + worker.period / 2;
            if deadline + worker.period / 2 > Instant::now() {
                self.next_frame = deadline;
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // let egui render to process the event first
        self.state
            .as_mut()
            .unwrap()
            .egui_renderer
            .handle_input(self.window.as_ref().unwrap(), &event);

        match event {
            WindowEvent::CloseRequested => {
                info!("The close button was pressed; stopping");
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => {
                if self
                    .monitor_checked_at
                    .is_none_or(|checked| checked.elapsed() >= Duration::from_secs(1))
                {
                    self.refresh_pacing_monitor();
                }
                let frame_start = Instant::now();
                if frame_start < self.next_frame {
                    return;
                }
                let settings = self.handler.frame_settings();
                if let Some(state) = self.state.as_mut() {
                    let mode = settings.present_mode();
                    if state.surface_config.present_mode != mode {
                        self.frame_trace = FrameTrace::default();
                        state.surface_config.present_mode = mode;
                        state
                            .surface
                            .configure(&state.device, &state.surface_config);
                    }
                }
                self.handle_redraw();
                let settings = self.handler.frame_settings();
                let interval = settings.interval(self.refresh_millihertz);
                self.schedule_next_frame(frame_start, interval);
            }
            WindowEvent::Moved(_) => self.refresh_pacing_monitor(),
            WindowEvent::ScaleFactorChanged { .. } => {
                self.refresh_pacing_monitor();
                self.next_frame = Instant::now();
                self.window.as_ref().unwrap().request_redraw();
            }
            WindowEvent::Resized(new_size) => {
                self.next_frame = Instant::now();
                self.handle_resized(new_size.width, new_size.height);
                self.refresh_pacing_monitor();
            }
            WindowEvent::Focused(_) if self.window_background == WindowBackground::Acrylic => {
                // Windows can drop legacy acrylic when activation changes; request it again,
                // as Windows Terminal does for its unfocused-acrylic compatibility mode.
                self.window_background.apply(self.window.as_ref().unwrap());
            }
            _ => (),
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowRect, window_rect_is_visible};

    #[test]
    fn frame_settings_default_to_vsync_without_a_manual_cap() {
        let settings = super::FrameSettings::default();
        assert!(settings.interval(None).is_none());
        assert_eq!(
            settings.present_mode(),
            egui_wgpu::wgpu::PresentMode::AutoVsync
        );
        let restored: super::FrameSettings = ron::from_str("(fps_target:0)").unwrap();
        assert!(restored.vsync);
        assert_eq!(restored.fps_target, 0);
        assert!(restored.interval(None).is_none());
    }

    #[test]
    fn fps_cap_has_a_lower_bound_and_preserves_legacy_settings() {
        let mut settings = super::FrameSettings {
            vsync: false,
            fps_target: 1,
            fps_limit_enabled: Some(true),
        };
        assert_eq!(
            settings.interval(None),
            Some(std::time::Duration::from_millis(100))
        );
        settings.fps_limit_enabled = Some(false);
        assert!(settings.interval(None).is_none());
        let restored: super::FrameSettings = ron::from_str("(fps_target:100)").unwrap();
        assert_eq!(
            restored.interval(None),
            Some(std::time::Duration::from_millis(10))
        );
    }

    #[test]
    fn frame_target_and_vsync_are_independent() {
        let settings = super::FrameSettings {
            vsync: false,
            fps_target: 100,
            fps_limit_enabled: Some(true),
        };
        assert_eq!(
            settings.interval(None),
            Some(std::time::Duration::from_millis(10))
        );
        assert_eq!(
            settings.present_mode(),
            egui_wgpu::wgpu::PresentMode::AutoNoVsync
        );
    }

    #[test]
    fn vsync_cap_follows_current_monitor_and_respects_lower_manual_cap() {
        let mut settings = super::FrameSettings::default();
        for hz in [120, 144, 165] {
            assert_eq!(
                settings.interval(Some(hz * 1000)),
                Some(super::Duration::from_secs_f64(1.0 / f64::from(hz)))
            );
        }
        settings.fps_limit_enabled = Some(true);
        assert_eq!(settings.interval(Some(120_000)), settings.interval(None));
        settings.vsync = false;
        settings.fps_limit_enabled = Some(false);
        assert_eq!(settings.interval(Some(120_000)), None);
    }

    #[test]
    fn late_frames_keep_the_deadline_phase_and_skip_missed_slots() {
        let deadline = super::Instant::now();
        let ms = super::Duration::from_millis;
        assert_eq!(
            super::next_frame_deadline(deadline, deadline + ms(2), ms(6)),
            deadline + ms(6)
        );
        assert_eq!(
            super::next_frame_deadline(deadline, deadline + ms(20), ms(6)),
            deadline + ms(24)
        );
    }

    #[test]
    fn monitor_ownership_follows_the_outer_window_center() {
        let left = monitor(-1920, 357, 1920, 1080);
        let main = monitor(0, 0, 2560, 1440);
        let over_left = monitor(-501, 400, 1000, 600);
        let exactly_on_seam = monitor(-500, 400, 1000, 600);
        assert!(super::contains_window_center(&left, &over_left));
        assert!(!super::contains_window_center(&main, &over_left));
        assert!(!super::contains_window_center(&left, &exactly_on_seam));
        assert!(super::contains_window_center(&main, &exactly_on_seam));
    }

    #[test]
    fn frame_trace_attributes_a_gap_to_the_work_before_it() {
        let mut trace = super::FrameTrace::default();
        let first = super::Instant::now();
        trace.record(first, [0.0, 9.0, 1.0, 0.0]);
        trace.record(
            first + super::Duration::from_millis(12),
            [0.0, 2.0, 1.0, 0.0],
        );
        assert_eq!(trace.slowest, [12.0, 0.0, 9.0, 1.0, 0.0]);
    }

    fn monitor(x: i32, y: i32, width: u32, height: u32) -> WindowRect {
        WindowRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn accepts_window_inside_monitor() {
        let window = monitor(100, 100, 800, 600);

        assert!(window_rect_is_visible(&window, [monitor(0, 0, 1920, 1080)]));
    }

    #[test]
    fn accepts_window_on_monitor_with_negative_coordinates() {
        let window = monitor(-1800, 100, 800, 600);

        assert!(window_rect_is_visible(
            &window,
            [monitor(-1920, 0, 1920, 1080), monitor(0, 0, 1920, 1080),]
        ));
    }

    #[test]
    fn accepts_partially_visible_window() {
        let window = monitor(1800, 900, 800, 600);

        assert!(window_rect_is_visible(&window, [monitor(0, 0, 1920, 1080)]));
    }

    #[test]
    fn rejects_window_outside_current_monitor_layout() {
        let window = monitor(-1800, 100, 800, 600);

        assert!(!window_rect_is_visible(
            &window,
            [monitor(0, 0, 1920, 1080)]
        ));
    }

    #[test]
    fn touching_monitor_edge_is_not_visible() {
        let window = monitor(1920, 100, 800, 600);

        assert!(!window_rect_is_visible(
            &window,
            [monitor(0, 0, 1920, 1080)]
        ));
    }
}
