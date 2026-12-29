//! When something visible is fetched again.

use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(3);
/// Large repos take longer, so the interval grows with them.
const REST: u32 = 10;

#[derive(Default)]
pub struct Timer {
    started: Option<Instant>,
    next: Option<Instant>,
}

impl Timer {
    /// `true` if it should be fetched now.
    pub fn start(&mut self) -> bool {
        let now = Instant::now();
        if self.started.is_some() || self.next.is_some_and(|t| now < t) {
            return false;
        }
        self.started = Some(now);
        true
    }

    pub fn finish(&mut self) {
        let took = self.started.take().map_or(Duration::ZERO, |t| t.elapsed());
        self.next = Some(Instant::now() + REFRESH.max(took * REST));
    }

    /// Fetch again as soon as possible.
    pub fn hurry(&mut self) {
        self.next = None;
    }
}
