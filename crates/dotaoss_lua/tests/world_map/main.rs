#![cfg_attr(test, allow(clippy::unwrap_used))]

#[path = "../support/mod.rs"]
mod support;

mod auxiliary;
mod defaults;
mod environment_queries;
mod glyph_queries;
mod lane_desire_queries;
mod lane_front;
mod laning;
mod match_play;
mod structure_queries;
mod tree_queries;
