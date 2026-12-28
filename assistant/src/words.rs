//! Small tools for spoken words: plain words, numbers, times of day, durations, key names.

/// A time of day as it was said. `pm` is unknown when neither am/pm nor a part of the day was mentioned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    pub hour: u32,
    pub minute: u32,
    pub pm: Option<bool>,
    /// Days from today, or a weekday (0 = Monday).
    pub day: Option<Day>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Day {
    In(u32),
    Weekday(u32),
}

const SHORT: [(&str, &str); 22] = [
    ("can't", "cannot"), ("won't", "will not"), ("shan't", "shall not"), ("what's", "what is"), ("where's", "where is"), ("who's", "who is"),
    ("how's", "how is"), ("that's", "that is"), ("it's", "it is"), ("there's", "there is"), ("here's", "here is"), ("i'm", "i am"),
    ("let's", "let us"), ("o'clock", "oclock"), ("a.m", "am"), ("p.m", "pm"), ("whats", "what is"), ("wanna", "want to"), ("gonna", "going to"),
    ("cant", "cannot"), ("dont", "do not"), ("shutdown", "shut down"),
];

/// Lower-case words without punctuation, contractions written out, numbers as digits.
pub fn simple(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['’', '`'], "'").replace('%', " percent ");
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '!' | '?' | '"' | '(' | ')' | '-' | '_' | '/' | '…')) {
        let w = raw.trim_matches(|c: char| !c.is_alphanumeric());
        if w.is_empty() {
            continue;
        }
        let long = SHORT.iter().find(|(s, _)| *s == w).map(|(_, l)| l.to_string()).unwrap_or_else(|| {
            if let Some(v) = w.strip_suffix("n't") { format!("{v} not") }
            else if let Some(v) = w.strip_suffix("'re") { format!("{v} are") }
            else if let Some(v) = w.strip_suffix("'ll") { format!("{v} will") }
            else if let Some(v) = w.strip_suffix("'ve") { format!("{v} have") }
            else { w.replace(['\'', '.'], "") }
        });
        for part in long.split(' ') {
            // "8am" and "30min" become two words, "22nd" and "f5" stay one.
            let digits = part.chars().take_while(|c| c.is_ascii_digit()).count();
            let unit = &part[digits..];
            if digits > 0 && ["am", "pm", "min", "h", "s"].contains(&unit) {
                out.push(part[..digits].to_string());
                out.push(match unit { "min" => "minutes", "h" => "hours", "s" => "seconds", u => u }.to_string());
            } else {
                out.push(part.to_string());
            }
        }
    }
    numbers(out)
}

fn unit(w: &str) -> Option<u32> {
    const U: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    U.iter().position(|x| *x == w).map(|x| x as u32)
}

fn ten(w: &str) -> Option<u32> {
    const T: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    T.iter().position(|x| *x == w).map(|x| (x as u32 + 2) * 10)
}

/// "twenty five" becomes "25", "seven thirty" stays two numbers: "7", "30".
fn numbers(w: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let next = w.get(i + 1).map(|x| x.as_str()).unwrap_or("");
        let mut value = None;
        if let Some(t) = ten(&w[i]) {
            value = Some(t);
            if let Some(u) = unit(next).filter(|u| (1..10).contains(u)) {
                value = Some(t + u);
                i += 1;
            }
        } else if let Some(u) = unit(&w[i]) {
            // "one" is mostly not a number: "the next one".
            let before = i.checked_sub(1).map(|p| w[p].as_str()).unwrap_or("");
            let counts = ["am", "pm", "oclock", "hour", "hours", "minute", "minutes", "second", "seconds", "hundred", "percent"].contains(&next) || ten(next).is_some();
            if u != 1 || counts || ["at", "to", "by", "past"].contains(&before) {
                value = Some(u);
            }
        } else if w[i] == "a" && next == "hundred" {
            value = Some(1);
        }
        if let Some(v) = value {
            if w.get(i + 1).is_some_and(|x| x == "hundred") {
                out.push((v * 100).to_string());
                i += 2;
                continue;
            }
            out.push(v.to_string());
        } else if w[i] == "hundred" {
            out.push("100".into());
        } else {
            out.push(w[i].clone());
        }
        i += 1;
    }
    out
}

const UNITS: [(&str, u64); 6] = [("hour", 3600), ("hours", 3600), ("minute", 60), ("minutes", 60), ("second", 1), ("seconds", 1)];

/// "one hour and ten minutes", "half an hour", "an hour and a half".
pub fn duration(w: &[String]) -> Option<u64> {
    let mut sum = 0;
    for (i, x) in w.iter().enumerate() {
        let Some((_, size)) = UNITS.iter().find(|(u, _)| u == x) else { continue };
        let before = |n: usize| i.checked_sub(n).map(|p| w[p].as_str()).unwrap_or("");
        if let Ok(n) = before(1).parse::<u64>() {
            sum += n * size;
        } else if before(1) == "half" || (["a", "an"].contains(&before(1)) && before(2) == "half") {
            sum += size / 2;
        } else if ["a", "an", "next", "the"].contains(&before(1)) {
            sum += size;
        } else {
            continue;
        }
        if w[i + 1..].starts_with(&["and".into(), "a".into(), "half".into()]) {
            sum += size / 2;
        }
    }
    (sum > 0).then_some(sum)
}

pub fn clock(w: &[String]) -> Option<Clock> {
    let has = |set: &str| w.iter().any(|x| set.split(' ').any(|y| y == x));
    let pm = if has("pm afternoon evening tonight night") { Some(true) } else if has("am morning") { Some(false) } else { None };
    const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    let day = if has("tomorrow") { Some(Day::In(1)) } else if has("today tonight") { Some(Day::In(0)) } else { w.iter().find_map(|x| DAYS.iter().position(|d| d == x)).map(|d| Day::Weekday(d as u32)) };
    if has("noon midday") {
        return Some(Clock { hour: 12, minute: 0, pm: Some(true), day });
    }
    if has("midnight") {
        return Some(Clock { hour: 12, minute: 0, pm: Some(false), day });
    }
    let n = |i: usize| w.get(i).and_then(|x| x.parse::<u32>().ok());
    let is = |i: usize, s: &str| w.get(i).is_some_and(|x| s.split(' ').any(|y| y == x));
    for i in 0..w.len() {
        let Some(v) = n(i) else { continue };
        if is(i + 1, "minute minutes hour hours second seconds percent day days week weeks") && !is(i + 2, "past to") {
            continue;
        }
        let ok = |hour, minute| (hour <= 24 && minute < 60).then_some(Clock { hour, minute, pm, day });
        // "ten past seven", "ten minutes to seven"
        let j = if is(i + 1, "minute minutes") { i + 2 } else { i + 1 };
        if v < 60 && is(j, "past to") && n(j + 1).is_some_and(|h| (1..=12).contains(&h)) {
            let h = n(j + 1)?;
            return if is(j, "past") { ok(h, v) } else { ok(if h == 1 { 12 } else { h - 1 }, 60 - v) };
        }
        let before = |k: usize, s: &str| i >= k && is(i - k, s);
        if before(1, "past to") && before(2, "half quarter") && v <= 12 {
            let part = if before(2, "half") { 30 } else { 15 };
            return if before(1, "past") { ok(v, part) } else { ok(if v == 1 { 12 } else { v - 1 }, 60 - part) };
        }
        if v >= 100 {
            return ok(v / 100, v % 100); // "eight hundred", "530"
        }
        let minute = n(i + 1).filter(|m| (10..60).contains(m)).unwrap_or(0);
        return ok(v, minute);
    }
    None
}

/// What a reminder is about: "remind me to call mum at five" gives "call mum".
pub fn note(w: &[String]) -> String {
    let Some(start) = w.iter().position(|x| ["remind", "reminder", "alarm", "timer"].contains(&x.as_str())) else { return String::new() };
    let Some(at) = w[start..].iter().position(|x| ["to", "about", "that", "called", "named"].contains(&x.as_str())).map(|p| p + start + 1) else { return String::new() };
    let end = "at in on for tomorrow today tonight every am pm noon midnight monday tuesday wednesday thursday friday saturday sunday";
    let words: Vec<&str> = w[at..].iter().map(|x| x.as_str()).take_while(|x| !end.split(' ').any(|e| e == *x) && x.parse::<u32>().is_err()).collect();
    words.join(" ")
}

/// The name of a program or window without the words around it.
pub fn name(said: &str) -> String {
    let mut w: Vec<&str> = said.split(' ').filter(|x| !["the", "my", "a", "an", "please", "up", "called"].contains(x)).collect();
    while w.last().is_some_and(|x| ["program", "app", "application", "window", "now", "for", "me", "again"].contains(x)) && w.len() > 1 {
        w.pop();
    }
    w.join(" ")
}

/// "control shift s" becomes "ctrl+shift+s". Unknown words give nothing, so that no wrong key is pressed.
pub fn keys(said: &str) -> Option<String> {
    let joined = format!(" {said} ").replace(" page down ", " pagedown ").replace(" page up ", " pageup ").replace(" back space ", " backspace ");
    let mut held = Vec::new();
    let mut key = None;
    for w in joined.split_whitespace() {
        match w {
            "control" | "ctrl" => held.push("ctrl"),
            "alt" => held.push("alt"),
            "shift" => held.push("shift"),
            "windows" | "win" | "command" => held.push("win"),
            "the" | "key" | "arrow" | "and" | "plus" | "button" | "bar" | "a" if w != "a" || held.is_empty() => {}
            "return" => key = Some("enter".to_string()),
            "del" => key = Some("delete".to_string()),
            "enter" | "tab" | "escape" | "space" | "backspace" | "delete" | "up" | "down" | "left" | "right" | "home" | "end" | "pagedown" | "pageup" => key = Some(w.to_string()),
            _ if w.len() == 1 && w.is_ascii() && key.is_none() => key = Some(w.to_string()),
            _ if key.as_deref() == Some("f") && w.parse::<u32>().is_ok_and(|n| (1..=12).contains(&n)) => key = Some(format!("f{w}")),
            _ if w.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=12).contains(&n)) => key = Some(w.to_string()),
            _ => return None,
        }
    }
    let key = match key {
        Some(k) => k,
        None if held == ["win"] => return Some("win".into()),
        None => return None,
    };
    held.push(&key);
    Some(held.join("+"))
}

/// Where a whole word starts.
pub fn find_word(text: &str, word: &str) -> Option<usize> {
    text.match_indices(word).map(|(i, _)| i).find(|&i| {
        let edge = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric());
        edge(text[..i].chars().next_back()) && edge(text[i + word.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Option<(u32, u32, Option<bool>, Option<Day>)> {
        clock(&simple(text)).map(|c| (c.hour, c.minute, c.pm, c.day))
    }

    #[test]
    fn plain_words() {
        assert_eq!(simple("What's the volume? Turn it to 20%!").join(" "), "what is the volume turn it to 20 percent");
        assert_eq!(simple("I can't hear you, set it to twenty five").join(" "), "i cannot hear you set it to 25");
        assert_eq!(simple("the next one").join(" "), "the next one");
        assert_eq!(simple("a hundred percent").join(" "), "100 percent");
    }

    #[test]
    fn times() {
        assert_eq!(at("set an alarm for seven thirty am tomorrow"), Some((7, 30, Some(false), Some(Day::In(1)))));
        assert_eq!(at("wake me at 6:15 in the evening"), Some((6, 15, Some(true), None)));
        assert_eq!(at("half past six"), Some((6, 30, None, None)));
        assert_eq!(at("quarter to nine"), Some((8, 45, None, None)));
        assert_eq!(at("ten minutes past seven"), Some((7, 10, None, None)));
        assert_eq!(at("alarm at eight hundred am on tuesday"), Some((8, 0, Some(false), Some(Day::Weekday(1)))));
        assert_eq!(at("at noon"), Some((12, 0, Some(true), None)));
        assert_eq!(at("in ten minutes"), None);
    }

    #[test]
    fn durations() {
        let d = |t: &str| duration(&simple(t));
        assert_eq!(d("ten minutes"), Some(600));
        assert_eq!(d("one hour and twenty minutes"), Some(4800));
        assert_eq!(d("half an hour"), Some(1800));
        assert_eq!(d("an hour and a half"), Some(5400));
        assert_eq!(d("until tomorrow"), None);
    }

    #[test]
    fn key_names() {
        assert_eq!(keys("control shift s").as_deref(), Some("ctrl+shift+s"));
        assert_eq!(keys("the enter key").as_deref(), Some("enter"));
        assert_eq!(keys("page down").as_deref(), Some("pagedown"));
        assert_eq!(keys("control a").as_deref(), Some("ctrl+a"));
        assert_eq!(keys("f 5").as_deref(), Some("f5"));
        assert_eq!(keys("the like button"), None);
    }

    #[test]
    fn notes_and_names() {
        assert_eq!(note(&simple("remind me to call mum at five pm")), "call mum");
        assert_eq!(note(&simple("set an alarm for seven")), "");
        assert_eq!(name("the visual studio code app"), "visual studio code");
    }
}
