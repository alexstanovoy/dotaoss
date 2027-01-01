//! The crate as its users see it: a live stream, a log, and both over what goes wrong.

mod chaos;
#[cfg(feature = "log-write")]
mod damage;
mod live;
#[cfg(feature = "log-write")]
mod log;
mod tools;
mod world;
