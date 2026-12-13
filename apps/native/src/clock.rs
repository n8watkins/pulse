//! The clock the panel's code reads. On Windows it is `std::time::Instant`;
//! in the web demo (`apps/pulse-web-demo`, which compiles the panel's code
//! for `wasm32-unknown-unknown`) it is [`web::Instant`], because
//! `std::time::Instant::now` panics there. `web-time` is the demo crate's
//! dependency only: this app's manifest and lockfile do not name it.

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web::Instant;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::ops::{Add, AddAssign, Sub};
    use std::time::Duration;

    /// The browser's clock (`web_time`) starts when the page loads, and an
    /// instant before that cannot be made. The panel looks back over its
    /// history (the sample's first readings are two minutes old when it
    /// starts), so this clock reads two days ahead of the browser's.
    const AHEAD: Duration = Duration::from_secs(2 * 24 * 60 * 60);

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Instant(web_time::Instant);

    impl Instant {
        pub fn now() -> Self {
            Self(web_time::Instant::now() + AHEAD)
        }

        pub fn elapsed(&self) -> Duration {
            Self::now().saturating_duration_since(*self)
        }

        pub fn duration_since(&self, earlier: Self) -> Duration {
            self.0.duration_since(earlier.0)
        }

        pub fn saturating_duration_since(&self, earlier: Self) -> Duration {
            self.0.saturating_duration_since(earlier.0)
        }

        pub fn checked_duration_since(&self, earlier: Self) -> Option<Duration> {
            self.0.checked_duration_since(earlier.0)
        }

        pub fn checked_add(&self, d: Duration) -> Option<Self> {
            self.0.checked_add(d).map(Self)
        }

        pub fn checked_sub(&self, d: Duration) -> Option<Self> {
            self.0.checked_sub(d).map(Self)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Self;
        fn add(self, d: Duration) -> Self {
            Self(self.0 + d)
        }
    }

    impl AddAssign<Duration> for Instant {
        fn add_assign(&mut self, d: Duration) {
            self.0 += d;
        }
    }

    impl Sub<Duration> for Instant {
        type Output = Self;
        fn sub(self, d: Duration) -> Self {
            Self(self.0 - d)
        }
    }

    impl Sub for Instant {
        type Output = Duration;
        fn sub(self, other: Self) -> Duration {
            self.0 - other.0
        }
    }
}
