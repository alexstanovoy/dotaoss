use std::fmt::Debug;

use bota_proto::WorldView;

/// Compare the scenario's view facts by their stable roles (seat, map location,
/// or hero) because live and replay assign handles independently.
pub fn assert_team_view<T: Debug + PartialEq>(
    live: &WorldView,
    replayed: &WorldView,
    facts: impl Fn(&WorldView) -> T,
) {
    assert_eq!(live.tick, replayed.tick, "different snapshot ticks");
    assert_eq!(
        facts(replayed),
        facts(live),
        "team view at tick {}",
        live.tick
    );
}
