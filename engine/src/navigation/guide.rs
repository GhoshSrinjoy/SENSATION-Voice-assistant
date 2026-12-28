//! Tells somebody who walks what the map knows ahead: crossings, traffic lights, steps, rails, bollards, junctions.
//!
//! It is fed with one position per second and answers with what is new. Pure logic without clock, sound or
//! receiver, so that recorded walks can be used as tests.
//!
//! Satellite positions are off by several metres and maps can be out of date. So this only says what to expect.
//! It never says that a way is free or that somebody can cross.

use crate::navigation::map::{self, Kind, Line, Map, Spot, Tile, Way};
use crate::navigation::place::Fix;
use crate::navigation::places::{self, Goal};
use crate::navigation::route::{self, Trip};
use crate::vision::scene::capital;
use std::collections::VecDeque;
use std::sync::Arc;

/// Something new to say.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub text: String,
    /// What the camera could confirm.
    pub look: Option<Look>,
    /// The points on the map that this is about.
    pub at: Vec<(i32, i32)>,
    /// The nearest of these things in one word, `street` for a new street and `position` for remarks about it.
    /// On the way to a place also `turn`, `route` and `arrival`.
    pub kind: &'static str,
    /// Metres to the nearest of these things.
    pub metres: Option<f32>,
    /// On the way to a place: where to turn, seen from the user. Negative is left.
    pub degrees: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Crossing,
    Steps,
}

/// The direction is measured over this many seconds.
const WINDOW: f64 = 8.0;

pub struct Guide {
    map: Map,
    fix: Option<Fix>,
    /// The last seconds: time, metres east and north of `zero`.
    trail: VecDeque<(f64, f32, f32)>,
    zero: (f64, f64),
    /// Walking direction in degrees and when it was last certain.
    heading: Option<(f32, f64)>,
    street: String,
    /// Another street that seems more likely, and for how many positions in a row.
    rival: (String, u32),
    told: Vec<Told>,
    weak: bool,
    /// The way to a place, whether it leaves out steps, and when it was planned.
    trip: Option<Trip>,
    no_steps: bool,
    planned: f64,
    /// The last answer for the C interface.
    pub(crate) text: String,
}

/// What was announced already.
struct Told {
    kind: u8,
    key: String,
    at: (f32, f32),
    heading: f32,
    time: f64,
}

/// Something ahead, seen from the user.
struct Ahead {
    kind: u8,
    /// Two things of the same kind with the same key close together are one thing for the user.
    key: String,
    text: String,
    /// Metres in walking direction.
    along: f32,
    at: (i32, i32),
    look: Option<Look>,
}

const STEPS: u8 = 100;

/// The kind of a thing ahead in one word.
fn word(kind: u8) -> &'static str {
    const WORDS: [(Kind, &str); 9] = [
        (Kind::Crossing, "crossing"), (Kind::Rails, "rails"), (Kind::Stop, "stop"), (Kind::Bollard, "bollard"), (Kind::Gate, "gate"),
        (Kind::Obstacle, "barrier"), (Kind::Lift, "lift"), (Kind::Junction, "junction"), (Kind::Works, "works"),
    ];
    if kind == STEPS { "steps" } else { WORDS.iter().find(|w| w.0 as u8 == kind).map_or("place", |w| w.1) }
}

fn turn(a: f32, b: f32) -> f32 {
    (a - b + 540.0).rem_euclid(360.0) - 180.0
}

/// Difference between a direction and a line without direction, from 0 to 90 degrees.
fn slant(heading: f32, line: f32) -> f32 {
    let d = turn(heading, line).abs();
    d.min(180.0 - d)
}

fn compass(d: f32) -> &'static str {
    ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"][((d + 22.5).rem_euclid(360.0) / 45.0) as usize % 8]
}

/// Distances as people say them. Nobody needs "17 metres" if the position is only good to 5.
fn metres(d: f32) -> String {
    match d {
        d if d < 8.0 => "Right ahead".into(),
        d if d < 100.0 => format!("In {} meters", (d / 5.0).round() as u32 * 5),
        d => format!("In {} meters", (d / 50.0).round() as u32 * 50),
    }
}

fn crossing(s: &Spot, name: bool) -> String {
    let mut t = String::from("crossing");
    if s.flags & map::CYCLE != 0 {
        t += " over a cycle path";
    } else if s.flags & map::MINOR != 0 {
        t += " over a driveway";
    } else if name && !s.name.is_empty() {
        t += &format!(" over {}", s.name);
    }
    if s.flags & map::LIGHTS != 0 {
        t += " with traffic light";
        t += if s.flags & map::SOUND != 0 { ", with sound signal" } else if s.flags & map::NO_SOUND != 0 { ", without sound signal" } else { "" };
    } else if s.flags & map::ZEBRA != 0 {
        t += ", zebra, no traffic light";
    } else if s.flags & map::NO_LIGHTS != 0 && s.flags & (map::CYCLE | map::MINOR) == 0 {
        t += " without traffic light";
    }
    if s.flags & map::ISLAND != 0 {
        t += ", with an island in the middle";
    }
    if s.flags & map::PAVING != 0 {
        t += ", tactile paving";
    }
    t
}

fn steps(l: &Line, forward: bool) -> String {
    let up = if forward { map::UP } else { map::DOWN };
    let down = if forward { map::DOWN } else { map::UP };
    let mut t = if l.flags & map::MOVING != 0 { "escalator".to_string() } else if l.steps > 0 { format!("{} steps", l.steps) } else { "steps".into() };
    t += if l.flags & up != 0 { " up" } else if l.flags & down != 0 { " down" } else { "" };
    t += if l.flags & map::NO_HANDRAIL != 0 { ", no handrail" } else if l.flags & map::RAIL_LEFT_OR_RIGHT != 0 { ", with handrail" } else { "" };
    t
}

impl Guide {
    pub fn new(map: Map) -> Self {
        Guide { map, fix: None, trail: VecDeque::new(), zero: (0.0, 0.0), heading: None, street: String::new(), rival: (String::new(), 0), told: vec![], weak: false, trip: None, no_steps: false, planned: 0.0, text: String::new() }
    }

    /// Places for these words, the best first, each with its direction. The words are a kind, a name or an address.
    pub fn find(&mut self, words: &str, most: usize) -> Result<Vec<(Goal, &'static str)>, String> {
        let f = self.fix.ok_or("I have no position yet.")?;
        let here = map::fixed(f.lat, f.lon);
        Ok(places::find(&mut self.map, words, here, most).into_iter().map(|g| {
            let to = map::bearing(here, g.at);
            (g, self.toward(to))
        }).collect())
    }

    /// The place with these words that is nearest to here, or to the middle of the map as long as nobody knows where here is.
    pub fn address(&mut self, words: &str) -> Option<Goal> {
        let here = self.fix.map_or_else(|| self.map.middle(), |f| map::fixed(f.lat, f.lon));
        places::find(&mut self.map, words, here, 1).into_iter().next()
    }

    /// A position from before the walk. It is good enough for `here`, but nothing is announced because of it.
    pub fn was_at(&mut self, f: Fix) {
        if self.fix.is_none() {
            (self.zero, self.fix) = ((f.lat, f.lon), Some(f));
        }
    }

    /// Plans the way to a place and guides there with the next positions. Returns a summary of the way.
    pub fn go(&mut self, goal: &Goal, no_steps: bool) -> Result<String, String> {
        let f = self.fix.ok_or("I have no position yet.")?;
        let (dx, dy) = map::offset(map::fixed(f.lat, f.lon), goal.at);
        if dx.hypot(dy) < 10.0 {
            self.trip = None;
            return Ok(format!("You are already near {}.", goal.title()));
        }
        let route = route::plan(&mut self.map, map::fixed(f.lat, f.lon), &self.street, goal, no_steps)?;
        let text = route.summary();
        (self.trip, self.no_steps, self.planned) = (Some(Trip::new(route)), no_steps, f.time);
        Ok(text)
    }

    /// Ends the guidance to a place. The guide goes on with everything else.
    pub fn leave(&mut self) {
        self.trip = None;
    }

    /// The way that is being followed.
    pub fn trip(&self) -> Option<&Trip> {
        self.trip.as_ref()
    }

    /// "How far is it?"
    pub fn rest(&self) -> String {
        self.trip.as_ref().map_or_else(|| "I am not guiding you to a place.".into(), Trip::rest)
    }

    /// A direction as it is said: from the user if the walking direction is known, otherwise from north.
    fn toward(&self, to: f32) -> &'static str {
        match self.heading {
            Some((h, _)) => match turn(to, h) {
                a if a.abs() < 35.0 => "ahead",
                a if a.abs() > 145.0 => "behind you",
                a if a > 0.0 => "right",
                _ => "left",
            },
            None => compass(to),
        }
    }

    /// What there is to say about the way to a place, with a new position.
    fn follow(&mut self, f: Fix, reach: f32) -> Vec<News> {
        let Some(trip) = &mut self.trip else { return vec![] };
        let words = trip.step(map::fixed(f.lat, f.lon), f.accuracy, f.time, self.heading.map(|h| h.0), reach);
        let mut news: Vec<News> = words.into_iter().map(|w| News { text: w.text, look: None, at: w.at.into_iter().collect(), kind: w.kind, metres: w.metres, degrees: w.degrees }).collect();
        if trip.over {
            self.trip = None;
        } else if trip.lost && f.time - self.planned > 20.0 {
            let goal = trip.route.goal.clone();
            let text = match self.go(&goal, self.no_steps) {
                Ok(_) => format!("You have left the way. The new one:{}", self.trip.as_ref().map(|t| t.route.beginning()).unwrap_or_default().replacen(" First", " first", 1).replacen(" Always", " always", 1)),
                Err(_) => {
                    self.trip = None;
                    format!("You have left the way, and the map knows no other one to {}.", goal.title())
                }
            };
            news.push(News { text, look: None, at: vec![], kind: "route", metres: None, degrees: None });
        }
        news
    }

    /// Metres east and north of the first position.
    fn metric(&self, p: (i32, i32)) -> (f32, f32) {
        let (lat, lon) = (p.0 as f64 / 1e7, p.1 as f64 / 1e7);
        (((lon - self.zero.1) * 111_320.0 * self.zero.0.to_radians().cos()) as f32, ((lat - self.zero.0) * 110_574.0) as f32)
    }

    fn tiles(&mut self) -> Vec<Arc<Tile>> {
        match self.fix {
            Some(f) => self.map.around(map::fixed(f.lat, f.lon)),
            None => vec![],
        }
    }

    /// Metres between the oldest and the newest of the last positions.
    fn moved(&self) -> f32 {
        match (self.trail.front(), self.trail.back()) {
            (Some(a), Some(b)) => (b.1 - a.1).hypot(b.2 - a.2),
            _ => 0.0,
        }
    }

    /// Does somebody certainly walk outside? In a building there is no position that is so good and moves so far.
    pub fn walks(&self) -> bool {
        self.fix.is_some_and(|f| f.accuracy <= 10.0) && self.moved() >= 4.0
    }

    /// The direction from the compass of a phone, in degrees from north. It counts while somebody stands or turns.
    /// While walking the way of the last seconds is better, because a phone can lie in any direction in a pocket.
    pub fn facing(&mut self, degrees: f32) {
        if let Some(f) = self.fix
            && degrees.is_finite()
            && self.moved() < 4.0
        {
            self.heading = Some((degrees.rem_euclid(360.0), f.time));
        }
    }

    /// Region and date of the map.
    pub fn about(&self) -> (&str, &str) {
        (&self.map.region, &self.map.date)
    }

    /// Takes a new position and returns what is worth saying now.
    pub fn update(&mut self, f: Fix) -> Vec<News> {
        // After a long gap or a jump the past means nothing any more.
        if self.fix.is_none_or(|l| f.time - l.time > 30.0 || f.time < l.time) {
            self.trail.clear();
            self.heading = None;
            self.zero = (f.lat, f.lon);
            self.street.clear();
            self.rival.1 = 0;
        }
        self.fix = Some(f);
        let mut news = vec![];
        let say = |kind, text: String| News { text, look: None, at: vec![], kind, metres: None, degrees: None };
        if f.accuracy > 35.0 {
            if !std::mem::replace(&mut self.weak, true) {
                news.push(say("position", format!("The position is inaccurate now, about {} meters. I announce nothing until it is better.", (f.accuracy / 10.0).round() * 10.0)));
            }
            return news;
        }
        if self.weak && f.accuracy < 25.0 {
            self.weak = false;
            news.push(say("position", "The position is good again.".into()));
        }
        let me = self.metric(map::fixed(f.lat, f.lon));
        self.trail.push_back((f.time, me.0, me.1));
        while self.trail.front().is_some_and(|t| f.time - t.0 > WINDOW) {
            self.trail.pop_front();
        }
        // The direction comes from the way of the last seconds. That is steadier than the one of the receiver.
        let first = self.trail[0];
        let (dx, dy) = (me.0 - first.1, me.1 - first.2);
        let moved = dx.hypot(dy);
        let seconds = (f.time - first.0) as f32;
        if moved > 6.0 {
            self.heading = Some((dx.atan2(dy).to_degrees().rem_euclid(360.0), f.time));
        } else if self.heading.is_some_and(|h| f.time - h.1 > 90.0) {
            self.heading = None; // stood for a long time and may have turned
        }
        let speed = if seconds > 2.0 { moved / seconds } else { 0.0 };
        // Fifteen seconds of walking are enough warning, and not so early that it is forgotten again.
        let reach = (speed * 15.0).clamp(18.0, 45.0);

        let tiles = self.tiles();
        if let Some(text) = self.which_street(&tiles, me, moved > 5.0)
            // The way has just said this name.
            && !self.trip.as_ref().is_some_and(|t| t.names(&self.street))
        {
            news.push(say("street", text));
        }
        news.extend(self.follow(f, reach));
        self.told.retain(|t| f.time - t.time < 240.0);
        let Some((heading, _)) = self.heading.filter(|_| moved > 3.0) else { return news };
        let mut ahead = self.ahead(&tiles, me, heading, reach, false);
        // The street of the next turn is named by the turn.
        if let Some(trip) = &self.trip {
            let corners: Vec<(f32, f32)> = trip.corners().map(|c| self.metric(c)).collect();
            ahead.retain(|a| {
                let at = self.metric(a.at);
                a.kind != Kind::Junction as u8 || corners.iter().all(|c| (at.0 - c.0).hypot(at.1 - c.1) > 25.0)
            });
        }
        // Everything is said once, unless somebody comes back from the other side.
        ahead.retain(|a| {
            let at = self.metric(a.at);
            let near = if a.kind == Kind::Junction as u8 { 45.0 } else { 25.0 };
            !self.told.iter().any(|t| t.kind == a.kind && t.key == a.key && (t.at.0 - at.0).hypot(t.at.1 - at.1) < near && turn(t.heading, heading).abs() < 100.0)
        });
        // One announcement for everything that comes together. The rest follows with the next position.
        ahead.truncate(3);
        let Some(first) = ahead.first() else { return news };
        let text = format!("{}: {}.", metres(first.along), together(&ahead));
        news.push(News { text, look: ahead.iter().find_map(|a| a.look), at: ahead.iter().map(|a| a.at).collect(), kind: word(first.kind), metres: Some(first.along), degrees: None });
        for a in ahead {
            self.told.push(Told { kind: a.kind, at: self.metric(a.at), key: a.key, heading, time: f.time });
        }
        news
    }

    /// The most likely street. Changes only after several positions in a row speak for it.
    fn which_street(&mut self, tiles: &[Arc<Tile>], me: (f32, f32), moving: bool) -> Option<String> {
        let f = self.fix?;
        let sigma = f.accuracy.clamp(5.0, 20.0);
        let mut best: Option<(f32, &str)> = None;
        let mut mine = f32::MAX;
        for l in tiles.iter().flat_map(|t| &t.lines).filter(|l| !l.name.is_empty() && l.way != Way::Steps) {
            let points: Vec<(f32, f32)> = l.points.iter().map(|p| self.metric(*p)).collect();
            for w in points.windows(2) {
                let (d, line) = distance(me, w[0], w[1]);
                if l.name == self.street {
                    mine = mine.min(d);
                }
                if d > 30.0 {
                    continue;
                }
                let mut cost = d / sigma;
                if let Some((h, _)) = self.heading {
                    cost += slant(h, line) / 45.0;
                    // Whoever crosses a street or waits at a corner is not on another street yet.
                    if l.name != self.street && (!moving || slant(h, line) > 35.0) {
                        continue;
                    }
                }
                if l.name != self.street {
                    cost += 0.7;
                }
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, &l.name));
                }
            }
        }
        if mine > 45.0 {
            self.street.clear();
        }
        let name = best?.1;
        if name == self.street {
            self.rival.1 = 0;
            return None;
        }
        if self.rival.0 != name {
            self.rival = (name.to_string(), 0);
        }
        self.rival.1 += 1;
        if self.rival.1 < if self.street.is_empty() { 3 } else { 5 } {
            return None;
        }
        self.street = name.to_string();
        self.rival.1 = 0;
        Some(format!("Now on {}.", self.street))
    }

    /// Everything that matters in walking direction, the nearest first. `all` includes driveways.
    fn ahead(&self, tiles: &[Arc<Tile>], me: (f32, f32), heading: f32, reach: f32, all: bool) -> Vec<Ahead> {
        let (hx, hy) = heading.to_radians().sin_cos();
        let relative = |p: (i32, i32)| {
            let q = self.metric(p);
            let (x, y) = (q.0 - me.0, q.1 - me.1);
            (x * hx + y * hy, x * hy - y * hx)
        };
        let side = |right: f32| if right > 0.0 { "on the right" } else { "on the left" };
        let mut out: Vec<Ahead> = vec![];
        /// A street that leaves ahead: name; left, right, straight on; metres; place.
        type Leaving<'a> = (&'a str, [bool; 3], f32, (i32, i32));
        let mut streets: Vec<Leaving> = vec![];
        for s in tiles.iter().flat_map(|t| &t.spots) {
            if matches!(s.kind, Kind::House | Kind::Place) {
                continue;
            }
            let (along, right) = relative(s.at);
            if along < 2.0 || along > reach || right.abs() > 25.0 {
                continue;
            }
            // How far beside the way something still counts. Farther away the direction gets less certain.
            let near = |metres: f32| right.abs() < metres + 0.12 * along;
            let across = |least: f32| s.road.is_none_or(|r| slant(heading, r as f32) > least);
            let minor = s.flags & map::MINOR != 0;
            let mut look = None;
            let mut key = String::new();
            let text = match s.kind {
                Kind::Crossing if across(40.0) && near(7.0) && (all || !minor) => {
                    look = (s.flags & (map::CYCLE | map::MINOR) == 0).then_some(Look::Crossing);
                    key = crossing(s, true);
                    crossing(s, s.name != self.street)
                }
                Kind::Crossing if !across(40.0) && right.abs() < 16.0 && along < 15.0 && s.flags & (map::LIGHTS | map::ZEBRA) != 0 => format!("{} a {}", side(right), crossing(s, false)),
                Kind::Rails if across(30.0) && near(6.0) => s.more.clone(),
                Kind::Stop if right.abs() < 15.0 && along < 25.0 => format!("{} {} {}", s.more, s.name, side(right)).replace("  ", " "),
                Kind::Bollard if near(3.0) && along < 15.0 => "bollard".into(),
                Kind::Gate if near(3.0) && along < 20.0 => "gate".into(),
                Kind::Obstacle if near(3.0) && along < 20.0 => "barrier".into(),
                Kind::Lift if near(6.0) => "lift".into(),
                Kind::Works if near(12.0) => "construction site".into(),
                Kind::Junction if near(12.0) && (all || !minor) => {
                    for (name, directions) in s.name.split('|').zip(s.more.split('|')).filter(|n| n.0 != self.street) {
                        let name = if !name.is_empty() { name } else if minor { "driveway" } else { "side road" };
                        for d in directions.split(' ').filter_map(|d| d.parse::<f32>().ok()) {
                            let i = match turn(d, heading) { a if a.abs() > 145.0 => continue, a if a.abs() < 35.0 => 2, a => (a > 0.0) as usize };
                            match streets.iter_mut().find(|t| t.0 == name && (t.2 - along).abs() < 30.0) {
                                Some(t) => {
                                    t.1[i] = true;
                                    if along < t.2 {
                                        (t.2, t.3) = (along, s.at);
                                    }
                                }
                                None => {
                                    let mut sides = [false; 3];
                                    sides[i] = true;
                                    streets.push((name, sides, along, s.at));
                                }
                            }
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            if key.is_empty() {
                key = text.clone();
            }
            out.push(Ahead { kind: s.kind as u8, key, text, along, at: s.at, look });
        }
        for (name, sides, along, at) in streets {
            let where_to = match sides {
                [true, true, _] => "left and right",
                [true, ..] => "on the left",
                [_, true, _] => "on the right",
                _ => "straight ahead",
            };
            out.push(Ahead { kind: Kind::Junction as u8, key: name.to_string(), text: format!("{name} {where_to}"), along, at, look: None });
        }
        for l in tiles.iter().flat_map(|t| &t.lines).filter(|l| l.way == Way::Steps) {
            let (first, last) = (l.points[0], *l.points.last().unwrap());
            let (a, b) = (relative(first), relative(last));
            let forward = a.0.hypot(a.1) < b.0.hypot(b.1);
            let ((along, right), at, end) = if forward { (a, first, b) } else { (b, last, a) };
            // Somebody who is on the steps has one end behind. The other end is not a new flight that leads back up.
            let room = 4.0 + self.fix.map_or(0.0, |f| f.accuracy * 0.5);
            let on_them = end.0 < 0.0 && l.points.windows(2).any(|w| distance(me, self.metric(w[0]), self.metric(w[1])).0 < room);
            if !on_them && along > 1.0 && along < reach && right.abs() < 10.0 {
                let inside = right.abs() < 4.0 + 0.1 * along;
                // The side comes first, because "with handrail on the left" would mean something else.
                let text = if inside { steps(l, forward) } else { format!("{} {}", side(right), steps(l, forward)) };
                out.push(Ahead { kind: STEPS, key: steps(l, forward), text, along, at, look: inside.then_some(Look::Steps) });
            }
        }
        out.sort_by(|a, b| a.along.total_cmp(&b.along));
        // Both halves of a wide road or a double track are one thing for the user.
        let mut i = 0;
        while i < out.len() {
            if out[..i].iter().any(|o| o.kind == out[i].kind && o.key == out[i].key && out[i].along - o.along < 25.0) { out.remove(i); } else { i += 1; }
        }
        out
    }

    /// Is there nothing on the map around this place? Then somebody has to know it, because a map that says nothing sounds
    /// like a street without crossings and steps.
    pub fn outside(&mut self) -> Option<String> {
        (self.fix.is_some() && self.tiles().is_empty()).then(|| format!("This place is outside of my map, which is {}.", self.map.region))
    }

    /// "Where am I?" The less certain the position is, the less is said: first no house, and then no street.
    pub fn here(&mut self) -> String {
        let Some(f) = self.fix else { return "I have no position yet.".into() };
        if let Some(why) = self.outside() {
            return why;
        }
        let tiles = self.tiles();
        let at = map::fixed(f.lat, f.lon);
        let me = self.metric(at);
        let far = |s: &&Spot| {
            let p = self.metric(s.at);
            (p.0 - me.0).hypot(p.1 - me.1)
        };
        // Positions that are worse do not say which street it is, so the last one can be from another part of the town.
        let street = if f.accuracy <= 35.0 { self.street.as_str() } else { "" };
        let nearest = |own: bool| tiles.iter().flat_map(|t| &t.spots).filter(|s| s.kind == Kind::House && (!own || s.name == street)).map(|s| (far(&s), s)).filter(|s| s.0 < 45.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let house = if f.accuracy <= 60.0 { nearest(true).or_else(|| nearest(false)) } else { None };
        // In a house nobody walks along a street, so the nearest one has to do.
        let roads = tiles.iter().flat_map(|t| &t.lines).filter(|l| !l.name.is_empty() && l.way != Way::Steps);
        let beside = |l: &Line| l.points.windows(2).map(|w| distance(me, self.metric(w[0]), self.metric(w[1])).0).fold(f32::MAX, f32::min);
        let road = || roads.map(|l| (beside(l), l)).filter(|l| l.0 < f.accuracy.max(60.0)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|l| &l.1.name);
        let mut t = match (street, house) {
            _ if f.accuracy > 150.0 => "I know only roughly where you are".to_string(),
            ("", None) => road().map_or("I know no street here".to_string(), |r| format!("Near {r}")),
            ("", Some((_, h))) => format!("Near {} {}", h.name, h.more).replace("  ", " "),
            (s, None) => s.to_string(),
            (s, Some((_, h))) if h.name == s || h.name.is_empty() => format!("{s}, near number {}", h.more),
            (s, Some((_, h))) => format!("{s}, near {} {}", h.name, h.more),
        };
        let region = self.map.belongs(at);
        if !region.is_empty() {
            t += &format!(", {region}");
        } else if self.map.areas.is_empty() && !self.map.region.is_empty() {
            t += &format!(", in the region {}", self.map.region); // a map of an older version
        }
        if let Some((h, _)) = self.heading {
            t += &format!(". You {} {}", if self.moved() >= 4.0 { "walk" } else { "look" }, compass(h));
        }
        let wrong = match f.accuracy {
            a if a < 100.0 => format!("{} meters", (a / 5.0).ceil().max(1.0) as u32 * 5),
            a if a < 1000.0 => format!("{} meters", (a / 50.0).ceil() as u32 * 50),
            a => format!("{:.0} kilometers", (a / 1000.0).ceil()),
        };
        format!("{t}. The position can be wrong by {wrong}.").replace("by 1 kilometers", "by one kilometer")
    }

    /// "What is around me?"
    pub fn around(&mut self) -> String {
        let Some(f) = self.fix else { return "I have no position yet.".into() };
        let tiles = self.tiles();
        let me = self.metric(map::fixed(f.lat, f.lon));
        let mut near: Vec<(f32, String)> = tiles.iter().flat_map(|t| &t.spots).filter(|s| matches!(s.kind, Kind::Place | Kind::Stop | Kind::Lift)).filter_map(|s| {
            let p = self.metric(s.at);
            let (x, y) = (p.0 - me.0, p.1 - me.1);
            let d = x.hypot(y);
            if d > 70.0 {
                return None;
            }
            let place = self.toward(x.atan2(y).to_degrees());
            let what = match (s.name.as_str(), s.kind) {
                ("", Kind::Lift) => "lift".into(),
                ("", _) => places::spoken(&s.more).into(),
                (name, _) => places::with_kind(name, &s.more),
            };
            (!what.is_empty()).then(|| (d, format!("{}, {} meters {place}", capital(&what), ((d / 5.0).round() as u32 * 5).max(5))))
        }).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.dedup_by(|a, b| a.1.split(',').next() == b.1.split(',').next());
        if near.is_empty() { "I know nothing with a name within 70 meters.".into() } else { near.into_iter().take(12).map(|n| n.1).collect::<Vec<_>>().join(". ") + "." }
    }

    /// "What comes next?" Also says again what was announced before.
    pub fn coming(&mut self) -> String {
        let (Some(f), Some((heading, _))) = (self.fix, self.heading) else { return "I need a few steps to know your direction.".into() };
        let tiles = self.tiles();
        let me = self.metric(map::fixed(f.lat, f.lon));
        let ahead = self.ahead(&tiles, me, heading, 90.0, true);
        let way = self.trip.as_ref().map(|t| t.rest() + " ").unwrap_or_default();
        if ahead.is_empty() {
            return way + "The map knows nothing special in the next 90 meters.";
        }
        // What lies within a few metres belongs together.
        way + &ahead.chunk_by(|a, b| b.along - a.along < 8.0).take(4).map(|g| format!("{}: {}.", metres(g[0].along), together(g))).collect::<Vec<_>>().join(" ")
    }

    /// What the map knows close ahead, for the camera: is there a crossing, are there steps?
    pub fn expects(&mut self) -> (bool, bool) {
        let (Some(f), Some((heading, _))) = (self.fix, self.heading) else { return (false, false) };
        let tiles = self.tiles();
        let me = self.metric(map::fixed(f.lat, f.lon));
        let all = self.ahead(&tiles, me, heading, 30.0, false);
        (all.iter().any(|a| a.look == Some(Look::Crossing)), all.iter().any(|a| a.look == Some(Look::Steps)))
    }
}

/// Things that lie close together in one sentence. A street that was just named is not named again for its crossing.
fn together(all: &[Ahead]) -> String {
    let mut out: Vec<String> = vec![];
    for a in all {
        let mut t = a.text.clone();
        for s in all.iter().filter(|s| s.kind == Kind::Junction as u8 && a.kind == Kind::Crossing as u8) {
            t = t.replace(&format!(" over {}", s.key), "");
        }
        out.push(if out.is_empty() { t } else { capital(&t) });
    }
    out.join(". ")
}

/// Distance from a point to a piece of a line, and the direction of that piece.
fn distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy), dx.atan2(dy).to_degrees())
}

/// Walks along a recorded track and prints what would be said, with the points on the map. For tests with real walks.
pub fn walk(map: Map, track: &[Fix]) {
    let mut g = Guide::new(map);
    let start = track.first().map_or(0.0, |f| f.time);
    let clock = std::time::Instant::now();
    let mut slowest = 0.0f64;
    for f in track {
        let t = clock.elapsed().as_secs_f64();
        let news = g.update(*f);
        slowest = slowest.max(clock.elapsed().as_secs_f64() - t);
        for n in news {
            let at: Vec<String> = n.at.iter().map(|p| format!("{:.6},{:.6}", p.0 as f64 / 1e7, p.1 as f64 / 1e7)).collect();
            println!("{:.0}\t{:.6}\t{:.6}\t{}\t{}", f.time - start, f.lat, f.lon, at.join(" "), n.text);
        }
    }
    println!("here\t{}\nnext\t{}\naround\t{}", g.here(), g.coming(), g.around());
    println!("time\t{:.3} ms per position, slowest {:.2} ms", clock.elapsed().as_secs_f64() * 1000.0 / track.len().max(1) as f64, slowest * 1000.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles() {
        assert_eq!(turn(10.0, 350.0), 20.0);
        assert_eq!(turn(350.0, 10.0), -20.0);
        assert_eq!(slant(5.0, 178.0), 7.0);
        assert_eq!(slant(90.0, 0.0), 90.0);
        assert_eq!((compass(0.0), compass(359.0), compass(100.0), compass(225.0)), ("north", "north", "east", "southwest"));
    }

    #[test]
    fn words_for_a_crossing() {
        let mut s = Spot { kind: Kind::Crossing, at: (0, 0), road: Some(0), flags: map::LIGHTS | map::SOUND | map::PAVING, name: "Am Wall".into(), more: String::new() };
        assert_eq!(crossing(&s, true), "crossing over Am Wall with traffic light, with sound signal, tactile paving");
        s.flags = 0;
        assert_eq!(crossing(&s, false), "crossing", "nobody noted whether there is a light, so nothing is said about it");
        s.flags = map::NO_LIGHTS;
        assert_eq!(crossing(&s, false), "crossing without traffic light");
        let l = Line { way: Way::Steps, flags: map::UP | map::RAIL_LEFT_OR_RIGHT, steps: 12, name: String::new(), points: vec![] };
        assert_eq!(steps(&l, true), "12 steps up, with handrail");
        assert_eq!(steps(&l, false), "12 steps down, with handrail");
    }

    #[test]
    fn what_is_around() {
        use crate::navigation::map::town::{Town, at, spot};
        let town = Town::new("around", &[], &[
            spot(Kind::Lift, 0, "", "", 10.0, 0.0),
            spot(Kind::Stop, 0, "", "subway entrance", 0.0, 20.0),
            spot(Kind::Place, 0, "", "attraction", 0.0, -20.0),
            spot(Kind::Place, 0, "Mill", "bakery", -40.0, 0.0),
        ]);
        let mut g = Guide::new(town.map());
        let (lat, lon) = at(0.0, 0.0);
        g.update(Fix { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, accuracy: 5.0, time: 0.0 });
        assert_eq!(g.around(), "Lift, 10 meters east. Subway entrance, 20 meters north. Mill, bakery, 40 meters west.", "nothing without a word for it");
    }

    #[test]
    fn where_somebody_is() {
        use crate::navigation::map::Area;
        use crate::navigation::map::town::{Town, at, line, spot};
        let area = Area { level: 8, reach: 120, name: "Milltown".into(), rings: vec![vec![at(0.0, 0.0)]] };
        let town = Town::with("here", &[line(Way::Road, 0, "Mill Lane", &[(-300.0, 0.0), (300.0, 0.0)])], &[spot(Kind::House, 0, "Mill Lane", "7", 5.0, 12.0)], &[area]);
        let here = |east: f32, north: f32, accuracy: f32| {
            let mut g = Guide::new(town.map());
            let (lat, lon) = at(east, north);
            let f = Fix { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, accuracy, time: 0.0 };
            if accuracy > 35.0 { g.update(f); } else { g.was_at(f) }
            g.here()
        };
        assert_eq!(here(0.0, 9.0, 18.0), "Near Mill Lane 7, near Milltown. The position can be wrong by 20 meters.");
        assert_eq!(here(200.0, 40.0, 50.0), "Near Mill Lane, near Milltown. The position can be wrong by 50 meters.");
        assert_eq!(here(0.0, 90.0, 120.0), "Near Mill Lane, near Milltown. The position can be wrong by 150 meters.");
        assert_eq!(here(0.0, 9.0, 900.0), "I know only roughly where you are, near Milltown. The position can be wrong by 900 meters.");
        assert_eq!(here(0.0, 9.0, 1000.0), "I know only roughly where you are, near Milltown. The position can be wrong by one kilometer.");
        // Whoever comes out of the subway is not in the street of before.
        let mut g = Guide::new(town.map());
        let mut go = |east: f32, north: f32, accuracy: f32, time: f64| {
            let (lat, lon) = at(east, north);
            g.update(Fix { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, accuracy, time });
            g.here()
        };
        let all: Vec<String> = (0..8).map(|i| go(-10.0 + 2.0 * i as f32, 1.0, 5.0, i as f64)).collect();
        assert!(all[7].starts_with("Mill Lane, near number 7, near Milltown. You walk east."), "{all:?}");
        assert_eq!(go(60.0, 100.0, 40.0, 9.0), "Near Mill Lane 7, near Milltown. You walk east. The position can be wrong by 40 meters.".replace("Near Mill Lane 7", "I know no street here"));
        assert!(go(200.0, 80.0, 30.0, 900.0).starts_with("I know no street here"));
        // Somebody without a position can still say where they live.
        assert_eq!(Guide::new(town.map()).address("mill lane 7").map(|g| (g.title(), g.exact)), Some(("Mill Lane 7".into(), true)));
    }

    #[test]
    fn distance_to_a_line() {
        let (d, a) = distance((5.0, 3.0), (0.0, 0.0), (10.0, 0.0));
        assert!((d - 3.0).abs() < 1e-5 && (a - 90.0).abs() < 1e-3);
        assert!((distance((13.0, 4.0), (0.0, 0.0), (10.0, 0.0)).0 - 5.0).abs() < 1e-5);
    }
}
