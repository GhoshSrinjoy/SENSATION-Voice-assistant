//! Sensation: an offline voice assistant for blind people. It controls the computer by voice and describes pictures.

mod act;
mod assistant;
mod attempt;
mod camera;
mod ear;
mod eye;
mod hearing;
mod intent;
mod run;
mod settings;
mod setup;
mod sound;
mod talk;
mod voice;
mod words;

use sensation_edge::{guide, map, place};

const USAGE: &str = "Sensation, an offline voice assistant for blind people.

sensation                      listen and speak; loads what is missing on the first start
sensation practice             the same, but only say what would be done
sensation text                 converse with the keyboard, in practice mode
sensation text real            converse with the keyboard, commands are carried out
sensation look <picture>       describe a picture file
sensation look <picture> read  read the text in it
sensation look <picture> <question>
sensation setup                load what is missing
sensation setup quiet          the same without speech
sensation setup graphics       use the graphics card for pictures

Offline edge tools (no device actions):
sensation route [model-dir]    propose tools for one final transcript per line
sensation track                track timestamped detections from standard input
sensation bench                measure local router and tracker timing

For tests:
sensation try <wav files>      the whole program with recordings, in practice mode
sensation say <speed> <wav file> <text>
sensation understand           read lines, print the command that each one means";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    let result = match args.first().map(|a| a.trim_start_matches('-')) {
        None | Some("run") => start(false),
        Some("practice") => start(true),
        Some("text") => {
            run::typed(rest.first().is_some_and(|r| r == "real"));
            Ok(())
        }
        Some("look") if !rest.is_empty() => run::look(rest[0].clone().into(), (rest.len() > 1).then(|| rest[1..].join(" "))),
        Some("setup") => install(rest),
        Some("try") => attempt::run(rest),
        Some("say") if rest.len() > 1 => attempt::say(rest),
        Some("map") if rest.len() == 3 => map::import(rest[0].as_ref(), rest[1].as_ref(), &rest[2], &mut |t| println!("{t}")).map(|t| println!("{t}")),
        Some("walk") if rest.len() == 2 => map::Map::open(rest[0].as_ref()).and_then(|m| {
            let t = std::fs::read_to_string(&rest[1]).map_err(|e| format!("{}: {e}", rest[1]))?;
            guide::walk(m, &place::gpx(&t));
            Ok(())
        }),
        Some("route" | "track" | "bench") => sensation_edge::cli(&args).map_err(|e| e.to_string()),
        Some("understand") => {
            attempt::understand();
            Ok(())
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn start(practice: bool) -> Result<(), String> {
    install(&[])?;
    run::run(practice)
}

/// Loads missing models. Speaks as soon as the voice is there, because the screen may be of no use to the user.
fn install(wanted: &[String]) -> Result<(), String> {
    let quiet = wanted.iter().any(|w| w == "quiet");
    let wanted: Vec<String> = wanted.iter().filter(|w| *w != "quiet").cloned().collect();
    let models = settings::home().join("models");
    std::fs::create_dir_all(&models).map_err(|e| format!("{}: {e}", models.display()))?;
    if wanted.is_empty() && setup::complete(&models) {
        return Ok(());
    }
    let mut loud: Option<(voice::Speaker, cpal::Stream)> = None;
    let r = setup::run(&models, &wanted, &mut |text| {
        println!("{text}");
        if loud.is_none() && !quiet && setup::has_voice(&models) {
            let queue = std::sync::Arc::new(voice::Queue::default());
            loud = sound::loudspeaker(queue.clone(), || {}).ok().and_then(|(stream, rate)| {
                let mut v = voice::Voice::new(&models, 4).ok()?;
                v.set_rate(rate);
                Some((voice::Speaker::start(v, queue), stream))
            });
        }
        if let Some((s, _)) = &loud {
            s.order(voice::Order::Say(text.into()));
        }
    });
    if let (Err(e), Some((s, _))) = (&r, &loud) {
        s.order(voice::Order::Say(e.clone()));
    }
    while loud.as_ref().is_some_and(|l| l.0.speaking()) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    r
}
