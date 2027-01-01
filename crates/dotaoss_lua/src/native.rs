//! Native execution and source loading. The core binding uses neither threads nor filesystem access.

use std::path::Path;
#[doc(hidden)]
pub mod cli;
mod pack;
mod selection;
pub use dotaoss_bot_sdk::play::{AtomicOutput, ReplayOutput};
pub use pack::{DraftOutcome, Pack, prepare_activity_profiles};
pub use selection::{LobbyLink, prepare_team_lobby};
mod live;
mod refeed;
pub use refeed::{RefeedOutcome, refeed, refeed_fixed_team, refeed_team};
mod worker;
pub use live::{TeamOutcome, play_team, play_team_recorded};
pub use worker::{
    DEFAULT_INITIALIZATION_FUEL, DEFAULT_MAX_WORKERS, FailureLedger, HeroSelection,
    MAX_INITIALIZATION_FUEL, NativeConfig, NativeError, NativeTeam,
};

use crate::{BindingError, BotSeat, Limits, ModuleBank};
use dotaoss_client_sdk::Seated;

pub const WORKER_STACK_SIZE: usize = crate::RECOMMENDED_STACK_BYTES;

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
        seated.slot.index() >= 10
            || !seats.iter().any(|seat| seat.slot == seated.slot)
            || connections[..index]
                .iter()
                .any(|(_, other)| other.slot == seated.slot)
    }) {
        return Err(std::io::Error::other(slot_error));
    }
    Ok(())
}

use dotaoss_bot_sdk::orders::{Delivery, delivery};

#[cfg(target_os = "linux")]
mod files;
#[cfg(all(test, unix))]
mod loader_tests;
// Linux has the stricter loader of its own, and builds this one to test it.
#[cfg(all(unix, any(test, not(target_os = "linux"))))]
mod portable_files;
#[cfg(unix)]
mod source_rules;
#[cfg(unix)]
mod timing_profiles;

/// Preloads regular Lua files into an immutable-ready bank. Only setup performs filesystem I/O.
/// Descendants of a root may contain neither symlinks nor submounts. Linux requires openat2 and trusted procfs; other Unix
/// platforms open each entry from its directory, and refuse one that was replaced between its check and its opening.
pub fn load_modules(
    pack: &Path,
    runtime: Option<&Path>,
    limits: Limits,
) -> Result<ModuleBank, BindingError> {
    #[cfg(unix)]
    {
        #[cfg(target_os = "linux")]
        use files as loader;
        #[cfg(not(target_os = "linux"))]
        use portable_files as loader;
        let mut bank = loader::load(pack, runtime, limits, source_rules::MAX_ENTRIES)?;
        timing_profiles::populate(&mut bank, runtime)?;
        bank.prepare_workshop();
        Ok(bank)
    }
    #[cfg(not(unix))]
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
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{NavTarget, Order, Team, Vec2};

    #[test]
    fn every_host_sends_an_order_once_and_holds_back_body_orders_without_a_hero() {
        let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let session = &mut sessions[0];
        let walk = IssuedOrder::hero(Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(100, 0)),
        });
        assert_eq!(delivery(session, walk.clone()), Delivery::Send);
        crate::test_support::issue(session, walk.clone());
        assert_eq!(delivery(session, walk.clone()), Delivery::Repeat);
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
            target: NavTarget::Pos(Vec2::from_ints(0, 100)),
        });
        assert_eq!(delivery(session, elsewhere), Delivery::Bodiless);
    }
}
