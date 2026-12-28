//! What is said and done once a command was understood.
//!
//! Pure logic: the time is handed in, and speaking, listening and looking are outputs. So the whole
//! conversation can be tested without a loudspeaker, a camera or a clock.

use crate::act::{self, Computer, Media, Power, Practice, Window};
use crate::intent::{self, Cmd};
use crate::words::{self, Clock, Day};
use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime, Timelike};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Say(String),
    /// Stop talking now.
    Hush,
    /// The bell of an alarm or timer.
    Bell,
    /// Listen for an answer without the wake word, once the question was spoken.
    Listen,
    /// How fast to talk, 1.0 is normal.
    Speed(f32),
    Look(Look),
    Locate,
    /// To be carried out after everything was spoken.
    Power(Power),
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Describe,
    Ask(String),
    /// Another question about the picture that was taken last.
    Again(String),
    Read,
    Keep,
}

/// What to do with the words of the quick recogniser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clear {
    /// A complete harmless command. Act now, without waiting for a longer pause.
    Now,
    /// A command, but the sentence could go on.
    AtEnd,
    /// Let the careful recogniser listen again.
    No,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alarm {
    pub at: NaiveDateTime,
    pub note: String,
    pub timer: bool,
}

enum Waiting {
    Confirm(Cmd),
    AlarmTime(String),
}

pub struct Talk {
    pub computer: Practice,
    /// Programs that can be opened: spoken name and address.
    pub programs: Vec<(String, String)>,
    pub twelve_hours: bool,
    pub speed: f32,
    alarms: Vec<Alarm>,
    store: Option<PathBuf>,
    waiting: Option<(Waiting, NaiveDateTime)>,
    /// A bell that rings again until somebody says stop: text, next time, how often still.
    ringing: Option<(String, NaiveDateTime, u32)>,
    closed: Option<(Window, NaiveDateTime)>,
    looked: Option<NaiveDateTime>,
    muted: bool,
    unmute_at: Option<NaiveDateTime>,
    last: String,
    rest: Vec<String>,
}

const CONFIRM_SECONDS: i64 = 8;
const HELP: [&str; 4] = [
    "You can say, for example: What time is it. Set a timer for ten minutes. Open Firefox. Read this window. What is in front of me. Volume up. Talk faster. You can interrupt me at any time. For more commands, say: more.",
    "Programs: Open, close or switch to, and the name. What is open. Minimise, maximise, show the desktop. Which program is slowing the computer down. End, and the name.",
    "Text: Type, and what to write. Press control S. Read the selection. Read the clipboard. Where am I, for the button or field you are on.",
    "Camera: What is in front of me. Read the text in front of me. Take a photo. Then ask further questions about the same picture. Computer: Battery. Lock the computer. Shut down, which I only do after you confirm it.",
];

fn plural(n: u64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn span(seconds: i64) -> String {
    let s = seconds.max(0) as u64;
    let parts = [(s / 86400, "day"), (s / 3600 % 24, "hour"), (s / 60 % 60, "minute"), (s % 60, "second")];
    // Two parts are enough: nobody needs the seconds of an hour.
    let said: Vec<String> = parts.into_iter().filter(|p| p.0 > 0).take(2).map(|(n, w)| plural(n, w)).collect();
    if said.is_empty() { "no time".into() } else { said.join(" ") }
}

/// Long texts in parts that can be stopped or continued.
fn parts(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for s in crate::voice::text::sentences(text) {
        let last = out.last_mut().unwrap();
        if !last.is_empty() && last.len() + s.len() > 500 {
            out.push(s);
        } else {
            if !last.is_empty() {
                last.push(' ');
            }
            last.push_str(&s);
        }
    }
    out
}

impl Talk {
    pub fn new(computer: Practice, store: Option<PathBuf>) -> Self {
        let mut t = Talk {
            computer, programs: vec![], twelve_hours: true, speed: 1.0, alarms: vec![], store, waiting: None, ringing: None, closed: None, looked: None, muted: false, unmute_at: None,
            last: String::new(), rest: vec![],
        };
        if let Some(text) = t.store.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            t.alarms = text.lines().filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                let at = NaiveDateTime::parse_from_str(f.next()?, "%Y-%m-%d %H:%M:%S").ok()?;
                Some(Alarm { at, timer: f.next()? == "timer", note: f.next().unwrap_or("").into() })
            }).collect();
        }
        t
    }

    fn save(&self) {
        if let Some(p) = &self.store {
            let text: String = self.alarms.iter().map(|a| format!("{}\t{}\t{}\n", a.at.format("%Y-%m-%d %H:%M:%S"), if a.timer { "timer" } else { "alarm" }, a.note)).collect();
            let _ = std::fs::write(p, text);
        }
    }

    pub fn time(&self, t: NaiveDateTime) -> String {
        if self.twelve_hours {
            format!("{}:{:02} {}", t.hour12().1, t.minute(), if t.hour12().0 { "PM" } else { "AM" })
        } else {
            format!("{}:{:02}", t.hour(), t.minute())
        }
    }

    fn day(&self, t: NaiveDateTime, now: NaiveDateTime) -> String {
        match (t.date() - now.date()).num_days() {
            0 => "today".into(),
            1 => "tomorrow".into(),
            2..=6 => t.format("%A").to_string(),
            _ => format!("{} {}", t.format("%B"), t.day()),
        }
    }

    fn program(&self, name: &str) -> Option<&(String, String)> {
        // Kinds of programs that people name instead of the product.
        let kinds: [(&str, &[&str]); 5] = [
            ("browser web browser internet", &["Firefox", "Google Chrome", "Microsoft Edge", "Chromium"]),
            ("mail email emails", &["Thunderbird", "Outlook", "Mail"]),
            ("files file explorer folders", &["File Explorer", "Files", "Dolphin"]),
            ("music", &["Spotify", "Media Player", "Rhythmbox"]),
            ("terminal console", &["Terminal", "Windows PowerShell", "Konsole"]),
        ];
        act::find(name, &self.programs, |p| vec![p.0.clone()]).or_else(|| {
            let kind = kinds.iter().find(|k| k.0.split(' ').any(|w| w == name) || k.0.contains(name) && name.contains(' '))?;
            kind.1.iter().find_map(|n| self.programs.iter().find(|p| p.0 == *n))
        })
    }

    fn window(&mut self, name: &str) -> Option<Window> {
        let all = self.computer.windows();
        if name.is_empty() { all.into_iter().next() } else { act::find(name, &all, |w| vec![w.program.clone(), w.title.clone()]).cloned() }
    }

    /// How sure are these words of the quick recogniser?
    pub fn clear(&mut self, text: &str) -> Clear {
        match &self.waiting {
            Some((Waiting::Confirm(cmd), _)) if intent::confirms(text, cmd) => return Clear::Now,
            Some((Waiting::AlarmTime(_), _)) if words::clock(&words::simple(text)).is_some() => return Clear::AtEnd,
            _ => {}
        }
        let Some(u) = intent::understand(text) else { return Clear::No };
        let yes = |b: bool| if b { Clear::AtEnd } else { Clear::No };
        match u.cmd {
            c if c.risky() => Clear::No,
            Cmd::Stop => Clear::Now,
            Cmd::Type(_) | Cmd::Keys(_) | Cmd::Quit => Clear::No,
            Cmd::Look(q) if !q.is_empty() => Clear::No,
            Cmd::Open(n) => yes(self.program(&n).is_some()),
            Cmd::Close(n) | Cmd::SwitchTo(n) => yes(n.is_empty() || self.window(&n).is_some()),
            _ if !u.extra.is_empty() => Clear::No,
            // These can go on: "a timer for ten minutes ... and thirty seconds".
            Cmd::Timer { .. } | Cmd::Alarm { .. } | Cmd::AlarmWhen(_) | Cmd::CancelAlarms(_) | Cmd::Mute(Some(_)) | Cmd::VolumeTo(_) | Cmd::Practice(_) => Clear::AtEnd,
            Cmd::Lock | Cmd::Sleep | Cmd::Look(_) | Cmd::ReadPicture | Cmd::Photo | Cmd::Location => Clear::AtEnd,
            _ => Clear::Now,
        }
    }

    /// The question was spoken completely: only now does the time for an answer start.
    pub fn spoken(&mut self, now: NaiveDateTime) {
        if let Some((_, until)) = &mut self.waiting {
            *until = now + Duration::seconds(CONFIRM_SECONDS);
        }
    }

    /// The answer about a picture comes from outside, piece by piece. "Say that again" repeats all of it.
    pub fn remember(&mut self, text: &str, more: bool) {
        if !more {
            self.last.clear();
        } else if !self.last.is_empty() {
            self.last.push(' ');
        }
        self.last.push_str(text);
    }

    #[cfg(test)]
    fn waiting(&self) -> bool {
        self.waiting.is_some()
    }

    fn say(&mut self, text: impl Into<String>) -> Vec<Out> {
        let text = text.into();
        self.last = text.clone();
        vec![Out::Say(text)]
    }

    fn say_long(&mut self, intro: &str, text: &str) -> Vec<Out> {
        let mut all = parts(text);
        let first = all.remove(0);
        all.reverse();
        self.rest = all;
        let more = if self.rest.is_empty() { "" } else { " Say more to go on." };
        self.say(format!("{intro}{first}{more}"))
    }

    fn ask(&mut self, waiting: Waiting, question: String, now: NaiveDateTime) -> Vec<Out> {
        self.waiting = Some((waiting, now + Duration::seconds(CONFIRM_SECONDS + 20)));
        let mut out = self.say(question);
        out.push(Out::Listen);
        out
    }

    /// Nothing understandable came after the wake word, or the answer to a question did not come.
    pub fn silence(&mut self) -> Vec<Out> {
        match self.waiting.take() {
            Some((Waiting::Confirm(_), _)) => self.say("Not done."),
            Some((Waiting::AlarmTime(_), _)) => self.say("No alarm set."),
            None => vec![],
        }
    }

    pub fn heard(&mut self, text: &str, now: NaiveDateTime) -> Vec<Out> {
        self.ringing = None; // Whoever speaks has heard the bell.
        match self.waiting.take() {
            Some((Waiting::Confirm(cmd), until)) => {
                if now <= until && intent::confirms(text, &cmd) {
                    return self.confirmed(cmd);
                }
                // Another complete command replaces the question. Everything else means no.
                if intent::understand(text).is_none_or(|u| u.cmd.risky() || u.cmd == Cmd::Quit || u.cmd == Cmd::Stop) {
                    return self.say("Not done.");
                }
            }
            Some((Waiting::AlarmTime(note), _)) => {
                let w = words::simple(text);
                if let Some(seconds) = words::duration(&w) {
                    return self.act(Cmd::Timer { seconds, note }, &w, &[], now);
                }
                if let Some(at) = words::clock(&w) {
                    return self.act(Cmd::Alarm { at, note }, &w, &[], now);
                }
                if intent::understand(text).is_none() {
                    return self.say("No alarm set.");
                }
            }
            None => {}
        }
        let w = words::simple(text);
        match intent::understand(text) {
            Some(u) => self.act(u.cmd, &w, &u.extra, now),
            None if w.is_empty() => self.say("I did not catch that."),
            // Right after a look, a question is about the same picture.
            None if self.looked.is_some_and(|t| now - t < Duration::seconds(45)) && ["what", "which", "who", "where", "is", "are", "how", "does", "do", "can", "has"].contains(&w[0].as_str()) => {
                self.looked = Some(now);
                vec![Out::Look(Look::Again(text.trim().into()))]
            }
            None if w.len() > 14 => self.say("I did not understand that."),
            None => self.say(format!("I heard: {}. I don't know that one.", text.trim().trim_end_matches(['.', '?', '!']))),
        }
    }

    fn confirmed(&mut self, cmd: Cmd) -> Vec<Out> {
        let power = |p| (p, match p { Power::ShutDown => "Shutting down.", Power::Restart => "Restarting.", _ => "Signing out." });
        let (p, text) = match cmd {
            Cmd::ShutDown => power(Power::ShutDown),
            Cmd::Restart => power(Power::Restart),
            Cmd::SignOut => power(Power::SignOut),
            Cmd::EndProgram(name) => {
                return match self.computer.end(&name) {
                    Ok(_) => self.say(format!("{name} is ended.")),
                    Err(e) => self.say(e),
                };
            }
            _ => return vec![Out::Say("Goodbye.".into()), Out::Exit],
        };
        let mut out = self.say(text);
        out.push(Out::Power(p));
        out
    }

    fn act(&mut self, cmd: Cmd, w: &[String], extra: &[String], now: NaiveDateTime) -> Vec<Out> {
        let has = |set: &str| w.iter().any(|x| set.split(' ').any(|y| y == x));
        if !matches!(cmd, Cmd::More) {
            self.rest.clear();
        }
        let done = |r: act::Done, ok: String| r.map_or_else(|e| e, |_| ok);
        let text = match cmd {
            Cmd::Time | Cmd::Date | Cmd::DateTime => {
                let date = format!("{}, {} {}, {}", now.format("%A"), now.format("%B"), now.day(), now.year());
                let text = match cmd { Cmd::Time => self.time(now), Cmd::Date => date, _ => format!("{date}, {}", self.time(now)) };
                if extra.is_empty() { text } else { format!("I only know the time and date here: {text}") }
            }
            Cmd::Timer { seconds, note } => {
                self.alarms.push(Alarm { at: now + Duration::seconds(seconds as i64), note: note.clone(), timer: true });
                self.save();
                format!("Timer for {} is running{}.", span(seconds as i64), if note.is_empty() { String::new() } else { format!(": {note}") })
            }
            Cmd::Alarm { at, note } => {
                let t = next(at, now, has("wake"));
                self.alarms.push(Alarm { at: t, note: note.clone(), timer: false });
                self.save();
                let once = if has("every daily each weekday weekdays") { " Only once, I cannot repeat it." } else { "" };
                format!("Alarm set for {}, {}{}.{once}", self.day(t, now), self.time(t), if note.is_empty() { String::new() } else { format!(": {note}") })
            }
            Cmd::AlarmWhen(note) => return self.ask(Waiting::AlarmTime(note), "For what time?".into(), now),
            Cmd::ListAlarms => self.list(now),
            Cmd::CancelAlarms(at) => self.cancel(at, has("all every everything"), now),
            Cmd::VolumeBy(d) => match self.computer.volume() {
                Ok(v) => self.set_volume(v as i32 + d),
                Err(e) => e,
            },
            Cmd::VolumeTo(v) => self.set_volume(v as i32),
            Cmd::VolumeSay => self.computer.volume().map_or_else(|e| e, |v| format!("Volume {v}")),
            // "Unmute" is easily misheard as "mute". Said a second time it can only mean the opposite.
            Cmd::Mute(_) | Cmd::Unmute if self.muted || cmd == Cmd::Unmute => {
                self.muted = false;
                self.unmute_at = None;
                done(self.computer.mute_others(false), "Sound is on.".into())
            }
            Cmd::Mute(seconds) => {
                let r = self.computer.mute_others(true);
                self.muted = r.is_ok();
                self.unmute_at = seconds.map(|s| now + Duration::seconds(s as i64));
                done(r, format!("Other programs are muted{}.", seconds.map_or(String::new(), |s| format!(" for {}", span(s as i64)))))
            }
            Cmd::Unmute => unreachable!(),
            Cmd::VoiceFaster | Cmd::VoiceSlower => {
                self.speed = (self.speed * if cmd == Cmd::VoiceFaster { 1.25 } else { 0.8 }).clamp(0.6, 3.0);
                let mut out = vec![Out::Speed(self.speed)];
                out.extend(self.say(if cmd == Cmd::VoiceFaster { "Talking faster." } else { "Talking slower." }));
                return out;
            }
            Cmd::Open(name) => match self.program(&name).cloned() {
                Some((n, target)) => done(self.computer.open(&target), format!("Opening {n}.")),
                None => format!("I found no program called {name}."),
            },
            Cmd::Close(name) => match self.window(&name) {
                Some(x) => {
                    let r = self.computer.close(&x);
                    self.closed = r.is_ok().then(|| (x.clone(), now + Duration::milliseconds(2500)));
                    done(r, format!("Closing {}.", if name.is_empty() { &x.title } else { &x.program }))
                }
                None if name.is_empty() => "No window is open.".into(),
                None => format!("{name} is not open."),
            },
            Cmd::SwitchTo(name) => match self.window(&name) {
                Some(x) => done(self.computer.bring_to_front(&x), format!("{}, {}.", x.program, x.title)),
                None => format!("{name} is not open. To start it, say: open {name}."),
            },
            Cmd::Windows => {
                let all = self.computer.windows();
                match all.len() {
                    0 => "No window is open.".into(),
                    n => format!("{}: {}.", plural(n as u64, "window"), all.iter().map(|x| format!("{}, {}", x.program, x.title)).collect::<Vec<_>>().join("; ")),
                }
            }
            Cmd::Minimise | Cmd::Maximise => match self.window("") {
                Some(x) if cmd == Cmd::Minimise => done(self.computer.minimise(&x), format!("{} is minimised.", x.program)),
                Some(x) => done(self.computer.maximise(&x), format!("{} fills the screen.", x.program)),
                None => "No window is open.".into(),
            },
            Cmd::Desktop => {
                let key = if cfg!(windows) { "win+d" } else { "ctrl+alt+d" };
                done(self.computer.press(key), "Desktop.".into())
            }
            Cmd::Busy => {
                let all = self.computer.processes();
                let cpu = all.iter().max_by(|a, b| a.cpu_percent.total_cmp(&b.cpu_percent));
                let memory = all.iter().max_by_key(|p| p.memory_mb);
                match (cpu, memory) {
                    (Some(c), Some(m)) => format!("{} uses {:.0} percent of the processor. {} uses the most memory, {:.1} gigabytes.", c.name, c.cpu_percent, m.name, m.memory_mb as f32 / 1024.0),
                    _ => "I cannot see the running programs.".into(),
                }
            }
            Cmd::Type(what) => done(self.computer.type_text(&what), format!("Typed: {what}")),
            Cmd::Keys(keys) => done(self.computer.press(&keys), format!("Pressed {}.", keys.replace('+', " "))),
            Cmd::ReadWindow => match self.computer.window_text() {
                Ok(t) if !t.trim().is_empty() => return self.say_long("", &t),
                Ok(_) => "This window has no text that I can read.".into(),
                Err(e) => e,
            },
            Cmd::ReadSelection => {
                // The selection is reached like a person would do it: copy, then read the clipboard.
                let r = self.computer.press("ctrl+c").and_then(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(if self.computer.on { 0 } else { 150 }));
                    self.computer.clipboard()
                });
                match r {
                    Ok(t) if !t.trim().is_empty() => return self.say_long("", &t),
                    Ok(_) => "Nothing is selected.".into(),
                    Err(e) => e,
                }
            }
            Cmd::ReadClipboard => match self.computer.clipboard() {
                Ok(t) if !t.trim().is_empty() => return self.say_long("", &t),
                Ok(_) => "The clipboard is empty.".into(),
                Err(e) => e,
            },
            Cmd::Focus => self.computer.focus_text().unwrap_or_else(|e| e),
            Cmd::Look(q) => {
                self.looked = Some(now);
                return vec![Out::Look(if q.is_empty() { Look::Describe } else { Look::Ask(q) })];
            }
            Cmd::ReadPicture => {
                self.looked = Some(now);
                return vec![Out::Look(Look::Read)];
            }
            Cmd::Photo => {
                self.looked = Some(now);
                return vec![Out::Look(Look::Keep)];
            }
            Cmd::PlayPause => done(self.computer.media(Media::PlayPause), "Play or pause.".into()),
            Cmd::Next => done(self.computer.media(Media::Next), "Next.".into()),
            Cmd::Previous => done(self.computer.media(Media::Previous), "Previous.".into()),
            Cmd::Battery => match self.computer.battery() {
                Some((p, charging)) => format!("Battery {p} percent{}.", if charging { ", charging" } else { "" }),
                None => "This computer has no battery.".into(),
            },
            Cmd::Location => return vec![Out::Locate],
            Cmd::Lock => {
                let mut out = self.say("Locking the computer.");
                out.push(Out::Power(Power::Lock));
                return out;
            }
            Cmd::Sleep => {
                let mut out = self.say("Going to sleep.");
                out.push(Out::Power(Power::Sleep));
                return out;
            }
            Cmd::ShutDown => return self.ask(Waiting::Confirm(cmd), "Shut down the computer? If yes, say: confirm shut down.".into(), now),
            Cmd::Restart => return self.ask(Waiting::Confirm(cmd), "Restart the computer? If yes, say: confirm restart.".into(), now),
            Cmd::SignOut => return self.ask(Waiting::Confirm(cmd), "Sign out? If yes, say: confirm sign out.".into(), now),
            Cmd::Quit => return self.ask(Waiting::Confirm(cmd), "Switch me off? If yes, say: confirm quit.".into(), now),
            Cmd::EndProgram(name) => {
                let all = self.computer.processes();
                match act::find(&name, &all, |p| vec![p.name.clone()]).map(|p| p.name.clone()) {
                    Some(n) => {
                        let question = format!("End {n} at once? Unsaved work is lost. If yes, say: confirm end.");
                        return self.ask(Waiting::Confirm(Cmd::EndProgram(n)), question, now);
                    }
                    None => format!("{name} is not running."),
                }
            }
            Cmd::More => match self.rest.pop() {
                Some(t) => {
                    let more = if self.rest.is_empty() { "" } else { " Say more to go on." };
                    format!("{t}{more}")
                }
                None => "There is no more.".into(),
            },
            Cmd::Help => {
                self.rest = HELP[1..].iter().rev().map(|s| s.to_string()).collect();
                HELP[0].into()
            }
            Cmd::Repeat => return if self.last.is_empty() { self.say("I have not said anything yet.") } else { vec![Out::Say(self.last.clone())] },
            Cmd::Stop => return vec![Out::Hush],
            Cmd::Practice(on) => {
                self.computer.on = on;
                if on { "Practice mode is on. I only say what I would do.".into() } else { "Practice mode is off. Commands work for real again.".into() }
            }
        };
        self.say(text)
    }

    fn set_volume(&mut self, to: i32) -> String {
        // Never below 10: whoever cannot see the screen would lose the voice as well.
        let v = to.clamp(10, 100) as u32;
        match self.computer.set_volume(v) {
            Ok(()) if to < 10 => "Volume 10. I don't go lower, so that you can still hear me.".into(),
            Ok(()) => format!("Volume {v}"),
            Err(e) => e,
        }
    }

    fn list(&mut self, now: NaiveDateTime) -> String {
        self.alarms.sort_by_key(|a| a.at);
        let one = |a: &Alarm| {
            let what = if a.timer { format!("a timer with {} left", span((a.at - now).num_seconds())) } else { format!("{}, {}", self.day(a.at, now), self.time(a.at)) };
            if a.note.is_empty() { what } else { format!("{what}: {}", a.note) }
        };
        match self.alarms.len() {
            0 => "No alarm is set.".into(),
            1 => format!("One: {}.", one(&self.alarms[0])),
            n => format!("{n}: {}.", self.alarms.iter().map(one).collect::<Vec<_>>().join("; ")),
        }
    }

    fn cancel(&mut self, at: Option<Clock>, all: bool, now: NaiveDateTime) -> String {
        let before = self.alarms.len();
        if before == 0 {
            return "No alarm is set.".into();
        }
        match at {
            Some(c) => {
                let fits = |a: &Alarm| {
                    let h = a.at.hour();
                    let hour = if c.hour > 12 { h == c.hour % 24 } else { h % 12 == c.hour % 12 && c.pm.is_none_or(|pm| pm == (h >= 12)) };
                    hour && a.at.minute() == c.minute
                };
                if !self.alarms.iter().any(fits) {
                    return format!("There is no alarm at {}:{:02}. {}", c.hour, c.minute, self.list(now));
                }
                self.alarms.retain(|a| !fits(a));
            }
            None if all || before == 1 => self.alarms.clear(),
            None => return format!("Which one? {} Say: remove the alarm at, and the time. Or: remove all alarms.", self.list(now)),
        }
        self.save();
        match before - self.alarms.len() {
            1 => "The alarm is removed.".into(),
            n => format!("{n} alarms are removed."),
        }
    }

    /// Things that happen by themselves. Called several times per second.
    pub fn tick(&mut self, now: NaiveDateTime) -> Vec<Out> {
        let mut out = vec![];
        if self.waiting.as_ref().is_some_and(|w| now > w.1) {
            out.extend(self.silence());
        }
        if self.unmute_at.is_some_and(|t| now >= t) {
            self.unmute_at = None;
            self.muted = false;
            let _ = self.computer.mute_others(false);
            out.extend(self.say("Sound is on again."));
        }
        if self.closed.as_ref().is_some_and(|c| now >= c.1) {
            let (x, _) = self.closed.take().unwrap();
            if !self.computer.on && self.computer.windows().iter().any(|y| y.id == x.id) {
                out.extend(self.say(format!("{} is still open. It may be asking something. Say: read this window.", x.program)));
            }
        }
        if let Some(i) = self.alarms.iter().position(|a| now >= a.at) {
            let a = self.alarms.remove(i);
            self.save();
            let late = (now - a.at).num_seconds();
            let mut text = if a.timer { "The timer is done".to_string() } else { format!("Alarm, {}", self.time(a.at)) };
            if !a.note.is_empty() {
                text = format!("{text}: {}", a.note);
            }
            if late > 90 {
                text = format!("Missed {} ago. {text}", span(late));
            }
            text.push('.');
            out.push(Out::Bell);
            out.extend(self.say(text.clone()));
            self.ringing = (late <= 90).then(|| (text, now + Duration::seconds(12), 10));
        } else if let Some((text, next, left)) = &mut self.ringing {
            if now >= *next {
                out.extend([Out::Bell, Out::Say(text.clone())]);
                *next = now + Duration::seconds(12);
                *left -= 1;
                if *left == 0 {
                    self.ringing = None;
                }
            }
        }
        out
    }

    /// The bell rings: "stop" works without the wake word.
    pub fn ringing(&self) -> bool {
        self.ringing.is_some()
    }
}

/// The next time a clock shows this. Without am or pm it is a guess that the reply says out loud.
fn next(c: Clock, now: NaiveDateTime, wake: bool) -> NaiveDateTime {
    let hour = |pm: bool| if c.hour > 12 { c.hour % 24 } else { c.hour % 12 + if pm { 12 } else { 0 } };
    let time = |pm: bool| NaiveTime::from_hms_opt(hour(pm), c.minute, 0).unwrap_or_default();
    // "Tomorrow at three" is an afternoon, "tomorrow at eight" a morning.
    let likely = c.pm.unwrap_or(if wake { false } else { c.hour < 7 || c.hour == 12 });
    match c.day {
        Some(Day::In(n)) if n > 0 => (now.date() + Duration::days(n as i64)).and_time(time(likely)),
        Some(Day::Weekday(d)) => {
            let ahead = (d + 7 - now.weekday().num_days_from_monday()) % 7;
            let t = (now.date() + Duration::days(ahead as i64)).and_time(time(likely));
            if t > now { t } else { t + Duration::days(7) }
        }
        _ => {
            let choices = if c.hour > 12 || c.pm.is_some() || wake { vec![likely] } else { vec![false, true] };
            choices.into_iter().map(|pm| {
                let t = now.date().and_time(time(pm));
                if t > now { t } else { t + Duration::days(1) }
            }).min().unwrap()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    fn talk() -> Talk {
        let mut p = Practice::new(None);
        p.on = true;
        let mut t = Talk::new(p, None);
        t.programs = t.computer.programs();
        t
    }

    fn said(out: &[Out]) -> String {
        out.iter().filter_map(|o| if let Out::Say(s) = o { Some(s.as_str()) } else { None }).collect::<Vec<_>>().join(" ")
    }

    fn log(t: &Talk) -> Vec<String> {
        t.computer.log.lock().unwrap().clone()
    }

    #[test]
    fn simple_answers() {
        let mut t = talk();
        assert_eq!(said(&t.heard("what time is it", at(16, 20))), "4:20 PM");
        assert_eq!(said(&t.heard("what's the date today", at(16, 20))), "Sunday, December 27, 2026");
        assert_eq!(said(&t.heard("what time is it in Tokyo", at(16, 20))), "I only know the time and date here: 4:20 PM");
        assert_eq!(said(&t.heard("turn the volume up", at(16, 20))), "Volume 60");
        assert_eq!(said(&t.heard("set the volume to 5 percent", at(16, 20))), "Volume 10. I don't go lower, so that you can still hear me.");
        assert_eq!(said(&t.heard("set the volume to 0 percent", at(16, 20))), "Other programs are muted.");
        assert_eq!(said(&t.heard("open fire fox", at(16, 20))), "Opening Firefox.");
        assert_eq!(said(&t.heard("open my browser", at(16, 20))), "Opening Firefox.");
        assert_eq!(said(&t.heard("open the coffee machine", at(16, 20))), "I found no program called coffee machine.");
        assert_eq!(said(&t.heard("tell me a story about dragons", at(16, 20))), "I heard: tell me a story about dragons. I don't know that one.");
        assert_eq!(said(&t.heard("say that again", at(16, 20))), "I heard: tell me a story about dragons. I don't know that one.");
    }

    #[test]
    fn dangerous_things_need_the_whole_sentence_twice() {
        let mut t = talk();
        let out = t.heard("shut down the computer", at(9, 0));
        assert!(said(&out).contains("confirm shut down") && out.contains(&Out::Listen));
        // "Yes" is not enough, and neither is the confirmation of something else.
        assert_eq!(said(&t.heard("yes", at(9, 0))), "Not done.");
        t.heard("shut down the computer", at(9, 0));
        assert_eq!(said(&t.heard("confirm restart", at(9, 0))), "Not done.");
        // Too late.
        t.heard("shut down the computer", at(9, 0));
        t.spoken(at(9, 0));
        assert_eq!(said(&t.tick(at(9, 1))), "Not done.");
        assert_eq!(said(&t.heard("confirm shut down", at(9, 1))).contains("don't know"), true);
        // Said right.
        t.heard("shut down the computer", at(9, 2));
        t.spoken(at(9, 2));
        assert_eq!(t.clear("confirm shut down"), Clear::Now);
        assert!(t.heard("confirm shut down", at(9, 2)).contains(&Out::Power(Power::ShutDown)));
        // Another command in between replaces the question.
        t.heard("restart the computer", at(9, 3));
        assert_eq!(said(&t.heard("what time is it", at(9, 3))), "9:03 AM");
        assert!(!t.waiting());
        assert!(log(&t).is_empty(), "nothing was carried out: {:?}", log(&t));
    }

    #[test]
    fn alarms() {
        let mut t = talk();
        assert_eq!(said(&t.heard("wake me up at seven", at(16, 20))), "Alarm set for tomorrow, 7:00 AM.");
        assert_eq!(said(&t.heard("set an alarm for seven", at(16, 20))), "Alarm set for today, 7:00 PM.");
        assert_eq!(said(&t.heard("set a timer for ten minutes", at(16, 20))), "Timer for 10 minutes is running.");
        assert_eq!(said(&t.heard("what alarms do I have", at(16, 25))), "3: a timer with 5 minutes left; today, 7:00 PM; tomorrow, 7:00 AM.");
        assert!(said(&t.heard("cancel my alarm", at(16, 25))).starts_with("Which one?"));
        assert_eq!(said(&t.heard("remove the alarm at 7 pm", at(16, 25))), "The alarm is removed.");
        let ring = t.tick(at(16, 30));
        assert_eq!(ring, [Out::Bell, Out::Say("The timer is done.".into())]);
        assert!(t.ringing());
        assert_eq!(t.tick(at(16, 31)), ring);
        assert_eq!(t.heard("stop", at(16, 31)), [Out::Hush]);
        assert!(!t.ringing());
        assert_eq!(said(&t.heard("set an alarm", at(16, 31))), "For what time?");
        assert_eq!(said(&t.heard("tomorrow at three", at(16, 31))), "Alarm set for tomorrow, 3:00 PM.");
        assert_eq!(said(&t.heard("remove all alarms", at(16, 31))), "2 alarms are removed.");
    }

    #[test]
    fn mute_twice_means_unmute() {
        let mut t = talk();
        assert_eq!(said(&t.heard("mute", at(9, 0))), "Other programs are muted.");
        assert_eq!(said(&t.heard("mute", at(9, 0))), "Sound is on.");
        assert_eq!(said(&t.heard("mute for five minutes", at(9, 0))), "Other programs are muted for 5 minutes.");
        assert_eq!(said(&t.tick(at(9, 5))), "Sound is on again.");
    }

    #[test]
    fn long_texts_come_in_parts() {
        let mut t = talk();
        assert!(said(&t.heard("help", at(9, 0))).contains("say: more"));
        assert!(said(&t.heard("more", at(9, 0))).starts_with("Programs:"));
        assert!(said(&t.heard("more", at(9, 0))).starts_with("Text:"));
        assert!(said(&t.heard("more", at(9, 0))).starts_with("Camera:"));
        assert_eq!(said(&t.heard("more", at(9, 0))), "There is no more.");
        let long = "This is a sentence of a long text. ".repeat(60);
        assert_eq!(parts(&long).iter().map(|p| p.matches("sentence").count()).sum::<usize>(), 60);
    }

    #[test]
    fn a_question_after_a_look_is_about_the_same_picture() {
        let mut t = talk();
        assert_eq!(t.heard("what is in front of me", at(9, 0)), [Out::Look(Look::Describe)]);
        assert_eq!(t.heard("Which one is the biggest?", at(9, 0)), [Out::Look(Look::Again("Which one is the biggest?".into()))]);
        assert!(said(&t.heard("Which one is the biggest?", at(9, 5))).contains("don't know"));
    }

    #[test]
    fn early_or_not() {
        let mut t = talk();
        assert_eq!(t.clear("what time is it"), Clear::Now);
        assert_eq!(t.clear("close"), Clear::AtEnd);
        assert_eq!(t.clear("open firefox"), Clear::AtEnd);
        assert_eq!(t.clear("open blurb"), Clear::No);
        assert_eq!(t.clear("shut down the computer"), Clear::No);
        assert_eq!(t.clear("set a timer for ten minutes"), Clear::AtEnd);
        assert_eq!(t.clear("purple monkey"), Clear::No);
    }
}
