//! Runs the two models of the camera itself: the one that measures distances and the one that knows names. So a phone needs
//! nothing but this engine and the library of ONNX Runtime, which is opened when the program runs.
//!
//! The Python package does the same with the runtime that Python brings along, and both give the same numbers.

use crate::navigator::Navigator;
use crate::vision::detect::{Finder, MEAN, SPREAD, distance_size};
use crate::vision::prepare::{Picture, Prepare};
use crate::vision::sight::View;
use crate::vision::tracking::Detection;
use ort::ep::{self, ExecutionProviderDispatch};
use ort::logging::LogLevel;
use ort::session::Session;
use ort::value::TensorRef;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// What went wrong, in words for a log. Somebody who walks hears a sentence of the navigator instead.
pub type Answer<T> = Result<T, String>;

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// What a model runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Works everywhere, and every other way is compared with it.
    Processor,
    /// The same processor with other arithmetic, which is faster on some phones.
    Xnnpack,
    /// The chips of an Android phone, through Android.
    Nnapi,
    /// The chips of an iPhone or a Mac.
    CoreMl,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Processor, Way::Xnnpack, Way::Nnapi, Way::CoreMl];

    /// The name in a file of settings.
    pub fn name(self) -> &'static str {
        match self {
            Way::Processor => "cpu",
            Way::Xnnpack => "xnnpack",
            Way::Nnapi => "nnapi",
            Way::CoreMl => "coreml",
        }
    }

    pub fn named(name: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.name() == name)
    }

    fn provider(self) -> Option<ExecutionProviderDispatch> {
        let provider = match self {
            Way::Processor => return None,
            Way::Xnnpack => ep::XNNPACK::default().build(),
            Way::Nnapi => ep::NNAPI::default().build(),
            Way::CoreMl => ep::CoreML::default().with_model_format(ep::coreml::ModelFormat::MLProgram).build(),
        };
        // Otherwise the model would run on the processor and nobody would know.
        Some(provider.error_on_failure())
    }
}

/// The opened library. All models of a program share one.
#[derive(Clone)]
pub struct Runtime(ort::environment::Environment);

impl Runtime {
    /// `library` is the file of ONNX Runtime 1.17 or newer, or only its name if the system knows where it is.
    pub fn open(library: impl AsRef<Path>) -> Answer<Runtime> {
        Ok(Runtime(ort::init_from(library).map_err(words)?.with_telemetry(false).build().map_err(words)?))
    }

    /// Opens a model. `sizes` fixes the named sizes in it, because most chips want to know them before. With 0 threads the
    /// runtime decides.
    fn model(&self, file: &Path, way: Way, threads: usize, sizes: &[(&str, usize)]) -> Answer<Session> {
        let open = || -> ort::Result<Session> {
            // Waiting in a loop for the next picture would cost battery and heat.
            let mut b = Session::builder(&self.0)?.with_log_level(LogLevel::Fatal)?.with_intra_op_spinning(false)?;
            if threads > 0 {
                b = b.with_intra_threads(threads)?;
            }
            for (name, size) in sizes {
                b = b.with_dimension_override(name, *size as i64)?;
            }
            if let Some(p) = way.provider() {
                b = b.with_execution_providers([p])?;
            }
            b.commit_from_file(file)
        };
        open().map_err(words)
    }
}

const FORM: &str = "The picture is too small or has a wrong form";

/// Finds things in one picture after the other.
pub struct Detector {
    session: Session,
    finder: Finder,
    prepare: Prepare,
    size: usize,
    input: Vec<f32>,
}

impl Detector {
    /// `names` are the classes of the model in the order of its numbers, see `labels`. `size` is what it works with: a
    /// multiple of 32. `minimum` is how sure it has to be.
    pub fn open<S: AsRef<str>>(runtime: &Runtime, file: &Path, names: &[S], way: Way, size: usize, threads: usize, minimum: f32) -> Answer<Detector> {
        if !size.is_multiple_of(32) || !(128..=1280).contains(&size) {
            return Err("The size must be a multiple of 32 from 128 to 1280".into());
        }
        let session = runtime.model(file, way, threads, &[("batch_size", 1), ("num_channels", 3), ("height", size), ("width", size)])?;
        let names = names.iter().map(|n| n.as_ref().into()).collect();
        Ok(Detector { session, finder: Finder::new(names, minimum, &[]), prepare: Prepare::default(), size, input: vec![0.0; 3 * size * size] })
    }

    pub fn names(&self) -> &[String] {
        &self.finder.names
    }

    /// No boxes mean that nothing was recognized. It never means that the way is free.
    pub fn find(&mut self, picture: Picture) -> Answer<Vec<Detection>> {
        if !self.prepare.picture(picture, self.size, self.size, [0.0; 3], [1.0; 3], &mut self.input) {
            return Err(FORM.into());
        }
        let input = TensorRef::from_array_view(([1, 3, self.size, self.size], &self.input[..])).map_err(words)?;
        let out = self.session.run(ort::inputs!["pixel_values" => input]).map_err(words)?;
        let part = |name: &str| out.get(name).ok_or("The detector has other outputs.")?.try_extract_tensor::<f32>().map_err(words);
        let ((form, logits), (corners, boxes)) = (part("logits")?, part("pred_boxes")?);
        let kinds = self.finder.names.len();
        if form.len() != 3 || form[2] != kinds as i64 || corners.last() != Some(&4) || boxes.len() / 4 != logits.len() / kinds.max(1) {
            return Err(format!("The detector answers with {form:?} and {corners:?}, but it has {kinds} names."));
        }
        Ok(self.finder.find(logits, boxes))
    }
}

/// Measures how far away every point of a picture is. The unit is not reliable, because one camera cannot know it. `Look`
/// finds the street in the numbers, and with it the unit.
pub struct Distances {
    runtime: Runtime,
    file: PathBuf,
    way: Way,
    threads: usize,
    session: Option<Session>,
    prepare: Prepare,
    /// Height and width of what the model works with now.
    form: (usize, usize),
    input: Vec<f32>,
    metres: Vec<f32>,
}

impl Distances {
    /// The model is opened with the first picture, because it is prepared for the form of the pictures.
    pub fn new(runtime: &Runtime, file: &Path, way: Way, threads: usize) -> Distances {
        Distances {
            runtime: runtime.clone(),
            file: file.into(),
            way,
            threads,
            session: None,
            prepare: Prepare::default(),
            form: (0, 0),
            input: vec![],
            metres: vec![],
        }
    }

    /// The distances line after line, with the width and the height of them.
    pub fn measure(&mut self, picture: Picture) -> Answer<(&[f32], usize, usize)> {
        if picture.width == 0 || picture.height == 0 {
            return Err(FORM.into());
        }
        let form @ (high, wide) = distance_size(picture.width, picture.height);
        if self.form != form || self.session.is_none() {
            self.session = None; // two of them would need twice the memory
            self.session = Some(self.runtime.model(&self.file, self.way, self.threads, &[("batch_size", 1), ("height", high), ("width", wide)])?);
            self.form = form;
            self.input = vec![0.0; 3 * high * wide];
        }
        let Some(session) = &mut self.session else { return Err(FORM.into()) };
        if !self.prepare.picture(picture, wide, high, MEAN, SPREAD, &mut self.input) {
            return Err(FORM.into());
        }
        let input = TensorRef::from_array_view(([1, 3, high, wide], &self.input[..])).map_err(words)?;
        let out = session.run(ort::inputs!["pixel_values" => input]).map_err(words)?;
        let (_, metres) = out.get("depth").ok_or("The model for distances has other outputs.")?.try_extract_tensor::<f32>().map_err(words)?;
        if metres.len() != high * wide {
            return Err(format!("The model for distances gives {} numbers for {high} times {wide} points.", metres.len()));
        }
        self.metres.clear();
        self.metres.extend_from_slice(metres);
        Ok((&self.metres, wide, high))
    }
}

/// Both models together: takes one picture after the other for a navigator.
pub struct Eyes {
    pub detector: Detector,
    /// Without distances things only get names, and nobody is warned.
    pub distances: Option<Distances>,
}

impl Eyes {
    /// Looks at the picture from the time `captured`, and the navigator says what is worth it. Returns the level of that
    /// sentence. `clock` gives milliseconds like `captured`. The navigator is locked for moments only, so questions and
    /// positions do not have to wait for the models.
    pub fn look(&mut self, navigator: &Mutex<Navigator>, picture: Picture, captured: u64, clock: impl Fn() -> u64) -> Answer<u32> {
        let nav = || navigator.lock().unwrap_or_else(PoisonError::into_inner);
        const NONE: &str = "The navigator has no camera.";
        nav().picture(clock());
        let view = View::of(picture.pixels, picture.width, picture.height, picture.stride, picture.channels).ok_or(FORM)?;
        let time = nav().look().ok_or(NONE)?.begin(captured, picture.width, picture.height);
        if let Some(time) = time {
            if let Some(d) = &mut self.distances {
                let (metres, wide, high) = d.measure(picture)?;
                if !nav().look().ok_or(NONE)?.distances(time, metres, wide, high) {
                    return Err("The distances are too few, or not newer than the last ones".into());
                }
            }
            // Not every picture gets names, because distances matter more.
            let wanted = nav().look().ok_or(NONE)?.wants_names(time);
            if wanted {
                let begin = clock();
                let found = self.detector.find(picture)?;
                nav().look().ok_or(NONE)?.names(time, begin as f64, clock() as f64, &found);
            }
            nav().look().ok_or(NONE)?.update(clock());
        }
        Ok(nav().looked(captured, view.blind(), clock()))
    }
}
