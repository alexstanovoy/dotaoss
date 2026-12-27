//! What the client is told about Helm of the Dominator: how far Dominate reaches with an Aether
//! Lens and the stat row of `modifier_dominated`. Every value below was read off live Dota 7.42a
//! (build 7029).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
#[ignore = "pv3 RED: Helm of the Dominator told reach omits Aether Lens cast range bonus (live 7029: 900; dotaoss: 700)"]
fn helm_of_the_dominator_reach_includes_an_aether_lens() {
    let (mut s, [mars]) =
        TestServer::arena([Seat::rad(HeroId::MARS).item("item_helm_of_the_dominator")]).build();
    let reach = |s: &TestServer| {
        s.view(mars)
            .item("item_helm_of_the_dominator")
            .range()
            .unwrap()
    };
    assert_eq!(reach(&s), 700);
    s.hero(mars).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 900);
}

#[test]
#[ignore = "pv3 RED: modifier_dominated has no stat row for its creep bonuses (live 7029: +25 dmg, +4 armor, +12 HP regen, +4 MP regen; dotaoss: None)"]
fn dominated_has_a_stat_row_for_its_bonuses() {
    // EffectId(231) is `modifier_dominated`: +25 damage, +4 armor, +12 HP regen, +4 mana regen.
    let row = effect_stat(
        EffectId(231),
        &Laying::unbonused(0).with_item(item("item_helm_of_the_dominator"), 1, 0),
    );
    assert_eq!(
        row.map(|s| (
            s.delta.damage,
            s.delta.armor_tenths,
            s.delta.hp_regen_hundredths,
            s.delta.mana_regen_hundredths,
        )),
        Some((25, 40, 1200, 400))
    );
}
