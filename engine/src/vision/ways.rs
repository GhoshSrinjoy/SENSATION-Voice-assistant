//! Which way of running a model is the right one now? Graphics get busy or hot, and a driver can fail. Then another way
//! goes on, if there is one that gave correct results on this device. Pure logic: whoever uses it measures the time and
//! opens the models.
//!
//! It never changes what a model can see. On recorded walks only the time for the distances decided how much was said in
//! time. Fewer names or a smaller model for them did not help.

use std::collections::VecDeque;

/// So many pictures tell how long one usually takes.
const PICTURES: usize = 9;
/// Milliseconds until a way that was slow or has failed is tried again. Every time it is twice as long.
const PAUSE: u64 = 120_000;

struct Way {
    /// Milliseconds for a picture when this device was measured.
    measured: f32,
    /// What it needed when it was used last, and until when that counts more.
    seen: f32,
    until: u64,
    left: u32,
}

pub struct Ways {
    all: Vec<Way>,
    now: usize,
    enough: f32,
    last: VecDeque<f64>,
}

impl Ways {
    /// `measured` has the milliseconds for a picture of every correct way, and the first one is used now. As long as it
    /// needs less than `enough`, nothing changes.
    pub fn new(measured: &[f32], enough: f32) -> Ways {
        let all = measured.iter().map(|m| Way { measured: *m, seen: f32::INFINITY, until: 0, left: 0 }).collect();
        Ways { all, now: 0, enough, last: VecDeque::new() }
    }

    /// One picture took so long. Returns another way that is better now. Open it while this one goes on, then call `went`.
    pub fn took(&mut self, ms: f32, now: u64) -> Option<usize> {
        if self.last.len() == PICTURES {
            self.last.pop_front();
        }
        self.last.push_back(ms as f64);
        if self.last.len() < PICTURES {
            return None;
        }
        let present = usual(self.last.iter().copied().collect()) as f32;
        self.all[self.now].seen = present;
        let (ms, other, seen) = self.best(now)?;
        // The other one may be slower too by now, for example because the whole device is hot. So its old number has to be
        // much better, and a fresh one only a little.
        let (times, least) = if seen { (1.15, 15.0) } else { (1.5, 40.0) };
        (present > self.enough && ms * times < present && present - ms > least).then_some(other)
    }

    /// The present way does not work any more. Returns the best other one, or None if there is none.
    pub fn failed(&mut self, now: u64) -> Option<usize> {
        self.all.get_mut(self.now)?.seen = f32::INFINITY;
        self.best(now).filter(|b| b.0.is_finite()).map(|b| b.1)
    }

    /// From now on this one is used.
    pub fn went(&mut self, to: usize, now: u64) {
        let from = &mut self.all[self.now];
        from.until = now + (PAUSE << from.left.min(5));
        from.left += 1;
        self.now = to.min(self.all.len() - 1);
        self.last.clear();
    }

    /// The fastest of the others: what it probably needs, which one it is, and whether that was seen lately.
    fn best(&self, now: u64) -> Option<(f32, usize, bool)> {
        let others = self.all.iter().enumerate().filter(|(i, _)| *i != self.now);
        others.map(|(i, w)| if now < w.until { (w.seen, i, true) } else { (w.measured, i, false) }).min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// The average without the best and the worst quarter. A median would jump if every second picture takes longer.
pub fn usual(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    let cut = times.len() / 4;
    let middle = &times[cut..times.len() - cut];
    middle.iter().sum::<f64>() / middle.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures one after the other from this time on. Returns the time and the wish for another way, if there was one.
    fn pictures(w: &mut Ways, from: u64, count: u32, ms: f32) -> (u64, Option<usize>) {
        let mut t = from;
        for _ in 0..count {
            t += ms as u64;
            if let Some(other) = w.took(ms, t) {
                return (t, Some(other));
            }
        }
        (t, None)
    }

    #[test]
    fn busy_graphics_give_way_to_the_processor() {
        let mut w = Ways::new(&[15.0, 130.0], 150.0);
        let (t, other) = pictures(&mut w, 0, 500, 15.0);
        assert_eq!(other, None);
        assert_eq!(w.took(900.0, t), None, "one slow picture is nothing");
        let (t, _) = pictures(&mut w, t, 20, 15.0);
        let (t, other) = pictures(&mut w, t, 20, 500.0);
        assert_eq!(other, Some(1));
        assert!(t < 14_000, "that took some seconds and not minutes: {t}");
        w.went(1, t);
        assert_eq!(pictures(&mut w, t, 5000, 130.0).1, None, "that is fast enough, so it stays");
    }

    #[test]
    fn a_hot_device_is_slow_everywhere() {
        let mut w = Ways::new(&[100.0, 180.0], 150.0);
        let (t, other) = pictures(&mut w, 0, 100, 300.0);
        assert_eq!(other, Some(1));
        w.went(1, t);
        let (t, other) = pictures(&mut w, t, 100, 540.0);
        assert_eq!(other, Some(0), "the other one is even slower, so back at once");
        w.went(0, t);
        let (again, other) = pictures(&mut w, t, 10_000, 300.0);
        assert!(other == Some(1) && (119_000..123_000).contains(&(again - t)), "it is tried again after two minutes: {}", again - t);
        w.went(1, again);
        let (t, _) = pictures(&mut w, again, 100, 540.0);
        w.went(0, t);
        assert!(pictures(&mut w, t, 10_000, 300.0).0 - t > 239_000, "and then after four");
        assert_eq!(pictures(&mut Ways::new(&[100.0, 180.0], 150.0), 0, 100, 250.0).1, None, "the other one would hardly be better");
    }

    #[test]
    fn a_broken_driver() {
        let mut w = Ways::new(&[15.0, 130.0, 90.0], 150.0);
        assert_eq!(w.failed(1000), Some(2));
        w.went(2, 1000);
        assert_eq!(w.failed(2000), Some(1), "not back to the one that has just failed");
        w.went(1, 2000);
        assert_eq!(w.failed(3000), None);
        assert_eq!(w.failed(200_000), Some(0), "after some minutes it may work again");
        assert_eq!((Ways::new(&[15.0], 150.0).failed(0), Ways::new(&[], 150.0).failed(0)), (None, None));
    }

    #[test]
    fn a_usual_time() {
        // If only every second picture takes long, that is one message and not a new one every few seconds.
        let times: Vec<f64> = [700.0, 480.0].repeat(9);
        assert!(times.windows(9).all(|w| (550.0..630.0).contains(&usual(w.to_vec()))));
        assert_eq!(usual([vec![100.0; 8], vec![5000.0]].concat()), 100.0);
    }
}
