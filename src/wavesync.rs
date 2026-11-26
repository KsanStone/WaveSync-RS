use crate::app::{AppHandler, FrameSettings, WindowBackground};
use crate::media::{MediaInfo, MediaProvider, platform_media_provider};
use crate::persistance::{APP_KEY, Persistence};
use crate::sound;
use crate::sound::AudioChannel;
use crate::sound::audio_service::CHANNELS;
use crate::themes::{THEMES, theme_from_name, theme_name};
use crate::ui::gradient::{Gradient, Stop};
use crate::ui::loudness_indicator::{LOUDNESS_FONT_SIZE, LoudnessIndicator};
use crate::ui::visualizer::VisualizerType;
use crate::ui::visualizer::extended_waveform::{
    ExtendedWaveformVisualizer, ExtendedWaveformVisualizerSettings,
};
use crate::ui::visualizer::spectrogram::{SpectrogramSettings, SpectrogramVisualizer};
use crate::ui::visualizer::spectrum::{SpectrumVisualizer, SpectrumVisualizerSettings};
use crate::ui::visualizer::stereo_imager::{
    StereoImagerVisualizer, StereoImagerVisualizerSettings,
};
use crate::ui::visualizer::vectorscope::{VectorscopeSettings, VectorscopeVisualizer};
use crate::ui::visualizer::visualizer_widget::{RenderArgs, Visualizer, VisualizerWidget};
use crate::ui::visualizer::waveform::{WaveformSettings, WaveformVisualizer};
use egui;
use egui::{Button, Color32, FontId, Sense, Vec2};
use egui::{Grid, Rect, RichText};
use egui_extras::{Size, StripBuilder};
use serde::{Deserialize, Serialize};
use std::default::Default;
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

pub type VisualizerBoundCache = std::collections::HashMap<(VisualizerType, AudioChannel), Rect>;
pub const FREQ_LABEL_FONT_SIZE: f32 = 8.0;
pub const FREQ_LABEL_ROW_COUNT: usize = 3;

pub struct WaveSync {
    audio_service: sound::audio_service::AudioService,
    waveform_visualizers: Vec<WaveformVisualizer>,
    spectrum_visualizers: Vec<SpectrumVisualizer>,
    extended_waveform_visualizers: Vec<ExtendedWaveformVisualizer>,
    spectrogram_visualizer: SpectrogramVisualizer,
    vectorscope_visualizer: VectorscopeVisualizer,
    stereo_imager_visualizer: StereoImagerVisualizer,
    settings_shown: bool,
    last_update: Instant,
    visuals: WaveSyncVisuals,
    data: Arc<RwLock<WaveSyncAppData>>,
    visualizer_bounds: VisualizerBoundCache,
    loudness_indicator: LoudnessIndicator,
    media_provider: Box<dyn MediaProvider>,
    media_texture: Option<(u64, egui::TextureHandle)>,
    dynamic_colors: crate::ui::dynamic_accent::DynamicAccent,
}

/// Keep each translucent material's opacity when switching background modes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundOpacity {
    acrylic: f32,
    mica: f32,
}

impl Default for BackgroundOpacity {
    fn default() -> Self {
        Self {
            acrylic: 175.0 / 255.0,
            mica: 96.0 / 255.0,
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct WaveSyncAppData {
    pub waveform_settings: WaveformSettings,
    pub spectrum_settings: SpectrumVisualizerSettings,
    pub extended_waveform_settings: ExtendedWaveformVisualizerSettings,
    pub spectrogram_settings: SpectrogramSettings,
    pub vectorscope_settings: VectorscopeSettings,
    pub stereo_imager_settings: StereoImagerVisualizerSettings,
    pub fft_rate: u32,
    pub fft_size: usize,
    pub theme_name: String,
    #[serde(default)]
    pub color_mode: ColorMode,
    pub audio_device_name: Option<String>,
    pub window_background: WindowBackground,
    #[serde(default)]
    pub background_opacity: BackgroundOpacity,
    #[serde(default)]
    pub frame_settings: FrameSettings,
}

impl Default for WaveSyncAppData {
    fn default() -> Self {
        Self {
            waveform_settings: WaveformSettings::default(),
            spectrum_settings: SpectrumVisualizerSettings::default(),
            extended_waveform_settings: ExtendedWaveformVisualizerSettings::default(),
            spectrogram_settings: SpectrogramSettings::default(),
            vectorscope_settings: VectorscopeSettings::default(),
            stereo_imager_settings: StereoImagerVisualizerSettings::default(),
            fft_rate: 60,
            fft_size: 32768,
            theme_name: "Frappe".into(),
            color_mode: ColorMode::default(),
            audio_device_name: None,
            window_background: WindowBackground::Acrylic,
            background_opacity: BackgroundOpacity::default(),
            frame_settings: FrameSettings::default(),
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorMode {
    #[default]
    Monochrome,
    Multicolor,
    Dynamic,
    DynamicDual,
}

#[cfg(test)]
mod color_tests {
    use super::*;

    #[test]
    fn old_settings_default_to_monochrome_and_modes_round_trip() {
        let old = ron::to_string(&WaveSyncAppData::default())
            .unwrap()
            .replace("color_mode:Monochrome,", "");
        assert!(!old.contains("color_mode"));
        assert_eq!(
            ron::from_str::<WaveSyncAppData>(&old).unwrap().color_mode,
            ColorMode::Monochrome
        );
        let mut data = WaveSyncAppData::default();
        for mode in [
            ColorMode::Monochrome,
            ColorMode::Multicolor,
            ColorMode::Dynamic,
            ColorMode::DynamicDual,
        ] {
            data.color_mode = mode;
            assert_eq!(
                ron::from_str::<WaveSyncAppData>(&ron::to_string(&data).unwrap())
                    .unwrap()
                    .color_mode,
                mode
            );
        }
    }

    #[test]
    fn dynamic_uses_one_artwork_accent_for_all_monochrome_graph_paths() {
        let accent = Color32::from_rgb(210, 130, 80);
        let visuals = WaveSyncVisuals {
            theme: crate::themes::FRAPPE,
            color_mode: ColorMode::Dynamic,
            dynamic_accent: accent,
            dynamic_secondary: accent,
            dual_ramp_cache: Default::default(),
            window_background: WindowBackground::Solid,
            background_opacity: BackgroundOpacity::default(),
        };
        for color in [
            visuals.wave_color(),
            visuals.rms_color(),
            visuals.vectorscope_color(),
            visuals.stereo_color(),
            visuals.color_end(),
        ] {
            assert_eq!(color, accent);
        }
        for gradient in [
            visuals.spectrum_gradient(),
            visuals.stereo_gradient(),
            visuals.spectrogram_gradient(),
        ] {
            let end = gradient.get(1.0);
            for (actual, expected) in end[..3].iter().zip(accent.to_normalized_gamma_f32()) {
                assert!((*actual / end[3] - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn dynamic_dual_uses_both_cover_colors_and_keeps_the_whole_ramp_legible() {
        for (_, theme) in THEMES {
            let first = crate::ui::dynamic_accent::contrast_safe(
                Color32::from_rgb(220, 30, 50),
                theme.base,
            );
            let second = crate::ui::dynamic_accent::contrast_safe(
                Color32::from_rgb(30, 50, 220),
                theme.base,
            );
            let visuals = WaveSyncVisuals {
                theme,
                color_mode: ColorMode::DynamicDual,
                dynamic_accent: first,
                dynamic_secondary: second,
                dual_ramp_cache: Default::default(),
                window_background: WindowBackground::Solid,
                background_opacity: BackgroundOpacity::default(),
            };
            let core = visuals.dual_gradient();
            assert_eq!(core.get(0.0), first.to_normalized_gamma_f32());
            assert_eq!(core.get(1.0), second.to_normalized_gamma_f32());
            for color in core.pre_compute_lookup(256) {
                let [r, g, b, _] = color.map(|v| (v * 255.0).round() as u8);
                assert!(
                    crate::ui::dynamic_accent::contrast_ratio(
                        Color32::from_rgb(r, g, b),
                        theme.base
                    ) >= 3.0
                );
            }
            let fill = visuals.spectrum_gradient();
            assert!((fill.get(0.0)[3] - 0.10).abs() < 1e-5);
            assert!((fill.get(1.0)[3] - 0.65).abs() < 1e-5);
            assert_eq!(fill, visuals.stereo_gradient());
            let waterfall = visuals.spectrogram_gradient();
            assert_eq!(waterfall.get(0.0), [0.0; 4]);
            assert_eq!(waterfall.get(0.18), [0.0; 4]);
            assert_eq!(waterfall.get(1.0), second.to_normalized_gamma_f32());
            let lookup = waterfall.pre_compute_lookup(256);
            assert!(lookup.windows(2).all(|w| w[0][3] <= w[1][3]));
        }
    }

    #[test]
    fn both_color_modes_use_the_selected_theme() {
        for (_, theme) in THEMES {
            let mut visuals = WaveSyncVisuals {
                theme,
                color_mode: ColorMode::Monochrome,
                dynamic_accent: theme.blue,
                dynamic_secondary: theme.blue,
                dual_ramp_cache: Default::default(),
                window_background: WindowBackground::Solid,
                background_opacity: BackgroundOpacity::default(),
            };
            assert_eq!(visuals.wave_color(), theme.blue);
            assert_eq!(visuals.rms_color(), theme.blue);
            assert_eq!(visuals.vectorscope_color(), theme.blue);
            assert_eq!(
                visuals.spectrum_gradient().get(1.0),
                theme.blue.to_normalized_gamma_f32()
            );
            visuals.color_mode = ColorMode::Multicolor;
            // Some themes deliberately reuse hues. Honor those palettes instead
            // of introducing colors from a different theme to force uniqueness.
            assert_eq!(visuals.wave_color(), theme.teal);
            assert_eq!(visuals.rms_color(), theme.mauve);
            assert_eq!(visuals.vectorscope_color(), theme.green);
            assert_eq!(visuals.color_end(), theme.sapphire);
            assert_eq!(visuals.stereo_color(), theme.pink);
            assert_eq!(
                visuals.spectrum_gradient().get(1.0),
                theme.yellow.to_normalized_gamma_f32()
            );
            assert_eq!(
                visuals.stereo_gradient().get(1.0),
                theme.yellow.to_normalized_gamma_f32()
            );
            assert_eq!(
                visuals.spectrogram_gradient().get(1.0),
                theme.yellow.to_normalized_gamma_f32()
            );
            let spectrum = visuals.spectrum_gradient();
            let waterfall = visuals.spectrogram_gradient();
            assert_eq!(spectrum, waterfall); // Same normalized intensity scale in Solid mode.
            for (level, color) in [
                (0.5, theme.blue),
                (0.68, theme.mauve),
                (0.85, theme.peach),
                (1.0, theme.yellow),
            ] {
                for (actual, expected) in spectrum
                    .get(level)
                    .into_iter()
                    .zip(color.to_normalized_gamma_f32())
                {
                    assert!((actual - expected).abs() < 1e-6);
                }
            }
            assert!(visuals.spectrogram_gradient().stops.len() > 2);
            assert!(visuals.spectrum_gradient().stops.len() > 2);
            assert!(visuals.stereo_gradient().stops.len() > 2);
        }
    }
}

impl ColorMode {
    fn label(self) -> &'static str {
        match self {
            Self::Monochrome => "Monochrome",
            Self::Multicolor => "Multicolor",
            Self::Dynamic => "Dynamic",
            Self::DynamicDual => "Dynamic Dual",
        }
    }
}

pub struct WaveSyncVisuals {
    theme: crate::themes::Theme,
    color_mode: ColorMode,
    dynamic_accent: Color32,
    dynamic_secondary: Color32,
    dual_ramp_cache: std::cell::RefCell<Option<([Color32; 3], Gradient)>>,
    window_background: WindowBackground,
    background_opacity: BackgroundOpacity,
}

impl WaveSyncVisuals {
    fn monochrome_accent(&self) -> Color32 {
        if matches!(self.color_mode, ColorMode::Dynamic | ColorMode::DynamicDual) {
            self.dynamic_accent
        } else {
            self.theme.blue
        }
    }

    fn translucent_background(&self) -> bool {
        self.window_background.is_translucent()
    }

    fn background_overlay(&self) -> Color32 {
        let opacity = match self.window_background {
            WindowBackground::Acrylic => self.background_opacity.acrylic,
            WindowBackground::Mica => self.background_opacity.mica,
            WindowBackground::Solid => return Color32::TRANSPARENT,
        };
        let background = self.theme.base;
        Color32::from_rgba_unmultiplied(
            background.r(),
            background.g(),
            background.b(),
            (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    fn background_color(&self, color: Color32, alpha: u8) -> Color32 {
        if self.translucent_background() {
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
        } else {
            color
        }
    }

    pub fn wave_color(&self) -> Color32 {
        if self.color_mode == ColorMode::Multicolor {
            self.theme.teal
        } else {
            self.monochrome_accent()
        }
    }

    pub fn vectorscope_color(&self) -> Color32 {
        if self.color_mode == ColorMode::Multicolor {
            self.theme.green
        } else {
            self.monochrome_accent()
        }
    }

    pub fn stereo_color(&self) -> Color32 {
        if self.color_mode == ColorMode::Multicolor {
            self.theme.pink
        } else if self.color_mode == ColorMode::DynamicDual {
            self.dynamic_secondary
        } else {
            self.monochrome_accent()
        }
    }

    pub fn spectrum_gradient(&self) -> Gradient {
        if matches!(self.color_mode, ColorMode::Dynamic | ColorMode::DynamicDual) {
            let mut gradient = self.artwork_ramp();
            for stop in &mut gradient.stops {
                let opacity = 0.10 + 0.55 * stop.offset;
                for channel in &mut stop.color {
                    *channel *= opacity;
                }
            }
            return gradient;
        }
        if self.color_mode != ColorMode::Multicolor {
            return Gradient::new(vec![
                Stop::new(0.0, self.color_start()),
                Stop::new(1.0, self.color_end()),
            ])
            .unwrap();
        }
        self.level_gradient(self.theme.base)
    }

    fn artwork_ramp(&self) -> Gradient {
        if self.color_mode == ColorMode::DynamicDual {
            self.dual_gradient()
        } else {
            Gradient::new(vec![
                Stop::new(0.0, self.dynamic_accent),
                Stop::new(1.0, self.dynamic_accent),
            ])
            .unwrap()
        }
    }

    fn dual_gradient(&self) -> Gradient {
        // Contrast-correct the ramp as well as its endpoints. Opposite hues can
        // otherwise blend into a muddy midpoint against the graph background.
        let key = [self.dynamic_accent, self.dynamic_secondary, self.theme.base];
        let mut cache = self.dual_ramp_cache.borrow_mut();
        if let Some((previous, gradient)) = cache.as_ref()
            && *previous == key
        {
            return gradient.clone();
        }
        let gradient = Gradient::new(
            (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let color = self.dynamic_accent.lerp_to_gamma(self.dynamic_secondary, t);
                    Stop::new(
                        t,
                        crate::ui::dynamic_accent::contrast_safe(color, self.theme.base),
                    )
                })
                .collect(),
        )
        .unwrap();
        *cache = Some((key, gradient.clone()));
        gradient
    }

    /// One intensity scale for spectrum sections and waterfall pixels. The
    /// theme supplies the hues; the stop positions encode their level ranges.
    fn level_gradient(&self, floor: Color32) -> Gradient {
        Gradient::new(vec![
            Stop::new(0.0, floor),
            Stop::new(0.18, floor),
            Stop::new(0.35, self.theme.base.lerp_to_gamma(self.theme.blue, 0.45)),
            Stop::new(0.5, self.theme.blue),
            Stop::new(0.68, self.theme.mauve),
            Stop::new(0.85, self.theme.peach),
            Stop::new(1.0, self.theme.yellow),
        ])
        .unwrap()
    }

    pub fn stereo_gradient(&self) -> Gradient {
        if self.color_mode != ColorMode::Multicolor {
            return self.spectrum_gradient();
        }
        Gradient::new(vec![
            Stop::new(0.0, self.theme.base),
            Stop::new(0.25, self.theme.base.lerp_to_gamma(self.theme.mauve, 0.5)),
            Stop::new(0.55, self.theme.maroon),
            Stop::new(0.8, self.theme.peach),
            Stop::new(1.0, self.theme.yellow),
        ])
        .unwrap()
    }

    pub fn ex_wave_color(&self) -> Color32 {
        self.theme.base.lerp_to_gamma(self.rms_color(), 0.7)
    }

    pub fn rms_color(&self) -> Color32 {
        if self.color_mode == ColorMode::Multicolor {
            self.theme.mauve
        } else {
            self.monochrome_accent()
        }
    }

    pub fn color_start(&self) -> Color32 {
        self.background_color(self.monochrome_accent(), 25)
    }

    pub fn color_end(&self) -> Color32 {
        if self.color_mode == ColorMode::Multicolor {
            self.theme.sapphire
        } else if self.color_mode == ColorMode::DynamicDual {
            self.dynamic_secondary
        } else {
            self.monochrome_accent()
        }
    }

    /// Lighter trace accent for overlays that need to stand out from the live signal.
    pub fn highlight_color(&self) -> Color32 {
        self.color_end().lerp_to_gamma(Color32::WHITE, 0.10)
    }

    pub fn plot_grid(&self) -> Color32 {
        self.background_color(self.theme.surface0, 120)
    }

    pub fn plot_grid_highlight(&self) -> Color32 {
        self.background_color(self.theme.surface2, 150)
    }

    pub fn spectrogram_gradient(&self) -> Gradient {
        if matches!(self.color_mode, ColorMode::Dynamic | ColorMode::DynamicDual) {
            let mut stops = vec![
                Stop::new(0.0, Color32::TRANSPARENT),
                Stop::new(0.18, Color32::TRANSPARENT),
            ];
            for mut stop in self.artwork_ramp().stops {
                let t = stop.offset;
                stop.offset = 0.3 + 0.7 * t;
                let opacity = 0.16 + 0.84 * t;
                for channel in &mut stop.color {
                    *channel *= opacity;
                }
                stops.push(stop);
            }
            return Gradient::new(stops).unwrap();
        }
        if self.color_mode == ColorMode::Multicolor {
            return self.level_gradient(if self.translucent_background() {
                Color32::TRANSPARENT
            } else {
                self.theme.base
            });
        }
        Gradient::new(vec![
            // The waterfall's lowest intensity used to be an opaque near-black pixel. Let the
            // system material show through it, while retaining that black floor in Solid mode.
            Stop::new(
                0.0,
                if self.translucent_background() {
                    Color32::TRANSPARENT
                } else {
                    self.theme.base
                },
            ),
            Stop::new(1.0, self.monochrome_accent()),
        ])
        .unwrap()
    }
}

impl WaveSync {
    pub fn new(data: WaveSyncAppData) -> Self {
        let audio_service = sound::audio_service::AudioService::new();

        audio_service.init(data.audio_device_name.clone());
        audio_service.update_fft_plan(data.fft_size);
        audio_service.update_fft_rate(data.fft_rate);
        let theme_name = data.theme_name.clone();
        let color_mode = data.color_mode;
        let data = Arc::new(RwLock::new(data));
        let window_background = data.read().unwrap().window_background;
        let background_opacity = data.read().unwrap().background_opacity;

        let mut waveform_visualizers = vec![];
        let mut spectrum_visualizers = vec![];
        let mut extended_waveform_visualizers = vec![];

        for channel in 0..CHANNELS {
            let channel = AudioChannel::try_from(channel as u32).unwrap();
            waveform_visualizers.push(WaveformVisualizer::new(
                audio_service.clone(),
                channel,
                data.clone(),
            ));
            spectrum_visualizers.push(SpectrumVisualizer::new(
                audio_service.clone(),
                channel,
                data.clone(),
            ));
            extended_waveform_visualizers.push(ExtendedWaveformVisualizer::new(
                audio_service.clone(),
                channel,
                data.clone(),
            ));
        }

        let spectrogram_visualizer =
            SpectrogramVisualizer::new(audio_service.clone(), AudioChannel::Master, data.clone());
        let vectorscope_visualizer =
            VectorscopeVisualizer::new(audio_service.clone(), data.clone());
        let stereo_imager_visualizer =
            StereoImagerVisualizer::new(audio_service.clone(), data.clone());

        // Note: this IS a circular reference
        // But its fine as both the vis, and the audio service, will never be dropped,
        // so its fine that they will always be alive in memory.
        audio_service.register_fft_listener(Box::new(spectrogram_visualizer.clone()));

        Self {
            waveform_visualizers,
            spectrum_visualizers,
            spectrogram_visualizer,
            stereo_imager_visualizer,
            vectorscope_visualizer,
            extended_waveform_visualizers,
            audio_service,
            settings_shown: false,
            last_update: Instant::now(),
            visuals: WaveSyncVisuals {
                theme: theme_from_name(&theme_name),
                color_mode,
                dynamic_accent: theme_from_name(&theme_name).blue,
                dynamic_secondary: theme_from_name(&theme_name).blue,
                dual_ramp_cache: Default::default(),
                window_background,
                background_opacity,
            },
            data,
            visualizer_bounds: Default::default(),
            loudness_indicator: LoudnessIndicator::new(),
            media_provider: platform_media_provider(),
            media_texture: None,
            dynamic_colors: Default::default(),
        }
    }

    fn mono_layout(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        StripBuilder::new(ui)
            .sizes(Size::remainder(), 2)
            .horizontal(|mut strip| {
                strip.cell(|ui| {
                    StripBuilder::new(ui)
                        .sizes(Size::remainder(), 2)
                        .vertical(|mut strip| {
                            strip.cell(|ui| {
                                ui.add(VisualizerWidget::new(
                                    Box::new(self.spectrum_visualizers[0].clone()),
                                    ctx,
                                    &self.visuals,
                                ));
                            });

                            strip.cell(|ui| {
                                ui.add(VisualizerWidget::new(
                                    Box::new(self.spectrogram_visualizer.clone()),
                                    ctx,
                                    &self.visuals,
                                ));
                            });
                        });
                });
                strip.cell(|ui| {
                    StripBuilder::new(ui)
                        .sizes(Size::remainder(), 2)
                        .vertical(|mut strip| {
                            strip.cell(|ui| {
                                ui.add(VisualizerWidget::new(
                                    Box::new(self.extended_waveform_visualizers[0].clone()),
                                    ctx,
                                    &self.visuals,
                                ));
                            });

                            strip.cell(|ui| {
                                ui.add(VisualizerWidget::new(
                                    Box::new(self.waveform_visualizers[0].clone()),
                                    ctx,
                                    &self.visuals,
                                ));
                            });
                        });
                });
            });
    }

    fn stereo_layout(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let size = ui.available_size();
        let spacing = ui.spacing().item_spacing;
        let main_height = ((size.y - 3.0 * spacing.y).max(0.0) * 0.70).max(0.0);
        // Account for axes around the square scope and semicircular stereo plot.
        // Cap the column on narrow windows to keep the channel plots usable.
        let left_width =
            (((main_height - spacing.y - 60.0).max(0.0) / 1.5) + 35.0).min(size.x * 0.40);
        let scope_margin = self
            .vectorscope_visualizer
            .get_plot_data()
            .expect_xy()
            .canvas_margin()
            .sum();
        let scope_height = (left_width - scope_margin.x + scope_margin.y)
            .min((main_height - spacing.y).max(0.0) * 0.67);
        StripBuilder::new(ui)
            .size(Size::exact(main_height))
            .size(Size::relative(0.16))
            .size(Size::remainder())
            .size(Size::remainder())
            .vertical(|mut strip| {
                strip.cell(|ui| {
                    StripBuilder::new(ui)
                        .size(Size::exact(left_width))
                        .size(Size::remainder())
                        .horizontal(|mut strip| {
                            strip.cell(|ui| {
                                StripBuilder::new(ui)
                                    .size(Size::exact(scope_height))
                                    .size(Size::remainder())
                                    .vertical(|mut strip| {
                                        strip.cell(|ui| {
                                            let mut rect = Rect::ZERO;
                                            ui.add(
                                                VisualizerWidget::new(
                                                    Box::new(self.vectorscope_visualizer.clone()),
                                                    ctx,
                                                    &self.visuals,
                                                )
                                                .aspect_ratio(1.0)
                                                .view_rect(&mut rect),
                                            );
                                            self.visualizer_bounds.insert(
                                                (VisualizerType::Vectorscope, AudioChannel::Master),
                                                rect,
                                            );
                                        });
                                        strip.cell(|ui| {
                                            ui.add(
                                                VisualizerWidget::new(
                                                    Box::new(self.stereo_imager_visualizer.clone()),
                                                    ctx,
                                                    &self.visuals,
                                                )
                                                .aspect_ratio(2.0),
                                            );
                                        });
                                    });
                            });
                            strip.cell(|ui| {
                                StripBuilder::new(ui).sizes(Size::remainder(), 2).vertical(
                                    |mut strip| {
                                        strip.cell(|ui| {
                                            StripBuilder::new(ui)
                                                .sizes(Size::remainder(), 2)
                                                .horizontal(|mut strip| {
                                                    for i in 1..3 {
                                                        strip.cell(|ui| {
                                                            ui.add(VisualizerWidget::new(
                                                                Box::new(
                                                                    self.waveform_visualizers[i]
                                                                        .clone(),
                                                                ),
                                                                ctx,
                                                                &self.visuals,
                                                            ));
                                                        });
                                                    }
                                                });
                                        });
                                        strip.cell(|ui| {
                                            StripBuilder::new(ui)
                                                .sizes(Size::remainder(), 2)
                                                .horizontal(|mut strip| {
                                                    for i in 1..3 {
                                                        strip.cell(|ui| {
                                                            ui.add(VisualizerWidget::new(
                                                                Box::new(
                                                                    self.spectrum_visualizers[i]
                                                                        .clone(),
                                                                ),
                                                                ctx,
                                                                &self.visuals,
                                                            ));
                                                        });
                                                    }
                                                });
                                        });
                                    },
                                );
                            });
                        });
                });
                strip.cell(|ui| {
                    ui.add(VisualizerWidget::new(
                        Box::new(self.spectrogram_visualizer.clone()),
                        ctx,
                        &self.visuals,
                    ));
                });
                for i in 1..3 {
                    strip.cell(|ui| {
                        ui.add(VisualizerWidget::new(
                            Box::new(self.extended_waveform_visualizers[i].clone()),
                            ctx,
                            &self.visuals,
                        ));
                    });
                }
            });
    }
}

impl AppHandler for WaveSync {
    fn update(&mut self, root_ui: &mut egui::Ui) {
        profiling::scope!("ui.build");
        let context = root_ui.ctx().clone();
        let ctx = &context;
        let delta_t = self.last_update.elapsed().as_secs_f32();
        self.last_update = Instant::now();
        crate::themes::set_theme(ctx, self.visuals.theme);
        root_ui.set_style(ctx.global_style());
        {
            let data = self.data.read().unwrap();
            self.visuals.window_background = data.window_background;
            self.visuals.background_opacity = data.background_opacity;
        }
        let media = self.media_provider.current_media();
        if matches!(
            self.visuals.color_mode,
            ColorMode::Dynamic | ColorMode::DynamicDual
        ) {
            profiling::scope!("ui.artwork_colors");
            self.visuals.dynamic_accent = self.dynamic_colors.update(
                media.as_ref().and_then(|media| media.artwork.as_ref()),
                self.visuals.theme.blue,
                self.visuals.theme.base,
                delta_t,
            );
            self.visuals.dynamic_secondary = self.dynamic_colors.secondary();
        }

        // Keep the theme's opaque window, popup and input fills. Material opacity
        // applies only to the app backdrop; floating UI must remain readable.

        // Paint a single backdrop across caption and content. Panel frames stay
        // transparent so their overlay does not get applied twice.
        let background = if self.visuals.translucent_background() {
            self.visuals.background_overlay()
        } else {
            root_ui.visuals().panel_fill
        };
        ctx.layer_painter(egui::LayerId::background()).rect_filled(
            ctx.viewport_rect(),
            0.0,
            background,
        );
        let mut bottom_panel = egui::Panel::bottom("bottom_bar").resizable(false);
        if self.visuals.translucent_background() {
            bottom_panel = bottom_panel.frame(egui::Frame::default().fill(Color32::TRANSPARENT));
        }
        bottom_panel.show(root_ui, |ui| {
            profiling::scope!("ui.bottom_bar");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(snapshot) = ctx.data(|data| {
                    data.get_temp::<crate::performance::Snapshot>(egui::Id::new("performance"))
                }) {
                    snapshot.ui(ui);
                }
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let height = ui.fonts_mut(|fonts| {
                            fonts.row_height(&FontId::monospace(LOUDNESS_FONT_SIZE))
                                * FREQ_LABEL_ROW_COUNT as f32
                        });

                        if ui
                            .add(
                                Button::new(egui_phosphor::regular::GEAR)
                                    .min_size(Vec2::new(height, height)),
                            )
                            .clicked()
                        {
                            self.settings_shown = true;
                        }

                        let sources = self.audio_service.available_sources.lock().unwrap();
                        let mut current_value = self.audio_service.get_source().id;
                        egui::ComboBox::from_id_salt("source_select")
                            .selected_text(self.audio_service.get_source().name)
                            .show_ui(ui, |ui| {
                                for source in &*sources {
                                    ui.selectable_value(
                                        &mut current_value,
                                        source.id.clone(),
                                        source.name.clone(),
                                    );
                                }
                            });
                        drop(sources);
                        self.audio_service.update_source(current_value);

                        if let Some(media) = &media {
                            media_card(ui, ctx, media, &mut self.media_texture, height);
                        } else {
                            self.media_texture = None;
                        }

                        peak_labels(ui, self.audio_service.get_peak_labels(), height);

                        if let Some(dummy) = self
                            .audio_service
                            .audio_backend
                            .lock()
                            .unwrap()
                            .as_any()
                            .downcast_ref::<sound::dummy_audio_backend::DummyAudioBackend>()
                        {
                            let mut seq = dummy.pattern_data.sequencer_frequency.lock().unwrap();
                            ui.add(egui::Slider::new(&mut *seq, 20.0..=1000.0));
                        }

                        ui.add(self.loudness_indicator.ui(
                            &self.audio_service.get_loudness_values(),
                            delta_t,
                            &self.visuals,
                            height,
                            self.audio_service.get_loudness_unit(),
                        ));
                    },
                );
            });
        });

        let mut central_panel = egui::CentralPanel::default();
        if self.visuals.translucent_background() {
            central_panel = central_panel.frame(egui::Frame::default().fill(Color32::TRANSPARENT));
        }
        central_panel.show(root_ui, |ui| {
            profiling::scope!("ui.visualizers_layout");
            if self.audio_service.get_active_audio_channels() == 1 {
                self.mono_layout(ui, ctx);
            } else {
                self.stereo_layout(ui, ctx);
            }
        });
        if self.settings_shown {
            egui::Window::new("Settings")
                .collapsible(false)
                .resizable(false)
                .min_width(300.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Fft size");
                        let mut selected = self.audio_service.get_fft_size();
                        egui::ComboBox::from_id_salt("fft_size")
                            .selected_text(format!("{:?}", selected))
                            .show_ui(ui, |ui| {
                                for i in 8..17 {
                                    let v = 2usize.pow(i);
                                    ui.selectable_value(&mut selected, v, format!("{:?}", v));
                                }
                            });
                        self.audio_service.set_fft_size(selected);
                    });
                    ui.horizontal(|ui| {
                        ui.label("theme");
                        let selected = &mut self.visuals.theme;
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(theme_name(*selected))
                            .show_ui(ui, |ui| {
                                for (name, theme) in THEMES {
                                    ui.selectable_value(selected, theme, name);
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Graph colors");
                        egui::ComboBox::from_id_salt("graph_color_mode")
                            .selected_text(self.visuals.color_mode.label())
                            .show_ui(ui, |ui| {
                                for mode in [ColorMode::Monochrome, ColorMode::Multicolor, ColorMode::Dynamic, ColorMode::DynamicDual] {
                                    ui.selectable_value(&mut self.visuals.color_mode, mode, mode.label());
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Window background");
                        let mut background = self.data.read().unwrap().window_background;
                        egui::ComboBox::from_id_salt("window_background")
                            .selected_text(match background {
                                WindowBackground::Solid => "Solid",
                                WindowBackground::Mica => "Mica (Windows 11)",
                                WindowBackground::Acrylic => "Acrylic (Windows)",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut background, WindowBackground::Solid, "Solid");
                                ui.selectable_value(&mut background, WindowBackground::Mica, "Mica (Windows 11)");
                                ui.selectable_value(&mut background, WindowBackground::Acrylic, "Acrylic (Windows)");
                            });
                        self.data.write().unwrap().window_background = background;
                    });
                    {
                        let mut data = self.data.write().unwrap();
                        let opacity = match data.window_background {
                            WindowBackground::Acrylic => Some(&mut data.background_opacity.acrylic),
                            WindowBackground::Mica => Some(&mut data.background_opacity.mica),
                            WindowBackground::Solid => None,
                        };
                        let enabled = opacity.is_some();
                        let mut percent = opacity.as_deref().copied().unwrap_or(1.0) * 100.0;
                        if ui.add_enabled(enabled, egui::Slider::new(&mut percent, 0.0..=100.0)
                            .text("Background opacity").suffix("%" )).changed() {
                            if let Some(opacity) = opacity { *opacity = percent / 100.0; }
                        }
                    }

                    ui.horizontal(|ui| {
                        use crate::sound::waveform_alignment::AlignmentMode;
                        ui.label("Waveform alignment");
                        let mut data = self.data.write().unwrap();
                        let selected = &mut data.waveform_settings.alignment_mode;
                        egui::ComboBox::from_id_salt("waveform_alignment")
                            .selected_text(selected.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(selected, AlignmentMode::LocalTrigger, AlignmentMode::LocalTrigger.label());
                                ui.selectable_value(selected, AlignmentMode::Legacy, AlignmentMode::Legacy.label());
                            });
                    });
                    ui.separator();
                    ui.label(RichText::new("Frame rate").strong());
                    {
                        let mut data = self.data.write().unwrap();
                        ui.checkbox(&mut data.frame_settings.vsync, "Vsync");
                        ui.horizontal(|ui| {
                            let settings = &mut data.frame_settings;
                            let mut enabled = settings.fps_limit_enabled.unwrap_or(settings.fps_target > 0);
                            ui.checkbox(&mut enabled, "Limit FPS");
                            settings.fps_limit_enabled = Some(enabled);
                            if settings.fps_target == 0 { settings.fps_target = 60; }
                            settings.fps_target = settings.fps_target.clamp(10, 1000);
                            ui.add_enabled(enabled, egui::DragValue::new(&mut settings.fps_target)
                                .range(10..=1000).speed(1.0).suffix(" FPS"));
                        });
                        ui.label("Vsync may limit FPS below the target to the display refresh rate.");
                    }
                    ui.separator();
                    crate::cpu_profiler::settings_ui(ui);
                    let mut val = self.audio_service.fft_rate.load(std::sync::atomic::Ordering::Acquire);
                    ui.horizontal(|ui| {
                        ui.label("Fft rate");
                        ui.add(egui::Slider::new(&mut val, 1..=200));
                        self.audio_service.fft_rate.store(val, Ordering::Release);
                    });
                    let min_accurate_freq = self.audio_service.get_source().calculate_frequency_resolution(self.audio_service.get_fft_size());
                        let duration_between_fft = Duration::from_secs_f64(1.0 / val as f64);
                        ui.label(format!("Fft interval: {duration_between_fft:?} Min accurate freq: {min_accurate_freq:.1}Hz"));
                    if ui.button("Close").clicked() {
                        self.settings_shown = false;
                    }
                    ui.allocate_at_least(Vec2::new(ui.available_width(), 0.0), Sense::empty());
                });
        }
    }

    fn save(&mut self, persistence: &mut Persistence) {
        let mut data = self.data.write().unwrap();

        data.fft_size = self.audio_service.get_fft_size();
        data.fft_rate = self.audio_service.fft_rate.load(Ordering::Acquire);
        data.theme_name = theme_name(self.visuals.theme).to_string();
        data.color_mode = self.visuals.color_mode;
        data.audio_device_name = self.audio_service.get_device_name();

        persistence.set(APP_KEY, &*data);
    }

    fn frame_settings(&self) -> FrameSettings {
        self.data.read().unwrap().frame_settings
    }

    fn window_background(&self) -> WindowBackground {
        self.data.read().unwrap().window_background
    }

    fn post_egui(&mut self, mut args: RenderArgs) {
        let rect = self
            .visualizer_bounds
            .get(&(VisualizerType::Vectorscope, AudioChannel::Master))
            .cloned();
        if let Some(rect) = rect.filter(|rect| {
            self.vectorscope_visualizer
                .error_message(rect.size())
                .is_none()
        }) {
            let vectorscope_callback = &self
                .vectorscope_visualizer
                .get_post_egui_render(rect, &self.visuals);
            if let Some(callback) = vectorscope_callback {
                callback.post_egui_render(&mut args);
            }
        }
    }
}

fn media_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    media: &MediaInfo,
    texture: &mut Option<(u64, egui::TextureHandle)>,
    height: f32,
) {
    ui.separator();
    if let Some(artwork) = &media.artwork {
        if texture.as_ref().map(|(revision, _)| *revision) != Some(artwork.revision) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [artwork.width, artwork.height],
                &artwork.rgba,
            );
            *texture = Some((
                artwork.revision,
                ctx.load_texture("current-media-artwork", image, egui::TextureOptions::LINEAR),
            ));
        }
        if let Some((_, texture)) = texture {
            ui.add(egui::Image::new((texture.id(), Vec2::splat(height))));
        }
    } else {
        *texture = None;
    }

    ui.allocate_ui_with_layout(
        Vec2::new(180.0, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Label::new(RichText::new(&media.title).strong()).truncate());
            let subtitle = if media.artist.trim().is_empty() {
                format_duration(media.position)
            } else {
                format!(
                    "{}  ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬ÃƒÂ¢Ã¢â‚¬Å¾Ã‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã‚Â¦ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â¡ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã¢â‚¬Â ÃƒÂ¢Ã¢â€šÂ¬Ã¢â€žÂ¢ÃƒÆ’Ã†â€™Ãƒâ€šÃ‚Â¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡Ãƒâ€šÃ‚Â¬ÃƒÆ’Ã¢â‚¬Â¦Ãƒâ€šÃ‚Â¡ÃƒÆ’Ã†â€™Ãƒâ€ Ã¢â‚¬â„¢ÃƒÆ’Ã‚Â¢ÃƒÂ¢Ã¢â‚¬Å¡Ã‚Â¬Ãƒâ€¦Ã‚Â¡ÃƒÆ’Ã†â€™ÃƒÂ¢Ã¢â€šÂ¬Ã…Â¡ÃƒÆ’Ã¢â‚¬Å¡Ãƒâ€šÃ‚Â·  {} / {}",
                    media.artist,
                    format_duration(media.position),
                    format_duration(media.duration)
                )
            };
            ui.add(egui::Label::new(RichText::new(subtitle).small().weak()).truncate());
            if !media.duration.is_zero() {
                let progress = media.position.as_secs_f32() / media.duration.as_secs_f32();
                ui.add(
                    egui::ProgressBar::new(progress.clamp(0.0, 1.0))
                        .desired_width(180.0)
                        .desired_height(3.0),
                );
            }
        },
    );
    ui.separator();
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Format a number such that its length doesn't vary and jitter the ui
pub fn stable_num(length: usize, decimals: usize, val: f32) -> String {
    let val = format!("{:.1$}", val, decimals);
    let missing_length = length.saturating_sub(val.len());
    let pad = "-".repeat(missing_length);

    format!("{}{}", pad, val)
}

fn peak_labels(ui: &mut egui::Ui, peaks: Vec<RichText>, height: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(0.0, height),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            let rows = FREQ_LABEL_ROW_COUNT;
            let cols = peaks.len().div_ceil(rows);

            Grid::new("peak_grid")
                .num_columns(cols)
                .spacing([0.0, 0.0])
                .min_row_height(0.0)
                .show(ui, |ui| {
                    for r in 0..rows {
                        for c in 0..cols {
                            if let Some(p) = peaks.get(c * rows + r) {
                                ui.label(p.clone());
                            }
                        }
                        ui.end_row();
                    }
                });
        },
    );
}
