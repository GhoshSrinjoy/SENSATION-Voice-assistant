//! Everything that touches the computer goes through `Computer`. There is one real version per
//! system and one that only writes down what it would do. Tests and practice mode use the latter.

#[cfg(windows)]
pub mod win;
#[cfg(not(windows))]
pub mod unix;
#[cfg(not(windows))]
pub use unix::{Real, hotkey, start_helper};
#[cfg(windows)]
pub use win::{Real, hotkey, start_helper};

pub type Done<T = ()> = Result<T, String>;

/// This program and the others of the package. The assistant must not end or silence itself.
fn ours(name: &str) -> bool {
    name.starts_with("sensation")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub id: isize,
    pub title: String,
    pub program: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub name: String,
    pub memory_mb: u64,
    pub cpu_percent: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Media {
    PlayPause,
    Next,
    Previous,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Power {
    Lock,
    Sleep,
    ShutDown,
    Restart,
    SignOut,
}

pub trait Computer: Send {
    /// Programs that can be opened, with their spoken names.
    fn programs(&mut self) -> Vec<(String, String)>;
    fn open(&mut self, target: &str) -> Done;
    /// Open windows, the one in front first.
    fn windows(&mut self) -> Vec<Window>;
    /// Asks the window to close, so that the program can still offer to save.
    fn close(&mut self, window: &Window) -> Done;
    fn bring_to_front(&mut self, window: &Window) -> Done;
    fn minimise(&mut self, window: &Window) -> Done;
    fn maximise(&mut self, window: &Window) -> Done;
    fn processes(&mut self) -> Vec<Process>;
    /// Ends every process with exactly this name. Returns how many there were.
    fn end(&mut self, name: &str) -> Done<usize>;
    fn volume(&mut self) -> Done<u32>;
    fn set_volume(&mut self, percent: u32) -> Done;
    /// Silences other programs, never this one and never a screen reader.
    fn mute_others(&mut self, mute: bool) -> Done;
    fn type_text(&mut self, text: &str) -> Done;
    /// Keys such as "ctrl+shift+s".
    fn press(&mut self, keys: &str) -> Done;
    fn media(&mut self, what: Media) -> Done;
    /// Text of the window in front, as a screen reader would get it.
    fn window_text(&mut self) -> Done<String>;
    fn focus_text(&mut self) -> Done<String>;
    fn clipboard(&mut self) -> Done<String>;
    /// Percent, and whether it is charging. None without a battery.
    fn battery(&mut self) -> Option<(u32, bool)>;
    fn power(&mut self, what: Power) -> Done;
}

/// Stands between the conversation and the computer. In practice mode (`on`) nothing is carried out: questions
/// that change nothing go to the real computer, the rest is only written down. Tests run without a real one.
pub struct Practice {
    pub on: bool,
    pub log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    real: Option<Box<dyn Computer>>,
    level: u32,
}

impl Practice {
    pub fn new(real: Option<Box<dyn Computer>>) -> Self {
        Practice { on: real.is_none(), real, log: Default::default(), level: 50 }
    }

    /// Without a real computer everything stays practice, whatever `on` says.
    fn act<T>(&mut self, what: String, instead: T, f: impl FnOnce(&mut dyn Computer) -> Done<T>) -> Done<T> {
        match &mut self.real {
            Some(r) if !self.on => f(r.as_mut()),
            _ => {
                self.log.lock().unwrap().push(what);
                Ok(instead)
            }
        }
    }
}

impl Computer for Practice {
    fn programs(&mut self) -> Vec<(String, String)> {
        match &mut self.real {
            Some(r) => r.programs(),
            None => ["Calculator", "Firefox", "Notepad", "Visual Studio Code"].iter().map(|n| (n.to_string(), n.to_string())).collect(),
        }
    }
    fn open(&mut self, target: &str) -> Done {
        self.act(format!("open {target}"), (), |r| r.open(target))
    }
    fn windows(&mut self) -> Vec<Window> {
        match &mut self.real {
            Some(r) => r.windows(),
            None => [("Inbox", "firefox"), ("Letter to Anna", "notepad")].iter().zip(1..).map(|((t, p), id)| Window { id, title: t.to_string(), program: p.to_string() }).collect(),
        }
    }
    fn close(&mut self, w: &Window) -> Done {
        self.act(format!("close {}", w.program), (), |r| r.close(w))
    }
    fn bring_to_front(&mut self, w: &Window) -> Done {
        self.act(format!("switch to {}", w.program), (), |r| r.bring_to_front(w))
    }
    fn minimise(&mut self, w: &Window) -> Done {
        self.act(format!("minimise {}", w.program), (), |r| r.minimise(w))
    }
    fn maximise(&mut self, w: &Window) -> Done {
        self.act(format!("maximise {}", w.program), (), |r| r.maximise(w))
    }
    fn processes(&mut self) -> Vec<Process> {
        match &mut self.real {
            Some(r) => r.processes(),
            None => vec![Process { name: "firefox".into(), memory_mb: 2400, cpu_percent: 31.0 }, Process { name: "notepad".into(), memory_mb: 40, cpu_percent: 0.0 }],
        }
    }
    fn end(&mut self, name: &str) -> Done<usize> {
        self.act(format!("end {name}"), 1, |r| r.end(name))
    }
    fn volume(&mut self) -> Done<u32> {
        match &mut self.real {
            Some(r) if !self.on => r.volume(),
            _ => Ok(self.level),
        }
    }
    fn set_volume(&mut self, percent: u32) -> Done {
        self.level = percent;
        self.act(format!("volume {percent}"), (), |r| r.set_volume(percent))
    }
    fn mute_others(&mut self, mute: bool) -> Done {
        self.act(if mute { "mute others" } else { "unmute others" }.into(), (), |r| r.mute_others(mute))
    }
    fn type_text(&mut self, text: &str) -> Done {
        self.act(format!("type {text}"), (), |r| r.type_text(text))
    }
    fn press(&mut self, keys: &str) -> Done {
        self.act(format!("press {keys}"), (), |r| r.press(keys))
    }
    fn media(&mut self, what: Media) -> Done {
        self.act(format!("media {what:?}"), (), |r| r.media(what))
    }
    fn window_text(&mut self) -> Done<String> {
        self.real.as_mut().map_or(Ok("Letter to Anna. Dear Anna, thank you for the parcel.".into()), |r| r.window_text())
    }
    fn focus_text(&mut self) -> Done<String> {
        self.real.as_mut().map_or(Ok("Save, button".into()), |r| r.focus_text())
    }
    fn clipboard(&mut self) -> Done<String> {
        // Private content stays out of tests and practice.
        self.act("read the clipboard".into(), "copied text".into(), |r| r.clipboard())
    }
    fn battery(&mut self) -> Option<(u32, bool)> {
        self.real.as_mut().map_or(Some((64, false)), |r| r.battery())
    }
    fn power(&mut self, what: Power) -> Done {
        self.act(format!("power {what:?}"), (), |r| r.power(what))
    }
}

/// How alike two names sound, from 0 to 1. Spoken names come with small errors: "fire fox", "no pad".
pub fn alike(a: &str, b: &str) -> f32 {
    let key = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<Vec<char>>();
    let (a, b) = (key(a), key(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = if x == y { 0 } else { 1 };
            let new = (last + cost).min(row[j] + 1).min(row[j + 1] + 1);
            last = row[j + 1];
            row[j + 1] = new;
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// The best match for a spoken name. Whole words count more than similar letters.
pub fn find<'a, T>(said: &str, all: &'a [T], names: impl Fn(&T) -> Vec<String>) -> Option<&'a T> {
    let said = said.to_lowercase();
    let mut best: Option<(f32, &T)> = None;
    for x in all {
        let score = names(x).iter().map(|n| {
            let n = n.to_lowercase();
            let whole = n.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
            let words = said.split(' ').filter(|w| w.len() > 2).collect::<Vec<_>>();
            let every = !words.is_empty() && words.iter().all(|w| whole.contains(w));
            let base = alike(&said, &n);
            if every { 0.8 + base * 0.2 } else { base }
        }).fold(0.0, f32::max);
        if score > best.as_ref().map_or(0.72, |b| b.0) {
            best = Some((score, x));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_names() {
        let all = ["Calculator", "Firefox", "Notepad", "Visual Studio Code", "Microsoft Edge", "Settings"].map(String::from);
        let f = |s: &str| find(s, &all, |n| vec![n.clone()]).map(|x| x.as_str());
        assert_eq!(f("fire fox"), Some("Firefox"));
        assert_eq!(f("note pad"), Some("Notepad"));
        assert_eq!(f("edge"), Some("Microsoft Edge"));
        assert_eq!(f("visual studio"), Some("Visual Studio Code"));
        assert_eq!(f("calculater"), Some("Calculator"));
        assert_eq!(f("vacuum cleaner"), None);
        assert_eq!(f("coffee machine"), None);
    }
}
