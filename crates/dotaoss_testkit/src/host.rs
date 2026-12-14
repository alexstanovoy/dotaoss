//! Host-side server/wire testing helpers isolated behind `feature = "host"`.

pub use dotaoss_server::game_loop::{MatchEnd, MemoryHost, ServerOpts};
pub use dotaoss_wire as wire;
