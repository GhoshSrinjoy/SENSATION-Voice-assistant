//! Latest-frame semantics for asynchronous camera and offline map workers.
//! Times are capture timestamps in milliseconds on the same monotonic clock.
//! This is an offline context interface with no crossing or collision decisions.
use super::Decision;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Crossing,
    Steps,
    Lights,
    Rails,
    Street,
    Stop,
}
impl Feature {
    pub fn key(self) -> &'static str {
        match self {
            Feature::Crossing => "crossing",
            Feature::Steps => "steps",
            Feature::Lights => "lights",
            Feature::Rails => "rails",
            Feature::Street => "street",
            Feature::Stop => "stop",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub captured_ms: u64,
    pub person_count: u16,
    pub car_count: u16,
}
#[derive(Clone, Copy, Debug)]
pub struct MapHint {
    pub fix_ms: u64,
    pub feature: Feature,
    pub horizontal_error_m: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Context {
    Camera(Frame),
    Mapped(Feature),
    NoFreshEvidence,
    OtherTool,
}
pub struct Latest {
    frame: Option<Frame>,
    hint: Option<MapHint>,
    max_frame_age_ms: u64,
    max_fix_age_ms: u64,
    max_error_m: f32,
}
impl Latest {
    pub fn new(max_frame_age_ms: u64, max_fix_age_ms: u64, max_error_m: f32) -> Self {
        Self {
            frame: None,
            hint: None,
            max_frame_age_ms,
            max_fix_age_ms,
            max_error_m,
        }
    }
    pub fn frame(&mut self, now: u64, x: Frame) {
        if x.captured_ms <= now && self.frame.is_none_or(|old| x.captured_ms > old.captured_ms) {
            self.frame = Some(x)
        }
    }
    pub fn mapped(&mut self, now: u64, x: MapHint) {
        if x.fix_ms <= now && self.hint.is_none_or(|old| x.fix_ms > old.fix_ms) {
            self.hint = Some(x)
        }
    }
    pub fn lookup(&self, now: u64, q: &Decision) -> Context {
        if q.status != "propose" {
            return Context::OtherTool;
        }
        match q.tool.as_str() {
            "look" => self
                .frame
                .filter(|f| {
                    now.checked_sub(f.captured_ms)
                        .is_some_and(|age| age <= self.max_frame_age_ms)
                })
                .map_or(Context::NoFreshEvidence, Context::Camera),
            "ahead" => self
                .hint
                .filter(|m| {
                    now.checked_sub(m.fix_ms)
                        .is_some_and(|age| age <= self.max_fix_age_ms)
                        && m.horizontal_error_m.is_finite()
                        && m.horizontal_error_m >= 0.
                        && m.horizontal_error_m <= self.max_error_m
                        && (q.argument.is_empty() || q.argument == m.feature.key())
                })
                .map_or(Context::NoFreshEvidence, |m| Context::Mapped(m.feature)),
            _ => Context::OtherTool,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(t: &str, a: &str) -> Decision {
        Decision {
            tool: t.into(),
            argument: a.into(),
            score: 1.,
            status: "propose",
            raw: t.into(),
        }
    }
    #[test]
    fn separate_sources() {
        let mut state = Latest::new(150, 2000, 12.);
        let ask = request("ahead", "steps");
        let look = request("look", "");
        state.mapped(
            1000,
            MapHint {
                fix_ms: 900,
                feature: Feature::Steps,
                horizontal_error_m: 6.,
            },
        );
        assert!(matches!(
            state.lookup(1050, &ask),
            Context::Mapped(Feature::Steps)
        ));
        assert!(matches!(
            state.lookup(1050, &look),
            Context::NoFreshEvidence
        ));
        assert!(matches!(
            state.lookup(1050, &request("ahead", "crossing")),
            Context::NoFreshEvidence
        ));
        state.frame(
            1050,
            Frame {
                captured_ms: 1050,
                person_count: 1,
                car_count: 0,
            },
        );
        state.frame(
            1080,
            Frame {
                captured_ms: 900,
                person_count: 4,
                car_count: 3,
            },
        );
        state.frame(
            1100,
            Frame {
                captured_ms: 1300,
                person_count: 3,
                car_count: 4,
            },
        );
        assert!(matches!(
            state.lookup(1100, &look),
            Context::Camera(Frame {
                person_count: 1,
                ..
            })
        ));
        assert!(matches!(
            state.lookup(1201, &look),
            Context::NoFreshEvidence
        ));
        state.mapped(
            1234,
            MapHint {
                fix_ms: 1200,
                feature: Feature::Steps,
                horizontal_error_m: f32::NAN,
            },
        );
        assert!(matches!(state.lookup(1300, &ask), Context::NoFreshEvidence));
        assert!(matches!(
            state.lookup(1300, &request("shutdown", "")),
            Context::OtherTool
        ));
    }
    #[test]
    fn expiry() {
        let mut state = Latest::new(100, 1200, 10.);
        state.mapped(
            1000,
            MapHint {
                fix_ms: 1000,
                feature: Feature::Crossing,
                horizontal_error_m: 8.,
            },
        );
        assert!(matches!(
            state.lookup(2201, &request("ahead", "crossing")),
            Context::NoFreshEvidence
        ))
    }
}
