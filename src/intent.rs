//! Turns recognised words into one command out of a closed set.
//!
//! Two rules keep this safe. A harmless command may contain small hearing errors and extra
//! words. A command that can lose work has to be said completely, with nothing else around
//! it, and the dialogue then asks for a spoken confirmation of its own.

use crate::words::{self, Clock};

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Time,
    Date,
    DateTime,
    Timer { seconds: u64, note: String },
    Alarm { at: Clock, note: String },
    /// An alarm without a time: the dialogue asks for it.
    AlarmWhen(String),
    ListAlarms,
    CancelAlarms(Option<Clock>),
    VolumeBy(i32),
    VolumeTo(u32),
    VolumeSay,
    Mute(Option<u64>),
    Unmute,
    VoiceFaster,
    VoiceSlower,
    Open(String),
    /// An empty name means the window in front.
    Close(String),
    SwitchTo(String),
    Windows,
    Minimise,
    Maximise,
    Desktop,
    Busy,
    Type(String),
    Keys(String),
    ReadWindow,
    ReadSelection,
    ReadClipboard,
    Focus,
    /// What to look for in the picture. Empty means: describe it.
    Look(String),
    ReadPicture,
    Photo,
    PlayPause,
    Next,
    Previous,
    Battery,
    Location,
    Lock,
    Sleep,
    ShutDown,
    Restart,
    SignOut,
    EndProgram(String),
    More,
    Help,
    Repeat,
    Stop,
    Quit,
    Practice(bool),
}

impl Cmd {
    /// These can lose unsaved work. They are never carried out without a confirmation.
    pub fn risky(&self) -> bool {
        matches!(self, Cmd::ShutDown | Cmd::Restart | Cmd::SignOut | Cmd::EndProgram(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Understood {
    pub cmd: Cmd,
    /// Words that this command does not explain, for example a city in a question about the time.
    pub extra: Vec<String>,
    /// Number of meaningful words that it does explain.
    pub known: usize,
}

/// Words that never change the meaning of a command.
const FILLER: &str = "please can could would will you your i we me my mine for the a an some any of is are be am was \
    hey hello hi ok okay just now right so well and that this these it its to in on at do does did has have had not \
    with want need like let us kindly thanks thank um uh oh here there currently going get got everything all if sensation \
    olly google siri alexa";

const SOUND: &str = "volume volumes sound sounds audio speaker speakers music loudness noise media tone settings setting level \
    player song playing system computer percent current currently";
const ALARM: &str = "alarm alarms timer timers reminder reminders remind wake wakeup alert alerts";

pub fn understand(text: &str) -> Option<Understood> {
    let mut w = words::simple(text);
    if w.is_empty() {
        return None;
    }
    // The most common hearing error of all: "turn of the sound". And no command starts with "of".
    if w[0] == "of" {
        w[0] = "off".into();
    }
    for i in 1..w.len() {
        if w[i] == "of" && ["turn", "switch"].contains(&w[i - 1].as_str()) {
            w[i] = "off".into();
        }
    }
    let s = Said { w };
    let cmd = s.dictation(text).or_else(|| s.risky());
    if let Some(cmd) = cmd {
        return Some(Understood { cmd, extra: vec![], known: s.content().len() });
    }
    let families = [
        Said::talk, Said::alarms, Said::voice, Said::volume, Said::screen, Said::eyes, Said::programs, Said::keys, Said::media,
        Said::clock, Said::system,
    ];
    for f in families {
        if let Some((cmd, vocabulary)) = f(&s) {
            let extra = s.beyond(vocabulary);
            let explained = s.content().len() - extra.len();
            // Free text such as a program's name or a question belongs to the command.
            // A question about the time in another city gets an honest answer instead of "not understood".
            let open_ended = matches!(cmd, Cmd::Open(_) | Cmd::Close(_) | Cmd::SwitchTo(_) | Cmd::Look(_) | Cmd::ReadPicture | Cmd::Photo | Cmd::Time | Cmd::Date);
            if open_ended || extra.len() <= explained {
                return Some(Understood { cmd, extra, known: explained });
            }
        }
    }
    None
}

/// Does this command have everything it needs, so that nobody has to wait whether more will follow?
pub fn complete(text: &str) -> bool {
    let Some(u) = understand(text) else { return false };
    let last = words::simple(text).pop().unwrap_or_default();
    // "Set an alarm for", "open the": something is still missing.
    if "for to at the a an and in on of my by with about from please set".split(' ').any(|w| w == last) && !matches!(u.cmd, Cmd::VolumeBy(_)) {
        return false;
    }
    match u.cmd {
        Cmd::Type(_) | Cmd::AlarmWhen(_) | Cmd::EndProgram(_) => false,
        Cmd::Close(n) | Cmd::SwitchTo(n) | Cmd::Open(n) => !n.is_empty(),
        // "Seven" can become "seven thirty", "seven thirty" cannot.
        Cmd::Alarm { at, .. } => at.minute > 0 || at.pm.is_some(),
        _ => true,
    }
}

/// The spoken confirmation of a risky command: "confirm" plus the command itself. A mere "yes" is not enough.
pub fn confirms(text: &str, cmd: &Cmd) -> bool {
    let w = words::simple(text);
    let Some(at) = w.iter().position(|x| x == "confirm" || x == "confirmed") else { return false };
    let rest = w[at + 1..].join(" ");
    match cmd {
        Cmd::EndProgram(name) => rest == "end" || rest == format!("end {name}"),
        Cmd::Quit => ["quit", "exit", "goodbye"].contains(&rest.as_str()),
        _ => Said { w: words::simple(&rest) }.risky().as_ref() == Some(cmd),
    }
}

struct Said {
    w: Vec<String>,
}

type Found = Option<(Cmd, &'static str)>;

impl Said {
    /// Is one of these words there?
    fn any(&self, set: &str) -> bool {
        self.w.iter().any(|x| set.split_whitespace().any(|y| x == y))
    }

    /// Do these words follow each other?
    fn seq(&self, phrase: &str) -> bool {
        let p: Vec<&str> = phrase.split(' ').collect();
        self.w.windows(p.len()).any(|q| q.iter().zip(&p).all(|(a, b)| a == b))
    }

    fn seqs(&self, phrases: &[&str]) -> bool {
        phrases.iter().any(|p| self.seq(p))
    }

    fn content(&self) -> Vec<&String> {
        self.w.iter().filter(|x| !FILLER.split_whitespace().any(|f| f == x.as_str())).collect()
    }

    fn beyond(&self, vocabulary: &str) -> Vec<String> {
        self.content().into_iter().filter(|x| x.parse::<u32>().is_err() && !vocabulary.split_whitespace().any(|v| v == x.as_str())).cloned().collect()
    }

    /// The words without fillers are exactly one of these.
    fn only(&self, phrases: &[&str]) -> bool {
        let c = self.content().iter().map(|x| x.as_str()).collect::<Vec<_>>().join(" ");
        phrases.contains(&c.as_str())
    }

    /// Everything after the first of these words, if it opens the sentence.
    fn after(&self, starts: &[&str]) -> Option<String> {
        let polite = "please can could would will you hey ok okay just now sensation and then i want to need would like let us";
        let begin = self.w.iter().position(|x| !polite.split_whitespace().any(|p| p == x)).unwrap_or(0);
        let w = &self.w[begin..];
        starts.iter().find_map(|s| {
            let p: Vec<&str> = s.split(' ').collect();
            let hit = w.len() > p.len() && w.iter().zip(&p).all(|(a, b)| a == b);
            hit.then(|| w[p.len()..].join(" "))
        })
    }

    fn number(&self) -> Option<u32> {
        self.w.iter().find_map(|x| x.parse().ok())
    }

    fn dictation(&self, text: &str) -> Option<Cmd> {
        self.after(&["type", "dictate"])?;
        // Keep capitals and punctuation of the original.
        let low = text.to_lowercase();
        let (at, len) = ["type", "dictate"].iter().find_map(|k| words::find_word(&low, k).map(|a| (a, k.len())))?;
        let said = text[at + len..].trim_start_matches([',', ':', '.', ' ']).trim();
        (!said.is_empty()).then(|| Cmd::Type(said.to_string()))
    }

    /// Only complete sentences count here. "Power off" or "restart" alone could mean anything.
    fn risky(&self) -> Option<Cmd> {
        const PC: [&str; 5] = ["computer", "pc", "laptop", "machine", "system"];
        let c: Vec<&str> = self.w.iter().map(|x| x.as_str()).filter(|x| !"please can could would you the my this now sensation".split(' ').any(|f| f == *x)).collect();
        let c = c.join(" ");
        let is = |forms: &[&str]| forms.iter().any(|f| PC.iter().any(|p| c == f.replace('*', p)));
        if c == "shut down" || c == "shutdown" || is(&["shut down *", "shutdown *", "shut * down", "turn off *", "turn * off", "switch off *", "switch * off", "power off *", "power down *"]) {
            return Some(Cmd::ShutDown);
        }
        if is(&["restart *", "reboot *", "start * again"]) || c == "reboot" {
            return Some(Cmd::Restart);
        }
        if ["sign out", "log out", "log off", "sign off", "sign me out", "log me out"].contains(&c.as_str()) || is(&["sign out of *", "log out of *", "log off *"]) {
            return Some(Cmd::SignOut);
        }
        let name = ["end program", "end process", "end task", "force close", "force quit", "kill program", "kill process", "kill task", "terminate program", "terminate process", "terminate"]
            .iter()
            .find_map(|p| c.strip_prefix(p).and_then(|r| r.strip_prefix(' ')))?;
        Some(Cmd::EndProgram(name.to_string()))
    }

    fn talk(&self) -> Found {
        if (self.any("sensation") && self.only(&["stop", "exit", "quit", "close", "goodbye", "bye", "stop listening"]) && self.w.last().is_some_and(|x| x == "sensation"))
            || self.only(&["goodbye", "bye", "bye bye", "good bye", "stop listening", "goodbye stop"])
        {
            return Some((Cmd::Quit, "stop exit quit close goodbye bye good listening"));
        }
        if self.only(&["stop", "stop talking", "stop speaking", "stop reading", "quiet", "silence", "shut up", "enough", "cancel", "never mind", "nevermind", "go sleep", "hold", "wait"]) && !self.any(ALARM) {
            return Some((Cmd::Stop, "stop talking speaking reading quiet silence shut up enough cancel never mind nevermind go sleep hold wait"));
        }
        if self.only(&["help", "commands", "what say", "what can say", "help what say", "list commands", "show commands", "what commands"]) || self.seqs(&["what can i say", "what can you do", "how do you work"]) {
            return Some((Cmd::Help, "help what say commands list show how work"));
        }
        if self.only(&["repeat", "again", "say again", "repeat again", "what", "pardon", "what say", "what said", "sorry"]) || self.seqs(&["say that again", "say it again", "repeat that", "what did you say"]) {
            return Some((Cmd::Repeat, "repeat again say what said pardon sorry"));
        }
        if self.only(&["more", "more details", "more detail", "tell more", "go", "details", "describe more", "describe detail", "describe more detail", "longer"]) {
            return Some((Cmd::More, "more details detail tell go describe longer"));
        }
        if self.seq("practice mode") || self.seq("practise mode") {
            return Some((Cmd::Practice(!self.any("off stop end leave exit")), "practice practise mode off stop end leave exit start turn switch"));
        }
        None
    }

    fn voice(&self) -> Found {
        const V: &str = "speak talk read voice speech speed faster slower quicker slowly slow quickly fast down up more much bit little too";
        let own = self.any("speak talk read voice speech speaking talking") || self.only(&["faster", "slower", "much faster", "much slower", "bit faster", "bit slower", "little faster", "little slower"]);
        if !own || self.any(SOUND) {
            return None;
        }
        if self.any("faster quicker quickly") || self.seq("speed up") || self.seq("too slow") || self.seq("too slowly") {
            return Some((Cmd::VoiceFaster, V));
        }
        if self.any("slower slowly") || self.seq("slow down") || self.seq("too fast") {
            return Some((Cmd::VoiceSlower, V));
        }
        None
    }

    fn volume(&self) -> Found {
        const V: &str = "volume volumes sound sounds audio speaker speakers music loudness noise media tone settings setting level player song \
            playing system computer percent current up down raise raised increase increased louder higher high loud boost more max maximum full lower \
            decrease decreased reduce reduced quieter softer soft less cut low lowest minimum half turn set make put change adjust bring speak talk talking \
            too much bit little cannot barely hardly hear thing mute muted unmute silent silence quiet off back again very by from give show what tell \
            keep until still slow hour hours minute minutes second seconds respond speaking sure mode switch shut stop no loudly loudest yell softly \
            quietly rise zero next while time stay go enter activate yourself silently day bother";
        let sound = self.any("volume volumes sound sounds audio speaker speakers music loudness noise media tone");
        let speaking = self.any("speak talk talking speaking");
        let deaf = self.seqs(&["cannot hear", "barely hear", "hardly hear", "not hear"]);
        let too_loud = self.seqs(&["too loud", "too high", "really loud", "so loud", "very loud"]);
        let up = !too_loud && (self.any("up raise raised rise increase increased louder loudly higher high loud loudest yell boost more max maximum full") || deaf);
        let down = too_loud || self.any("down lower decrease decreased reduce reduced quieter softer soft softly quietly less cut low lowest minimum slow");
        let bare = self.any("turn louder loudly quieter softer unmute mute muted") || deaf || too_loud || self.only(&["up", "down", "loud"]);
        let silent = self.any("mute muted silent silently silence quiet") || (self.any("off shut stop no") && sound && !self.any("play playing player song")) || self.seqs(&["not speak", "not talk", "not respond", "stop talking", "no speaking", "no talking"]) || (sound && self.any("not want") && self.seq("not want"));
        if !(sound || speaking || bare || silent) {
            return None;
        }
        let strange = !self.beyond(V).is_empty();
        if strange && !sound && !self.any("mute muted unmute louder quieter") {
            return None; // "turn up the heating"
        }
        let muted = self.any("mute muted silent silence");
        if self.any("unmute") || !muted && self.seqs(&["sound on", "audio on", "speaker on", "speakers on", "volume on"]) || (sound && !muted && self.any("back") && !down) || (sound && self.any("on") && self.any("turn switch put") && !silent && !up && !down) {
            return Some((Cmd::Unmute, V));
        }
        if silent && !(sound && (up || down) && !self.any("mute muted off")) {
            return Some((Cmd::Mute(words::duration(&self.w)), V));
        }
        let amount = self.number().filter(|n| *n <= 100);
        if amount == Some(0) {
            return Some((Cmd::Mute(None), V));
        }
        if let Some(n) = amount {
            let by = self.any("by") || (!self.any("to at") && (up || down));
            return Some((if by && down { Cmd::VolumeBy(-(n as i32)) } else if by { Cmd::VolumeBy(n as i32) } else { Cmd::VolumeTo(n) }, V));
        }
        if self.any("max maximum full loudest") {
            return Some((Cmd::VolumeTo(100), V));
        }
        if self.any("half") {
            return Some((Cmd::VolumeTo(50), V));
        }
        if self.any("minimum lowest") {
            return Some((Cmd::VolumeTo(10), V));
        }
        let step = if self.any("much very lot") { 25 } else if self.any("bit little") { 5 } else { 10 };
        match (up, down) {
            (_, true) => Some((Cmd::VolumeBy(-step), V)),
            (true, _) => Some((Cmd::VolumeBy(step), V)),
            _ if sound && self.any("volume loudness level") && self.any("what how tell give show") => Some((Cmd::VolumeSay, V)),
            _ => None,
        }
    }

    fn alarms(&self) -> Found {
        const V: &str = "alarm alarms timer timers reminder reminders remind wake up set create make new add put start need turn off cancel delete remove \
            clear disable rid unset stop no longer what which when how many show list check tell see know there next upcoming active scheduled am pm oclock \
            morning evening afternoon night noon midnight tonight today tomorrow monday tuesday wednesday thursday friday saturday sunday half quarter past \
            hour hours minute minutes second seconds from time times clock called named every each daily week weeks after before left much ring go goes going by \
            long until removed reset forget snooze silence silenced read review confirm status report provide did wakeup alert alerts days weekday weekdays";
        if !self.any(ALARM) {
            return None;
        }
        let at = words::clock(&self.w);
        // "When does my alarm go off" is a question, "turn off my alarm" is not.
        let rings = self.any("goes going go went") && self.any("off");
        let first = |set: &str| self.w.iter().position(|x| set.split(' ').any(|y| y == x)).unwrap_or(usize::MAX);
        let ending = first("cancel delete remove removed clear disable rid unset reset forget stop snooze silence silenced").min(if rings { usize::MAX } else { first("off") });
        // "Remove the alarm that is set for eight": the first verb counts.
        if ending < first("set create make add without") || self.seqs(&["no longer", "turn off", "switch off"]) {
            return Some((Cmd::CancelAlarms(at), V));
        }
        let question = self.w.first().is_some_and(|x| "what which when how is are did do".split(' ').any(|y| y == x));
        let asking = question || self.any("what which show list many check see any left when tell know read review confirm status report provide did") && !self.seqs(&["remind me", "wake me"])
            || !self.any("need want") && self.only(&["alarm", "alarms", "timer", "timers", "reminders", "next alarm", "active alarms", "upcoming alarms", "scheduled alarms"]);
        if asking {
            return Some((Cmd::ListAlarms, V));
        }
        let note = words::note(&self.w);
        if self.any("timer timers") || self.seqs(&["in", "from now"]) || at.is_none() {
            if let Some(seconds) = words::duration(&self.w) {
                return Some((Cmd::Timer { seconds, note }, V));
            }
        }
        if at.is_none() && (self.any("set create make new add put need start turn") || self.any("wake remind alert wakeup")) {
            return Some((Cmd::AlarmWhen(note), V));
        }
        let at = at?;
        Some((Cmd::Alarm { at, note }, V))
    }

    fn screen(&self) -> Found {
        const V: &str = "read out loud aloud window screen dialog page website selection selected text marked highlighted clipboard copied what says say \
            focus focused cursor where tell";
        let read = self.any("read say says tell") || self.seq("what does");
        if self.any("clipboard") || (read && self.any("copied")) {
            return Some((Cmd::ReadClipboard, V));
        }
        if read && self.any("selection selected marked highlighted") {
            return Some((Cmd::ReadSelection, V));
        }
        if self.any("focus focused cursor") && self.any("what where which") {
            return Some((Cmd::Focus, V));
        }
        if (read && self.any("window dialog website webpage")) || (read && self.any("screen page") && !self.any("book camera")) || self.seqs(&["what is on my screen", "what is on the screen"]) {
            return Some((Cmd::ReadWindow, V));
        }
        None
    }

    fn eyes(&self) -> Found {
        const V: &str = "take picture photo selfie shot photograph camera";
        if self.any("picture photo selfie photograph") && (self.any("take shoot make save click snap") || self.only(&["picture", "photo", "selfie", "photograph"])) || self.only(&["shot", "take shot"]) {
            return Some((Cmd::Photo, V));
        }
        let question = self.w.join(" ");
        if self.after(&["read"]).is_some_and(|r| !r.contains("news") && !r.contains("mail") && !r.contains("book")) && (self.only(&["read", "read out", "read loud", "read out loud", "read aloud"]) || self.any("label letter sign text paper menu package packet box bottle can recipe receipt display card envelope")) {
            return Some((Cmd::ReadPicture, V));
        }
        if self.seqs(&["what does it say", "what does this say", "what does that say", "what is written", "what does the label say", "what does the sign say"]) {
            return Some((Cmd::ReadPicture, V));
        }
        if self.only(&["look", "describe", "take look", "have look", "look around", "describe room", "what see", "what do see", "see"]) || self.seqs(&["what do you see", "what can you see", "in front of me", "around me", "look at this", "what are you seeing", "describe this", "describe the", "describe what", "what is in the picture"]) {
            return Some((Cmd::Look(String::new()), V));
        }
        if self.only(&["what", "what thing", "what object"]) && self.seqs(&["what is this", "what is that", "what is it", "what thing"]) {
            return Some((Cmd::Look("What is this?".into()), V));
        }
        if self.seqs(&["do you see", "can you see", "is there a", "is there an", "is there any", "are there any"]) && self.any("see picture front room table floor hand") || self.seqs(&["what color", "what colour", "which color", "which colour"]) && self.any("this that it") || self.after(&["look for", "find my", "look at"]).is_some() || self.seq("in the picture") {
            return Some((Cmd::Look(question), V));
        }
        None
    }

    fn programs(&self) -> Found {
        const V: &str = "what which windows window programs program apps app applications open running list show switch tell minimise minimize maximise \
            maximize desktop slow slowing computer laptop pc using memory processor busy busiest why most hide much taking eating";
        if self.seqs(&["show desktop", "show the desktop", "show my desktop", "go to desktop", "go to the desktop", "minimise everything", "minimize everything", "minimise all", "minimize all"]) {
            return Some((Cmd::Desktop, V));
        }
        if self.any("minimise minimize") {
            return Some((Cmd::Minimise, V));
        }
        if self.any("maximise maximize") {
            return Some((Cmd::Maximise, V));
        }
        if (self.any("slow slowing") && self.any("computer laptop pc")) || (self.any("using taking eating") && self.any("memory processor cpu")) || self.any("busiest") {
            return Some((Cmd::Busy, V));
        }
        if self.any("what which list show") && ((self.any("open running") && (self.any("windows window programs program apps app applications") || self.only(&["what open", "what running"]))) || self.only(&["list windows", "list programs", "list apps", "show windows", "which windows"])) {
            return Some((Cmd::Windows, V));
        }
        if let Some(name) = self.after(&["switch to", "go to", "change to", "bring up", "go back to"]) {
            return Some((Cmd::SwitchTo(words::name(&name)), V));
        }
        if let Some(name) = self.after(&["close", "exit", "quit"]) {
            let name = words::name(&name);
            let here = ["window", "this", "it", "that", "program", "app", "this window", "current window", ""].contains(&name.as_str());
            return Some((Cmd::Close(if here { String::new() } else { name }), V));
        }
        if self.only(&["close", "close window", "close program", "close app"]) {
            return Some((Cmd::Close(String::new()), V));
        }
        let name = self.after(&["open", "launch", "start", "run"])?;
        Some((Cmd::Open(words::name(&name)), V))
    }

    fn keys(&self) -> Found {
        const V: &str = "copy paste cut undo redo select save scroll up down page next previous field line new press hit push key keys enter return tab escape \
            space backspace delete arrow left right home end control ctrl alt shift windows";
        let fixed = [
            ("ctrl+c", ["copy", "copy text", "copy selection"].as_slice()),
            ("ctrl+v", &["paste", "paste text"]),
            ("ctrl+x", &["cut", "cut text"]),
            ("ctrl+z", &["undo"]),
            ("ctrl+y", &["redo"]),
            ("ctrl+a", &["select", "select text", "mark", "mark text"]),
            ("ctrl+s", &["save", "save file", "save document"]),
            ("pagedown", &["scroll down", "scroll", "page down", "next page"]),
            ("pageup", &["scroll up", "page up", "previous page"]),
            ("tab", &["next field", "next button", "next element"]),
            ("shift+tab", &["previous field", "previous button", "previous element"]),
            ("enter", &["new line", "enter"]),
            ("alt+left", &["go back", "back"]),
        ];
        for (keys, forms) in fixed {
            let all = forms[0] != "select" || self.any("all everything");
            if all && self.only(forms) {
                return Some((Cmd::Keys(keys.into()), V));
            }
        }
        let said = self.after(&["press", "hit", "push"])?;
        Some((Cmd::Keys(words::keys(&said)?), V))
    }

    fn media(&self) -> Found {
        const V: &str = "play pause resume continue stop next skip previous last song songs track music video player playback playing again forward back podcast audiobook";
        let thing = self.any("song songs track music video player playback playing podcast audiobook");
        if self.only(&["next", "skip", "next one", "skip one"]) || (thing && self.any("next skip")) {
            return Some((Cmd::Next, V));
        }
        if thing && self.any("previous last") && self.any("play go skip previous back") {
            return Some((Cmd::Previous, V));
        }
        if self.only(&["play", "pause", "resume", "continue", "play music", "pause music", "resume music", "continue playing", "stop music", "stop playing", "stop song", "stop playing music", "pause song", "play song", "pause playback", "resume playing", "resume playback", "continue music", "play pause", "pause video", "play video", "resume song", "pause podcast", "resume podcast", "resume audiobook", "pause audiobook"]) {
            return Some((Cmd::PlayPause, V));
        }
        None
    }

    fn clock(&self) -> Found {
        const T: &str = "what time clock current tell give show say hour present know exact local update check much late how";
        const D: &str = "what which date day today month year week weekday current tell give show say know calendar present exact check";
        if self.any("time") && self.any("date day") && self.beyond("time date day today what tell give show say know current").is_empty() {
            return Some((Cmd::DateTime, T));
        }
        if self.any("time clock hour") || self.seqs(&["how late"]) {
            let ends = self.w.first().is_some_and(|x| x == "time") || self.w.last().is_some_and(|x| x == "time");
            let ask = self.any("what tell give show current say know present check update exact") || self.only(&["clock", "how late"]) || (ends && self.content().len() <= 3);
            return ask.then_some((Cmd::Time, T));
        }
        if self.any("date day weekday") || self.seqs(&["what month", "which month", "what year", "which year", "what is today"]) {
            let ask = self.any("what which tell give show current say know present check") || self.only(&["date", "day", "today date", "date today"]);
            return ask.then_some((Cmd::Date, D));
        }
        None
    }

    fn system(&self) -> Found {
        const V: &str = "battery charge charging charged power much left how full level percent status what tell show computer laptop pc screen lock sleep \
            standby hibernate put go where location address position city current plugged";
        if self.any("battery") || self.seqs(&["is it charging", "am i charging", "plugged in"]) {
            return Some((Cmd::Battery, V));
        }
        if self.any("lock") && self.any("computer laptop pc screen") {
            return Some((Cmd::Lock, V));
        }
        if self.any("sleep standby hibernate") && self.any("computer laptop pc") {
            return Some((Cmd::Sleep, V));
        }
        if self.seq("where am i") || (self.any("location address position") && (self.any("my current") || self.only(&["location", "address", "position"]))) {
            return Some((Cmd::Location, V));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(text: &str, cmd: Cmd) {
        assert_eq!(understand(text).map(|u| u.cmd), Some(cmd), "{text}");
    }

    #[test]
    fn everyday_commands() {
        is("What time is it?", Cmd::Time);
        is("Sensation, what's the time", Cmd::Time);
        is("Tell me today's date.", Cmd::Date);
        is("Turn the volume up, please.", Cmd::VolumeBy(10));
        is("volume to fifty percent", Cmd::VolumeTo(50));
        is("Lower the volume by 20%", Cmd::VolumeBy(-20));
        is("I can't hear you.", Cmd::VolumeBy(10));
        is("it's too loud", Cmd::VolumeBy(-10));
        is("Mute the speakers", Cmd::Mute(None));
        is("mute for twenty minutes", Cmd::Mute(Some(1200)));
        is("Unmute", Cmd::Unmute);
        is("Open the calculator", Cmd::Open("calculator".into()));
        is("Close this window", Cmd::Close("".into()));
        is("switch to Firefox", Cmd::SwitchTo("firefox".into()));
        is("What windows are open?", Cmd::Windows);
        is("Type Hello Anna, how are you?", Cmd::Type("Hello Anna, how are you?".into()));
        is("press control c", Cmd::Keys("ctrl+c".into()));
        is("Read the window", Cmd::ReadWindow);
        is("What do you see?", Cmd::Look("".into()));
        is("Read the label", Cmd::ReadPicture);
        is("take a picture", Cmd::Photo);
        is("how much battery do I have left", Cmd::Battery);
        is("speak faster", Cmd::VoiceFaster);
        is("stop", Cmd::Stop);
        is("stop sensation", Cmd::Quit);
        is("of eight am alarm", Cmd::CancelAlarms(Some(Clock { hour: 8, minute: 0, pm: Some(false), day: None })));
        assert!(complete("set a timer for ten minutes") && complete("wake me up at seven am") && complete("open firefox"));
        assert!(!complete("wake me up at seven") && !complete("set an alarm for") && !complete("close") && !complete("open the"));
        is("next song", Cmd::Next);
    }

    #[test]
    fn small_hearing_errors() {
        is("Cut down to volume.", Cmd::VolumeBy(-10));
        is("Turn of sound", Cmd::Mute(None));
        is("PDA Reduce volume", Cmd::VolumeBy(-10));
    }

    #[test]
    fn risky_commands_need_the_whole_sentence() {
        is("Shut down the computer", Cmd::ShutDown);
        is("Please turn off my laptop.", Cmd::ShutDown);
        is("restart the computer", Cmd::Restart);
        is("End program Firefox", Cmd::EndProgram("firefox".into()));
        for harmless in ["shut down the plug", "power off", "turn off my alarms", "turn it off", "restart the audiobook", "get news on the government shutdown", "please restart and remove all the entries", "shut down the sound", "turn off the computer game sound"] {
            assert!(!understand(harmless).is_some_and(|u| u.cmd.risky()), "{harmless}");
        }
    }

    #[test]
    fn alarms() {
        let at = |hour, pm| Clock { hour, minute: 0, pm: Some(pm), day: None };
        is("wake me up at seven am", Cmd::Alarm { at: at(7, false), note: "".into() });
        is("remind me to take my medicine at eight pm", Cmd::Alarm { at: at(8, true), note: "take my medicine".into() });
        is("set a timer for ten minutes", Cmd::Timer { seconds: 600, note: "".into() });
        is("set an alarm", Cmd::AlarmWhen("".into()));
        is("I need an alarm", Cmd::AlarmWhen("".into()));
        is("when does my alarm go off", Cmd::ListAlarms);
        is("what alarms do I have set", Cmd::ListAlarms);
        is("turn off my alarms", Cmd::CancelAlarms(None));
        is("remove the alarm that is set for eight pm", Cmd::CancelAlarms(Some(at(8, true))));
        assert!(!understand("silent mode until my alarm goes off").is_some_and(|u| matches!(u.cmd, Cmd::CancelAlarms(_))));
    }

    #[test]
    fn a_confirmation_is_more_than_yes() {
        assert!(confirms("Confirm shut down.", &Cmd::ShutDown));
        assert!(confirms("confirm, shut down the computer", &Cmd::ShutDown));
        assert!(confirms("confirm end firefox", &Cmd::EndProgram("firefox".into())));
        for no in ["yes", "yes please", "confirm", "shut down", "confirm restart", "I can't confirm that"] {
            assert!(!confirms(no, &Cmd::ShutDown), "{no}");
        }
    }

    #[test]
    fn honest_about_what_is_left_over() {
        let u = understand("what time is it in Austin").unwrap();
        assert_eq!((u.cmd, u.extra), (Cmd::Time, vec!["austin".to_string()]));
        for other in ["turn up the heating", "what is the weather like", "order a pizza", "turn on the lights", "who won the match"] {
            assert_eq!(understand(other), None, "{other}");
        }
    }
}
