//! C ABI of the navigator, of what it does with pictures, and of the names of things.
use super::{cell, checked, lend, text, write};
use crate::language::safety::cannot;
use crate::navigation::guide::Guide;
use crate::navigation::place::Fix;
use crate::navigator::{Event, Navigator, Order, Part, Settings, State, TERMINAL};
use crate::vision::detect::Finder;
use crate::vision::look::Look;
use crate::vision::scene::{Ahead, Seen};
use crate::vision::things::{labels, thing};
use crate::vision::ways::Ways;
use crate::{Detection, MAX_BOXES};
use std::panic::catch_unwind;
use std::{ptr, slice};

/// The rest of a function for a live handle, or its answer for a missing one.
macro_rules! live {
    ($h:ident) => {
        match unsafe { $h.as_mut() } {
            Some(h) => h,
            None => return -1,
        }
    };
}
macro_rules! words {
    ($data:ident, $len:ident) => {
        match unsafe { text($data, $len) } {
            Some(t) => t,
            None => return -1,
        }
    };
}
fn give<T>(f: impl FnOnce() -> Option<T> + std::panic::UnwindSafe) -> *mut T {
    catch_unwind(f).ok().flatten().map_or(ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}

// ---- things ----

#[repr(C)]
pub struct Thing {
    group: u32,
    width: f32,
    height: f32,
}

/// # Safety
/// label must point to len readable UTF-8 bytes, out to one writable thing, name to room writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_thing(label: *const u8, len: usize, out: *mut Thing, name: *mut u8, room: usize) -> i32 {
    checked(|| {
        let t = thing(words!(label, len));
        if out.is_null() || name.is_null() || room <= t.name.len() {
            return -1;
        }
        unsafe {
            out.write(Thing { group: t.group as u32, width: t.width, height: t.height });
            write(name, room, &t.name);
        }
        t.name.len() as i32
    })
}
/// # Safety
/// text must point to len readable UTF-8 bytes. If room is positive, out must point to room writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_cannot(text: *const u8, len: usize, out: *mut u8, room: usize) -> i32 {
    checked(|| {
        let why = cannot(words!(text, len)).unwrap_or("");
        unsafe { write(out, room, why) };
        why.len() as i32
    })
}
/// # Safety
/// name must point to len readable UTF-8 bytes. If room is positive, out must point to room writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_labels(name: *const u8, len: usize, out: *mut u8, room: usize) -> i32 {
    checked(|| {
        let Some(all) = labels(words!(name, len)).map(|l| l.join("\n")) else { return -1 };
        unsafe { write(out, room, &all) };
        all.len() as i32
    })
}

// ---- the numbers of a detector ----

/// # Safety
/// labels and limits must point to so many readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_finder_open(labels: *const u8, len: usize, minimum: f32, limits: *const u8, limits_len: usize) -> *mut Finder {
    give(|| {
        let names: Vec<String> = unsafe { text(labels, len) }?.split('\n').map(String::from).collect();
        let limits: Option<Vec<(String, f32)>> = unsafe { text(limits, limits_len) }?.lines().map(|l| l.rsplit_once('\t').and_then(|(n, v)| Some((n.into(), v.parse().ok()?)))).collect();
        (0.0..1.0).contains(&minimum).then_some(Finder::new(names, minimum, &limits?))
    })
}
/// # Safety
/// Pass a live handle exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_finder_close(h: *mut Finder) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// scores must point to a readable number for every guess and label, boxes to four for every guess, out to room for 64.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_finder_find(h: *mut Finder, scores: *const f32, boxes: *const f32, guesses: u32, out: *mut Detection) -> i32 {
    checked(|| {
        let h = live!(h);
        if scores.is_null() || boxes.is_null() || out.is_null() || guesses > 100_000 {
            return -1;
        }
        let guesses = guesses as usize;
        let (scores, boxes) = unsafe { (slice::from_raw_parts(scores, guesses * h.names.len()), slice::from_raw_parts(boxes, guesses * 4)) };
        let found = h.find(scores, boxes);
        unsafe { ptr::copy_nonoverlapping(found.as_ptr(), out, found.len()) };
        found.len() as i32
    })
}

// ---- which way of running a model ----

/// # Safety
/// ms must point to count readable numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_ways_open(ms: *const f32, count: u32, enough_ms: f32) -> *mut Ways {
    give(|| (!ms.is_null() && (1..=16).contains(&count)).then(|| Ways::new(unsafe { slice::from_raw_parts(ms, count as usize) }, enough_ms)))
}
/// # Safety
/// Pass a live handle exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_ways_close(h: *mut Ways) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_ways_took(h: *mut Ways, ms: f32, now_ms: u64) -> i32 {
    checked(|| live!(h).took(ms, now_ms).map_or(-1, |i| i as i32))
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_ways_failed(h: *mut Ways, now_ms: u64) -> i32 {
    checked(|| live!(h).failed(now_ms).map_or(-1, |i| i as i32))
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_ways_went(h: *mut Ways, to: u32, now_ms: u64) -> i32 {
    checked(|| {
        live!(h).went(to as usize, now_ms);
        0
    })
}

// ---- one picture after the other ----

/// The names of a detector, one in each line. None at all if there is no detector.
fn labels_in(text: &str) -> Vec<&str> {
    if text.is_empty() { vec![] } else { text.split('\n').collect() }
}

/// # Safety
/// labels must point to len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_open(labels: *const u8, len: usize, measures: i32, view_degrees: f32, camera_m: f32, off: f32) -> *mut Look {
    give(|| {
        let names = labels_in(unsafe { text(labels, len) }?);
        Look::new(&names, measures != 0, view_degrees, camera_m, off)
    })
}
/// # Safety
/// Pass a handle from sensation_look_open exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_close(h: *mut Look) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live handle and one time that can be changed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_begin(h: *mut Look, captured_ms: *mut u64, width: u32, height: u32) -> i32 {
    checked(|| {
        let (h, Some(captured)) = (live!(h), unsafe { captured_ms.as_mut() }) else { return -1 };
        if width == 0 || height == 0 {
            return -1;
        }
        match h.begin(*captured, width as usize, height as usize) {
            Some(t) => {
                *captured = t;
                1 + h.wants_names(t) as i32
            }
            None => 0,
        }
    })
}
/// # Safety
/// Pass an exclusive live handle or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_up(h: *mut Look, captured_ms: u64, x: f32, y: f32, z: f32) {
    if let Some(h) = unsafe { h.as_mut() } {
        h.up(captured_ms, [x, y, z]);
    }
}
/// # Safety
/// Pass an exclusive live handle and len readable numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_distances(h: *mut Look, captured_ms: u64, depth: *const f32, len: usize, width: u32, height: u32) -> i32 {
    checked(|| {
        let h = live!(h);
        if depth.is_null() || len > 1 << 24 {
            return -1;
        }
        if h.distances(captured_ms, unsafe { slice::from_raw_parts(depth, len) }, width as usize, height as usize) { 0 } else { -1 }
    })
}
/// # Safety
/// Pass an exclusive live handle and len readable boxes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_names(h: *mut Look, captured_ms: u64, begin_ms: f64, end_ms: f64, boxes: *const Detection, len: usize) -> i32 {
    checked(|| {
        let h = live!(h);
        if len > 0 && boxes.is_null() || len > 100_000 {
            return -1;
        }
        h.names(captured_ms, begin_ms, end_ms, if len == 0 { &[] } else { unsafe { slice::from_raw_parts(boxes, len) } });
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and room for 64 entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_update(h: *mut Look, now_ms: u64, out: *mut Seen) -> i32 {
    checked(|| {
        let h = live!(h);
        if out.is_null() {
            return -1;
        }
        let seen = h.update(now_ms);
        debug_assert!(seen.len() <= MAX_BOXES);
        unsafe { ptr::copy_nonoverlapping(seen.as_ptr(), out, seen.len()) };
        seen.len() as i32
    })
}
/// # Safety
/// Pass an exclusive live handle. about is one writable result or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_say(h: *mut Look, now_ms: u64, speaking: i32, about: *mut Seen) -> i32 {
    checked(|| {
        let h = live!(h);
        let Some(s) = h.say(now_ms, speaking.max(0) as u32) else { return 0 };
        if !about.is_null() {
            unsafe { about.write(s.about) };
        }
        h.text = s.text;
        s.level as i32
    })
}
/// # Safety
/// Pass an exclusive live handle and one writable result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_ahead(h: *mut Look, out: *mut Ahead) -> i32 {
    checked(|| {
        let h = live!(h);
        match h.ahead() {
            Some(a) if !out.is_null() => {
                unsafe { out.write(a) };
                a.known as i32
            }
            _ => 0,
        }
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_describe(h: *mut Look) -> i32 {
    checked(|| {
        let h = live!(h);
        h.text = h.describe().unwrap_or_default();
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_for(h: *mut Look, name: *const u8, len: usize) -> i32 {
    checked(|| {
        let (h, name) = (live!(h), words!(name, len));
        h.look_for((!name.is_empty()).then_some(name)) as i32
    })
}
/// # Safety
/// Pass a live handle or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_dropped(h: *const Look) -> u32 {
    unsafe { h.as_ref() }.map_or(0, |h| h.dropped)
}
/// # Safety
/// Pass a live handle. The text stays valid until the next call with it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_look_text(h: *const Look, len: *mut usize) -> *const u8 {
    unsafe { lend(h.as_ref().map_or("", |h| &h.text), len) }
}

// ---- everything together ----

#[repr(C)]
pub struct EventHead {
    kind: u32,
    level: u32,
    degrees: f32,
    pattern: [u32; 5],
}

/// The numbers of an event go to out and its words into the text.
unsafe fn show(h: &mut Navigator, e: &Event, out: *mut EventHead) {
    let mut pattern = [0; 5];
    pattern[..e.pattern().len()].copy_from_slice(e.pattern());
    if !out.is_null() {
        unsafe { out.write(EventHead { kind: e.kind as u32, level: e.level, degrees: e.degrees.unwrap_or(f32::NAN), pattern }) };
    }
    let (tool, argument, status) = e.proposal.as_ref().map_or(("", "", ""), |p| (&p.tool, &p.argument, p.status));
    h.text = format!("{}\t{}\t{}\t{status}\t{}", cell(&e.detail), cell(tool), cell(argument), e.text);
}

/// flags: 1 there is a camera, 2 calm, 4 ways without steps, 8 there is a model that answers questions about a picture, 16 no
/// program around it carries out other commands.
#[unsafe(no_mangle)]
pub extern "C" fn sensation_navigator_open(flags: u32) -> *mut Navigator {
    let on = |bit: u32| flags & bit != 0;
    give(|| Navigator::new(Settings { words: &TERMINAL, camera: on(1), calm: on(2), no_steps: on(4), eye: on(8), alone: on(16) }).ok())
}
/// # Safety
/// Pass a live handle exactly once, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_close(h: *mut Navigator) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) }
    }
}
/// # Safety
/// Pass an exclusive live handle, and a guide from sensation_guide_open that nobody uses or closes any more, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_map(h: *mut Navigator, guide: *mut Guide) -> i32 {
    checked(|| {
        let guide = (!guide.is_null()).then(|| *unsafe { Box::from_raw(guide) });
        live!(h).map(guide);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle or null. The guide belongs to it and must not be closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_guide(h: *mut Navigator) -> *mut Guide {
    unsafe { h.as_mut() }.and_then(|h| h.guide()).map_or(ptr::null_mut(), ptr::from_mut)
}
/// # Safety
/// Pass an exclusive live handle or null. The result belongs to it and must not be closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_look(h: *mut Navigator) -> *mut Look {
    unsafe { h.as_mut() }.and_then(|h| h.look()).map_or(ptr::null_mut(), ptr::from_mut)
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_place(h: *mut Navigator, name: *const u8, len: usize, lat: f64, lon: f64) -> i32 {
    checked(|| {
        let (h, name) = (live!(h), words!(name, len));
        let at = !lat.is_nan() && !lon.is_nan();
        if name.is_empty() || at && !(lat.abs() <= 90. && lon.abs() <= 180.) {
            return -1;
        }
        h.place(name, at.then_some((lat, lon))) as i32
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_places(h: *mut Navigator) -> i32 {
    checked(|| {
        let h = live!(h);
        h.text = h.places().map(|(name, lat, lon)| format!("{}\t{lat:.7}\t{lon:.7}\n", cell(name))).collect();
        (h.changes & 0x7fff_ffff) as i32
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_speaks(h: *mut Navigator, busy: i32) -> i32 {
    checked(|| {
        live!(h).speaks((busy >= 0).then_some(busy > 0));
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_voice_fails(h: *mut Navigator, why: *const u8, len: usize) -> i32 {
    checked(|| {
        let (h, why) = (live!(h), words!(why, len));
        h.voice_fails((!why.is_empty()).then_some(why));
        0
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_tick(h: *mut Navigator, now_ms: u64) -> i32 {
    checked(|| {
        live!(h).tick(now_ms);
        0
    })
}
/// # Safety
/// Pass a live handle or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_waits(h: *const Navigator) -> i32 {
    unsafe { h.as_ref() }.is_some_and(|h| h.waits()) as i32
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_order(h: *mut Navigator) -> i32 {
    checked(|| {
        let h = live!(h);
        match h.order() {
            None => 0,
            Some(Order::Stop) => 1,
            Some(Order::Say(t)) => {
                h.text = t;
                2
            }
        }
    })
}
/// # Safety
/// Pass an exclusive live handle and one writable event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_event(h: *mut Navigator, out: *mut EventHead) -> i32 {
    checked(|| {
        let h = live!(h);
        let Some(e) = h.event() else { return 0 };
        unsafe { show(h, &e, out) };
        1
    })
}
/// # Safety
/// Pass an exclusive live handle and one readable position.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_fix(h: *mut Navigator, fix: *const Fix, now_ms: u64) -> i32 {
    checked(|| {
        let (h, Some(fix)) = (live!(h), unsafe { fix.as_ref() }) else { return -1 };
        if h.fix(*fix, now_ms) { 0 } else { -1 }
    })
}
/// # Safety
/// Pass an exclusive live handle, one readable position or null, and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_received(h: *mut Navigator, fix: *const Fix, problem: *const u8, len: usize, over: i32, now_ms: u64) -> i32 {
    checked(|| {
        let (h, problem) = (live!(h), words!(problem, len));
        h.received(unsafe { fix.as_ref() }.copied(), problem, over != 0, now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn sensation_navigator_camera(h: *mut Navigator, labels: *const u8, len: usize, measures: i32, view_degrees: f32, camera_m: f32, off: f32, usual_ms: f64) -> i32 {
    checked(|| {
        let (h, labels) = (live!(h), words!(labels, len));
        if h.camera(&labels_in(labels), measures != 0, view_degrees, camera_m, off, usual_ms) { 0 } else { -1 }
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_watch(h: *mut Navigator, now_ms: u64) -> i32 {
    checked(|| {
        live!(h).watch(now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_no_picture(h: *mut Navigator, problem: *const u8, len: usize, now_ms: u64) -> i32 {
    checked(|| {
        let (h, problem) = (live!(h), words!(problem, len));
        h.no_picture(problem, now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_picture(h: *mut Navigator, now_ms: u64) -> i32 {
    checked(|| {
        live!(h).picture(now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_looked(h: *mut Navigator, captured_ms: u64, blind: i32, now_ms: u64) -> i32 {
    checked(|| live!(h).looked(captured_ms, blind != 0, now_ms) as i32)
}
/// # Safety
/// Pass an exclusive live handle and len readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_stopped(h: *mut Navigator, part: u32, why: *const u8, len: usize, now_ms: u64) -> i32 {
    checked(|| {
        let (h, why) = (live!(h), words!(why, len));
        let Some(part) = [Part::Camera, Part::Position].get(part as usize).copied() else { return -1 };
        h.stopped(part, why, now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_battery(h: *mut Navigator, percent: u32, charging: i32, now_ms: u64) -> i32 {
    checked(|| {
        let h = live!(h);
        if percent > 100 {
            return -1;
        }
        h.battery(percent, charging != 0, now_ms);
        0
    })
}
/// # Safety
/// Pass an exclusive live handle, len readable UTF-8 bytes and one writable event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_ask(h: *mut Navigator, words: *const u8, len: usize, local_seconds: i64, now_ms: u64, out: *mut EventHead) -> i32 {
    checked(|| {
        let (h, words) = (live!(h), words!(words, len));
        let mut e = h.ask(words, local_seconds, now_ms);
        let question = h.question();
        if let Some(q) = &question {
            e.detail = if q.read { "read".into() } else { "picture".into() };
            e.text = q.text.clone().unwrap_or_default();
        }
        unsafe { show(h, &e, out) };
        question.is_some() as i32
    })
}
/// # Safety
/// Pass an exclusive live handle, len readable UTF-8 bytes and one writable event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_answered(h: *mut Navigator, words: *const u8, len: usize, failed: i32, now_ms: u64, out: *mut EventHead) -> i32 {
    checked(|| {
        let (h, words) = (live!(h), words!(words, len));
        let e = h.answered(if failed == 0 { Ok(words) } else { Err(words) }, now_ms);
        unsafe { show(h, &e, out) };
        0
    })
}
/// # Safety
/// Pass an exclusive live handle and one writable state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_state(h: *mut Navigator, now_ms: u64, out: *mut State) -> i32 {
    checked(|| {
        let h = live!(h);
        if out.is_null() {
            return -1;
        }
        let state = h.state(now_ms);
        let going = if state.going != 0 { h.guide().map(|g| g.rest()).unwrap_or_default() } else { String::new() };
        h.text = format!("{}\t{going}", cell(h.wanted().unwrap_or("")));
        unsafe { out.write(state) };
        0
    })
}
/// # Safety
/// Pass a live handle. The text stays valid until the next call with it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sensation_navigator_text(h: *const Navigator, len: *mut usize) -> *const u8 {
    unsafe { lend(h.as_ref().map_or("", |h| &h.text), len) }
}
