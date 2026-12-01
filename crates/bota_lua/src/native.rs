//! Native execution and source loading. The core binding uses neither threads nor filesystem access.

use std::path::Path;
#[doc(hidden)]
pub mod cli;
mod lobby;
#[cfg(feature = "local-arena")]
#[path = "local_arena.rs"]
pub mod local_arena;
pub use lobby::{LobbyLink, prepare_team_lobby};
mod output;
pub use output::AtomicOutput;
mod play;
mod refeed;
pub use refeed::{RefeedOutcome, refeed, refeed_fixed_team, refeed_team};
mod worker;
pub use play::{TeamOutcome, play_team, play_team_recorded};
pub use worker::{
    DEFAULT_INITIALIZATION_FUEL, FailureLedger, HeroSelection, MAX_INITIALIZATION_FUEL,
    NativeConfig, NativeError, NativeTeam,
};

use crate::{BindingError, BotSeat, Limits, ModuleBank};
use bota_client_core::{ClientSession, IssuedOrder, Seated};

const WORKER_STACK_SIZE: usize = 16 << 20;

fn validate_seat_slots<T>(
    connections: &[(T, Seated)],
    seats: &[BotSeat],
    length_error: &str,
    slot_error: &str,
) -> std::io::Result<()> {
    if connections.is_empty() || connections.len() != seats.len() {
        return Err(std::io::Error::other(length_error));
    }
    if connections.iter().enumerate().any(|(index, (_, seated))| {
        seated.slot.0 >= 10
            || !seats.iter().any(|seat| seat.slot == seated.slot)
            || connections[..index]
                .iter()
                .any(|(_, other)| other.slot == seated.slot)
    }) {
        return Err(std::io::Error::other(slot_error));
    }
    Ok(())
}

/// What a seat does with an order its script issued. Every host filters through this one rule, so a live match, its
/// re-feed and a local arena keep the same request ledger and predictions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delivery {
    Send,
    /// The order needs the seat's hero, which the seat does not have now.
    Bodiless,
    /// The ledger already holds this request, so sending it again changes nothing.
    Repeat,
}

fn delivery(session: &ClientSession, order: IssuedOrder) -> Delivery {
    let retained_body = session
        .own_player()
        .is_some_and(|player| player.unit.is_some());
    if session.own_hero().is_none()
        && order.unit.is_none()
        && bota_core::order_waits_for_hero(order.order, retained_body)
    {
        Delivery::Bodiless
    } else if session.ledger().repeats(order) {
        Delivery::Repeat
    } else {
        Delivery::Send
    }
}

#[cfg(target_os = "linux")]
mod files;
#[cfg(target_os = "linux")]
mod timing_profiles;

/// Preloads regular Lua files into an immutable-ready bank. Only setup performs filesystem I/O.
/// Linux requires openat2 and trusted procfs; descendants may contain neither symlinks nor submounts.
pub fn load_modules(
    pack: &Path,
    runtime: Option<&Path>,
    limits: Limits,
) -> Result<ModuleBank, BindingError> {
    #[cfg(target_os = "linux")]
    {
        let mut bank = files::load(pack, runtime, limits)?;
        timing_profiles::populate(&mut bank, runtime)?;
        bank.prepare_workshop();
        Ok(bank)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pack, runtime, limits);
        Err(BindingError::Configuration(
            "secure directory loading is unavailable on this platform",
        ))
    }
}

/// Independent entropy for hash keys and the script random stream.
pub fn random_keys() -> Result<crate::Keys, NativeError> {
    let mut entropy = [0u8; 24];
    getrandom::fill(&mut entropy)
        .map_err(|_| NativeError::Setup("interpreter entropy is unavailable".to_owned()))?;
    let word = |index| {
        u64::from_le_bytes(
            entropy[index..index + 8]
                .try_into()
                .expect("eight entropy bytes"),
        )
    };
    Ok(crate::Keys {
        hash: [word(0), word(8)],
        random: word(16),
    })
}

#[cfg(test)]
mod tests {
    use super::{Delivery, delivery};
    use crate::test_support as support;
    use bota_client_core::IssuedOrder;
    use bota_proto::{Order, Target, Team, Vec2};

    #[test]
    fn every_host_sends_an_order_once_and_holds_back_body_orders_without_a_hero() {
        let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let session = &mut sessions[0];
        let walk = IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(100, 0)),
        });
        assert_eq!(delivery(session, walk), Delivery::Send);
        session.issue(walk).expect("issue");
        assert_eq!(delivery(session, walk), Delivery::Repeat);
        let hero = session.own_hero().expect("hero").id;
        // The hero dies: its body leaves the view and the seat's player has none.
        support::advance(session, |view| {
            view.units.retain(|unit| unit.id != hero);
            for player in &mut view.players {
                player.unit = player.unit.filter(|&unit| unit != hero);
            }
        });
        assert!(session.own_hero().is_none());
        let elsewhere = IssuedOrder::hero(Order::Move {
            target: Target::Pos(Vec2::from_ints(0, 100)),
        });
        assert_eq!(delivery(session, elsewhere), Delivery::Bodiless);
    }
}
