//! Decides which sentence is spoken. A higher level interrupts a lower one, and what had to wait too long is not said
//! any more, because it is not true any more. After a warning, an answer and important news go on where they were cut off,
//! like somebody who was interrupted. Next to a busy street a long sentence would never come to its end otherwise.

use std::collections::VecDeque;

/// What the voice of the device has to do now.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Be quiet at once.
    Stop,
    Say(String),
}

const PACE: f32 = 90.0;

#[derive(Default)]
pub struct Voice {
    /// Does the voice of the device speak right now? None if there is none. A sentence then takes as long as reading it
    /// aloud, so that the next one does not come too early.
    pub busy: Option<bool>,
    until: u64,
    level: u32,
    /// What is being spoken, and since when.
    current: Option<(Sentence, u64)>,
    /// Milliseconds for a letter, as the sentences until now have shown. Before that, `PACE` is assumed. Most voices need about 65.
    pace: Option<f32>,
    /// What was cut off without getting any further, and how many times.
    stuck: (String, usize),
    waiting: Option<Sentence>,
    /// What is left of an answer, until when it is worth something, and is its first part being spoken right now?
    answer: VecDeque<String>,
    keep: u64,
    answering: bool,
    pub orders: VecDeque<Order>,
}

struct Sentence {
    text: String,
    level: u32,
    /// When it was new. After a warning that is some time ago.
    time: u64,
    once: bool,
}

/// A letter for the ear. A number has more of them than for the eye: "880" takes as long as a long word.
fn letters(c: char) -> usize {
    if c.is_ascii_digit() { 5 } else { 1 }
}

fn length(text: &str) -> usize {
    text.chars().map(letters).sum()
}

/// What is left if somebody has surely heard so many letters: everything after the last comma, colon or full stop. If it was
/// cut off before the first one, it goes on with a word, because otherwise it would begin again and again.
fn rest(text: &str, heard: usize) -> &str {
    if heard >= length(text) {
        return "";
    }
    let (mut part, mut word, mut long) = (0, 0, 0);
    for (i, c) in text.char_indices() {
        long += letters(c);
        if long > heard {
            break;
        }
        if c == ' ' {
            word = i + 1;
            if text[..i].ends_with([',', ':', '.']) {
                part = word;
            }
        }
    }
    &text[if part > 0 { part } else { word }..]
}

/// Sentences that can be spoken one by one. Short ones stay together, because every pause sounds like the end.
fn parts(text: &str) -> VecDeque<String> {
    let (mut out, mut start) = (VecDeque::new(), 0);
    for (i, _) in text.match_indices(". ") {
        if i - start >= 40 {
            out.push_back(text[start..=i].into());
            start = i + 2;
        }
    }
    out.push_back(text[start..].into());
    out
}

impl Voice {
    fn speaks(&self, now: u64) -> bool {
        self.busy.unwrap_or(now < self.until)
    }

    /// Somebody talks to the device now. Only a warning may interrupt that, and nobody waits for an older answer any more.
    pub fn listens(&mut self) {
        self.answer.clear();
        self.answering = false;
        self.current = None;
        self.level = 2;
        self.busy = Some(true);
    }

    /// Is there a sentence that waits for its turn? Then `tick` belongs some times in every second.
    pub fn waits(&self) -> bool {
        self.waiting.is_some() || !self.answer.is_empty()
    }

    /// Is there a part of an answer that nobody has heard yet?
    fn answers(&self, now: u64) -> bool {
        self.answer.len() > usize::from(self.answering && !self.speaks(now))
    }

    /// The level of the sentence that is being spoken or comes next, 0 for silence.
    pub fn speaking(&self, now: u64) -> u32 {
        let answer = if self.answers(now) { 2 } else { 0 };
        if self.speaks(now) { self.level.max(answer).max(self.waiting.as_ref().map_or(0, |w| w.level)) } else { answer }
    }

    /// Speaks now, or as soon as the current sentence is over. False if something more important is waiting already.
    /// Without `wait` it is also false if something as important is being spoken. Whoever has to be heard tries it again.
    ///
    /// What is said only `once`, such as steps on the way, goes on after a warning. Everything else comes again by itself while
    /// it is true: what the camera sees with a new distance, and a problem after some time.
    pub fn say(&mut self, text: &str, level: u32, wait: bool, once: bool, now: u64) -> bool {
        let speaks = self.speaks(now);
        if let Some((s, _)) = &mut self.current
            && speaks
            && level > self.level
            && s.text == text
        {
            (self.level, s.level, s.once) = (level, level, s.once || once); // the same words matter more now, and nobody needs them twice
            return true;
        }
        let sentence = Sentence { text: text.into(), level, time: now, once };
        // Between two parts of an answer there is a moment of silence, and that is not for news.
        if level > if speaks { self.level } else { u32::from(self.answers(now)) } {
            if speaks {
                self.orders.push_back(Order::Stop);
                self.cut(now);
            } else {
                self.heard(now);
            }
            self.start(sentence, now);
        } else if wait && self.waiting.as_ref().is_none_or(|w| level >= w.level) {
            self.waiting = Some(sentence);
        } else {
            return false;
        }
        true
    }

    /// The answer to a question. A warning interrupts it, and then it goes on. After `keep` milliseconds it is not worth
    /// anything any more.
    pub fn answer(&mut self, text: &str, keep: u64, now: u64) {
        if self.speaks(now) && (self.answering || self.level < 2) {
            self.orders.push_back(Order::Stop);
            self.busy = self.busy.map(|_| false);
            self.until = 0;
            self.current = None;
        }
        self.answering = false;
        self.stuck = Default::default();
        self.answer = parts(text);
        self.keep = now + keep;
        self.tick(now);
    }

    /// What was spoken is over. A short sentence, or a warning that was made before, would not tell how fast the voice is.
    fn heard(&mut self, now: u64) {
        if let Some((s, begin)) = self.current.take()
            && self.busy.is_some()
            && s.level < 3
            && length(&s.text) >= 20
        {
            let pace = (now.saturating_sub(begin) as f32 / length(&s.text) as f32).clamp(25.0, 200.0);
            // Too slow only means to hear some words twice. Too fast would leave words out, so nothing makes it fast at once.
            self.pace = Some(pace.max(0.9 * self.pace.unwrap_or(PACE)));
        }
        if std::mem::take(&mut self.answering) {
            self.answer.pop_front();
        }
    }

    /// Something more important interrupts. Keeps what nobody has heard yet.
    fn cut(&mut self, now: u64) {
        let Some((s, begin)) = self.current.take() else { return };
        // That is careful, so more was heard than this. If the same words are cut off again and again, it goes on after them.
        let heard = (now.saturating_sub(begin + 300) as f32 / (1.1 * self.pace.unwrap_or(PACE))) as usize;
        let times = if self.stuck.0 == s.text { self.stuck.1 } else { 0 };
        let text = rest(&s.text, heard + 5 * times).to_string();
        self.stuck = if text.len() < s.text.len() { Default::default() } else { (text.clone(), times + usize::from(heard >= 5)) };
        if self.answering {
            self.answer.pop_front();
            if !text.is_empty() {
                self.answer.push_front(text);
            }
        } else if s.once && s.level == 2 && !text.is_empty() && self.waiting.as_ref().is_none_or(|w| w.level < 2) {
            self.waiting = Some(Sentence { text, ..s });
        }
    }

    fn start(&mut self, s: Sentence, now: u64) {
        self.answering = false;
        self.until = now + 400 + (s.text.chars().count() as u64 * 1000).div_ceil(16);
        self.busy = self.busy.map(|_| true);
        self.level = s.level;
        self.orders.push_back(Order::Say(s.text.clone()));
        self.current = Some((s, now));
    }

    /// The sentence that waits gets its turn, or an answer goes on.
    pub fn tick(&mut self, now: u64) {
        if self.speaks(now) {
            return;
        }
        self.heard(now);
        if now > self.keep {
            self.answer.clear();
        }
        // An answer goes on first, but nobody misses a warning or steps on the way because of it.
        let age = |w: &Sentence| now.saturating_sub(w.time);
        if let Some(w) = self.waiting.take_if(|w| self.answer.is_empty() || w.level > 2 || w.level == 2 && age(w) > 2000)
            && age(&w) < if w.level >= 2 { 6000 } else { 3000 }
        {
            self.start(w, now);
        } else if let Some(text) = self.answer.front().cloned() {
            self.start(Sentence { text, level: 2, time: now, once: true }, now);
            self.answering = true;
        }
    }

    /// Silence. The next sentence is spoken again.
    pub fn stop(&mut self) {
        self.waiting = None;
        self.current = None;
        self.answer.clear();
        self.answering = false;
        self.busy = self.busy.map(|_| false);
        self.until = 0;
        self.orders.push_back(Order::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(v: &mut Voice, text: &str, level: u32, wait: bool, now: u64) -> bool {
        v.say(text, level, wait, true, now)
    }

    #[test]
    fn a_warning_comes_first() {
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        assert!(say(&mut v, "Bus stop on the right.", 1, true, 0) && say(&mut v, "Careful, person ahead!", 3, true, 100));
        assert_eq!(v.orders.make_contiguous(), [Order::Say("Bus stop on the right.".into()), Order::Stop, Order::Say("Careful, person ahead!".into())]);
        assert_eq!(v.speaking(200), 3);
        assert!(say(&mut v, "In 20 meters: 12 steps down.", 2, true, 200));
        assert!(!say(&mut v, "Bakery on the left.", 1, true, 300), "less important than what waits");
        assert!(!say(&mut v, "I do not see the ground.", 3, false, 300), "it has to be tried again");
        v.orders.clear();
        v.tick(400);
        assert!(v.orders.is_empty(), "the warning is still being spoken");
        v.busy = Some(false);
        v.tick(1500);
        assert_eq!((v.orders.pop_front(), v.speaking(1600)), (Some(Order::Say("In 20 meters: 12 steps down.".into())), 2));
        assert!(say(&mut v, "Now on Mill Lane.", 1, true, 1700));
        v.busy = Some(false);
        v.tick(9000);
        assert!(v.orders.is_empty(), "that is not true any more");
    }

    #[test]
    fn the_same_words_do_not_begin_again() {
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        let bench = "Bench slightly right, about 5 meters.";
        assert!(say(&mut v, bench, 1, false, 0) && say(&mut v, bench, 2, false, 400));
        assert_eq!((v.orders.drain(..).collect::<Vec<_>>(), v.speaking(500)), (vec![Order::Say(bench.into())], 2));
        v.busy = Some(false);
        assert!(say(&mut v, bench, 2, false, 9000) && v.orders.len() == 1, "later it is news again");
    }

    #[test]
    fn an_answer_goes_on_after_a_warning() {
        let [one, two] = ["Pharmacy at the market, 710 meters ahead of you.", "Then another one, 730 meters. To go there, say: take me there."];
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        let next = |v: &mut Voice, over: bool, now: u64| {
            v.busy = Some(!over);
            v.tick(now);
            v.orders.drain(..).map(|o| if let Order::Say(t) = o { t } else { "-".into() }).collect::<Vec<_>>()
        };
        assert!(say(&mut v, "Now on Mill Lane.", 1, true, 0));
        v.answer(&format!("{one} {two}"), 30_000, 100);
        assert_eq!(next(&mut v, false, 200), ["Now on Mill Lane.", "-", one], "news do not hold an answer up");
        assert!(say(&mut v, "Careful, person ahead!", 3, true, 1000) && v.speaking(1000) == 3);
        assert_eq!(next(&mut v, true, 2500), ["-", "Careful, person ahead!", one], "it was cut off, so it begins again");
        v.busy = Some(false);
        assert!(v.speaking(6000) == 2 && !say(&mut v, "Bakery on the left.", 1, false, 6000), "the answer has a second part");
        assert!(say(&mut v, "In 20 meters: 12 steps down.", 2, true, 6000));
        assert_eq!(next(&mut v, true, 8000), ["In 20 meters: 12 steps down.", two]);
        assert_eq!((next(&mut v, true, 12_000).len(), v.waits(), v.speaking(12_000)), (0, false, 0));

        v.answer(one, 6000, 20_000);
        assert!(say(&mut v, "Careful, wall ahead!", 3, true, 20_100));
        assert_eq!(next(&mut v, true, 27_000), [one, "-", "Careful, wall ahead!"], "and now it is too old");
        v.answer(one, 30_000, 30_000);
        v.listens();
        assert_eq!((next(&mut v, true, 33_000), v.waits()), (vec![one.to_string()], false), "somebody asks something else");
    }

    #[test]
    fn it_goes_on_where_it_was_cut_off() {
        let way = "The way to the pharmacy at the market: 880 meters, about 15 minutes.";
        assert_eq!([0, 42, 64, 200].map(|n| rest(way, n)), [way, "880 meters, about 15 minutes.", "about 15 minutes.", ""]);
        assert_eq!(rest(way, 17), "pharmacy at the market: 880 meters, about 15 minutes.", "there was no comma yet");
        let end = "First 130 meters along Mill Lane, then turn left into Main Street.";
        // Speaks both sentences, with a warning of a second and a half again and again. Returns how long that takes and how
        // often it speaks. Whatever it leaves out must have been heard. Two letters less are fine, a space makes no sound.
        let speak = |every: u64, letter: u64| {
            let mut v = Voice { busy: Some(false), ..Voice::default() };
            v.answer(&format!("{way} {end}"), 60_000, 0);
            // Until when it speaks, how often it has begun, which sentence, and how many letters of it somebody has heard.
            let (mut over, mut times, mut whole, mut heard) = (0, 0, way, 0);
            let mut speaks: Option<(usize, u64)> = None;
            for now in (0..70_000).step_by(100) {
                if let Some((from, begin)) = speaks {
                    heard = heard.max(from + (now.min(over) - begin) as usize / letter as usize);
                }
                for o in v.orders.drain(..) {
                    speaks = None;
                    let Order::Say(t) = o else {
                        over = now;
                        continue;
                    };
                    times += 1;
                    if t.starts_with("Careful") {
                        over = now + 1500;
                        continue;
                    }
                    if whole == way && end.ends_with(&t) {
                        assert!(heard + 2 >= length(way), "with {letter} ms for a letter nobody has heard the end of the first sentence");
                        (whole, heard) = (end, 0);
                    }
                    let from = length(whole) - length(&t);
                    assert!(from <= heard + 2, "with {letter} ms for a letter nobody has heard what is before: {t}");
                    speaks = Some((from, now));
                    over = now + letter * length(&t) as u64;
                }
                v.busy = Some(now < over);
                v.tick(now);
                if now % every == every - 100 {
                    say(&mut v, "Careful, person ahead!", 3, true, now);
                }
                if !v.waits() && now >= over && v.orders.is_empty() {
                    return (now, times);
                }
            }
            (70_000, times)
        };
        // Nobody interrupts, then warnings that leave less and less time in between. With 95 milliseconds the voice is slow.
        for (every, limits) in [(100_000, [8, 11, 16]), (7000, [11, 14, 26]), (5000, [12, 20, 30]), (4000, [24, 32, 43]), (3000, [45, 51, 54])] {
            for (letter, limit) in [45, 65, 95].into_iter().zip(limits) {
                let (time, times) = speak(every, letter);
                assert!(time <= 1000 * limit, "{letter} ms for a letter, a warning every {every} ms: it takes {time} ms");
                assert!(every < 100_000 || times == 2, "nobody interrupts, but it begins {times} times");
            }
        }
    }

    #[test]
    fn nothing_is_left_out_because_of_what_was_before() {
        let way = "The way to the pharmacy at the market: 880 meters, about 15 minutes.";
        let cut = |v: &mut Voice, now: u64| {
            v.busy = Some(true);
            assert!(say(v, "Careful, person ahead!", 3, true, now));
            v.busy = Some(false);
            v.tick(now + 1500);
            v.orders.drain(..).next_back()
        };
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        for t in [0, 5000, 10_000] {
            assert!(v.say("Something ahead, about 5 meters.", 2, true, false, t));
            assert_eq!(cut(&mut v, t + 900), Some(Order::Say("Careful, person ahead!".into())), "nobody hears the rest of it");
        }
        v.answer(way, 30_000, 20_000);
        assert_eq!(cut(&mut v, 20_900), Some(Order::Say("way to the pharmacy at the market: 880 meters, about 15 minutes.".into())), "six letters were heard");

        // A voice that does not work yet is silent at once. That does not mean that it is fast.
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        assert!(v.say("You are near the market. It is on your right.", 2, true, true, 0));
        v.busy = Some(false);
        v.answer(way, 30_000, 100);
        assert_eq!(cut(&mut v, 2100), Some(Order::Say("pharmacy at the market: 880 meters, about 15 minutes.".into())), "it was at most 20 letters");
    }

    #[test]
    fn a_warning_does_not_make_steps_disappear() {
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        let next = |v: &mut Voice, now: u64| {
            v.busy = Some(false);
            v.tick(now);
            v.orders.drain(..).next_back()
        };
        assert!(say(&mut v, "In 20 meters: 12 steps down.", 2, true, 0) && say(&mut v, "Careful, person ahead!", 3, true, 2800));
        assert_eq!(next(&mut v, 4000), Some(Order::Say("12 steps down.".into())), "the first half was heard");
        assert!(say(&mut v, "Careful, person ahead!", 3, true, 4100));
        assert_eq!(next(&mut v, 5600), Some(Order::Say("12 steps down.".into())));
        assert!(say(&mut v, "Careful, person ahead!", 3, true, 5700));
        assert_eq!(next(&mut v, 7200), Some(Order::Say("Careful, person ahead!".into())), "that is not true any more");
        assert!(say(&mut v, "Bakery on the left.", 1, true, 9000) && say(&mut v, "Careful, person ahead!", 3, true, 9500));
        assert_eq!((next(&mut v, 11_000), v.waits()), (Some(Order::Say("Careful, person ahead!".into())), false), "nobody needs this one");
        assert!(v.say("Something ahead, about 5 meters.", 2, true, false, 20_000) && say(&mut v, "Careful, person ahead!", 3, true, 20_700));
        assert!(!v.waits(), "the camera says that again, with a new distance");
    }

    #[test]
    fn without_a_voice_sentences_take_their_time() {
        let mut v = Voice::default();
        assert!(say(&mut v, "Careful, person ahead!", 3, true, 1000) && !say(&mut v, "The camera sees nothing.", 3, false, 1500));
        assert!(v.speaking(2700) == 3 && v.speaking(2800) == 0 && say(&mut v, "The camera sees nothing.", 3, false, 2800));
    }
}
