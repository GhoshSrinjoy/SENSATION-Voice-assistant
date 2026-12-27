//! How to say a word that is in no list. The rules are learned from the pronunciation list itself:
//! each letter gets the sounds that it had most often between the same neighbours.

use std::collections::HashMap;

/// A sorted text table with a binary search. Costs little more memory than the file itself.
pub struct Table {
    text: String,
    lines: Vec<u32>,
    sep: &'static str,
}

impl Table {
    pub fn new(text: String, sep: &'static str) -> Self {
        let mut lines = vec![];
        let mut at = 0;
        for l in text.split_inclusive('\n') {
            if !l.starts_with('#') && l.contains(sep) {
                lines.push(at as u32);
            }
            at += l.len();
        }
        let mut t = Table { text, lines, sep };
        let mut lines = std::mem::take(&mut t.lines);
        // Stable, so that the first of several pronunciations stays in front.
        lines.sort_by(|a, b| t.row(*a).0.cmp(t.row(*b).0));
        t.lines = lines;
        t
    }

    fn row(&self, at: u32) -> (&str, &str) {
        let rest = &self.text[at as usize..];
        let line = rest.split('\n').next().unwrap_or("").trim_end_matches('\r');
        line.split_once(self.sep).unwrap_or((line, ""))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        let i = self.lines.partition_point(|l| self.row(*l).0 < key);
        self.lines.get(i).map(|l| self.row(*l)).filter(|r| r.0 == key).map(|r| r.1)
    }

    pub fn rows(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines.iter().map(|l| self.row(*l))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }
}

/// Splits sounds into units: a stress mark belongs to the following sound, a length mark to the one before.
fn units(ipa: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut stress = String::new();
    for c in ipa.chars().filter(|c| !c.is_whitespace()) {
        match c {
            'ˈ' | 'ˌ' => stress.push(c),
            'ː' | '\u{0329}' | '\u{0303}' | '\u{0327}' | 'ʲ' if !out.is_empty() => out.last_mut().unwrap().push(c),
            _ => {
                stress.push(c);
                out.push(std::mem::take(&mut stress));
            }
        }
    }
    out
}

const MOST: usize = 3;
/// Neighbours looked at, from few to many: letters to the left, letters to the right.
const VIEWS: [(usize, usize); 9] = [(0, 0), (0, 1), (1, 1), (1, 2), (2, 1), (2, 2), (2, 3), (3, 2), (3, 3)];

fn view(w: &[char], i: usize, (l, r): (usize, usize)) -> String {
    let at = |k: isize| if k < 0 || k as usize >= w.len() { '_' } else { w[k as usize] };
    let i = i as isize;
    let mut s: String = (i - l as isize..i).map(at).collect();
    s.push('[');
    s.push(at(i));
    s.push(']');
    s.extend((i + 1..=i + r as isize).map(at));
    s
}

/// Assigns to every letter the sounds it makes (none to three), given what is known so far.
fn align(w: &[char], p: &[String], score: &impl Fn(char, &str) -> f32) -> Option<Vec<String>> {
    let (n, m) = (w.len(), p.len());
    let mut best = vec![f32::NEG_INFINITY; (n + 1) * (m + 1)];
    let mut from = vec![0u8; best.len()];
    best[0] = 0.0;
    for i in 0..n {
        for j in 0..=m {
            let b = best[i * (m + 1) + j];
            if b == f32::NEG_INFINITY {
                continue;
            }
            for k in 0..=MOST.min(m - j) {
                let s = b + score(w[i], &p[j..j + k].concat());
                let to = (i + 1) * (m + 1) + j + k;
                if s > best[to] {
                    best[to] = s;
                    from[to] = k as u8;
                }
            }
        }
    }
    if best[n * (m + 1) + m] == f32::NEG_INFINITY {
        return None;
    }
    let mut out = vec![String::new(); n];
    let mut j = m;
    for i in (0..n).rev() {
        let k = from[(i + 1) * (m + 1) + j] as usize;
        out[i] = p[j - k..j].concat();
        j -= k;
    }
    Some(out)
}

/// Learns the rules. Takes a few seconds and happens once, during setup.
pub fn learn<'a>(list: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let words: Vec<(Vec<char>, Vec<String>)> = list
        .filter(|(w, _)| w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase()))
        .map(|(w, p)| (w.chars().collect::<Vec<_>>(), units(p)))
        .filter(|(w, p)| p.len() <= w.len() * 2 && !p.is_empty())
        .collect();
    let mut seen: HashMap<(char, String), f32> = HashMap::new();
    let mut total: HashMap<char, f32> = HashMap::new();
    let mut aligned = Vec::new();
    for round in 0..6 {
        let score = |c: char, s: &str| {
            if round == 0 {
                // At first: one sound per letter, vowels to vowels.
                let vowel = s.chars().any(|c| "aeiouæɑɐəɚɛɜɪᵻɔʊʌ".contains(c));
                let fits = s.is_empty() || vowel == "aeiouy".contains(c);
                return -(units(s).len() as f32 - 1.0).abs() - if fits { 0.0 } else { 3.0 };
            }
            let n = total.get(&c).copied().unwrap_or(0.0);
            ((seen.get(&(c, s.to_string())).copied().unwrap_or(0.0) + 0.01) / (n + 10.0)).ln()
        };
        // A part of the list is enough to find out which letter makes which sound.
        let step = if round < 5 { 8 } else { 1 };
        aligned = words.iter().step_by(step).filter_map(|(w, p)| align(w, p, &score).map(|a| (w, a))).collect::<Vec<_>>();
        let (mut s2, mut t2) = (HashMap::new(), HashMap::new());
        for (w, a) in &aligned {
            for (c, s) in w.iter().zip(a) {
                *s2.entry((*c, s.clone())).or_insert(0.0) += 1.0;
                *t2.entry(*c).or_insert(0.0) += 1.0;
            }
        }
        (seen, total) = (s2, t2);
    }
    // A wider view is only worth a rule if it says something else than the narrower ones.
    let mut rules: HashMap<String, String> = HashMap::new();
    for (n, v) in VIEWS.iter().enumerate() {
        let mut count: HashMap<String, HashMap<&str, u32>> = HashMap::new();
        for (w, a) in &aligned {
            for i in 0..w.len() {
                *count.entry(view(w, i, *v)).or_default().entry(a[i].as_str()).or_insert(0) += 1;
            }
        }
        let mut new = Vec::new();
        for (key, c) in count {
            let (sound, times) = c.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).unwrap();
            if n > 0 && (times < 2 || narrower(&rules, &key, n) == Some(sound)) {
                continue;
            }
            new.push((key, sound.to_string()));
        }
        rules.extend(new);
    }
    let mut lines: Vec<String> = rules.into_iter().map(|(k, s)| format!("{k}\t{s}\n")).collect();
    lines.sort();
    lines.concat()
}

/// What the rules with a narrower view say about the same place.
fn narrower<'a>(rules: &'a HashMap<String, String>, key: &str, n: usize) -> Option<&'a str> {
    let (l, rest) = key.split_once('[')?;
    let (c, r) = rest.split_once(']')?;
    VIEWS[..n].iter().rev().filter(|(a, b)| *a <= l.len() && *b <= r.len()).find_map(|(a, b)| rules.get(&format!("{}[{c}]{}", &l[l.len() - a..], &r[..*b]))).map(|s| s.as_str())
}

/// The sounds of an unknown word made of the letters a to z.
pub fn guess(rules: &Table, word: &str) -> String {
    let w: Vec<char> = word.chars().collect();
    let mut out = String::new();
    for i in 0..w.len() {
        if let Some(s) = VIEWS.iter().rev().find_map(|v| rules.get(&view(&w, i, *v))) {
            out.push_str(s);
        }
    }
    // Every word has exactly one main stress.
    let mut stressed = false;
    let mut fixed: String = out.chars().map(|c| if c == 'ˈ' && std::mem::replace(&mut stressed, true) { 'ˌ' } else { c }).collect();
    if !stressed {
        if let Some((at, _)) = fixed.char_indices().find(|(_, c)| "aeiouæɑɐəɚɛɜɪᵻɔʊʌ".contains(*c)) {
            fixed.insert(at, 'ˈ');
        }
    }
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        let t = Table::new("# note\nb || 2\na || 1\nb || 3\n".into(), " || ");
        assert_eq!((t.get("a"), t.get("b"), t.get("c"), t.len()), (Some("1"), Some("2"), None, 3));
    }

    /// Learns from most of the list and tries the rest. Needs the list: SENSATION_LIST=<file> cargo test --release -- --ignored
    #[test]
    #[ignore]
    fn unknown_words() {
        let all = Table::new(std::fs::read_to_string(std::env::var("SENSATION_LIST").unwrap()).unwrap(), " || ");
        let test = |w: &str| w.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 40 == 0;
        let t = std::time::Instant::now();
        let text = learn(all.rows().filter(|(w, _)| !test(w)));
        println!("learned in {:?}, {} rules, {} KB", t.elapsed(), text.lines().count(), text.len() / 1024);
        let rules = Table::new(text, "\t");
        let (mut n, mut right, mut wrong, mut total) = (0, 0, 0, 0);
        for (w, p) in all.rows().filter(|(w, _)| w.len() > 2 && test(w) && w.chars().all(|c| c.is_ascii_lowercase())) {
            let plain = |s: &str| units(s).iter().map(|u| u.trim_start_matches(['ˈ', 'ˌ']).to_string()).collect::<Vec<_>>();
            let (g, p) = (plain(&guess(&rules, w)), plain(p));
            let mut row: Vec<usize> = (0..=p.len()).collect();
            for (i, x) in g.iter().enumerate() {
                let mut last = row[0];
                row[0] = i + 1;
                for (j, y) in p.iter().enumerate() {
                    let new = (last + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
                    last = row[j + 1];
                    row[j + 1] = new;
                }
            }
            n += 1;
            right += (g == p) as usize;
            wrong += row[p.len()];
            total += p.len();
        }
        println!("{n} words never seen: {:.1}% completely right, {:.1}% of the sounds wrong", 100.0 * right as f32 / n as f32, 100.0 * wrong as f32 / total as f32);
        for w in ["srinjoy", "paracetamol", "dolo", "crocin", "jagannath", "sharma", "sertraline", "metformin", "samosa", "lidl"] {
            println!("  {w}: {}", guess(&rules, w));
        }
        assert!(right * 2 > n);
    }
}
