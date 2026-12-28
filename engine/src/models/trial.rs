//! Which way of running the models is correct and fast enough on this device? Measured once, at the first start.
//!
//! Belongs into a process of its own, because the driver of a chip can crash. Every step is written down before it begins.
//! Whoever starts the trial again after a crash loses nothing: what has stopped the process is left out.

use super::{Answer, Depth, Detector, Distances, Model, Runtime, Way};
use crate::vision::prepare::Picture;
use crate::vision::tracking::Detection;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Milliseconds for the names in one picture. Up to `FAST` the camera keeps up with somebody who walks.
pub const FAST: f32 = 60.0;
/// As long as the distances need less than this, no other way of running their model is tried on the way.
pub const STEADY: f32 = 150.0;
/// The same for distances and names together. On recorded walks nine of ten close encounters were announced in time with up
/// to `GOOD`, four of five with `FAIR`, two of three with `LATE`. Beyond that nobody is warned.
pub const GOOD: f32 = 200.0;
pub const FAIR: f32 = 330.0;
pub const LATE: f32 = 500.0;
/// Beyond that names are no help for somebody who walks.
pub const SLOW: f32 = 250.0;
/// A picture that takes so long ends the test of this way, and so does one that takes four times as long as with another
/// way. Nobody should wait for minutes to learn the exact number.
const HOPELESS: f32 = 3000.0;

/// The picture for the trial, 400 times 300 points with red, green and blue: a street crossing by Tony Alter (CC BY 2.0,
/// flickr.com/photos/78428166@N00/4825346691). Also mirrored, darker and in part, so that a lucky hit is not enough.
pub struct Shots(Vec<(Vec<u8>, usize, usize)>);

impl Shots {
    pub fn new(crossing: &[u8]) -> Answer<Shots> {
        const W: usize = 400;
        if crossing.len() != W * 300 * 3 {
            return Err("The picture for the trial is not complete.".into());
        }
        let part = |x: usize, y: usize, w: usize, h: usize| -> (Vec<u8>, usize, usize) {
            ((y..y + h).flat_map(|r| crossing[(r * W + x) * 3..(r * W + x + w) * 3].iter().copied()).collect(), w, h)
        };
        let mirrored = crossing.chunks_exact(W * 3).flat_map(|line| line.chunks_exact(3).rev().flatten().copied()).collect();
        let darker = crossing.iter().map(|v| v / 2).collect();
        Ok(Shots(vec![part(0, 0, W, 300), (mirrored, W, 300), (darker, W, 300), part(0, 60, 280, 210), part(120, 30, 280, 210)]))
    }

    /// All of them with the wide form of most cameras, because a wide picture takes longer than a narrow one.
    fn wide(&self) -> Shots {
        let cut = |s: &(Vec<u8>, usize, usize)| (s.0.chunks_exact(s.1 * 3).take(157).flat_map(|line| line[..280 * 3].iter().copied()).collect(), 280, 157);
        Shots(self.0.iter().map(cut).collect())
    }

    fn get(&self, i: usize) -> Picture<'_> {
        let (pixels, width, height) = &self.0[i % self.0.len()];
        Picture { pixels, width: *width, height: *height, stride: width * 3, channels: 3, bgr: false }
    }
}

/// How a model runs in one way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// It gives the same as the plain processor.
    pub ok: bool,
    /// Milliseconds for a picture: usual, at most in 95 of 100 pictures, and usual on the plain processor.
    pub ms: f32,
    pub p95: f32,
    pub plain_ms: f32,
    /// So much is the same, so much there should be, and so much is too much.
    pub same: u32,
    pub total: u32,
    pub extra: u32,
    pub error: String,
}

fn middle(times: &mut [f32], of_100: usize) -> f32 {
    times.sort_by(f32::total_cmp);
    times.get((times.len() * of_100 / 100).min(times.len().saturating_sub(1))).copied().unwrap_or(0.0)
}

fn ms(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.0
}

/// Speed and correctness of one way. `plain` opens the same model on the plain processor, if this is another one.
fn measure<M: Model>(shots: &Shots, open: impl Fn(Way) -> Answer<M>, way: Way, limit: f32, same: impl Fn(&M::Out, &M::Out) -> [u32; 3], seconds: f32) -> Found {
    let mut r = Found::default();
    let mut run = || -> Answer<()> {
        let mut model = open(way)?;
        model.see(shots.get(0))?; // the first picture takes longer, because something is prepared for it
        let begin = Instant::now();
        let mut found = vec![model.see(shots.get(0))?];
        let first = ms(begin);
        if first > limit {
            (r.ms, r.p95, r.ok) = (first, first, way == Way::Processor);
            return if r.ok { Ok(()) } else { Err(format!("It is much too slow with {first:.0} ms for a picture.")) };
        }
        for i in 1..shots.0.len() {
            found.push(model.see(shots.get(i))?);
        }
        let mut plain = if way == Way::Processor { None } else { Some(open(Way::Processor)?) };
        let mut took = vec![];
        for (i, f) in found.iter().enumerate() {
            let begin = Instant::now();
            let reference = plain.as_mut().map(|p| p.see(shots.get(i))).transpose()?;
            took.push(ms(begin));
            let [same, total, extra] = same(reference.as_ref().unwrap_or(f), f);
            (r.same, r.total, r.extra) = (r.same + same, r.total + total, r.extra + extra);
        }
        r.plain_ms = if plain.is_some() { middle(&mut took, 50) } else { 0.0 };
        drop(plain);
        let (begin, mut times) = (Instant::now(), vec![]);
        while begin.elapsed().as_secs_f32() < seconds || times.len() < 5 {
            let t = Instant::now();
            model.see(shots.get(times.len()))?;
            times.push(ms(t));
        }
        (r.ms, r.p95) = (middle(&mut times, 50), middle(&mut times, 95));
        r.ok = r.total > 0 && r.same as f32 >= 0.95 * r.total as f32 && r.extra as f32 <= 0.05 * r.total as f32;
        Ok(())
    };
    if let Err(e) = run() {
        (r.error, r.ok) = (e, false);
    }
    r
}

/// How many boxes are the same, how many there should be and how many are too many.
fn same_boxes(reference: &[Detection], found: &[Detection]) -> [u32; 3] {
    let near = |a: &Detection, b: &Detection, least: f32| {
        let (p, q) = (a.xyxy, b.xyxy);
        let (w, h) = (p[2].min(q[2]) - p[0].max(q[0]), p[3].min(q[3]) - p[1].max(q[1]));
        let area = |c: [f32; 4]| (c[2] - c[0]) * (c[3] - c[1]);
        a.class_id == b.class_id && w > 0.0 && h > 0.0 && w * h / (area(p) + area(q) - w * h) > least
    };
    // What the reference is not sure about may be missing or added without harm.
    let sure: Vec<&Detection> = reference.iter().filter(|r| r.confidence >= 0.55).collect();
    let same = sure.iter().filter(|r| found.iter().any(|f| near(r, f, 0.85))).count();
    let extra = found.iter().filter(|f| f.confidence >= 0.6 && !reference.iter().any(|r| near(r, f, 0.7))).count();
    [same as u32, sure.len() as u32, extra as u32]
}

/// The same for distances: at how many of 100 places are they within three percent of each other?
fn same_distances(reference: &Depth, found: &Depth) -> [u32; 3] {
    let (a, b) = (&reference.metres, &found.metres);
    if a.len() != b.len() || a.is_empty() || b.iter().any(|v| !v.is_finite()) {
        return [0, 100, 0];
    }
    // The same factor everywhere does no harm, because the street gives the scale. So it is not counted as a mistake.
    let ratio: Vec<f32> = a.iter().zip(b).map(|(a, b)| b / a.max(1e-6)).collect();
    let usual = middle(&mut ratio.clone(), 50);
    let near = ratio.iter().filter(|r| (**r - usual).abs() < 0.03 * usual.abs()).count();
    [if usual > 0.0 { (100 * near / ratio.len()) as u32 } else { 0 }, 100, 0]
}

/// A model for names that can be tried.
pub struct Names {
    pub name: String,
    pub file: PathBuf,
    /// Which names it knows, see `labels`.
    pub labels: String,
    /// How big the pictures for it can be, the best size first.
    pub sizes: Vec<usize>,
}

/// One thing to find out.
pub enum Step<'a> {
    /// A way that needs more than `limit` milliseconds for a picture is not worth a closer look.
    Distances { way: Way, threads: usize, limit: f32 },
    Names { model: &'a Names, size: usize, way: Way, threads: usize, limit: f32 },
    /// Both models as somebody uses them who walks, for some seconds.
    Together { model: &'a Names, size: usize, way: Way, far: Way, threads: usize },
}

/// Runs the models. `file` is the one for distances, and every step gets about so many `seconds`.
pub struct Trial<'a> {
    pub runtime: &'a Runtime,
    pub shots: &'a Shots,
    pub file: &'a Path,
    pub seconds: f32,
}

impl Trial<'_> {
    pub fn run(&self, step: &Step) -> Found {
        let r = match *step {
            Step::Distances { way, threads, limit } => {
                let open = |w| Ok(Distances::new(self.runtime, self.file, w, threads));
                Ok(measure(&self.shots.wide(), open, way, limit, same_distances, self.seconds))
            }
            Step::Names { model, size, way, threads, limit } => labels(model).map(|list| {
                // Less certain than usual, because only the difference matters here.
                let open = |w| Detector::open(self.runtime, &model.file, &list, w, size, threads, 0.4);
                measure(self.shots, open, way, limit, |a, b| same_boxes(a, b), self.seconds)
            }),
            Step::Together { model, size, way, far, threads } => labels(model).and_then(|list| {
                let mut detector = Detector::open(self.runtime, &model.file, &list, way, size, threads, 0.5)?;
                together(&mut detector, &mut Distances::new(self.runtime, self.file, far, threads), self.shots, 12.0 * self.seconds)
            }),
        };
        r.unwrap_or_else(|error| Found { error, ..Found::default() })
    }
}

fn labels(model: &Names) -> Answer<Vec<&'static str>> {
    crate::vision::things::labels(&model.labels).ok_or_else(|| format!("I know no list of names that is called {}.", model.labels))
}

/// Many devices get slower when they get warm. So `ms` is what the names need after some seconds, `plain_ms` the same for the
/// distances, and 95 of 100 pictures need less than `p95` for both.
fn together(detector: &mut Detector, distances: &mut Distances, shots: &Shots, seconds: f32) -> Answer<Found> {
    let wide = shots.wide();
    for _ in 0..2 {
        detector.see(shots.get(0))?;
        distances.see(wide.get(0))?;
    }
    let (start, mut rows, mut due) = (Instant::now(), vec![], 0.0);
    while ms(start) < seconds * 1000.0 || rows.len() < 9 {
        let begin = Instant::now();
        let at = ms(start);
        distances.see(wide.get(rows.len()))?;
        let far = ms(begin);
        if at >= due {
            detector.see(shots.get(rows.len()))?;
            due = at + 3.0 * (ms(begin) - far); // as on a walk: names get at most a third of the time
        }
        rows.push((far, ms(begin) - far));
        // Twelve pictures a second are enough, so faster devices rest in between.
        std::thread::sleep(Duration::from_secs_f32(1.0 / 12.0).saturating_sub(begin.elapsed()));
    }
    let warm = &rows[rows.len() / 3..];
    let mut names: Vec<f32> = warm.iter().map(|r| r.1).filter(|n| *n > 0.1).collect();
    let mut far: Vec<f32> = warm.iter().map(|r| r.0).collect();
    let mut whole: Vec<f32> = warm.iter().map(|r| r.0 + r.1).collect();
    Ok(Found { ok: true, ms: middle(&mut names, 50), plain_ms: middle(&mut far, 50), p95: middle(&mut whole, 95), ..Found::default() })
}

/// Processor cores for the models. The rest of the device needs some too.
pub fn threads() -> usize {
    match std::thread::available_parallelism().map_or(2, |n| n.get()) {
        n if n >= 6 => 4,
        n => (n - 1).max(1),
    }
}

/// What the trial found out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// The model for names, empty if the camera gives none.
    pub names: String,
    pub size: usize,
    /// The correct ways for it with their milliseconds, the best one first.
    pub ways: Vec<(Way, f32)>,
    /// The same for the distances. Without them nobody is warned.
    pub distances: Vec<(Way, f32)>,
    pub threads: usize,
    /// 95 of 100 pictures need less. 0 if only one of the models runs.
    pub p95: f32,
    /// What somebody has to know about it, in whole sentences.
    pub words: String,
}

/// Writes down what begins and what came out.
struct Log<'a> {
    file: &'a Path,
    lines: Vec<String>,
    measure: &'a mut dyn FnMut(&Step) -> Found,
}

impl Log<'_> {
    fn write(&mut self, line: String) -> Answer<()> {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.file).map_err(super::words)?;
        writeln!(f, "{line}").and_then(|_| f.sync_data()).map_err(super::words)?;
        self.lines.push(line);
        Ok(())
    }

    /// What this step gave before, or None if it has to run now.
    fn before(&self, what: &str) -> Option<Found> {
        let of = |kind: &str| self.lines.iter().rev().find_map(|l| l.strip_prefix(&format!("{kind}\t{what}\t")));
        if let Some(done) = of("done") {
            let mut f = done.splitn(8, '\t');
            let mut number = || f.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let (ok, ms, p95, plain_ms) = (number() > 0.0, number(), number(), number());
            let [same, total, extra] = [number(), number(), number()].map(|n| n as u32);
            return Some(Found { ok, ms, p95, plain_ms, same, total, extra, error: f.next().unwrap_or_default().into() });
        }
        of("begin").map(|_| Found { error: "It has stopped the program.".into(), ..Found::default() })
    }

    fn run(&mut self, step: Step) -> Answer<Found> {
        let what = match &step {
            Step::Distances { way, threads, .. } => format!("distances {} {threads}", way.name()),
            Step::Names { model, size, way, threads, .. } => format!("{} {size} {} {threads}", model.name, way.name()),
            Step::Together { model, size, way, far, threads } => format!("{} {size} {} with distances {} {threads}", model.name, way.name(), far.name()),
        };
        if let Some(r) = self.before(&what) {
            return Ok(r);
        }
        self.write(format!("begin\t{what}\t"))?;
        let r = (self.measure)(&step);
        let error = r.error.replace(['\t', '\n', '\r'], " ");
        self.write(format!("done\t{what}\t{}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\t{}\t{error}", r.ok as u32, r.ms, r.p95, r.plain_ms, r.same, r.total, r.extra))?;
        Ok(r)
    }
}

/// The best correct way and another one for the case that it gets slow or fails, which needs at most so many milliseconds.
/// The plain processor always gives correct results, because all others are compared with it.
fn correct(found: &[(Way, Found)], most: f32) -> Vec<(Way, f32)> {
    let mut ways: Vec<(Way, f32)> = found.iter().filter(|f| f.1.ok).map(|f| (f.0, f.1.ms)).collect();
    let plain = found.iter().map(|f| f.1.plain_ms).fold(0.0, f32::max);
    if plain > 0.0 && ways.iter().all(|w| w.0 != Way::Processor) {
        ways.push((Way::Processor, plain));
    }
    ways.sort_by(|a, b| a.1.total_cmp(&b.1));
    ways.truncate(2);
    ways.retain(|w| w.1 <= most);
    ways
}

/// The best number so far decides how long somebody waits for the others.
fn limit(found: &[(Way, Found)]) -> f32 {
    found.iter().filter(|f| f.1.ok).map(|f| 4.0 * f.1.ms).fold(HOPELESS, f32::min)
}

/// Finds out how this device runs the camera. `models` are the ones for names, the best one first, and `ways` the ones that
/// are worth a try, the plain processor first. If a model for names is needed that is not there yet, the answer is its name, and everything goes on when
/// it is there. `log` is a file for this device and this version of the program, and `measure` is `Trial::run`.
pub fn plan(models: &[Names], ways: &[Way], threads: usize, log: &Path, measure: &mut dyn FnMut(&Step) -> Found) -> Answer<Result<Plan, String>> {
    let lines = std::fs::read_to_string(log).unwrap_or_default().lines().map(String::from).collect();
    let mut log = Log { file: log, lines, measure };
    let mut plan = Plan { threads, ..Plan::default() };

    // The distances come first, because only they give warnings.
    let mut far: Vec<(Way, Found)> = vec![];
    for way in ways {
        far.push((*way, log.run(Step::Distances { way: *way, threads, limit: limit(&far) })?));
        if far.iter().any(|f| f.1.ok && f.1.ms <= FAST / 3.0) {
            break; // the other ways need no test
        }
    }
    if threads > 2
        && let Some(four) = far.iter_mut().find(|f| f.0 == Way::Processor)
    {
        // Phones have fast and slow cores, and all of them wait for the slowest one. So two can be better than four.
        let two = log.run(Step::Distances { way: Way::Processor, threads: 2, limit: HOPELESS })?;
        if two.ok && two.ms < 0.9 * four.1.ms {
            (plan.threads, four.1) = (2, two);
        }
    }
    plan.distances = correct(&far, LATE);
    let distance = plan.distances.first().map(|d| d.1);

    /// A model, its size and the ways that are right and fast enough.
    type Best<'a> = (&'a Names, usize, Vec<(Way, f32)>);
    let mut best: Option<Best> = None;
    'models: for model in models {
        if !model.file.is_file() {
            return Ok(Err(model.name.clone()));
        }
        // What gave no correct distances in time is not tried again, and smaller pictures go the best ways of bigger ones.
        let mut ways: Vec<Way> = far.iter().filter(|f| f.1.ok).map(|f| f.0).collect();
        for size in &model.sizes {
            let mut found: Vec<(Way, Found)> = vec![];
            for way in &ways {
                let step = Step::Names { model, size: *size, way: *way, threads: plan.threads, limit: limit(&found) };
                found.push((*way, log.run(step)?));
            }
            let good = correct(&found, SLOW);
            if let Some(first) = good.first() {
                ways = good.iter().map(|w| w.0).collect();
                let fast = first.1 <= FAST;
                if fast || best.as_ref().is_none_or(|b| first.1 < b.2[0].1) {
                    best = Some((model, *size, good));
                }
                if fast {
                    break 'models;
                }
            }
        }
    }

    if let Some((model, size, ways)) = best {
        let mut both = None;
        if let Some(d) = distance.filter(|d| d + ways[0].1 <= LATE) {
            let r = log.run(Step::Together { model, size, way: ways[0].0, far: plan.distances[0].0, threads: plan.threads })?;
            both = Some(r).filter(|r| r.ok && r.ms + r.plain_ms <= LATE && r.p95 as f64 <= crate::navigator::FRESH);
            plan.distances[0].1 = both.as_ref().map_or(d, |b| b.plain_ms);
        }
        // If both together are too slow, warnings matter more than names.
        if both.is_some() || distance.is_none() {
            (plan.names, plan.size, plan.ways) = (model.name.clone(), size, ways);
        }
        if let Some(b) = both {
            (plan.ways[0].1, plan.p95) = (b.ms, b.p95);
        }
    }
    plan.words = words(&plan);
    Ok(Ok(plan))
}

fn words(p: &Plan) -> String {
    let whole = p.distances.first().map_or(0.0, |d| d.1) + p.ways.first().map_or(0.0, |w| w.1);
    let slow = match whole {
        w if w <= GOOD => "",
        w if w <= FAIR => " This phone is not very fast: one of five warnings will come too late or not at all.",
        _ => " This phone is slow: one of three warnings will come too late or not at all.",
    };
    match (p.distances.is_empty(), p.names.is_empty()) {
        (false, false) => format!("The camera can warn you about things in the way and say what they are.{slow}"),
        (false, true) => format!("The camera can warn you about things in the way, but this phone is too slow to say what they are.{slow}"),
        (true, false) => "The camera can say what is in front of you, but this phone is too slow to warn you.".into(),
        (true, true) => "This phone is too slow for the camera. The map and the questions work without it.".into(),
    }
}

impl Plan {
    pub fn write(&self) -> String {
        let ways = |w: &[(Way, f32)]| w.iter().map(|(w, ms)| format!("{}:{ms:.1}", w.name())).collect::<Vec<_>>().join(" ");
        format!(
            "names={}\nsize={}\nways={}\ndistances={}\nthreads={}\np95={:.1}\nwords={}\n",
            self.names, self.size, ways(&self.ways), ways(&self.distances), self.threads, self.p95, self.words
        )
    }

    pub fn read(text: &str) -> Plan {
        let of = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().to_string();
        let ways = |key: &str| of(key).split(' ').filter_map(|w| w.split_once(':')).filter_map(|(w, ms)| Some((Way::named(w)?, ms.parse().ok()?))).collect();
        Plan {
            names: of("names"),
            size: of("size").parse().unwrap_or(0),
            ways: ways("ways"),
            distances: ways("distances"),
            threads: of("threads").parse().unwrap_or(0),
            p95: of("p95").parse().unwrap_or(0.0),
            words: of("words"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Milliseconds of every way, or None if it gives wrong results.
    type Speed = fn(&Step) -> Option<f32>;

    fn planned(name: &str, speed: Speed, steps: &mut Vec<String>) -> Answer<Result<Plan, String>> {
        let folder = std::env::temp_dir();
        let there = folder.join(format!("sensation-{name}-{}", std::process::id()));
        std::fs::write(&there, "a model").unwrap();
        let model = |name: &str, file: &Path, sizes: &[usize]| Names { name: name.into(), file: file.into(), labels: "coco".into(), sizes: sizes.into() };
        let models = [model("small", &there, &[512, 416, 320]), model("nano", &folder.join("nowhere.onnx"), &[640])];
        let log = there.with_extension("log");
        let r = plan(&models, &[Way::Processor, Way::Xnnpack, Way::Nnapi], 4, &log, &mut |step| {
            let (what, plain_ms) = match step {
                Step::Distances { way, threads, .. } => (format!("distances {} {threads}", way.name()), 0.0),
                Step::Names { size, way, .. } => (format!("names {size} {}", way.name()), 0.0),
                Step::Together { far, threads, .. } => ("together".into(), speed(&Step::Distances { way: *far, threads: *threads, limit: 0.0 }).unwrap()),
            };
            steps.push(what);
            assert!(speed(step) != Some(-1.0), "the driver has crashed");
            let ms = speed(step).unwrap_or(1.0);
            Found { ok: speed(step).is_some(), ms, p95: 1.5 * (ms + plain_ms), plain_ms, ..Found::default() }
        });
        std::fs::remove_file(&there).unwrap();
        r
    }

    fn end(name: &str) {
        let _ = std::fs::remove_file(std::env::temp_dir().join(format!("sensation-{name}-{}.log", std::process::id())));
    }

    #[test]
    fn a_fast_phone() {
        let mut steps = vec![];
        let speed: Speed = |s| match s {
            Step::Distances { way: Way::Xnnpack, .. } => Some(70.0),
            Step::Distances { way: Way::Nnapi, .. } => None, // fast and wrong
            Step::Distances { threads: 4, .. } => Some(110.0),
            Step::Distances { .. } => Some(80.0), // two fast cores are better than four
            Step::Names { size: 512, .. } => Some(90.0),
            Step::Names { way: Way::Xnnpack, .. } => Some(40.0),
            Step::Names { .. } => Some(75.0),
            Step::Together { .. } => Some(48.0),
        };
        let p = planned("fast", speed, &mut steps).unwrap().unwrap();
        assert_eq!((p.names.as_str(), p.size, p.threads), ("small", 416, 2), "the size that is fast enough");
        assert_eq!(p.ways, [(Way::Xnnpack, 48.0), (Way::Processor, 75.0)], "with the time after some seconds");
        assert!(steps.iter().all(|s| s != "names 512 nnapi" && !s.starts_with("names 320")), "{steps:?}");
        assert_eq!(p.distances, [(Way::Xnnpack, 70.0), (Way::Processor, 80.0)]);
        assert_eq!((p.p95, p.words.as_str()), (177.0, "The camera can warn you about things in the way and say what they are."));
        assert_eq!(Plan::read(&p.write()), p);
        let before = steps.len();
        assert_eq!(planned("fast", speed, &mut steps).unwrap().unwrap(), p);
        assert_eq!(steps.len(), before, "nothing is measured twice");
        end("fast");
    }

    #[test]
    fn a_slow_phone_warns_first() {
        let mut steps = vec![];
        let slow: Speed = |s| Some(if let Step::Distances { .. } = s { 310.0 } else { 240.0 });
        assert_eq!(planned("slow", slow, &mut steps).unwrap(), Err("nano".into()), "a smaller model could be fast enough, and it has to be loaded");
        end("slow");
        let folder = std::env::temp_dir();
        let log = folder.join(format!("sensation-only-{}.log", std::process::id()));
        let plan = |speed: Speed| {
            let _ = std::fs::remove_file(&log);
            let model = Names { name: "nano".into(), file: std::env::current_exe().unwrap(), labels: "coco".into(), sizes: vec![640] };
            let p = super::plan(&[model], &[Way::Processor], 2, &log, &mut |s| Found { ok: true, ms: speed(s).unwrap(), plain_ms: 0.0, ..Found::default() });
            std::fs::remove_file(&log).unwrap();
            p.unwrap().unwrap()
        };
        let p = plan(slow);
        assert_eq!((p.names.as_str(), p.distances.len()), ("", 1), "310 and 240 ms are too much together");
        assert!(p.words.ends_with("too slow to say what they are. This phone is not very fast: one of five warnings will come too late or not at all."), "{}", p.words);
        let p = plan(|s| Some(if let Step::Distances { .. } = s { 900.0 } else { 200.0 }));
        assert_eq!((p.names.as_str(), p.distances.len()), ("nano", 0));
        let p = plan(|_| Some(900.0));
        assert_eq!((p.names.as_str(), p.distances.len()), ("", 0));
        assert!(p.words.starts_with("This phone is too slow for the camera."));
    }

    #[test]
    fn a_driver_that_crashes_is_left_out() {
        let mut steps = vec![];
        let speed: Speed = |s| Some(if let Step::Distances { way: Way::Nnapi, .. } = s { -1.0 } else if let Step::Distances { .. } = s { 100.0 } else { 30.0 });
        let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| planned("crash", speed, &mut steps)));
        assert!(crash.is_err() && steps.last().unwrap() == "distances nnapi 4");
        let p = planned("crash", speed, &mut steps).unwrap().unwrap();
        assert_eq!(p.distances, [(Way::Processor, 100.0), (Way::Xnnpack, 100.0)]);
        assert_eq!(steps.iter().filter(|s| *s == "distances nnapi 4").count(), 1, "it gets no second chance");
        end("crash");
    }

    #[test]
    fn boxes_and_distances_are_compared() {
        let b = |class_id, confidence, x: f32| Detection { class_id, confidence, xyxy: [x, 0.2, x + 0.2, 0.6] };
        let sure = [b(0, 0.9, 0.1), b(3, 0.6, 0.5), b(4, 0.5, 0.7)];
        assert_eq!(same_boxes(&sure, &sure), [2, 2, 0], "what is not sure does not count");
        assert_eq!(same_boxes(&sure, &[b(0, 0.8, 0.105), b(2, 0.7, 0.5), b(9, 0.55, 0.0)]), [1, 2, 1], "another name is wrong and too much");
        let d = |f: &dyn Fn(usize) -> f32| Depth { metres: (0..1000).map(f).collect(), width: 100, height: 10 };
        let far = d(&|i| 2.0 + i as f32 / 50.0);
        assert_eq!(same_distances(&far, &d(&|i| 1.3 * (2.0 + i as f32 / 50.0))), [100, 100, 0], "the same factor does no harm");
        assert_eq!(same_distances(&far, &d(&|i| (2.0 + i as f32 / 50.0) * if i < 100 { 1.05 } else { 1.0 }))[0], 90);
        assert_eq!(same_distances(&far, &d(&|_| f32::NAN)), [0, 100, 0]);
        assert_eq!(Shots::new(&[7; 360_000]).unwrap().wide().get(6).pixels.len(), 280 * 157 * 3);
        assert!(Shots::new(&[7; 100]).is_err());
    }
}
