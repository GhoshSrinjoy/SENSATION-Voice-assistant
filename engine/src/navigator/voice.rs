//! Decides which sentence is spoken. A higher level interrupts a lower one, and what had to wait too long is not said
//! any more, because it is not true any more. Only an answer goes on after a warning, because somebody waits for it.

use std::collections::VecDeque;

/// What the voice of the device has to do now.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Be quiet at once.
    Stop,
    Say(String),
}

#[derive(Default)]
pub struct Voice {
    /// Does the voice of the device speak right now? None if there is none. A sentence then takes as long as reading it
    /// aloud, so that the next one does not come too early.
    pub busy: Option<bool>,
    until: u64,
    level: u32,
    waiting: Option<(String, u32, u64)>,
    /// What is left of an answer, until when it is worth something, and is its first part being spoken right now?
    answer: VecDeque<String>,
    keep: u64,
    answering: bool,
    pub orders: VecDeque<Order>,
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
        if self.speaks(now) { self.level.max(answer).max(self.waiting.as_ref().map_or(0, |w| w.1)) } else { answer }
    }

    /// Speaks now, or as soon as the current sentence is over. False if something more important is waiting already.
    /// Without `wait` it is also false if something as important is being spoken. Whoever has to be heard tries it again.
    pub fn say(&mut self, text: &str, level: u32, wait: bool, now: u64) -> bool {
        let speaks = self.speaks(now);
        // Between two parts of an answer there is a moment of silence, and that is not for news.
        if level > if speaks { self.level } else { u32::from(self.answers(now)) } {
            if speaks {
                self.orders.push_back(Order::Stop);
            } else {
                self.heard();
            }
            self.start(text, level, now);
        } else if wait && self.waiting.as_ref().is_none_or(|w| level >= w.1) {
            self.waiting = Some((text.into(), level, now));
        } else {
            return false;
        }
        true
    }

    /// The answer to a question. A warning interrupts it, and then it goes on with the sentence that was cut off. After
    /// `keep` milliseconds it is not worth anything any more.
    pub fn answer(&mut self, text: &str, keep: u64, now: u64) {
        if self.speaks(now) && (self.answering || self.level < 2) {
            self.orders.push_back(Order::Stop);
            self.busy = self.busy.map(|_| false);
            self.until = 0;
        }
        self.answering = false;
        self.answer = parts(text);
        self.keep = now + keep;
        self.tick(now);
    }

    /// The part of the answer that was spoken is over.
    fn heard(&mut self) {
        if std::mem::take(&mut self.answering) {
            self.answer.pop_front();
        }
    }

    fn start(&mut self, text: &str, level: u32, now: u64) {
        self.answering = false;
        self.until = now + 400 + (text.chars().count() as u64 * 1000).div_ceil(16);
        self.busy = self.busy.map(|_| true);
        self.level = level;
        self.orders.push_back(Order::Say(text.into()));
    }

    /// The sentence that waits gets its turn, or an answer goes on.
    pub fn tick(&mut self, now: u64) {
        if self.speaks(now) {
            return;
        }
        self.heard();
        if now > self.keep {
            self.answer.clear();
        }
        // An answer goes on first, but nobody misses a warning or steps on the way because of it.
        let age = |w: &(String, u32, u64)| now.saturating_sub(w.2);
        if let Some(w) = self.waiting.take_if(|w| self.answer.is_empty() || w.1 > 2 || w.1 == 2 && age(w) > 2000)
            && age(&w) < if w.1 >= 2 { 6000 } else { 3000 }
        {
            self.start(&w.0, w.1, now);
        } else if let Some(next) = self.answer.front().cloned() {
            self.start(&next, 2, now);
            self.answering = true;
        }
    }

    /// Silence. The next sentence is spoken again.
    pub fn stop(&mut self) {
        self.waiting = None;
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

    #[test]
    fn a_warning_comes_first() {
        let mut v = Voice { busy: Some(false), ..Voice::default() };
        assert!(v.say("Bus stop on the right.", 1, true, 0) && v.say("Careful, person ahead!", 3, true, 100));
        assert_eq!(v.orders.make_contiguous(), [Order::Say("Bus stop on the right.".into()), Order::Stop, Order::Say("Careful, person ahead!".into())]);
        assert_eq!(v.speaking(200), 3);
        assert!(v.say("In 20 meters: 12 steps down.", 2, true, 200));
        assert!(!v.say("Bakery on the left.", 1, true, 300), "less important than what waits");
        assert!(!v.say("I do not see the ground.", 3, false, 300), "it has to be tried again");
        v.orders.clear();
        v.tick(400);
        assert!(v.orders.is_empty(), "the warning is still being spoken");
        v.busy = Some(false);
        v.tick(1500);
        assert_eq!((v.orders.pop_front(), v.speaking(1600)), (Some(Order::Say("In 20 meters: 12 steps down.".into())), 2));
        assert!(v.say("Now on Mill Lane.", 1, true, 1700));
        v.busy = Some(false);
        v.tick(9000);
        assert!(v.orders.is_empty(), "that is not true any more");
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
        assert!(v.say("Now on Mill Lane.", 1, true, 0));
        v.answer(&format!("{one} {two}"), 30_000, 100);
        assert_eq!(next(&mut v, false, 200), ["Now on Mill Lane.", "-", one], "news do not hold an answer up");
        assert!(v.say("Careful, person ahead!", 3, true, 1000) && v.speaking(1000) == 3);
        assert_eq!(next(&mut v, true, 2500), ["-", "Careful, person ahead!", one], "it was cut off, so it begins again");
        v.busy = Some(false);
        assert!(v.speaking(6000) == 2 && !v.say("Bakery on the left.", 1, false, 6000), "the answer has a second part");
        assert!(v.say("In 20 meters: 12 steps down.", 2, true, 6000));
        assert_eq!(next(&mut v, true, 8000), ["In 20 meters: 12 steps down.", two]);
        assert_eq!((next(&mut v, true, 12_000).len(), v.waits(), v.speaking(12_000)), (0, false, 0));

        v.answer(one, 6000, 20_000);
        assert!(v.say("Careful, wall ahead!", 3, true, 20_100));
        assert_eq!(next(&mut v, true, 27_000), [one, "-", "Careful, wall ahead!"], "and now it is too old");
        v.answer(one, 30_000, 30_000);
        v.listens();
        assert_eq!((next(&mut v, true, 33_000), v.waits()), (vec![one.to_string()], false), "somebody asks something else");
    }

    #[test]
    fn without_a_voice_sentences_take_their_time() {
        let mut v = Voice::default();
        assert!(v.say("Careful, person ahead!", 3, true, 1000) && !v.say("The camera sees nothing.", 3, false, 1500));
        assert!(v.speaking(2700) == 3 && v.speaking(2800) == 0 && v.say("The camera sees nothing.", 3, false, 2800));
    }
}
