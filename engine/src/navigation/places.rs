//! Finds a place by its kind, its name or its address, the nearest first. It only looks at the offline map,
//! so nobody learns where somebody wants to go.

use crate::navigation::map::{self, Kind, Line, Map, Spot, Way};
use crate::language::router::normal;
use std::collections::HashMap;

/// Somewhere to go.
#[derive(Debug, Clone, PartialEq)]
pub struct Goal {
    /// As it is said: "Rose Pharmacy", "Main Street 7" or "bus stop Village Green". Empty if it has no name.
    pub name: String,
    /// What it is, for example pharmacy. Empty for a house or a street.
    pub what: String,
    pub at: (i32, i32),
    /// Straight distance.
    pub metres: f32,
    /// The street of a house, to come from the right side.
    pub street: String,
    /// The point is an entrance and not just the middle of a building.
    pub door: bool,
    /// False if only a part of the request fits or the name is written differently, so it is better to ask back.
    pub exact: bool,
}

/// The spoken name of a place with its kind, unless the name says that already: "Raths-Apotheke" is a pharmacy.
pub fn with_kind(name: &str, what: &str) -> String {
    let (kind, low) = (spoken(what), name.to_lowercase());
    let own = |l: &str| l.split_once(" = ").is_some_and(|(k, all)| k.split(',').any(|k| k.trim() == what) && all.split('|').any(|w| w.trim().len() > 3 && low.contains(w.trim())));
    if kind.is_empty() || low.contains(kind) || include_str!("places.txt").lines().any(own) { name.into() } else { format!("{name}, {kind}") }
}

/// Some words of the map sound strange when they are spoken.
pub fn spoken(what: &str) -> &str {
    match what {
        "atm" => "cash machine",
        "attraction" => "", // such names speak for themselves
        "doctors" => "doctor",
        "fuel" => "petrol station",
        "townhall" => "town hall",
        "chemist" => "drugstore",
        "convenience" => "convenience store",
        "doityourself" => "hardware store",
        "clothes" | "shoes" | "books" | "pet" | "bicycle" | "electronics" | "computer" | "toys" | "sports" | "gift" | "tea" | "wine" | "beverages" | "tobacco" | "art" | "music" | "furniture" | "jewelry" => match what {
            "clothes" => "clothes shop",
            "shoes" => "shoe shop",
            "books" => "bookshop",
            "pet" => "pet shop",
            "bicycle" => "bicycle shop",
            "electronics" => "electronics shop",
            "computer" => "computer shop",
            "toys" => "toy shop",
            "sports" => "sports shop",
            "gift" => "gift shop",
            "tea" => "tea shop",
            "wine" => "wine shop",
            "beverages" => "drinks shop",
            "tobacco" => "tobacco shop",
            "art" => "art shop",
            "music" => "music shop",
            "furniture" => "furniture shop",
            _ => "jeweller",
        },
        "alcohol" => "liquor store",
        "alternative" => "alternative practitioner",
        "beauty" => "beauty salon",
        "confectionery" => "sweet shop",
        "copyshop" => "copy shop",
        "cosmetics" => "cosmetics shop",
        "government" => "government office",
        "musical instrument" => "music shop",
        "photo" => "photo shop",
        "second hand" => "second-hand shop",
        "stationery" => "stationery shop",
        "it" => "computer company",
        "car" => "car dealer",
        w => w,
    }
}

impl Goal {
    /// One name for it in a sentence.
    pub fn title(&self) -> String {
        let what = spoken(&self.what);
        if self.name.is_empty() {
            format!("the {}", if what.is_empty() { "place" } else { what })
        } else if matches!(what, "bus stop" | "tram stop" | "station" | "subway entrance") && !self.name.to_lowercase().contains(what) {
            format!("{what} {}", self.name)
        } else {
            with_kind(&self.name, &self.what)
        }
    }
}

/// How far to look for a kind of place and for a name.
const NEAR: f32 = 5_000.0;
const FAR: f32 = 12_000.0;
/// So many metres is a name worth that is written a little differently.
const SLIP: f32 = 2_000.0;

/// What the words mean on the map: "chemist's shop" and "Apotheken" are both a pharmacy.
fn kinds(words: &str) -> Option<Vec<&'static str>> {
    let line = |words: &str| include_str!("places.txt").lines().find(|l| l.split_once(" = ").is_some_and(|(_, all)| all.split('|').any(|w| w.trim() == words)));
    let more = || ["s", "es", "n", "en"].iter().find_map(|e| line(words.strip_suffix(e)?));
    let line = line(words).or_else(more).or_else(|| line(&format!("{}y", words.strip_suffix("ies")?)))?;
    Some(line.split_once(" = ")?.0.split(',').map(str::trim).collect())
}

/// Whether the words are a kind of place, such as "pharmacy" or "Haltestelle".
pub(crate) fn is_kind(words: &str) -> bool {
    kinds(words).is_some()
}

/// The longest kind of place in a request with more words: "a nice restaurant for dinner".
fn kind_within(words: &str) -> Option<Vec<&'static str>> {
    let w: Vec<&str> = words.split(' ').collect();
    (1..w.len().min(8)).rev().find_map(|n| w.windows(n).find_map(|part| kinds(&part.join(" "))))
}

/// The words of a request without articles, "nearest", "please" and "near me".
pub fn clean(words: &str) -> String {
    const FIRST: &[&str] = &[
        "the", "a", "an", "my", "some", "any", "next", "nearest", "closest", "to", "zum", "zur", "zu", "nach", "der", "die", "das", "den", "dem", "ein", "eine", "einen", "einem", "einer",
        "nächste", "nächsten", "nächster", "nächstes", "nächstem", "nächstgelegene", "nächstgelegenen", "bitte", "please", "hier",
    ];
    const LAST: &[&str] = &[
        " please", " bitte", " near me", " near here", " nearby", " around here", " from here", " here", " hier in der nähe", " in der nähe", " von hier aus", " von hier", " hier", " now", " jetzt",
    ];
    let mut s = normal(words);
    while let Some(rest) = s.split_once(' ').filter(|(w, _)| FIRST.contains(w)).map(|p| p.1.to_string()) {
        s = rest;
    }
    while let Some(rest) = LAST.iter().find_map(|l| s.strip_suffix(l)).map(str::to_string) {
        s = rest;
    }
    s
}

/// Two ways of writing the same name give the same key: Osterstr. 5, Oster Straße and osterstrasse.
fn key(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in normal(text).chars() {
        let plain = match c {
            ' ' => continue,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ą' | 'ă' => 'a',
            'ç' | 'č' | 'ć' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' => 'o',
            'ř' => 'r',
            'š' | 'ś' | 'ş' | 'ș' => 's',
            'ť' | 'ț' | 'ţ' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ž' | 'ź' | 'ż' => 'z',
            'ß' => {
                s.push('s');
                's'
            }
            c => c,
        };
        s.push(plain);
    }
    for (a, b) in [("strasse", "str"), ("street", "st"), ("road", "rd"), ("avenue", "ave"), ("ae", "a"), ("oe", "o"), ("ue", "u")] {
        if s.contains(a) {
            s = s.replace(a, b);
        }
    }
    s
}

/// Do two keys differ by only so many letters? A speech recognizer or a tired typist is seldom farther off.
fn close(a: &str, b: &str, most: usize) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let new = (last + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], new);
        }
        if row.iter().min().is_some_and(|m| *m > most) {
            return false;
        }
    }
    row[b.len()] <= most
}

/// "Main Street 7a", "7a Main Street" and "Osterstraße 7 a" are a street and a number.
fn address(words: &str) -> Option<(String, String)> {
    let mut w: Vec<&str> = words.split(' ').collect();
    let number = |s: &str| s.starts_with(|c: char| c.is_ascii_digit()) && s.len() < 6;
    let letter = |s: &str| s.len() == 1 && s.starts_with(|c: char| c.is_ascii_alphabetic());
    let n = w.len();
    let found = if n >= 2 && number(w[n - 1]) {
        w.pop()?.to_string()
    } else if n >= 3 && number(w[n - 2]) && letter(w[n - 1]) {
        let l = w.pop()?;
        format!("{}{l}", w.pop()?)
    } else if n >= 2 && number(w[0]) {
        w.remove(0).to_string()
    } else {
        return None;
    };
    Some((key(&w.join(" ")), found))
}

fn digits(number: &str) -> Option<i32> {
    number.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// How far a house number is from the wanted one. 0 is the right house. "12-16" are the numbers in between too.
fn house(number: &str, wanted: &str) -> Option<i32> {
    if number.split([';', ',', '/']).any(|n| n.replace(' ', "").eq_ignore_ascii_case(wanted)) {
        return Some(0);
    }
    let want = digits(wanted)?;
    let (a, b) = (digits(number)?, number.split_once('-').and_then(|p| digits(p.1.trim())));
    if b.is_some_and(|b| (a..=b).contains(&want)) {
        return Some(0);
    }
    Some(1 + 2 * (a - want).abs())
}

/// The number as it was asked for, if several are written in one: "12; 13".
fn single<'a>(number: &'a str, wanted: &str) -> &'a str {
    number.split([';', ',', '/']).map(str::trim).find(|n| n.replace(' ', "").eq_ignore_ascii_case(wanted)).unwrap_or(number)
}

/// The nearest point of a line.
fn nearest(l: &Line, from: (i32, i32)) -> ((i32, i32), f32) {
    let to = |p: (i32, i32)| map::offset(from, p);
    let mut best = (l.points[0], f32::MAX);
    for w in l.points.windows(2) {
        let (a, b) = (to(w[0]), to(w[1]));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = if dx == 0.0 && dy == 0.0 { 0.0 } else { (-(a.0 * dx + a.1 * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
        let d = (a.0 + t * dx).hypot(a.1 + t * dy);
        if d < best.1 {
            let between = |p: i32, q: i32| p + ((q as f64 - p as f64) * t as f64) as i32;
            best = ((between(w[0].0, w[1].0), between(w[0].1, w[1].1)), d);
        }
    }
    best
}

/// The best places for these words, at most `most`.
pub fn find(map: &mut Map, words: &str, from: (i32, i32), most: usize) -> Vec<Goal> {
    let words = clean(words);
    if words.is_empty() || most == 0 {
        return vec![];
    }
    // The second number says how well it fits, in metres that a better fit is worth.
    let mut best: Vec<(Goal, f32)> = vec![];
    let keep = |best: &mut Vec<(Goal, f32)>, g: Goal, extra: f32| {
        let rank = g.metres + extra;
        // Platforms of one stop, and shops that are on the map twice.
        if let Some(old) = best.iter_mut().find(|b| b.0.name == g.name && b.0.what == g.what && (!g.name.is_empty() || (b.0.metres - g.metres).abs() < 15.0)) {
            if rank < old.1 {
                *old = (g, rank);
            }
        } else {
            best.push((g, rank));
        }
        best.sort_by(|a, b| a.1.total_cmp(&b.1));
        best.truncate(most);
    };
    let metres = |p: (i32, i32)| {
        let o = map::offset(from, p);
        o.0.hypot(o.1)
    };
    let spot = |s: &Spot| Goal { name: s.name.clone(), what: s.more.clone(), at: s.at, metres: metres(s.at), street: String::new(), door: s.flags & map::ENTRANCE != 0, exact: true };
    let done = |best: &Vec<(Goal, f32)>, d: f32| best.len() == most && d > best[most - 1].1;

    let of_kind = |map: &mut Map, kinds: &[&str], exact: bool| -> Vec<Goal> {
        let mut best = vec![];
        map.search(from, NEAR, &mut |t, d| {
            if done(&best, d) {
                return false;
            }
            for s in t.spots.iter().filter(|s| matches!(s.kind, Kind::Place | Kind::Stop) && kinds.contains(&s.more.as_str())) {
                keep(&mut best, Goal { exact, ..spot(s) }, 0.0);
            }
            true
        });
        best.into_iter().map(|b| b.0).collect()
    };
    if let Some(kinds) = kinds(&words) {
        // Without one it can still be a name: a station can be called Rathaus where no town hall is.
        let found = of_kind(map, &kinds, true);
        if !found.is_empty() {
            return found;
        }
    }
    if matches!(words.as_str(), "elevator" | "lift" | "aufzug" | "fahrstuhl") {
        map.search(from, NEAR, &mut |t, d| {
            for s in t.spots.iter().filter(|s| s.kind == Kind::Lift) {
                keep(&mut best, Goal { what: "lift".into(), ..spot(s) }, 0.0);
            }
            !done(&best, d)
        });
        return best.into_iter().map(|b| b.0).collect();
    }
    if let Some((street, number)) = address(&words) {
        let mut found: Vec<(i32, Goal)> = vec![];
        map.search(from, FAR, &mut |t, d| {
            for s in t.spots.iter().filter(|s| s.kind == Kind::House && !s.name.is_empty()) {
                if let Some(off) = house(&s.more, &number)
                    && key(&s.name) == street
                {
                    found.push((off, Goal { name: format!("{} {}", s.name, single(&s.more, &number)), what: String::new(), street: s.name.clone(), ..spot(s) }));
                }
            }
            // The next street with the same name is in another town.
            !found.iter().any(|f| f.0 == 0 && f.1.metres < d)
        });
        found.sort_by(|a, b| (a.0, a.1.metres).partial_cmp(&(b.0, b.1.metres)).unwrap_or(std::cmp::Ordering::Equal));
        if let Some((off, mut g)) = found.into_iter().next() {
            if off > 0 {
                g.what = "the nearest number on my map".into();
                g.exact = false;
            }
            return vec![g];
        }
    }
    let want = key(&words);
    let slips = match want.chars().count() { 0..=5 => 0, 6..=9 => 1, _ => 2 };
    // The same names come again and again, so each one is compared once.
    let mut known: HashMap<String, Option<f32>> = HashMap::new();
    let mut fit = |name: &str, whole: bool| -> Option<f32> {
        let score = *known.entry(name.to_string()).or_insert_with(|| {
            let k = key(name);
            if k == want {
                Some(0.0)
            } else if want.len() >= 4 && k.starts_with(&want) {
                Some(500.0)
            } else if want.len() >= 4 && k.contains(&want) {
                Some(1000.0)
            } else if slips > 0 && close(&k, &want, slips) {
                Some(SLIP)
            } else {
                None
            }
        });
        score.filter(|s| !whole || *s == 0.0 || *s == SLIP)
    };
    map.search(from, FAR, &mut |t, d| {
        if done(&best, d) {
            return false;
        }
        for s in t.spots.iter().filter(|s| matches!(s.kind, Kind::Place | Kind::Stop) && !s.name.is_empty()) {
            if let Some(extra) = fit(&s.name, false) {
                // "Main station" is the station and not the bus stop in front of it.
                keep(&mut best, spot(s), match s.more.as_str() {
                    "station" if extra < SLIP => extra.min(200.0),
                    "bus stop" | "tram stop" | "bus station" => extra + 400.0,
                    "information" | "artwork" | "taxi" => extra + 600.0,
                    _ => extra,
                });
            }
        }
        for l in t.lines.iter().filter(|l| !l.name.is_empty() && l.way != Way::Steps) {
            if let Some(extra) = fit(&l.name, true) {
                let (at, metres) = nearest(l, from);
                keep(&mut best, Goal { name: l.name.clone(), what: String::new(), at, metres, street: l.name.clone(), door: false, exact: true }, extra);
            }
        }
        true
    });
    // A similar name only helps if nothing has the right one.
    let right = |b: &(Goal, f32)| b.1 - b.0.metres < SLIP - 1.0; // the sum is not exact
    if best.iter().any(right) {
        best.retain(right);
        return best.into_iter().map(|b| b.0).collect();
    }
    // "A nice restaurant for dinner" is at least a restaurant.
    if let Some(kinds) = kind_within(&words) {
        return of_kind(map, &kinds, false);
    }
    best.into_iter().map(|b| Goal { exact: false, ..b.0 }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        assert_eq!(clean("the nearest pharmacy, please"), "pharmacy");
        assert_eq!(clean("zur nächsten Apotheke hier in der Nähe"), "apotheke");
        assert_eq!(clean("Zum Hauptbahnhof"), "hauptbahnhof");
        assert_eq!(clean("a"), "a");
        assert_eq!(kinds("apotheke"), Some(vec!["pharmacy"]));
        assert_eq!(kinds("chemist"), Some(vec!["chemist"]));
        assert!(kinds("rose pharmacy").is_none());
        for (many, one) in [("apotheken", "apotheke"), ("pharmacies", "pharmacy"), ("restaurants", "restaurant"), ("churches", "church"), ("banken", "bank")] {
            assert_eq!(kinds(many), kinds(one), "{many}");
        }
        assert_eq!(kind_within("nice restaurant for dinner"), kinds("restaurant"));
        assert_eq!(kind_within("train station with a lift"), kinds("train station"));
        assert!(kind_within("moon base").is_none());
    }

    #[test]
    fn every_word_means_one_kind() {
        let mut all: Vec<&str> = include_str!("places.txt").lines().flat_map(|l| l.split_once(" = ").expect("kind = words").1.split('|')).map(str::trim).collect();
        assert!(all.iter().all(|w| normal(w) == *w && !w.is_empty()));
        all.sort();
        let twice: Vec<_> = all.windows(2).filter(|w| w[0] == w[1]).collect();
        assert!(twice.is_empty(), "{twice:?}");
    }

    #[test]
    fn names() {
        assert_eq!(key("Osterstr."), key("Oster Straße"));
        assert_eq!(key("Bürgermeister-Smidt-Straße"), key("buergermeister smidt strasse"));
        assert_eq!(key("Main Street"), key("main st"));
        assert_eq!(key("Café Français"), "cafefrancais");
        assert!(close("domsheide", "domsheid", 1) && !close("domsheide", "domheid", 1) && close("domsheide", "domheid", 2));
        assert!(!close("a", "abcd", 2));
    }

    #[test]
    fn addresses() {
        assert_eq!(address("osterstraße 7 a"), Some((key("Osterstraße"), "7a".into())));
        assert_eq!(address("7a main street"), Some((key("Main Street"), "7a".into())));
        assert_eq!(address("main street"), None);
        assert_eq!(address("7"), None);
        assert_eq!((house("12", "12"), house("12 A", "12a"), house("10-14", "12"), house("16", "12"), house("x", "12")), (Some(0), Some(0), Some(0), Some(9), None));
        assert_eq!((single("12; 13 a", "13a"), single("12-14", "13")), ("13 a", "12-14"));
        assert_eq!((house("12; 13", "13"), house("11,12a", "12a"), house("11/13", "12")), (Some(0), Some(0), Some(3)));
    }

    #[test]
    fn from_words_to_places() {
        use crate::navigation::map::town::*;
        let house = |street: &str, number: &str, x: f32, y: f32| spot(Kind::House, 0, street, number, x, y);
        let mut t = Town::new(
            "find",
            &[line(Way::Road, 0, "Mill Lane", &[(-400.0, 300.0), (400.0, 300.0)])],
            &[
                spot(Kind::Place, 0, "Rose Pharmacy", "pharmacy", 0.0, 400.0),
                spot(Kind::Place, 0, "", "pharmacy", 700.0, 0.0),
                spot(Kind::Place, 0, "Brandenburger Tor", "attraction", 900.0, 0.0),
                spot(Kind::Stop, 0, "Rathaus", "station", 50.0, 900.0),
                spot(Kind::Place, 0, "Bella Italia", "restaurant", 80.0, 0.0),
                house("Mill Lane", "7", 20.0, 310.0),
                house("Mill Lane", "12;13", 90.0, 310.0),
            ],
        );
        let mut find = |words: &str| -> Vec<(String, bool)> { find(&mut t.0, words, at(0.0, 0.0), 3).into_iter().map(|g| (g.title(), g.exact)).collect() };
        let one = |title: &str, exact: bool| vec![(title.to_string(), exact)];
        assert_eq!(find("die nächste Apotheke"), [("Rose Pharmacy".to_string(), true), ("the pharmacy".to_string(), true)]);
        assert_eq!(find("Mill Lane 7"), one("Mill Lane 7", true));
        assert_eq!(find("13 mill lane"), one("Mill Lane 13", true));
        assert_eq!(find("Mill Lane 9"), one("Mill Lane 7, the nearest number on my map", false));
        assert_eq!(find("Mill Lane"), one("Mill Lane", true));
        assert_eq!(find("Brandenburger Tor"), one("Brandenburger Tor", true));
        assert_eq!(find("Brandenbuger Tor"), one("Brandenburger Tor", false), "written differently");
        assert_eq!(find("Rathaus"), one("station Rathaus", true), "a kind of place that is a name here");
        assert_eq!(find("a cheap restaurant for dinner"), one("Bella Italia, restaurant", false));
        assert!(find("moon base").is_empty() && find("").is_empty());
    }

    #[test]
    fn titles() {
        let g = |name: &str, what: &str| Goal { name: name.into(), what: what.into(), at: (0, 0), metres: 0.0, street: String::new(), door: false, exact: true }.title();
        assert_eq!(g("Rose Pharmacy", "pharmacy"), "Rose Pharmacy");
        assert_eq!(g("Rose", "pharmacy"), "Rose, pharmacy");
        assert_eq!((g("Raths-Apotheke", "pharmacy"), g("Rathaus", "townhall")), ("Raths-Apotheke".into(), "Rathaus".into()));
        assert_eq!(g("", "toilets"), "the toilets");
        assert_eq!((g("", "atm"), g("Shell", "fuel")), ("the cash machine".into(), "Shell, petrol station".into()));
        assert_eq!(g("Village Green", "bus stop"), "bus stop Village Green");
        assert_eq!(g("Main Street 7", ""), "Main Street 7");
    }
}
