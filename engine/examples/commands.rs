//! The language part and the tracker in a terminal, without Python: `cargo run --release --example commands -- route`

use sensation_engine::{Detection, MAX_BOXES, Router, Session, Tracker};
use std::{
    io::{self, BufRead},
    path::Path,
    time::Instant,
};

fn report(name: &str, mut timings: Vec<u128>) {
    timings.sort_unstable();
    println!(
        "{name} in microseconds, median {:.2}, p95 {:.2}, p99 {:.2} ({} samples)",
        timings[timings.len() / 2] as f64 / 1000.,
        timings[timings.len() * 95 / 100] as f64 / 1000.,
        timings[timings.len() * 99 / 100] as f64 / 1000.,
        timings.len()
    );
}
fn bench(path: Option<&Path>) -> io::Result<()> {
    let mut m = Router::open(path, None)?;
    let mut tracker = Tracker::default();
    let mut rt = Vec::with_capacity(2000);
    let mut tt = Vec::with_capacity(2000);
    let mut boxes = [Detection::default(); 16];
    for i in 0..2100 {
        let text = [
            "How much battery is left",
            "Schalte den Computer aus",
            "Don't restart the PC",
            "Was ist vor mir",
            "Is it safe to cross the road",
        ][i % 5];
        let tic = Instant::now();
        std::hint::black_box(m.route(text));
        let elapsed = tic.elapsed().as_nanos();
        for (j, b) in boxes.iter_mut().enumerate() {
            let x = (j % 4) as f32 * 0.2 + (i as f32 * 0.02).sin() * 0.02 + 0.05;
            let y = (j / 4) as f32 * 0.2;
            *b = Detection {
                class_id: 1,
                confidence: 0.9,
                xyxy: [x, y, x + 0.14, y + 0.18],
            };
        }
        let ts = i as u64 * 33;
        let tic = Instant::now();
        std::hint::black_box(
            tracker
                .update(ts + 10, ts, &boxes)
                .expect("valid synthetic sequence"),
        );
        let track = tic.elapsed().as_nanos();
        if i >= 100 {
            rt.push(elapsed);
            tt.push(track)
        }
    }
    println!("Router profile {}", m.profile);
    report("Final text to proposal", rt);
    report("Association only, 16 synthetic boxes", tt);
    Ok(())
}
fn frame(line: &str) -> Option<(u64, u64, Vec<Detection>)> {
    let mut fields = line.split_whitespace();
    let now = fields.next()?.parse().ok()?;
    let capture = fields.next()?.parse().ok()?;
    let mut boxes = Vec::new();
    while let Some(class) = fields.next() {
        if boxes.len() == MAX_BOXES {
            return None;
        }
        let mut next = || fields.next()?.parse::<f32>().ok();
        boxes.push(Detection {
            class_id: class.parse().ok()?,
            confidence: next()?,
            xyxy: [next()?, next()?, next()?, next()?],
        });
    }
    Some((now, capture, boxes))
}
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.get(1).map(Path::new);
    match args.first().map(|s| s.trim_start_matches('-')) {
        Some("route") => {
            let mut router = Router::open(path, None)?;
            eprintln!(
                "{} model. One final transcript per line. No actions are run.",
                router.profile
            );
            for s in io::stdin().lock().lines() {
                let d = router.route(&s?);
                println!("{}\t{}\t{}", d.tool, d.argument, d.status);
            }
        }
        Some("track") => {
            let mut session = Session::new(None, None, 30)?;
            for s in io::stdin().lock().lines() {
                let Some((now, capture, boxes)) = frame(&s?) else {
                    println!("discarded invalid input");
                    continue;
                };
                match session.update(now, capture, &boxes) {
                    Ok(tracks) => {
                        print!("{capture}\t{}", tracks.len());
                        for t in tracks {
                            print!(
                                "\t{} {} {:.4} {:.4}",
                                t.id, t.observation.class_id, t.velocity[0], t.velocity[1]
                            )
                        }
                        println!("\twidth {}", session.width());
                    }
                    Err(e) => println!("discarded {e:?}"),
                }
            }
        }
        Some("bench") => bench(path)?,
        _ => println!("route [model-dir]\ntrack\nbench [model-dir]"),
    }
    Ok(())
}
