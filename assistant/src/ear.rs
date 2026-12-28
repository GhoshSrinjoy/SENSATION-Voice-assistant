//! The part that always listens. It costs next to nothing: in silence only the loudness is looked at,
//! with sound a small speech detector and a wake word model of 5 MB run on one core.
//!
//! No thread and no microphone in here. Sound goes in piece by piece, events come out, so that
//! recordings can be used for testing exactly like a live microphone.

use sherpa_onnx::*;
use std::collections::VecDeque;
use std::path::Path;

pub const RATE: usize = 16000;
/// One piece of sound: 32 ms, the size the speech detector wants.
pub const PIECE: usize = 512;

const WAKE: &str = "▁SE N S ATION @wake";
const STOP: &str = "▁ST O P @stop";

const fn ms(n: u64) -> u64 {
    n * RATE as u64 / 1000
}
/// After this pause the command may be complete and is recognised already.
const PAUSE: u64 = ms(240);
/// After this pause it is over in any case. Complete commands do not wait that long.
const END: u64 = ms(900);
/// How long to wait for a command after the wake word.
const PATIENCE: u64 = ms(6000);
const LONGEST: u64 = ms(25000);
/// Whoever calls says the word at once or after a short "hey". Whoever talks about a sensation says it later.
const CALL: u64 = ms(700);
const MEMORY: usize = RATE * 30;

#[derive(Debug)]
pub enum Event {
    /// The wake word was said. `called`: at the start of a sentence and not somewhere in the middle.
    /// `sound` begins with the word itself.
    Wake { called: bool, sound: Vec<f32> },
    /// A first pause. This is everything since the wake word, ready to be recognised.
    Pause(Vec<f32>),
    /// The pause got longer: the last `Pause` was the whole command.
    End,
    /// The wake word was said, then nothing.
    Silence,
    /// "Stop" while the program was speaking.
    Stop,
}

enum State {
    Idle,
    /// Collecting a command that began at this sample. `spoken`: something came after the wake word.
    Command { from: u64, since: u64, spoken: bool, sent: bool },
}

pub struct Ear {
    vad: VoiceActivityDetector,
    spotter: KeywordSpotter,
    wake: OnlineStream,
    /// Samples given to the wake word model since its last reset. Its times count from there.
    fed: u64,
    stop: OnlineStream,
    past: VecDeque<f32>,
    /// Number of samples heard so far.
    now: u64,
    voice_from: u64,
    voice_until: u64,
    in_voice: bool,
    noise: f32,
    awake_until: u64,
    state: State,
}

impl Ear {
    pub fn new(models: &Path) -> Result<Self, String> {
        let file = |f: &str| Some(models.join(f).to_string_lossy().into_owned());
        let mut v = VadModelConfig { sample_rate: RATE as i32, num_threads: 1, ..Default::default() };
        v.silero_vad = SileroVadModelConfig { model: file("vad.onnx"), threshold: 0.5, min_silence_duration: 0.1, min_speech_duration: 0.1, window_size: PIECE as i32, max_speech_duration: 60.0 };
        let mut k = KeywordSpotterConfig { keywords_score: 1.0, keywords_threshold: 0.25, max_active_paths: 4, num_trailing_blanks: 1, keywords_buf: Some(WAKE.into()), ..Default::default() };
        k.model_config.transducer = OnlineTransducerModelConfig { encoder: file("wake/encoder.onnx"), decoder: file("wake/decoder.onnx"), joiner: file("wake/joiner.onnx") };
        k.model_config.tokens = file("wake/tokens.txt");
        k.model_config.num_threads = 1;
        let vad = VoiceActivityDetector::create(&v, 30.0).ok_or("The speech detector (vad.onnx) does not load.")?;
        let spotter = KeywordSpotter::create(&k).ok_or("The wake word model does not load.")?;
        let wake = spotter.create_stream();
        let stop = spotter.create_stream_with_keywords(STOP);
        Ok(Ear { vad, spotter, wake, fed: 0, stop, past: VecDeque::with_capacity(MEMORY + PIECE), now: 0, voice_from: 0, voice_until: 0, in_voice: false, noise: 0.01, awake_until: 0, state: State::Idle })
    }

    /// Listen for a command without the wake word: after a key press or a question of the program.
    pub fn listen(&mut self) {
        self.state = State::Command { from: self.now, since: self.now, spoken: false, sent: false };
    }

    /// Back to waiting for the wake word.
    pub fn rest(&mut self) {
        self.state = State::Idle;
    }

    /// Milliseconds since the last voice.
    pub fn quiet(&self) -> u64 {
        (self.now - self.voice_until) * 1000 / RATE as u64
    }

    pub fn listening(&self) -> bool {
        matches!(self.state, State::Command { .. })
    }

    fn since(&self, from: u64) -> Vec<f32> {
        let n = ((self.now - from.min(self.now)) as usize).min(self.past.len());
        self.past.range(self.past.len() - n..).copied().collect()
    }

    /// Takes one piece of sound. `speaking`: the program itself is talking right now.
    pub fn hear(&mut self, piece: &[f32], speaking: bool, out: &mut Vec<Event>) {
        self.past.extend(piece);
        let over = self.past.len().saturating_sub(MEMORY);
        self.past.drain(..over);
        self.now += piece.len() as u64;

        let loud = (piece.iter().map(|x| x * x).sum::<f32>() / piece.len().max(1) as f32).sqrt();
        // The background level falls at once and rises slowly.
        self.noise = if loud < self.noise { loud.max(1e-5) } else { (self.noise * 1.004).min(0.02) };
        let was_asleep = self.now > self.awake_until;
        if loud > self.noise * 1.8 && loud > 0.0005 {
            self.awake_until = self.now + ms(1000);
        }
        if self.now > self.awake_until && !self.listening() {
            return; // Silence. Nothing else runs.
        }
        if was_asleep && !self.listening() {
            // Woken by a sound: catch up on the last moments, so that the start of the word is not lost.
            let before = self.since(self.now.saturating_sub(ms(300) + piece.len() as u64));
            self.spotter.reset(&self.wake);
            self.fed = 0;
            let n = before.len() - piece.len().min(before.len());
            self.feed(&before[..n], self.now - piece.len() as u64, speaking, out);
        }
        self.feed(piece, self.now, speaking, out);
        self.end_of_command(out);
    }

    /// `end` is the time at which this sound ends.
    fn feed(&mut self, sound: &[f32], end: u64, speaking: bool, out: &mut Vec<Event>) {
        self.vad.accept_waveform(sound);
        while !self.vad.is_empty() {
            self.vad.pop(); // Only the state is used, not the collected pieces.
        }
        let voice = self.vad.detected();
        if voice {
            if !self.in_voice && self.now > self.voice_until + ms(300) {
                self.voice_from = self.now.saturating_sub(ms(200));
            }
            self.voice_until = self.now;
        }
        self.in_voice = voice;

        self.fed += sound.len() as u64;
        if let Some(at) = self.spotted(&self.wake, sound) {
            let word = end.saturating_sub(self.fed.saturating_sub(at));
            self.fed = 0;
            // A little of what came before: "a strange sensation" is not a call.
            let from = word.saturating_sub(ms(700)).max(self.voice_from.min(word.saturating_sub(ms(150))));
            self.state = State::Command { from, since: self.now, spoken: false, sent: false };
            out.push(Event::Wake { called: word.saturating_sub(self.voice_from) < CALL, sound: self.since(from) });
        } else if speaking && self.spotted(&self.stop, sound).is_some() {
            out.push(Event::Stop);
        }
    }

    /// Where the word began, in samples since the last reset of the stream.
    fn spotted(&self, stream: &OnlineStream, sound: &[f32]) -> Option<u64> {
        stream.accept_waveform(RATE as i32, sound);
        let mut hit = None;
        while self.spotter.is_ready(stream) {
            self.spotter.decode(stream);
            if let Some(r) = self.spotter.get_result(stream).filter(|r| !r.keyword.is_empty()) {
                self.spotter.reset(stream);
                hit = Some((r.timestamps.first().copied().unwrap_or(0.0) * RATE as f32) as u64);
            }
        }
        hit
    }

    fn end_of_command(&mut self, out: &mut Vec<Event>) {
        let quiet = self.now - self.voice_until;
        let (now, voice, until) = (self.now, self.in_voice, self.voice_until);
        let State::Command { from, since, spoken, sent } = &mut self.state else { return };
        if voice && until > *since + ms(100) {
            *spoken = true;
            *sent = false;
        }
        let from = *from;
        if !*sent && quiet >= PAUSE && until > from {
            // Also after the bare wake word: whoever says it in one breath is served without a second pause.
            *sent = true;
            let sound = self.since(from);
            out.push(Event::Pause(sound));
        } else if (*spoken && quiet >= END) || now - from > LONGEST {
            self.state = State::Idle;
            out.push(Event::End);
        } else if !*spoken && now - *since > PATIENCE {
            self.state = State::Idle;
            out.push(Event::Silence);
        }
    }
}

/// Splits what was said at the wake word: words before it and words after it.
pub fn at_name(text: &str) -> Option<(&str, &str)> {
    let mut at = 0;
    for (i, w) in text.split_whitespace().enumerate().take(8) {
        let start = at + text[at..].find(w).unwrap_or(0);
        at = start + w.len();
        let plain: String = w.to_lowercase().chars().filter(|c| c.is_alphabetic()).collect();
        if crate::act::alike(&plain, "sensation") > 0.6 || (i < 3 && ["station", "sation"].contains(&plain.as_str())) {
            return Some((text[..start].trim(), text[at..].trim_start_matches(|c: char| !c.is_alphanumeric())));
        }
    }
    None
}

/// "Hey Sensation" is a call, "a strange sensation" is not.
pub fn greeting(before: &str) -> bool {
    before.to_lowercase().split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).all(|w| ["hey", "hi", "hello", "ok", "okay", "oh", "um", "uh", "so", "please", "yo", "well", "and", "now"].contains(&w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_and_other_sentences() {
        assert_eq!(at_name("Sensation, what time is it?"), Some(("", "what time is it?")));
        assert_eq!(at_name("Hey sensations open Firefox"), Some(("Hey", "open Firefox")));
        assert_eq!(at_name("Sensation."), Some(("", "")));
        assert_eq!(at_name("what time is it?"), None);
        assert_eq!(at_name("The sensation was new to him"), Some(("The", "was new to him")));
        assert!(greeting("Hey,") && greeting("") && !greeting("The") && !greeting("a strange"));
    }
}
