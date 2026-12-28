//! Everything together: what the camera sees, what the map expects, what somebody asks, and which sentence comes first.
//!
//! It has no clock, no threads and no devices of its own. Whoever uses it passes the time in milliseconds, feeds pictures,
//! positions and questions, lets the voice of the device carry out what `order` returns, and shows what `event` returns.
//! So the same navigator runs in a terminal, on a phone and in a test.
//!
//! It tells what the map expects and what the camera recognizes. It never tells that a way is free or that somebody can
//! cross. If the camera, the position or the light fails, it says so, because silence must not sound like safety.

mod answers;
mod trouble;
mod voice;

use crate::language::router::{Decision, Router};
use crate::navigation::guide::{self, Guide, News};
use crate::navigation::map::fixed;
use crate::navigation::place::Fix;
use crate::navigation::places::Goal;
use crate::vision::look::Look;
use crate::vision::ways::usual;
use std::collections::VecDeque;
use std::io;
use trouble::{TROUBLES, Trouble, Which};
pub use voice::Order;
use voice::Voice;

/// Milliseconds. Older distances say nothing about now, so they give no warnings.
pub const FRESH: f64 = 700.0;
/// What the camera saw before that is no answer to a question about now.
const CURRENT: u64 = 3000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Camera = 0,
    Map = 1,
    Answer = 2,
    Status = 3,
    Problem = 4,
}

/// Something to say or show.
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: Kind,
    /// 0 for a screen only, 1 worth knowing, 2 important, 3 a warning that interrupts.
    pub level: u32,
    pub text: String,
    /// The direction, negative is left.
    pub degrees: Option<f32>,
    /// What kind of news of the map, or what kind of answer.
    pub detail: String,
    /// A command that this navigator does not carry out, such as an alarm: the program around it can.
    pub proposal: Option<Decision>,
}

impl Event {
    fn new(kind: Kind, text: impl Into<String>, level: u32) -> Event {
        Event { kind, level, text: text.into(), degrees: None, detail: String::new(), proposal: None }
    }

    /// Milliseconds on, off, on, ... for a phone or a vibrating belt.
    pub fn pattern(&self) -> &'static [u32] {
        match (self.kind, self.level) {
            (Kind::Answer | Kind::Status, _) => &[],
            (_, 3) => &[180, 60, 180, 60, 180],
            (_, 2) => &[220],
            _ => &[],
        }
    }
}

/// Something for the model that answers questions about a picture. Its answer belongs into `Navigator::answer`.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// None asks for a description.
    pub text: Option<String>,
    /// Read the text in the picture.
    pub read: bool,
}

/// Sentences that depend on where this runs.
pub struct Words {
    pub no_map: &'static str,
    /// What somebody can do who is outside of the map.
    pub other_map: &'static str,
    pub no_warnings: &'static str,
    pub no_text: &'static str,
    pub too_slow: &'static str,
}

pub const TERMINAL: Words = Words {
    no_map: "I have no map. Load one with: sensation map, and the name of your region.",
    other_map: "Load another one with: sensation map, and the name of this region.",
    no_warnings: "The camera names things, but it does not warn you. For that it needs distances, see sensation setup.",
    no_text: "I cannot read text with this setup. That needs: sensation setup full.",
    too_slow: "This computer is too slow now, so I cannot warn you.",
};

pub struct Settings {
    pub words: &'static Words,
    /// Is there a camera at all? Its pictures may still fail.
    pub camera: bool,
    /// Leaves out everything below level 2 from the camera.
    pub calm: bool,
    /// Plans ways without steps if there are any.
    pub no_steps: bool,
    /// Is there a model that answers questions about a picture?
    pub eye: bool,
    /// Is there no program around it that carries out other commands, such as an alarm? Then somebody hears that.
    pub alone: bool,
}

/// The parts that can stop and be started again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Part {
    Camera = 0,
    Position = 1,
}

/// How it is going, for a status line or a log.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct State {
    pub pictures: u64,
    pub too_old: u32,
    /// Could it warn right now?
    pub warns: u32,
    /// Milliseconds from a picture to its sentence: usual, and at most in 95 of 100 pictures. 0 without pictures.
    pub latency: u32,
    pub latency_95: u32,
    /// Is there a position that is not older than five seconds?
    pub position: u32,
    /// Does it lead somebody to a place?
    pub going: u32,
}

pub struct Navigator {
    set: Settings,
    router: Router,
    guide: Option<Guide>,
    look: Option<Look>,
    /// Does the position say that somebody is outside and not in a building?
    outside: bool,
    voice: Voice,
    events: VecDeque<Event>,
    troubles: [Trouble; TROUBLES],
    /// Places that somebody has named, such as home.
    places: Vec<(String, (i32, i32))>,
    /// Counts up whenever these places change, so that somebody can save them.
    pub changes: u32,
    question: Option<Question>,
    /// Percent, and whether it is charging. After `low` percent somebody has heard about it.
    battery: Option<(u32, bool)>,
    low: u32,
    /// The last sentence, and when there was one that did not come from the camera.
    said: String,
    said_at: Option<u64>,
    guiding: bool,
    mute: bool,
    fix: Option<Fix>,
    fixed_at: Option<u64>,
    /// The last position from before the walk, when somebody told it, and how old it was then.
    before: Option<(Fix, u64, u64)>,
    start: Option<Goal>,
    found: Option<Goal>,
    receiving: Option<u64>,
    why: String,
    measures: bool,
    told: bool,
    limit: f64,
    latency: VecDeque<f64>,
    looked: u64,
    looked_at: Option<u64>,
    /// Since when the models work on a picture.
    busy: Option<u64>,
    wanted: Option<String>,
    pub(crate) text: String,
}

/// What matters most and is always the same, so that a voice can prepare it: the usual warnings, and why there are none.
pub fn warnings() -> Vec<String> {
    crate::vision::scene::warnings().chain(trouble::warnings()).collect()
}

impl Navigator {
    pub fn new(set: Settings) -> io::Result<Navigator> {
        Ok(Navigator {
            router: Router::open(None, None)?,
            guide: None,
            look: None,
            outside: false,
            voice: Voice::default(),
            set,
            events: VecDeque::new(),
            troubles: trouble::all(),
            places: vec![],
            changes: 0,
            question: None,
            battery: None,
            low: u32::MAX,
            said: String::new(),
            said_at: None,
            guiding: true,
            mute: false,
            fix: None,
            fixed_at: None,
            before: None,
            start: None,
            found: None,
            receiving: None,
            why: String::new(),
            measures: false,
            told: true,
            limit: 0.0,
            latency: VecDeque::new(),
            looked: 0,
            looked_at: None,
            busy: None,
            wanted: None,
            text: String::new(),
        })
    }

    /// Takes a map, or none. A way that is being followed ends with it.
    pub fn map(&mut self, guide: Option<Guide>) {
        self.guide = guide;
        self.found = None;
    }

    pub fn guide(&mut self) -> Option<&mut Guide> {
        self.guide.as_mut()
    }

    /// Names a place, or forgets it with None. False if nobody knows it. They belong into a file of the program, see
    /// `changes`.
    pub fn place(&mut self, name: &str, at: Option<(f64, f64)>) -> bool {
        let known = self.places.iter().position(|p| p.0 == name);
        match (known, at.map(|a| fixed(a.0, a.1))) {
            (Some(i), Some(at)) => self.places[i].1 = at,
            (None, Some(at)) => self.places.push((name.into(), at)),
            (Some(i), None) => {
                self.places.remove(i);
            }
            (None, None) => return false,
        }
        self.changes += 1;
        true
    }

    /// The places that somebody has named, with latitude and longitude.
    pub fn places(&self) -> impl Iterator<Item = (&str, f64, f64)> {
        self.places.iter().map(|(n, at)| (n.as_str(), at.0 as f64 / 1e7, at.1 as f64 / 1e7))
    }

    pub fn look(&mut self) -> Option<&mut Look> {
        self.look.as_mut()
    }

    // ---- what comes out ----

    /// The next thing to show, if there is one.
    pub fn event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    /// What the voice of the device has to do next, if there is something.
    pub fn order(&mut self) -> Option<Order> {
        self.voice.orders.pop_front()
    }

    /// Does the voice of the device speak right now? None if there is no voice. Belongs before everything that can lead to
    /// a sentence.
    pub fn speaks(&mut self, busy: Option<bool>) {
        self.voice.busy = busy;
    }

    /// Somebody talks to the device now, for example to ask something. Belongs before everything that can lead to a sentence,
    /// instead of `speaks`: then only a warning interrupts.
    pub fn listens(&mut self) {
        self.voice.listens();
    }

    /// Is there a sentence that waits for its turn? Then `tick` belongs some times in every second.
    pub fn waits(&self) -> bool {
        self.voice.waits()
    }

    /// The voice is broken, or it works again without a reason. Nobody hears that, but a screen or a belt can show it.
    pub fn voice_fails(&mut self, why: Option<&str>) {
        if self.mute != why.is_some() {
            self.mute = why.is_some();
            let e = why.map_or(Event::new(Kind::Status, "The voice works again.", 1), |w| Event::new(Kind::Problem, w, 3));
            self.publish(e);
        }
    }

    /// Gives the sentence that waits its turn, if nobody speaks any more. Belongs at least twice in every second, and not on
    /// the thread of the camera: if a model or a driver hangs, only this can say so.
    pub fn tick(&mut self, now: u64) {
        if self.busy.is_some_and(|t| now.saturating_sub(t) > CURRENT) {
            self.trouble(Which::CameraStopped, true, "The camera has stopped, because its model does not answer. I cannot warn you.", now);
        }
        let outside = self.outside && self.fixed_at.is_some_and(|t| now.saturating_sub(t) <= 10_000);
        if let Some(l) = &mut self.look {
            l.outside(outside);
        }
        self.voice.tick(now);
    }

    fn publish(&mut self, e: Event) {
        if self.events.len() == 1000 {
            self.events.pop_front(); // nobody reads them. The newest matter most
        }
        self.events.push_back(e);
    }

    fn emit(&mut self, e: Event, now: u64) {
        if e.level > 0 && !e.text.is_empty() {
            if e.kind != Kind::Status {
                self.has_said(&e, now);
            }
            self.voice.say(&e.text, e.level, true, e.kind == Kind::Map, now);
        }
        self.publish(e);
    }

    /// For what must not get lost: false if something as important is being said right now. Then it has to be tried again.
    fn tell(&mut self, e: Event, once: bool, now: u64) -> bool {
        if !self.voice.say(&e.text, e.level, false, once, now) {
            return false;
        }
        self.has_said(&e, now);
        self.publish(e);
        true
    }

    /// For somebody who asks what was said. Next to a busy street that would always be a warning, which is over already, and
    /// never the way to the station. So what the camera sees counts only if there was nothing else for a minute.
    fn has_said(&mut self, e: &Event, now: u64) {
        let seen = e.kind == Kind::Camera;
        if !seen || self.said_at.is_none_or(|t| now.saturating_sub(t) > 60_000) {
            self.said = e.text.clone();
        }
        if !seen {
            self.said_at = Some(now);
        }
    }

    /// How full the battery is, about twice in a minute. Somebody has to know before it is empty, because after that nothing
    /// warns any more, and nothing can say so.
    pub fn battery(&mut self, percent: u32, charging: bool, now: u64) {
        self.battery = Some((percent, charging));
        if charging || percent > 25 {
            self.low = u32::MAX;
        } else if let Some(mark) = [5, 10, 20].into_iter().find(|m| percent <= *m).filter(|m| *m < self.low) {
            let end = if mark < 20 { " When it is empty, nothing warns you any more." } else { "" };
            if self.tell(Event::new(Kind::Problem, format!("The battery has {percent} percent left.{end}"), 2), true, now) {
                self.low = mark;
            }
        }
    }

    // ---- positions ----

    /// A new position. False if it cannot be one.
    pub fn fix(&mut self, fix: Fix, now: u64) -> bool {
        if !(fix.lat.abs() <= 90.0 && fix.lon.abs() <= 180.0 && fix.accuracy >= 0.0 && fix.time.is_finite()) {
            return false;
        }
        self.fixed_at = Some(now);
        self.fix = Some(fix);
        if self.start.is_none() && fix.accuracy < 20.0 {
            self.start = Some(place("the start", fixed(fix.lat, fix.lon)));
        }
        let news = self.guide.as_mut().map(|g| g.update(fix)).unwrap_or_default();
        for n in news {
            let own = matches!(n.kind, "position" | "turn" | "route" | "arrival");
            if !self.guiding && !own {
                continue;
            }
            let mut more = self.confirmed(&n, now);
            if n.kind == "arrival" && self.camera_name("door").is_some() {
                self.look_for(Some("door"));
                more = " The camera looks for a door now.".into();
            }
            let level = if own || matches!(n.kind, "crossing" | "steps" | "rails") { 2 } else { 1 };
            self.emit(Event { degrees: n.degrees.map(f32::round), detail: n.kind.into(), ..Event::new(Kind::Map, n.text + &more, level) }, now);
        }
        // Somebody who has walked in a street is still there while waiting at a traffic light.
        self.outside = fix.accuracy <= 20.0 && (self.outside || self.guide.as_ref().is_some_and(Guide::walks));
        let missing = self.off_the_map().filter(|_| self.guiding);
        self.trouble(Which::OffTheMap, missing.is_some(), &missing.unwrap_or_default(), now);
        true
    }

    /// Why the map cannot say anything about this place, and what somebody can do.
    fn off_the_map(&mut self) -> Option<String> {
        let why = self.guide.as_mut()?.outside()?;
        Some(format!("{why} {}", self.set.words.other_map))
    }

    /// The camera can add what it sees right now. If it sees nothing, nothing is said about it.
    fn confirmed(&self, n: &News, now: u64) -> String {
        let wanted: &[&str] = match n.look {
            Some(guide::Look::Crossing) => &["traffic light", "crosswalk"],
            Some(guide::Look::Steps) => &["stairs", "escalator"],
            None => return String::new(),
        };
        let Some(look) = self.look.as_ref().filter(|_| self.current(now)) else { return String::new() };
        let name = look.seen().iter().filter_map(|s| look.name(s.class_id)).find(|n| wanted.contains(n));
        name.map(|n| format!(" The camera sees {}{n}.", if n == "stairs" { "" } else if n.starts_with(['a', 'e', 'i', 'o', 'u']) { "an " } else { "a " })).unwrap_or_default()
    }

    /// Where the device was before the walk, so many milliseconds ago. In a building the first new position can take long, and
    /// until then this one answers "Where am I?".
    pub fn was_at(&mut self, fix: Fix, age: u64, now: u64) {
        self.before = (fix.lat.abs() <= 90.0 && fix.lon.abs() <= 180.0 && fix.accuracy >= 0.0).then_some((fix, now, age));
    }

    /// The compass of the device in degrees from north.
    pub fn facing(&mut self, degrees: f32) {
        if let Some(g) = &mut self.guide {
            g.facing(degrees);
        }
    }

    /// What the receiver has to say about once in half a second: a position, or why there is none. `over` belongs to a
    /// recorded walk that has ended.
    pub fn received(&mut self, fix: Option<Fix>, problem: &str, over: bool, now: u64) {
        let start = *self.receiving.get_or_insert(now);
        self.trouble(Which::PositionStopped, false, "", now);
        if !problem.is_empty() {
            self.why = problem.into();
        }
        if let Some(f) = fix {
            self.why.clear();
            self.trouble(Which::NoPosition, false, "", now);
            self.fix(f, now);
        } else if !self.why.is_empty() || now - self.fixed_at.unwrap_or(start).min(now) > 15_000 && !over {
            let why = self.why.clone();
            self.trouble(Which::NoPosition, true, &why, now);
        }
    }

    // ---- the camera ----

    /// The models for the camera are ready. `labels` are the names of the detector in the order of its numbers.
    /// `measures` says whether distances come, because only they give warnings. `usual_ms` is what a picture needs on this
    /// device, 0 if nobody knows. For the rest see `Look::new`. False if one of the numbers cannot be right.
    pub fn camera<S: AsRef<str>>(&mut self, labels: &[S], measures: bool, view_degrees: f32, camera_metres: f32, off: f32, usual_ms: f64) -> bool {
        let Some(mut look) = Look::new(labels, measures, view_degrees, camera_metres, off) else { return false };
        look.look_for(self.wanted.as_deref());
        self.look = Some(look);
        self.busy = None;
        self.measures = measures;
        self.told = measures;
        self.limit = (4.0 * usual_ms).clamp(400.0, 0.85 * FRESH);
        for w in [Which::Gone, Which::Dark, Which::NoGround, Which::Slow, Which::Late] {
            self.troubles[w as usize].forget();
        }
        true
    }

    /// Belongs before every wait for a picture: somebody has to know that this camera only names things.
    pub fn watch(&mut self, now: u64) {
        if !self.told {
            self.told = self.tell(Event::new(Kind::Status, self.set.words.no_warnings, 2), true, now);
        }
    }

    /// No picture came for half a second.
    pub fn no_picture(&mut self, problem: &str, now: u64) {
        let what = if problem.is_empty() { "The camera gives no pictures." } else { problem };
        self.trouble(Which::Gone, true, &format!("{what} I see nothing now."), now);
    }

    /// A picture has come. The models run now, see `Look`, and then follows `looked`.
    pub fn picture(&mut self, now: u64) {
        self.busy = Some(now);
        self.trouble(Which::Gone, false, "", now);
    }

    /// Everything about the picture from this time is known. `blind` is `View::blind`. Returns the level of the sentence
    /// that was worth saying.
    pub fn looked(&mut self, captured: u64, blind: bool, now: u64) -> u32 {
        let Some(look) = &mut self.look else { return 0 };
        self.busy = None;
        self.looked_at = Some(now);
        let say = look.say(now, self.voice.speaking(now));
        if self.latency.len() == 200 {
            self.latency.pop_front();
        }
        self.latency.push_back(now.saturating_sub(captured) as f64);
        self.looked += 1;
        let level = say.as_ref().map_or(0, |s| s.level);
        if let Some(s) = say.filter(|s| s.level > 1 || !self.set.calm || self.wanted.is_some()) {
            let degrees = (!s.about.degrees.is_nan()).then_some(s.about.degrees);
            self.emit(Event { degrees, ..Event::new(Kind::Camera, s.text, s.level) }, now);
        }
        self.trouble(Which::CameraStopped, false, "", now);
        self.trouble(Which::Dark, blind, "", now);
        // If the camera becomes much slower than it was, for example because the device is hot, that is said too. The first
        // picture takes longer everywhere and says nothing, so it takes five of them to know.
        let typical = if self.looked >= 5 { usual(self.latency.iter().rev().take(9).copied().collect()) } else { 0.0 };
        let much = |most: f64, told: u32| typical > most * if told > 0 { 0.8 } else { 1.0 };
        let hopeless = self.measures && much(FRESH, self.troubles[Which::Slow as usize].told);
        self.trouble(Which::Slow, hopeless, self.set.words.too_slow, now);
        if hopeless {
            self.troubles[Which::Late as usize].forget();
        } else {
            let late = much(self.limit, self.troubles[Which::Late as usize].told);
            self.trouble(Which::Late, late, &format!("The camera is slow now. What I say is {:.1} seconds old.", typical / 1000.0), now);
        }
        if blind || hopeless {
            self.troubles[Which::NoGround as usize].forget();
        } else if self.latency.back().is_some_and(|l| *l < FRESH) {
            // Otherwise there is no answer because it came too late.
            let nobody_knows = self.measures && !self.look.as_ref().is_some_and(|l| l.knows_the_way());
            if nobody_knows && level == 3 {
                self.troubles[Which::NoGround as usize].hurry(); // something has hidden the ground, for example a wall
            }
            self.trouble(Which::NoGround, nobody_knows, "", now);
        }
        level
    }

    /// A part has stopped and will be started again. That must be heard. Belongs some times in every second until then.
    pub fn stopped(&mut self, part: Part, why: &str, now: u64) {
        let (which, what) = match part {
            Part::Camera => (Which::CameraStopped, "camera"),
            Part::Position => (Which::PositionStopped, "position"),
        };
        match part {
            Part::Camera => (self.looked_at, self.busy) = (None, None), // nobody looks now
            Part::Position => {
                self.receiving = None;
                self.troubles[Which::NoPosition as usize].forget();
            }
        }
        self.trouble(which, true, &format!("The part for the {what} has stopped. {why}"), now);
    }

    /// Is the last picture still what the camera sees?
    fn current(&self, now: u64) -> bool {
        self.looked_at.is_some_and(|t| now.saturating_sub(t) < CURRENT)
    }

    fn look_for(&mut self, name: Option<&str>) {
        self.wanted = name.map(String::from);
        if let Some(l) = &mut self.look {
            l.look_for(name);
        }
    }

    /// The thing that the camera is looking for.
    pub fn wanted(&self) -> Option<&str> {
        self.wanted.as_deref()
    }

    /// How high somebody carries the camera, see `Look::carried`. A good beginning for the next walk.
    pub fn carried(&self) -> Option<f32> {
        self.look.as_ref().and_then(Look::carried)
    }

    pub fn state(&self, now: u64) -> State {
        let mut ages: Vec<f64> = self.latency.iter().copied().collect();
        ages.sort_by(f64::total_cmp);
        let age = |i: usize| ages.get(i).map_or(0, |a| a.round() as u32);
        State {
            pictures: self.looked,
            too_old: self.look.as_ref().map_or(0, |l| l.dropped),
            warns: (self.measures && self.current(now) && self.look.as_ref().is_some_and(|l| l.knows_the_way())) as u32,
            latency: age(ages.len() / 2),
            latency_95: age(ages.len() * 95 / 100),
            position: self.fixed_at.is_some_and(|t| now.saturating_sub(t) < 5000) as u32,
            going: self.guide.as_ref().is_some_and(|g| g.trip().is_some()) as u32,
        }
    }
}

fn place(name: &str, at: (i32, i32)) -> Goal {
    Goal { name: name.into(), what: String::new(), at, metres: 0.0, street: String::new(), door: false, exact: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Detection;
    use crate::vision::detect::OFF;

    fn navigator(camera: bool, eye: bool) -> Navigator {
        Navigator::new(Settings { words: &TERMINAL, camera, calm: false, no_steps: false, eye, alone: false }).unwrap()
    }

    /// Everything that has come out since the last time.
    fn news(nav: &mut Navigator) -> Vec<(Kind, u32, String)> {
        std::iter::from_fn(|| nav.event()).map(|e| (e.kind, e.level, e.text)).collect()
    }

    /// The distances to a level street, and to something in the way.
    fn street(metres: Option<f32>) -> Vec<f32> {
        let (w, h) = (168, 126);
        let focal = 0.5 / (65f32.to_radians() / 2.0).tan() * w as f32;
        (0..w * h)
            .map(|i| {
                let (x, y) = (((i % w) as f32 + 0.5 - w as f32 / 2.0) / focal, ((i / w) as f32 + 0.5 - h as f32 / 2.0) / focal);
                let ground = if y > 0.0 { (1.4 / y).min(80.0) } else { 80.0 };
                match metres {
                    Some(m) if (x * m).abs() < 0.25 && y * m < 1.4 && y * m > -0.3 => m,
                    _ => ground,
                }
            })
            .collect()
    }

    /// One picture that takes so many milliseconds, with a person so many metres ahead or without anything.
    fn look(nav: &mut Navigator, t: u64, takes: u64, metres: Option<f32>, blind: bool) {
        nav.watch(t);
        nav.picture(t);
        let look = nav.look().unwrap();
        let t = look.begin(t, 640, 480).unwrap();
        assert!(look.distances(t, &street(metres), 168, 126));
        if look.wants_names(t) {
            let person = metres.map(|m| {
                let (wide, high) = (0.785 * 0.5 / m, 1.05 * 1.7 / m);
                Detection { class_id: 0, confidence: 0.9, xyxy: [0.5 - wide / 2.0, 0.5 - high * 0.2, 0.5 + wide / 2.0, 0.5 + high * 0.8] }
            });
            look.names(t, t as f64, (t + takes) as f64, person.as_slice());
        }
        look.update(t + takes);
        nav.looked(t, blind, t + takes);
    }

    #[test]
    fn a_problem_waits_until_it_can_be_heard() {
        let mut nav = navigator(true, false);
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        nav.speaks(Some(false));
        nav.voice.say("Careful, person ahead!", 3, true, false, 0);
        nav.no_picture("", 100);
        nav.no_picture("", 2500);
        nav.no_picture("", 2700);
        nav.no_picture("", 9000);
        assert_eq!(news(&mut nav), [], "somebody listens to a warning");
        nav.speaks(Some(false));
        nav.no_picture("The cable is out.", 9100);
        assert_eq!(news(&mut nav), [(Kind::Problem, 3, "The cable is out. I see nothing now.".into())]);
        for (t, count) in [(39_000, 0), (39_200, 1), (39_300, 0), (99_000, 0), (99_300, 1)] {
            nav.speaks(Some(false));
            nav.no_picture("", t);
            assert_eq!(news(&mut nav).len(), count, "once more, because one sentence is easily missed, and then less often: {t}");
        }
        nav.speaks(Some(false));
        nav.picture(100_000);
        nav.picture(100_100);
        assert_eq!(news(&mut nav), [(Kind::Status, 2, "The camera works again.".into())]);
        nav.no_picture("", 101_000);
        nav.no_picture("", 103_000);
        nav.picture(103_100);
        assert_eq!(news(&mut nav), [], "a short trouble is none");
    }

    #[test]
    fn pictures_warnings_and_answers() {
        let mut nav = navigator(true, false);
        assert_eq!(nav.ask("What is in front of me?", 0, 0).text, "I have no picture yet.");
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        for i in 0..70 {
            look(&mut nav, 1000 + 33 * i, 30, Some(8.0 - i as f32 / 10.0), false);
        }
        let warning = std::iter::from_fn(|| nav.event()).find(|e| e.level == 3).unwrap();
        assert_eq!((warning.kind, warning.text.as_str(), warning.pattern().len()), (Kind::Camera, "Careful, person ahead!", 5));
        assert!(warning.degrees.unwrap().abs() < 3.0);
        for i in 0..4 {
            look(&mut nav, 4000 + 100 * i, 30, Some(3.0), false);
        }
        assert!(nav.ask("Was ist vor mir?", 0, 5000).text.starts_with("Person ahead"));
        assert_eq!((nav.state(5000).warns, nav.state(5000).latency), (1, 30));
        // What the camera saw some seconds ago is no answer to a question about now.
        assert_eq!(nav.ask("What is in front of me?", 0, 7400).text, "I have no picture now, so I do not know what is in front of you.");
        assert_eq!(nav.state(7400).warns, 0);
        nav.stopped(Part::Camera, "The driver is gone.", 7500);
        assert!(nav.ask("What do you see?", 0, 7501).text.starts_with("I have no picture now"));
    }

    #[test]
    fn a_device_that_is_too_slow_says_so() {
        let mut nav = navigator(true, false);
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        for i in 0..40 {
            look(&mut nav, 1000 + 900 * i, if i % 2 == 1 { 850 } else { 640 }, None, false);
        }
        assert_eq!(news(&mut nav), [(Kind::Problem, 2, TERMINAL.too_slow.into()), (Kind::Problem, 2, TERMINAL.too_slow.into())], "and it is said again while it lasts, but not that there is no ground");
        assert_eq!(nav.state(37_000).warns, 0);
    }

    #[test]
    fn a_slow_start_is_nothing_and_a_model_that_hangs_is_heard() {
        let mut nav = navigator(true, false);
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        look(&mut nav, 1000, 2500, None, false);
        for i in 0..30 {
            look(&mut nav, 3600 + 100 * i, 30, None, false);
        }
        assert_eq!(news(&mut nav), [], "only the first picture took long");
        nav.picture(10_000);
        for t in [10_500, 12_900] {
            nav.tick(t);
        }
        assert_eq!(news(&mut nav), []);
        nav.tick(13_100);
        nav.tick(13_600);
        let hangs = "The camera has stopped, because its model does not answer. I cannot warn you.";
        assert_eq!((news(&mut nav), nav.state(13_600).warns), (vec![(Kind::Problem, 3, hangs.into())], 0));
        nav.looked(10_000, false, 30_000);
        assert_eq!(news(&mut nav).first(), Some(&(Kind::Status, 2, "The part for the camera works again.".into())));
        nav.tick(60_000);
        assert_eq!(news(&mut nav), []);
    }

    #[test]
    fn a_camera_without_distances_and_a_dark_one() {
        let mut nav = navigator(true, false);
        assert!(nav.camera(&["person"], false, 65.0, 1.4, OFF, 30.0) && !nav.camera(&["person"], true, 5.0, 1.4, OFF, 30.0));
        nav.watch(0);
        nav.watch(100);
        assert_eq!(news(&mut nav), [(Kind::Status, 2, TERMINAL.no_warnings.into())]);
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        for i in 0..40 {
            look(&mut nav, 10_000 + 100 * i, 30, None, true);
        }
        look(&mut nav, 20_000, 30, None, false);
        assert_eq!(news(&mut nav), [(Kind::Problem, 3, "The camera sees nothing. It is dark or covered.".into()), (Kind::Status, 2, "The camera sees again.".into())]);
    }

    #[test]
    fn the_model_for_pictures() {
        let mut nav = navigator(true, true);
        assert!(nav.camera(&["person"], true, 65.0, 1.4, OFF, 30.0));
        look(&mut nav, 1000, 30, None, false);
        for (text, question) in [
            ("Read the text", Question { text: None, read: true }),
            ("Describe what you see", Question { text: None, read: false }),
            ("What color is the car?", Question { text: Some("What color is the car?".into()), read: false }),
            ("Find the unicorn", Question { text: Some("Where in the picture is the unicorn? Say left, right or middle.".into()), read: false }),
        ] {
            let e = nav.ask(text, 0, 1100);
            assert_eq!((e.text.as_str(), e.level, nav.question()), ("", 0, Some(question)), "{text}");
        }
        assert_eq!((nav.answered(Ok("A red door."), 1200).level, nav.answered(Err("It has stopped."), 1300).kind), (2, Kind::Problem));
        assert_eq!(nav.ask("repeat", 0, 1400).text, "It has stopped.");
        for text in ["Is it safe to cross?", "Is the light green?", "Kommt ein Auto?"] {
            assert!(nav.ask(text, 0, 1500).text.starts_with("I cannot tell") && nav.question().is_none(), "{text}");
        }
        assert!(nav.ask("Read the text", 0, 9000).text.starts_with("I have no picture now"));
    }

    #[test]
    fn what_was_said() {
        let mut nav = navigator(true, false);
        let seen = Event::new(Kind::Camera, "Careful, person ahead!", 3);
        assert_eq!(nav.ask("Say that again", 0, 0).text, "I have said nothing yet.");
        nav.said_at = None;
        nav.emit(seen.clone(), 1000);
        assert_eq!(nav.ask("Say that again", 0, 2000).text, "Careful, person ahead!");
        let time = nav.ask("What time is it?", 9 * 3600, 3000).text;
        nav.emit(seen.clone(), 4000);
        assert_eq!((nav.ask("Say that again", 0, 5000).text, time.as_str()), (time.clone(), "It is 09:00."));
        nav.emit(seen, 66_000);
        assert_eq!(nav.ask("Say that again", 0, 67_000).text, "Careful, person ahead!", "nobody means a sentence from a minute ago");
    }

    #[test]
    fn the_battery() {
        let mut nav = navigator(false, false);
        assert_eq!(nav.ask("How much battery is left?", 0, 0).proposal.unwrap().tool, "battery");
        nav.battery(64, false, 1000);
        assert_eq!(nav.ask("How much battery is left?", 0, 1000).text, "The battery has 64 percent left.");
        news(&mut nav);
        let steps = [(21, false), (20, false), (19, false), (10, false), (9, false), (5, false), (4, true), (4, false)];
        let told: Vec<_> = steps.iter().zip(1..).flat_map(|(s, i)| {
            nav.battery(s.0, s.1, 10_000 * i);
            news(&mut nav)
        }).map(|n| n.2.split(' ').nth(3).unwrap().to_string()).collect();
        assert_eq!(told, ["20", "10", "5", "4"]);
        nav.battery(80, true, 100_000);
        assert_eq!(nav.ask("Wie voll ist der Akku?", 0, 100_000).text, "The battery has 80 percent and is charging.");
    }

    #[test]
    fn outside_of_the_map() {
        use crate::navigation::map::{Way, town::{Town, at, line}};
        let town = Town::new("outside", &[line(Way::Road, 0, "Mill Lane", &[(0.0, 0.0), (0.0, 300.0)])], &[]);
        let mut nav = navigator(false, false);
        nav.map(Some(Guide::new(town.map())));
        let mut walk = |east: f32, seconds: std::ops::Range<u64>| {
            let end = 1000 * seconds.end;
            for s in seconds {
                let (lat, lon) = at(east, 100.0 + s as f32);
                assert!(nav.fix(Fix { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, accuracy: 5.0, time: s as f64 }, 1000 * s));
                nav.speaks(None);
            }
            let told = news(&mut nav);
            let answer = nav.ask("What comes next?", 0, end).text;
            nav.speaks(None);
            (told, answer, news(&mut nav).len())
        };
        let why = format!("This place is outside of my map, which is Test. {}", TERMINAL.other_map);
        assert_eq!(walk(0.0, 0..5).0.iter().filter(|n| n.0 == Kind::Problem).count(), 0);
        assert_eq!(walk(50_000.0, 6..13), (vec![(Kind::Problem, 2, why.clone())], why, 1));
        assert!(walk(0.0, 14..22).0.contains(&(Kind::Status, 1, "I am on the map again.".into())));
    }

    #[test]
    fn at_home() {
        use crate::navigation::map::{Way, town::{Town, at, line, spot}};
        let spots = [spot(crate::navigation::map::Kind::House, 0, "Mill Lane", "7", 10.0, 100.0), spot(crate::navigation::map::Kind::Place, 0, "Milltown Bank", "bank", 20.0, 100.0)];
        let town = Town::new("home", &[line(Way::Road, 0, "Mill Lane", &[(0.0, 0.0), (0.0, 300.0)])], &spots);
        let fix = |east: f32, north: f32, accuracy: f32| {
            let (lat, lon) = at(east, north);
            Fix { lat: lat as f64 / 1e7, lon: lon as f64 / 1e7, accuracy, time: 0.0 }
        };
        let mut nav = navigator(false, false);
        assert_eq!(nav.ask("Where am I?", 0, 0).text, TERMINAL.no_map);
        nav.map(Some(Guide::new(town.map())));
        assert!(nav.ask("Where am I?", 0, 0).text.starts_with("I have no position yet. Inside of a building"));
        // Without any position an address is still exact.
        assert_eq!(nav.ask("I live at Mill Lane 7.", 0, 0).text, "I remember Mill Lane 7 as your home. When you are outside, say: take me home.");
        assert_eq!(nav.ask("I live at Hill Road 99", 0, 0).text, "I find nothing with the name hill road 99 on the map.");
        // A town and a street are no house, and the home stays what it was.
        for text in ["I live in Milltown", "I live in Mill Lane"] {
            assert_eq!(nav.ask(text, 0, 0).text, "For that I need the street and the number of the house. Say for example: I live at Main Street 7.");
        }
        assert_eq!((nav.changes, nav.ask("What comes next?", 0, 0).text), (1, super::answers::NO_POSITION_INSIDE.to_string()));
        // The phone knew a position three minutes before the walk.
        nav.was_at(fix(0.0, 100.0, 20.0), 170_000, 1000);
        let old = nav.ask("Where am I?", 0, 11_000).text;
        assert_eq!(old, "I have no position now, but I had one 3 minutes ago. You are near home. Near Mill Lane 7, in the region Test. The position can be wrong by 20 meters.");
        assert_eq!(nav.ask("What is around me?", 0, 11_000).text, "I have no position now, but I had one 3 minutes ago. Milltown Bank, 20 meters east.");
        assert_eq!(nav.ask("What comes next?", 0, 11_000).text, "I have no position now, so I do not know what comes next.");
        assert!(nav.fix(fix(0.0, 100.0, 45.0), 12_000));
        assert_eq!(nav.ask("Where am I?", 0, 13_000).text, "You are near home. Near Mill Lane 7, in the region Test. The position can be wrong by 45 meters.");
        assert_eq!(nav.ask("Remember this place as my chair", 0, 13_000).text, "I remember this place as chair. It can be wrong by 45 meters. Outside it gets better, so you can say this again there.");
        assert!(nav.fix(fix(0.0, 100.0, 95.0), 14_000) && nav.ask("Remember this place as my chair", 0, 14_000).text.starts_with("The position is too inaccurate now."));
        // In a house the last position gets old.
        let bank = nav.ask("Where is the nearest bank?", 0, 14_000).text;
        assert!(bank.starts_with("Milltown Bank, 20 meters"), "{bank}");
        assert_eq!(nav.ask("Where is the nearest bank?", 0, 314_000).text, format!("I have no position now, but I had one 5 minutes ago. {bank}"));
        assert!(nav.ask("Take me there", 0, 314_000).text.starts_with("I have no position now, but I had one 5 minutes ago. The way to Milltown Bank: "));
        assert_eq!(nav.ask("What comes next?", 0, 314_000).text, "I have no position now, so I do not know what comes next.");
        // Three kilometres from home nobody says that.
        assert!(nav.fix(fix(0.0, 3000.0, 9.0), 15_000) && !nav.ask("Where am I?", 0, 15_000).text.contains("home"));
    }

    #[test]
    fn places_and_commands_without_a_map() {
        let mut nav = navigator(false, false);
        let mut ask = |text: &str, now: u64| nav.ask(text, 1_798_448_700, now).text;
        assert_eq!([ask("What time is it?", 0), ask("which day is it", 1), ask("What do you see?", 2)], ["It is 09:05.", "It is Monday, December 28.", "I have no camera."]);
        assert_eq!([ask("Remember this place as home", 3), ask("Where am I?", 4)], ["I have no position yet.", TERMINAL.no_map]);
        assert!(nav.fix(Fix { lat: 53.0, lon: 8.0, accuracy: 6.0, time: 0.0 }, 1000) && !nav.fix(Fix { lat: 95.0, lon: 8.0, accuracy: 6.0, time: 0.0 }, 1000));
        assert_eq!(nav.ask("Remember this place as home", 0, 2000).text, "I remember this place as home. It can be wrong by 5 meters.");
        assert_eq!((nav.changes, nav.places().next()), (1, Some(("home", 53.0, 8.0))));
        assert_eq!(nav.ask("Forget the place home", 0, 3000).text, "I have forgotten home.");
        assert_eq!((nav.changes, nav.places().count()), (2, 0));
        let alarm = nav.ask("Set an alarm for seven", 0, 4000);
        assert_eq!((alarm.text.as_str(), alarm.proposal.unwrap().tool.as_str()), ("", "alarm"));
        nav.set.alone = true;
        assert!(nav.ask("Set an alarm for seven", 0, 5000).text.starts_with("I cannot do that"), "nobody else would say so");
        nav.voice_fails(Some("The voice has stopped."));
        nav.voice_fails(Some("The voice has stopped."));
        nav.voice_fails(None);
        assert_eq!(news(&mut nav).iter().rev().take(2).map(|e| e.0).collect::<Vec<_>>(), [Kind::Status, Kind::Problem]);
    }
}
