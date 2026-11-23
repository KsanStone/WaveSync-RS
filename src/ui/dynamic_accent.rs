//! Cached artwork accent selection and a contrast-safe, frame-rate-independent fade.
use crate::media::MediaArtwork;
use egui::Color32;

#[derive(Default)]
pub(crate) struct DynamicAccent {
    revision: Option<u64>,
    extracted: Option<Color32>,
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
            self.extracted = artwork.and_then(extract);
        }
        let raw = self.extracted.unwrap_or(fallback);
        let target = match self.target {
            Some((previous, base, target)) if previous == raw && base == background => target,
            _ => {
                let target = contrast_safe(raw, background);
                self.target = Some((raw, background, target));
                target
            }
        };
        let target = rgb(target);
        let current = self
            .current
            .get_or_insert(rgb(contrast_safe(fallback, background)));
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

fn contrast_safe(accent: Color32, background: Color32) -> Color32 {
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
        if ratio(luminance(candidate)) >= 3.1 {
            hi = t;
        } else {
            lo = t;
        }
    }
    color(input.map(|v| v + (end - v) * hi))
}

fn extract(artwork: &MediaArtwork) -> Option<Color32> {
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
    let best = buckets.iter().max_by(|a, b| a[3].total_cmp(&b[3]))?;
    let best = if best[3] > 0.0 { best } else { &neutral };
    (best[3] > 0.0).then(|| color([best[0] / best[3], best[1] / best[3], best[2] / best[3]]))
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
    fn ratio(a: Color32, b: Color32) -> f32 {
        let a = luminance(rgb(a));
        let b = luminance(rgb(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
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
                assert!(ratio(next, background) >= 3.0);
                for (a, b) in rgb(previous).into_iter().zip(rgb(next)) {
                    assert!((a - b).abs() < 0.1);
                }
                previous = next;
            }
            let fallback = state.update(None, Color32::BLUE, background, 5.0);
            assert_eq!(fallback, contrast_safe(Color32::BLUE, background));
            assert_eq!(extract(&art(3, &[[0, 0, 0, 0]])), None);
            assert!(ratio(contrast_safe(Color32::BLACK, background), background) >= 3.0);
            assert!(ratio(contrast_safe(Color32::WHITE, background), background) >= 3.0);
        }
    }
}
