//! The engine of SENSATION: maps, positions, ways, warnings, tracks and commands. It works offline and needs no Python.
//! `include/sensation.h` describes the same for C and every other language.
mod clock;
pub mod ffi;
pub mod fusion;
pub mod guide;
pub mod map;
pub mod place;
pub mod places;
pub mod prepare;
pub mod route;
mod router;
pub mod scene;
pub mod sight;
mod slots;
pub mod tracking;
pub mod way;
pub mod wish;
pub use router::{Decision, Router, free_mib};
pub use wish::{Wish, wish};
use std::io;
use std::path::Path;
pub use tracking::{Detection, FrameError, LatestFrame, MAX_BOXES, Profile, Track, Tracker};

/// One session per independent video stream. Use separate sessions for parallel workers.
pub struct Session {
    pub router: Router,
    tracker: Tracker,
    profile: Profile,
}
impl Session {
    pub fn new(models: Option<&Path>, ram_mib: Option<u64>, fps: u32) -> io::Result<Self> {
        let ram = ram_mib
            .or_else(|| std::env::var("SENSATION_RAM_MIB").ok()?.parse().ok())
            .unwrap_or_else(free_mib);
        let profile = Profile::new(fps, ram)
            .map_err(|_| io::Error::other("FPS must be between 1 and 120"))?;
        Ok(Self {
            router: Router::open(models, Some(ram))?,
            tracker: Tracker::default(),
            profile,
        })
    }
    pub fn width(&self) -> u32 {
        self.profile.width()
    }
    pub fn reset(&mut self) {
        self.tracker.reset()
    }
    /// See `Tracker::pace`.
    pub fn pace(&mut self, ms_per_frame: u64) {
        self.tracker.pace(ms_per_frame)
    }
    pub fn update(
        &mut self,
        now: u64,
        captured: u64,
        boxes: &[Detection],
    ) -> Result<&[Track], FrameError> {
        let result = self.tracker.update(now, captured, boxes);
        if result.is_ok() || matches!(result, Err(FrameError::Stale)) {
            self.profile.observe(now - captured)
        }
        result
    }
}
