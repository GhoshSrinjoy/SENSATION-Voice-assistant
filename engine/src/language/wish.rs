//! Sentences with a place or a thing in them: "Take me to the nearest pharmacy", "Wo ist die nächste Haltestelle?",
//! "Remember this place as home". The words after the known beginning are the argument, whatever they are.

use crate::navigation::places::{clean, is_kind};
use crate::language::router::{Decision, Router, normal, polite};
use std::sync::OnceLock;

/// What somebody wants, and the place or the thing: `goto`, `find`, `remember`, `live`, `forget`, `places`, `far` or `leave`.
/// An empty argument of `goto` means the place that was named last, `home` and `start` are the ones with these names.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub tool: &'static str,
    pub argument: String,
    /// 2 can mean nothing else. 1 and 0 are also the beginning of other requests: "Go to the next song", "Is there an alarm?"
    pub sure: u8,
}

struct Pattern {
    /// Without the star.
    words: &'static str,
    open: bool,
    tool: &'static str,
    argument: &'static str,
    sure: u8,
}

/// The longest pattern first, because "take me to" is the beginning of "take me to the start".
fn patterns() -> &'static [Pattern] {
    static ALL: OnceLock<Vec<Pattern>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Pattern> = include_str!("wishes.txt").lines().filter_map(|l| l.split_once(" = ")).flat_map(|(tool, all)| {
            let (tool, sure) = tool.split_once(' ').unwrap_or((tool, "0"));
            let (tool, argument) = tool.split_once(':').unwrap_or((tool, ""));
            all.split('|').map(move |p| {
                let p = p.trim();
                Pattern { words: p.trim_end_matches('*'), open: p.ends_with('*'), tool, argument, sure: sure.parse().unwrap_or(0) }
            })
        }).collect();
        all.sort_by_key(|p| std::cmp::Reverse(p.words.len()));
        all
    })
}

/// "Where is it?" names nothing.
const NOTHING: &[&str] = &["", "it", "that", "this", "he", "she", "they", "them", "you", "we", "i", "something", "somewhere", "es", "er", "sie", "ihr", "wir", "ich", "du", "das", "was", "etwas"];
/// These are questions about the way ahead or about the own position, and not about a place.
const OTHER: &[&str] = &[
    "ahead", "in front of", "coming up", "coming", "behind me", "next to me", "beside me", "vor mir", "vor uns", "hinter mir", "neben mir", "voraus", "my location", "my position", "my current location",
    "my current position", "where i am", "where we are", "we located", "i located", "meinen standort", "meine position", "meinen aktuellen standort", "meine aktuelle position", "mein standort", "wo ich bin",
    "wo wir sind", "me on the map", "mich auf", "coordinates", "koordinaten",
];

/// The map answers these with what comes next on the way.
const NEXT: &[&str] = &[
    "crossing", "crosswalk", "junction", "intersection", "corner", "turn", "steps", "stairs", "traffic light", "kreuzung", "einmündung", "abzweigung", "ecke", "ampel", "stufen", "treppe", "überweg",
    "fußgängerüberweg", "zebrastreifen", "übergang",
];

pub fn wish(text: &str) -> Option<Wish> {
    if text.len() > 300 {
        return None;
    }
    // "Bring mich doch bitte mal zum Bahnhof"
    let n = normal(text).split(' ').filter(|w| !matches!(*w, "please" | "bitte" | "mal" | "doch" | "jetzt")).collect::<Vec<_>>().join(" ");
    let s = polite(&n);
    if let Some(p) = patterns().iter().find(|p| !p.open && p.words == s) {
        return Some(Wish { tool: p.tool, argument: p.argument.into(), sure: p.sure });
    }
    let (p, rest) = patterns().iter().filter(|p| p.open).find_map(|p| Some((p, s.strip_prefix(p.words)?)))?;
    let padded = format!(" {rest} ");
    if OTHER.iter().any(|o| padded.contains(&format!(" {o} "))) {
        return None;
    }
    let mut rest = clean(rest);
    // "Kannst du mich zum Bahnhof bringen?"
    let verb = if p.tool == "goto" { [" bringen", " führen", " leiten", " navigieren", " gehen", " laufen", " kommen"].iter().find_map(|v| rest.strip_suffix(v)) } else { None };
    if let Some(r) = verb {
        rest = r.to_string();
    } else if p.words.starts_with("mich ") {
        return None;
    } else if p.words == "hilf mir " {
        rest = rest.strip_suffix(" zu finden")?.into();
    }
    let sure = if is_kind(&rest) { 2 } else { p.sure };
    // With many words it is a story and not a place.
    if NOTHING.contains(&rest.as_str()) || rest.split(' ').count() > 4 + 2 * sure as usize {
        return None;
    }
    Some(Wish { tool: p.tool, argument: rest, sure })
}

impl Router {
    /// Like `route`, for a program that also knows ways and places: with the tools of `Wish`.
    pub fn navigate(&mut self, text: &str) -> Decision {
        let d = self.route(text);
        let place = |w: &Wish| match d.tool.as_str() {
            "none" | "around" => true,
            "look" | "where" => w.sure > 0,
            "ahead" => w.sure > 0 && !NEXT.iter().any(|n| format!(" {} ", w.argument).contains(&format!(" {n} "))),
            _ => false,
        };
        match wish(text) {
            Some(w) if w.sure == 2 || place(&w) => {
                Decision { tool: w.tool.into(), argument: w.argument, status: "propose", raw: d.raw, score: d.score }
            }
            _ => d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences() {
        for (text, tool, argument) in [
            ("Take me to the nearest pharmacy, please.", "goto", "pharmacy"),
            ("Could you please guide me to Main Street 7?", "goto", "main street 7"),
            ("Kannst du mich bitte zum Hauptbahnhof bringen?", "goto", "hauptbahnhof"),
            ("Kannst du mich zum Bahnhof?", "", ""),
            ("Ich möchte zur Post gehen", "goto", "post"),
            ("Könntest du mich bitte zum Friseur führen?", "goto", "friseur"),
            ("Hilf mir bitte, die Tür zu finden", "find", "tür"),
            ("Hilf mir beim Kochen", "", ""),
            ("Help me find my bag", "find", "bag"),
            ("Bring mich doch bitte zum Hauptbahnhof", "goto", "hauptbahnhof"),
            ("Bring mich zum Hauptbahnhof", "goto", "hauptbahnhof"),
            ("Wie komme ich zur nächsten Apotheke?", "goto", "apotheke"),
            ("Take me there!", "goto", ""),
            ("Bring mich nach Hause", "goto", "home"),
            ("Take me back.", "goto", "start"),
            ("Where is the nearest bus stop?", "find", "bus stop"),
            ("Wo gibt es hier eine Toilette?", "find", "toilette"),
            ("Is there a bakery near me?", "find", "bakery"),
            ("Remember this place as my doctor", "remember", "doctor"),
            ("Hier wohne ich.", "remember", "home"),
            ("Mein Zuhause ist hier", "remember", "home"),
            ("My home is here.", "remember", "home"),
            ("My home is at Main Street 7", "live", "main street 7"),
            ("I live here", "remember", "home"),
            ("I live at Main Street 7.", "live", "main street 7"),
            ("Ich wohne in der Osterstraße 12", "live", "osterstraße 12"),
            ("How far is it?", "far", ""),
            ("How far is it to the station?", "find", "station"),
            ("Beende die Route", "leave", ""),
        ] {
            assert_eq!(wish(text).map(|w| (w.tool, w.argument)), (!tool.is_empty()).then(|| (tool, argument.to_string())), "{text}");
        }
        for text in ["Where am I?", "What is in front of me?", "Where is it?", "", "Find", "Turn off the computer", "Is there a crossing ahead?", "Zeig mir, wo ich bin", "Find my location on the map"] {
            assert_eq!(wish(text), None, "{text}");
        }
    }

    #[test]
    fn other_requests_with_the_same_beginning() {
        for profile in ["compact", "standard"] {
            let mut r = Router::bundled(profile).unwrap();
            for (text, tool) in [
                ("Go to the next song", "next"),
                ("Is there an alarm for six on Monday?", "alarms"),
                ("I need a timer for ten minutes", "timer"),
                ("Zeig mir den Desktop", "desktop"),
                ("Go to the next bus stop", "goto"),
                ("Is there a pharmacy near me?", "find"),
                ("Where is Main Street 7?", "find"),
                ("Find the door", "find"),
                ("Where is the next pedestrian crossing along the path?", "ahead"),
                ("Wie weit ist es noch bis zur nächsten Kreuzung?", "ahead"),
                ("Wie weit ist die Osterstraße?", "find"),
            ] {
                assert_eq!(r.navigate(text).tool, tool, "{text}");
            }
        }
        // The everyday sentences stay what they are.
        for (words, _) in crate::language::router::phrases() {
            assert_eq!(wish(words), None, "{words}");
        }
    }

    #[test]
    fn every_pattern_is_there_once_and_can_be_said() {
        let mut all: Vec<(&str, bool)> = patterns().iter().map(|p| (p.words.trim(), p.open)).collect();
        assert!(all.iter().all(|p| normal(p.0) == p.0 && !p.0.is_empty()));
        all.sort();
        let twice: Vec<_> = all.windows(2).filter(|w| w[0] == w[1]).collect();
        assert!(twice.is_empty(), "{twice:?}");
    }
}
