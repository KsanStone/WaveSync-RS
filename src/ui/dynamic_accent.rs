//! Cached artwork accent selection and a contrast-safe, frame-rate-independent fade.
use crate::media::MediaArtwork;
use egui::Color32;

#[derive(Default)]
pub(crate) struct DynamicAccent {
    revision: Option<u64>,
    extracted: Option<Color32>,
    secondary: Option<Color32>,
    secondary_display: Color32,
    primary_fade: AccentFade,
    secondary_fade: AccentFade,
}

#[derive(Default)]
struct AccentFade {
    current: Option<[f32; 3]>,
    target: Option<(Color32, Color32, Color32)>,
}

impl DynamicAccent {
    pub fn update(
        &mut self,
        artwork: Option<&MediaArtwork>,
        fallback: Color32,
        background: Color32,
        dt: f32,
    ) -> Color32 {
        let revision = artwork.map(|art| art.revision);
        if revision != self.revision {
            self.revision = revision;
            let palette = artwork.and_then(extract_pair);
            self.extracted = palette.map(|colors| colors[0]);
            self.secondary = palette.map(|colors| colors[1]);
        }
        self.secondary_display = self.secondary_fade.update(
            self.secondary.unwrap_or(fallback),
            fallback,
            background,
            dt,
        );
        self.primary_fade
            .update(self.extracted.unwrap_or(fallback), fallback, background, dt)
    }

    pub fn secondary(&self) -> Color32 {
        self.secondary_display
    }
}

impl AccentFade {
    fn update(&mut self, raw: Color32, fallback: Color32, background: Color32, dt: f32) -> Color32 {
        let target = match self.target {
            Some((previous, base, target)) if previous == raw && base == background => target,
            _ => {
                let target = artwork_accent(raw, background);
                self.target = Some((raw, background, target));
                target
            }
        };
        let target = rgb(target);
        let current = self
            .current
            .get_or_insert_with(|| rgb(artwork_accent(fallback, background)));
        let alpha = 1.0 - (-dt.max(0.0) / 0.35).exp();
        for (value, target) in current.iter_mut().zip(target) {
            *value += (target - *value) * alpha;
            if (*value - target).abs() < 0.25 / 255.0 {
                *value = target;
            }
        }
        // Interpolating two safe endpoints alone does not guarantee safe contrast
        // at every intermediate hue. Check the actual displayed color as well.
        contrast_safe(color(*current), background)
    }
}

// Keep artwork hues recognizable without neon saturation or near-white accents.
fn artwork_accent(raw: Color32, background: Color32) -> Color32 {
    let mut hsv = egui::ecolor::Hsva::from(raw);
    hsv.s = if hsv.s < 0.12 {
        hsv.s
    } else {
        hsv.s.clamp(0.28, 0.72)
    };
    hsv.v = hsv.v.clamp(0.62, 0.88);
    hsv.a = 1.0;
    contrast_safe(Color32::from(hsv), background)
}

fn rgb(color: Color32) -> [f32; 3] {
    [color.r(), color.g(), color.b()].map(|v| v as f32 / 255.0)
}

fn color(rgb: [f32; 3]) -> Color32 {
    let [r, g, b] = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

fn luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
pub(crate) fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let a = luminance(rgb(a));
    let b = luminance(rgb(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(crate) fn contrast_safe(accent: Color32, background: Color32) -> Color32 {
    let base = luminance(rgb(background));
    let input = rgb(accent);
    // Consistent light/dark polarity avoids crossing the background during a fade.
    let light = base < 0.179;
    let ratio = |value: f32| {
        if light {
            (value + 0.05) / (base + 0.05)
        } else {
            (base + 0.05) / (value + 0.05)
        }
    };
    if ratio(luminance(input)) >= 3.1 {
        return accent;
    }
    let end = if light { 1.0 } else { 0.0 };
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..16 {
        let t = (lo + hi) * 0.5;
        let candidate = input.map(|v| v + (end - v) * t);
        // Test the quantized value that is actually displayed, so applying
        // contrast correction again does not keep nudging an endpoint.
        if ratio(luminance(rgb(color(candidate)))) >= 3.1 {
            hi = t;
        } else {
            lo = t;
        }
    }
    color(input.map(|v| v + (end - v) * hi))
}

fn extract_pair(artwork: &MediaArtwork) -> Option<[Color32; 2]> {
    let pixels = artwork.width.checked_mul(artwork.height)?;
    if pixels == 0 || artwork.rgba.len() != pixels.checked_mul(4)? {
        return None;
    }
    // Group by hue rather than exact RGB: shaded versions of the dominant hue
    // belong together. A bounded sample count keeps cover changes inexpensive.
    let mut buckets = [[0.0_f32; 4]; 24];
    let mut neutral = [0.0; 4];
    for pixel in artwork.rgba.chunks_exact(4).step_by(pixels.div_ceil(4096)) {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|v| v as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let saturation = if max > 0.0 { delta / max } else { 0.0 };
        let bucket = if saturation < 0.15 || max < 0.06 {
            &mut neutral
        } else {
            let hue = if max == r {
                (g - b) / delta
            } else if max == g {
                (b - r) / delta + 2.0
            } else {
                (r - g) / delta + 4.0
            };
            &mut buckets[((hue.rem_euclid(6.0) / 6.0 * 24.0) as usize).min(23)]
        };
        let weight = pixel[3] as f32 / 255.0 * (0.5 + saturation);
        for (sum, v) in bucket[..3].iter_mut().zip([r, g, b]) {
            *sum += v * weight;
        }
        bucket[3] += weight;
    }
    let primary = buckets
        .iter()
        .enumerate()
        .max_by(|a, b| a.1[3].total_cmp(&b.1[3]))?
        .0;
    let best = if buckets[primary][3] > 0.0 {
        &buckets[primary]
    } else {
        &neutral
    };
    if best[3] == 0.0 {
        return None;
    }
    let representative = |bucket: &[f32; 4]| {
        color([
            bucket[0] / bucket[3],
            bucket[1] / bucket[3],
            bucket[2] / bucket[3],
        ])
    };
    let first = representative(best);
    // Exclude neighboring hues (including the red wrap-around), so two shades
    // of the same dominant hue do not crowd out the real secondary color.
    let second = buckets
        .iter()
        .enumerate()
        .filter(|(index, bucket)| {
            let distance = index.abs_diff(primary);
            distance.min(24 - distance) >= 2 && bucket[3] >= best[3] * 0.1
        })
        .max_by(|a, b| a.1[3].total_cmp(&b.1[3]));
    Some([
        first,
        second.map_or(first, |(_, bucket)| representative(bucket)),
    ])
}

#[cfg(test)]
fn extract(artwork: &MediaArtwork) -> Option<Color32> {
    extract_pair(artwork).map(|colors| colors[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn art(revision: u64, pixels: &[[u8; 4]]) -> MediaArtwork {
        MediaArtwork {
            revision,
            width: pixels.len(),
            height: 1,
            rgba: Arc::from(pixels.as_flattened()),
        }
    }
    #[test]
    fn artwork_accents_are_bounded_and_keep_the_cover_hue() {
        let background = Color32::from_rgb(30, 30, 40);
        for raw in [
            Color32::RED,
            Color32::GREEN,
            Color32::BLUE,
            Color32::YELLOW,
            Color32::WHITE,
            Color32::BLACK,
        ] {
            let accent = artwork_accent(raw, background);
            let hsv = egui::ecolor::Hsva::from(accent);
            assert!(hsv.s <= 0.73);
            assert!(hsv.v <= 0.96);
            assert!(contrast_ratio(accent, background) >= 3.0);
            if egui::ecolor::Hsva::from(raw).s > 0.5 {
                let distance = (hsv.h - egui::ecolor::Hsva::from(raw).h).abs();
                assert!(distance.min(1.0 - distance) < 0.02);
            }
        }
    }

    #[test]
    fn chooses_two_distinct_leading_hues_and_handles_single_color_covers() {
        let cover = art(
            1,
            &[
                [220, 15, 20, 255],
                [220, 15, 20, 255],
                [220, 20, 15, 255],
                [220, 20, 15, 255],
                [20, 30, 220, 255],
                [20, 30, 220, 255],
                [0, 255, 0, 0],
            ],
        );
        let [first, second] = extract_pair(&cover).unwrap();
        assert!(first.r() > first.b() * 2);
        assert!(second.b() > second.r() * 2);
        let [a, b] = extract_pair(&art(2, &[[200, 30, 20, 255]])).unwrap();
        assert_eq!(a, b);
        let [a, b] = extract_pair(&art(3, &[[120, 120, 120, 255]])).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn secondary_endpoint_fades_and_falls_back_with_the_primary() {
        let mut state = DynamicAccent::default();
        let first = art(
            1,
            &[[200, 30, 20, 255], [200, 30, 20, 255], [20, 40, 220, 255]],
        );
        state.update(Some(&first), Color32::WHITE, Color32::BLACK, 5.0);
        let before = state.secondary();
        let next = art(
            2,
            &[[200, 30, 20, 255], [200, 30, 20, 255], [20, 220, 40, 255]],
        );
        state.update(Some(&next), Color32::WHITE, Color32::BLACK, 1.0 / 60.0);
        for (a, b) in rgb(before).into_iter().zip(rgb(state.secondary())) {
            assert!((a - b).abs() < 0.1);
        }
        state.update(Some(&next), Color32::WHITE, Color32::BLACK, 5.0);
        assert_ne!(before, state.secondary());
        let primary = state.update(None, Color32::WHITE, Color32::BLACK, 5.0);
        assert_eq!(primary, state.secondary());
    }
    #[test]
    fn selects_dominant_hue_ignores_transparency_and_caches_revision() {
        let artwork = art(
            1,
            &[
                [200, 40, 30, 255],
                [180, 35, 25, 255],
                [30, 80, 200, 255],
                [0, 255, 0, 0],
            ],
        );
        let extracted = extract(&artwork).unwrap();
        assert!(extracted.r() > extracted.b() * 2);
        let mut state = DynamicAccent::default();
        state.update(Some(&artwork), Color32::BLUE, Color32::BLACK, 1.0);
        let cached = state.extracted;
        state.update(
            Some(&art(1, &[[0, 0, 255, 255]])),
            Color32::BLUE,
            Color32::BLACK,
            1.0,
        );
        assert_eq!(state.extracted, cached);
        state.update(
            Some(&art(2, &[[0, 0, 255, 255]])),
            Color32::BLUE,
            Color32::BLACK,
            1.0,
        );
        assert_ne!(state.extracted, cached);
    }
    #[test]
    fn fade_duration_is_independent_of_render_frame_rate() {
        let artwork = art(1, &[[180, 30, 20, 255]]);
        let mut results = Vec::new();
        for fps in [30, 60, 144, 240] {
            let mut state = DynamicAccent::default();
            state.update(None, Color32::BLUE, Color32::BLACK, 0.0);
            for _ in 0..fps {
                state.update(
                    Some(&artwork),
                    Color32::BLUE,
                    Color32::BLACK,
                    1.0 / fps as f32,
                );
            }
            results.push(state.update(Some(&artwork), Color32::BLUE, Color32::BLACK, 0.0));
        }
        for result in &results[1..] {
            for (a, b) in rgb(results[0]).into_iter().zip(rgb(*result)) {
                assert!((a - b).abs() <= 1.0 / 255.0);
            }
        }
    }

    #[test]
    fn fades_smoothly_with_safe_contrast_and_falls_back_without_artwork() {
        for background in [Color32::BLACK, Color32::WHITE, Color32::from_gray(110)] {
            let mut state = DynamicAccent::default();
            let red = art(1, &[[180, 30, 20, 255]]);
            let green = art(2, &[[20, 180, 30, 255]]);
            let mut previous = state.update(Some(&red), Color32::BLUE, background, 5.0);
            for _ in 0..240 {
                let next = state.update(Some(&green), Color32::BLUE, background, 1.0 / 60.0);
                assert!(contrast_ratio(next, background) >= 3.0);
                for (a, b) in rgb(previous).into_iter().zip(rgb(next)) {
                    assert!((a - b).abs() < 0.1);
                }
                previous = next;
            }
            let fallback = state.update(None, Color32::BLUE, background, 5.0);
            assert_eq!(fallback, artwork_accent(Color32::BLUE, background));
            assert_eq!(extract(&art(3, &[[0, 0, 0, 0]])), None);
            assert!(contrast_ratio(contrast_safe(Color32::BLACK, background), background) >= 3.0);
            assert!(contrast_ratio(contrast_safe(Color32::WHITE, background), background) >= 3.0);
        }
    }
}
