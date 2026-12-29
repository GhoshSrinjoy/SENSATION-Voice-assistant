//! Connects the app with the engine. Every function belongs to one in `Native.kt`, and none of them decides anything.
//!
//! A walk has a number. A call for a walk that is over throws an exception instead of reading memory that is gone, because
//! the camera, the positions and the voice of a phone end on threads of their own. Times are milliseconds of one clock.

use jni::errors::ErrorPolicy;
use jni::objects::{JByteArray, JByteBuffer, JClass, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong};
use jni::{Env, EnvUnowned};
use sensation_engine::models::trial::{Names, Plan, Shots, Trial, plan, threads};
use sensation_engine::models::{Eyes, Runtime};
use sensation_engine::navigation::map::{self, Around, Map};
use sensation_engine::navigation::{guide::Guide, place::Fix};
use sensation_engine::navigator::{Navigator, Order, Part, Settings, Words, warnings};
use sensation_engine::vision::{detect::OFF, prepare::Picture, things};
use std::collections::BTreeMap;
use std::ffi::c_int;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

const APP: Words = Words {
    no_map: "I have no map. You can load one in the settings of this app.",
    other_map: "You can load the one for here in the settings of this app.",
    no_warnings: "The camera names things, but it does not warn you, because this phone cannot measure distances fast enough.",
    no_text: "I cannot read text yet.",
    too_slow: "This phone is too slow now, so I cannot warn you.",
};

/// One walk: from the start of the camera to the end.
struct Walk {
    navigator: Mutex<Navigator>,
    /// They have a lock of their own. If the driver of a chip never answers, others can take their place.
    eyes: Mutex<Option<Arc<Mutex<Eyes>>>>,
}

static WALKS: Mutex<BTreeMap<jlong, Arc<Walk>>> = Mutex::new(BTreeMap::new());
static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

/// A thread that failed says so by itself. The others go on.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn walk(number: jlong) -> Result<Arc<Walk>, Fault> {
    lock(&WALKS).get(&number).cloned().ok_or_else(|| Fault("This walk is over.".into()))
}

fn labels_of(list: &str) -> Vec<&'static str> {
    things::labels(list).unwrap_or_default()
}

fn runtime() -> Result<&'static Runtime, Fault> {
    // The app has loaded the library already, so its name is enough.
    RUNTIME.get_or_init(|| Runtime::open("libonnxruntime.so")).as_ref().map_err(|e| Fault(e.clone()))
}

/// The words of an exception in the app.
struct Fault(String);

impl From<jni::errors::Error> for Fault {
    fn from(e: jni::errors::Error) -> Fault {
        Fault(e.to_string())
    }
}
impl From<String> for Fault {
    fn from(e: String) -> Fault {
        Fault(e)
    }
}
impl From<&str> for Fault {
    fn from(e: &str) -> Fault {
        Fault(e.into())
    }
}

struct Throw;

impl<T: Default> ErrorPolicy<T, Fault> for Throw {
    type Captures<'l: 'm, 'm> = ();
    fn on_error<'l: 'm, 'm>(env: &mut Env<'l>, _: &mut (), e: Fault) -> jni::errors::Result<T> {
        if !env.exception_check() {
            let _ = env.throw(e.0);
        }
        Ok(T::default())
    }
    fn on_panic<'l: 'm, 'm>(env: &mut Env<'l>, _: &mut (), what: Box<dyn std::any::Any + Send + 'static>) -> jni::errors::Result<T> {
        let text = what.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| what.downcast_ref::<String>().cloned());
        let _ = env.throw(format!("The engine has a mistake: {}", text.unwrap_or_default()));
        Ok(T::default())
    }
}

/// Defines a function of `Native.kt`: its arguments as Rust knows them, and a block that may fail.
macro_rules! native {
    ($(#[$doc:meta])* fn $name:ident($env:ident $(, $arg:ident: $kind:ty)*) $(-> $out:ty)? $body:block) => {
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name<'l>(mut env: EnvUnowned<'l>, _: JClass<'l> $(, $arg: $kind)*) $(-> $out)? {
            env.with_env(|$env| -> Result<_, Fault> { $body }).resolve::<Throw>()
        }
    };
}

native! {
    /// Begins a walk and returns its number.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_open(_env, camera: jboolean, calm: jboolean, no_steps: jboolean) -> jlong {
        let set = Settings { words: &APP, camera, calm, no_steps, eye: false, alone: true };
        let new = Walk { navigator: Mutex::new(Navigator::new(set).map_err(|e| e.to_string())?), eyes: Mutex::new(None) };
        let mut walks = lock(&WALKS);
        let number = walks.last_key_value().map_or(1, |w| w.0 + 1);
        walks.insert(number, Arc::new(new));
        Ok(number)
    }
}

native! {
    fn Java_io_github_ghoshsrinjoy_sensation_Native_close(_env, number: jlong) {
        lock(&WALKS).remove(&number);
        Ok(())
    }
}

unsafe extern "C" {
    fn signal(number: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn _exit(status: c_int) -> !;
}

extern "C" fn end(_: c_int) {
    unsafe { _exit(1) }
}

native! {
    /// Without this, Android would put "SENSATION keeps stopping" in front of the first start, where somebody who does not
    /// see it could only wonder why the buttons are gone. The trial is made for crashes, and the app starts it again.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_crashSilently(_env) {
        for number in [4, 5, 6, 7, 8, 11] { // SIGILL, SIGTRAP, SIGABRT, SIGBUS, SIGFPE and SIGSEGV
            unsafe { signal(number, end) };
        }
        Ok(())
    }
}

native! {
    /// Finds out how this phone runs the models, see `plan` in the engine. `crossing` is the picture for it. Every line of
    /// `models` has a name, a list of names, a file and the sizes, with tabs between them. Returns the plan, or "load" and
    /// the name of a model that is not there yet. Belongs into a process of its own, because a driver can crash.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_plan(
        env, crossing: JByteArray<'l>, distances: JString<'l>, models: JString<'l>, log: JString<'l>, seconds: jfloat
    ) -> JString<'l> {
        let shots = Shots::new(&env.convert_byte_array(&crossing)?)?;
        let (distances, log, lines) = (distances.try_to_string(env)?, log.try_to_string(env)?, models.try_to_string(env)?);
        let mut models = vec![];
        for line in lines.lines() {
            let [name, labels, file, sizes] = line.split('\t').collect::<Vec<_>>()[..] else { return Err("A model has four parts.".into()) };
            let sizes = sizes.split(' ').filter_map(|s| s.parse().ok()).collect();
            models.push(Names { name: name.into(), labels: labels.into(), file: file.into(), sizes });
        }
        let runtime = runtime()?;
        let trial = Trial { runtime, shots: &shots, file: Path::new(&distances), seconds };
        let found = plan(&models, &runtime.ways(), threads(), Path::new(&log), &mut |step| trial.run(step))?;
        Ok(env.new_string(found.map_or_else(|name| format!("load {name}"), |p| p.write()))?)
    }
}

native! {
    /// Opens the models that the plan has chosen. `names` is the file of the model for names, and `labels` the list that it
    /// knows. `view` is what the camera sees along the longer side of its pictures, in degrees, and `height` about how many
    /// metres it is above the ground.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_eyes(
        env, number: jlong, plan: JString<'l>, names: JString<'l>, labels: JString<'l>, distances: JString<'l>, view: jfloat, height: jfloat
    ) {
        let walk = walk(number)?;
        let (plan, labels) = (Plan::read(&plan.try_to_string(env)?), labels.try_to_string(env)?);
        let (names, distances) = (names.try_to_string(env)?, distances.try_to_string(env)?);
        *lock(&walk.eyes) = None; // two of them would need twice the memory
        let eyes = Eyes::open(runtime()?, &plan, (Path::new(&names), &labels), Path::new(&distances))?;
        let list = if plan.names.is_empty() { vec![] } else { labels_of(&labels) };
        let usual = plan.ways.first().map_or(0.0, |w| w.1) + plan.distances.first().map_or(0.0, |d| d.1);
        if !lock(&walk.navigator).camera(&list, eyes.distances.is_some(), view, height, OFF, usual as f64) {
            return Err("The camera of this phone sees an angle that cannot be right.".into());
        }
        *lock(&walk.eyes) = Some(Arc::new(Mutex::new(eyes)));
        Ok(())
    }
}

native! {
    /// Looks at a picture: red, green, blue and something else for every point. `view` is as in `eyes`, because a phone with
    /// several lenses can change them. The next three say which way was up in it, and zeros that nobody knows. Returns the
    /// level of the sentence about it.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_look(
        env, number: jlong, pixels: JByteBuffer<'l>, width: jint, height: jint, stride: jint, view: jfloat, right: jfloat, down: jfloat,
        ahead: jfloat, captured: jlong, now: jlong
    ) -> jint {
        let walk = walk(number)?;
        let (start, count) = (env.get_direct_buffer_address(&pixels)?, env.get_direct_buffer_capacity(&pixels)?);
        // The app keeps the buffer until this returns.
        let pixels = unsafe { std::slice::from_raw_parts(start, count) };
        let picture = Picture { pixels, width: width as usize, height: height as usize, stride: stride as usize, channels: 4, bgr: false };
        let begin = Instant::now();
        let clock = || now as u64 + begin.elapsed().as_millis() as u64;
        let eyes = lock(&walk.eyes).clone().ok_or("The models are not open.")?;
        Ok(lock(&eyes).look(&walk.navigator, picture, view, [right, down, ahead], captured as u64, clock)? as jint)
    }
}

native! {
    /// The next thing to show or to feel: kind, level, direction, vibration, detail and text with a sign of its own between them.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_event(env, number: jlong) -> JString<'l> {
        let event = lock(&walk(number)?.navigator).event();
        let Some(e) = event else { return Ok(JString::default()) };
        let pattern: Vec<String> = e.pattern().iter().map(u32::to_string).collect();
        let degrees = e.degrees.map_or(String::new(), |d| d.to_string());
        Ok(env.new_string(format!("{}\u{1f}{}\u{1f}{degrees}\u{1f}{}\u{1f}{}\u{1f}{}", e.kind as u32, e.level, pattern.join(" "), e.detail, e.text))?)
    }
}

native! {
    /// What the voice of the phone has to do next: "say" and a sentence, or "stop".
    fn Java_io_github_ghoshsrinjoy_sensation_Native_order(env, number: jlong) -> JString<'l> {
        let order = lock(&walk(number)?.navigator).order();
        Ok(match order {
            None => JString::default(),
            Some(Order::Stop) => env.new_string("stop")?,
            Some(Order::Say(text)) => env.new_string(format!("say {text}"))?,
        })
    }
}

native! {
    /// The usual warnings, one in every line, so that the app can prepare them.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_warnings(env) -> JString<'l> {
        Ok(env.new_string(warnings().join("\n"))?)
    }
}

native! {
    /// Does the voice speak right now, or does the phone listen to somebody? Belongs many times in every second. A sentence
    /// that waits gets its turn.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_tick(_env, number: jlong, speaks: jboolean, listens: jboolean, now: jlong) {
        let walk = walk(number)?;
        let mut n = lock(&walk.navigator);
        if listens {
            n.listens();
        } else {
            n.speaks(Some(speaks));
        }
        n.tick(now as u64);
        Ok(())
    }
}

native! {
    /// Why nobody hears a sentence, or nothing if the voice works again.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_voice(env, number: jlong, problem: JString<'l>) {
        let why = problem.try_to_string(env)?;
        lock(&walk(number)?.navigator).voice_fails((!why.is_empty()).then_some(&*why));
        Ok(())
    }
}

native! {
    /// Opens a map. An empty name takes it away.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_map(env, number: jlong, file: JString<'l>) {
        let file = file.try_to_string(env)?;
        let guide = if file.is_empty() { None } else { Some(Guide::new(Map::open(Path::new(&file))?)) };
        lock(&walk(number)?.navigator).map(guide);
        Ok(())
    }
}

native! {
    /// A place that somebody has named, such as home. Without a position it is forgotten.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_place(env, number: jlong, name: JString<'l>, lat: jdouble, lon: jdouble) {
        let name = name.try_to_string(env)?;
        lock(&walk(number)?.navigator).place(&name, (!lat.is_nan()).then_some((lat, lon)));
        Ok(())
    }
}

native! {
    /// How often the places have changed.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_changes(_env, number: jlong) -> jint {
        Ok(lock(&walk(number)?.navigator).changes as jint)
    }
}

native! {
    /// The places, one in every line: latitude, longitude and name.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_places(env, number: jlong) -> JString<'l> {
        let lines: Vec<String> = lock(&walk(number)?.navigator).places().map(|(name, lat, lon)| format!("{lat} {lon} {name}")).collect();
        Ok(env.new_string(lines.join("\n"))?)
    }
}

native! {
    /// A position, or why there is none. Belongs twice in every second, without a new position too. `time` is in seconds.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_received(
        env, number: jlong, there: jboolean, lat: jdouble, lon: jdouble, accuracy: jfloat, time: jdouble, problem: JString<'l>, now: jlong
    ) {
        let problem = problem.try_to_string(env)?;
        let fix = there.then_some(Fix { lat, lon, accuracy, time });
        lock(&walk(number)?.navigator).received(fix, &problem, false, now as u64);
        Ok(())
    }
}

native! {
    /// Where the phone was before the walk, `age` milliseconds ago. In a building the first new position can take long.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_wasAt(_env, number: jlong, lat: jdouble, lon: jdouble, accuracy: jfloat, age: jlong, now: jlong) {
        lock(&walk(number)?.navigator).was_at(Fix { lat, lon, accuracy, time: 0.0 }, age.max(0) as u64, now as u64);
        Ok(())
    }
}

native! {
    /// Where the phone points, in degrees from north.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_facing(_env, number: jlong, degrees: jfloat) {
        lock(&walk(number)?.navigator).facing(degrees);
        Ok(())
    }
}

native! {
    /// Belongs before every wait for a picture.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_watch(_env, number: jlong, now: jlong) {
        lock(&walk(number)?.navigator).watch(now as u64);
        Ok(())
    }
}

native! {
    /// No picture came for half a second.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_blind(env, number: jlong, problem: JString<'l>, now: jlong) {
        let problem = problem.try_to_string(env)?;
        lock(&walk(number)?.navigator).no_picture(&problem, now as u64);
        Ok(())
    }
}

native! {
    /// The camera or the position has stopped and will be started again. Belongs some times in every second until then.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_stopped(env, number: jlong, camera: jboolean, why: JString<'l>, now: jlong) {
        let why = why.try_to_string(env)?;
        lock(&walk(number)?.navigator).stopped(if camera { Part::Camera } else { Part::Position }, &why, now as u64);
        Ok(())
    }
}

native! {
    /// How full the battery is, about twice in a minute.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_battery(_env, number: jlong, percent: jint, charging: jboolean, now: jlong) {
        lock(&walk(number)?.navigator).battery(percent.clamp(0, 100) as u32, charging, now as u64);
        Ok(())
    }
}

native! {
    /// Answers a sentence. The answer comes like every other event. `local` is the clock on the wall as seconds since 1970.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_ask(env, number: jlong, text: JString<'l>, local: jlong, now: jlong) {
        let text = text.try_to_string(env)?;
        lock(&walk(number)?.navigator).ask(&text, local, now as u64);
        Ok(())
    }
}

native! {
    /// Why there is no question, although somebody wanted to ask one. That is an answer too.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_unheard(env, number: jlong, why: JString<'l>, now: jlong) {
        let why = why.try_to_string(env)?;
        lock(&walk(number)?.navigator).answered(Err(&why), now as u64);
        Ok(())
    }
}

native! {
    /// How it is going: pictures, does it warn now, usual milliseconds from a picture to its sentence, the most in 95 of
    /// 100, is there a position, does it lead somewhere, and how many metres above the ground the camera is, 0 if nobody
    /// knows that yet.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_state(env, number: jlong, now: jlong) -> JString<'l> {
        let walk = walk(number)?;
        let navigator = lock(&walk.navigator);
        let (s, height) = (navigator.state(now as u64), navigator.carried().unwrap_or(0.0));
        Ok(env.new_string(format!("{} {} {} {} {} {} {height:.2}", s.pictures, s.warns, s.latency, s.latency_95, s.position, s.going))?)
    }
}

native! {
    /// Turns a file of OpenStreetMap into a map of the part around a point, and returns what is in it.
    fn Java_io_github_ghoshsrinjoy_sensation_Native_import(
        env, from: JString<'l>, to: JString<'l>, region: JString<'l>, lat: jdouble, lon: jdouble, km: jdouble
    ) -> JString<'l> {
        let (from, to, region) = (from.try_to_string(env)?, to.try_to_string(env)?, region.try_to_string(env)?);
        let about = map::import(Path::new(&from), Path::new(&to), &region, Some(Around { lat, lon, km }), &mut |_| {})?;
        Ok(env.new_string(about)?)
    }
}
