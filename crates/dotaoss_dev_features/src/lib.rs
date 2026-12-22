//! Development-only dependency of every crate of this workspace: it enables one set of features of third-party dependencies
//! for all test builds, so that each dependency is compiled once whatever crate is tested. Its only code is [`hang_guard`].

#![forbid(unsafe_code)]

use std::time::Duration;

/// How long a test waits for something that must happen before it calls the wait a hang.
///
/// The only wall-clock time a test may name (`tools/no_wall_clock_tests.py`): it ends a deadlock and never decides a
/// result, because no working test comes near it, however busy the machine is.
#[must_use]
pub const fn hang_guard() -> Duration {
    const LIMIT: Duration = Duration::from_secs(600);
    const {
        assert!(
            LIMIT.as_secs() >= 60,
            "a busy machine takes this long without any hang"
        )
    };
    LIMIT
}
