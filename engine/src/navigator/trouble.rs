//! Something that keeps the navigator from helping. It is told after some seconds, as soon as it can be heard, and again
//! while it lasts, less and less often: one sentence is easily missed, and silence must not sound like safety.

use super::{Event, Kind, Navigator};

pub const TROUBLES: usize = 9;

#[derive(Clone, Copy)]
pub enum Which {
    CameraStopped,
    PositionStopped,
    NoPosition,
    /// The camera gives no pictures.
    Gone,
    Dark,
    NoGround,
    Slow,
    Late,
    OffTheMap,
}

pub struct Trouble {
    /// So many milliseconds of it are nothing. A finger on the lens for a moment is nothing. Two seconds are.
    after: u64,
    text: &'static str,
    /// What is said when it has passed.
    over: &'static str,
    level: u32,
    next: Option<u64>,
    pub told: u32,
}

impl Trouble {
    pub fn forget(&mut self) {
        self.next = None;
        self.told = 0;
    }

    /// Do not wait any longer to tell it.
    pub fn hurry(&mut self) {
        if self.told == 0 {
            self.next = Some(0);
        }
    }
}

pub fn all() -> [Trouble; TROUBLES] {
    let t = |after, text, over, level| Trouble { after, text, over, level, next: None, told: 0 };
    [
        t(0, "", "The part for the camera works again.", 3),
        t(0, "", "The part for the position works again.", 3),
        t(0, "I have no position. The map is silent until I have one.", "I have a position again.", 2),
        t(2500, "", "The camera works again.", 3),
        t(2000, "The camera sees nothing. It is dark or covered.", "The camera sees again.", 3),
        t(3000, "I do not see the ground, so I cannot warn you. The camera has to look straight ahead.", "I see the ground again.", 2),
        t(0, "", "I am fast enough again.", 2),
        t(0, "", "The camera is fast again.", 2),
        t(3000, "", "I am on the map again.", 2),
    ]
}

/// The texts of the worst ones that are always the same.
pub fn warnings() -> impl Iterator<Item = String> {
    all().into_iter().filter(|t| t.level > 2 && !t.text.is_empty()).map(|t| t.text.into())
}

impl Navigator {
    /// Is this trouble there now? An empty text takes the usual one.
    pub(super) fn trouble(&mut self, which: Which, there: bool, text: &str, now: u64) {
        let t = &mut self.troubles[which as usize];
        if !there {
            let (told, over, level) = (t.told, t.over, t.level);
            t.forget();
            if told > 0 {
                self.emit(Event::new(Kind::Status, over, level - 1), now);
            }
            return;
        }
        let next = *t.next.get_or_insert(now + t.after);
        let e = Event::new(Kind::Problem, if text.is_empty() { t.text } else { text }, t.level);
        if now >= next && self.tell(e, false, now) {
            let t = &mut self.troubles[which as usize];
            t.told += 1;
            t.next = Some(now + (15_000 << t.told.min(12)));
        }
    }
}
