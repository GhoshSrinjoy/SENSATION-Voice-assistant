//! What the camera sees, in the few words that somebody needs who walks without seeing.
//!
//! Boxes with steady numbers go in, short sentences come out. How fast a box grows gives the time until contact
//! without knowing how big or how far away something is. The way it moves aside while it grows gives by how much
//! it will miss. One camera is wrong often enough: this never says that a way is free or that somebody can cross.

use crate::Track;
use std::collections::{HashMap, VecDeque};

/// What a class of the detector means for somebody who walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Group {
    /// Only named when somebody asks, but still a warning if it comes close.
    Quiet = 0,
    /// Stands in the way.
    Obstacle = 1,
    /// People and animals.
    Person = 2,
    Vehicle = 3,
    /// Doors, steps, crossings, traffic lights: worth knowing when they appear.
    Landmark = 4,
    /// Shoes, hats and other things that people wear. Only said when somebody looks for them.
    Worn = 5,
}

impl Group {
    pub fn from_number(n: u32) -> Option<Group> {
        [Group::Quiet, Group::Obstacle, Group::Person, Group::Vehicle, Group::Landmark, Group::Worn].get(n as usize).copied()
    }
}

#[derive(Clone, Debug)]
pub struct Class {
    pub name: String,
    pub group: Group,
    /// Usual size in metres. 0 if it differs too much to say anything about the distance.
    pub width: f32,
    pub height: f32,
}

/// One thing in the newest picture.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Seen {
    pub id: u64,
    pub class_id: u32,
    /// 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near.
    pub level: u32,
    /// Direction of its middle, 0 is straight ahead and negative is left.
    pub degrees: f32,
    /// Estimated from the usual size. Not a number if that is unknown or a part is outside of the picture.
    pub metres: f32,
    /// Seconds until contact if everything goes on like this. Not a number unless it certainly comes closer.
    pub seconds: f32,
    /// How far to the right of the camera it will pass then, in metres, or in widths of the thing if its size is unknown.
    pub aside: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Say {
    /// As in `Seen`. A higher level may interrupt the sentence of a lower one.
    pub level: u32,
    pub text: String,
}

/// Contact is near: enough time to hear a word and to stop.
const NEAR: f32 = 2.2;
const SOON: f32 = 4.5;
/// Growth is measured over this time, or longer if the pictures come slowly.
const WINDOW_MS: u64 = 900;
const LONGEST_MS: u64 = 2500;
const SAMPLES: usize = 40;

/// One observation. The sizes are not a number if the border of the picture cuts them off.
#[derive(Clone, Copy)]
struct Sample {
    t: u64,
    /// Middle in picture widths, with the turning of the camera taken out.
    x: f32,
    width: f32,
    height: f32,
}

struct Past {
    id: u64,
    samples: VecDeque<Sample>,
}

struct Said {
    id: u64,
    class_id: u32,
    side: i32,
    level: u32,
    t: u64,
}

pub struct Scene {
    classes: HashMap<u32, Class>,
    /// Focal length in picture widths.
    focal: f32,
    /// Height of the picture divided by its width.
    aspect: f32,
    pasts: Vec<Past>,
    seen: Vec<Seen>,
    boxes: Vec<[f32; 4]>,
    /// How far the picture has moved to the right since the start because the camera turned.
    pan: f32,
    last: Option<u64>,
    said: Vec<Said>,
    spoke: Option<u64>,
    wanted: Option<(u32, Option<i32>, u64)>,
}

/// A straight line through points: its value at zero, its slope and how uncertain the slope is.
fn line(points: impl Iterator<Item = (f32, f32)> + Clone) -> Option<(f32, f32, f32)> {
    let (mut n, mut st, mut sy) = (0f32, 0f32, 0f32);
    let (mut first, mut last) = (f32::MAX, f32::MIN);
    for (t, y) in points.clone() {
        n += 1.0;
        st += t;
        sy += y;
        first = first.min(t);
        last = last.max(t);
    }
    if n < 5.0 || last - first < 0.25 {
        return None;
    }
    let (mt, my) = (st / n, sy / n);
    let (mut tt, mut ty) = (0f32, 0f32);
    for (t, y) in points.clone() {
        tt += (t - mt) * (t - mt);
        ty += (t - mt) * (y - my);
    }
    let slope = ty / tt;
    let rest: f32 = points.map(|(t, y)| (y - my - slope * (t - mt)).powi(2)).sum();
    Some((my - slope * mt, slope, (rest / (n - 2.0) / tt).sqrt()))
}

/// -2 left, -1 slightly left, 0 ahead, 1 slightly right, 2 right.
fn side(degrees: f32) -> i32 {
    match degrees.abs() {
        d if d < 9.0 => 0,
        d if d < 22.0 => degrees.signum() as i32,
        _ => 2 * degrees.signum() as i32,
    }
}

fn side_words(s: i32) -> &'static str {
    ["on the left", "slightly left", "ahead", "slightly right", "on the right"][(s.clamp(-2, 2) + 2) as usize]
}

fn plural(name: &str) -> String {
    let ends = |all: &[&str]| all.iter().any(|e| name.ends_with(e));
    if let Some(start) = name.strip_suffix("person") {
        format!("{start}people")
    } else if name.ends_with('s') && !ends(&["bus", "ss"]) {
        name.into() // stairs, scissors, glasses
    } else if ends(&["s", "x", "ch", "sh"]) {
        format!("{name}es")
    } else if name.ends_with('y') && !ends(&["ay", "ey", "oy", "uy"]) {
        format!("{}ies", &name[..name.len() - 1])
    } else {
        format!("{name}s")
    }
}

pub(crate) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Nobody needs centimetres from an estimate.
fn about(metres: f32) -> String {
    match metres {
        m if m.is_nan() => String::new(),
        m if m < 1.5 => ", about 1 meter".into(),
        m if m < 10.0 => format!(", about {} meters", m.round()),
        m if m < 40.0 => format!(", about {} meters", (m / 5.0).round() * 5.0),
        _ => ", far away".into(),
    }
}

impl Scene {
    /// `view_degrees` is what the camera sees from left to right, `aspect` the height of the picture divided by its width.
    pub fn new(view_degrees: f32, aspect: f32) -> Option<Scene> {
        let ok = (20.0..=150.0).contains(&view_degrees) && (0.2..=4.0).contains(&aspect);
        ok.then(|| Scene {
            classes: HashMap::new(),
            focal: 0.5 / (view_degrees.to_radians() * 0.5).tan(),
            aspect,
            pasts: vec![],
            seen: vec![],
            boxes: vec![],
            pan: 0.0,
            last: None,
            said: vec![],
            spoke: None,
            wanted: None,
        })
    }

    pub fn class(&mut self, class_id: u32, class: Class) {
        self.classes.insert(class_id, class);
    }

    /// After a change of the camera or the clock.
    pub fn reset(&mut self) {
        self.pasts.clear();
        self.seen.clear();
        self.boxes.clear();
        self.said.clear();
        (self.last, self.spoke) = (None, None);
    }

    /// Tells where this class is until it is given up with None.
    pub fn look_for(&mut self, class_id: Option<u32>) {
        self.wanted = class_id.map(|c| (c, None, 0));
    }

    /// Takes the tracks of the newest picture. `shift` is how fast the picture moves to the right because the camera
    /// turns, in picture widths per second, from `Sight` or from a gyroscope; 0 if that is unknown.
    pub fn update(&mut self, now_ms: u64, captured_ms: u64, tracks: &[Track], shift: f32) -> &[Seen] {
        if let Some(l) = self.last
            && captured_ms > l
            && shift.is_finite()
        {
            self.pan += shift * ((captured_ms - l) as f32 * 0.001).min(0.5);
        }
        self.last = Some(captured_ms);
        self.pasts.retain(|p| p.samples.back().is_some_and(|s| captured_ms.saturating_sub(s.t) < 600));
        self.seen.clear();
        self.boxes.clear();
        let age = now_ms.saturating_sub(captured_ms) as f32 * 0.001;
        for t in tracks {
            let b = t.observation.xyxy;
            let (left, top, right, bottom) = (b[0] < 0.01, b[1] < 0.01, b[2] > 0.99, b[3] > 0.99);
            let whole = |cut: bool, v: f32| if cut { f32::NAN } else { v };
            let middle = (b[0] + b[2]) * 0.5;
            let now = Sample { t: captured_ms, x: whole(left || right, middle - self.pan), width: whole(left || right, b[2] - b[0]), height: whole(top || bottom, (b[3] - b[1]) * self.aspect) };
            let i = self.pasts.iter().position(|p| p.id == t.id).unwrap_or_else(|| {
                self.pasts.push(Past { id: t.id, samples: VecDeque::with_capacity(SAMPLES) });
                self.pasts.len() - 1
            });
            let past = &mut self.pasts[i].samples;
            if past.len() == SAMPLES {
                past.pop_front();
            }
            past.push_back(now);
            let class = self.classes.get(&t.observation.class_id);
            let mut s = judge(past, class, self.focal, middle);
            // Not a number must stay so: max() alone would turn "unknown" into "now".
            if s.seconds > 0.0 {
                s.seconds = (s.seconds - age).max(0.0);
            }
            s.id = t.id;
            s.class_id = t.observation.class_id;
            s.level = level(&s, class, b, t.observations);
            self.seen.push(s);
            self.boxes.push(b);
        }
        &self.seen
    }

    pub fn seen(&self) -> &[Seen] {
        &self.seen
    }

    fn name(&self, class_id: u32) -> &str {
        self.classes.get(&class_id).map_or("something", |c| &c.name)
    }

    fn group(&self, class_id: u32) -> Group {
        self.classes.get(&class_id).map_or(Group::Quiet, |c| c.group)
    }

    /// The one sentence that is worth saying now, if there is one. `speaking` holds back everything that can wait.
    pub fn say(&mut self, now_ms: u64, speaking: bool) -> Option<Say> {
        self.said.retain(|s| now_ms.saturating_sub(s.t) < 30_000);
        let ago = |t: u64| now_ms.saturating_sub(t);
        let quiet = self.spoke.is_none_or(|t| ago(t) > 2500) && !speaking;
        // What somebody asked for comes before everything except a warning.
        let urgent = self.seen.iter().any(|s| s.level == 3);
        if let Some((class_id, last, t)) = self.wanted
            && !urgent
            && !speaking
        {
            let best = self.seen.iter().filter(|s| s.class_id == class_id).min_by(|a, b| a.degrees.abs().total_cmp(&b.degrees.abs()));
            let where_to = best.map(|s| side(s.degrees));
            let changed = where_to != last && ago(t) > 700;
            if where_to.is_some() && (changed || ago(t) > 4000) || where_to.is_none() && last.is_some() && ago(t) > 1500 {
                self.wanted = Some((class_id, where_to, now_ms));
                self.spoke = Some(now_ms);
                let text = match best {
                    Some(s) => format!("{} {}{}.", capital(self.name(class_id)), side_words(side(s.degrees)), about(s.metres)),
                    None => format!("I do not see the {} any more.", self.name(class_id)),
                };
                return Some(Say { level: 1, text });
            }
        }
        let mut order: Vec<Seen> = self.seen.iter().copied().filter(|s| s.level > 0).collect();
        order.sort_by(|a, b| b.level.cmp(&a.level).then(a.seconds.total_cmp(&b.seconds)).then(a.metres.total_cmp(&b.metres)));
        for s in order {
            let k = side(s.degrees);
            let again = |level: u32, wait: u64| self.said.iter().any(|x| x.id == s.id && x.level >= level && ago(x.t) < wait);
            let words = capital(self.name(s.class_id));
            let text = match s.level {
                3 if !again(3, 1800) => format!("Careful, {} {}!", self.name(s.class_id), side_words(k)),
                2 if !again(2, 6000) && !again(3, 3000) => match self.group(s.class_id) {
                    Group::Person | Group::Vehicle => format!("{words} coming, {}{}.", side_words(k), about(s.metres)),
                    _ => format!("{words} {}{}.", side_words(k), about(s.metres)),
                },
                1 if quiet && !again(1, 30_000) => {
                    // The same kind of thing in the same direction is one message.
                    if self.said.iter().any(|x| x.class_id == s.class_id && x.side == k && ago(x.t) < 8000) {
                        continue;
                    }
                    let same = self.seen.iter().filter(|o| o.level > 0 && o.class_id == s.class_id && side(o.degrees) == k).count();
                    let who = if same > 1 { format!("{same} {}", plural(self.name(s.class_id))) } else { words };
                    format!("{who} {}{}.", side_words(k), about(s.metres))
                }
                _ => continue,
            };
            // Everything that this sentence covers counts as said.
            let covered: Vec<(u64, u32)> = self.seen.iter().filter(|o| o.id == s.id || s.level == 1 && o.class_id == s.class_id && side(o.degrees) == k).map(|o| (o.id, o.class_id)).collect();
            self.said.extend(covered.into_iter().map(|(id, class_id)| Said { id, class_id, side: k, level: s.level, t: now_ms }));
            self.spoke = Some(now_ms);
            return Some(Say { level: s.level, text });
        }
        None
    }

    /// "What is in front of me?" Everything in the newest picture, the nearest first.
    pub fn describe(&self) -> String {
        let wanted = self.wanted.map(|w| w.0);
        // The bottom of a box is a good measure for nearness, even if nobody knows its size.
        let mut order: Vec<usize> = (0..self.seen.len()).filter(|i| self.group(self.seen[*i].class_id) != Group::Worn || wanted == Some(self.seen[*i].class_id)).collect();
        if order.is_empty() {
            return "I recognize nothing. That does not mean that the way is free.".into();
        }
        order.sort_by(|a, b| self.boxes[*b][3].total_cmp(&self.boxes[*a][3]));
        let mut groups: Vec<(u32, i32, usize, f32)> = vec![];
        for i in order {
            let s = self.seen[i];
            let k = side(s.degrees);
            match groups.iter_mut().find(|g| g.0 == s.class_id && g.1 == k) {
                Some(g) => {
                    g.2 += 1;
                    if g.3.is_nan() || s.metres < g.3 {
                        g.3 = s.metres;
                    }
                }
                None => groups.push((s.class_id, k, 1, s.metres)),
            }
        }
        let more = groups.len().saturating_sub(8);
        let mut out: Vec<String> = groups.iter().take(8).map(|g| {
            let name = self.name(g.0);
            let who = if g.2 > 1 { format!("{} {}", g.2, plural(name)) } else { capital(name) };
            format!("{who} {}{}.", side_words(g.1), about(g.3))
        }).collect();
        if more > 0 {
            out.push(format!("And {more} more."));
        }
        out.join(" ")
    }
}

/// Direction, distance and time until contact of one thing from its last observations.
fn judge(past: &VecDeque<Sample>, class: Option<&Class>, focal: f32, middle: f32) -> Seen {
    let now = past[past.len() - 1];
    let degrees = ((middle - 0.5) / focal).atan().to_degrees();
    let size = class.filter(|c| c.height > 0.0 && now.height > 0.0);
    let metres = size.map_or(f32::NAN, |c| focal * c.height / now.height);
    let mut s = Seen { id: 0, class_id: 0, level: 0, degrees, metres, seconds: f32::NAN, aside: f32::NAN };
    // At least six observations, so that slow computers look back longer.
    let from = past.len() - past.iter().rev().enumerate().take_while(|(i, p)| {
        let age = now.t - p.t;
        age <= WINDOW_MS || *i < 6 && age <= LONGEST_MS
    }).count();
    let window = past.iter().skip(from);
    let at = |p: &Sample| -((now.t - p.t) as f32) * 0.001;
    // With a steady speed one divided by the size falls along a straight line and is zero at the contact.
    // The height is steadier than the width, because arms and legs move.
    let growth = |size: fn(&Sample) -> f32| line(window.clone().filter(|p| size(p) > 0.0).map(|p| (at(p), 1.0 / size(p))));
    let certain = |g: &(f32, f32, f32)| g.0 > 0.0 && g.1 < 0.0 && -g.1 > 3.5 * g.2 && -g.1 / g.0 > 0.08;
    let (tall, wide) = (now.height > 0.0, now.width > 0.0);
    let Some((value, slope, _)) = growth(|p| p.height).filter(|_| tall).or_else(|| growth(|p| p.width).filter(|_| wide)).filter(certain) else { return s };
    s.seconds = value / -slope;
    if let Some((_, speed, _)) = line(window.clone().filter(|p| p.x.is_finite()).map(|p| (at(p), p.x))).filter(|_| wide) {
        let widths = speed * s.seconds / now.width;
        s.aside = widths * class.map(|c| c.width).filter(|w| *w > 0.0).unwrap_or(1.0);
    }
    s
}

fn level(s: &Seen, class: Option<&Class>, b: [f32; 4], observations: u32) -> u32 {
    let group = class.map_or(Group::Quiet, |c| c.group);
    if group == Group::Worn {
        return 0;
    }
    let half = class.map(|c| c.width * 0.5).filter(|w| *w > 0.0).unwrap_or(0.5);
    let room = if group == Group::Vehicle { 1.2 } else { 0.45 };
    // Without a known sideways motion the middle of the picture decides.
    let meets = if s.aside.is_nan() { b[0] < 0.6 && b[2] > 0.4 } else { s.aside.abs() < half + room };
    if meets && s.seconds < NEAR {
        return 3;
    }
    if meets && s.seconds < SOON {
        return 2;
    }
    let in_the_way = (s.metres * s.degrees.to_radians().tan()).abs() < half + 0.6;
    match group {
        // Seen once can be a mistake of the detector.
        _ if observations < 3 => 0,
        Group::Landmark => 1,
        Group::Obstacle | Group::Person | Group::Vehicle if in_the_way && s.metres < 6.0 => 1,
        Group::Obstacle | Group::Person | Group::Vehicle if s.metres.is_nan() && b[3] > 0.99 && b[3] - b[1] > 0.5 && b[0] < 0.6 && b[2] > 0.4 => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Detection, Tracker};

    /// Small deterministic noise, as from the edges of real boxes.
    struct Noise(u32);
    impl Noise {
        fn next(&mut self) -> f32 {
            let mut one = || {
                self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (self.0 >> 8) as f32 / (1 << 24) as f32
            };
            one() + one() + one() + one() - 2.0 // standard deviation 0.58
        }
    }

    fn scene() -> Scene {
        let mut s = Scene::new(65.0, 0.75).unwrap();
        let mut class = |id, name: &str, group, width, height| s.class(id, Class { name: name.into(), group, width, height });
        class(0, "person", Group::Person, 0.5, 1.7);
        class(2, "car", Group::Vehicle, 1.8, 1.5);
        class(5, "pole", Group::Obstacle, 0.15, 3.0);
        class(9, "door", Group::Landmark, 0.9, 2.0);
        s
    }

    /// Projects something that moves in a straight line, with a camera at 1.4 metres. Returns every sentence with its time
    /// and the seconds that were left then.
    fn film(class_id: u32, size: (f32, f32), start: (f32, f32), speed: (f32, f32), fps: u64, turn: impl Fn(f32) -> f32, pixel_noise: f32) -> Vec<(f32, u32, String, f32)> {
        let (mut s, mut tracker, mut noise) = (scene(), Tracker::default(), Noise(7));
        let f = s.focal;
        let mut out = vec![];
        let (mut t, mut last) = (1000u64, 0.0);
        loop {
            let time = (t - 1000) as f32 * 0.001;
            let (x, z) = (start.0 + speed.0 * time, start.1 + speed.1 * time);
            if z < 0.7 || time > 12.0 {
                return out;
            }
            let pan = turn(time);
            let mut e = || noise.next() * pixel_noise / 0.58 / 640.0;
            let b = [
                0.5 + f * (x - size.0 / 2.0) / z + pan + e(),
                0.5 + (f * (1.4 - size.1) / z) / 0.75 + e(),
                0.5 + f * (x + size.0 / 2.0) / z + pan + e(),
                0.5 + (f * 1.4 / z) / 0.75 + e(),
            ].map(|v| v.clamp(0.0, 1.0));
            let boxes = if b[2] - b[0] > 0.004 && b[3] - b[1] > 0.01 { vec![Detection { class_id, confidence: 0.9, xyxy: b }] } else { vec![] };
            let tracks = tracker.update(t + 20, t, &boxes).unwrap().to_vec();
            let shift = (pan - last) * fps as f32;
            last = pan;
            s.update(t + 20, t, &tracks, shift);
            if let Some(w) = s.say(t + 20, false) {
                out.push((time, w.level, w.text, z / -speed.1));
            }
            t += 1000 / fps;
        }
    }

    #[test]
    fn somebody_walks_towards_the_camera() {
        for fps in [6, 15, 30] {
            let said = film(0, (0.5, 1.7), (0.0, 14.0), (0.0, -2.6), fps, |_| 0.0, 1.5);
            let soon = said.iter().find(|w| w.1 == 2).expect("an early word");
            let near = said.iter().find(|w| w.1 == 3).expect("a warning");
            assert!(soon.3 > 3.0 && near.3 > 1.6 && near.3 < 2.8, "{fps} fps: {said:?}");
            assert!(near.2.starts_with("Careful, person ahead"), "{said:?}");
        }
    }

    #[test]
    fn a_post_in_the_way_of_a_turning_head() {
        // The head swings by 4 degrees to both sides with every step.
        let swing = |t: f32| 0.055 * (t * 6.0).sin();
        let said = film(5, (0.15, 3.0), (0.0, 7.0), (0.0, -1.3), 15, swing, 1.0);
        let near = said.iter().find(|w| w.1 == 3).expect("a warning");
        assert!(near.3 > 1.2 && near.3 < 2.8, "{said:?}");
    }

    #[test]
    fn nothing_is_urgent_about_things_that_pass_or_stay() {
        // Two metres beside the way, a car on the other side of the road, somebody walking in front at the same speed.
        for (what, class, size, start, speed) in [
            ("beside", 0, (0.5, 1.7), (2.0, 12.0), (0.0, -2.6)),
            ("other lane", 2, (1.8, 1.5), (5.0, 40.0), (0.0, -10.0)),
            ("crossing far away", 2, (4.4, 1.5), (-12.0, 14.0), (8.0, 0.001)),
            ("in front", 0, (0.5, 1.7), (0.0, 5.0), (0.0, -0.001)),
        ] {
            let said = film(class, size, start, speed, 15, |_| 0.0, 1.5);
            assert!(said.iter().all(|w| w.1 < 3), "{what}: {said:?}");
        }
    }

    #[test]
    fn an_old_result_leaves_less_time() {
        let mut s = scene();
        let at = |t: u64| 6.0 - 2.0 * (t as f32 * 0.001);
        let mut left = vec![];
        for late in [0, 400] {
            s.reset();
            for i in 0..12u64 {
                let (t, z) = (i * 80, at(i * 80));
                let h = s.focal * 1.7 / z / 0.75;
                let w = s.focal * 0.5 / z;
                let track = Track { id: 1, observation: Detection { class_id: 0, confidence: 0.9, xyxy: [0.5 - w / 2.0, 0.5 - h / 2.0, 0.5 + w / 2.0, 0.5 + h / 2.0] }, velocity: [0.0; 2], observations: i as u32 + 1 };
                s.update(t + late, t, &[track], 0.0);
            }
            left.push(s.seen()[0].seconds);
            assert!((s.seen()[0].metres - at(880)).abs() < 0.05);
        }
        assert!((left[0] - at(880) / 2.0).abs() < 0.05 && (left[0] - left[1] - 0.4).abs() < 0.01, "{left:?}");
    }

    fn still(id: u64, class_id: u32, x: f32, height: f32) -> Track {
        Track { id, observation: Detection { class_id, confidence: 0.9, xyxy: [x - 0.05, 0.9 - height, x + 0.05, 0.9] }, velocity: [0.0; 2], observations: 5 }
    }

    #[test]
    fn one_sentence_for_a_group_and_silence_after_it() {
        let mut s = scene();
        let people = [still(1, 0, 0.48, 0.6), still(2, 0, 0.55, 0.62)];
        s.update(1000, 1000, &people, 0.0);
        assert_eq!(s.say(1000, true), None, "this can wait until the other sentence is over");
        assert_eq!(s.say(1000, false).unwrap().text, "2 people ahead, about 3 meters.");
        for t in 1..200 {
            s.update(1000 + t * 100, 1000 + t * 100, &people, 0.0);
            assert_eq!(s.say(1000 + t * 100, false), None);
        }
        assert_eq!(s.describe(), "2 people ahead, about 3 meters.");
        s.update(30_000, 30_000, &[], 0.0);
        assert_eq!(s.describe(), "I recognize nothing. That does not mean that the way is free.");
    }

    #[test]
    fn leads_to_a_door() {
        let mut s = scene();
        s.look_for(Some(9));
        let mut said = vec![];
        for i in 0..40u64 {
            let t = 1000 + i * 100;
            // It starts at the left, comes to the middle and is gone in the end.
            let x = 0.1 + 0.4 * (i.min(20) as f32 / 20.0);
            let door = [still(4, 9, x, 0.5)];
            s.update(t, t, if i < 25 { &door } else { &[] }, 0.0);
            said.extend(s.say(t, false).map(|w| w.text));
        }
        assert_eq!(said, ["Door on the left, about 4 meters.", "Door slightly left, about 4 meters.", "Door ahead, about 4 meters.", "I do not see the door any more."]);
        s.look_for(None);
        s.update(9000, 9000, &[], 0.0);
        assert_eq!(s.say(9000, false), None);
    }

    #[test]
    fn words() {
        assert_eq!([plural("sneakers"), plural("glass"), plural("scissors")], ["sneakers", "glasses", "scissors"]);
        assert_eq!([plural("person"), plural("bus"), plural("bench"), plural("lorry"), plural("stairs"), plural("door")], ["people", "buses", "benches", "lorries", "stairs", "doors"]);
        assert_eq!([about(0.7), about(4.4), about(17.0), about(80.0), about(f32::NAN)], [", about 1 meter", ", about 4 meters", ", about 15 meters", ", far away", ""]);
        assert!(Scene::new(5.0, 0.75).is_none() && Scene::new(65.0, f32::NAN).is_none());
    }
}
