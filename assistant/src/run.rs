//! Normal operation: microphone in, speech out. This loop never waits for anything slow. The careful
//! recogniser, the voice, the camera and the internet have their own threads and report back.

use crate::act::{self, Computer, Practice, Real};
use crate::assistant::{Act, Assistant};
use crate::ear::Ear;
use crate::eye::{Eye, Picture, Quality, Wish};
use crate::hearing::{Careful, Quick};
use crate::settings::{self, Settings};
use crate::sound::{self, ToModel};
use crate::talk::{Look, Out, Talk};
use crate::voice::{Order, Speaker, Tone, Voice};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

enum Msg {
    Sound(Vec<f32>),
    MicrophoneLost,
    LoudspeakerLost,
    Careful(u32, String),
    Programs(Vec<(String, String)>),
    Key,
    /// A sentence of an answer about a picture, with the number of the question.
    Seen(u32, String),
    SeenAll(u32, String),
    Say(String),
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// Looks at pictures on its own thread. Returns where to send the wishes.
fn eye_thread(mut eye: Eye, camera: u32, keep: Duration, current: Arc<AtomicU32>, out: mpsc::Sender<Msg>) -> mpsc::Sender<(u32, Look)> {
    let (wishes, inbox) = mpsc::channel::<(u32, Look)>();
    std::thread::Builder::new().name("eye".into()).spawn(move || loop {
        let (n, look) = match inbox.recv_timeout(Duration::from_secs(5)) {
            Ok(w) => w,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                eye.rest(keep);
                continue;
            }
            Err(_) => return,
        };
        let end = |text: String| _ = out.send(Msg::SeenAll(n, text));
        if !matches!(look, Look::Again(_)) || eye.last.is_none() {
            match crate::camera::photo(camera) {
                Ok(p) => eye.last = Some(p),
                Err(e) => {
                    end(e);
                    continue;
                }
            }
        }
        if look == Look::Keep {
            end(keep_photo(eye.last.as_ref().unwrap()));
            continue;
        }
        let mut rest = String::new();
        let answer = eye.ask(&wish(look), &mut |piece| {
            rest.push_str(piece);
            // Speak the first sentence while the second one is still being written.
            while let Some(i) = rest.find(['.', '!', '?', '\n']).filter(|i| rest[i + 1..].starts_with([' ', '\n']) || rest[*i..].starts_with('\n')) {
                let sentence: String = rest.drain(..=i).collect();
                if current.load(Ordering::SeqCst) == n && !sentence.trim().is_empty() {
                    let _ = out.send(Msg::Seen(n, sentence.trim().into()));
                }
            }
        });
        match answer {
            Ok(_) => end(format!("{} {}", rest.trim(), hint(eye.last.as_ref().unwrap().quality)).trim().into()),
            Err(e) => end(e),
        }
    }).expect("a thread for pictures");
    wishes
}

pub fn wish(look: Look) -> Wish {
    match look {
        Look::Ask(q) | Look::Again(q) => Wish::Ask(q),
        Look::Read => Wish::Read,
        _ => Wish::Describe,
    }
}

pub fn hint(q: Quality) -> &'static str {
    match q {
        Quality::Good => "",
        Quality::Dark => "The picture is very dark, so this may be wrong.",
        Quality::Blurred => "The picture is blurred, so this may be wrong.",
    }
}

fn keep_photo(p: &Picture) -> String {
    let dir = settings::photos();
    let name = now().format("Photo %Y-%m-%d %H-%M-%S.jpg").to_string();
    match std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| p.save(&dir.join(&name))) {
        Ok(()) => format!("The photo is in your pictures, in the folder Sensation. {}", match p.quality { Quality::Good => "", Quality::Dark => "It is very dark.", Quality::Blurred => "It is blurred." }).trim().into(),
        Err(e) => e,
    }
}

/// A rough place from the address of the internet connection. Only if the user switched it on.
fn locate() -> String {
    let o = std::process::Command::new("curl").args(["-s", "-m", "8", "https://ipapi.co/json/"]).output();
    let v: Option<serde_json::Value> = o.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok());
    match v.as_ref().and_then(|v| Some((v["city"].as_str()?, v["country_name"].as_str()?))) {
        Some((city, country)) => format!("Probably near {city}, {country}. This comes from your internet connection and can be wrong."),
        None => "I could not find out where you are.".into(),
    }
}

pub fn run(practice: bool) -> Result<(), String> {
    let mut settings = Settings::load();
    let home = settings::home();
    let models = home.join("models");
    let (send, inbox) = mpsc::channel::<Msg>();

    let queue = Arc::new(crate::voice::Queue::default());
    let s = send.clone();
    let (mut speaker_stream, rate) = sound::loudspeaker(queue.clone(), move || _ = s.send(Msg::LoudspeakerLost))?;
    let mut voice = Voice::new(&models, settings.threads)?;
    voice.speed = settings.voice_speed;
    voice.set_rate(rate);
    let speaker = Speaker::start(voice, queue.clone());

    // Load the models beside each other. That halves the waiting time after the start.
    let (ear, quick, careful) = std::thread::scope(|t| {
        let e = t.spawn(|| Ear::new(&models));
        let q = t.spawn(|| Quick::new(&models, settings.threads));
        let c = t.spawn(|| Careful::new(&models, settings.threads));
        (e.join().unwrap(), q.join().unwrap(), c.join().unwrap())
    });
    let (ear, quick) = (ear?, quick?);

    let mut computer = Practice::new(Some(Box::new(Real::new())));
    computer.on = practice;
    let mut talk = Talk::new(computer, Some(home.join("alarms.txt")));
    talk.twelve_hours = settings.twelve_hours;
    talk.speed = settings.voice_speed;
    let mut assistant = Assistant::new(ear, quick, careful.is_some(), talk);

    let careful_jobs = careful.map(|c| {
        let (jobs, todo) = mpsc::channel::<(u32, Vec<f32>)>();
        let out = send.clone();
        std::thread::Builder::new().name("careful".into()).spawn(move || while let Ok(mut job) = todo.recv() {
            // Only the newest sentence counts.
            while let Ok(newer) = todo.try_recv() {
                job = newer;
            }
            let _ = out.send(Msg::Careful(job.0, c.words(&job.1)));
        }).expect("a thread for the careful recogniser");
        jobs
    });
    let s = send.clone();
    std::thread::spawn(move || _ = s.send(Msg::Programs(Real::new().programs())));
    let s = send.clone();
    act::hotkey(&settings.key, move || _ = s.send(Msg::Key));
    let question = Arc::new(AtomicU32::new(0));
    let eye = eye_thread(Eye::new(&models, settings.threads), settings.camera, Duration::from_secs(60 * settings.keep_eye_minutes), question.clone(), send.clone());

    let mut microphone = None;
    let mut to_model = ToModel::new(16000);
    let mut try_microphone = Instant::now();
    let mut microphone_missing = false;
    let mut spoke = false;
    let (mut listen_after, mut power_after, mut exit_after) = (false, None, false);
    // What the loudspeaker says must not be taken for a command: a sentence with "stop" in it stops nothing.
    let mut own_words = String::new();
    let mut looking: Option<Instant> = None;

    speaker.order(Order::Say(if practice { "Practice mode. I only say what I would do." } else { "Ready." }.into()));
    loop {
        if microphone.is_none() && try_microphone <= Instant::now() {
            let (a, b) = (send.clone(), send.clone());
            match sound::microphone(move |x| _ = a.send(Msg::Sound(x)), move || _ = b.send(Msg::MicrophoneLost)) {
                Ok((s, rate)) => {
                    to_model = ToModel::new(rate);
                    microphone = Some(s);
                    if std::mem::take(&mut microphone_missing) {
                        speaker.order(Order::Say("The microphone works again.".into()));
                    }
                }
                Err(e) => {
                    if !std::mem::replace(&mut microphone_missing, true) {
                        speaker.order(Order::Say(e));
                    }
                    try_microphone = Instant::now() + Duration::from_secs(3);
                }
            }
        }
        let speaking = speaker.speaking();
        let mut acts = vec![];
        match inbox.recv_timeout(Duration::from_millis(40)) {
            Ok(Msg::Sound(x)) => {
                for p in to_model.pieces(&x) {
                    acts.extend(assistant.hear(&p, speaking && !own_words.contains("stop"), now()));
                }
            }
            Ok(Msg::Careful(n, words)) => acts.extend(assistant.careful(n, &words, now())),
            Ok(Msg::Programs(p)) => assistant.talk.programs = p,
            Ok(Msg::Key) => {
                speaker.hush();
                speaker.order(Order::Tone(Tone::Listening));
                assistant.listen();
            }
            Ok(Msg::MicrophoneLost) => microphone = None,
            Ok(Msg::LoudspeakerLost) => {
                // Somebody unplugged the headphones: go on with whatever is there now.
                std::thread::sleep(Duration::from_millis(500));
                let s = send.clone();
                if let Ok((new, rate)) = sound::loudspeaker(queue.clone(), move || _ = s.send(Msg::LoudspeakerLost)) {
                    speaker_stream = new;
                    speaker.order(Order::Rate(rate));
                }
            }
            Ok(Msg::Seen(n, text)) if n == question.load(Ordering::SeqCst) => {
                looking = None;
                assistant.talk.remember(&text, true);
                speaker.order(Order::Say(text));
            }
            Ok(Msg::SeenAll(n, text)) if n == question.load(Ordering::SeqCst) => {
                looking = None;
                if !text.is_empty() {
                    assistant.talk.remember(&text, true);
                    speaker.order(Order::Say(text));
                }
            }
            Ok(Msg::Say(text)) => acts.push(Act::Out(Out::Say(text))),
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        acts.extend(assistant.tick(now()));
        for a in acts {
            match a {
                Act::Careful(n, x) => {
                    if let Some(j) = &careful_jobs {
                        let _ = j.send((n, x));
                    }
                }
                Act::Listening => speaker.order(Order::Tone(Tone::Listening)),
                Act::Nothing => speaker.order(Order::Tone(Tone::Nothing)),
                Act::Out(o) => match o {
                    Out::Say(t) => {
                        own_words.push_str(&t.to_lowercase());
                        speaker.order(Order::Say(t));
                    }
                    Out::Hush => {
                        speaker.hush();
                        question.fetch_add(1, Ordering::SeqCst); // An answer that is still being written is no longer wanted.
                        looking = None;
                        listen_after = false;
                    }
                    Out::Bell => speaker.order(Order::Tone(Tone::Bell)),
                    Out::Listen => listen_after = true,
                    Out::Speed(v) => {
                        settings.voice_speed = v;
                        settings.save();
                        speaker.order(Order::Speed(v));
                    }
                    Out::Look(l) => {
                        let n = question.fetch_add(1, Ordering::SeqCst) + 1;
                        assistant.talk.remember("", false);
                        speaker.order(Order::Say(if matches!(l, Look::Again(_)) { "One moment." } else { "Hold still." }.into()));
                        looking = Some(Instant::now());
                        let _ = eye.send((n, l));
                    }
                    Out::Locate if settings.internet => {
                        let s = send.clone();
                        std::thread::spawn(move || _ = s.send(Msg::Say(locate())));
                    }
                    Out::Locate => speaker.order(Order::Say("For that I need the internet, and it is switched off in my settings.".into())),
                    Out::Power(p) => power_after = Some(p),
                    Out::Exit => exit_after = true,
                },
            }
        }
        // A quiet tick every two seconds says: still working.
        if looking.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            looking = Some(Instant::now());
            speaker.order(Order::Tone(Tone::Working));
        }
        let speaking = speaker.speaking();
        if std::mem::replace(&mut spoke, speaking) && !speaking {
            own_words.clear();
            assistant.talk.spoken(now());
            if std::mem::take(&mut listen_after) {
                speaker.order(Order::Tone(Tone::Listening));
                assistant.listen();
            }
            if let Some(p) = power_after.take()
                && let Err(e) = assistant.talk.computer.power(p)
            {
                speaker.order(Order::Say(e));
            }
            if exit_after {
                std::thread::sleep(Duration::from_millis(200));
                drop(speaker_stream);
                return Ok(());
            }
        }
    }
}

/// Conversation with the keyboard. Useful with a screen reader, in a library, or to try things out.
pub fn typed(real: bool) {
    let mut computer = Practice::new(Some(Box::new(Real::new())));
    computer.on = !real;
    let programs = computer.programs();
    let mut talk = Talk::new(computer, real.then(|| settings::home().join("alarms.txt")));
    talk.programs = programs;
    println!("{}", if real { "Type what you would say." } else { "Practice mode: nothing is really carried out. Type what you would say." });
    for line in std::io::stdin().lines().map_while(Result::ok) {
        talk.spoken(now());
        for o in talk.heard(&line, now()) {
            match o {
                Out::Say(t) => println!("{t}"),
                Out::Power(p) => {
                    if let Err(e) = talk.computer.power(p) {
                        println!("{e}");
                    }
                }
                Out::Look(_) => println!("For pictures, start: sensation assistant look, and the name of the file."),
                Out::Locate => println!("{}", if Settings::load().internet { locate() } else { "For that I need the internet, and it is switched off in my settings.".into() }),
                Out::Exit => return,
                _ => {}
            }
        }
        for what in talk.computer.log.lock().unwrap().drain(..) {
            println!("  [would do: {what}]");
        }
    }
}

/// Describes a picture file, or answers a question about it.
pub fn look(file: PathBuf, question: Option<String>) -> Result<(), String> {
    use std::io::Write;
    let mut eye = Eye::new(&settings::home().join("models"), Settings::load().threads);
    eye.last = Some(Picture::open(&file)?);
    let w = match question.as_deref() {
        None => Wish::Describe,
        Some("read") => Wish::Read,
        Some(q) => Wish::Ask(q.into()),
    };
    eye.ask(&w, &mut |t| {
        print!("{t}");
        let _ = std::io::stdout().flush();
    })?;
    println!("\n{}", hint(eye.last.as_ref().unwrap().quality));
    Ok(())
}
