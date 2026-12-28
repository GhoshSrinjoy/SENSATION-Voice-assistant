//! Brings a camera picture into the form that a detector wants: another size, one colour after the other, numbers
//! instead of bytes. Every source pixel counts when a picture gets smaller, because a thin post must not fall
//! between two samples.

/// For every place in the result the first source pixel and the weights from there on.
#[derive(Default)]
struct Axis {
    from: usize,
    to: usize,
    first: Vec<usize>,
    weights: Vec<f32>,
    taps: usize,
}

impl Axis {
    fn fit(&mut self, from: usize, to: usize) {
        if (self.from, self.to) == (from, to) {
            return;
        }
        let scale = from as f32 / to as f32;
        let reach = scale.max(1.0);
        let taps = ((2.0 * reach).ceil() as usize + 1).min(from);
        *self = Axis { from, to, first: Vec::with_capacity(to), weights: vec![0.0; to * taps], taps };
        for i in 0..to {
            let middle = (i as f32 + 0.5) * scale;
            let first = ((middle - reach).round().max(0.0) as usize).min(from - taps);
            let w = &mut self.weights[i * taps..(i + 1) * taps];
            for (k, w) in w.iter_mut().enumerate() {
                *w = (1.0 - ((first + k) as f32 + 0.5 - middle).abs() / reach).max(0.0);
            }
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|w| *w /= sum);
            self.first.push(first);
        }
    }
}

/// A picture in memory. `channels` is 1 for grey, 3 or 4 for colour. `stride` is the number of bytes from line to line.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub channels: usize,
    /// Blue comes first, as in OpenCV.
    pub bgr: bool,
}

impl Picture<'_> {
    /// Can it be a picture at all, and is the buffer as big as the sizes say?
    pub fn valid(&self) -> bool {
        let side = 2..=16_384;
        matches!(self.channels, 1 | 3 | 4)
            && side.contains(&self.width)
            && side.contains(&self.height)
            && self.stride >= self.width * self.channels
            && self.stride <= 1 << 20
            && self.pixels.len() >= self.stride * (self.height - 1) + self.width * self.channels
    }
}

/// Keeps its tables between pictures of the same size.
#[derive(Default)]
pub struct Prepare {
    x: Axis,
    y: Axis,
}

impl Prepare {
    /// Fills `out` with red, green and blue of `width` times `height` numbers each: (value / 255 - mean) / spread.
    /// Returns false if the sizes do not fit together.
    pub fn picture(&mut self, p: Picture, width: usize, height: usize, mean: [f32; 3], spread: [f32; 3], out: &mut [f32]) -> bool {
        let side = 2..=4096;
        let ok = p.valid() && side.contains(&width) && side.contains(&height) && out.len() == 3 * width * height && spread.iter().all(|s| *s > 0.0);
        if !ok {
            return false;
        }
        self.x.fit(p.width, width);
        self.y.fit(p.height, height);
        let (red, rest) = out.split_at_mut(width * height);
        let (green, blue) = rest.split_at_mut(width * height);
        // Two halves on two threads. More would take the processor away from the detector.
        let half = if p.width * p.height > 200_000 { height / 2 } else { height };
        let (x, y) = (&self.x, &self.y);
        let (r, g, b) = (red.split_at_mut(half * width), green.split_at_mut(half * width), blue.split_at_mut(half * width));
        std::thread::scope(|s| {
            if half < height {
                s.spawn(move || lines(p, x, y, half..height, mean, spread, [r.1, g.1, b.1]));
            }
            lines(p, x, y, 0..half, mean, spread, [r.0, g.0, b.0]);
        });
        true
    }
}

fn lines(p: Picture, x: &Axis, y: &Axis, part: std::ops::Range<usize>, mean: [f32; 3], spread: [f32; 3], out: [&mut [f32]; 3]) {
    // Four numbers per pixel, because processors add four at once.
    let mut row = vec![0f32; p.width * 4];
    let scale = spread.map(|s| 1.0 / (255.0 * s));
    let shift: [f32; 3] = std::array::from_fn(|c| mean[c] / spread[c]);
    let [red, green, blue] = out;
    for (n, i) in part.enumerate() {
        row.fill(0.0);
        for (k, w) in y.weights[i * y.taps..(i + 1) * y.taps].iter().enumerate().filter(|w| *w.1 > 0.0) {
            let from = (y.first[i] + k) * p.stride;
            let line = &p.pixels[from..from + p.width * p.channels];
            match p.channels {
                1 => row.chunks_exact_mut(4).zip(line).for_each(|(r, v)| r.iter_mut().for_each(|r| *r += w * *v as f32)),
                3 => row.chunks_exact_mut(4).zip(line.chunks_exact(3)).for_each(|(r, v)| {
                    r[0] += w * v[0] as f32;
                    r[1] += w * v[1] as f32;
                    r[2] += w * v[2] as f32;
                }),
                _ => row.iter_mut().zip(line).for_each(|(r, v)| *r += w * *v as f32),
            }
        }
        let at = n * x.to..(n + 1) * x.to;
        let (red, green, blue) = (&mut red[at.clone()], &mut green[at.clone()], &mut blue[at]);
        for j in 0..x.to {
            let mut sum = [0f32; 4];
            let taps = &row[x.first[j] * 4..(x.first[j] + x.taps) * 4];
            for (v, w) in taps.chunks_exact(4).zip(&x.weights[j * x.taps..(j + 1) * x.taps]) {
                for c in 0..4 {
                    sum[c] += w * v[c];
                }
            }
            let (r, b) = if p.bgr { (sum[2], sum[0]) } else { (sum[0], sum[2]) };
            red[j] = r * scale[0] - shift[0];
            green[j] = sum[1] * scale[1] - shift[1];
            blue[j] = b * scale[2] - shift[2];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: ([f32; 3], [f32; 3]) = ([0.0; 3], [1.0; 3]);

    #[test]
    fn same_size_is_a_copy_and_colours_go_to_their_place() {
        let pixels: Vec<u8> = (0..4 * 3 * 3).map(|i| (i * 7) as u8).collect();
        let p = Picture { pixels: &pixels, width: 4, height: 3, stride: 12, channels: 3, bgr: false };
        let mut out = vec![0.0; 36];
        assert!(Prepare::default().picture(p, 4, 3, PLAIN.0, PLAIN.1, &mut out));
        let mut turned = vec![0.0; 36];
        assert!(Prepare::default().picture(Picture { bgr: true, ..p }, 4, 3, PLAIN.0, PLAIN.1, &mut turned));
        for i in 0..12 {
            for c in 0..3 {
                assert!((out[c * 12 + i] * 255.0 - pixels[i * 3 + c] as f32).abs() < 1e-3);
                assert_eq!(out[c * 12 + i], turned[(2 - c) * 12 + i]);
            }
        }
    }

    #[test]
    fn nothing_is_lost_when_a_picture_gets_smaller() {
        // One bright column out of 640. Taking every fourth column would miss it.
        let (w, h) = (640, 480);
        let mut pixels = vec![0u8; w * h];
        (0..h).for_each(|y| pixels[y * w + 321] = 255);
        let mut out = vec![0.0; 3 * 160 * 160];
        assert!(Prepare::default().picture(Picture { pixels: &pixels, width: w, height: h, stride: w, channels: 1, bgr: false }, 160, 160, PLAIN.0, PLAIN.1, &mut out));
        for line in out[..160 * 160].chunks(160) {
            assert!((line.iter().sum::<f32>() - 0.25).abs() < 0.002, "a quarter of the brightness in a quarter of the width");
        }
    }

    #[test]
    fn numbers_that_the_model_expects_and_bad_sizes() {
        let pixels = vec![128u8; 40 * 30 * 4];
        let p = Picture { pixels: &pixels, width: 40, height: 30, stride: 160, channels: 4, bgr: false };
        let mut out = vec![0.0; 3 * 56 * 70];
        let mut prepare = Prepare::default();
        assert!(prepare.picture(p, 56, 70, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225], &mut out));
        assert!((out[0] - (128.0 / 255.0 - 0.485) / 0.229).abs() < 1e-4 && (out[2 * 56 * 70] - (128.0 / 255.0 - 0.406) / 0.225).abs() < 1e-4);
        assert!(!prepare.picture(p, 56, 71, PLAIN.0, PLAIN.1, &mut out));
        assert!(!prepare.picture(Picture { stride: 100, ..p }, 56, 70, PLAIN.0, PLAIN.1, &mut out));
        assert!(!prepare.picture(Picture { height: 31, ..p }, 56, 70, PLAIN.0, PLAIN.1, &mut out));
        assert!(!prepare.picture(Picture { channels: 2, ..p }, 56, 70, PLAIN.0, PLAIN.1, &mut out));
    }
}
