//! From the numbers of the two models to things: which boxes count, and how big a picture the models want.

use crate::vision::things::thing;
use crate::vision::tracking::{Detection, MAX_BOXES};

/// Reads the output of a detector like DETR, RT-DETR or D-FINE: one line of scores and one box for every guess.
pub struct Finder {
    pub names: Vec<String>,
    /// A sports car and a car are the same thing for somebody who walks, so they get the same number.
    same: Vec<u32>,
    /// A score of 0.5 is 0 before the logistic function. Comparing there saves the function for 100,000 numbers.
    floors: Vec<f32>,
}

impl Finder {
    /// `minimum` is how sure it has to be, and `limits` says for which classes that is not enough, such as `Pole` with 0.65.
    pub fn new(names: Vec<String>, minimum: f32, limits: &[(String, f32)]) -> Finder {
        let meant: Vec<String> = names.iter().map(|n| thing(n).name).collect();
        let same = meant.iter().map(|n| meant.iter().position(|m| m == n).unwrap_or(0) as u32).collect();
        let least = |n: &String| limits.iter().filter(|l| l.0 == *n).map(|l| l.1).fold(minimum, f32::max).min(0.99);
        let floors = names.iter().map(least).map(|p| (p / (1.0 - p)).ln()).collect();
        Finder { names, same, floors }
    }

    /// The boxes in `logits` (a line of scores for every guess) and `boxes` (its middle, width and height from 0 to 1).
    /// No boxes mean that nothing was recognized. It never means that the way is free.
    pub fn find(&self, logits: &[f32], boxes: &[f32]) -> Vec<Detection> {
        let kinds = self.names.len();
        let mut best: Vec<(f32, usize, usize)> = vec![];
        for (i, line) in logits.chunks_exact(kinds.max(1)).enumerate() {
            let mut top: Option<(f32, usize)> = None;
            for (k, v) in line.iter().enumerate() {
                if *v > self.floors[k] && top.is_none_or(|t| *v > t.0) {
                    top = Some((*v, k));
                }
            }
            best.extend(top.map(|(v, k)| (v, k, i)));
        }
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<Detection> = vec![];
        for (v, k, i) in best.into_iter().take(128) {
            let Some(&[x, y, w, h]) = boxes.get(4 * i..4 * i + 4) else { continue };
            let corner = |v: f32| v.clamp(0.0, 1.0);
            let b = [corner(x - w / 2.0), corner(y - h / 2.0), corner(x + w / 2.0), corner(y + h / 2.0)];
            // The same thing with two names, such as car and van, is said once. The surer name wins.
            if b[2] > b[0] && b[3] > b[1] && !out.iter().any(|o| overlap(b, o.xyxy) > 0.8) {
                out.push(Detection { class_id: self.same[k], confidence: (1.0 / (1.0 + (-v).exp())).min(1.0), xyxy: b });
            }
        }
        out.truncate(MAX_BOXES);
        out
    }
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (w, h) = (a[2].min(b[2]) - a[0].max(b[0]), a[3].min(b[3]) - a[1].max(b[1]));
    let area = |c: [f32; 4]| (c[2] - c[0]) * (c[3] - c[1]);
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (area(a) + area(b) - w * h) }
}

/// The colours as the model for distances has learned them: what to take away and what to divide by.
pub const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
pub const SPREAD: [f32; 3] = [0.229, 0.224, 0.225];
/// Points on the short side of a picture for the model for distances. Fewer are faster, but then they are often wrong by a third.
pub const SHORT: usize = 252;
/// What that model says about a level street one picture height below the horizon. It does not know the lens, so this is
/// nearly the same for all of them: 3.6 to 4.3 on walks in seven towns with seven forms and sizes of the picture.
pub const STREET: f32 = 4.1;

/// Height and width for the model for distances: nearly the form of the picture, in steps of 14 points.
pub fn distance_size(width: usize, height: usize) -> (usize, usize) {
    let long = |a: usize, b: usize| ((SHORT as f64 * (a as f64 / b as f64) / 14.0).round_ties_even() as usize).clamp(18, 56) * 14;
    if width >= height { (SHORT, long(width, height)) } else { (long(height, width), SHORT) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_from_scores() {
        let names = ["Car", "Sports Car", "Person", "Pole"].map(String::from).to_vec();
        let f = Finder::new(names, 0.5, &[("Pole".into(), 0.65)]);
        let logits = [
            [0.2, 1.0, -3.0, -3.0], // a car, by the name of its first class
            [0.9, -3.0, -3.0, -3.0], // the same box again
            [-3.0, -3.0, 2.0, -3.0],
            [-3.0, -3.0, -3.0, 0.5], // 62 percent are not enough for a pole
            [-0.1, -3.0, -3.0, -3.0],
        ];
        let boxes = [[0.5, 0.5, 0.2, 0.2], [0.5, 0.5, 0.21, 0.2], [0.05, 0.5, 0.2, 0.4], [0.8, 0.5, 0.1, 0.5], [0.3, 0.5, 0.1, 0.1]];
        let out = f.find(logits.as_flattened(), boxes.as_flattened());
        assert_eq!(out.iter().map(|o| o.class_id).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(out[0].xyxy[0], 0.0, "it ends at the edge of the picture");
        assert!((out[1].confidence - 0.731).abs() < 1e-3);
        assert!(f.find(&[], &[]).is_empty());
    }

    #[test]
    fn sizes_for_distances() {
        assert_eq!([distance_size(640, 480), distance_size(1280, 720), distance_size(720, 1280), distance_size(500, 400), distance_size(4000, 100)], [(252, 336), (252, 448), (448, 252), (252, 308), (252, 784)]);
    }
}
