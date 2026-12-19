//! Who may watch a match without a seat's key.

use std::fmt;
use std::str::FromStr;

/// Who may watch without a seat's key. A spectator with a seat's key always
/// watches live through that seat's eyes and is told its orders, whatever
/// this says; nobody else is ever told an order live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spectators {
    /// Nobody: a spectator's `Hello` without a seat's key is refused.
    Off,
    /// Anyone, live: the whole map, or a side's fog, never an order. It shows
    /// a player everything the other side does, so it is for local tools.
    Open,
}

impl FromStr for Spectators {
    type Err = String;

    fn from_str(value: &str) -> Result<Spectators, String> {
        match value {
            "off" => Ok(Spectators::Off),
            "open" => Ok(Spectators::Open),
            _ => Err(format!("'{value}' is none of off, open")),
        }
    }
}

impl fmt::Display for Spectators {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Spectators::Off => write!(f, "off"),
            Spectators::Open => write!(f, "open"),
        }
    }
}
