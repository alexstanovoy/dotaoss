//! What Enchantress's client is told, read off live Dota 7.42a (build 7029) with `GetCastRange`,
//! `GetAbsOrigin`, `IsCurrentlyVerticalMotionControlled`, and `GetAbilityByIndex`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{SeatHandle, TestServer};

use super::ench_passive_vs;

fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    view.abilities
        .iter()
        .filter(|button| button.visible())
        .filter_map(|button| button.id.key())
        .collect()
}

/// 500, 600, 700 and 800 by rank on live.
#[test]
#[ignore = "pv3 RED: the view tells the cast range of an ability's first rank: 800 on live for Enchant at rank 4, 500 in dotaoss"]
fn enchant_tells_the_cast_range_of_its_rank() {
    for (rank, range) in [(1, 500), (4, 800)] {
        let (s, [ench, _]) = ench_passive_vs(HeroId::SVEN, 800, 7, &[(Ab::ENCHANT, rank)]);
        let view = s.view(ench).as_view();
        let enchant = view.abilities.iter().find(|a| a.id == Ab::ENCHANT);
        let told = enchant.expect("Enchant is on the bar").range();
        assert_eq!(told, Some(range), "at rank {rank}");
    }
}

/// Live Dota 7029: without Shard or Scepter, Enchantress shows only her 4 base abilities; Sproink
/// and Little Friends are hidden until granted.
#[test]
fn enchantress_ability_bar_hides_shard_and_scepter_abilities_at_spawn() {
    let (s, [ench, _]) = ench_passive_vs(HeroId::SVEN, 800, 1, &[]);
    assert_eq!(
        bar(&s, ench),
        [
            "enchantress_impetus",
            "enchantress_enchant",
            "enchantress_natures_attendants",
            "enchantress_untouchable",
        ]
    );
}
