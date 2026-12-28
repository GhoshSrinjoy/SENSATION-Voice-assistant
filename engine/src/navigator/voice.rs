//! Decides which sentence is spoken. A higher level interrupts a lower one, and what had to wait too long is not said
//! any more, because it is not true any more.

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
    pub orders: VecDeque<Order>,
}

impl Voice {
    fn speaks(&self, now: u64) -> bool {
        self.busy.unwrap_or(now < self.until)
    }

    /// Is there a sentence that waits for its turn? Then `tick` belongs some times in every second.
    pub fn waits(&self) -> bool {
        self.waiting.is_some()
    }

    /// The level of the sentence that is being spoken or comes next, 0 for silence.
    pub fn speaking(&self, now: u64) -> u32 {
        if self.speaks(now) { self.level.max(self.waiting.as_ref().map_or(0, |w| w.1)) } else { 0 }
    }

    /// Speaks now, or as soon as the current sentence is over. False if something more important is waiting already.
    /// Without `wait` it is also false if something as important is being spoken. Whoever has to be heard tries it again.
    pub fn say(&mut self, text: &str, level: u32, wait: bool, now: u64) -> bool {
        if !self.speaks(now) {
            self.start(text, level, now);
        } else if level > self.level {
            self.orders.push_back(Order::Stop);
            self.start(text, level, now);
        } else if wait && self.waiting.as_ref().is_none_or(|w| level >= w.1) {
            self.waiting = Some((text.into(), level, now));
        } else {
            return false;
        }
        true
    }

    fn start(&mut self, text: &str, level: u32, now: u64) {
        self.until = now + 400 + (text.chars().count() as u64 * 1000).div_ceil(16);
        self.busy = self.busy.map(|_| true);
        self.level = level;
        self.orders.push_back(Order::Say(text.into()));
    }

    /// The sentence that waits gets its turn.
    pub fn tick(&mut self, now: u64) {
        if self.waiting.is_some() && !self.speaks(now) {
            let (text, level, since) = self.waiting.take().unwrap();
            if now - since.min(now) < if level >= 2 { 6000 } else { 3000 } {
                self.start(&text, level, now);
            }
        }
    }

    /// Silence. The next sentence is spoken again.
    pub fn stop(&mut self) {
        self.waiting = None;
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
    fn without_a_voice_sentences_take_their_time() {
        let mut v = Voice::default();
        assert!(v.say("Careful, person ahead!", 3, true, 1000) && !v.say("The camera sees nothing.", 3, false, 1500));
        assert!(v.speaking(2700) == 3 && v.speaking(2800) == 0 && v.say("The camera sees nothing.", 3, false, 2800));
    }
}
