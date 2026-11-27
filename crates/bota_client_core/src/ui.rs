//! The parts of a front end that draw or smooth motion: they use floats and
//! so sit behind the `ui` feature, outside the deterministic client.
#![allow(clippy::float_arithmetic)]

mod app;
mod channel_stop;
mod chat;
mod derive;
mod events;
mod intent;
mod shop;
mod slots;
mod smooth;

#[cfg(test)]
pub(crate) mod tests;

pub use crate::shop::{MAX_QUICK_BUY_TARGETS, PurchaseAvailability, QuickBuyQueue};
pub use app::*;
pub use channel_stop::*;
pub use chat::*;
pub use derive::*;
pub use intent::*;
pub use slots::*;
pub use smooth::*;
