//! What a picture says about the camera itself: did it turn, is it dark, is something in front of the lens?
//!
//! A head or a chest turns all the time while walking. Everything in the picture moves with it, and without
//! knowing that, a lamp post seems to jump aside. The columns and rows of two pictures are added up and the
//! two curves are shifted until they fit. That needs a few microseconds and no gyroscope.

const COLUMNS: usize = 128;
const ROWS: usize = 96;
/// The farthest shift that is looked for, a sixth of the picture.
const REACH: usize = 21;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct View {
    /// How fast the picture moves to the right and down, in picture widths and heights per second.
    /// Turning the camera to the left moves the picture to the right.
    pub shift: [f32; 2],
    /// Average brightness from 0 to 1.
    pub light: f32,
    /// Differences in brightness, from 0 to about 0.5.
    pub contrast: f32,
    /// 1 if the shift is known, 0 on the first picture, after a gap or if two pictures do not fit.
    pub known: u32,
}

impl View {
    /// A lens in a pocket or behind a finger sees nothing, and that must not look like an empty street.
    pub fn blind(&self) -> bool {
        self.light < 0.03 || self.contrast < 0.012
    }
}

#[derive(Default)]
pub struct Sight {
    last: Option<(u64, Vec<f32>, Vec<f32>)>,
}

/// The parts of a curve that change, without its brightness. None if there is nothing to hold on to.
fn edges(curve: &[f32]) -> Option<Vec<f32>> {
    let mut d: Vec<f32> = curve.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = d.iter().sum::<f32>() / d.len() as f32;
    d.iter_mut().for_each(|v| *v -= mean);
    let size = (d.iter().map(|v| v * v).sum::<f32>() / d.len() as f32).sqrt();
    if size < 0.0008 {
        return None;
    }
    d.iter_mut().for_each(|v| *v /= size);
    Some(d)
}

/// By how many places the second curve lies farther right than the first, if that is clear.
fn shift(a: &[f32], b: &[f32]) -> Option<f32> {
    let (a, b) = (edges(a)?, edges(b)?);
    let n = a.len() as isize;
    let cost: Vec<f32> = (-(REACH as isize)..=REACH as isize)
        .map(|s| {
            let (from, to) = (s.max(0), (n + s).min(n));
            (from..to).map(|i| (b[i as usize] - a[(i - s) as usize]).abs()).sum::<f32>() / (to - from) as f32
        })
        .collect();
    let best = (0..cost.len()).min_by(|x, y| cost[*x].total_cmp(&cost[*y]))?;
    let mean = cost.iter().sum::<f32>() / cost.len() as f32;
    // At the border of the search the true shift may lie outside. A flat curve fits everywhere.
    if best == 0 || best == cost.len() - 1 || cost[best] > 0.75 * mean {
        return None;
    }
    // The rest of the shift is smaller than one place and follows from the slope of the curve.
    let s = best as isize - REACH as isize;
    let (mut up, mut down) = (0f32, 0f32);
    for i in s.max(0) + 1..(n + s).min(n) - 1 {
        let j = (i - s) as usize;
        let slope = (a[j + 1] - a[j - 1]) * 0.5;
        up += (a[j] - b[i as usize]) * slope;
        down += slope * slope;
    }
    Some(s as f32 + (up / down.max(1e-6)).clamp(-0.7, 0.7))
}

impl Sight {
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// Takes the next picture. `channels` is 1 for grey and 3 or 4 for colour in any order.
    /// Returns None if the buffer is smaller than the sizes say.
    pub fn picture(&mut self, captured_ms: u64, pixels: &[u8], width: usize, height: usize, stride: usize, channels: usize) -> Option<View> {
        let fits = matches!(channels, 1 | 3 | 4) && width >= 32 && height >= 32 && stride >= width.checked_mul(channels)?;
        if !fits || pixels.len() < stride.checked_mul(height - 1)?.checked_add(width * channels)? {
            return None;
        }
        let (mut columns, mut rows) = (vec![0f32; COLUMNS], vec![0f32; ROWS]);
        let (mut sum, mut squares) = (0f64, 0f64);
        // Two samples for every column and row are enough, no matter how big the picture is.
        let (across, down) = (COLUMNS * 2, ROWS * 2);
        let places: Vec<usize> = (0..across).map(|x| (2 * x + 1) * width / (2 * across) * channels).collect();
        for y in 0..down {
            let line = &pixels[(2 * y + 1) * height / (2 * down) * stride..];
            let mut row = 0f32;
            for (x, p) in places.iter().enumerate() {
                let v = if channels == 1 { line[*p] as f32 } else { (line[*p] as f32 + 2.0 * line[p + 1] as f32 + line[p + 2] as f32) * 0.25 };
                columns[x / 2] += v;
                row += v;
                squares += (v * v) as f64;
            }
            rows[y / 2] += row;
            sum += row as f64;
        }
        let n = (across * down) as f64;
        let light = sum / n;
        columns.iter_mut().for_each(|v| *v /= (2 * down) as f32 * 255.0);
        rows.iter_mut().for_each(|v| *v /= (2 * across) as f32 * 255.0);
        let mut view = View { light: (light / 255.0) as f32, contrast: ((squares / n - light * light).max(0.0).sqrt() / 255.0) as f32, ..View::default() };
        if let Some((t, c, r)) = &self.last
            && let dt @ 1..=500 = captured_ms.saturating_sub(*t)
            && let (Some(x), Some(y)) = (shift(c, &columns), shift(r, &rows))
        {
            let seconds = dt as f32 * 0.001;
            view.shift = [x / COLUMNS as f32 / seconds, y / ROWS as f32 / seconds];
            view.known = 1;
        }
        self.last = Some((captured_ms, columns, rows));
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with irregular patches, seen from a place that can be moved.
    fn scene(dx: f32, dy: f32) -> Vec<u8> {
        let (w, h) = (320, 240);
        let mut out = vec![0; w * h];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 - dx, y as f32 - dy);
                let s = (u * 0.043).sin() + (u * 0.117 + 1.0).sin() * 0.7 + (v * 0.061).cos() + (v * 0.137 + 2.0).sin() * 0.6 + ((u + v) * 0.021).sin();
                out[y * w + x] = (120.0 + 24.0 * s) as u8;
            }
        }
        out
    }

    #[test]
    fn a_turning_camera() {
        for (dx, dy) in [(0.0, 0.0), (6.0, 0.0), (-13.0, 4.0), (2.5, -7.0), (40.0, 0.0)] {
            let mut s = Sight::default();
            assert_eq!(s.picture(1000, &scene(0.0, 0.0), 320, 240, 320, 1).unwrap().known, 0, "nothing to compare with yet");
            let v = s.picture(1100, &scene(dx, dy), 320, 240, 320, 1).unwrap();
            assert_eq!(v.known, 1);
            assert!((v.shift[0] * 0.1 * 320.0 - dx).abs() < 0.8 && (v.shift[1] * 0.1 * 240.0 - dy).abs() < 0.8, "{dx} {dy}: {v:?}");
            assert!(!v.blind());
        }
    }

    #[test]
    fn colour_and_grey_see_the_same() {
        let grey = scene(3.0, 1.0);
        let colour: Vec<u8> = grey.iter().flat_map(|v| [*v; 3]).collect();
        let a = Sight::default().picture(1, &grey, 320, 240, 320, 1).unwrap();
        let b = Sight::default().picture(1, &colour, 320, 240, 960, 3).unwrap();
        assert!((a.light - b.light).abs() < 1e-4 && (a.contrast - b.contrast).abs() < 1e-4);
    }

    #[test]
    fn covered_lens_gaps_and_wrong_sizes() {
        let mut s = Sight::default();
        assert!(s.picture(1, &vec![4; 320 * 240], 320, 240, 320, 1).unwrap().blind(), "dark");
        assert!(s.picture(40, &vec![140; 320 * 240], 320, 240, 320, 1).unwrap().blind(), "one grey surface");
        let v = s.picture(80, &scene(0.0, 0.0), 320, 240, 320, 1).unwrap();
        assert_eq!((v.known, v.blind()), (0, false), "a grey surface has nothing to compare with");
        assert_eq!(s.picture(2000, &scene(0.0, 0.0), 320, 240, 320, 1).unwrap().known, 0, "too long ago");
        assert!(s.picture(2001, &[0; 100], 320, 240, 320, 1).is_none());
        assert!(s.picture(2001, &scene(0.0, 0.0), 320, 240, 100, 1).is_none());
        assert!(s.picture(2001, &scene(0.0, 0.0), 320, 240, 320, 2).is_none());
    }
}
