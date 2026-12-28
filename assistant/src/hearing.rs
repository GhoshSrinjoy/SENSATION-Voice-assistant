//! From sound to words. Two recognisers share the work: a quick one follows along while you speak, a careful
//! one looks at the whole recording again, but only if the quick one did not give a clear command.

use crate::ear::RATE;
use sherpa_onnx::*;
use std::path::{Path, PathBuf};

/// Silence that the quick model needs behind the last word before it shows it. Fed at once, not waited for.
const TAIL: usize = RATE * 3 / 2;

/// Follows along while somebody speaks.
pub struct Quick {
    model: OnlineRecognizer,
    stream: OnlineStream,
}

/// Listens to the whole recording again.
pub struct Careful(OfflineRecognizer);

/// The first file in a folder whose name starts and ends like this.
pub fn file(folder: &Path, start: &str, end: &str) -> Option<String> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().map(|f| f.path()).collect();
    all.sort();
    all.into_iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(start) && n.ends_with(end))).map(|p| p.to_string_lossy().into_owned())
}

impl Quick {
    pub fn new(models: &Path, threads: i32) -> Result<Self, String> {
        let d = models.join("quick");
        let mut k = OnlineRecognizerConfig { decoding_method: Some("greedy_search".into()), max_active_paths: 4, ..Default::default() };
        k.model_config.transducer = OnlineTransducerModelConfig { encoder: file(&d, "encoder", ".onnx"), decoder: file(&d, "decoder", ".onnx"), joiner: file(&d, "joiner", ".onnx") };
        k.model_config.tokens = file(&d, "tokens", ".txt");
        k.model_config.num_threads = threads;
        let model = OnlineRecognizer::create(&k).ok_or("The quick speech recognition does not load.")?;
        let stream = model.create_stream();
        Ok(Quick { model, stream })
    }

    pub fn start(&mut self) {
        self.stream = self.model.create_stream();
    }

    pub fn follow(&mut self, sound: &[f32]) {
        self.stream.accept_waveform(RATE as i32, sound);
        while self.model.is_ready(&self.stream) {
            self.model.decode(&self.stream);
        }
    }

    /// The words so far. If somebody goes on speaking afterwards, the added silence does no harm.
    pub fn words(&mut self) -> String {
        self.follow(&[0.0; TAIL]);
        self.model.get_result(&self.stream).map(|r| r.text).unwrap_or_default()
    }
}

impl Careful {
    /// Without this model everything still works, only with more misunderstandings.
    pub fn new(models: &Path, threads: i32) -> Option<Self> {
        let d = models.join("careful");
        let mut k = OfflineRecognizerConfig { decoding_method: Some("greedy_search".into()), max_active_paths: 4, ..Default::default() };
        k.model_config.transducer = OfflineTransducerModelConfig { encoder: Some(file(&d, "encoder", ".onnx")?), decoder: file(&d, "decoder", ".onnx"), joiner: file(&d, "joiner", ".onnx") };
        k.model_config.tokens = file(&d, "tokens", ".txt");
        k.model_config.model_type = Some("nemo_transducer".into());
        k.model_config.num_threads = threads;
        OfflineRecognizer::create(&k).map(Careful)
    }

    pub fn words(&self, sound: &[f32]) -> String {
        let s = self.0.create_stream();
        s.accept_waveform(RATE as i32, sound);
        self.0.decode(&s);
        s.get_result().map(|r| r.text).unwrap_or_default()
    }
}
