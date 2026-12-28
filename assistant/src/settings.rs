//! Where everything lives and the few settings there are. The file is plain text, one `name = value` per
//! line, so that a screen reader can read it and any editor can change it.

use std::path::PathBuf;

/// `SENSATION_HOME`, or a folder `sensation-data` next to the program (for a USB stick), or the usual place.
pub fn home() -> PathBuf {
    if let Some(p) = std::env::var_os("SENSATION_HOME") {
        return p.into();
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("sensation-data"))).filter(|p| p.is_dir()) {
        return p;
    }
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from);
    if cfg!(windows) { var("LOCALAPPDATA").unwrap_or_default().join("Sensation") } else { var("XDG_DATA_HOME").unwrap_or_else(|| var("HOME").unwrap_or_default().join(".local/share")).join("sensation") }
}

/// Photos go where people look for pictures.
pub fn photos() -> PathBuf {
    let user = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    user.join("Pictures").join("Sensation")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub voice_speed: f32,
    pub twelve_hours: bool,
    pub internet: bool,
    pub camera: u32,
    pub key: String,
    pub threads: i32,
    pub keep_eye_minutes: u64,
}

impl Default for Settings {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        // More than four threads hardly help these small models and would slow down other programs.
        Settings { voice_speed: 1.0, twelve_hours: true, internet: false, camera: 0, key: "ctrl+alt+space".into(), threads: cores.clamp(1, 4) as i32, keep_eye_minutes: 5 }
    }
}

impl Settings {
    pub fn read(text: &str) -> Self {
        let mut s = Settings::default();
        for (name, value) in text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('=')) {
            let v = value.split('#').next().unwrap_or("").trim().to_lowercase();
            let on = ["on", "yes", "true", "1"].contains(&v.as_str());
            match name.trim() {
                "voice_speed" => s.voice_speed = v.parse().unwrap_or(s.voice_speed).clamp(0.6, 3.0),
                "clock" => s.twelve_hours = v != "24",
                "internet" => s.internet = on,
                "camera" => s.camera = v.parse().unwrap_or(s.camera),
                "key" => s.key = v,
                "threads" => s.threads = v.parse().unwrap_or(s.threads).clamp(1, 16),
                "keep_picture_model_minutes" => s.keep_eye_minutes = v.parse().unwrap_or(s.keep_eye_minutes),
                _ => {}
            }
        }
        s
    }

    pub fn text(&self) -> String {
        format!(
            "# Settings of Sensation. Changes count after the next start.\n\n\
             # How fast to talk, from 0.6 to 3. You can also say: talk faster.\nvoice_speed = {:.2}\n\
             # 12 or 24 hours.\nclock = {}\n\
             # Only the question \"where am I\" needs the internet. Off means: never.\ninternet = {}\n\
             # Number of the camera, starting with 0.\ncamera = {}\n\
             # This key makes me listen without the wake word (Windows). Empty means none.\nkey = {}\n\
             # Processor cores for speech and pictures.\nthreads = {}\n\
             # The picture model needs about 1 gigabyte. After so many minutes without a question the memory is free again.\nkeep_picture_model_minutes = {}\n",
            self.voice_speed, if self.twelve_hours { 12 } else { 24 }, if self.internet { "on" } else { "off" }, self.camera, self.key, self.threads, self.keep_eye_minutes,
        )
    }

    pub fn load() -> Self {
        let path = home().join("settings.txt");
        match std::fs::read_to_string(&path) {
            Ok(t) => Self::read(&t),
            Err(_) => {
                let s = Self::default();
                s.save();
                s
            }
        }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(home());
        let _ = std::fs::write(home().join("settings.txt"), self.text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_settings_can_be_read() {
        let s = Settings { voice_speed: 1.5, twelve_hours: false, internet: true, camera: 2, key: "f9".into(), threads: 2, keep_eye_minutes: 1 };
        assert_eq!(Settings::read(&s.text()), s);
        assert_eq!(Settings::read("voice_speed = 99\nnonsense\ncamera = x"), Settings { voice_speed: 3.0, ..Settings::default() });
    }
}
