//! Answers a sentence in English or German, typed or recognized from speech. Never crosses a street for anybody.

use super::{Event, Kind, Navigator, Question, place};
use crate::language::safety::cannot;
use crate::navigation::clock;
use crate::navigation::map::{fixed, offset};
use crate::navigation::place::Fix;
use crate::navigation::places::Goal;
use crate::navigation::route::round;
use crate::vision::scene::capital;
use crate::vision::things::{called, is_known, thing};

const HELP: &str = "You can ask: What is in front of me? What comes next? Where am I? What is around me? \
    Where is the nearest pharmacy? Take me there. Take me to Main Street 7. How far is it? Stop the route. \
    Remember this place as home. I live at Main Street 7. Take me home. Take me back. \
    Find a chair. Stop looking. Read the text. What time is it? Repeat. Be quiet.";
const NO_POSITION: &str = "I have no position yet.";
pub(super) const NO_POSITION_INSIDE: &str = "I have no position yet. Inside of a building that can take a while. It helps to go to a window and to switch on Wi-Fi.";
const NO_PICTURE: &str = "I have no picture now, so I do not know what is in front of you.";

impl Navigator {
    /// `local` is the time of the clock on the wall as seconds since 1970. The event with the answer also arrives like all
    /// others. If it has no text, look for `question`: then the model for pictures has to answer.
    pub fn ask(&mut self, text: &str, local: i64, now: u64) -> Event {
        self.question = None;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let e = self.answer_to(&text, local, now);
        if !e.text.is_empty() {
            // What the camera sees is something else after a few seconds. Everything else is worth something until it is spoken,
            // also with a warning every three seconds. Then it takes four times as long.
            let keep = if e.text == self.what_is_there(now) { 6000 } else { 20_000 + 250 * e.text.chars().count() as u64 };
            self.reply(e.clone(), keep, now);
        }
        e
    }

    /// Somebody waits for this, so a warning only holds it up.
    fn reply(&mut self, e: Event, keep: u64, now: u64) {
        self.has_said(&e, now);
        self.voice.answer(&e.text, keep, now);
        self.publish(e);
    }

    /// The question that the model for pictures has to answer now, with the newest picture.
    pub fn question(&mut self) -> Option<Question> {
        self.question.take()
    }

    /// What the model for pictures has answered, or why it could not.
    pub fn answered(&mut self, answer: Result<&str, &str>, now: u64) -> Event {
        let e = match answer {
            Ok(text) => Event { detail: "picture".into(), ..Event::new(Kind::Answer, text, 2) },
            Err(why) => Event::new(Kind::Problem, why, 2),
        };
        self.reply(e.clone(), 30_000, now);
        e
    }

    fn answer_to(&mut self, text: &str, local: i64, now: u64) -> Event {
        let low = text.to_lowercase();
        if text.is_empty() {
            return nothing();
        }
        if let Some(why) = cannot(text) {
            return answer(why);
        }
        if begins(&low, &["stop looking", "stop searching", "cancel", "nevermind", "never mind", "hör auf zu suchen", "abbrechen"]) {
            self.look_for(None);
            return answer("I stopped looking.");
        }
        if text.len() > 1024 {
            return answer("That was too long for me.");
        }
        let d = self.router.navigate(text);
        let (tool, argument) = (d.tool.as_str(), d.argument.as_str());
        let see = self.set.camera && says(&low, &["camera", "see", "kamera", "siehst"]);
        match tool {
            "find" => return self.find(argument, now),
            "goto" => return self.go(argument, now),
            "remember" | "forget" | "places" => return self.remember(tool, argument, now),
            "live" => return self.live(argument),
            "far" => return answer(self.guide.as_ref().map_or(self.set.words.no_map.into(), |g| g.rest())),
            "leave" => return self.leave(),
            "guideoff" if self.guide.as_ref().is_some_and(|g| g.trip().is_some()) => return self.leave(),
            "guideon" | "guideoff" => {
                self.guiding = tool == "guideon";
                return answer(if self.guiding { "I announce what the map expects." } else { "The map is quiet now. The camera still warns." });
            }
            "look" if self.set.eye && describes(&low) => return self.picture_model(None, false, now),
            "look" if self.set.eye && asks_about_a_detail(&low) => return self.picture_model(Some(text.into()), false, now),
            "readphoto" | "readwindow" | "photo" | "screen" if self.set.eye => return self.picture_model(None, tool.starts_with("read"), now),
            "readphoto" | "readwindow" => return answer(self.set.words.no_text),
            "look" | "photo" | "screen" => return answer(self.what_is_there(now)),
            "repeat" => return answer(if self.said.is_empty() { "I have said nothing yet." } else { &self.said }),
            "stop" | "end" | "mute" => {
                self.voice.stop();
                self.look_for(None);
                return nothing();
            }
            "help" if self.set.eye => return answer(HELP),
            "help" => return answer(HELP.replace(" Read the text.", "")),
            "time" => return answer(format!("It is {}.", clock::spoken_time(local))),
            "date" => return answer(format!("It is {}.", clock::spoken_date(local))),
            "battery" if self.battery.is_some() => {
                let (percent, charging) = self.battery.unwrap_or_default();
                return answer(format!("The battery has {percent} percent {}.", if charging { "and is charging" } else { "left" }));
            }
            "none" => {
                let asks = text.ends_with('?') || begins(&low, &["what", "which", "who", "how", "is", "are", "does", "was", "welche", "wer", "wie", "ist", "sind"]);
                if self.set.eye && self.current(now) && asks {
                    return self.picture_model(Some(text.into()), false, now);
                }
                return answer("I did not understand that. Say help to hear what I know.");
            }
            "ahead" | "next" | "around" | "where" => {}
            _ if self.set.alone => return answer("I cannot do that on a walk. Say help to hear what I know."),
            _ => return Event { detail: d.tool.clone(), proposal: Some(d), ..nothing() },
        }
        if (!see || tool == "where")
            && let Some(why) = self.off_the_map()
        {
            return answer(why);
        }
        let last = self.last(now);
        match (&mut self.guide, tool) {
            (Some(g), "ahead" | "next") => answer(match last {
                Some((_, age)) if age <= 30_000 => g.coming(),
                Some(_) => "I have no position now, so I do not know what comes next.".into(),
                None => NO_POSITION_INSIDE.into(),
            }),
            (Some(g), "around") if !see => {
                let Some((fix, age)) = last else { return answer(NO_POSITION_INSIDE) };
                g.was_at(fix);
                answer(ago(age) + &g.around())
            }
            (Some(_), "where") => self.where_am_i(now),
            _ if self.set.camera && tool != "where" => answer(self.what_is_there(now)),
            _ => answer(self.set.words.no_map),
        }
    }

    /// The last position and how many milliseconds ago that was. It can be from before the walk.
    fn last(&self, now: u64) -> Option<(Fix, u64)> {
        let since = |t: u64| now.saturating_sub(t);
        self.fix.zip(self.fixed_at).map(|(f, t)| (f, since(t))).or(self.before.map(|(f, t, age)| (f, since(t) + age)))
    }

    /// Also inside of a house, where the last position may be some minutes old.
    fn where_am_i(&mut self, now: u64) -> Event {
        let (Some((fix, age)), Some(guide)) = (self.last(now), &mut self.guide) else { return answer(NO_POSITION_INSIDE) };
        guide.was_at(fix);
        let mut text = guide.here();
        let here = fixed(fix.lat, fix.lon);
        let far = |at: (i32, i32)| {
            let (x, y) = offset(here, at);
            x.hypot(y)
        };
        let near = self.places.iter().map(|p| (far(p.1), &p.0)).filter(|p| p.0 < 25.0 + fix.accuracy.min(75.0)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, name)) = near {
            text = format!("You are near {name}. {text}");
        }
        answer(ago(age) + &text)
    }

    fn what_is_there(&self, now: u64) -> String {
        if !self.set.camera {
            "I have no camera.".into()
        } else if self.looked == 0 {
            "I have no picture yet.".into()
        } else {
            self.look.as_ref().filter(|_| self.current(now)).and_then(|l| l.describe()).unwrap_or(NO_PICTURE.into())
        }
    }

    fn picture_model(&mut self, question: Option<String>, read: bool, now: u64) -> Event {
        if !self.current(now) {
            return answer(self.what_is_there(now));
        }
        self.question = Some(Question { text: question, read });
        Event { detail: "picture".into(), ..nothing() }
    }

    /// What the camera calls this thing, if it can find it.
    pub(super) fn camera_name(&self, words: &str) -> Option<String> {
        let look = self.look.as_ref().filter(|l| l.ahead().is_some())?;
        let (name, other) = (called(words), thing(called(words)).name);
        [name, singular(name), &other].into_iter().find(|n| look.finds(n)).map(String::from)
    }

    /// The camera looks for things that are here, and the map for places that are farther away.
    fn find(&mut self, words: &str, now: u64) -> Event {
        let (known, on_the_map) = (self.camera_name(words), on_the_map(words));
        let places = match &mut self.guide {
            Some(g) if on_the_map && self.fix.is_some() => g.find(words, 3).unwrap_or_default(),
            _ => vec![],
        };
        if known.is_some() {
            self.look_for(known.as_deref());
        }
        let ago = self.last(now).map_or(String::new(), |l| ago(l.1));
        if let Some((first, _)) = places.first() {
            self.found = Some(as_said(first));
            let all: Vec<String> = places.iter().map(|(g, side)| format!("{}, {} {}", g.title(), about(g.metres), toward(side))).collect();
            let more: String = all[1..].iter().map(|a| format!("Then {a}. ")).collect();
            let text = format!("{}. {more}To go to {}, say: take me there.", all[0], if all.len() > 1 { "the first one" } else { "it" });
            let text = if first.exact { capital(&text) } else { format!("I find nothing with the name {words}, but this: {text}") };
            let too = known.map_or(String::new(), |k| format!(" The camera looks for a {k} too."));
            return Event { detail: "places".into(), ..answer(ago + &text + &too) };
        }
        if let Some(k) = known {
            return answer(format!("I am looking for the {k}. Turn slowly. Say stop looking to end this."));
        }
        if self.set.eye && self.current(now) {
            return self.picture_model(Some(format!("Where in the picture is the {words}? Say left, right or middle.")), false, now);
        }
        let map = self.guide.is_some() && on_the_map;
        if map && let Some(why) = self.off_the_map() {
            return answer(why);
        }
        if map && self.fix.is_some() {
            return answer(format!("I find nothing with the name {words} on the map."));
        }
        if self.look.as_ref().is_none_or(|l| l.ahead().is_none()) {
            return answer(if map { NO_POSITION.into() } else { self.what_is_there(now) });
        }
        answer(format!("I do not know how to recognize {words}.{}", if map { " Without a position I cannot look on the map either." } else { "" }))
    }

    /// Plans the way to a place. No words mean the one that was found last.
    fn go(&mut self, words: &str, now: u64) -> Event {
        let route = |t: String| Event { detail: "route".into(), ..answer(t) };
        let plain = without_steps(words);
        let saved = self.places.iter().find(|p| p.0 == plain).map(|p| place(&p.0, p.1));
        if !plain.is_empty() && saved.is_none() && !on_the_map(plain) || self.guide.is_none() && self.camera_name(plain).is_some() {
            return self.find(plain, now);
        }
        if let Some(why) = self.off_the_map() {
            return route(why);
        }
        let Some(guide) = &mut self.guide else { return route(self.set.words.no_map.into()) };
        if self.fix.is_none() {
            return route(NO_POSITION.into());
        }
        let known = saved.or_else(|| match plain {
            "start" => self.start.clone(),
            "" => self.found.clone(),
            _ => None,
        });
        let place = match (known, plain) {
            (Some(p), _) => p,
            (None, "home") => return route("I do not know where your home is. When you are there, say: remember this place as home.".into()),
            (None, "") => return route("Which place? Say for example: take me to the nearest pharmacy.".into()),
            _ => match guide.find(plain, 1).unwrap_or_default().first() {
                Some((g, _)) => as_said(g),
                None => return route(format!("I find nothing with the name {plain} on the map.")),
            },
        };
        self.found = Some(place.clone());
        if !place.exact && !plain.is_empty() {
            return route(format!("I find nothing with the name {plain}. Do you mean {}, {} away? Then say: take me there.", place.title(), about(place.metres)));
        }
        let text = guide.go(&place, self.set.no_steps || plain != words).unwrap_or_else(|why| why);
        route(self.last(now).map_or(String::new(), |l| ago(l.1)) + &text)
    }

    fn leave(&mut self) -> Event {
        let going = self.guide.as_mut().filter(|g| g.trip().is_some()).map(|g| g.leave()).is_some();
        let text = if going { "I stopped the way. The map still announces what comes." } else { "I am not guiding you to a place." };
        Event { detail: "route".into(), ..answer(text) }
    }

    fn remember(&mut self, tool: &str, name: &str, now: u64) -> Event {
        let places = |t: String| Event { detail: "places".into(), ..answer(t) };
        if tool == "places" {
            let all: Vec<&str> = self.places.iter().map(|p| p.0.as_str()).collect();
            return places(if all.is_empty() { "You have not saved a place. Say for example: remember this place as home.".into() } else { format!("I know these places: {}.", all.join(", ")) });
        }
        if tool == "forget" {
            return places(if self.place(name, None) { format!("I have forgotten {name}.") } else { format!("I know no place with the name {name}.") });
        }
        let Some(fix) = self.fix.filter(|_| self.fixed_at.is_some_and(|t| now.saturating_sub(t) <= 10_000)) else {
            return places(NO_POSITION.into());
        };
        if fix.accuracy > 80.0 {
            return places("The position is too inaccurate now. Please try it again outside. Or say your address, for example: I live at Main Street 7.".into());
        }
        self.place(name, Some((fix.lat, fix.lon)));
        let better = if fix.accuracy > 25.0 { " Outside it gets better, so you can say this again there." } else { "" };
        places(format!("I remember this place as {name}. It can be wrong by {} meters.{better}", round(fix.accuracy)))
    }

    /// "I live at Main Street 7." An address is exact, also for somebody who sits at home and has no good position there.
    fn live(&mut self, words: &str) -> Event {
        let places = |t: String| Event { detail: "places".into(), ..answer(t) };
        let Some(guide) = &mut self.guide else { return answer(self.set.words.no_map) };
        // Only a house is a home. A shop can have the name of the town, and a street can be long.
        match guide.address(words).filter(|g| !g.street.is_empty() && g.name != g.street) {
            Some(g) if g.exact => {
                self.place("home", Some((g.at.0 as f64 / 1e7, g.at.1 as f64 / 1e7)));
                places(format!("I remember {} as your home. When you are outside, say: take me home.", g.title()))
            }
            Some(g) => places(format!("I find nothing with the name {words}. Do you mean {}? Then say: I live at {}.", g.title(), g.title())),
            None if words.contains(|c: char| c.is_ascii_digit()) => places(format!("I find nothing with the name {words} on the map.")),
            None => places("For that I need the street and the number of the house. Say for example: I live at Main Street 7.".into()),
        }
    }
}

/// Nobody can hear that a position is old. So an answer that belongs to an old one begins with this.
fn ago(age: u64) -> String {
    let time = match (age + 30_000) / 60_000 {
        _ if age <= 15_000 => return String::new(),
        0 | 1 => "a minute".to_string(),
        m if m < 90 => format!("{m} minutes"),
        m => format!("{} hours", (m + 30) / 60),
    };
    format!("I have no position now, but I had one {time} ago. ")
}

fn answer(text: impl Into<String>) -> Event {
    Event::new(Kind::Answer, text, 2)
}

fn nothing() -> Event {
    Event::new(Kind::Answer, "", 0)
}

/// The same place with one name for sentences.
fn as_said(g: &Goal) -> Goal {
    Goal { name: g.title(), what: String::new(), ..g.clone() }
}

fn singular(word: &str) -> &str {
    word.strip_suffix('s').unwrap_or(word)
}

/// Doors and chairs are looked for with the camera only, whether there is one or not.
fn on_the_map(words: &str) -> bool {
    // The camera knows these too, but the map knows them farther away. A bank can also be one for sitting, in German.
    const ALSO: [&str; 7] = ["toilet", "elevator", "taxi", "train", "bus", "bus stop", "bank"];
    let name = called(words);
    ALSO.contains(&words) || ALSO.contains(&name) || !is_known(name) && !is_known(singular(name))
}

fn toward(side: &str) -> String {
    match side {
        "ahead" | "behind you" => side.into(),
        "left" | "right" => format!("to your {side}"),
        _ => format!("to the {side}"),
    }
}

fn about(metres: f32) -> String {
    if metres >= 1000.0 { format!("{:.1} kilometers", metres / 1000.0) } else { format!("{} meters", round(metres)) }
}

/// The place in "the station without steps".
fn without_steps(words: &str) -> &str {
    [" without steps", " without stairs", " without any steps", " without any stairs", " ohne treppe", " ohne treppen", " ohne stufen"].iter().find_map(|e| words.strip_suffix(e)).unwrap_or(words)
}

/// Where the first of these phrases ends as whole words, from this place on.
fn after(text: &str, from: usize, phrases: &[&str]) -> Option<usize> {
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let whole = |a: usize, z: usize| !letter(text[..a].chars().next_back()) && !letter(text[z..].chars().next());
    phrases.iter().filter_map(|p| text[from..].match_indices(p).map(|(i, _)| (from + i, from + i + p.len())).find(|(a, z)| whole(*a, *z))).map(|(_, z)| z).min()
}

fn says(text: &str, phrases: &[&str]) -> bool {
    after(text, 0, phrases).is_some()
}

fn begins(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| text.starts_with(p) && after(text, 0, &[p]) == Some(p.len()))
}

fn describes(text: &str) -> bool {
    says(text, &["describe"]) || text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with("beschreib"))
}

/// Only a model that answers questions about a picture knows this. The list of what is in the way does not say it.
fn asks_about_a_detail(text: &str) -> bool {
    const DETAILS: [&str; 34] = [
        "color", "colour", "farbe", "what is this", "what is that", "what's this", "what's that", "what are these", "what are those", "was ist das", "was ist dies", "was sind das", "how many", "wie viele", "kind of", "sort of",
        "type of", "was für", "look like", "looks like", "sieht das aus", "doing", "macht", "wearing", "trägt", "holding", "hält", "halte ich", "open", "closed", "offen", "geschlossen", "written", "steht auf",
    ];
    begins(text, &["who", "whose", "wer", "wessen"]) || says(text, &DETAILS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details() {
        for t in ["what color is the car?", "who is standing there?", "was ist das?", "wie viele leute sind da?", "is the door open?", "was macht die person?", "what kind of shop is this?"] {
            assert!(asks_about_a_detail(t), "{t}");
        }
        for t in ["what is in front of me?", "what do you see?", "was ist vor mir?", "is there a bench?", "what does the camera see?", "was siehst du?", "what is on my right?"] {
            assert!(!asks_about_a_detail(t), "{t}");
        }
    }

    #[test]
    fn words_and_distances() {
        assert_eq!(["the station without steps", "zur post ohne treppen", "without steps", ""].map(without_steps), ["the station", "zur post", "without steps", ""]);
        assert!(begins("cancel that", &["cancel"]) && !begins("cancellation", &["cancel"]) && describes("bitte beschreibe das bild"));
        assert!(on_the_map("bank") && on_the_map("aufzug") && on_the_map("pharmacy") && !on_the_map("tür") && !on_the_map("chairs"));
        assert_eq!([about(3.0), about(47.0), about(994.0), about(1249.0)], ["5 meters", "45 meters", "990 meters", "1.2 kilometers"]);
        assert_eq!((toward("left"), toward("north-east"), capital("über mir")), ("to your left".into(), "to the north-east".into(), "Über mir".into()));
    }
}
