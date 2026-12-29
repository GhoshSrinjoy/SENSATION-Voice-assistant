//! C ABI. See include/sensation.h for result codes and buffer ownership.
mod navigator;

use crate::navigation::guide::{Guide, Look};
use crate::navigation::map::Map;
use crate::navigation::place::{Fix, Receiver};
use crate::navigation::places::Goal;
use crate::vision::prepare::{Picture, Prepare};
use crate::vision::scene::{Ahead, Class, Group, Scene, Seen};
use crate::vision::sight::View;
use crate::{Detection, FrameError, MAX_BOXES, Session, Track};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Duration;
use std::{ptr, slice, str};

#[repr(C)]
pub struct Proposal {
    tool: [u8; 32],
    status: [u8; 16],
    argument: [u8; 1025],
}
fn fill<const N: usize>(dst: &mut [u8; N], s: &str) -> bool {
    if s.len() >= N {
        return false;
    }
    dst[..s.len()].copy_from_slice(s.as_bytes());
    true
}
fn checked(f: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(-5)
}

/// # Safety
/// If len is positive, data must point to len readable UTF-8 bytes for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_open(
    data: *const u8,
    len: usize,
    ram_mib: u64,
    fps: u32,
) -> *mut Session {
    catch_unwind(|| {
        let dir = if len == 0 {
            None
        } else {
            if data.is_null() || len > 32768 {
                return None;
            }
            Some(Path::new(
                str::from_utf8(unsafe { slice::from_raw_parts(data, len) }).ok()?,
            ))
        };
        let session = Session::new(dir, (ram_mib != 0).then_some(ram_mib), fps).ok()?;
        Some(Box::into_raw(Box::new(session)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}
/// # Safety
/// Pass a live, exclusively owned session from sensation_open exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_close(h: *mut Session) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live session, len readable UTF-8 bytes and one disjoint writable proposal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_route(
    h: *mut Session,
    data: *const u8,
    len: usize,
    out: *mut Proposal,
) -> i32 {
    checked(|| {
        if h.is_null() || data.is_null() || len > 1024 || out.is_null() {
            return -1;
        }
        let Ok(s) = str::from_utf8(unsafe { slice::from_raw_parts(data, len) }) else {
            return -1;
        };
        let d = unsafe { &mut *h }.router.navigate(s);
        let mut p = Proposal {
            tool: [0; 32],
            status: [0; 16],
            argument: [0; 1025],
        };
        if !(fill(&mut p.tool, &d.tool)
            && fill(&mut p.argument, &d.argument)
            && fill(&mut p.status, d.status))
        {
            return -1;
        }
        unsafe { out.write(p) };
        0
    })
}
/// # Safety
/// Pass an exclusive live session. Nonempty input and output buffers must be disjoint,
/// aligned and valid for reading or writing len elements respectively.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_track(
    h: *mut Session,
    now: u64,
    captured: u64,
    input: *const Detection,
    len: usize,
    out: *mut Track,
) -> i32 {
    checked(|| {
        if h.is_null() || len > MAX_BOXES || len != 0 && (input.is_null() || out.is_null()) {
            return -1;
        }
        let boxes = if len == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(input, len) }
        };
        match unsafe { &mut *h }.update(now, captured, boxes) {
            Ok(tracks) => {
                if !tracks.is_empty() {
                    unsafe { ptr::copy_nonoverlapping(tracks.as_ptr(), out, tracks.len()) }
                }
                tracks.len() as i32
            }
            Err(FrameError::Invalid) => -1,
            Err(FrameError::Stale) => -2,
            Err(FrameError::Future) => -3,
            Err(FrameError::OutOfOrder) => -4,
        }
    })
}
/// # Safety
/// Pass an exclusive live session or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_reset(h: *mut Session) {
    if let Some(session) = unsafe { h.as_mut() } {
        session.reset()
    }
}
/// # Safety
/// Pass a live session with no concurrent mutations, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_width(h: *const Session) -> u32 {
    unsafe { h.as_ref() }.map_or(0, Session::width)
}
/// # Safety
/// Pass a live session with no concurrent mutations, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_profile(h: *const Session) -> u32 {
    unsafe { h.as_ref() }.map_or(0, |s| if s.router.profile == "standard" { 2 } else { 1 })
}
/// See `Tracker::pace`.
/// # Safety
/// Pass an exclusive live session or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_pace(h: *mut Session, ms_per_frame: u32) {
    if let Some(session) = unsafe { h.as_mut() } {
        session.pace(ms_per_frame as u64)
    }
}

/// # Safety
/// If len is positive, data must point to len readable bytes that outlive the result.
unsafe fn text<'a>(data: *const u8, len: usize) -> Option<&'a str> {
    if len == 0 {
        return Some("");
    }
    if data.is_null() || len > 32768 {
        return None;
    }
    str::from_utf8(unsafe { slice::from_raw_parts(data, len) }).ok()
}
/// Writes as much as fits and a final NUL.
/// # Safety
/// If room is positive, out must point to room writable bytes.
unsafe fn write(out: *mut u8, room: usize, s: &str) {
    if out.is_null() || room == 0 {
        return;
    }
    let mut n = s.len().min(room - 1);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    unsafe {
        ptr::copy_nonoverlapping(s.as_ptr(), out, n);
        *out.add(n) = 0;
    }
}
/// # Safety
/// `len` must be null or writable.
unsafe fn lend(s: &str, len: *mut usize) -> *const u8 {
    if !len.is_null() {
        unsafe { *len = s.len() }
    }
    s.as_ptr()
}
/// One line of a table: names on a map may contain anything.
fn cell(s: &str) -> String {
    s.replace(|c: char| c.is_control(), " ")
}

// ---- the walking guide ----

/// # Safety
/// path must point to len readable UTF-8 bytes. If room is positive, error must point to room writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_open(
    path: *const u8,
    len: usize,
    error: *mut u8,
    room: usize,
) -> *mut Guide {
    let result = catch_unwind(|| {
        let path = unsafe { text(path, len) }
            .filter(|p| !p.is_empty())
            .ok_or("The path of the map is invalid.")?;
        Map::open(Path::new(path)).map(Guide::new)
    })
    .unwrap_or_else(|_| Err("The map is damaged.".into()));
    match result {
        Ok(h) => Box::into_raw(Box::new(h)),
        Err(e) => {
            unsafe { write(error, room, &e) };
            ptr::null_mut()
        }
    }
}
/// # Safety
/// Pass a live guide exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_close(h: *mut Guide) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live guide and a readable position.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_update(h: *mut Guide, fix: *const Fix) -> i32 {
    checked(|| {
        let (Some(h), Some(fix)) = (unsafe { h.as_mut() }, unsafe { fix.as_ref() }) else {
            return -1;
        };
        let ok = fix.lat.abs() <= 90.
            && fix.lon.abs() <= 180.
            && fix.accuracy >= 0.
            && fix.time.is_finite();
        if !ok {
            return -1;
        }
        let news = h.update(*fix);
        h.text.clear();
        for n in &news {
            let metres = n.metres.map(|m| format!("{m:.1}")).unwrap_or_default();
            let look = match n.look {
                Some(Look::Crossing) => "crossing",
                Some(Look::Steps) => "steps",
                None => "",
            };
            let at: Vec<String> = n
                .at
                .iter()
                .map(|p| format!("{:.7},{:.7}", p.0 as f64 / 1e7, p.1 as f64 / 1e7))
                .collect();
            let degrees = n.degrees.map(|d| format!("{d:.0}")).unwrap_or_default();
            h.text += &format!(
                "{}\t{metres}\t{look}\t{}\t{degrees}\t{}\n",
                n.kind,
                at.join(" "),
                cell(&n.text)
            );
        }
        news.len() as i32
    })
}
/// # Safety
/// Pass an exclusive live guide or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_facing(h: *mut Guide, degrees: f32) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.facing(degrees)
    }
}
/// # Safety
/// Pass an exclusive live guide.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_ask(h: *mut Guide, question: u32) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        h.text = match question {
            1 => h.here(),
            2 => h.coming(),
            3 => h.around(),
            4 => {
                let (region, date) = h.about();
                format!("{}\t{}", cell(region), cell(date))
            }
            5 => {
                let (crossing, steps) = h.expects();
                format!("{}\t{}", crossing as u8, steps as u8)
            }
            6 => h.rest(),
            7 => h.trip().map_or(String::new(), |t| {
                let all = t.route.points.iter();
                let one = |p: &(i32, i32)| format!("{:.7},{:.7}", p.0 as f64 / 1e7, p.1 as f64 / 1e7);
                all.map(one).collect::<Vec<_>>().join(" ")
            }),
            8 => h.trip().map_or(String::new(), |t| t.route.instructions()),
            _ => return -1,
        };
        0
    })
}
/// # Safety
/// Pass an exclusive live guide and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_find(
    h: *mut Guide,
    words: *const u8,
    len: usize,
    most: u32,
) -> i32 {
    checked(|| {
        let (Some(h), Some(words)) = (unsafe { h.as_mut() }, unsafe { text(words, len) }) else {
            return -1;
        };
        h.text.clear();
        match h.find(words, most.min(50) as usize) {
            Ok(found) => {
                for (g, side) in &found {
                    let (lat, lon) = (g.at.0 as f64 / 1e7, g.at.1 as f64 / 1e7);
                    let (name, what, street) = (cell(&g.name), cell(&g.what), cell(&g.street));
                    let title = cell(&g.title());
                    h.text += &format!(
                        "{title}\t{name}\t{what}\t{:.0}\t{side}\t{lat:.7}\t{lon:.7}\t{street}\t{}\t{}\n",
                        g.metres, g.door as u8, g.exact as u8
                    );
                }
                found.len() as i32
            }
            Err(e) => {
                h.text = e;
                -2
            }
        }
    })
}
/// # Safety
/// Pass an exclusive live guide and readable UTF-8 bytes for the name and the street.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn sensation_guide_go(
    h: *mut Guide,
    lat: f64,
    lon: f64,
    name: *const u8,
    name_len: usize,
    street: *const u8,
    street_len: usize,
    flags: u32,
) -> i32 {
    checked(|| {
        let (Some(h), Some(name), Some(street)) = (
            unsafe { h.as_mut() },
            unsafe { text(name, name_len) },
            unsafe { text(street, street_len) },
        ) else {
            return -1;
        };
        if !(lat.abs() <= 90. && lon.abs() <= 180.) {
            return -1;
        }
        let goal = Goal {
            name: name.into(),
            what: String::new(),
            at: crate::navigation::map::fixed(lat, lon),
            metres: 0.,
            street: street.into(),
            door: flags & 2 != 0,
            exact: true,
        };
        match h.go(&goal, flags & 1 != 0) {
            Ok(way) => {
                h.text = way;
                0
            }
            Err(e) => {
                h.text = e;
                -2
            }
        }
    })
}
/// # Safety
/// Pass an exclusive live guide or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_leave(h: *mut Guide) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.leave()
    }
}
/// # Safety
/// Pass a live guide. The text stays valid until the next call with this guide.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_guide_text(h: *const Guide, len: *mut usize) -> *const u8 {
    unsafe { lend(h.as_ref().map_or("", |h| &h.text), len) }
}

pub type Progress = extern "C" fn(text: *const u8, len: usize, user: *mut c_void);

/// # Safety
/// The three texts must be readable. If room is positive, result must point to room writable bytes.
/// progress may be null. It is called on this thread with a text that is only valid during that call.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn sensation_map_import(
    from: *const u8,
    from_len: usize,
    to: *const u8,
    to_len: usize,
    region: *const u8,
    region_len: usize,
    progress: Option<Progress>,
    user: *mut c_void,
    result: *mut u8,
    room: usize,
) -> i32 {
    checked(|| {
        let texts = unsafe { (text(from, from_len), text(to, to_len), text(region, region_len)) };
        let (Some(from), Some(to), Some(region)) = texts else {
            return -1;
        };
        if from.is_empty() || to.is_empty() {
            return -1;
        }
        let mut say = |s: &str| {
            if let Some(f) = progress {
                f(s.as_ptr(), s.len(), user)
            }
        };
        let (code, words) = import(from, to, region, &mut say);
        unsafe { write(result, room, &words) };
        code
    })
}
#[cfg(feature = "import")]
fn import(from: &str, to: &str, region: &str, say: &mut dyn FnMut(&str)) -> (i32, String) {
    match crate::navigation::map::import(Path::new(from), Path::new(to), region, None, say) {
        Ok(t) => (0, t),
        Err(e) => (-7, e),
    }
}
#[cfg(not(feature = "import"))]
fn import(_: &str, _: &str, _: &str, _: &mut dyn FnMut(&str)) -> (i32, String) {
    (-6, "This build cannot read files of OpenStreetMap.".into())
}

// ---- positions ----

pub struct PlaceHandle {
    receiver: Receiver,
    text: String,
}

/// # Safety
/// source must point to len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_place_open(source: *const u8, len: usize) -> *mut PlaceHandle {
    catch_unwind(|| {
        let source = unsafe { text(source, len) }.filter(|s| !s.is_empty())?;
        Some(Box::into_raw(Box::new(PlaceHandle {
            receiver: Receiver::open(source).ok()?,
            text: String::new(),
        })))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}
/// # Safety
/// Pass a live handle exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_place_close(h: *mut PlaceHandle) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live handle and one writable position.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_place_next(
    h: *mut PlaceHandle,
    wait_ms: u32,
    out: *mut Fix,
) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        if out.is_null() {
            return -1;
        }
        match h.receiver.next(Duration::from_millis(wait_ms as u64)) {
            None => 0,
            Some(Ok(fix)) => {
                unsafe { out.write(fix) };
                1
            }
            Some(Err(e)) => {
                h.text = e;
                -7
            }
        }
    })
}
/// # Safety
/// Pass a live handle. The text stays valid until the next call with it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_place_text(h: *const PlaceHandle, len: *mut usize) -> *const u8 {
    unsafe { lend(h.as_ref().map_or("", |h| &h.text), len) }
}
/// # Safety
/// data must point to len readable bytes, out to room writable positions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_gpx(
    data: *const u8,
    len: usize,
    out: *mut Fix,
    room: usize,
) -> i64 {
    catch_unwind(|| {
        if data.is_null() || room > 0 && out.is_null() {
            return -1;
        }
        let bytes = unsafe { slice::from_raw_parts(data, len) };
        let track = crate::navigation::place::gpx(&String::from_utf8_lossy(bytes));
        for (i, fix) in track.iter().take(room).enumerate() {
            unsafe { out.add(i).write(*fix) }
        }
        track.len() as i64
    })
    .unwrap_or(-5)
}

// ---- what the camera sees ----

pub struct SceneHandle {
    scene: Scene,
    text: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn sensation_scene_open(view_degrees: f32, aspect: f32, camera_m: f32, off: f32) -> *mut SceneHandle {
    Scene::new(view_degrees, aspect, camera_m, off).map_or(ptr::null_mut(), |scene| {
        Box::into_raw(Box::new(SceneHandle {
            scene,
            text: String::new(),
        }))
    })
}
/// # Safety
/// Pass a live scene exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_close(h: *mut SceneHandle) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live scene or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_reset(h: *mut SceneHandle) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.scene.reset();
    }
}
/// # Safety
/// Pass an exclusive live scene and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_class(
    h: *mut SceneHandle,
    class_id: u32,
    name: *const u8,
    len: usize,
    group: u32,
    width: f32,
    height: f32,
) -> i32 {
    checked(|| {
        let (Some(h), Some(name), Some(group)) = (
            unsafe { h.as_mut() },
            unsafe { text(name, len) },
            Group::from_number(group),
        ) else {
            return -1;
        };
        let size = 0. ..=100.;
        if name.is_empty() || !size.contains(&width) || !size.contains(&height) {
            return -1;
        }
        h.scene.class(
            class_id,
            Class {
                name: name.into(),
                group,
                width,
                height,
            },
        );
        0
    })
}
/// # Safety
/// Pass len readable bytes and one writable view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_view(
    pixels: *const u8,
    len: usize,
    width: u32,
    height: u32,
    stride: u32,
    channels: u32,
    out: *mut View,
) -> i32 {
    checked(|| {
        if pixels.is_null() || out.is_null() {
            return -1;
        }
        let pixels = unsafe { slice::from_raw_parts(pixels, len) };
        let size = |v: u32| v as usize;
        match View::of(pixels, size(width), size(height), size(stride), size(channels)) {
            Some(v) => {
                unsafe { out.write(v) };
                0
            }
            None => -1,
        }
    })
}
/// # Safety
/// Pass an exclusive live scene or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_up(h: *mut SceneHandle, captured_ms: u64, x: f32, y: f32, z: f32) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.scene.up(captured_ms, [x, y, z]);
    }
}
/// # Safety
/// Pass an exclusive live scene and len readable numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_depth(
    h: *mut SceneHandle,
    captured_ms: u64,
    depth: *const f32,
    len: usize,
    width: u32,
    height: u32,
) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        if depth.is_null() || len > 1 << 24 {
            return -1;
        }
        let depth = unsafe { slice::from_raw_parts(depth, len) };
        if h.scene.depth(captured_ms, depth, width as usize, height as usize) { 0 } else { -1 }
    })
}
/// # Safety
/// Pass a live scene and one writable result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_ahead(h: *const SceneHandle, out: *mut Ahead) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_ref() }) else {
            return -1;
        };
        if out.is_null() {
            return -1;
        }
        unsafe { out.write(h.scene.ahead()) };
        0
    })
}
/// # Safety
/// Pass an exclusive live scene, len readable tracks and a separate output with room for len entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_update(
    h: *mut SceneHandle,
    now: u64,
    tracks: *const Track,
    len: usize,
    out: *mut Seen,
) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        if len > MAX_BOXES || len != 0 && (tracks.is_null() || out.is_null()) {
            return -1;
        }
        let tracks = if len == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(tracks, len) }
        };
        let seen = h.scene.update(now, tracks);
        if !seen.is_empty() {
            unsafe { ptr::copy_nonoverlapping(seen.as_ptr(), out, seen.len()) }
        }
        seen.len() as i32
    })
}
/// # Safety
/// Pass an exclusive live scene or null. A negative class ends the search.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_look_for(h: *mut SceneHandle, class_id: i64) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.scene.look_for(u32::try_from(class_id).ok())
    }
}
/// # Safety
/// Pass an exclusive live scene. about is one writable result or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_say(
    h: *mut SceneHandle,
    now: u64,
    speaking: i32,
    about: *mut Seen,
) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        match h.scene.say(now, speaking.max(0) as u32) {
            Some(s) => {
                if !about.is_null() {
                    unsafe { about.write(s.about) };
                }
                h.text = s.text;
                s.level as i32
            }
            None => 0,
        }
    })
}
/// # Safety
/// Pass an exclusive live scene.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_describe(h: *mut SceneHandle) -> i32 {
    checked(|| {
        let Some(h) = (unsafe { h.as_mut() }) else {
            return -1;
        };
        h.text = h.scene.describe();
        0
    })
}
/// # Safety
/// Pass a live scene. The text stays valid until the next call with this scene.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_scene_text(h: *const SceneHandle, len: *mut usize) -> *const u8 {
    unsafe { lend(h.as_ref().map_or("", |h| &h.text), len) }
}
#[unsafe(no_mangle)]
pub extern "C" fn sensation_free_mib() -> u64 {
    crate::free_mib()
}

// ---- pictures for a detector ----

/// # Safety
/// pixels must point to len readable bytes, out to 3 * out_width * out_height writable numbers,
/// mean and spread to three readable numbers each.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn sensation_prepare(
    pixels: *const u8,
    len: usize,
    width: u32,
    height: u32,
    stride: u32,
    channels: u32,
    bgr: i32,
    mean: *const [f32; 3],
    spread: *const [f32; 3],
    out: *mut f32,
    out_width: u32,
    out_height: u32,
) -> i32 {
    thread_local!(static PREPARE: std::cell::RefCell<Prepare> = std::cell::RefCell::default());
    checked(|| {
        let bad = pixels.is_null() || mean.is_null() || spread.is_null() || out.is_null();
        if bad || out_width > 4096 || out_height > 4096 {
            return -1;
        }
        let size = |v: u32| v as usize;
        let picture = Picture {
            pixels: unsafe { slice::from_raw_parts(pixels, len) },
            width: size(width),
            height: size(height),
            stride: size(stride),
            channels: size(channels),
            bgr: bgr != 0,
        };
        let numbers = 3 * size(out_width) * size(out_height);
        let out = unsafe { slice::from_raw_parts_mut(out, numbers) };
        let (mean, spread) = unsafe { (*mean, *spread) };
        let ok = PREPARE.with_borrow_mut(|p| {
            p.picture(picture, size(out_width), size(out_height), mean, spread, out)
        });
        if ok { 0 } else { -1 }
    })
}
