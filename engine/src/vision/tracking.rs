//! Short-lived associations in image space. A camera host supplies detections.
//! No predicted or expired box is emitted as a current observation.

pub const MAX_BOXES: usize = 64;
pub const MAX_AGE_MS: u64 = 150;
const KEEP_MS: u64 = 250;
/// Older pictures say nothing about now, no matter how slow the computer is.
const LONGEST_MS: u64 = 1500;

/// The detector must use the same class IDs and normalized coordinate system across frames.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Detection {
    pub class_id: u32,
    pub confidence: f32,
    pub xyxy: [f32; 4],
}
impl Detection {
    fn valid(self) -> bool {
        let [x, y, r, b] = self.xyxy;
        (0.0..=1.0).contains(&self.confidence)
            && x >= 0.0
            && y >= 0.0
            && r <= 1.0
            && b <= 1.0
            && x < r
            && y < b
    }
    fn center(self) -> [f32; 2] {
        let [x, y, r, b] = self.xyxy;
        [(x + r) * 0.5, (y + b) * 0.5]
    }
}

/// Velocity is in image widths and heights per second. A new ID has no velocity estimate.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Track {
    pub id: u64,
    pub observation: Detection,
    pub velocity: [f32; 2],
    pub observations: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Stale,
    Future,
    OutOfOrder,
    Invalid,
}
#[derive(Clone, Copy)]
struct History {
    t: u64,
    track: Track,
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let h = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = w * h;
    let area = |v: [f32; 4]| (v[2] - v[0]) * (v[3] - v[1]);
    inter / (area(a) + area(b) - inter).max(f32::EPSILON)
}

struct Pair {
    score: f32,
    old: usize,
    new: usize,
}
/// Reuse one tracker per stream. Allocations are bounded and reused between updates.
pub struct Tracker {
    history: Vec<History>,
    next: Vec<History>,
    output: Vec<Track>,
    candidates: Vec<Pair>,
    last: Option<u64>,
    next_id: u64,
    max_age: u64,
    keep: u64,
}
impl Default for Tracker {
    fn default() -> Self {
        Self {
            history: Vec::with_capacity(MAX_BOXES),
            next: Vec::with_capacity(MAX_BOXES),
            output: Vec::with_capacity(MAX_BOXES),
            candidates: Vec::with_capacity(MAX_BOXES * MAX_BOXES),
            last: None,
            next_id: 1,
            max_age: MAX_AGE_MS,
            keep: KEEP_MS,
        }
    }
}
impl Tracker {
    /// For computers that need longer than 150 ms for a picture. A thing keeps its number if it is seen again
    /// within three pictures. Whoever raises this must tell the user that warnings come later.
    pub fn pace(&mut self, ms_per_frame: u64) {
        self.max_age = (ms_per_frame * 2).clamp(MAX_AGE_MS, LONGEST_MS);
        self.keep = (ms_per_frame * 3).clamp(KEEP_MS, LONGEST_MS);
    }
    /// Discard associations after a camera switch or clock reset. IDs stay unique.
    pub fn reset(&mut self) {
        self.last = None;
        self.history.clear();
        self.output.clear();
    }
    pub fn update(
        &mut self,
        now_ms: u64,
        captured_ms: u64,
        input: &[Detection],
    ) -> Result<&[Track], FrameError> {
        let age = now_ms.checked_sub(captured_ms).ok_or(FrameError::Future)?;
        if age > self.max_age {
            return Err(FrameError::Stale);
        }
        if self.last.is_some_and(|last| last >= captured_ms) {
            return Err(FrameError::OutOfOrder);
        }
        if input.len() > MAX_BOXES || input.iter().any(|d| !d.valid()) {
            return Err(FrameError::Invalid);
        }
        self.last = Some(captured_ms);
        self.history.retain(|p| captured_ms - p.t <= self.keep);
        self.candidates.clear();
        for (i, p) in self.history.iter().enumerate() {
            let dt = (captured_ms - p.t) as f32 * 0.001;
            let [vx, vy] = p.track.velocity;
            let prev = p.track.observation;
            let [x, y, r, b] = prev.xyxy;
            let predicted = [x + dt * vx, y + dt * vy, r + dt * vx, b + dt * vy];
            for (j, &det) in input.iter().enumerate() {
                if det.confidence < 0.5 || det.class_id != prev.class_id {
                    continue;
                }
                let score = overlap(predicted, det.xyxy).max(0.8 * overlap(prev.xyxy, det.xyxy));
                if score >= 0.3 {
                    self.candidates.push(Pair {
                        score,
                        old: i,
                        new: j,
                    })
                }
            }
        }
        // Resolve competing matches globally, then break ties deterministically.
        self.candidates.sort_unstable_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.old.cmp(&b.old))
                .then_with(|| a.new.cmp(&b.new))
        });
        let mut used = [false; MAX_BOXES];
        let mut assignment = [None; MAX_BOXES];
        for p in &self.candidates {
            if !used[p.old] && assignment[p.new].is_none() {
                used[p.old] = true;
                assignment[p.new] = Some(p.old);
            }
        }
        self.output.clear();
        self.next.clear();
        for (j, &det) in input.iter().enumerate() {
            if det.confidence < 0.5 {
                continue;
            }
            let track = if let Some(i) = assignment[j] {
                let p = self.history[i];
                let dt = (captured_ms - p.t) as f32 * 0.001;
                let old = p.track.observation.center();
                let new = det.center();
                let velocity = std::array::from_fn(|k| {
                    let v = (new[k] - old[k]) / dt;
                    if p.track.observations == 1 {
                        v
                    } else {
                        0.6 * v + 0.4 * p.track.velocity[k]
                    }
                });
                Track {
                    id: p.track.id,
                    observation: det,
                    velocity,
                    observations: p.track.observations.saturating_add(1),
                }
            } else {
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                Track {
                    id,
                    observation: det,
                    observations: 1,
                    velocity: [0.; 2],
                }
            };
            self.output.push(track);
            self.next.push(History {
                track,
                t: captured_ms,
            });
        }
        for (i, &old) in self.history.iter().enumerate() {
            if self.next.len() == MAX_BOXES {
                break;
            }
            if !used[i] {
                self.next.push(old)
            }
        }
        std::mem::swap(&mut self.history, &mut self.next);
        Ok(&self.output)
    }
}

/// Feed measured capture-to-result age into the controller. A host may select the nearest
/// supported detector width. The controller never assumes an accelerator is present.
pub struct Profile {
    level: usize,
    max: usize,
    limit_ms: f32,
    window: [u64; 20],
    count: usize,
    good: u8,
}
impl Profile {
    pub fn new(fps: u32, ram_mib: u64) -> Result<Self, FrameError> {
        if !(1..=120).contains(&fps) {
            return Err(FrameError::Invalid);
        }
        let max = match ram_mib {
            0..=255 => 0,
            256..=1023 => 1,
            _ => 2,
        };
        Ok(Self {
            level: max.min(1),
            max,
            limit_ms: 1000. / fps as f32,
            window: [0; 20],
            count: 0,
            good: 0,
        })
    }
    pub fn width(&self) -> u32 {
        [320, 512, 640][self.level]
    }
    pub fn observe(&mut self, age_ms: u64) {
        self.window[self.count] = age_ms;
        self.count += 1;
        if self.count < self.window.len() {
            return;
        }
        self.count = 0;
        self.window.sort_unstable();
        let p95 = self.window[18] as f32;
        if p95 > self.limit_ms {
            self.level = self.level.saturating_sub(1);
            self.good = 0;
        } else if p95 < self.limit_ms * 0.65 {
            self.good += 1;
            if self.good == 3 {
                self.level = (self.level + 1).min(self.max);
                self.good = 0
            }
        } else {
            self.good = 0
        }
    }
}

/// Submit the newest frame and discard a replaced one before queuing more inference.
/// Share behind a short mutex and release the lock before running the detector.
pub struct LatestFrame<T> {
    newest: Option<u64>,
    pending: Option<(u64, T)>,
}
impl<T> Default for LatestFrame<T> {
    fn default() -> Self {
        Self {
            newest: None,
            pending: None,
        }
    }
}
impl<T> LatestFrame<T> {
    pub fn submit(&mut self, now: u64, captured: u64, frame: T) -> Result<(), FrameError> {
        if captured > now {
            return Err(FrameError::Future);
        }
        if now - captured > MAX_AGE_MS {
            return Err(FrameError::Stale);
        }
        if self.newest.is_some_and(|t| captured <= t) {
            return Err(FrameError::OutOfOrder);
        }
        self.newest = Some(captured);
        self.pending = Some((captured, frame));
        Ok(())
    }
    pub fn take(&mut self, now: u64) -> Option<(u64, T)> {
        self.pending
            .take()
            .filter(|(ts, _)| now.checked_sub(*ts).is_some_and(|age| age <= MAX_AGE_MS))
    }
}
