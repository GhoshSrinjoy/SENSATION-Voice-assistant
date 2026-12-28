//! What happens with one picture after the other: distances, names, tracks, and the one sentence that is worth saying.
//! The models run outside. For every picture: `begin`, `distances`, `names` if `wants_names`, `update`, then `say`.

use crate::vision::scene::{Ahead, Class, Say, Scene, Seen};
use crate::vision::things::{only_inside, thing};
use crate::vision::tracking::{Detection, MAX_BOXES, Track, Tracker};
use std::collections::VecDeque;

pub struct Look {
    classes: Vec<Class>,
    /// Which of them stand only in buildings, and whether the user is outside now.
    inside: Vec<bool>,
    outside: bool,
    view: f32,
    camera: f32,
    off: f32,
    /// Do distances come? Only they give warnings.
    measures: bool,
    tracker: Tracker,
    scene: Option<Scene>,
    form: (usize, usize),
    tracks: Vec<Track>,
    /// The next picture that gets names.
    due: f64,
    wanted: Option<String>,
    newest: Option<u64>,
    steps: VecDeque<f64>,
    last: Option<u64>,
    count: u32,
    /// Pictures whose names came too late to say anything about now.
    pub dropped: u32,
    pub(crate) text: String,
}

impl Look {
    /// `labels` are the names of the detector in the order of its numbers. `view_degrees` is what the camera sees along the
    /// longer side of its pictures, so it stays the same if somebody turns the camera upright. For `camera_metres` and `off`
    /// see `Scene::new`. None if one of the numbers cannot be right.
    pub fn new<S: AsRef<str>>(labels: &[S], measures: bool, view_degrees: f32, camera_metres: f32, off: f32) -> Option<Look> {
        Scene::new(view_degrees, 0.75, camera_metres, off)?;
        Some(Look {
            classes: labels.iter().map(|l| thing(l.as_ref())).collect(),
            inside: labels.iter().map(|l| only_inside(l.as_ref())).collect(),
            outside: false,
            view: view_degrees,
            camera: camera_metres,
            off,
            measures,
            tracker: Tracker::default(),
            scene: None,
            form: (0, 0),
            tracks: vec![],
            due: 0.0,
            wanted: None,
            newest: None,
            steps: VecDeque::new(),
            last: None,
            count: 0,
            dropped: 0,
            text: String::new(),
        })
    }

    /// What the camera sees along the longer side of its pictures now, in degrees. A phone with several lenses can change them
    /// on the way. Then everything begins again, because with a wrong angle the ground looks like a wall.
    pub fn sees(&mut self, view_degrees: f32) {
        if (view_degrees - self.view).abs() > 1.0 && (10.0..=150.0).contains(&view_degrees) {
            self.view = view_degrees;
            self.form = (0, 0);
        }
    }

    /// A new picture and its time in milliseconds. Returns the time to use for the rest of it, or None for a picture that is
    /// older than the last one and is left out. After a much older one everything begins again, because then it is
    /// another clock.
    pub fn begin(&mut self, mut captured: u64, width: usize, height: usize) -> Option<u64> {
        match self.newest {
            Some(n) if n > captured && n - captured < 1000 => return None,
            Some(n) if n > captured => self.form = (0, 0),
            Some(n) if n == captured => captured += 1, // some clocks stand still for some milliseconds
            _ => {}
        }
        self.newest = Some(captured);
        if self.form != (width, height) {
            let turned = |v: f32| 2.0 * ((v.to_radians() / 2.0).tan() * width as f32 / height as f32).atan().to_degrees();
            let view = if width >= height { self.view } else { turned(self.view) };
            let mut scene = Scene::new(view, height as f32 / width as f32, self.camera, self.off)?;
            for (i, c) in self.classes.iter().enumerate() {
                scene.class(i as u32, c.clone());
            }
            if let Some(before) = &self.scene {
                scene.carry(before.carried());
            }
            self.scene = Some(scene);
            self.look_for(self.wanted.clone().as_deref());
            self.form = (width, height);
            self.tracks.clear();
            self.due = 0.0;
            self.tracker.reset();
        }
        Some(captured)
    }

    /// Which way is up, as the device felt it when this picture was made: x to the right in it, y down and z ahead. So the
    /// ground is known too while something hides it. Belongs before the distances. Zeros if nobody knows.
    pub fn up(&mut self, captured: u64, up: [f32; 3]) {
        if let Some(s) = &mut self.scene {
            s.up(captured, up);
        }
    }

    /// How high the camera is above the ground, in metres, if the distances have shown it several times.
    pub fn carried(&self) -> Option<f32> {
        self.scene.as_ref().map(|s| s.carried()).filter(|c| c.sure()).map(|c| c.metres())
    }

    /// The distances of this picture. False if they do not fit, see `Scene::depth`.
    pub fn distances(&mut self, captured: u64, depth: &[f32], width: usize, height: usize) -> bool {
        self.scene.as_mut().is_some_and(|s| s.depth(captured, depth, width, height))
    }

    /// Distances matter more than names. So names get at most a third of the time.
    pub fn wants_names(&self, captured: u64) -> bool {
        captured as f64 >= self.due
    }

    /// The boxes of this picture, and when the detector began and ended.
    pub fn names(&mut self, captured: u64, begin: f64, end: f64, boxes: &[Detection]) {
        let now = end.max(captured as f64);
        self.due = if self.measures { captured as f64 + 3.0 * (now - begin) } else { 0.0 };
        let mut boxes = usable(boxes);
        if self.outside {
            // Nobody walks past a refrigerator in a street. What looks like one stays in the way, but without a name.
            boxes.retain(|b| !self.inside.get(b.class_id as usize).is_some_and(|i| *i) || self.name(b.class_id) == self.wanted.as_deref());
        }
        match self.tracker.update(now as u64, captured, &boxes) {
            Ok(tracks) => self.tracks = tracks.to_vec(),
            Err(_) => {
                self.tracks.clear();
                self.dropped += 1;
            }
        }
        self.keep_pace(captured, now);
    }

    /// Is the user certainly in a street and not in a building?
    pub fn outside(&mut self, yes: bool) {
        self.outside = yes;
    }

    /// Slow computers get longer limits for the age of a picture, instead of throwing all of them away.
    fn keep_pace(&mut self, captured: u64, now: f64) {
        if self.steps.len() == 30 {
            self.steps.pop_front();
        }
        self.steps.push_back((now - captured as f64).max(captured as f64 - self.last.unwrap_or(captured) as f64));
        self.last = Some(captured);
        self.count += 1;
        if matches!(self.count, 1 | 2 | 5 | 20) || self.count.is_multiple_of(50) {
            let mut s: Vec<f64> = self.steps.iter().copied().collect();
            s.sort_by(f64::total_cmp);
            let middle = (s[(s.len() - 1) / 2] + s[s.len() / 2]) / 2.0;
            self.tracker.pace((middle.max(0.0) as u64).min(60_000));
        }
    }

    /// Everything about this picture is there: what is in it now?
    pub fn update(&mut self, now: u64) -> &[Seen] {
        match &mut self.scene {
            Some(s) => s.update(now, &self.tracks),
            None => &[],
        }
    }

    pub fn seen(&self) -> &[Seen] {
        self.scene.as_ref().map_or(&[], |s| s.seen())
    }

    /// The one sentence that is worth saying now, see `Scene::say`.
    pub fn say(&mut self, now: u64, speaking: u32) -> Option<Say> {
        self.scene.as_mut()?.say(now, speaking)
    }

    pub fn describe(&self) -> Option<String> {
        self.scene.as_ref().map(|s| s.describe())
    }

    /// The most urgent thing in the way. None if there was no picture, `known` is 0 if nobody knows.
    pub fn ahead(&self) -> Option<Ahead> {
        self.scene.as_ref().map(|s| s.ahead())
    }

    /// Is there an answer to what is ahead? Not without distances, not if they are too old, and not if no ground is visible.
    pub fn knows_the_way(&self) -> bool {
        self.ahead().is_some_and(|a| a.known != 0)
    }

    pub fn name(&self, class_id: u32) -> Option<&str> {
        self.classes.get(class_id as usize).map(|c| c.name.as_str())
    }

    /// Can the camera find something with this name?
    pub fn finds(&self, name: &str) -> bool {
        self.classes.iter().any(|c| c.name == name)
    }

    /// Leads to a thing: its direction is said whenever it changes. None ends it. False if nobody knows the name.
    pub fn look_for(&mut self, name: Option<&str>) -> bool {
        self.wanted = name.map(String::from);
        let class = name.map(thing).and_then(|t| self.classes.iter().position(|c| c.name == t.name)).map(|i| i as u32);
        if let Some(s) = &mut self.scene {
            s.look_for(class);
        }
        name.is_none() || class.is_some()
    }
}

/// Many detectors draw a little over the edge of the picture, and that must not cost the names of everything else.
fn usable(boxes: &[Detection]) -> Vec<Detection> {
    let mut out: Vec<Detection> = boxes
        .iter()
        .filter(|b| b.confidence >= 0.0)
        .map(|b| Detection { class_id: b.class_id, confidence: b.confidence.min(1.0), xyxy: b.xyxy.map(|v| v.clamp(0.0, 1.0)) })
        .filter(|b| b.xyxy[2] > b.xyxy[0] && b.xyxy[3] > b.xyxy[1])
        .collect();
    if out.len() > MAX_BOXES {
        out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        out.truncate(MAX_BOXES);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distances that a camera 1.4 metres above a level street gives, with a post in it that is 4 metres away.
    fn street(view: f32, width: usize, height: usize) -> Vec<f32> {
        let lens = width.max(height) as f32 / 2.0 / (view.to_radians() / 2.0).tan();
        let of = |i: usize| {
            let (x, y) = ((i % width) as f32 + 0.5 - width as f32 / 2.0, (i / width) as f32 + 0.5 - height as f32 / 2.0);
            let (x, y) = (x / lens * 4.0, y / lens * 4.0); // where this ray is after 4 metres
            let post = x.abs() < 0.25 && y > -0.3 && y < 1.4;
            if post { 4.0 } else if y > 0.0 { (4.0 * 1.4 / y).min(80.0) } else { 80.0 }
        };
        (0..width * height).map(of).collect()
    }

    #[test]
    fn another_lens_sees_another_angle() {
        for (width, height) in [(224, 168), (168, 224)] {
            let mut look = Look::new(&["person"], true, 65.0, 1.4, f32::INFINITY).unwrap();
            let post = |look: &mut Look, view: f32, t: u64| {
                let t = look.begin(t, 4 * width, 4 * height).unwrap();
                assert!(look.distances(t, &street(view, width, height), width, height));
                look.update(t + 5);
                look.ahead().unwrap().metres
            };
            assert!((post(&mut look, 65.0, 0) - 4.0).abs() < 0.2);
            look.sees(65.4);
            assert_eq!(look.form, (4 * width, 4 * height), "nothing begins again because of a rounded number");
            // The wide lens of the same phone. With the old angle, every post four metres away would be an urgent warning.
            let wrong = post(&mut look, 104.0, 200);
            assert!(wrong < 2.0 && look.ahead().unwrap().level == 3, "{wrong}");
            look.sees(104.0);
            let right = post(&mut look, 104.0, 400);
            assert!((right - 4.0).abs() < 0.2, "{right}");
            look.sees(f32::NAN);
            look.sees(500.0);
            assert_eq!(look.view, 104.0, "no lens is like that");
        }
    }

    #[test]
    fn no_refrigerators_in_a_street() {
        let mut look = Look::new(&["person", "refrigerator"], false, 65.0, 1.4, f32::INFINITY).unwrap();
        let boxes = [0, 1].map(|c| Detection { class_id: c, confidence: 0.9, xyxy: [0.1 + 0.4 * c as f32, 0.2, 0.4 + 0.4 * c as f32, 0.8] });
        let mut names = |outside: bool, wanted: Option<&str>, t: u64| {
            look.outside(outside);
            look.look_for(wanted);
            for i in 0..12 {
                let t = look.begin(t + 100 * i, 640, 480).unwrap();
                look.names(t, t as f64, t as f64 + 20.0, &boxes);
                look.update(t + 20);
            }
            look.seen().iter().map(|s| s.class_id).collect::<Vec<_>>()
        };
        assert_eq!(names(false, None, 1000), [0, 1]);
        assert_eq!(names(true, None, 5000), [0]);
        assert_eq!(names(true, Some("refrigerator"), 9000), [0, 1], "somebody looks for it");
    }
}
