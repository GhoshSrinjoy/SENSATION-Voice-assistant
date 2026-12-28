//! From written text to the sounds of a sentence. The rule of this file: nothing is left out silently.
//! A listener who cannot see the text would never notice a missing word on a medicine box.

use super::letters::{Table, guess};

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Word(String),
    /// Letter by letter, for codes and abbreviations.
    Spell(String),
    Pause(char),
}

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

pub fn number(n: u64) -> String {
    match n {
        0..=19 => ONES[n as usize].into(),
        20..=99 => format!("{} {}", TENS[(n / 10) as usize], if n % 10 > 0 { ONES[(n % 10) as usize] } else { "" }).trim().into(),
        _ => {
            let (size, name) = [(1_000_000_000, "billion"), (1_000_000, "million"), (1000, "thousand"), (100, "hundred")].into_iter().find(|(s, _)| n >= *s).unwrap();
            let rest = n % size;
            format!("{} {name} {}", number(n / size), if rest > 0 { number(rest) } else { String::new() }).trim().into()
        }
    }
}

fn ordinal(n: u64) -> String {
    let words = number(n);
    let (head, last) = words.rsplit_once(' ').map(|(h, l)| (format!("{h} "), l)).unwrap_or((String::new(), &words));
    let last = match last {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{l}th"),
    };
    head + &last
}

const UNITS: [(&str, &str); 26] = [
    ("mg", "milligrams"), ("g", "grams"), ("kg", "kilograms"), ("ml", "milliliters"), ("l", "liters"), ("mm", "millimeters"), ("cm", "centimeters"), ("m", "meters"), ("km", "kilometers"),
    ("kb", "kilobytes"), ("mb", "megabytes"), ("gb", "gigabytes"), ("tb", "terabytes"), ("mah", "milliamp hours"), ("w", "watts"), ("kw", "kilowatts"), ("v", "volts"), ("hz", "hertz"),
    ("khz", "kilohertz"), ("mhz", "megahertz"), ("ghz", "gigahertz"), ("oz", "ounces"), ("lb", "pounds"), ("lbs", "pounds"), ("mcg", "micrograms"), ("kcal", "kilocalories"),
];
const SHORT: [(&str, &str); 10] = [
    ("dr", "doctor"), ("mr", "mister"), ("mrs", "missus"), ("vs", "versus"), ("etc", "et cetera"), ("approx", "approximately"), ("eg", "for example"), ("ie", "that is"), ("incl", "including"), ("nr", "number"),
];
const SIGNS: [(char, &str); 14] = [
    ('&', "and"), ('+', "plus"), ('=', "equals"), ('#', "number"), ('@', "at"), ('°', "degrees"), ('%', "percent"), ('€', "euros"), ('$', "dollars"), ('£', "pounds"), ('₹', "rupees"), ('<', "less than"),
    ('>', "greater than"), ('×', "times"),
];

/// Letters with accents to plain ones. None for other scripts.
fn latin(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ä' | 'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => "i",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'ő' => "o",
        'ö' | 'œ' => "oe",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'ű' => "u",
        'ü' => "ue",
        'ý' | 'ÿ' => "y",
        'ß' | 'ś' | 'š' | 'ş' | 'ș' => "s",
        'ź' | 'ż' | 'ž' => "z",
        'ł' => "l",
        'ď' | 'đ' => "d",
        'ť' | 'ţ' | 'ț' => "t",
        'ř' => "r",
        'ğ' => "g",
        _ => return None,
    })
}

fn push(out: &mut Vec<Piece>, words: &str) {
    out.extend(words.split(' ').filter(|w| !w.is_empty()).map(|w| Piece::Word(w.into())));
}

fn digits(out: &mut Vec<Piece>, d: &str) {
    for c in d.chars() {
        push(out, ONES[c.to_digit(10).unwrap_or(0) as usize]);
    }
}

/// A row of digits: a small number, a year or room number in pairs, or a code digit by digit.
fn figure(out: &mut Vec<Piece>, d: &str) {
    let n: u64 = d.parse().unwrap_or(0);
    let round = d.len() < 10 && d.ends_with("000");
    if d == "0" || (!d.starts_with('0') && (d.len() <= 3 || round)) {
        push(out, &number(n));
    } else if d.len() == 4 && !d.starts_with('0') && !d.ends_with("00") && !(2000..2010).contains(&n) {
        push(out, &number(n / 100));
        push(out, &if n % 100 < 10 { format!("oh {}", number(n % 100)) } else { number(n % 100) });
    } else if d.len() == 4 && !d.starts_with('0') {
        push(out, &if n % 1000 < 100 { number(n) } else { format!("{} hundred", number(n / 100)) });
    } else {
        digits(out, d);
    }
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

pub struct Reader {
    pub list: Table,
    pub rules: Table,
}

impl Reader {
    /// Splits text into words, codes and pauses. Every letter and digit of the text ends up in a piece.
    pub fn pieces(&self, text: &str) -> Vec<Piece> {
        let mut out = Vec::new();
        for raw in text.split_whitespace() {
            let t = raw.trim_start_matches(|c: char| !c.is_alphanumeric() && !SIGNS.iter().any(|s| s.0 == c) && c != '.' && c != '-').trim_start_matches(|c| c == '.' && !raw.starts_with('.'));
            let t = t.trim_start_matches('.');
            let core = t.trim_end_matches(|c: char| !c.is_alphanumeric() && !SIGNS.iter().any(|s| s.0 == c));
            if !core.is_empty() {
                self.token(core, &mut out);
            }
            if let Some(p) = raw[raw.len() - (t.len() - core.len()).min(raw.len())..].chars().find(|c| ".,;:!?".contains(*c)) {
                out.push(Piece::Pause(p));
            } else if core.is_empty() && raw.chars().any(|c| "–—|•·".contains(c)) {
                out.push(Piece::Pause(','));
            }
        }
        out
    }

    fn token(&self, t: &str, out: &mut Vec<Piece>) {
        let low = t.to_lowercase();
        // Addresses: say the dots, because they matter.
        let address = low.contains("://") || low.starts_with("www.") || (low.contains('@') && low.contains('.')) || [".com", ".org", ".net", ".de", ".in", ".io", ".uk"].iter().any(|e| low.ends_with(e) || low.contains(&format!("{e}/")));
        if address {
            let mut part = String::new();
            for c in low.trim_start_matches("https://").trim_start_matches("http://").chars().chain(['\0']) {
                let name = match c {
                    '.' => "dot",
                    '/' => "slash",
                    '@' => "at",
                    '-' => "dash",
                    '_' => "underscore",
                    ':' => "colon",
                    '\0' => "",
                    c if c.is_alphanumeric() => {
                        part.push(c);
                        continue;
                    }
                    _ => "",
                };
                if part == "www" {
                    out.push(Piece::Spell("www".into()));
                } else if !part.is_empty() {
                    self.token(&part, out);
                }
                part.clear();
                push(out, name);
            }
            return;
        }
        if let Some((h, m)) = t.split_once(':').filter(|(h, m)| is_digits(h) && is_digits(m) && h.len() <= 2 && m.len() == 2) {
            push(out, &number(h.parse().unwrap_or(0)));
            match m.parse::<u64>().unwrap_or(0) {
                0 => {}
                m if m < 10 => push(out, &format!("oh {}", number(m))),
                m => push(out, &number(m)),
            }
            return;
        }
        // Money: the currency is said after the number.
        if let Some(c) = t.chars().next().filter(|c| "€$£₹".contains(*c) && t.len() > c.len_utf8()) {
            self.token(&t[c.len_utf8()..], out);
            push(out, SIGNS.iter().find(|s| s.0 == c).unwrap().1);
            return;
        }
        if let Some(sign) = t.chars().find(|c| SIGNS.iter().any(|s| s.0 == *c)) {
            let (a, b) = t.split_once(sign).unwrap();
            if !a.is_empty() {
                self.token(a, out);
            }
            push(out, SIGNS.iter().find(|s| s.0 == sign).unwrap().1);
            if !b.is_empty() {
                self.token(b, out);
            }
            return;
        }
        let plain = t.replace(',', "");
        if t.contains(',') && is_digits(&plain) && t.split(',').skip(1).all(|p| p.len() == 3) && plain.len() < 13 {
            return push(out, &number(plain.parse().unwrap_or(0)));
        }
        if let Some((a, b)) = plain.split_once('.').filter(|(a, b)| is_digits(a) && is_digits(b)) {
            figure(out, a);
            push(out, "point");
            return digits(out, b);
        }
        if let Some(n) = ["st", "nd", "rd", "th"].iter().find_map(|e| low.strip_suffix(e)).filter(|n| is_digits(n) && n.len() < 5) {
            return push(out, &ordinal(n.parse().unwrap_or(0)));
        }
        if is_digits(t) {
            return figure(out, t);
        }
        // Anything joined by signs: say the parts one after the other.
        if let Some(c) = t.chars().find(|c| !c.is_alphanumeric() && !"'’".contains(*c)) {
            let known = SHORT.iter().find(|s| s.0 == low.replace('.', ""));
            if let Some(s) = known {
                return push(out, s.1);
            }
            for part in t.split(c).filter(|p| !p.is_empty()) {
                self.token(part, out);
            }
            return;
        }
        if t.bytes().any(|b| b.is_ascii_digit()) {
            return self.code(t, out);
        }
        self.word(t, &low, out);
    }

    /// Letters and digits mixed: "650mg", "covid19", "RGB745WEA7WW".
    fn code(&self, t: &str, out: &mut Vec<Piece>) {
        let mut runs: Vec<String> = Vec::new();
        for c in t.chars() {
            match runs.last_mut() {
                Some(r) if r.chars().next_back().unwrap().is_ascii_digit() == c.is_ascii_digit() => r.push(c),
                _ => runs.push(c.to_string()),
            }
        }
        if runs.len() == 2 && is_digits(&runs[0]) {
            if let Some(u) = UNITS.iter().find(|u| u.0 == runs[1].to_lowercase()) {
                figure(out, &runs[0]);
                return push(out, u.1);
            }
        }
        let long = runs.len() > 3;
        for r in runs {
            if is_digits(&r) {
                if r.len() <= 2 && !r.starts_with('0') && !long { push(out, &number(r.parse().unwrap_or(0))) } else { digits(out, &r) }
            } else if r.chars().count() > 3 || (r.chars().count() == 3 && r != r.to_uppercase() && self.list.get(&r.to_lowercase()).is_some()) {
                self.word(&r, &r.to_lowercase(), out);
            } else {
                out.push(Piece::Spell(r.to_lowercase()));
            }
        }
    }

    fn word(&self, t: &str, low: &str, out: &mut Vec<Piece>) {
        let low = low.replace('’', "'");
        if let Some(s) = SHORT.iter().find(|s| s.0 == low) {
            return push(out, s.1);
        }
        if self.list.get(&low).is_some() {
            return out.push(Piece::Word(low));
        }
        let mut plain = String::new();
        for c in low.chars().filter(|c| *c != '\'') {
            match c {
                'a'..='z' => plain.push(c),
                _ => match latin(c) {
                    Some(l) => plain.push_str(l),
                    // Another script. Say so instead of saying nothing.
                    None => return push(out, "foreign word"),
                },
            }
        }
        let caps = t.chars().count() > 1 && t.chars().all(|c| c.is_uppercase());
        if (caps && plain.len() <= 4) || !plain.bytes().any(|b| b"aeiouy".contains(&b)) {
            return out.push(Piece::Spell(plain));
        }
        out.push(Piece::Word(if low.contains('\'') { low } else { plain }));
    }

    /// The sounds of one word. Never empty.
    fn sounds_of(&self, word: &str) -> String {
        if let Some(p) = self.list.get(word) {
            return p.chars().filter(|c| !c.is_whitespace()).collect();
        }
        if let Some((base, end)) = word.split_once('\'') {
            let end = match end {
                "s" if base.ends_with(['s', 'x', 'z']) => "ɪz",
                "s" if base.ends_with(['p', 't', 'k', 'f']) => "s",
                "s" => "z",
                "ll" => "əl",
                "re" => "ɚ",
                "ve" => "əv",
                "d" => "d",
                "t" => "ənt",
                "m" => "m",
                _ => "",
            };
            return self.sounds_of(base) + end;
        }
        guess(&self.rules, word)
    }

    /// The sounds of a sentence as the voice expects them.
    pub fn sounds(&self, text: &str) -> String {
        let pieces = self.pieces(text);
        let mut out = String::new();
        let gap = |out: &mut String| {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        };
        for (i, p) in pieces.iter().enumerate() {
            match p {
                Piece::Word(w) => {
                    gap(&mut out);
                    let article = w == "a" && matches!(pieces.get(i + 1), Some(Piece::Word(_)));
                    out.push_str(&if article { "ɐ".into() } else { self.sounds_of(w) });
                }
                Piece::Spell(s) => {
                    for c in s.chars() {
                        gap(&mut out);
                        out.push_str(&self.sounds_of(&c.to_string()));
                    }
                }
                Piece::Pause(c) => out.push(if *c == ';' || *c == ':' { ',' } else { *c }),
            }
        }
        if !out.ends_with(['.', '!', '?']) {
            out.push('.');
        }
        out
    }
}

/// Cuts text into pieces short enough that the first one can be heard at once.
pub fn sentences(text: &str) -> Vec<String> {
    const LONG: usize = 160;
    let mut out: Vec<String> = Vec::new();
    let mut now = String::new();
    let words: Vec<&str> = text.split_whitespace().collect();
    for (i, w) in words.iter().enumerate() {
        if !now.is_empty() {
            now.push(' ');
        }
        now.push_str(w);
        let bare = w.trim_end_matches(['"', '\'', ')', '”', '’']);
        // "Dr." and "3." do not end a sentence.
        let short = SHORT.iter().any(|s| bare.trim_end_matches('.').eq_ignore_ascii_case(s.0)) || (bare.len() <= 3 && bare.trim_end_matches('.').chars().all(|c| c.is_ascii_digit()) && i + 1 < words.len());
        let end = bare.ends_with(['.', '!', '?', '…']) && !short;
        let full = now.len() > LONG && bare.ends_with([',', ';', ':']) || now.len() > 2 * LONG;
        if end || full {
            out.push(std::mem::take(&mut now));
        }
    }
    if !now.is_empty() {
        out.push(now);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> Reader {
        let list = "a || ˈ e ɪ\nr || ˈ ɑː ɹ\ng || d ʒˈ iː\nb || bˈ iː\nthe || ð ə\nlabel || lˈ e ɪ b ə l\nsays || sˈ ɛ z\nroom || ɹˈ uː m\nwindows || wˈ ɪ n d o ʊ z\nseven || sˈ ɛ v ə n\nus || ˈ ʌ s\nexample || ɛ ɡ zˈ æ m p ə l\n";
        let rules = "_[a]\tæ\n[a]\tæ\n[b]\tb\n[c]\tk\n[d]\td\n[e]\tɛ\n[l]\tl\n[m]\tm\n[o]\toʊ\n[p]\tp\n[r]\tɹ\n[t]\tt\n";
        Reader { list: Table::new(list.into(), " || "), rules: Table::new(rules.into(), "\t") }
    }

    fn said(text: &str) -> String {
        reader().pieces(text).iter().map(|p| match p {
            Piece::Word(w) => w.clone(),
            Piece::Spell(s) => s.chars().map(|c| c.to_uppercase().to_string()).collect::<Vec<_>>().join(" "),
            Piece::Pause(c) => c.to_string(),
        }).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn numbers_and_codes() {
        assert_eq!(said("It's 4:20 PM."), "it's four twenty P M .");
        assert_eq!(said("at 9:05"), "at nine oh five");
        assert_eq!(said("Battery at 64%"), "battery at sixty four percent");
        assert_eq!(said("RGB745WEA7WW"), "R G B seven four five W E A seven W W");
        assert_eq!(said("Room 1503C, please"), "room one five zero three C , please");
        assert_eq!(said("Dolo 650mg"), "dolo six hundred fifty milligrams");
        assert_eq!(said("$12.50"), "twelve point five zero dollars");
        assert_eq!(said("1,250 files"), "one thousand two hundred fifty files");
        assert_eq!(said("the 22nd of 2026"), "the twenty second of twenty twenty six");
        assert_eq!(said("+49 30 1234567"), "plus forty nine thirty one two three four five six seven");
        assert_eq!(said("www.example.com"), "W W W dot example dot com");
        assert_eq!(said("anna@example.com"), "anna at example dot com");
        assert_eq!(said("salt & pepper"), "salt and pepper");
    }

    #[test]
    fn nothing_is_lost() {
        assert_eq!(said("Müller"), "mueller");
        assert_eq!(said("Привет"), "foreign word");
        assert_eq!(said("USB"), "U S B");
        assert_eq!(said("and/or (maybe)"), "and or maybe");
        let r = reader();
        // A word that is in no list still makes a sound.
        let with = r.sounds("The label says Paracetamol.");
        assert!(with.len() > r.sounds("The label says.").len() + 8, "{with}");
    }

    #[test]
    fn sentence_ends() {
        assert_eq!(sentences("Dr. Smith is here. He has 3 pills! Take one?"), ["Dr. Smith is here.", "He has 3 pills!", "Take one?"]);
        assert_eq!(sentences("version 2.5 is out"), ["version 2.5 is out"]);
        assert!(sentences(&"word, ".repeat(100)).iter().all(|s| s.len() < 330));
    }
}
