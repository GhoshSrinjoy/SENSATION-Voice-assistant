//! What the camera sees, in the few words that somebody needs who walks without seeing.
//!
//! Boxes with steady numbers give the names, distances give the warnings, and short sentences come out. Without
//! distances there are no warnings: how fast a box grows sounds like a way to know when something arrives, but on
//! recorded walks almost all of those warnings were wrong. One camera is wrong often enough: this never says that a way
//! is free or that somebody can cross.

use crate::Track;
use crate::vision::way::{Carried, LOW, Past, Way, motion};
use std::collections::{HashMap, VecDeque};

/// What a class of the detector means for somebody who walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Group {
    /// Only named when somebody asks, but still a warning if it is in the way.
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
    /// Usual size in metres. 0 if it differs too much to say anything about the distance. What is lower than 25 cm, such
    /// as a crosswalk, is never the name of something in the way.
    pub width: f32,
    pub height: f32,
}

/// One thing in the newest picture.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Seen {
    pub id: u64,
    pub class_id: u32,
    /// 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near.
    pub level: u32,
    /// Direction of its middle, 0 is straight ahead and negative is left.
    pub degrees: f32,
    /// Measured if there are distances, else estimated from the usual size. Not a number if that is unknown too.
    pub metres: f32,
    /// Seconds until contact. Not a number unless it is in the way and certainly comes closer.
    pub seconds: f32,
}

/// What stands in the way, measured with a picture of distances.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Ahead {
    /// The track that it belongs to, 0 if nobody has a name for it.
    pub id: u64,
    /// 1 if it is known where the ground is. With 0 nobody knows what is ahead, and that does not mean that nothing is there.
    pub known: u32,
    /// As in `Seen`.
    pub level: u32,
    pub degrees: f32,
    /// Not a number if nothing is within twelve metres.
    pub metres: f32,
    /// Not a number unless it certainly comes closer.
    pub seconds: f32,
    /// Where it is in the picture, from 0 to 1.
    pub x: f32,
    pub y: f32,
}

const NOBODY_KNOWS: Ahead = Ahead { id: 0, known: 0, level: 0, degrees: 0.0, metres: f32::NAN, seconds: f32::NAN, x: 0.5, y: 0.5 };

#[derive(Clone, Debug, PartialEq)]
pub struct Say {
    /// As in `Seen`. A higher level may interrupt the sentence of a lower one.
    pub level: u32,
    pub text: String,
    /// What the sentence is about. Its class is `NAMELESS` if nobody has a name for it, and its direction is not a number
    /// if it is not visible any more.
    pub about: Seen,
}

/// Seconds and metres for a warning and for an early word. That is enough time to hear a word and to stop.
const CLOSE: (f32, f32) = (2.0, 4.0);
const COMING: (f32, f32) = (4.0, 5.0);
/// Two people who walk towards each other come closer with this speed at most, and vehicles with this one.
const FASTEST: (f32, f32) = (3.5, 12.0);
/// Something that drives counts from farther away, if it certainly drives: faster than somebody walks towards it.
const DRIVES: f32 = 2.5;
const CLOSE_DRIVING: f32 = 10.0;
/// Everybody whose box alone certainly comes closer faster than this runs or rides, whatever the detector calls it.
const RUNS: f32 = 3.0;
/// A wall or a shop window is easily taken for a bus, a train or a lorry. A vehicle that is so many metres high needs this
/// certainty for its name in a warning, unless its box shows that it drives.
const WALL: (f32, f32) = (2.5, 0.7);
/// What is closer than this and comes closer is a warning in any case.
const TOUCH: f32 = 1.1;
/// Something that has just appeared this close is a warning or an early word, before anybody can know its speed.
const SUDDEN: (f32, f32) = (1.6, 2.5);
const SUDDEN_MS: u64 = 1500;
/// Something this near that hides the ground is a warning.
const HIDES: f32 = 3.0;
/// Older distances say nothing about now.
const FRESH_MS: u64 = 700;
/// The number of things without a name instead of a class.
pub const NAMELESS: u32 = u32::MAX;

struct Said {
    id: u64,
    /// The thing in the way. It stays the same when the detector loses it for a moment.
    thing: u64,
    class_id: u32,
    side: i32,
    level: u32,
    metres: f32,
    t: u64,
}

pub struct Scene {
    classes: HashMap<u32, Class>,
    /// Focal length in picture widths.
    focal: f32,
    /// Height of the picture divided by its width.
    aspect: f32,
    seen: Vec<Seen>,
    boxes: Vec<[f32; 4]>,
    certain: Vec<f32>,
    said: Vec<Said>,
    spoke: Option<u64>,
    wanted: Option<(u32, Option<i32>, u64)>,
    way: Way,
    ahead: Ahead,
    /// Which thing in the way belongs to which entry in `seen`.
    things: Vec<(u64, usize)>,
    /// Things in the way that nobody has a name for.
    nameless: Vec<(u64, Seen)>,
    /// The nearest thing in the way in the last picture, and its number.
    nearest: Option<(u64, Seen)>,
    /// How far away the boxes were in the last pictures.
    pasts: Vec<Past>,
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

fn warning(name: &str, side: i32) -> String {
    format!("Careful, {name} {}!", side_words(side))
}

/// The warnings for everything that is often in the way.
pub fn warnings() -> impl Iterator<Item = String> {
    std::iter::once("something").chain(crate::vision::things::often_in_the_way()).flat_map(|name| (-2..=2).map(move |side| warning(name, side)))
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

/// Nobody needs centimetres from an estimate, but close to something half a metre matters.
fn about(metres: f32) -> String {
    match metres {
        m if m.is_nan() => String::new(),
        m if m < 0.75 => ", about half a meter".into(),
        m if m < 1.25 => ", about 1 meter".into(),
        m if m < 2.75 => format!(", about {} meters", (m * 2.0).round() / 2.0),
        m if m < 10.0 => format!(", about {} meters", m.round()),
        m if m < 40.0 => format!(", about {} meters", (m / 5.0).round() * 5.0),
        _ => ", far away".into(),
    }
}

impl Scene {
    /// `view_degrees` is what the camera sees from left to right, `aspect` the height of the picture divided by its width.
    /// `camera` is about how many metres the camera is above the ground, and `off` how far the distances of a picture are
    /// usually wrong together, see `Way::new`. Only distances from `depth` need them.
    pub fn new(view_degrees: f32, aspect: f32, camera: f32, off: f32) -> Option<Scene> {
        let ok = (10.0..=150.0).contains(&view_degrees) && (0.2..=4.0).contains(&aspect) && (0.3..=3.0).contains(&camera) && off > 0.0;
        let focal = 0.5 / (view_degrees.to_radians() * 0.5).tan();
        ok.then(|| Scene {
            classes: HashMap::new(),
            focal,
            aspect,
            seen: vec![],
            boxes: vec![],
            certain: vec![],
            said: vec![],
            spoke: None,
            wanted: None,
            way: Way::new(focal, aspect, Carried::new(camera), off),
            ahead: NOBODY_KNOWS,
            things: vec![],
            nameless: vec![],
            nearest: None,
            pasts: vec![],
        })
    }

    pub fn class(&mut self, class_id: u32, class: Class) {
        self.classes.insert(class_id, class);
    }

    /// After a change of the camera or the clock.
    pub fn reset(&mut self) {
        self.seen.clear();
        self.boxes.clear();
        self.certain.clear();
        self.said.clear();
        self.way.reset();
        self.ahead = NOBODY_KNOWS;
        self.things.clear();
        self.nameless.clear();
        self.nearest = None;
        self.pasts.clear();
        self.spoke = None;
        self.wanted = self.wanted.map(|w| (w.0, None, 0));
    }

    /// How high the camera is, as far as somebody knows it now. It stays the same if only the form of the pictures changes.
    pub fn carried(&self) -> Carried {
        self.way.carried()
    }

    pub fn carry(&mut self, carried: Carried) {
        self.way.carry(carried);
    }

    /// Which way is up, as the device felt it at this time, see `Way::up`. Belongs before `depth`.
    pub fn up(&mut self, t: u64, up: [f32; 3]) {
        self.way.up(t, up);
    }

    /// Takes a picture of distances, line by line and in metres, from a model or a sensor, see `Way::picture`. Only they give
    /// warnings. Belongs before `update` for the same picture. False if it does not fit.
    pub fn depth(&mut self, captured_ms: u64, depth: &[f32], width: usize, height: usize) -> bool {
        self.way.picture(captured_ms, depth, width, height)
    }

    /// The most urgent thing in the way after the last `update`.
    pub fn ahead(&self) -> Ahead {
        self.ahead
    }

    /// Tells where this class is until it is given up with None.
    pub fn look_for(&mut self, class_id: Option<u32>) {
        self.wanted = class_id.map(|c| (c, None, 0));
    }

    /// Takes the tracks of the newest picture.
    pub fn update(&mut self, now_ms: u64, tracks: &[Track]) -> &[Seen] {
        self.seen.clear();
        self.boxes.clear();
        self.certain.clear();
        let (time, known) = self.way.state();
        let age = time.map_or(u64::MAX, |t| now_ms.saturating_sub(t));
        let measured = known && age <= FRESH_MS;
        // Also where nobody knows what is in the way, a model or a sensor knows how far away something is.
        let metric = measured || self.way.measures() && age <= FRESH_MS;
        for t in tracks {
            let b = t.observation.xyxy;
            let class = self.classes.get(&t.observation.class_id);
            let degrees = (((b[0] + b[2]) * 0.5 - 0.5) / self.focal).atan().to_degrees();
            // The usual size says how far away something is, but only if the picture shows all of it.
            let whole = b[1] >= 0.01 && b[3] <= 0.99;
            let size = class.map_or(0.0, |c| c.height);
            let guess = if whole && size >= LOW { self.focal * size / ((b[3] - b[1]) * self.aspect) } else { f32::NAN };
            let metres = if metric { self.way.distance(b) } else { guess };
            let beside = (metres * degrees.to_radians().tan()).abs() - class.map_or(0.0, |c| c.width * 0.5);
            let level = match class.map_or(Group::Quiet, |c| c.group) {
                _ if t.observations < 3 => 0, // seen once can be a mistake of the detector
                Group::Landmark => 1,
                Group::Obstacle if beside < 0.5 && metres < 5.0 => 1,
                // People and vehicles are everywhere in a street. With distances, those in the way are said below.
                Group::Person | Group::Vehicle if !measured && beside < 0.5 && metres < 5.0 => 1,
                _ => 0,
            };
            self.seen.push(Seen { id: t.id, class_id: t.observation.class_id, level, degrees, metres, seconds: f32::NAN });
            self.boxes.push(b);
            self.certain.push(t.observation.confidence);
        }
        self.ahead = NOBODY_KNOWS;
        self.things.clear();
        self.nameless.clear();
        let last = self.nearest.take();
        if measured {
            self.remember(time.unwrap());
            self.look_ahead(age as f32 * 0.001);
        } else if let Some((thing, s)) = last.filter(|l| self.way.hidden() && l.1.metres < HIDES) {
            // Something like a wall or the side of a lorry fills the view. This is the last moment to say it.
            self.nameless.push((thing, Seen { level: 3, seconds: f32::NAN, ..s }));
        }
        &self.seen
    }

    /// Keeps the distance of every box. That gives a speed which does not depend on what else is in the way.
    fn remember(&mut self, t: u64) {
        self.pasts.retain(|p| p.samples.back().is_some_and(|s| t.saturating_sub(s.0) <= SUDDEN_MS));
        for s in self.seen.iter().filter(|s| s.metres.is_finite()) {
            let i = self.pasts.iter().position(|p| p.id == s.id).unwrap_or(self.pasts.len());
            if i == self.pasts.len() {
                self.pasts.push(Past { id: s.id, samples: VecDeque::new() });
            }
            // There may be new boxes more often than new distances.
            if self.pasts[i].samples.back().is_none_or(|b| b.0 < t) {
                self.pasts[i].add(t, s.metres);
            }
        }
    }

    /// Does this box alone certainly come closer faster than somebody who walks?
    fn runs(&self, id: u64) -> bool {
        let past = self.pasts.iter().find(|p| p.id == id).map(|p| &p.samples).filter(|s| s.len() >= 5 && s[s.len() - 1].0 - s[0].0 >= 400);
        past.and_then(motion).is_some_and(|(_, slope, unsure)| -slope - 2.0 * unsure > RUNS)
    }

    /// Gives names to the things in the way and decides which of them are urgent.
    fn look_ahead(&mut self, age: f32) {
        self.ahead.known = 1;
        let far: Vec<f32> = self.seen.iter().map(|s| s.metres).collect();
        for thing in self.way.things() {
            // The box that covers most of it and is as far away. Somebody with a bag is a person and not a bag.
            let owner = (0..self.seen.len())
                .filter_map(|i| {
                    let (s, group) = (&self.seen[i], self.group(self.seen[i].class_id));
                    // People stand on a crosswalk, and then its box covers them as well.
                    if self.classes.get(&s.class_id).is_some_and(|c| c.height > 0.0 && c.height < LOW) {
                        return None;
                    }
                    let deep = if group == Group::Vehicle { 2.5 } else { 1.6 };
                    let share = self.way.share(thing, self.boxes[i]) * if group == Group::Worn { 0.5 } else { 1.0 };
                    (share >= 0.4 && (0.6..deep).contains(&(far[i] / thing.metres))).then_some((share, i))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|o| o.1);
            let group = owner.map_or(Group::Quiet, |i| self.group(self.seen[i].class_id));
            let runs = owner.is_some_and(|i| self.runs(self.seen[i].id));
            let moves = group == Group::Vehicle || runs;
            let drives = moves && thing.certain > DRIVES && thing.count >= 5 && thing.since >= 400;
            let (fastest, close, coming) = if drives { (FASTEST.1, CLOSE_DRIVING, CLOSE_DRIVING) } else { (FASTEST.0, CLOSE.1, COMING.1) };
            // Only the name depends on it, never the moment of the warning: it could be a bus after all.
            let high = |i: usize| self.classes.get(&self.seen[i].class_id).is_some_and(|c| c.height >= WALL.0);
            let owner = owner.filter(|i| group != Group::Vehicle || self.certain[*i] >= WALL.1 || runs || !high(*i));
            // What seems to come closer faster than it can is something else each time, for example along a wall while the
            // camera turns. So it counts like something that has just appeared.
            let changes = thing.speed >= 1.3 * fastest;
            let speed = if changes { 0.0 } else { thing.speed.min(fastest) };
            let seconds = if speed > 0.0 { (thing.metres / speed - age).max(0.0) } else { f32::NAN };
            let sudden = changes || !thing.steady && (thing.count >= 2 || thing.metres < SUDDEN.0) && thing.since <= SUDDEN_MS;
            let level = match thing.metres {
                m if speed > 0.0 && (m < TOUCH || m < close && seconds < CLOSE.0) => 3,
                m if sudden && m < SUDDEN.0 => 3,
                m if speed > 0.0 && m < coming && seconds < COMING.0 => 2,
                m if sudden && m < SUDDEN.1 => 2,
                _ => 0,
            };
            let degrees = ((thing.x - 0.5) / self.focal).atan().to_degrees();
            if self.nearest.is_none() {
                let (id, class_id) = owner.map_or((0, NAMELESS), |i| (self.seen[i].id, self.seen[i].class_id));
                self.nearest = Some((thing.id, Seen { id, class_id, level, degrees, metres: thing.metres, seconds }));
            }
            if let Some(i) = owner {
                let (s, first) = (&mut self.seen[i], !self.things.iter().any(|t| t.1 == i));
                // The box of a tree also covers what stands behind it. The most urgent of them counts, and among equal ones
                // the nearest, which comes first.
                if first || level > s.level {
                    (s.seconds, s.level, s.metres) = (seconds, level.max(s.level), thing.metres);
                    self.things.retain(|t| t.1 != i);
                    self.things.push((thing.id, i));
                }
            } else {
                self.nameless.push((thing.id, Seen { id: 0, class_id: NAMELESS, level, degrees, metres: thing.metres, seconds }));
            }
            // The most urgent counts, and among equal ones the nearest, which comes first.
            if self.ahead.metres.is_nan() || level > self.ahead.level {
                self.ahead = Ahead { id: owner.map_or(0, |i| self.seen[i].id), known: 1, level, degrees, metres: thing.metres, seconds, x: thing.x, y: thing.y };
            }
        }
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

    /// The one sentence that is worth saying now, if there is one. `speaking` is the level of what is being said, 0 for
    /// silence. It holds back everything that is not more important.
    pub fn say(&mut self, now_ms: u64, speaking: u32) -> Option<Say> {
        self.said.retain(|s| now_ms.saturating_sub(s.t) < 30_000);
        let ago = |t: u64| now_ms.saturating_sub(t);
        let quiet = self.spoke.is_none_or(|t| ago(t) > 2500) && speaking == 0;
        // What somebody asked for comes before everything except a warning.
        let urgent = self.seen.iter().chain(self.nameless.iter().map(|n| &n.1)).any(|s| s.level == 3);
        if let Some((class_id, last, t)) = self.wanted
            && !urgent
            && speaking == 0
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
                let gone = Seen { id: 0, class_id, level: 1, degrees: f32::NAN, metres: f32::NAN, seconds: f32::NAN };
                return Some(Say { level: 1, text, about: best.map_or(gone, |s| *s) });
            }
        }
        let mut order: Vec<(u64, Seen)> = self.nameless.clone();
        order.extend(self.seen.iter().enumerate().map(|(i, s)| (self.things.iter().find(|t| t.1 == i).map_or(0, |t| t.0), *s)));
        order.retain(|(_, s)| s.level > 0);
        order.sort_by(|(_, a), (_, b)| b.level.cmp(&a.level).then(a.seconds.total_cmp(&b.seconds)).then(a.metres.total_cmp(&b.metres)));
        for (thing, s) in order {
            let k = side(s.degrees);
            let again = |level: u32, wait: u64| self.said.iter().any(|x| (s.id != 0 && x.id == s.id || thing != 0 && x.thing == thing) && x.level >= level && ago(x.t) < wait);
            // The next one of a group needs no sentence of its own right after the first, and "something" says nothing new
            // where there was a person a moment ago, unless it is nearer.
            let covers = |x: &Said| x.class_id == s.class_id || s.class_id == NAMELESS && s.metres > x.metres - 1.0;
            let alike = |level: u32, wait: u64| self.said.iter().any(|x| covers(x) && x.side == k && x.level >= level && ago(x.t) < wait);
            let words = capital(self.name(s.class_id));
            let text = match s.level {
                // Two warnings at once are none.
                3 if !again(3, 3000) && !alike(3, 1800) && !self.said.iter().any(|x| x.level == 3 && ago(x.t) < 1200) => warning(self.name(s.class_id), k),
                2 if speaking < 2 && !again(2, 6000) && !alike(2, 3000) => format!("{words} {}{}.", side_words(k), about(s.metres)),
                1 if quiet && !again(1, 30_000) => {
                    // The same kind of thing in the same direction is one message.
                    if alike(1, 8000) {
                        continue;
                    }
                    let same = self.seen.iter().filter(|o| o.level > 0 && o.class_id == s.class_id && side(o.degrees) == k).count();
                    let who = if same > 1 { format!("{same} {}", plural(self.name(s.class_id))) } else { words };
                    format!("{who} {}{}.", side_words(k), about(s.metres))
                }
                _ => continue,
            };
            // Everything that this sentence covers counts as said.
            let one = |id: u64, thing: u64| Said { id, thing, class_id: s.class_id, side: k, level: s.level, metres: s.metres, t: now_ms };
            let mut covered = vec![one(s.id, thing)];
            if s.level == 1 {
                covered.extend(self.seen.iter().filter(|o| o.id != s.id && o.class_id == s.class_id && side(o.degrees) == k).map(|o| one(o.id, 0)));
            }
            self.said.extend(covered);
            self.spoke = Some(now_ms);
            return Some(Say { level: s.level, text, about: s });
        }
        None
    }

    /// "What is in front of me?" Everything in the newest picture, the nearest first.
    pub fn describe(&self) -> String {
        let wanted = self.wanted.map(|w| w.0);
        // The bottom of a box is a good measure for nearness, even if nobody knows its size.
        let mut order: Vec<usize> = (0..self.seen.len()).filter(|i| self.group(self.seen[*i].class_id) != Group::Worn || wanted == Some(self.seen[*i].class_id)).collect();
        let something = self.nameless.iter().map(|n| n.1.metres).filter(|m| *m < 6.0).fold(f32::NAN, f32::min);
        let mut out = vec![];
        if something > 0.0 {
            out.push(format!("Something ahead{}.", about(something)));
        }
        if order.is_empty() && out.is_empty() {
            out.push("I recognize nothing. That does not mean that the way is free.".into());
        }
        if self.ahead.known == 1 || self.way.measures() {
            order.sort_by(|a, b| self.seen[*a].metres.total_cmp(&self.seen[*b].metres));
        } else {
            order.sort_by(|a, b| self.boxes[*b][3].total_cmp(&self.boxes[*a][3]));
        }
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
        out.extend(groups.iter().take(8).map(|g| {
            let name = self.name(g.0);
            let who = if g.2 > 1 { format!("{} {}", g.2, plural(name)) } else { capital(name) };
            format!("{who} {}{}.", side_words(g.1), about(g.3))
        }));
        if more > 0 {
            out.push(format!("And {more} more."));
        }
        // Then nothing in the way is known either, for example a wall without a name.
        if matches!(self.way.state(), (Some(_), false)) {
            out.push("I do not see the ground.".into());
        }
        out.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Detection;
    use crate::vision::way::tests::{Block, SIZE, post, seen, turned, world};

    fn scene() -> Scene {
        let mut s = Scene::new(65.0, 0.75, 1.4, f32::INFINITY).unwrap();
        let mut class = |id, name: &str, group, width, height| s.class(id, Class { name: name.into(), group, width, height });
        class(0, "person", Group::Person, 0.5, 1.7);
        class(2, "car", Group::Vehicle, 1.8, 1.5);
        class(3, "bus", Group::Vehicle, 2.5, 3.0); // the detector is not sure about this one, see track()
        class(4, "bus", Group::Vehicle, 2.5, 3.0);
        class(5, "pole", Group::Obstacle, 0.15, 3.0);
        class(7, "bag", Group::Worn, 0.0, 0.0);
        class(9, "door", Group::Landmark, 0.9, 2.0);
        s
    }

    fn track(id: u64, class_id: u32, xyxy: [f32; 4]) -> Track {
        Track { id, observation: Detection { class_id, confidence: if class_id == 3 { 0.6 } else { 0.9 }, xyxy }, velocity: [0.0; 2], observations: 9 }
    }

    /// Something comes closer in a street. Returns every sentence with the distance that was left.
    fn approach(names: &[u32], thing: impl Fn(f32) -> Block, from: f32, speed: f32, distances: bool) -> Vec<(f32, u32, String)> {
        let (mut s, mut out) = (scene(), vec![]);
        for i in 0u64.. {
            let (t, metres) = (1000 + i * 83, from - speed * i as f32 * 0.083);
            if metres < 0.8 {
                break;
            }
            let block = thing(metres);
            let tracks: Vec<Track> = names.iter().map(|c| track(1 + *c as u64, *c, seen(block))).collect();
            if distances {
                assert!(s.depth(t, &world(&[block], 2.0), SIZE.0, SIZE.1));
            }
            s.update(t + 50, &tracks);
            if let Some(w) = s.say(t + 50, 0) {
                out.push((metres, w.level, w.text));
            }
        }
        out
    }

    fn body(metres: f32) -> Block {
        [(-0.25, 0.25), (0.0, 1.75), (metres, metres + 0.3)]
    }

    #[test]
    fn first_a_word_and_then_a_warning() {
        for (names, word) in [(&[0u32][..], "person"), (&[7, 0], "person"), (&[5], "pole"), (&[], "something")] {
            let thing = |m: f32| if word == "pole" { post(m) } else { body(m) };
            let said = approach(names, thing, 9.0, 1.4, true);
            let early = said.iter().find(|w| w.1 == 2).expect("an early word");
            let warning = said.iter().find(|w| w.1 == 3).expect("a warning");
            assert!(early.0 > 4.0 && warning.0 > 2.0 && warning.0 < 3.3, "{said:?}");
            assert_eq!(warning.2, format!("Careful, {word} ahead!"));
            assert!(said.len() <= 4, "nobody needs more than that: {said:?}");
        }
    }

    #[test]
    fn a_car_counts_from_farther_away() {
        let said = approach(&[2], |m| [(-0.9, 0.9), (0.0, 1.5), (m, m + 4.0)], 40.0, 8.0, true);
        let warning = said.iter().find(|w| w.1 == 3).expect("a warning");
        assert!(warning.0 > 5.0 && warning.2 == "Careful, car ahead!", "{said:?}");
    }

    #[test]
    fn a_shop_window_is_no_bus() {
        let warning = |class: u32, from: f32, speed: f32| {
            let said = approach(&[class], |m| [(-1.25, 1.25), (0.0, 3.0), (m, m + 4.0)], from, speed, true);
            said.into_iter().find(|w| w.1 == 3).expect("a warning")
        };
        assert_eq!(warning(3, 9.0, 1.4).2, "Careful, something ahead!");
        assert_eq!(warning(4, 9.0, 1.4).2, "Careful, bus ahead!");
        // What drives is no wall, even if the detector is not sure. And the doubt never makes the warning later.
        for speed in [1.4, 2.5, 3.0, 3.5, 4.0, 5.0, 8.0] {
            let from = 8.0 + 4.0 * speed;
            let (doubt, sure) = (warning(3, from, speed), warning(4, from, speed));
            assert_eq!(doubt.0, sure.0, "with {speed} m/s");
            assert!(speed < 4.0 || doubt.2 == "Careful, bus ahead!", "{doubt:?}");
        }
    }

    #[test]
    fn whoever_comes_fast_is_a_warning_in_time() {
        // Somebody in a hurry, a runner and a cyclist. The detector may call all of them a person, or not know them at all.
        for (names, speed, seconds) in [(&[0u32][..], 3.2, 1.0), (&[0], 4.6, 1.3), (&[0], 5.5, 1.3), (&[0], 7.0, 1.0), (&[], 2.9, 1.0), (&[], 3.5, 0.9), (&[], 4.3, 0.7)] {
            let said = approach(names, body, 16.0, speed, true);
            let warning = said.iter().find(|w| w.1 == 3).unwrap_or_else(|| panic!("{names:?} with {speed} m/s: {said:?}"));
            assert!(warning.0 / speed > seconds, "{names:?} with {speed} m/s, {} s before: {said:?}", warning.0 / speed);
        }
        // Without a name nobody can tell it from a wall while the camera turns, but it is not silent in the end.
        let said = approach(&[], body, 16.0, 6.0, true);
        assert!(said.iter().any(|w| w.1 >= 2 && w.0 > 1.4) && said.iter().all(|w| w.0 < 3.0), "{said:?}");
    }

    #[test]
    fn whoever_stands_does_not_come_fast_while_the_camera_turns() {
        // The view goes over people of whom each one stands nearer than the last, and in the end over somebody with a name.
        let (mut s, mut quick) = (scene(), 0);
        for i in 0..14u64 {
            let (t, beside) = (1000 + i * 83, (2.2 - 0.2 * i as f32).max(0.0));
            let near = [(beside - 0.25, beside + 0.25), (0.0, 1.75), (3.5, 3.8)];
            let blocks = if i < 9 { vec![near, body(10.0 - 0.75 * i as f32)] } else { vec![near] };
            s.depth(t, &world(&blocks, 2.0), SIZE.0, SIZE.1);
            s.update(t, &[track(1, 0, seen(near))]);
            quick += s.way.things().iter().filter(|x| x.speed > 1.3 * FASTEST.0 && x.metres < CLOSE.1).count();
            assert!(s.say(t, 0).is_none_or(|w| w.level < 3), "at {t} ms");
        }
        assert!(quick > 1, "it seems to come fast");
    }

    #[test]
    fn no_distances_no_warnings() {
        let said = approach(&[0], body, 9.0, 1.4, false);
        assert!(!said.is_empty() && said.iter().all(|w| w.1 == 1), "{said:?}");
    }

    #[test]
    fn a_wall_that_hides_the_street_is_a_warning() {
        // Somebody walks slowly to a wall. When the street is hidden for three seconds, nobody knows the distances any more.
        for (speed, name) in [(0.4, "something"), (0.6, "something"), (0.8, "something"), (0.6, "car")] {
            let (mut s, mut said, mut known) = (scene(), vec![], true);
            for i in 0u64.. {
                let (t, m) = (1000 + i * 83, 5.0 - speed * i as f32 * 0.083);
                if m < 0.4 {
                    break;
                }
                let wall = [(-20.0, 20.0), (0.0, 8.0), (m, m + 3.0)];
                s.depth(t, &turned(&[wall], 2.0, 0.0), SIZE.0, SIZE.1);
                let car = [track(1, 2, [0.0, 0.0, 1.0, 1.0])];
                s.update(t, if name == "car" { &car } else { &[] });
                if s.ahead().known == 0 && known {
                    assert!(s.seen().iter().all(|x| x.level < 3), "it is not measured any more");
                }
                known = s.ahead().known == 1;
                said.extend(s.say(t, 0).filter(|w| w.level == 3).map(|w| (m, w)));
            }
            assert!(!known && said.len() == 1 && said[0].0 > 0.9 && said[0].0 / speed > 1.9, "{speed} m/s: {said:?}");
            assert_eq!(said[0].1.text, format!("Careful, {name} ahead!"));
        }
        // Somebody turns the camera up into the sky. That hides nothing.
        let mut s = scene();
        for t in (1000..6000).step_by(100) {
            let depth = if t < 2000 { world(&[body(2.6)], 2.0) } else { vec![60.0; SIZE.0 * SIZE.1] };
            s.depth(t, &depth, SIZE.0, SIZE.1);
            s.update(t, &[]);
            assert!(t < 2000 || s.ahead().known == 0 && s.say(t, 0).is_none_or(|w| w.level < 3), "at {t}");
        }
    }

    #[test]
    fn something_is_suddenly_there() {
        let mut s = scene();
        for (t, blocks, level) in [(1000, vec![], None), (1100, vec![body(1.4)], Some(3)), (1200, vec![body(1.4)], None)] {
            s.depth(t, &world(&blocks, 2.0), SIZE.0, SIZE.1);
            s.update(t, &[]);
            assert_eq!(s.say(t, 3).map(|w| w.level), level, "at {t}");
        }
        // A little farther away it is less urgent, but still more important than the name of something else.
        for (speaking, level) in [(2, None), (1, Some(2))] {
            let mut s = scene();
            for (t, blocks) in [(1000, vec![]), (1100, vec![body(2.2)]), (1200, vec![body(2.2)])] {
                s.depth(t, &world(&blocks, 2.0), SIZE.0, SIZE.1);
                s.update(t, &[]);
            }
            assert_eq!(s.say(1200, speaking).map(|w| w.level), level);
        }
        assert!((s.ahead().metres - 1.4).abs() < 0.1 && s.ahead().id == 0 && s.ahead().known == 1);
        assert_eq!(s.describe(), "Something ahead, about 1.5 meters.");
        // Nobody knows what is there now if the distances are old.
        s.update(2200, &[]);
        assert_eq!(s.ahead().known, 0);
        assert_eq!(s.describe(), "I recognize nothing. That does not mean that the way is free.");
    }

    #[test]
    fn a_box_is_as_far_away_as_the_nearest_thing_in_it() {
        let mut s = scene();
        // A pole, and somebody who stands behind it and looks out at the side.
        let (pole, behind) = ([(-0.2, 0.0), (0.0, 1.8), (3.0, 3.2)], [(-0.1, 0.35), (0.0, 1.75), (4.3, 4.6)]);
        let (a, b) = (seen(pole), seen(behind));
        let both = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
        for t in (1000..1500).step_by(100) {
            s.depth(t, &world(&[pole, behind], 2.0), SIZE.0, SIZE.1);
            s.update(t, &[track(1, 5, both)]);
        }
        assert!(s.way.things().len() > 1, "both are in the way");
        assert!((s.seen()[0].metres - 3.0).abs() < 0.2, "{:?}", s.seen());
    }

    #[test]
    fn a_crosswalk_is_never_in_the_way() {
        let mut s = scene();
        s.class(11, Class { name: "crosswalk".into(), group: Group::Landmark, width: 0.0, height: 0.01 });
        let somebody = seen(body(1.4));
        for t in [1000, 1100, 1200] {
            s.depth(t, &world(&[body(1.4)], 2.0), SIZE.0, SIZE.1);
            // Its box is around the feet of the person, and the person has no box in this picture.
            s.update(t, &[track(1, 11, [0.1, somebody[1], 0.9, 1.0])]);
        }
        assert_eq!(s.say(1200, 0).unwrap().text, "Careful, something ahead!");
    }

    #[test]
    fn a_name_does_not_cover_what_is_nearer() {
        // Somebody was named 4 meters ahead, and now something without a name is there.
        for (said, wait, level, metres, expected) in [
            (2, 500, 2, 3.5, None),
            (2, 500, 2, 2.4, Some("Something ahead, about 2.5 meters.")),
            (2, 500, 3, 3.5, Some("Careful, something ahead!")),
            (3, 1500, 3, 3.5, None),
            (3, 1500, 3, 2.4, Some("Careful, something ahead!")),
            (3, 500, 3, 2.4, None), // two warnings at once are none
            (2, 3500, 2, 3.5, Some("Something ahead, about 4 meters.")),
        ] {
            let mut s = scene();
            s.said.push(Said { id: 1, thing: 1, class_id: 0, side: 0, level: said, metres: 4.0, t: 1000 });
            s.nameless.push((2, Seen { id: 0, class_id: NAMELESS, level, degrees: 0.0, metres, seconds: 1.5 }));
            assert_eq!(s.say(1000 + wait, 0).map(|w| w.text).as_deref(), expected, "level {level} at {metres} m, {wait} ms after level {said}");
        }
    }

    #[test]
    fn a_sentence_says_what_it_is_about() {
        // Two posts at both edges of the way, one behind the other. Each gets its own direction.
        let (mut s, mut right) = (scene(), false);
        for i in 0..34u64 {
            let (t, m) = (1000 + i * 80, 3.4 - 1.2 * i as f32 * 0.08);
            let posts = [[(-0.34, -0.18), (0.0, 1.8), (m, m + 0.1)], [(0.18, 0.34), (0.0, 1.8), (m + 0.45, m + 0.55)]];
            s.depth(t, &world(&posts, 2.0), SIZE.0, SIZE.1);
            s.update(t, &[]);
            if let Some(w) = s.say(t, 0) {
                assert!(w.text.contains(side_words(side(w.about.degrees))) && w.about.class_id == NAMELESS, "{w:?}");
                right |= w.text.contains("right");
            }
        }
        assert!(right);
        s.look_for(Some(9));
        s.reset();
        for (t, tracks, seen) in [(1000, &[still(4, 9, 0.5, 0.5)][..], true), (3000, &[], false)] {
            s.update(t, tracks);
            let about = s.say(t, 0).unwrap().about;
            assert!(about.class_id == 9 && about.degrees.is_nan() != seen);
        }
    }

    #[test]
    fn a_new_clock_starts_everything_again() {
        let mut s = scene();
        s.look_for(Some(9));
        for start in [600_000, 1000] {
            s.reset();
            s.update(start, &[still(4, 9, 0.5, 0.5)]);
            assert_eq!(s.say(start, 0).unwrap().text, "Door ahead, about 4 meters.");
        }
    }

    fn still(id: u64, class_id: u32, x: f32, height: f32) -> Track {
        track(id, class_id, [x - 0.05, 0.9 - height, x + 0.05, 0.9])
    }

    #[test]
    fn one_sentence_for_a_group_and_silence_after_it() {
        let mut s = scene();
        let people = [still(1, 0, 0.48, 0.6), still(2, 0, 0.55, 0.62)];
        s.update(1000, &people);
        assert_eq!(s.say(1000, 1), None, "this can wait until the other sentence is over");
        assert_eq!(s.say(1000, 0).unwrap().text, "2 people ahead, about 3 meters.");
        for t in 1..200 {
            s.update(1000 + t * 100, &people);
            assert_eq!(s.say(1000 + t * 100, 0), None);
        }
        assert_eq!(s.describe(), "2 people ahead, about 3 meters.");
        s.update(30_000, &[]);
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
            s.update(t, if i < 25 { &door } else { &[] });
            said.extend(s.say(t, 0).map(|w| w.text));
        }
        assert_eq!(said, ["Door on the left, about 4 meters.", "Door slightly left, about 4 meters.", "Door ahead, about 4 meters.", "I do not see the door any more."]);
        s.look_for(None);
        s.update(9000, &[]);
        assert_eq!(s.say(9000, 0), None);
    }

    #[test]
    fn a_voice_can_prepare_the_warnings() {
        let all: Vec<String> = warnings().collect();
        assert_eq!((all.len() % 5, all[0].as_str(), all[7].as_str()), (0, "Careful, something on the left!", "Careful, person ahead!"));
        for name in ["car", "trash can", "bollard", "door"] {
            assert!(all.contains(&format!("Careful, {name} slightly left!")), "{name}");
        }
        assert!(!all.iter().any(|w| w.contains("hat ") || w.contains('|')), "{all:?}");
    }

    #[test]
    fn words() {
        assert_eq!([plural("sneakers"), plural("glass"), plural("scissors")], ["sneakers", "glasses", "scissors"]);
        assert_eq!([plural("person"), plural("bus"), plural("bench"), plural("lorry"), plural("stairs"), plural("door")], ["people", "buses", "benches", "lorries", "stairs", "doors"]);
        assert_eq!([about(0.6), about(1.2), about(1.3), about(2.2), about(2.7)].map(|s| s[8..].to_string()), ["half a meter", "1 meter", "1.5 meters", "2 meters", "2.5 meters"]);
        assert_eq!([about(2.8), about(4.4), about(17.0), about(80.0), about(f32::NAN)], [", about 3 meters", ", about 4 meters", ", about 15 meters", ", far away", ""]);
        assert!(Scene::new(5.0, 0.75, 1.4, 0.1).is_none() && Scene::new(65.0, f32::NAN, 1.4, 0.1).is_none() && Scene::new(65.0, 0.75, 1.4, f32::NAN).is_none());
    }
}
