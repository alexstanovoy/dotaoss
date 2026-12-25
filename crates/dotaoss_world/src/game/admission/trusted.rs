//! Commands of whoever runs the world, taken without asking whether a seat may give them: for tests, benchmarks and outside
//! harnesses. A released server has none of this.

use crate::game::delay::ReleasedOrder;
use crate::game::{Command, Event, World};

/// A command that is no player's request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedCommand(Command);

impl From<Command> for TrustedCommand {
    fn from(cmd: Command) -> Self {
        Self(cmd)
    }
}

impl World {
    /// One tick of the match: every command taken in the order given, then
    /// [`World::step`]. Commands are trusted simulation inputs, not player
    /// requests: use [`DelayLine`](crate::game::DelayLine) for untrusted orders. A completed
    /// Map2 ignores commands and advances no further.
    pub fn advance_trusted(&mut self, cmds: &[TrustedCommand]) -> Vec<Event> {
        self.advance_commands(
            cmds.iter().map(|TrustedCommand(cmd)| ReleasedOrder {
                recorded: None,
                cmd: cmd.clone(),
                ability: None,
            }),
            false,
            true,
            None,
        )
    }
}
