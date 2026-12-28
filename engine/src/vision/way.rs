//! What stands in the way, how far away is it, and does it come closer?
//!
//! The input is a picture with a distance instead of a colour at every point. Whether it comes from a model that
//! looks at one camera or from a sensor does not matter. Distances from one camera have no scale that can be trusted,
//! but they show the street, and the camera is carried at a known height above it. So the street gives the scale and
//! tells where up is. Everything between knee and head in a strip as wide as a body is in the way, whether somebody has
//! a name for it or not. Without a street there is no answer, and that is not the same as a free way.

use std::collections::VecDeque;
use std::ops::Range;

/// Half of the strip that a body needs, in metres.
const HALF: f32 = 0.35;
/// What is lower than this is left to the cane. Far away the street itself is not measured better.
pub const LOW: f32 = 0.25;
const LOW_FAR: f32 = 0.03;
const HIGH: f32 = 1.9;
/// Steps of six percent for the distance begin here. What is nearer belongs to the first one.
const FROM: f32 = 0.4;
const REACH: f32 = 12.0;
const STEP: f32 = 0.058;
const BINS: usize = 59;
/// How many steps belong to one thing.
const DEEP: usize = 3;
/// Sensors measure nothing at glass, at something black or closer than they can. If that is more than this part of the view
/// of the next two metres, then nobody knows what is there.
const BLIND: f32 = 1.0 / 3.0;
const NEXT: f32 = 2.0;
/// A thing shows at least so many square metres. Less is noise at the edges of other things.
const AREA: f32 = 0.03;
/// How long the street is remembered when something hides it. Nobody turns a camera on the chest upside down in that time.
const HOLD_MS: u64 = 3000;
/// The part of the lower picture that has to show the street, and the part that is enough if it lies where it was before.
const SHOWN: f32 = 0.3;
const SHOWN_AGAIN: f32 = 0.1;
/// If more than this part of the view of the near street goes through it, then it is not there. The camera looks at a house
/// or into the sky, or the street ends at stairs.
const THROUGH: f32 = 0.3;
/// The street seems as far below the camera as always, up to this factor. Otherwise it is a wall.
const ALIKE: f32 = 1.5;
/// And as far as in the last picture, up to this one.
const SAME: f32 = 1.25;
/// The scale is the middle of the values in this time.
const SCALE_MS: u64 = 3000;
/// The time for a speed. Slow computers look back longer.
const WINDOW_MS: u64 = 1200;
const LONGEST_MS: u64 = 2500;
/// How much a distance differs from one picture to the next, as a part of it. Measured on recorded walks: 0.02 to 0.05.
const NOISE: f32 = 0.045;
const LOST_MS: u64 = 700;
const TRIES: usize = 120;

/// Something in the way.
#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub id: u64,
    pub metres: f32,
    /// How fast it comes closer in metres per second, 0 if that is not certain.
    pub speed: f32,
    /// The least that this speed can be if the measurement is off as much as usual.
    pub certain: f32,
    /// It certainly keeps its distance or goes away.
    pub steady: bool,
    /// Pictures in which it was there, and for how many milliseconds.
    pub count: usize,
    pub since: u64,
    /// Its middle in the picture, from 0 to 1.
    pub x: f32,
    pub y: f32,
    bins: (usize, usize),
}

/// The street in camera coordinates: y = a x + b z + c with x to the right, y down and z ahead.
#[derive(Clone, Copy, Debug)]
struct Street {
    a: f32,
    b: f32,
    c: f32,
}

impl Street {
    fn length(&self) -> f32 {
        (1.0 + self.a * self.a + self.b * self.b).sqrt()
    }
    fn height(&self) -> f32 {
        self.c / self.length()
    }
}

/// The distances of one thing or box in the last pictures.
pub(crate) struct Past {
    pub(crate) id: u64,
    pub(crate) samples: VecDeque<(u64, f32)>,
}

impl Past {
    pub(crate) fn add(&mut self, t: u64, metres: f32) {
        if self.samples.len() == 60 {
            self.samples.pop_front();
        }
        self.samples.push_back((t, metres));
    }
}

pub struct Way {
    focal: f32,
    aspect: f32,
    /// Height of the camera above the street in metres, and what it usually seems to be in the distances, 0 if unknown.
    camera: f32,
    usual: f32,
    street: Option<(u64, Street)>,
    heights: VecDeque<(u64, f32)>,
    pasts: Vec<Past>,
    next: u64,
    things: Vec<Thing>,
    time: Option<u64>,
    known: bool,
    hidden: bool,
    /// The step of every point in the way, and its share of the picture for `share`.
    bins: Vec<u8>,
    size: (usize, usize),
    depth: Vec<f32>,
    scale: f32,
}

/// Finds the street among points in the lower part of the picture. The last one is tried first, and it needs less to be believed.
/// `below` is how far below the camera it can be.
fn find(points: &[[f32; 3]], last: Option<Street>, below: Range<f32>) -> Option<(Street, f32)> {
    if points.len() < 120 {
        return None;
    }
    let mut random = 1u32; // the same picture always gives the same street
    let mut any = || {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        points[(random >> 8) as usize % points.len()]
    };
    let likely = |s: &Street| s.height() > 0.4 && below.contains(&s.height());
    let off = |s: &Street, p: &[f32; 3]| (s.a * p[0] + s.b * p[2] + s.c - p[1]).abs() / p[2].max(2.0);
    let mut best = (0f32, None);
    for i in 0..=TRIES {
        let s = if i == 0 {
            let Some(s) = last else { continue };
            s
        } else {
            let (p, q, r) = (any(), any(), any());
            let (x1, y1, z1, x2, y2, z2) = (q[0] - p[0], q[1] - p[1], q[2] - p[2], r[0] - p[0], r[1] - p[1], r[2] - p[2]);
            let d = x1 * z2 - x2 * z1;
            if d.abs() < 1e-3 {
                continue;
            }
            let (a, b) = ((y1 * z2 - y2 * z1) / d, (x1 * y2 - x2 * y1) / d);
            Street { a, b, c: p[1] - a * p[0] - b * p[2] }
        };
        if s.a.abs() > 0.25 || s.b.abs() > 0.65 || !likely(&s) {
            continue;
        }
        let score: f32 = points.iter().map(|p| match off(&s, p) { e if e < 0.012 => 1.3, e if e < 0.03 => 0.3, _ => 0.0 }).sum();
        if score > best.0 {
            best = (score, Some(s));
        }
    }
    // Least squares through everything that lies on it.
    let first = best.1?;
    let (mut m, mut v, mut n) = ([[0f64; 3]; 3], [0f64; 3], 0usize);
    for p in points.iter().filter(|p| off(&first, p) < 0.02) {
        let row = [p[0] as f64, p[2] as f64, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            v[i] += row[i] * p[1] as f64;
        }
        n += 1;
    }
    let shown = n as f32 / points.len() as f32;
    if shown < SHOWN_AGAIN || n < 60 {
        return None;
    }
    let det = |m: &[[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let whole = det(&m);
    let part = |k: usize| {
        let mut c = m;
        (0..3).for_each(|i| c[i][k] = v[i]);
        (det(&c) / whole) as f32
    };
    let s = Street { a: part(0), b: part(1), c: part(2) };
    let before = last.is_some_and(|l| (l.a - s.a).abs() < 0.07 && (l.b - s.b).abs() < 0.09 && (1.0 / SAME..SAME).contains(&(s.height() / l.height())));
    (whole.abs() > 1e-9 && likely(&s) && s.a.abs() < 0.3 && s.b.abs() < 0.7 && (shown >= SHOWN || before)).then_some((s, shown))
}

fn median(values: impl Iterator<Item = f32>) -> f32 {
    let mut v: Vec<f32> = values.collect();
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f32::NAN)
}

/// Distance now, speed (negative comes closer) and the uncertainty of the speed, from a straight line through the last second.
pub(crate) fn motion(samples: &VecDeque<(u64, f32)>) -> Option<(f32, f32, f32)> {
    let now = samples.back()?.0;
    let from = samples.len() - samples.iter().rev().enumerate().take_while(|(i, s)| now - s.0 <= WINDOW_MS || *i < 3 && now - s.0 <= LONGEST_MS).count();
    let points = samples.iter().skip(from).map(|s| (-((now - s.0) as f32) * 0.001, s.1));
    let n = points.len() as f32;
    if points.clone().next()?.0 > -0.25 {
        return None;
    }
    let (mt, md) = (points.clone().map(|p| p.0).sum::<f32>() / n, points.clone().map(|p| p.1).sum::<f32>() / n);
    let tt: f32 = points.clone().map(|p| (p.0 - mt).powi(2)).sum();
    let slope = points.clone().map(|p| (p.0 - mt) * (p.1 - md)).sum::<f32>() / tt;
    let rest: f32 = points.map(|p| (p.1 - md - slope * (p.0 - mt)).powi(2)).sum();
    // A few points can lie on a line by accident, so the usual noise counts too.
    let noise = (rest / (n - 2.0).max(1.0)).sqrt().max(NOISE * md);
    Some((md - slope * mt, slope, noise / tt.sqrt()))
}

impl Way {
    /// `street` is what the distances say about a level street one picture height below the horizon, 0 if nobody knows.
    pub fn new(focal: f32, aspect: f32, camera: f32, street: f32) -> Way {
        Way { focal, aspect, camera, usual: street * aspect / focal, street: None, heights: VecDeque::new(), pasts: vec![], next: 1, things: vec![], time: None, known: false, hidden: false, bins: vec![], size: (0, 0), depth: vec![], scale: f32::NAN }
    }

    pub fn reset(&mut self) {
        *self = Way::new(self.focal, self.aspect, self.camera, self.usual * self.focal / self.aspect);
    }

    /// When the last picture was taken and whether it showed the street.
    pub fn state(&self) -> (Option<u64>, bool) {
        (self.time, self.known)
    }

    /// Has something just hidden the street for so long that nobody knows the distances any more?
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// Everything in the way in the last picture, the nearest first.
    pub fn things(&self) -> &[Thing] {
        &self.things
    }

    /// Takes the distances of the next picture, line by line. They are about metres: all of them may be up to three times too
    /// near or ten times too far, because the street gives the exact scale. 0 and what is not a number were not measured, and
    /// infinite is farther away than a sensor can see. False if the sizes do not fit.
    pub fn picture(&mut self, t: u64, depth: &[f32], width: usize, height: usize) -> bool {
        if width < 32 || height < 32 || width.checked_mul(height) != Some(depth.len()) || self.time.is_some_and(|l| t <= l) {
            return false;
        }
        // Every second point is enough and four times faster.
        let step = if width.min(height) >= 200 { 2 } else { 1 };
        let (w, h) = (width.div_ceil(step), height.div_ceil(step));
        self.depth.clear();
        self.depth.extend((0..height).step_by(step).flat_map(|y| depth[y * width..][..width].iter().step_by(step)));
        let gap = self.time.map_or(0, |l| t - l);
        (self.size, self.time) = ((w, h), Some(t));
        let across: Vec<f32> = (0..w).map(|x| ((x as f32 + 0.5) / w as f32 - 0.5) / self.focal).collect();
        let down: Vec<f32> = (0..h).map(|y| ((y as f32 + 0.5) / h as f32 - 0.5) * self.aspect / self.focal).collect();
        self.look_down(t, &across, &down);
        self.things.clear();
        let Some((_, street)) = self.street.filter(|_| self.known) else { return true };
        let found = self.look_ahead(street, &across, &down);
        self.known = found.is_some();
        if let Some(mut found) = found {
            self.follow(t, gap, &mut found);
            self.things = found;
        }
        true
    }

    /// Finds the street and with it the scale.
    fn look_down(&mut self, t: u64, across: &[f32], down: &[f32]) {
        let (w, h) = self.size;
        let (left, top) = (w / 10, h * 55 / 100);
        let every = (((w - 2 * left) * (h - top)) as f32 / 900.0).sqrt().max(1.0) as usize;
        let mut points = Vec::with_capacity(1600);
        for y in (top..h).step_by(every) {
            for x in (left..w - left).step_by(every) {
                let z = self.depth[y * w + x];
                if z > 1.0 && z < 25.0 {
                    points.push([across[x] * z, down[y] * z, z]);
                }
            }
        }
        let newest = self.heights.back().map_or(t, |v| v.0);
        self.heights.retain(|v| newest - v.0 <= SCALE_MS && (t - v.0 <= SCALE_MS + HOLD_MS || self.known));
        let last = self.street.filter(|s| t - s.0 <= HOLD_MS).map(|s| s.1);
        // Without the usual distance the last seconds have to do, if there was a street. What is level and nearer than that is
        // the bonnet of a car or a table. Distances from one camera differ too much for this, but not those of a sensor.
        let below = if self.usual > 0.0 { self.usual / ALIKE..self.usual * ALIKE } else { (self.height() / SAME).max(0.0)..f32::MAX };
        if let Some((s, shown)) = find(&points, last, below).filter(|f| self.through(&f.0, across, down) <= THROUGH) {
            // A small piece says that the street is still there, but not exactly enough where.
            let s = match last {
                Some(last) if shown < SHOWN => last,
                _ => {
                    self.heights.push_back((t, s.height()));
                    s
                }
            };
            self.street = Some((t, s));
        }
        // Either the view goes through where the street was, or something is in front of it.
        let there = !self.heights.is_empty() && self.street.is_some_and(|s| self.through(&s.1, across, down) <= THROUGH);
        let known = there && self.street.is_some_and(|s| t - s.0 <= HOLD_MS);
        self.hidden = self.known && there && !known;
        self.known = known;
        if self.known {
            self.scale = self.camera / self.height();
        }
    }

    /// How far below the camera the street was in the last seconds. Not a number if there was none.
    fn height(&self) -> f32 {
        median(self.heights.iter().map(|v| v.1))
    }

    /// Nobody can look through a street. Which part of the rays that should end on it nearby go on behind it?
    fn through(&self, s: &Street, across: &[f32], down: &[f32]) -> f32 {
        let (w, h) = self.size;
        let (mut all, mut behind) = (0u32, 0u32);
        for y in (h / 2..h).step_by(3) {
            for x in (w / 10..w - w / 10).step_by(3) {
                // Six times as far away as the camera is high, that is about eight metres.
                let steep = down[y] - s.a * across[x] - s.b;
                if steep > 0.17 {
                    all += 1;
                    behind += (self.depth[y * w + x] * steep > 1.3 * s.c) as u32;
                }
            }
        }
        behind as f32 / all.max(1) as f32
    }

    /// Collects what stands in the strip ahead, at most four things. None if too much of it was not measured.
    fn look_ahead(&mut self, street: Street, across: &[f32], down: &[f32]) -> Option<Vec<Thing>> {
        let (w, h) = self.size;
        let (l, s) = (street.length(), self.scale);
        // The camera may be tilted. Up is up from the street, ahead is where the camera looks, along the street.
        let up = [street.a / l, -1.0 / l, street.b / l];
        let along = (1.0 - up[2] * up[2]).sqrt();
        let ahead = [-up[2] * up[0] / along, -up[2] * up[1] / along, along];
        let right = [ahead[1] * up[2] - ahead[2] * up[1], ahead[2] * up[0] - ahead[0] * up[2], ahead[0] * up[1] - ahead[1] * up[0]];
        let bottom = street.height() * s;
        let point = s * s * (across[1] - across[0]) * (down[1] - down[0]);
        let mut sums = [[0f32; 4]; BINS + DEEP]; // square metres, and with them logarithm of the distance, x and y
        self.bins.clear();
        self.bins.resize(w * h, u8::MAX);
        let (mut view, mut blind) = (0u32, 0u32);
        for (y, &v) in down.iter().enumerate().take(h) {
            for (x, &u) in across.iter().enumerate().take(w) {
                let z = self.depth[y * w + x];
                let part = |d: &[f32; 3]| d[0] * u + d[1] * v + d[2];
                let (side, front) = (part(&right), part(&ahead));
                let measured = z > 0.0; // false for what is not a number as well
                if side.abs() * NEXT < HALF * front && (LOW..HIGH).contains(&(part(&up) / front * NEXT + bottom)) {
                    view += 1;
                    blind += u32::from(!measured);
                }
                if !measured || side.abs() * z * s >= HALF {
                    continue;
                }
                let (far, tall) = (front * z * s, part(&up) * z * s + bottom);
                if !(f32::EPSILON..REACH).contains(&far) || tall > HIGH || tall < LOW + LOW_FAR * (far - 3.0).max(0.0) {
                    continue;
                }
                let bin = (((far / FROM).ln().max(0.0) / STEP) as usize).min(BINS - 1);
                let area = z * z * point;
                self.bins[y * w + x] = bin as u8;
                for (sum, v) in sums[bin].iter_mut().zip([1.0, far.ln(), x as f32, y as f32]) {
                    *sum += v * area;
                }
            }
        }
        if blind as f32 > BLIND * view as f32 {
            return None;
        }
        let mut found: Vec<Thing> = vec![];
        let mut k = 0;
        while k < BINS && found.len() < 4 {
            let mut sum = [0f32; 4];
            sums[k..k + DEEP].iter().for_each(|b| (0..4).for_each(|i| sum[i] += b[i]));
            if sum[0] < AREA || sums[k][0] < 0.1 * AREA {
                k += 1;
                continue;
            }
            found.push(Thing { id: 0, metres: (sum[1] / sum[0]).exp(), speed: 0.0, certain: 0.0, steady: false, count: 1, since: 0, x: (sum[2] / sum[0] + 0.5) / w as f32, y: (sum[3] / sum[0] + 0.5) / h as f32, bins: (k, k + DEEP) });
            k += DEEP;
        }
        Some(found)
    }

    /// Finds out which of the things were there before, and how fast they come closer.
    fn follow(&mut self, t: u64, gap: u64, found: &mut [Thing]) {
        // Slow computers take fewer pictures. But after a long pause something else may stand there.
        let lost = LOST_MS.max((gap * 5 / 2).min(LONGEST_MS));
        self.pasts.retain(|p| p.samples.back().is_some_and(|s| t - s.0 <= lost));
        let mut pairs = vec![];
        for (i, p) in self.pasts.iter().enumerate() {
            let (last, d) = *p.samples.back().unwrap();
            let dt = (t - last) as f32 * 0.001;
            let slope = motion(&p.samples).map(|m| m.1.clamp(-10.0, 3.0));
            let expected = d + slope.unwrap_or(0.0) * dt;
            // Without a known speed it may be somebody who runs towards the camera.
            let (nearer, farther) = slope.map_or((4.0, 1.5), |_| (1.5, 1.5));
            let room = 0.25 + 0.08 * d;
            for (j, f) in found.iter().enumerate() {
                let e = if f.metres < expected { (expected - f.metres) / (room + nearer * dt) } else { (f.metres - expected) / (room + farther * dt) };
                if e <= 1.0 {
                    pairs.push((e, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![];
        for (_, i, j) in pairs {
            if !used.contains(&i) && found[j].id == 0 {
                used.push(i);
                found[j].id = self.pasts[i].id;
            }
        }
        for f in found {
            if f.id == 0 {
                f.id = self.next;
                self.next += 1;
                self.pasts.push(Past { id: f.id, samples: VecDeque::new() });
            }
            let past = self.pasts.iter_mut().find(|p| p.id == f.id).unwrap();
            past.add(t, f.metres);
            (f.count, f.since) = (past.samples.len(), t - past.samples[0].0);
            if let Some((now, slope, unsure)) = motion(&past.samples) {
                if slope < -0.3 && -slope > 2.0 * unsure {
                    (f.metres, f.speed, f.certain) = (now.max(0.1), -slope, -slope - 2.0 * unsure);
                }
                f.steady = -slope + 1.5 * unsure < 0.6;
            }
        }
    }

    /// The part of a thing that lies in a box, from 0 to 1.
    pub fn share(&self, thing: &Thing, xyxy: [f32; 4]) -> f32 {
        let (w, h) = self.size;
        let edge = |v: f32, n: usize| ((v * n as f32).round().max(0.0) as usize).min(n);
        let (x, y) = (edge(xyxy[0], w)..edge(xyxy[2], w), edge(xyxy[1], h)..edge(xyxy[3], h));
        let (mut inside, mut all) = (0u32, 0u32);
        for (i, b) in self.bins.iter().enumerate() {
            if (thing.bins.0..thing.bins.1).contains(&(*b as usize)) {
                all += 1;
                inside += u32::from(x.contains(&(i % w)) && y.contains(&(i / w)));
            }
        }
        if all > 0 { inside as f32 / all as f32 } else { 0.0 }
    }

    /// How far away is what fills the middle of this box, in metres? Not a number without a street, or if that was not
    /// measured or is farther than a sensor can see.
    pub fn distance(&self, xyxy: [f32; 4]) -> f32 {
        let (w, h) = self.size;
        if !self.known || w == 0 {
            return f32::NAN;
        }
        let part = |a: f32, b: f32, from: f32, to: f32, n: usize| {
            let (a, b) = (a + (b - a) * from, a + (b - a) * to);
            let first = ((a * n as f32) as usize).min(n - 1);
            first..((b * n as f32).ceil() as usize).clamp(first + 1, n)
        };
        let (xs, ys) = (part(xyxy[0], xyxy[2], 0.25, 0.75, w), part(xyxy[1], xyxy[3], 0.2, 0.7, h));
        let mut v: Vec<f32> = ys.step_by(2).flat_map(|y| xs.clone().step_by(2).map(move |x| (x, y))).map(|(x, y)| self.depth[y * w + x]).filter(|z| *z > 0.0).collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() * 35 / 100).filter(|z| z.is_finite()).map_or(f32::NAN, |z| z * self.scale)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const FOCAL: f32 = 0.785; // 65 degrees
    pub(crate) const ASPECT: f32 = 0.75;
    pub(crate) const SIZE: (usize, usize) = (112, 84);
    /// Right, up and ahead in metres, from and to.
    pub(crate) type Block = [(f32, f32); 3];

    /// Distances in a small world: a street and some blocks on it, seen from 1.4 metres by a camera that looks a little
    /// down and is not quite level. The unit is wrong on purpose, as with every model that has only one camera.
    pub(crate) fn world(blocks: &[Block], unit: f32) -> Vec<f32> {
        turned(blocks, unit, 0.12)
    }

    pub(crate) fn turned(blocks: &[Block], unit: f32, pitch: f32) -> Vec<f32> {
        let ((w, h), roll) = (SIZE, 0.04f32);
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (((x as f32 + 0.5) / w as f32 - 0.5) / FOCAL, ((y as f32 + 0.5) / h as f32 - 0.5) * ASPECT / FOCAL);
                let (u, v) = (u * roll.cos() - v * roll.sin(), u * roll.sin() + v * roll.cos());
                let ray = [u, -v * pitch.cos() - pitch.sin(), pitch.cos() - v * pitch.sin()];
                let street = if ray[1] < 0.0 { -1.4 / ray[1] } else { f32::MAX };
                let nearest = blocks.iter().filter_map(|b| {
                    let (mut near, mut far) = (0.01f32, f32::MAX);
                    for i in 0..3 {
                        let from = if i == 1 { 1.4 } else { 0.0 };
                        let (a, b) = ((b[i].0 - from) / ray[i], (b[i].1 - from) / ray[i]);
                        (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
                    }
                    (near < far).then_some(near)
                });
                out.push(nearest.fold(street, f32::min).min(60.0) * unit);
            }
        }
        out
    }

    fn body(metres: f32) -> Block {
        [(-0.25, 0.25), (0.0, 1.75), (metres, metres + 0.3)]
    }

    pub(crate) fn post(metres: f32) -> Block {
        [(-0.05, 0.05), (0.0, 2.5), (metres, metres + 0.1)]
    }

    /// The box around a block, as a perfect detector would draw it.
    pub(crate) fn seen(block: Block) -> [f32; 4] {
        let ((w, h), alone, street) = (SIZE, world(&[block], 1.0), world(&[], 1.0));
        let mut b = [1f32, 1.0, 0.0, 0.0];
        for i in (0..w * h).filter(|i| alone[*i] != street[*i]) {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0 / w as f32), b[3].max(y + 1.0 / h as f32)];
        }
        b
    }

    fn way() -> Way {
        Way::new(FOCAL, ASPECT, 1.4, 0.0)
    }

    #[test]
    fn what_is_in_the_way_and_what_is_not() {
        let across = |low: f32, high: f32| [(-2.0, 2.0), (low, high), (3.0, 3.1)];
        for (what, blocks, metres) in [
            ("a post", vec![post(3.0)], 3.0),
            ("a post in front of a wall", vec![post(2.0), [(-9.0, 9.0), (0.0, 5.0), (4.0, 5.0)]], 2.0),
            ("a branch at the height of the head", vec![across(1.5, 1.65)], 3.0),
            ("an empty street", vec![], f32::NAN),
            ("something beside", vec![[(0.6, 1.2), (0.0, 2.0), (2.0, 4.0)]], f32::NAN),
            ("a kerb", vec![across(0.0, 0.12)], f32::NAN),
            ("a sign above the head", vec![across(2.1, 2.6)], f32::NAN),
        ] {
            for unit in [0.5, 2.2] {
                let mut w = way();
                assert!(w.picture(1000, &world(&blocks, unit), SIZE.0, SIZE.1), "{what}");
                assert!(w.state().1, "{what}: the street is visible");
                let found = w.things().first().map_or(f32::NAN, |t| t.metres);
                assert!(found.is_nan() && metres.is_nan() || (found - metres).abs() <= 0.07 * metres, "{what}: {found} and not {metres}");
            }
        }
    }

    #[test]
    fn a_wall_is_no_street() {
        let house = |metres: f32| [(-30.0, 30.0), (0.0, 30.0), (metres, metres + 9.0)];
        let known = |w: &mut Way, t: u64, depth: &[f32]| {
            w.picture(t, depth, SIZE.0, SIZE.1);
            w.state().1
        };
        // The camera looks up at a house, over the edge of a platform, or into the sky. What it saw before does not help.
        let street = world(&[], 1.0);
        let edge: Vec<f32> = street.iter().map(|z| if *z > 3.0 { z * 1.6 } else { *z }).collect();
        for (what, depth) in [("a house", turned(&[house(8.0)], 1.0, -0.45)), ("the end of a platform", edge), ("the sky", vec![60.0; SIZE.0 * SIZE.1])] {
            let mut w = Way::new(FOCAL, ASPECT, 1.4, 1.4 * FOCAL / ASPECT);
            assert!(known(&mut w, 1000, &street) && !known(&mut w, 1100, &depth), "{what}");
            assert!(w.things().is_empty() && known(&mut w, 1200, &street), "{what}");
        }
        // Somebody who stands in front of the street is no reason to forget it.
        let mut w = way();
        assert!(known(&mut w, 1000, &street) && known(&mut w, 1100, &world(&[[(-3.0, 3.0), (0.0, 3.0), (1.5, 1.8)]], 1.0)));
        // Whoever knows how far below the street usually seems to be is not fooled by a wall or by water far below.
        let usual = 2.1 * 1.4 * FOCAL / ASPECT;
        let mut w = Way::new(FOCAL, ASPECT, 1.4, usual);
        assert!(known(&mut w, 1000, &world(&[], 2.1)) && known(&mut w, 1100, &world(&[], 2.8)));
        for unit in [0.7, 8.0] {
            let mut w = Way::new(FOCAL, ASPECT, 1.4, usual);
            assert!(!known(&mut w, 1000, &world(&[], unit)));
            w.reset();
            assert!(!known(&mut w, 1000, &world(&[], unit)) && known(&mut w, 1100, &world(&[], 2.1)));
        }
    }

    #[test]
    fn how_fast_something_comes_closer() {
        for (fps, noise) in [(3, 0.0), (6, 0.03), (12, 0.03)] {
            let mut w = way();
            let (mut t, mut speeds) = (0u64, vec![]);
            loop {
                t += 1000 / fps;
                let metres = 6.0 - 1.3 * t as f32 * 0.001;
                if metres < 1.5 {
                    break;
                }
                // The unit of a model differs a little from picture to picture.
                let unit = 2.1 * (1.0 + noise * ((t * 7919 % 13) as f32 / 6.0 - 1.0));
                w.picture(t, &world(&[post(metres)], unit), SIZE.0, SIZE.1);
                let post = w.things()[0];
                assert!((post.metres - metres).abs() < 0.12 * metres, "{fps} a second: {} and not {metres}", post.metres);
                if metres < 4.0 {
                    speeds.push(post.speed);
                }
            }
            assert!(speeds.iter().all(|s| (0.8..1.8).contains(s)), "{fps} a second: {speeds:?}");
        }
    }

    #[test]
    fn somebody_who_walks_ahead_is_no_danger() {
        let mut w = way();
        for i in 1..60u64 {
            let unit = 2.1 * (1.0 + 0.03 * ((i * 7919 % 13) as f32 / 6.0 - 1.0));
            w.picture(i * 100, &world(&[[(-0.25, 0.25), (0.0, 1.75), (3.0, 3.3)]], unit), SIZE.0, SIZE.1);
            assert!(w.things()[0].speed < 0.5, "{:?}", w.things()[0]);
        }
        assert!(w.things()[0].steady);
    }

    #[test]
    fn a_hidden_street_is_remembered_but_not_forever() {
        let mut w = way();
        let wall = world(&[[(-9.0, 9.0), (0.0, 9.0), (0.9, 1.0)]], 2.0);
        w.picture(1, &wall, SIZE.0, SIZE.1);
        assert!(!w.state().1 && w.things().is_empty(), "without a street there is no scale");
        w.picture(100, &world(&[], 2.0), SIZE.0, SIZE.1);
        for t in [500, 2900] {
            w.picture(t, &wall, SIZE.0, SIZE.1);
            assert!(w.state().1 && (w.things()[0].metres - 0.9).abs() < 0.1, "{:?}", w.things());
        }
        w.picture(6000, &wall, SIZE.0, SIZE.1);
        assert!(!w.state().1 && w.things().is_empty());
        assert!(w.distance([0.4, 0.4, 0.6, 0.6]).is_nan());
    }

    #[test]
    fn a_bonnet_is_no_street() {
        // Somebody walks to a parked car. In the end its bonnet is the only level thing in the picture.
        let (mut w, mut hidden) = (way(), 0);
        for i in 0..120u64 {
            let metres = 6.0 - 0.05 * i as f32;
            if metres < 1.0 {
                break;
            }
            let car: [Block; 2] = [[(-0.9, 0.9), (0.0, 1.0), (metres, metres + 1.2)], [(-0.9, 0.9), (0.0, 1.5), (metres + 1.2, metres + 3.6)]];
            let depth = turned(&car, 1.0 + 0.02 * ((i * 7919 % 13) as f32 / 6.0 - 1.0), -0.02);
            assert!(w.picture(1000 + i * 83, &depth, SIZE.0, SIZE.1) && w.state().1);
            hidden += u32::from(w.street.unwrap().0 < 1000 + i * 83);
            assert!((w.things()[0].metres - metres).abs() < 0.15 * metres, "{} and not {metres}", w.things()[0].metres);
        }
        assert!(hidden > 5, "the street is not visible in the end");
        // Whoever begins at a table finds the street as soon as it is there.
        let table = vec![[(-3.0, 3.0), (0.0, 0.75), (0.5, 6.0)]];
        let mut w = way();
        (0..9u64).for_each(|i| assert!(w.picture(1000 + i * 100, &world(&table, 1.0), SIZE.0, SIZE.1)));
        (0..40u64).for_each(|i| assert!(w.picture(2000 + i * 100, &world(&[body(3.0)], 1.0), SIZE.0, SIZE.1)));
        assert!(w.state().1 && (w.things()[0].metres - 3.0).abs() < 0.2, "{:?}", w.things());
    }

    #[test]
    fn what_was_not_measured_is_not_free() {
        let known = |blocks: &[Block], hole: f32, value: f32| {
            let mut w = way();
            assert!(w.picture(1000, &world(&[], 1.0), SIZE.0, SIZE.1) && w.state().1);
            // Nothing is measured in the middle of the picture, for example because a glass door is there.
            let mut d = world(blocks, 1.0);
            for (i, v) in d.iter_mut().enumerate() {
                let x = (i % SIZE.0) as f32 / SIZE.0 as f32 - 0.5;
                *v = if x.abs() < 0.5 * hole { value } else { *v };
            }
            assert!(w.picture(1100, &d, SIZE.0, SIZE.1));
            w.state().1.then(|| w.things().first().map_or(f32::NAN, |t| t.metres))
        };
        for value in [0.0, f32::NAN, -1.0] {
            assert!(known(&[], 0.7, value).is_none() && known(&[], 0.12, value).is_none(), "{value}: as wide as somebody");
            assert!((known(&[body(3.0)], 0.03, value).unwrap() - 3.0).abs() < 0.2, "{value}: a small hole");
        }
        // Whoever knows that nothing is there says so.
        assert!(known(&[], 0.12, f32::INFINITY).unwrap().is_nan());
        // The distance of a box comes from the points that were measured.
        for (value, every, metres) in [(0.0, 2, 3.0), (-1.0, 2, 3.0), (f32::NAN, 2, 3.0), (0.0, 1, f32::NAN), (f32::INFINITY, 1, f32::NAN)] {
            let (mut w, b) = (way(), seen(body(3.0)));
            let mut d = world(&[body(3.0)], 1.0);
            for (i, v) in d.iter_mut().enumerate() {
                let (x, y) = (i % SIZE.0, i / SIZE.0);
                let inside = (b[0]..b[2]).contains(&(x as f32 / SIZE.0 as f32)) && (b[1]..b[3]).contains(&(y as f32 / SIZE.1 as f32));
                *v = if inside && (x / 2 + y / 2) % every == 0 { value } else { *v };
            }
            assert!(w.picture(1000, &world(&[], 1.0), SIZE.0, SIZE.1) && w.picture(1100, &d, SIZE.0, SIZE.1));
            w.known = true; // this is about the box, whatever the way says
            let found = w.distance(b);
            assert!(found.is_nan() && metres.is_nan() || (found - metres).abs() <= 0.2, "{value} at every {every}: {found}");
        }
        // Something very close is close, and not nothing.
        let wall = |metres: f32| [(-9.0, 9.0), (0.0, 9.0), (metres, metres + 0.1)];
        for metres in [0.2, 0.38, 0.45] {
            assert!((known(&[wall(metres)], 0.0, 0.0).unwrap() - metres).abs() < 0.05, "{metres}");
        }
    }

    #[test]
    fn after_a_long_pause_it_is_something_else() {
        for (pause, same) in [(1000, true), (5000, false)] {
            let (mut w, there) = (way(), world(&[post(3.0)], 2.0));
            (0..12u64).for_each(|i| assert!(w.picture(1000 + i * 83, &there, SIZE.0, SIZE.1)));
            let before = w.things()[0].id;
            w.picture(1913 + pause, &there, SIZE.0, SIZE.1);
            assert_eq!(w.things()[0].id == before, same, "after {pause} ms");
        }
    }

    #[test]
    fn broken_distances() {
        let mut w = way();
        let mut d = world(&[post(3.0)], 1.0);
        for (i, v) in d.iter_mut().enumerate() {
            match i % 7 {
                0 => *v = f32::NAN,
                1 => *v = -1.0,
                2 => *v = f32::INFINITY,
                _ => (),
            }
        }
        assert!(w.picture(5, &d, SIZE.0, SIZE.1));
        assert!((w.things()[0].metres - 3.0).abs() < 0.3);
        assert!(!w.picture(5, &d, SIZE.0, SIZE.1), "not newer");
        assert!(!w.picture(6, &d, SIZE.0, SIZE.1 + 1) && !w.picture(6, &d[..100], 10, 10) && !w.picture(6, &[], usize::MAX, 2));
        assert!(w.picture(7, &vec![f32::NAN; SIZE.0 * SIZE.1], SIZE.0, SIZE.1));
        assert!(w.things().is_empty());
    }
}
