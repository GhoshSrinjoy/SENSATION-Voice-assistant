//! Puts listening, recognition and conversation together. Everything slow (the careful recogniser, the
//! camera, the voice) is handed out as a job and comes back later, so that "stop" always gets through.

use crate::ear::{Ear, Event, at_name, greeting};
use crate::hearing::Quick;
use crate::talk::{Clear, Out, Talk};
use chrono::NaiveDateTime;

#[derive(Debug)]
pub enum Act {
    Out(Out),
    /// For the careful recogniser. Its words come back through `careful()` with the same number.
    Careful(u32, Vec<f32>),
    /// Short sounds instead of words: "I am listening" and "nothing heard".
    Listening,
    Nothing,
}

/// Milliseconds of silence after a command that has everything it needs.
const COMPLETE: u64 = 450;

/// The sentence that is being said right now.
struct Sentence {
    text: String,
    clear: Clear,
    careful: Option<String>,
    over: bool,
}

pub struct Assistant {
    ear: Ear,
    quick: Quick,
    pub talk: Talk,
    has_careful: bool,
    sentence: Option<Sentence>,
    /// Counts sentences. Answers of the careful recogniser to older ones are thrown away.
    number: u32,
    called: bool,
    events: Vec<Event>,
    /// The words that were acted on, and whether the careful recogniser was needed. For tests.
    pub heard: Vec<(String, bool)>,
}

impl Assistant {
    pub fn new(ear: Ear, quick: Quick, has_careful: bool, talk: Talk) -> Self {
        Assistant { ear, quick, talk, has_careful, sentence: None, number: 0, called: false, events: vec![], heard: vec![] }
    }

    /// Listen without the wake word: after a question, or while the talk key is pressed.
    pub fn listen(&mut self) {
        self.ear.listen();
        self.begin(true, &[]);
    }

    fn begin(&mut self, called: bool, sound: &[f32]) {
        self.number += 1;
        self.called = called;
        self.sentence = None;
        self.quick.start();
        self.quick.follow(sound);
    }

    /// Takes one piece of sound from the microphone. `speaking`: the assistant itself is talking.
    pub fn hear(&mut self, piece: &[f32], speaking: bool, now: NaiveDateTime) -> Vec<Act> {
        let mut acts = vec![];
        if self.ear.listening() {
            self.quick.follow(piece);
        }
        let mut events = std::mem::take(&mut self.events);
        self.ear.hear(piece, speaking || self.talk.ringing(), &mut events);
        for e in events.drain(..) {
            match e {
                Event::Wake { called, sound } => {
                    if called {
                        acts.push(Act::Out(Out::Hush));
                    }
                    self.begin(called, &sound);
                }
                Event::Pause(sound) => self.pause(sound, now, &mut acts),
                Event::End => {
                    if let Some(s) = &mut self.sentence {
                        s.over = true;
                    }
                    self.decide(now, &mut acts);
                }
                Event::Silence => {
                    let out = self.talk.silence();
                    if out.is_empty() && self.called {
                        acts.push(Act::Nothing);
                    }
                    acts.extend(out.into_iter().map(Act::Out));
                }
                Event::Stop => acts.extend(self.talk.heard("stop", now).into_iter().map(Act::Out)),
            }
        }
        self.events = events;
        // A complete command does not need the long pause at the end.
        if self.ear.listening() && self.ear.quiet() >= COMPLETE && self.sentence.as_ref().is_some_and(|s| !s.over) {
            self.over_early(now, &mut acts);
        }
        acts
    }

    fn over_early(&mut self, now: NaiveDateTime, acts: &mut Vec<Act>) {
        let Some(s) = &self.sentence else { return };
        let complete = match (s.clear, &s.careful) {
            (Clear::AtEnd, _) => crate::intent::complete(&s.text),
            (Clear::No, Some(c)) => crate::intent::complete(c),
            _ => false,
        };
        if complete {
            self.ear.rest();
            self.sentence.as_mut().unwrap().over = true;
            self.decide(now, acts);
        }
    }

    /// The command without the wake word. Words in front of it show that it was not a call.
    fn command(&mut self, words: &str) -> (String, bool) {
        match at_name(words) {
            Some((before, after)) => {
                self.called &= greeting(before);
                (after.to_string(), true)
            }
            None => (words.trim().to_string(), false),
        }
    }

    fn pause(&mut self, sound: Vec<f32>, now: NaiveDateTime, acts: &mut Vec<Act>) {
        let all = self.quick.words();
        let (text, named) = self.command(&all);
        let first = self.sentence.is_none();
        let clear = if text.is_empty() { Clear::No } else { self.talk.clear(&text) };
        let named = text.is_empty() && named;
        self.sentence = Some(Sentence { text, clear, careful: None, over: false });
        self.number += 1;
        match clear {
            Clear::Now => {
                self.ear.rest();
                self.decide(now, acts);
            }
            // Only the name so far: a short sound says that the command can come.
            _ if named && first => {
                if self.called {
                    acts.push(Act::Listening);
                }
            }
            Clear::No if self.has_careful => acts.push(Act::Careful(self.number, sound)),
            _ => {}
        }
    }

    pub fn careful(&mut self, number: u32, words: &str, now: NaiveDateTime) -> Vec<Act> {
        let mut acts = vec![];
        if number == self.number {
            let (text, _) = self.command(words);
            if let Some(s) = &mut self.sentence {
                s.careful = Some(text);
            }
            self.decide(now, &mut acts);
        }
        acts
    }

    /// Acts as soon as it is certain what was said and that nothing more will come.
    fn decide(&mut self, now: NaiveDateTime, acts: &mut Vec<Act>) {
        let Some(s) = &self.sentence else { return };
        let careful = s.careful.is_some() && s.clear == Clear::No;
        let text = match (s.clear, &s.careful) {
            (Clear::Now, _) => s.text.clone(),
            (Clear::AtEnd, _) if s.over => s.text.clone(),
            (Clear::No, Some(c)) if s.over => c.clone(),
            (Clear::No, None) if s.over && !self.has_careful => s.text.clone(),
            _ => return,
        };
        self.sentence = None;
        // The word came up in a conversation. Then only a clear, harmless command counts, and nothing else is said.
        if !self.called && crate::intent::understand(&text).is_none_or(|u| u.cmd.risky() || !u.extra.is_empty() || u.known < 2) {
            acts.push(Act::Nothing);
            return;
        }
        if self.heard.len() < 100 {
            self.heard.push((text.clone(), careful));
        }
        acts.extend(self.talk.heard(&text, now).into_iter().map(Act::Out));
    }

    pub fn tick(&mut self, now: NaiveDateTime) -> Vec<Act> {
        self.talk.tick(now).into_iter().map(Act::Out).collect()
    }
}
