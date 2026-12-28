//! The voice assistant of Sensation for the desktop. It controls the computer by voice and describes pictures, offline.
//! The package starts it with `sensation assistant`.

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

const USAGE: &str = "The voice assistant of Sensation. It works offline and understands English.

sensation assistant practice             listen and speak, but only say what would be done
sensation assistant run                  listen, speak and do it
sensation assistant text                 converse with the keyboard, only say what would be done
sensation assistant text real            converse with the keyboard and do it
sensation assistant look <picture>       describe a picture file
sensation assistant look <picture> read  read the text in it
sensation assistant look <picture> <question>
sensation assistant setup                load what is missing
sensation assistant setup quiet          the same without speech
sensation assistant setup graphics       use the graphics card for pictures

For tests:
sensation assistant try <wav files>      the whole program with recordings, only say what would be done
sensation assistant say <speed> <wav file> <text>
sensation assistant understand           read lines, print the command that each one means";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    let result = match args.first().map(|a| a.trim_start_matches('-')) {
        Some("run") => start(false),
        Some("practice") => start(true),
        Some("text") => {
            run::typed(rest.first().is_some_and(|r| r == "real"));
            Ok(())
        }
        Some("look") if !rest.is_empty() => run::look(rest[0].clone().into(), (rest.len() > 1).then(|| rest[1..].join(" "))),
        Some("setup") => install(rest),
        Some("try") => attempt::run(rest),
        Some("say") if rest.len() > 1 => attempt::say(rest),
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
