//! Whole matches as a host of bots plays them: scripts think over what their seat was told, the host's delivery filter
//! and order ledger decide what is sent, and the world decides what becomes of it.

#![forbid(unsafe_code)]

#[path = "../support/mod.rs"]
mod support;

mod courier_errands;
mod location_visibility;
mod unsent_orders;
