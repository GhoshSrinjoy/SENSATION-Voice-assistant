//! Does a picture show anything, or is it dark or is something in front of the lens?

/// Points that are looked at in each direction, no matter how big the picture is.
const ACROSS: usize = 256;
const DOWN: usize = 192;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct View {
    /// Average brightness from 0 to 1.
    pub light: f32,
    /// Differences in brightness, from 0 to about 0.5.
    pub contrast: f32,
}

impl View {
    /// A lens in a pocket or behind a finger sees nothing, and that must not look like an empty street.
    pub fn blind(&self) -> bool {
        self.light < 0.03 || self.contrast < 0.012
    }

    /// `channels` is 1 for grey and 3 or 4 for colour in any order. None if the buffer is smaller than the sizes say.
    pub fn of(pixels: &[u8], width: usize, height: usize, stride: usize, channels: usize) -> Option<View> {
        let fits = matches!(channels, 1 | 3 | 4) && width >= 32 && height >= 32 && stride >= width.checked_mul(channels)?;
        if !fits || pixels.len() < stride.checked_mul(height - 1)?.checked_add(width * channels)? {
            return None;
        }
        let (mut sum, mut squares) = (0f64, 0f64);
        for y in 0..DOWN {
            let line = &pixels[(2 * y + 1) * height / (2 * DOWN) * stride..];
            for x in 0..ACROSS {
                let p = (2 * x + 1) * width / (2 * ACROSS) * channels;
                let v = if channels == 1 { line[p] as f32 } else { (line[p] as f32 + 2.0 * line[p + 1] as f32 + line[p + 2] as f32) * 0.25 };
                sum += v as f64;
                squares += (v * v) as f64;
            }
        }
        let n = (ACROSS * DOWN) as f64;
        let light = sum / n;
        Some(View { light: (light / 255.0) as f32, contrast: ((squares / n - light * light).max(0.0).sqrt() / 255.0) as f32 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_lens_colours_and_wrong_sizes() {
        let street: Vec<u8> = (0..320 * 240).map(|i| (120.0 + 60.0 * (i as f32 * 0.043).sin()) as u8).collect();
        let colour: Vec<u8> = street.iter().flat_map(|v| [*v; 3]).collect();
        let (a, b) = (View::of(&street, 320, 240, 320, 1).unwrap(), View::of(&colour, 320, 240, 960, 3).unwrap());
        assert!(!a.blind() && (a.light - b.light).abs() < 1e-4 && (a.contrast - b.contrast).abs() < 1e-4);
        assert!(View::of(&vec![4; 320 * 240], 320, 240, 320, 1).unwrap().blind(), "dark");
        assert!(View::of(&vec![140; 320 * 240], 320, 240, 320, 1).unwrap().blind(), "one grey surface");
        assert!(View::of(&[0; 100], 320, 240, 320, 1).is_none());
        assert!(View::of(&street, 320, 240, 100, 1).is_none());
        assert!(View::of(&street, 320, 240, 320, 2).is_none());
    }
}
