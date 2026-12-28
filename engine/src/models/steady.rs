//! A model that can run in more than one correct way on this device. If the present one gets slow or fails, another one
//! goes on. `Ways` decides when.

use super::{Answer, FORM, Way};
use crate::vision::prepare::Picture;
use crate::vision::ways::Ways;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

pub trait Model: Send + 'static {
    type Out;
    fn see(&mut self, picture: Picture) -> Answer<Self::Out>;
}

type Open<M> = Arc<dyn Fn(Way) -> Answer<M> + Send + Sync>;

/// Nobody has to hear that, but a log can keep it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub from: Way,
    pub to: Way,
    /// It had an error. Otherwise it was slow.
    pub failed: bool,
}

pub struct Steady<M: Model> {
    ways: Vec<Way>,
    rule: Ways,
    present: usize,
    model: M,
    open: Open<M>,
    /// Another way that is being opened while the present one goes on.
    other: Option<(usize, Receiver<Answer<M>>)>,
    start: Instant,
    pub change: Option<Change>,
}

impl<M: Model> Steady<M> {
    /// `ways` are the correct ways with the milliseconds that each one needed when this device was measured, the best one
    /// first. As long as a picture needs less than `enough`, nothing changes.
    pub fn new(ways: &[(Way, f32)], enough: f32, open: impl Fn(Way) -> Answer<M> + Send + Sync + 'static) -> Answer<Steady<M>> {
        let measured: Vec<f32> = ways.iter().map(|w| w.1).collect();
        let ways: Vec<Way> = ways.iter().map(|w| w.0).collect();
        let (mut rule, mut present, mut change) = (Ways::new(&measured, enough), 0, None);
        let first = open(*ways.first().ok_or("There is no way to run this model.")?);
        let model = match first {
            Ok(m) => m,
            Err(e) => next(&ways, &mut rule, &mut present, &mut change, 0, &open).ok_or(e)?,
        };
        Ok(Steady { ways, rule, present, model, open: Arc::new(open), other: None, start: Instant::now(), change })
    }

    pub fn way(&self) -> Way {
        self.ways[self.present]
    }

    /// What the model finds in this picture. Fails only if no way works any more.
    pub fn see(&mut self, picture: Picture) -> Answer<M::Out> {
        if !picture.valid() {
            return Err(FORM.into()); // this picture is wrong, and not the way
        }
        if let Some((way, ready)) = &self.other {
            match ready.try_recv() {
                Ok(Ok(model)) => {
                    self.model = model;
                    let from = self.way();
                    self.present = *way;
                    self.rule.went(self.present, self.start.elapsed().as_millis() as u64);
                    self.change = Some(Change { from, to: self.way(), failed: false });
                    self.other = None;
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => self.other = None, // then the present one stays
                Err(TryRecvError::Empty) => {}
            }
        }
        loop {
            let begin = Instant::now();
            let now = self.start.elapsed().as_millis() as u64;
            match self.model.see(picture) {
                Ok(found) => {
                    let better = self.rule.took(begin.elapsed().as_secs_f32() * 1000.0, now);
                    if let Some(way) = better.filter(|_| self.other.is_none()) {
                        self.other = Some((way, self.prepare(self.ways[way], picture.width, picture.height)));
                    }
                    return Ok(found);
                }
                Err(e) => {
                    self.model = next(&self.ways, &mut self.rule, &mut self.present, &mut self.change, now, &*self.open).ok_or(e)?;
                }
            }
        }
    }

    /// The first picture takes longer, so the present way goes on until the other one has seen an empty one.
    fn prepare(&self, way: Way, width: usize, height: usize) -> Receiver<Answer<M>> {
        let (open, (ready, wait)) = (self.open.clone(), channel());
        std::thread::spawn(move || {
            let empty = vec![0; width * height * 3];
            let picture = Picture { pixels: &empty, width, height, stride: width * 3, channels: 3, bgr: false };
            let _ = ready.send(open(way).and_then(|mut m| m.see(picture).map(|_| m)));
        });
        wait
    }
}

/// The present way has failed. Opens the best other one that works.
fn next<M>(ways: &[Way], rule: &mut Ways, present: &mut usize, change: &mut Option<Change>, now: u64, open: &dyn Fn(Way) -> Answer<M>) -> Option<M> {
    while let Some(way) = rule.failed(now) {
        *change = Some(Change { from: ways[*present], to: ways[way], failed: true });
        *present = way;
        rule.went(way, now);
        if let Ok(m) = open(ways[way]) {
            return Some(m);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::time::Duration;

    /// Needs so many milliseconds for a picture, or fails without a number.
    struct Fake(Way, Arc<Mutex<BTreeMap<&'static str, Option<u64>>>>);
    impl Model for Fake {
        type Out = Way;
        fn see(&mut self, _: Picture) -> Answer<Way> {
            let ms = self.1.lock().unwrap()[self.0.name()];
            std::thread::sleep(Duration::from_millis(ms.ok_or("broken")?));
            Ok(self.0)
        }
    }

    #[test]
    fn goes_on_with_another_way() {
        let does = Arc::new(Mutex::new(BTreeMap::from([("nnapi", Some(1)), ("cpu", Some(3)), ("xnnpack", None)])));
        let (all, pixels) = (does.clone(), vec![0; 64 * 64 * 3]);
        let picture = Picture { pixels: &pixels, width: 64, height: 64, stride: 192, channels: 3, bgr: false };
        let ways = [(Way::Nnapi, 1.0), (Way::Processor, 3.0), (Way::Xnnpack, 2.0)];
        let mut m = Steady::new(&ways, 20.0, move |w| Ok(Fake(w, all.clone()))).unwrap();
        assert!((0..20).all(|_| m.see(picture) == Ok(Way::Nnapi)) && m.change.is_none());
        // Its chip is gone. The next best one is broken too, and then the processor goes on without losing a picture.
        does.lock().unwrap().insert("nnapi", None);
        assert_eq!(m.see(picture), Ok(Way::Processor));
        assert_eq!(m.change, Some(Change { from: Way::Xnnpack, to: Way::Processor, failed: true }));
        // The processor is busy, and the chip works again. That way failed a moment ago, so it is not taken.
        does.lock().unwrap().extend([("cpu", Some(80)), ("nnapi", Some(1))]);
        assert!((0..12).all(|_| m.see(picture) == Ok(Way::Processor)));
        does.lock().unwrap().insert("cpu", None);
        assert_eq!(m.see(picture), Err("broken".into()), "nothing is left for now");
        let wrong = Picture { stride: 3, ..picture };
        assert_eq!(m.see(wrong), Err(FORM.into()));
    }

    #[test]
    fn a_slow_way_ends_when_the_other_one_is_ready() {
        let does = Arc::new(Mutex::new(BTreeMap::from([("nnapi", Some(70)), ("cpu", Some(2))])));
        let pixels = vec![0; 64 * 64 * 3];
        let picture = Picture { pixels: &pixels, width: 64, height: 64, stride: 192, channels: 3, bgr: false };
        let mut m = Steady::new(&[(Way::Nnapi, 1.0), (Way::Processor, 2.0)], 20.0, move |w| Ok(Fake(w, does.clone()))).unwrap();
        let first = (0..60).position(|_| m.see(picture) == Ok(Way::Processor)).unwrap();
        assert!((9..15).contains(&first), "a few slow pictures are nothing, {first}");
        assert_eq!(m.change, Some(Change { from: Way::Nnapi, to: Way::Processor, failed: false }));
    }
}
