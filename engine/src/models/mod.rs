//! Runs the two models of the camera itself: the one that measures distances and the one that knows names. So a phone needs
//! nothing but this engine and the library of ONNX Runtime, which is opened when the program runs.
//!
//! The Python package does the same with the runtime that Python brings along, and both give the same numbers.

mod steady;
pub mod trial;

use crate::navigator::Navigator;
use crate::vision::detect::{Finder, distance_size};
use crate::vision::prepare::{Picture, Prepare};
use crate::vision::sight::View;
use crate::vision::things::labels;
use crate::vision::tracking::Detection;
use ort::ep::{self, ExecutionProvider, ExecutionProviderDispatch};
use ort::logging::LogLevel;
use ort::session::Session;
use ort::value::TensorRef;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
pub use steady::{Change, Model, Steady};
use trial::{FAST, Plan, STEADY};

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

    fn provider(self, threads: usize) -> Option<ExecutionProviderDispatch> {
        let provider = match self {
            Way::Processor => return None,
            Way::Xnnpack => ep::XNNPACK::default().with_intra_op_num_threads(NonZeroUsize::new(threads).unwrap_or(NonZeroUsize::MIN)).build(),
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
    ///
    /// On most systems it sends its makers how it is used, unless `ORT_DISABLE_TELEMETRY` is set before it starts. So this
    /// sets it. A program with other threads that use the environment sets it itself, before it starts them.
    pub fn open(library: impl AsRef<Path>) -> Answer<Runtime> {
        const QUIET: &str = "ORT_DISABLE_TELEMETRY";
        if std::env::var_os(QUIET).is_none() {
            unsafe { std::env::set_var(QUIET, "1") };
        }
        Ok(Runtime(ort::init_from(library).map_err(words)?.with_telemetry(false).build().map_err(words)?))
    }

    /// The ways that this library knows. Whether they work on this device is another question, see `trial`.
    pub fn ways(&self) -> Vec<Way> {
        let there = |w: &Way| match w {
            Way::Processor => Ok(true),
            Way::Xnnpack => ep::XNNPACK::is_available(),
            Way::Nnapi => ep::NNAPI::is_available(),
            Way::CoreMl => ep::CoreML::is_available(),
        };
        Way::ALL.into_iter().filter(|w| there(w).unwrap_or(false)).collect()
    }

    /// Opens a model. `sizes` fixes the named sizes in it, because most chips want to know them before. With 0 threads the
    /// runtime decides.
    fn model(&self, file: &Path, way: Way, threads: usize, sizes: &[(&str, usize)]) -> Answer<Session> {
        let open = || -> ort::Result<Session> {
            // Waiting in a loop for the next picture would cost battery and heat.
            let mut b = Session::builder(&self.0)?.with_log_level(LogLevel::Fatal)?.with_intra_op_spinning(false)?;
            if way == Way::Xnnpack {
                b = b.with_intra_threads(1)?; // it has threads of its own
            } else if threads > 0 {
                b = b.with_intra_threads(threads)?;
            }
            for (name, size) in sizes {
                b = b.with_dimension_override(name, *size as i64)?;
            }
            if let Some(p) = way.provider(threads) {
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

}

impl Model for Detector {
    type Out = Vec<Detection>;

    /// No boxes mean that nothing was recognized. It never means that the way is free.
    fn see(&mut self, picture: Picture) -> Answer<Vec<Detection>> {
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

/// Measures how far away every point of a picture is. One camera cannot see that exactly. `Look` finds the ground in the
/// numbers and makes them better with it.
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
}

/// What the model for distances has seen, line after line.
pub struct Depth {
    /// The logarithm of how many metres one point of its picture covers at this place. The model does not know the lens, and
    /// that is what it can see without it.
    pub covers: Vec<f32>,
    pub width: usize,
    pub height: usize,
    /// Points on the longer side of its picture.
    long: usize,
}

impl Depth {
    /// The distances in metres, for a camera that sees so many degrees along the longer side of its pictures.
    pub fn metres(&self, view_degrees: f32) -> Vec<f32> {
        let focal = (0.5 * self.long as f32 / (0.5 * view_degrees.to_radians()).tan()).ln();
        self.covers.iter().map(|c| (c + focal).exp()).collect()
    }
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
        }
    }
}

impl Model for Distances {
    type Out = Depth;

    fn see(&mut self, picture: Picture) -> Answer<Depth> {
        if !picture.valid() {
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
        if !self.prepare.picture(picture, wide, high, [0.0; 3], [1.0; 3], &mut self.input) {
            return Err(FORM.into());
        }
        let input = TensorRef::from_array_view(([1, 3, high, wide], &self.input[..])).map_err(words)?;
        let out = session.run(ort::inputs!["pixel_values" => input]).map_err(words)?;
        let (_, covers) = out.get("covers").ok_or("The model for distances has other outputs.")?.try_extract_tensor::<f32>().map_err(words)?;
        let (height, width) = (high / 2, wide / 2);
        if covers.len() != height * width {
            return Err(format!("The model for distances gives {} numbers and not {height} times {width}.", covers.len()));
        }
        Ok(Depth { covers: covers.into(), width, height, long: high.max(wide) })
    }
}

/// Both models together: takes one picture after the other for a navigator.
pub struct Eyes {
    /// Without names there is a warning about "something".
    pub names: Option<Steady<Detector>>,
    /// Without distances things only get names, and nobody is warned.
    pub distances: Option<Steady<Distances>>,
}

impl Eyes {
    /// Opens what the trial has chosen. `names` is the file of the model for names and the list that it knows.
    pub fn open(runtime: &Runtime, plan: &Plan, names: (&Path, &str), distances: &Path) -> Answer<Eyes> {
        let list = labels(names.1).ok_or_else(|| format!("I know no list of names that is called {}.", names.1))?;
        let (r, file, size, threads) = (runtime.clone(), names.0.to_path_buf(), plan.size, plan.threads);
        let detector = move |way| Detector::open(&r, &file, &list, way, size, threads, 0.5);
        let (r, file) = (runtime.clone(), distances.to_path_buf());
        let far = move |way| Ok(Distances::new(&r, &file, way, threads));
        Ok(Eyes {
            names: if plan.names.is_empty() { None } else { Some(Steady::new(&plan.ways, FAST, detector)?) },
            distances: if plan.distances.is_empty() { None } else { Some(Steady::new(&plan.distances, STEADY, far)?) },
        })
    }

    /// Looks at the picture from the time `captured`, and the navigator says what is worth it. Returns the level of that
    /// sentence. `view` is what the camera saw along the longer side of the picture, in degrees, see `Look::sees`, and `up`
    /// which way was up, see `Look::up`. `clock` gives milliseconds like `captured`. The navigator is locked for moments
    /// only, so questions and positions do not have to wait for the models.
    pub fn look(&mut self, navigator: &Mutex<Navigator>, picture: Picture, view: f32, up: [f32; 3], captured: u64, clock: impl Fn() -> u64) -> Answer<u32> {
        let nav = || navigator.lock().unwrap_or_else(PoisonError::into_inner);
        const NONE: &str = "The navigator has no camera.";
        nav().picture(clock());
        let light = View::of(picture.pixels, picture.width, picture.height, picture.stride, picture.channels).ok_or(FORM)?;
        nav().look().ok_or(NONE)?.sees(view);
        let time = nav().look().ok_or(NONE)?.begin(captured, picture.width, picture.height);
        if let Some(time) = time {
            if let Some(d) = &mut self.distances {
                let d = d.see(picture)?;
                let metres = d.metres(view);
                let mut nav = nav();
                let look = nav.look().ok_or(NONE)?;
                look.up(time, up);
                if !look.distances(time, &metres, d.width, d.height) {
                    return Err("The distances are too few, or not newer than the last ones".into());
                }
            }
            // Not every picture gets names, because distances matter more.
            let wanted = nav().look().ok_or(NONE)?.wants_names(time);
            if let Some(n) = self.names.as_mut().filter(|_| wanted) {
                let begin = clock();
                let found = n.see(picture)?;
                nav().look().ok_or(NONE)?.names(time, begin as f64, clock() as f64, &found);
            }
            nav().look().ok_or(NONE)?.update(clock());
        }
        Ok(nav().looked(captured, light.blind(), clock()))
    }
}
