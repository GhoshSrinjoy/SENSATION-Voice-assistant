//! The voice. Sentences are turned into sound one by one, a little ahead of what is being played, so that the
//! first word comes at once even for long texts. `hush` silences it within one sound buffer.

pub mod letters;
pub mod text;

use letters::Table;
use sherpa_onnx::*;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Sound that waits to be played. Shared by the voice, the short signals and the loudspeaker.
#[derive(Default)]
pub struct Queue {
    pub sound: Mutex<VecDeque<f32>>,
    /// Rises with every `hush`. Sentences that were ordered before are thrown away.
    turn: AtomicU32,
}

impl Queue {
    pub fn hush(&self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        self.sound.lock().unwrap().clear();
    }

    pub fn is_empty(&self) -> bool {
        self.sound.lock().unwrap().is_empty()
    }
}

pub struct Voice {
    model: OfflineTts,
    reader: text::Reader,
    pub speed: f32,
    /// Rate of the loudspeaker.
    rate: u32,
    /// Short sentences that came before, for example "Volume 60". They play without any delay.
    known: HashMap<(String, u32), Arc<Vec<f32>>>,
    known_samples: usize,
}

/// Seconds of silence after a sentence.
const BREATH: f32 = 0.12;

impl Voice {
    pub fn new(models: &Path, threads: i32) -> Result<Self, String> {
        let d = models.join("voice");
        let file = |f: &str| Some(d.join(f).to_string_lossy().into_owned());
        let read = |f: &str| std::fs::read_to_string(d.join(f)).map_err(|e| format!("The voice is incomplete: {f}: {e}"));
        let list = Table::new(read("list.txt")?, " || ");
        let rules = match std::fs::read_to_string(d.join("rules.txt")) {
            Ok(r) => r,
            // Once after the installation: learn from the list how unknown words are pronounced.
            Err(_) => {
                let r = letters::learn(list.rows());
                let _ = std::fs::write(d.join("rules.txt"), &r);
                r
            }
        };
        let mut k = OfflineTtsConfig { max_num_sentences: 1, ..Default::default() };
        k.model.vits = OfflineTtsVitsModelConfig { model: file("model.onnx"), tokens: file("tokens.txt"), noise_scale: 0.5, noise_scale_w: 0.6, length_scale: 1.0, ..Default::default() };
        k.model.num_threads = threads;
        let model = OfflineTts::create(&k).ok_or("The voice does not load.")?;
        let rate = model.sample_rate() as u32;
        Ok(Voice { model, rate, reader: text::Reader { list, rules: Table::new(rules, "\t") }, speed: 1.0, known: HashMap::new(), known_samples: 0 })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.known.clear();
        self.known_samples = 0;
    }

    /// The sound of one sentence.
    pub fn sound(&mut self, sentence: &str) -> Arc<Vec<f32>> {
        let key = (sentence.to_string(), (self.speed * 100.0) as u32);
        if let Some(s) = self.known.get(&key) {
            return s.clone();
        }
        let phonemes = self.reader.sounds(sentence);
        let k = GenerationConfig { speed: self.speed, silence_scale: 0.2, phoneme_codepoints: Some(vec![phonemes.chars().map(|c| c as i32).collect()]), ..Default::default() };
        let made = self.model.generate_with_config("", &k, None::<fn(&[f32], f32) -> bool>);
        let mut sound = made.map(|a| a.samples().to_vec()).unwrap_or_default();
        trim(&mut sound);
        let mut sound = crate::sound::convert(sound, self.model.sample_rate() as u32, self.rate);
        sound.extend(std::iter::repeat_n(0.0, (self.rate() as f32 * BREATH / self.speed.max(1.0)) as usize));
        let sound = Arc::new(sound);
        if sentence.len() <= 60 {
            if self.known_samples > 20_000_000 {
                self.known.clear();
                self.known_samples = 0;
            }
            self.known_samples += sound.len();
            self.known.insert(key, sound.clone());
        }
        sound
    }
}

/// The model puts silence around every sentence. Waiting for it would only cost time.
fn trim(sound: &mut Vec<f32>) {
    let loud = |x: &f32| x.abs() > 0.003;
    let end = sound.iter().rposition(loud).map_or(0, |i| (i + 400).min(sound.len()));
    sound.truncate(end);
    let start = sound.iter().position(loud).unwrap_or(0).saturating_sub(100);
    sound.drain(..start);
}

/// Short signals instead of words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Listening,
    Nothing,
    Bell,
    Working,
}

pub fn tone(t: Tone, rate: u32) -> Vec<f32> {
    // Pitch in hertz, length in milliseconds.
    let notes: &[(f32, u32)] = match t {
        Tone::Listening => &[(660.0, 45), (990.0, 60)],
        Tone::Nothing => &[(495.0, 60), (330.0, 80)],
        Tone::Bell => &[(880.0, 160), (0.0, 60), (880.0, 160), (0.0, 60), (1175.0, 260), (0.0, 150)],
        Tone::Working => &[(440.0, 25)],
    };
    let mut out = vec![];
    for (pitch, length) in notes {
        let n = (rate * length / 1000) as usize;
        let edge = (rate as f32 * 0.008).max(1.0);
        out.extend((0..n).map(|i| {
            let fade = (i as f32 / edge).min((n - i) as f32 / edge).min(1.0);
            (i as f32 * pitch * std::f32::consts::TAU / rate as f32).sin() * 0.18 * fade
        }));
    }
    out
}

pub enum Order {
    Say(String),
    Speed(f32),
    /// The loudspeaker was changed.
    Rate(u32),
    Tone(Tone),
}

/// The voice on its own thread.
pub struct Speaker {
    pub queue: Arc<Queue>,
    orders: mpsc::Sender<(u32, Order)>,
    /// Sentences that are ordered but not yet in the queue.
    open: Arc<AtomicU32>,
}

impl Speaker {
    pub fn start(mut voice: Voice, queue: Arc<Queue>) -> Self {
        let open = Arc::new(AtomicU32::new(0));
        let (orders, inbox) = mpsc::channel::<(u32, Order)>();
        let (q, o) = (queue.clone(), open.clone());
        std::thread::Builder::new().name("voice".into()).spawn(move || {
            for (turn, order) in inbox {
                let valid = |q: &Queue| q.turn.load(Ordering::SeqCst) == turn;
                match order {
                    Order::Speed(s) => voice.speed = s,
                    Order::Rate(r) => voice.set_rate(r),
                    Order::Tone(t) if valid(&q) => q.sound.lock().unwrap().extend(tone(t, voice.rate())),
                    Order::Say(text) if valid(&q) => {
                        for s in text::sentences(&text) {
                            let sound = voice.sound(&s);
                            // Not much ahead: after "stop" the work would be wasted.
                            while valid(&q) && q.sound.lock().unwrap().len() > voice.rate() as usize * 6 {
                                std::thread::sleep(std::time::Duration::from_millis(50));
                            }
                            let mut line = q.sound.lock().unwrap();
                            if !valid(&q) {
                                break;
                            }
                            line.extend(sound.iter());
                        }
                    }
                    _ => {}
                }
                o.fetch_sub(1, Ordering::SeqCst);
            }
        }).expect("a thread for the voice");
        Speaker { queue, orders, open }
    }

    pub fn order(&self, order: Order) {
        self.open.fetch_add(1, Ordering::SeqCst);
        let _ = self.orders.send((self.queue.turn.load(Ordering::SeqCst), order));
    }

    pub fn hush(&self) {
        self.queue.hush();
    }

    pub fn speaking(&self) -> bool {
        self.open.load(Ordering::SeqCst) > 0 || !self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_around_a_sentence_is_cut() {
        let mut s = vec![0.0; 5000];
        s.extend([0.5; 1000]);
        s.extend([0.0; 9000]);
        trim(&mut s);
        assert_eq!(s.len(), 100 + 1000 + 399);
    }

    #[test]
    fn tones_start_and_end_softly() {
        for t in [Tone::Listening, Tone::Nothing, Tone::Bell, Tone::Working] {
            let s = tone(t, 22050);
            assert!(s[0].abs() < 0.01 && s.last().unwrap().abs() < 0.03 && s.iter().all(|x| x.abs() <= 0.18), "{t:?}");
        }
    }
}
