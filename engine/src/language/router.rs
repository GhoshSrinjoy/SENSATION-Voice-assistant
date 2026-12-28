//! SENSATION offline intent proposals. Rust 2024, standard library only.
//! No tool invocation. Load once and reuse on final transcripts.
use crate::language::slots;
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read},
    path::Path,
    time::Instant,
};

const K: usize = 55;
struct Row {
    sq: f32,
    scale: f32,
    weights: [i8; K],
}
pub struct Router {
    pub profile: String,
    labels: Vec<String>,
    bias: [f32; K],
    index: HashMap<String, usize>,
    rows: Vec<Row>,
    names: slots::Names,
    slots: HashMap<String, (String, String)>,
    phrases: HashMap<&'static str, &'static str>,
    scratch: Vec<bool>,
    seen: Vec<usize>,
}
#[derive(Clone, Debug)]
pub struct Decision {
    pub tool: String,
    pub argument: String,
    pub status: &'static str,
    pub raw: String,
    pub score: f32,
}
pub(crate) fn normal(s: &str) -> String {
    let mut dst = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars().flat_map(char::to_lowercase) {
        if c == '\'' || c == '’' {
            continue;
        }
        if c.is_alphanumeric() {
            if space && !dst.is_empty() {
                dst.push(' ')
            }
            dst.push(c);
            space = false
        } else {
            space = true
        }
    }
    dst
}

/// Sentences that always work, whatever the model thinks of them.
pub(crate) fn phrases() -> HashMap<&'static str, &'static str> {
    include_str!("phrases.txt")
        .lines()
        .filter_map(|l| l.split_once(" = "))
        .flat_map(|(tool, all)| all.split('|').map(move |s| (s.trim(), tool)))
        .collect()
}
/// A wrong guess costs nothing here except a sentence that nobody asked for.
fn harmless(tool: &str) -> bool {
    matches!(
        tool,
        "look" | "where" | "ahead" | "around" | "repeat" | "help" | "time" | "date" | "battery"
            | "stop" | "readphoto" | "next" | "previous" | "volumesay" | "alarms" | "guideon"
            | "more"
    )
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid SENSATION model")
}
fn bytes<const N: usize>(r: &mut &[u8]) -> io::Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn string(r: &mut &[u8]) -> io::Result<String> {
    let n = u16::from_le_bytes(bytes(r)?) as usize;
    let v = r.split_off(..n).ok_or_else(invalid)?;
    Ok(std::str::from_utf8(v).map_err(|_| invalid())?.to_string())
}
fn float(r: &mut &[u8]) -> io::Result<f32> {
    let v = f32::from_le_bytes(bytes(r)?);
    if !v.is_finite() {
        return Err(invalid());
    }
    Ok(v)
}
impl Router {
    /// Choose a router using runtime memory and a short local timing probe.
    /// A caller-provided directory always takes precedence over bundled models.
    pub fn open(dir: Option<&Path>, ram_mib: Option<u64>) -> io::Result<Self> {
        let available = ram_mib
            .or_else(|| env::var("SENSATION_RAM_MIB").ok()?.parse().ok())
            .unwrap_or_else(free_mib);
        let budget = env::var("SENSATION_BUDGET_US")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(250);
        Self::automatic(dir, available, budget)
    }
    pub fn bundled(profile: &str) -> io::Result<Self> {
        let bytes: &[u8] = match profile {
            "compact" => include_bytes!("../../models/compact.bin"),
            "standard" => include_bytes!("../../models/standard.bin"),
            _ => return Err(invalid()),
        };
        Self::decode(bytes, profile)
    }
    pub fn load(dir: &Path, profile: &str) -> io::Result<Self> {
        if !matches!(profile, "standard" | "compact") {
            return Err(invalid());
        }
        let path = dir.join(format!("{profile}.bin"));
        if fs::metadata(&path)?.len() > 8 * 1024 * 1024 {
            return Err(invalid());
        }
        Self::decode(&fs::read(path)?, profile)
    }
    fn decode(mut buf: &[u8], profile: &str) -> io::Result<Self> {
        let r = &mut buf;
        if bytes::<6>(r)? != *b"SENR01" || u16::from_le_bytes(bytes(r)?) as usize != K {
            return Err(invalid());
        }
        let n = u32::from_le_bytes(bytes(r)?) as usize;
        let ns = u32::from_le_bytes(bytes(r)?) as usize;
        if n > 20000 || ns > 50000 || n == 0 {
            return Err(invalid());
        }
        let mut labels = Vec::new();
        for _ in 0..K {
            labels.push(string(r)?)
        }
        if labels.windows(2).any(|p| p[0] >= p[1]) || !labels.iter().any(|t| t == "none") {
            return Err(invalid());
        }
        let mut bias = [0.; K];
        for b in &mut bias {
            *b = float(r)?
        }
        let mut index = HashMap::with_capacity(n);
        let mut rows = Vec::with_capacity(n);
        for id in 0..n {
            let k = string(r)?;
            if index.insert(k, id).is_some() {
                return Err(invalid());
            }
            let (sq, scale) = (float(r)?, float(r)?);
            if !(sq > 0. && scale > 0.) {
                return Err(invalid());
            }
            rows.push(Row {
                sq,
                scale,
                weights: bytes::<K>(r)?.map(|w| w as i8),
            });
        }
        let mut slots = HashMap::with_capacity(ns);
        for _ in 0..ns {
            let (s, t, a) = (string(r)?, string(r)?, string(r)?);
            if !labels.contains(&t) {
                return Err(invalid());
            }
            slots.insert(s, (t, a));
        }
        if !r.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            profile: profile.into(),
            labels,
            bias,
            index,
            rows,
            names: slots::Names::from_training(&slots),
            slots,
            phrases: phrases(),
            scratch: vec![false; n],
            seen: Vec::with_capacity(256),
        })
    }
    pub fn automatic(dir: Option<&Path>, available_mib: u64, budget_us: u64) -> io::Result<Self> {
        let load = |name: &str| dir.map_or_else(|| Self::bundled(name), |d| Self::load(d, name));
        if available_mib >= 64
            && let Ok(mut model) = load("standard")
        {
            let mut times = [0u128; 64];
            for (i, t) in times.iter_mut().enumerate() {
                let tic = Instant::now();
                let _ = std::hint::black_box(model.route(
                    [
                        "How long until the next alarm goes off",
                        "Fahr bitte den Computer nicht herunter",
                        "Wo ist hier die nächste Bushaltestelle",
                        "read what is selected on my screen",
                    ][i % 4],
                ));
                *t = tic.elapsed().as_nanos();
            }
            times.sort_unstable();
            if times[60] <= u128::from(budget_us) * 1000 {
                return Ok(model);
            }
        }
        load("compact")
    }
    fn add(&mut self, s: &str) {
        if let Some(&i) = self.index.get(s)
            && !self.scratch[i]
        {
            self.scratch[i] = true;
            self.seen.push(i)
        }
    }
    fn infer(&mut self, norm: &str) -> (String, f32) {
        let max_n = if self.profile == "compact" { 4 } else { 5 };
        let mut f = String::with_capacity(96);
        let mut prev = "^";
        for w in norm.split_whitespace() {
            f.clear();
            f.push('w');
            f.push_str(w);
            self.add(&f);
            f.clear();
            f.push('b');
            f.push_str(prev);
            f.push(' ');
            f.push_str(w);
            self.add(&f);
            prev = w;
            let mut chars = [' '; 5];
            let mut len = 0;
            for ch in std::iter::once('^')
                .chain(w.chars())
                .chain(std::iter::once('$'))
            {
                chars.rotate_left(1);
                chars[4] = ch;
                len += 1;
                for k in 3..=max_n.min(len) {
                    f.clear();
                    f.push('c');
                    f.extend(&chars[(5 - k)..]);
                    self.add(&f)
                }
            }
        }
        f.clear();
        f.push('b');
        f.push_str(prev);
        f.push_str(" $");
        self.add(&f);
        let mut out = [0.0f32; K];
        let mut sum = 0.0f32;
        // Only touch active rows. The inner loop can be vectorized on the target CPU.
        for i in self.seen.drain(..) {
            self.scratch[i] = false;
            let row = &self.rows[i];
            sum += row.sq;
            for (v, w) in out.iter_mut().zip(row.weights.iter()) {
                *v += row.scale * (*w as f32)
            }
        }
        if sum == 0. {
            return ("none".to_string(), 0.);
        }
        let gain = sum.sqrt().recip();
        let mut best = 0;
        for i in 0..K {
            out[i] = out[i] * gain + self.bias[i];
            if out[i] > out[best] {
                best = i
            }
        }
        let score = 1. / out.iter().map(|x| (x - out[best]).exp()).sum::<f32>();
        (self.labels[best].clone(), score)
    }
    pub fn route(&mut self, text: &str) -> Decision {
        self.classify(text, None)
    }
    pub fn classify(&mut self, text: &str, external: Option<(&str, f32)>) -> Decision {
        let text = text.trim();
        if text.is_empty() || text.len() > 1024 || text.chars().any(|c| c.is_control()) {
            return Decision {
                tool: "none".into(),
                argument: String::new(),
                status: "abstain",
                raw: "none".into(),
                score: 0.,
            };
        }
        let n = normal(text);
        let (raw, score) = match external {
            Some((tag, p)) if self.labels.iter().any(|t| t == tag) && (0.0..=1.0).contains(&p) => {
                (tag.to_owned(), p)
            }
            Some(_) => ("none".to_string(), 0.),
            None => self.infer(&n),
        };
        let (tool, arg, status) = self.guard(text, &n, &raw, score);
        Decision {
            tool,
            argument: arg,
            status,
            raw,
            score,
        }
    }
    fn guard(&self, text: &str, n: &str, raw: &str, score: f32) -> (String, String, &'static str) {
        let no = || ("none".to_string(), String::new(), "abstain");
        let answer = |t: &str, a: &str, s| (t.to_string(), a.to_string(), s);
        let clarify = || answer("none", "", "clarify");
        if n.is_empty() {
            return no();
        }
        let w: Vec<_> = n.split_whitespace().collect();
        let has = |terms: &str| terms.split_whitespace().any(|x| w.contains(&x));
        let exact = self.slots.get(n);
        // Everyday sentences do not depend on a trained model.
        let simple = polite(n);
        if let Some(words) = dictation(text)
            && (n.starts_with("type ")
                || n.starts_with("please type ")
                || n.starts_with("schreibe ")
                || n.starts_with("tippe "))
        {
            return answer("type", words, "confirm");
        }
        if let Some(tool) = self.phrases.get(simple) {
            return answer(tool, "", "propose");
        }
        // Questions about a picture are about anything: a thermostat, or whether something is not right.
        let picture = matches!(raw, "look" | "readphoto") && score >= 0.58;
        if !picture
            && has(
            "weather wetter weatherforecast regnen regen snow schnee temperature temperatur forecast abfahrtszeit snooze",
        ) || (has("safe sicher darf can kann should soll")
            && has("cross überqueren überquere rüber rübergehen losgehen"))
            || n.contains("safe to go")
            || n.contains("safe to walk")
            || n.contains("safe to proceed")
            || n.contains("can i go now")
            || n.contains("should i go now")
            || (has("ampel light lights") && has("sobald when whenever until"))
            || has("episode") && has("play spiel spiele")
        {
            return no();
        }
        if matches!(
            n,
            "close tab"
                | "close the tab"
                | "close this tab"
                | "schließ den tab"
                | "schließe den tab"
        ) {
            return answer("press", "ctrl+w", "confirm");
        }
        if matches!(
            n,
            "turn off the sound"
                | "turn off the speakers"
                | "turn off sound"
                | "turn the sound off"
                | "shut down the sound"
        ) {
            return answer("mute", "", "confirm");
        }
        if !picture && raw != "stop" && has("dont don’t never not kein keine keinen keines nie niemals nicht keinesfalls")
            || n.contains("auf keinen fall")
            || n.starts_with("how do i ")
            || n.starts_with("how can i ")
            || n.starts_with("wie kann ich ")
            || n.starts_with("wie schalte ich ")
            || n.starts_with("wie fahre ich ")
        {
            if raw == "type"
                && score > 0.70
                && let Some(a) = dictation(text)
            {
                return answer("type", a, "confirm");
            }
            return no();
        }
        if has(
            "licht lampe lights light oven appliances bulbs bulb heater heating heizung spülmaschine dishwasher lamp klimaanlage fan ventilator",
        ) && has("off aus ausschalten switch schalt schalte")
        {
            return no();
        }
        if text.contains(['"', '“', '”', '„', '«', '»', '\'', '‘', '’'])
            && (matches!(raw, "shutdown" | "restart" | "end" | "quit" | "signout")
                || exact.is_some_and(|(t, _)| {
                    matches!(
                        t.as_str(),
                        "shutdown" | "restart" | "end" | "quit" | "signout"
                    )
                }))
        {
            return no();
        }
        // Match the entire request, with no trailing condition, quote, or discarded words.
        if let Some(t) = power(n) {
            if text.contains(['"', '“', '”', '„', '«', '»', '\'', '‘', '’']) {
                return no();
            }
            return answer(t, "", "confirm");
        }
        if let Some(key) = polite(n)
            .strip_prefix("force quit ")
            .or_else(|| polite(n).strip_prefix("force close "))
        {
            let key = key.strip_prefix("the ").unwrap_or(key);
            let name = key.strip_suffix(" app").unwrap_or(key);
            if let Some(app) = self.names.application(name)
                && !text.contains(['"', '“', '”', '„', '«', '»', '\'', '‘', '’'])
            {
                return answer("end", app, "confirm");
            }
            return no();
        }
        if has("shutdown reboot restart herunterfahren runterfahren neustart ausschalten")
            || ((has("off down aus herunter runter neu")
                && has("shut turn switch power fahr fahre schalte schalt starte start"))
                && !matches!(raw, "quieter" | "noalarm" | "guideoff" | "mute")
                || n.contains("log out")
                || n.contains("sign out")
                || n.contains("force quit"))
        {
            if let Some((t, a)) = exact
                && !matches!(t.as_str(), "shutdown" | "restart")
                && t != "none"
            {
                return answer(t, a, "confirm");
            }
            if raw == "type"
                && let Some(a) = dictation(text)
            {
                return answer("type", a, "confirm");
            }
            return no();
        }
        if let Some((t, a)) = exact {
            if matches!(t.as_str(), "shutdown" | "restart" | "none") {
                return no();
            }
            return answer(t, a, action(t));
        }
        if matches!(
            raw,
            "shutdown" | "restart" | "signout" | "end" | "quit" | "none"
        ) {
            return no();
        }
        if score < if harmless(raw) { 0.40 } else { 0.58 } {
            return clarify();
        }
        if raw == "type" {
            return dictation(text).map_or_else(clarify, |a| answer("type", a, "confirm"));
        }
        if matches!(raw, "time" | "open" | "switch" | "close")
            && let Some(value) = self.names.extract(raw, &w)
        {
            return answer(raw, &value, action(raw));
        }
        if matches!(raw, "alarm" | "noalarm") && has("snooze later schlummern") {
            return no();
        }
        match arguments(raw, &w) {
            Some(a) => answer(raw, &a, action(raw)),
            None => clarify(),
        }
    }
}

fn action(t: &str) -> &'static str {
    match t {
        "shutdown" | "restart" | "quit" | "signout" | "end" | "lock" | "sleep" | "type"
        | "close" | "open" | "press" | "switch" | "alarm" | "noalarm" | "mute" | "guideoff" => {
            "confirm"
        }
        _ => "propose",
    }
}

pub(crate) fn polite(n: &str) -> &str {
    let mut s = n
        .strip_prefix("okay ")
        .or_else(|| n.strip_prefix("um "))
        .unwrap_or(n);
    for first in [
        "please ",
        "can you please ",
        "could you please ",
        "would you please ",
        "would you ",
        "can you ",
        "could you ",
        "bitte ",
        "kannst du bitte ",
        "kannst du ",
        "können sie bitte ",
        "könntest du bitte ",
        "könntest du ",
        "könnten sie bitte ",
        "könnten sie ",
    ] {
        if let Some(r) = s.strip_prefix(first) {
            s = r;
            break;
        }
    }
    s = s
        .strip_suffix(" please")
        .or_else(|| s.strip_suffix(" bitte"))
        .unwrap_or(s);
    s
}
fn power(n: &str) -> Option<&'static str> {
    let s = polite(n);
    match s {
        "beende die sitzung"
        | "melde mich ab"
        | "melden sie mich ab"
        | "logg mich aus"
        | "logge mich aus"
        | "sign me out"
        | "log me out"
        | "sign out of windows"
        | "sign me out of windows"
        | "log me out of windows"
        | "log out of my account"
        | "sign out of my account"
        | "log me out of my account"
        | "sign out of my user account"
        | "sign me out of my account"
        | "end my session" => return Some("signout"),
        "exit sensation"
        | "quit sensation"
        | "exit the assistant"
        | "quit the assistant"
        | "turn off the assistant"
        | "beende den sprachassistenten"
        | "beende sensation"
        | "beende dich"
        | "tschüss"
        | "auf wiedersehen"
        | "goodbye"
        | "bye"
        | "bye bye"
        | "see you later"
        | "talk to you later"
        | "bis bald"
        | "bis später" => return Some("quit"),
        _ => (),
    }
    let mut words = s.split(' ');
    let a = words.next()?;
    let b = words.next()?;
    let c = words.next();
    let d = words.next();
    let e = words.next();
    if words.next().is_some() {
        return None;
    }
    let en = |w: &str| matches!(w, "computer" | "pc" | "laptop" | "system" | "desktop");
    let de = |w: &str| matches!(w, "rechner" | "computer" | "pc" | "laptop" | "notebook");
    let the = |w: &str| matches!(w, "the" | "my");
    match (a, b, c, d, e) {
        ("shut" | "power", "down", Some(art), Some(dev), None)
        | ("turn" | "switch" | "power", "off", Some(art), Some(dev), None)
        | ("turn" | "switch" | "power", art, Some(dev), Some("off"), None)
        | ("shut" | "power", art, Some(dev), Some("down"), None)
            if the(art) && en(dev) =>
        {
            Some("shutdown")
        }
        ("restart" | "reboot", art, Some(dev), None, None) if the(art) && en(dev) => {
            Some("restart")
        }
        (
            "den" | "meinen",
            dev,
            Some("bitte" | "ganz"),
            Some("herunterfahren" | "runterfahren" | "ausschalten"),
            None,
        )
        | (
            "den" | "meinen",
            dev,
            Some("herunterfahren" | "runterfahren" | "ausschalten"),
            None,
            None,
        ) if de(dev) => Some("shutdown"),
        ("den" | "meinen", dev, Some("neu"), Some("starten" | "booten"), None)
        | ("den" | "meinen", dev, Some("bitte"), Some("neu"), Some("starten" | "booten"))
            if de(dev) =>
        {
            Some("restart")
        }
        ("fahr" | "fahre", "den" | "meinen", Some(dev), Some("herunter" | "runter"), None)
        | ("schalte" | "schalt" | "mach", "den" | "meinen", Some(dev), Some("aus"), None)
        | ("fahren", "sie", Some("den"), Some(dev), Some("herunter" | "runter"))
        | ("schalten", "sie", Some("den"), Some(dev), Some("aus"))
            if de(dev) =>
        {
            Some("shutdown")
        }
        ("starte" | "start" | "boote", "den" | "meinen", Some(dev), Some("neu"), None)
        | ("starten", "sie", Some("den"), Some(dev), Some("neu"))
            if de(dev) =>
        {
            Some("restart")
        }
        _ => None,
    }
}

fn dictation(text: &str) -> Option<&str> {
    let low = text.to_lowercase();
    for prefix in [
        "please type the following: ",
        "type the following ",
        "type this for me, ",
        "enter the words ",
        "please type ",
        "write down ",
        "type ",
        "write ",
        "dictate ",
        "schreib das bitte für mich ",
        "schreib das für mich ",
        "schreib bitte folgendes ",
        "schreib das bitte ",
        "schreib bitte ",
        "tippe bitte ",
        "schreiben sie ",
        "bitte schreibe ",
        "bitte tippe ",
        "bitte diktiere ",
        "tipp mal ",
        "gib ein ",
        "schreibe ",
        "schreib ",
        "tippe ",
        "diktiere ",
    ] {
        if low.starts_with(prefix) {
            let rest = text.get(prefix.len()..)?.trim();
            if !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

pub(crate) fn number(w: &str) -> Option<u32> {
    if let Ok(n) = w.parse() {
        return Some(n);
    }
    let i = match w {
        "zero" | "null" => 0,
        "one" | "eins" | "eine" | "einer" | "ein" | "einen" | "an" | "a" => 1,
        "two" | "zwei" => 2,
        "three" | "drei" => 3,
        "four" | "vier" => 4,
        "five" | "fünf" => 5,
        "six" | "sechs" => 6,
        "seven" | "sieben" => 7,
        "eight" | "acht" => 8,
        "nine" | "neun" => 9,
        "ten" | "zehn" => 10,
        "eleven" | "elf" => 11,
        "twelve" | "zwölf" => 12,
        "thirteen" | "dreizehn" => 13,
        "fourteen" | "vierzehn" => 14,
        "fifteen" | "fünfzehn" => 15,
        "sixteen" | "sechzehn" => 16,
        "seventeen" | "siebzehn" => 17,
        "eighteen" | "achtzehn" => 18,
        "nineteen" | "neunzehn" => 19,
        "twenty" | "zwanzig" => 20,
        "thirty" | "dreißig" => 30,
        "forty" | "vierzig" => 40,
        "fortyfive" | "fünfundvierzig" => 45,
        "fifty" | "fünfzig" => 50,
        "sixty" | "sechzig" => 60,
        "seventy" | "siebzig" => 70,
        "eighty" | "achtzig" => 80,
        "ninety" | "neunzig" => 90,
        "hundred" | "hundert" => 100,
        _ => return None,
    };
    Some(i)
}
fn duration(w: &[&str]) -> Option<String> {
    let mut parts = [0; 3];
    let mut last = 0;
    for (i, &word) in w.iter().enumerate() {
        let idx = match word {
            "hour" | "hours" | "stunde" | "stunden" => 0,
            "minute" | "minutes" | "min" | "minuten" => 1,
            "second" | "seconds" | "sekunde" | "sekunden" => 2,
            _ => continue,
        };
        if i == 0 || parts[idx] != 0 || i < last {
            return None;
        }
        let mut amount = number(w[i - 1])?;
        // "a 1 minute timer" is one minute, not a number with two parts.
        if i >= 2
            && !matches!(w[i - 2], "a" | "an" | "ein" | "eine" | "einen")
            && let Some(n) = number(w[i - 2])
        {
            if n >= 20 && n % 10 == 0 && amount < 10 {
                amount += n
            } else {
                return None;
            }
        }
        if amount == 0 || amount > 3600 {
            return None;
        }
        parts[idx] = amount;
        last = i + 1;
    }
    if last == 0
        || w[last..].iter().any(|a| {
            !matches!(
                *a,
                "please"
                    | "bitte"
                    | "lang"
                    | "ein"
                    | "ab"
                    | "auf"
                    | "now"
                    | "from"
                    | "the"
                    | "timer"
                    | "countdown"
                    | "should"
                    | "go"
                    | "off"
                    | "starten"
                    | "stellen"
            )
        })
    {
        return None;
    }
    let mut result = String::new();
    for (&n, u) in parts.iter().zip(["h", "m", "s"]) {
        if n > 0 {
            result.push_str(&format!("{n}{u}"))
        }
    }
    Some(result)
}

fn arguments(t: &str, w: &[&str]) -> Option<String> {
    let has = |terms: &str| terms.split_whitespace().any(|x| w.contains(&x));
    let empty = || Some(String::new());
    match t {
        "ahead" | "around" => {
            let hints = if t == "ahead" {
                "crossing:crossing,crosswalk,zebrastreifen,überweg,fußgängerüberweg,kreuzung lights:ampel,ampeln,lights,light rails:schienen,gleise,rails,tracks steps:stufen,treppe,steps,stairs street:street,straße,road stop:stop,haltestelle"
            } else {
                "pharmacy:pharmacy,pharmacies,chemist,apotheke,apotheken cafe:cafe,café,cafés,coffee atm:atm,cashpoint,geldautomat,geldautomaten bakery:bakery,bäcker,bäckerei toilet:toilet,toilets,restroom,toilette,toiletten,wc shop:shop,store,shops,laden,geschäft,läden restaurant:restaurant,restaurants supermarket:supermarket,supermarkt bank:bank,banken bus_stop:bus,bushaltestelle tram_stop:tram,straßenbahnhaltestelle station:station,bahnhof hotel:hotel,hotels stop:haltestelle hairdresser:hairdresser,friseur gym:gym,fitnessstudio parking:parking,parkplatz park:park post:post,postamt hospital:hospital,krankenhaus doctor:arzt,doctor police:polizei,police taxi:taxi,taxistand school:schule,school church:kirche,church museum:museum kiosk:kiosk bench:bench,sitzbank playground:playground,spielplatz library:library,bibliothek pub:pub,bar,kneipe cinema:cinema,kino fuel:tankstelle,petrol,gas clothes:kleidung,clothes fast_food:imbiss,fast"
            };
            let mut found = None;
            for hint in hints.split_whitespace() {
                let (kind, aliases) = hint.split_once(':')?;
                if aliases.split(',').any(|alias| w.contains(&alias)) {
                    if found.is_some() {
                        return empty();
                    }
                    found = Some(kind.to_string());
                }
            }
            // Without a known word the answer tells everything.
            found.or_else(empty)
        }
        "volume" | "louder" | "quieter" => {
            let values: Vec<_> = w
                .iter()
                .filter(|x| !matches!(**x, "a" | "an" | "ein" | "eine" | "einen"))
                .filter_map(|x| number(x))
                .collect();
            if !values.is_empty() {
                return match values.as_slice() {
                    [a] if *a <= 100 => Some(a.to_string()),
                    [a, b] if *a >= 20 && *a <= 90 && a % 10 == 0 && *b < 10 => {
                        Some((a + b).to_string())
                    }
                    _ => None,
                };
            }
            if t == "volume" {
                if has("maximum max voll volle maximal höchste") {
                    return Some("100".into());
                }
                if has("min minimum minimal niedrig niedrigste") {
                    return Some("10".into());
                }
                if has("half hälfte halbe") {
                    return Some("50".into());
                }
                return None;
            }
            if has("bit little slightly bisschen etwas wenig") {
                return Some("bit".into());
            }
            if has("lot much deutlich viel") {
                return Some("much".into());
            }
            empty()
        }
        "time" if !has("in at for von für ortszeit zone dort over eastern pacific") => empty(),
        "noalarm" if has("all alle sämtliche") && !w.iter().any(|s| number(s).is_some()) => {
            Some("all".into())
        }
        "alarm" | "noalarm" => slots::alarm(t, w),
        "press" => slots::keys(w),
        "close"
            if has("current this active front aktuelle dieses vorderste geöffnete")
                && has("window program app fenster programm one") =>
        {
            empty()
        }
        "time" | "open" | "switch" | "close" | "type" => None,
        "mute" if !has("for für") && !w.iter().any(|s| number(s).is_some()) => empty(),
        "timer" | "mute" => duration(w),
        _ => empty(),
    }
}
#[cfg(target_os = "windows")]
pub fn free_mib() -> u64 {
    #[repr(C)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        available: u64,
        rest: [u64; 5],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut status = Status {
        length: std::mem::size_of::<Status>() as u32,
        load: 0,
        total: 0,
        available: 0,
        rest: [0; 5],
    };
    // SAFETY: Status reproduces MEMORYSTATUSEX including dwLength. The pointer remains valid during the call.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        0
    } else {
        status.available >> 20
    }
}
/// The share of the memory that the system itself counts as free, as `memory_pressure` prints it.
#[cfg(target_vendor = "apple")]
pub fn free_mib() -> u64 {
    use std::ffi::{CStr, c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(name: *const c_char, old: *mut c_void, len: *mut usize, new: *const c_void, new_len: usize) -> c_int;
    }
    let read = |name: &CStr| {
        let (mut value, mut len) = (0u64, std::mem::size_of::<u64>());
        // SAFETY: the buffer has eight bytes, and the call writes at most as many as `len` says.
        let r = unsafe { sysctlbyname(name.as_ptr(), (&raw mut value).cast(), &mut len, std::ptr::null(), 0) };
        (r == 0).then_some(value)
    };
    match (read(c"hw.memsize"), read(c"kern.memorystatus_level")) {
        (Some(all), Some(percent @ 1..=100)) => (all >> 20) * percent / 100,
        // Half of it is a careful guess if the system does not say how much is in use.
        (Some(all), _) => all >> 21,
        _ => 0,
    }
}
#[cfg(not(any(target_os = "windows", target_vendor = "apple")))]
pub fn free_mib() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemAvailable:"))?
                .split_whitespace()
                .nth(1)?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
        / 1024
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic() {
        assert_eq!(normal("Don't shut down, bitte!"), "dont shut down bitte");
        assert_eq!(
            duration(&["one", "hour", "and", "thirty", "minutes"]).unwrap(),
            "1h30m"
        );
        assert_eq!(duration(&["fünf", "minuten"]).unwrap(), "5m");
        assert_eq!(dictation("Type Please stop!"), Some("Please stop!"));
    }
    #[test]
    fn constraints() {
        let mut m = Router::bundled("standard").unwrap();
        for phrase in [
            "Ist es sicher die Straße zu überqueren?",
            "Is it safe to cross the street?",
            "Can I cross now?",
            "Turn off the lights",
            "Schalte die Lampe aus",
            "\"Restart the computer\"",
            "She said restart the computer",
            "„Melde mich ab“",
            "Don't restart my computer",
        ] {
            assert_eq!(m.route(phrase).tool, "none", "{phrase}")
        }
        let d = m.classify("Type shut down the computer", Some(("type", 0.9)));
        assert_eq!(
            (d.tool.as_str(), d.argument.as_str(), d.status),
            ("type", "shut down the computer", "confirm")
        );
        assert_eq!(
            m.classify("Ist die Ampel gerade grün?", Some(("look", 0.9)))
                .tool,
            "look"
        );
        assert_eq!(
            m.classify("Press control s", Some(("press", 0.9))).argument,
            "ctrl+s"
        );
        assert_eq!(
            m.classify("Set an alarm for seven tomorrow", Some(("alarm", 0.9)))
                .argument,
            "07:00? +1"
        );
        assert_eq!(
            m.classify("Lösch den Rechner", Some(("shutdown", 1.))).tool,
            "none"
        );
        assert_eq!(
            m.classify("Turn off the light", Some(("shutdown", 1.)))
                .tool,
            "none"
        );
        for phrase in ["Turn off the computer", "Fahren Sie den Computer herunter"] {
            let d = m.route(phrase);
            assert_eq!(d.tool, "shutdown");
            assert_eq!(d.status, "confirm")
        }
    }
    #[test]
    fn guarded() {
        let mut m = Router::bundled("standard").unwrap();
        for phrase in [
            "turn off the light",
            "don't shut down the computer",
            "turn off",
            "how do I reboot the PC",
            "Lösch den Rechner",
            "Fahr den PC nicht herunter",
            "Schalte die Lampe aus",
            "I was going to quit the assistant",
            "Don't restart my computer",
            "Sign me out tomorrow",
            "Never force quit Chrome",
            "Shut down the PC tomorrow",
            "say turn off the computer",
            "Wenn du fertig bist starte den PC neu",
            "restart the browser",
            "Reboot",
            "",
        ] {
            let d = m.route(phrase);
            assert!(
                !matches!(
                    d.tool.as_str(),
                    "shutdown" | "restart" | "end" | "quit" | "signout"
                ),
                "{phrase} {d:?}"
            )
        }
        for (phrase, tool) in [
            ("Turn off the computer", "shutdown"),
            ("Fahren Sie den Computer herunter", "shutdown"),
            ("Fahr den Rechner runter", "shutdown"),
            ("Restart my laptop", "restart"),
        ] {
            let d = m.route(phrase);
            assert_eq!(d.tool, tool);
            assert_eq!(d.status, "confirm")
        }
        assert_eq!(Router::automatic(None, 16, 250).unwrap().profile, "compact")
    }
}
