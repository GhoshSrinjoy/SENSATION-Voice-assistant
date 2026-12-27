//! C ABI. See include/sensation.h for result codes and buffer ownership.
use crate::{Detection, FrameError, MAX_BOXES, Session, Track};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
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
        let d = unsafe { &mut *h }.router.route(s);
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
