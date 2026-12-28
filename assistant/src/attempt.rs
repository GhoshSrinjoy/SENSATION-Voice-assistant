//! `sensation assistant try <wav files>`: the whole program with recordings instead of a
//! microphone and in practice mode. Prints for every file what was understood and how long the user would have waited.

use crate::act::Practice;
use crate::assistant::{Act, Assistant};
use crate::ear::{Ear, PIECE, RATE};
use crate::hearing::{Careful, Quick};
use crate::talk::{Out, Talk};
use std::time::{Duration, Instant};

/// When the speaker stopped, in seconds: the last moment that is not much quieter than the loudest one.
fn last_word(sound: &[f32]) -> f32 {
    let level: Vec<f32> = sound.chunks(RATE / 50).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let loud = level.iter().fold(0f32, |a, b| a.max(*b));
    level.iter().rposition(|l| *l > loud * 0.06).map_or(0.0, |i| (i + 1) as f32 / 50.0)
}

fn threads() -> i32 {
    std::env::var("THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(4)
}

pub fn run(files: &[String]) -> Result<(), String> {
    let models = crate::settings::home().join("models");
    let threads = threads();
    let careful = Careful::new(&models, threads);
    let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap().and_hms_opt(10, 0, 0).unwrap();
    let start = Instant::now();
    let mut a = Assistant::new(Ear::new(&models)?, Quick::new(&models, threads)?, careful.is_some(), Talk::new(Practice::new(None), None));
    eprintln!("loaded in {:?}", start.elapsed());
    // Bring everything into memory first, as a running program would have it.
    let quiet = vec![0.0; RATE];
    careful.as_ref().map(|c| c.words(&quiet));
    let (mut total, mut heard) = (Duration::ZERO, 0.0);
    for f in files {
        let Some(w) = sherpa_onnx::Wave::read(f) else {
            println!("{f}\tcannot be read");
            continue;
        };
        let mut sound = w.samples().to_vec();
        sound.extend([0.0; RATE * 7]);
        heard += sound.len() as f32 / RATE as f32;
        let (mut lines, mut busy_until, mut words) = (vec![], 0.0f32, vec![]);
        let end = last_word(w.samples());
        let mut jobs: Vec<(u32, f32, String)> = vec![];
        for (i, p) in sound.chunks(PIECE).enumerate() {
            let at = ((i + 1) * PIECE) as f32 / RATE as f32;
            let t = Instant::now();
            let mut acts = a.hear(p, false, now);
            let mut took = t.elapsed();
            total += took;
            // The careful recogniser works beside the rest; its answer arrives when it would arrive.
            if let Some(k) = jobs.iter().position(|j| j.1 <= at) {
                let (n, _, words) = jobs.remove(k);
                let t = Instant::now();
                acts.extend(a.careful(n, &words, now));
                took += t.elapsed();
            }
            // What was understood, by whom, and how many seconds after the end of the recording it was acted on.
            for (text, careful) in a.heard.drain(..) {
                let cmd = crate::intent::understand(&text).map_or("-".into(), |u| format!("{:?}", u.cmd));
                words.push(format!("{text}~{cmd}~{}~{:.2}", if careful { "careful" } else { "quick" }, at + took.as_secs_f32() - end));
            }
            for act in acts {
                match act {
                    Act::Careful(n, s) => {
                        let t = Instant::now();
                        let words = careful.as_ref().unwrap().words(&s);
                        busy_until = busy_until.max(at + took.as_secs_f32()) + t.elapsed().as_secs_f32();
                        total += t.elapsed();
                        jobs.push((n, busy_until, words));
                    }
                    Act::Out(Out::Hush) => lines.push(format!("{at:.2} wake")),
                    x => lines.push(format!("{:.2} {x:?}", at + took.as_secs_f32())),
                }
            }
        }
        a.talk.silence();
        let did = std::mem::take(&mut *a.talk.computer.log.lock().unwrap());
        println!("{f}\t{end:.2}\t{}\t{}\t{}", did.join("; "), lines.join(" | "), words.join("|"));
    }
    eprintln!("work: {:.1}% of the time of {heard:.0} s", 100.0 * total.as_secs_f32() / heard);
    Ok(())
}

/// `sensation assistant say <speed> <wav file> [text]`, or lines from the input, each into its own file.
pub fn say(args: &[String]) -> Result<(), String> {
    let t = Instant::now();
    let mut v = crate::voice::Voice::new(&crate::settings::home().join("models"), threads())?;
    v.speed = args[0].parse().map_err(|_| "The speed must be a number such as 1.0.")?;
    eprintln!("loaded in {:?}", t.elapsed());
    v.sound("Ready.");
    let lines: Vec<String> = if args.len() > 2 { vec![args[2..].join(" ")] } else { std::io::stdin().lines().map_while(Result::ok).collect() };
    for (i, line) in lines.iter().enumerate() {
        let (mut sound, mut first) = (vec![], None);
        let t = Instant::now();
        for s in crate::voice::text::sentences(line) {
            sound.extend(v.sound(&s).iter());
            first.get_or_insert(t.elapsed());
        }
        let file = if lines.len() == 1 { args[1].clone() } else { args[1].replace(".wav", &format!("-{i:03}.wav")) };
        if !sherpa_onnx::write(&file, &sound, v.rate() as i32) {
            return Err(format!("{file} cannot be written."));
        }
        println!("{i}\t{}\t{}\t{:.2}\t{line}", first.unwrap_or_default().as_millis(), t.elapsed().as_millis(), sound.len() as f32 / v.rate() as f32);
    }
    Ok(())
}

pub fn understand() {
    for line in std::io::stdin().lines().map_while(Result::ok) {
        match crate::intent::understand(&line) {
            Some(u) => println!("{:?}\t{}\t{line}", u.cmd, u.extra.join(" ")),
            None => println!("-\t\t{line}"),
        }
    }
}
