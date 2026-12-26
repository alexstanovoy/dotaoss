//! What the client is told about Spectre: ability bar metadata read off live Dota 7029.

use dotaoss_scenarios::helpers::prelude::*;

#[test]
fn dispersion_shard_tells_50_mana_cost_in_view() {
    // Live Dota 7029: `spectre_dispersion` reports 0 mana cost without Aghanim's Shard and 50 mana
    // cost once Aghanim's Shard is granted.
    let (mut s, [spec, _foe]) = arena_of([
        Seat::rad(Hero::SPECTRE)
            .level(10)
            .learn(Ab::DISPERSION, 4)
            .held()
            .no_auto_attack(),
        dire(Hero::LION, 500).held().no_auto_attack(),
    ]);
    // Control: without Shard, Dispersion is passive with 0 mana cost.
    assert_eq!(s.view(spec).ability(Ab::DISPERSION).mana_cost(), Some(0));

    s.hero(spec).shard();
    s.advance(100.ms());
    assert_eq!(s.view(spec).ability(Ab::DISPERSION).mana_cost(), Some(50));
}
