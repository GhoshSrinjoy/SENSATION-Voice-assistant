//! Linux. Uses the usual small tools of the system instead of linking to every desktop there is.
//! If one is missing, the answer says which one to install.

use super::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// Ending one of these would take the desktop, the sound or the user's screen reader away.
const PROTECTED: [&str; 19] = [
    "systemd", "init", "xorg", "xwayland", "gnome-shell", "kwin_x11", "kwin_wayland", "plasmashell", "mutter", "gdm", "sddm", "lightdm", "pipewire", "wireplumber", "pulseaudio", "orca",
    "speech-dispatcher", "dbus-daemon", "sshd",
];

/// Runs a tool and returns what it prints.
fn run(tool: &str, args: &[&str]) -> Done<String> {
    match Command::new(tool).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(_) => Err(format!("{tool} reports a problem.")),
        Err(_) => Err(format!("The program {tool} is missing. Please install it.")),
    }
}

/// The first of several ways that works. The message is the one of the first way.
fn either(ways: &[(&str, &[&str])]) -> Done<String> {
    let mut first = None;
    for (tool, args) in ways {
        match run(tool, args) {
            Ok(s) => return Ok(s),
            Err(e) => _ = first.get_or_insert(e),
        }
    }
    Err(first.unwrap_or_default())
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// A helper program that ends together with this one, even after a crash.
pub fn start_helper(c: &mut Command) -> std::io::Result<Child> {
    use std::os::unix::process::CommandExt;
    #[cfg(target_os = "linux")]
    // Only sets a flag of the new process before its program starts.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    c.spawn()
}

/// There is no common way for this on Linux desktops yet. The wake word always works.
pub fn hotkey(_keys: &str, _pressed: impl Fn() + Send + 'static) {}

pub struct Real;

impl Real {
    pub fn new() -> Self {
        Real
    }
}

fn may_end(name: &str) -> Done {
    if PROTECTED.contains(&name) || ours(name) { Err(format!("I don't end {name}, because the computer or your screen reader needs it.")) } else { Ok(()) }
}

/// Every process with its name, processor time in ticks and memory in pages.
fn running() -> HashMap<u32, (String, u64, u64)> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return HashMap::new() };
    dir.flatten().filter_map(|d| {
        let pid: u32 = d.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(d.path().join("stat")).ok()?;
        // The name is in brackets and may itself contain brackets and spaces.
        let (open, close) = (stat.find('(')?, stat.rfind(')')?);
        let f: Vec<&str> = stat[close + 1..].split_whitespace().collect();
        let ticks = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
        Some((pid, (stat[open + 1..close].to_lowercase(), ticks, f.get(21)?.parse().ok()?)))
    }).collect()
}

/// "ctrl+shift+s" with the names that xdotool and wtype expect.
fn key_names(keys: &str) -> Vec<String> {
    keys.split('+').map(|k| match k {
        "enter" => "Return".into(),
        "escape" => "Escape".into(),
        "tab" => "Tab".into(),
        "space" => "space".into(),
        "backspace" => "BackSpace".into(),
        "delete" => "Delete".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "Prior".into(),
        "pagedown" => "Next".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "win" => "super".into(),
        f if f.len() > 1 && f.starts_with('f') && f[1..].parse::<u8>().is_ok() => f.to_uppercase(),
        k => k.into(),
    }).collect()
}

/// Name and start command of a program from its `.desktop` file.
fn desktop_entry(text: &str) -> Option<(String, String)> {
    let main = text.split("\n[").next()?;
    let get = |key: &str| main.lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=')).map(str::trim);
    if get("Type") != Some("Application") || get("NoDisplay") == Some("true") || get("Hidden") == Some("true") {
        return None;
    }
    Some((get("Name")?.into(), get("Exec")?.into()))
}

/// The words of a start command, without the placeholders for files.
fn command_words(exec: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            '\\' if quoted => word.extend(chars.next()),
            '%' => _ = chars.next().filter(|c| *c == '%').map(|c| word.push(c)),
            ' ' if !quoted => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

/// "Volume: 0.45 [MUTED]" from wpctl or "... 45% ..." from pactl and amixer.
fn percent(text: &str) -> Option<u32> {
    if let Some(v) = text.strip_prefix("Volume: ").filter(|t| !t.contains('%')) {
        return v.split_whitespace().next()?.parse::<f32>().ok().map(|v| (v * 100.0).round() as u32);
    }
    let end = text.find('%')?;
    let digits: String = text[..end].chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    digits.chars().rev().collect::<String>().parse().ok()
}

/// Sound streams of other programs: number and name. Screen readers are left out.
fn streams(list: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for l in list.lines() {
        if let Some(n) = l.split_once('#').filter(|_| !l.starts_with([' ', '\t'])) {
            out.push((n.1.trim().into(), String::new()));
        } else if let (Some(name), Some(last)) = (l.trim().strip_prefix("application.process.binary = "), out.last_mut()) {
            last.1 = name.trim_matches('"').to_lowercase();
        }
    }
    out.retain(|s| !["orca", "speech-dispatcher"].iter().any(|p| s.1.starts_with(p)) && !ours(&s.1));
    out
}

impl Computer for Real {
    fn programs(&mut self) -> Vec<(String, String)> {
        let home = std::env::var("HOME").unwrap_or_default();
        let dirs = [
            format!("{home}/.local/share/applications"), "/usr/local/share/applications".into(), "/usr/share/applications".into(), "/var/lib/flatpak/exports/share/applications".into(),
            format!("{home}/.local/share/flatpak/exports/share/applications"), "/var/lib/snapd/desktop/applications".into(),
        ];
        let mut all: Vec<(String, String)> = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|d| d.flatten()).filter(|f| f.path().extension().is_some_and(|e| e == "desktop"))
            .filter_map(|f| desktop_entry(&std::fs::read_to_string(f.path()).ok()?)).collect();
        all.sort();
        all.dedup_by(|a, b| a.0 == b.0);
        all
    }

    fn open(&mut self, target: &str) -> Done {
        let w = command_words(target);
        let (program, args) = w.split_first().ok_or("This program has no start command.")?;
        // Its own process group: it must survive when this program ends.
        std::os::unix::process::CommandExt::process_group(&mut Command::new(program), 0).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
            .map(|_| ()).map_err(|e| format!("It does not start: {e}"))
    }

    fn windows(&mut self) -> Vec<Window> {
        let front = run("xdotool", &["getactivewindow"]).ok().and_then(|s| s.trim().parse::<isize>().ok()).unwrap_or(0);
        let mut all: Vec<Window> = run("wmctrl", &["-lpx"]).unwrap_or_default().lines().filter_map(|l| {
            let mut f = l.split_whitespace();
            let id = isize::from_str_radix(f.next()?.trim_start_matches("0x"), 16).ok()?;
            let desktop = f.next()?;
            let (_pid, class, _host) = (f.next()?, f.next()?, f.next()?);
            let title = f.collect::<Vec<_>>().join(" ");
            (desktop != "-1").then(|| Window { id, title, program: class.rsplit('.').next().unwrap_or(class).to_lowercase() })
        }).collect();
        all.sort_by_key(|w| w.id != front);
        all
    }

    fn close(&mut self, w: &Window) -> Done {
        run("wmctrl", &["-i", "-c", &format!("0x{:x}", w.id)]).map(|_| ())
    }

    fn bring_to_front(&mut self, w: &Window) -> Done {
        run("wmctrl", &["-i", "-a", &format!("0x{:x}", w.id)]).map(|_| ())
    }

    fn minimise(&mut self, w: &Window) -> Done {
        run("xdotool", &["windowminimize", &w.id.to_string()]).map(|_| ())
    }

    fn maximise(&mut self, w: &Window) -> Done {
        run("wmctrl", &["-i", "-r", &format!("0x{:x}", w.id), "-b", "add,maximized_vert,maximized_horz"]).map(|_| ())
    }

    fn processes(&mut self) -> Vec<Process> {
        let before = running();
        let pause = Duration::from_millis(400);
        std::thread::sleep(pause);
        let ticks = 100.0 * pause.as_secs_f32() * std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let mut sum: HashMap<String, (f32, u64)> = HashMap::new();
        for (pid, (name, time, pages)) in running() {
            let used = time.saturating_sub(before.get(&pid).map_or(time, |b| b.1));
            let s = sum.entry(name).or_default();
            s.0 += 100.0 * used as f32 / ticks;
            s.1 += pages * 4 / 1024;
        }
        sum.into_iter().map(|(name, (cpu_percent, memory_mb))| Process { name, memory_mb, cpu_percent }).collect()
    }

    fn end(&mut self, name: &str) -> Done<usize> {
        may_end(name)?;
        let pids: Vec<String> = running().into_iter().filter(|(_, p)| p.0 == name).map(|(pid, _)| pid.to_string()).collect();
        if pids.is_empty() {
            return Err(format!("{name} is not running."));
        }
        run("kill", &pids.iter().map(|p| p.as_str()).collect::<Vec<_>>()).map(|_| pids.len()).map_err(|_| format!("{name} could not be ended."))
    }

    fn volume(&mut self) -> Done<u32> {
        let s = either(&[("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]), ("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]), ("amixer", &["get", "Master"])])?;
        percent(&s).ok_or("The volume cannot be read.".into())
    }

    fn set_volume(&mut self, percent: u32) -> Done {
        let p = format!("{percent}%");
        either(&[("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &p]), ("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &p]), ("amixer", &["set", "Master", &p])]).map(|_| ())
    }

    fn mute_others(&mut self, mute: bool) -> Done {
        for (n, _) in streams(&run("pactl", &["list", "sink-inputs"])?) {
            run("pactl", &["set-sink-input-mute", &n, if mute { "1" } else { "0" }])?;
        }
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Done {
        if wayland() { run("wtype", &["--", text]) } else { run("xdotool", &["type", "--clearmodifiers", "--delay", "6", "--", text]) }.map(|_| ())
    }

    fn press(&mut self, keys: &str) -> Done {
        let k = key_names(keys);
        if !wayland() {
            return run("xdotool", &["key", "--clearmodifiers", &k.join("+")]).map(|_| ());
        }
        let (last, held) = k.split_last().ok_or("No key was named.")?;
        let mut args: Vec<&str> = held.iter().flat_map(|m| ["-M", if m == "super" { "logo" } else { m }]).collect();
        args.extend(["-k", last]);
        run("wtype", &args).map(|_| ())
    }

    fn media(&mut self, what: Media) -> Done {
        run("playerctl", &[match what { Media::PlayPause => "play-pause", Media::Next => "next", Media::Previous => "previous" }]).map(|_| ()).map_err(|e| if e.contains("missing") { e } else { "Nothing is playing.".into() })
    }

    fn window_text(&mut self) -> Done<String> {
        Err("On Linux I cannot read windows yet. The screen reader Orca can.".into())
    }

    fn focus_text(&mut self) -> Done<String> {
        Err("On Linux I cannot read the focus yet. The screen reader Orca can.".into())
    }

    fn clipboard(&mut self) -> Done<String> {
        if wayland() { run("wl-paste", &["-n"]) } else { either(&[("xclip", &["-o", "-selection", "clipboard"]), ("xsel", &["-ob"])]) }
    }

    fn battery(&mut self) -> Option<(u32, bool)> {
        let dir: PathBuf = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|d| d.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT")))?;
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
        Some((read("capacity").trim().parse().ok()?, ["Charging", "Full"].contains(&read("status").trim())))
    }

    fn power(&mut self, what: Power) -> Done {
        let user = std::env::var("USER").unwrap_or_default();
        match what {
            Power::Lock => run("loginctl", &["lock-session"]),
            Power::Sleep => run("systemctl", &["suspend"]),
            Power::ShutDown => run("systemctl", &["poweroff"]),
            Power::Restart => run("systemctl", &["reboot"]),
            Power::SignOut => run("loginctl", &["terminate-user", &user]),
        }.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only asks the check. The system shortens the names of processes to 15 letters.
    #[test]
    fn protected_programs_are_never_ended() {
        assert!(PROTECTED.iter().chain(&["sensation", "sensation-assis"]).all(|p| may_end(p).is_err()));
        assert!(may_end("firefox").is_ok());
    }

    #[test]
    fn desktop_files() {
        let t = "[Desktop Entry]\nType=Application\nName=Firefox\nName[de]=Feuerfuchs\nExec=firefox %u\n\n[Desktop Action new]\nName=New Window\nExec=firefox --new-window";
        assert_eq!(desktop_entry(t), Some(("Firefox".into(), "firefox %u".into())));
        assert_eq!(desktop_entry("[Desktop Entry]\nType=Application\nNoDisplay=true\nName=X\nExec=x"), None);
        assert_eq!(command_words("env A=1 \"/opt/My App/run\" --file %F"), ["env", "A=1", "/opt/My App/run", "--file"]);
    }

    #[test]
    fn outputs_of_the_tools() {
        assert_eq!(percent("Volume: 0.45\n"), Some(45));
        assert_eq!(percent("Volume: front-left: 29491 /  45% / -20.81 dB"), Some(45));
        assert_eq!(percent("  Front Left: Playback 40 [62%] [on]"), Some(62));
        let list = "Sink Input #12\n\tVolume: 100%\n\t\tapplication.process.binary = \"firefox\"\nSink Input #13\n\t\tapplication.process.binary = \"orca\"\nSink Input #14\n\t\tapplication.process.binary = \"sensation-assistant\"\n";
        assert_eq!(streams(list), [("12".to_string(), "firefox".to_string())]);
        assert_eq!(key_names("ctrl+shift+f5"), ["ctrl", "shift", "F5"]);
    }
}
