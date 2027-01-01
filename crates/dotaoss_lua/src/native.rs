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
    DEFAULT_INITIALIZATION_FUEL, FailureLedger, HeroSelection, MAX_INITIALIZATION_FUEL,
    NativeConfig, NativeError, NativeTeam,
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
#[cfg(all(unix, not(target_os = "linux")))]
mod portable_files;
#[cfg(unix)]
mod timing_profiles;

/// Preloads regular Lua files into an immutable-ready bank. Only setup performs filesystem I/O.
/// Linux requires openat2 and trusted procfs; descendants may contain neither symlinks nor submounts. Other Unix platforms
/// refuse the same kinds of source, but cannot detect a directory replaced while it is being loaded.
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
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let mut bank = portable_files::load(pack, runtime, limits)?;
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
