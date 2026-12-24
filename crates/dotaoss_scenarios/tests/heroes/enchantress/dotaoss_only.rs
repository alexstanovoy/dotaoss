//! What Enchantress's client is told, read off live Dota 7.42a (build 7029) with `GetCastRange`.

use dotaoss_proto::{AbilityId as Ab, HeroId};

use super::ench_passive_vs;

/// 500, 600, 700 and 800 by rank on live.
#[test]
#[ignore = "pv3 RED: the view tells the cast range of an ability's first rank: 800 on live for Enchant at rank 4, 500 in dotaoss"]
fn enchant_tells_the_cast_range_of_its_rank() {
    for (rank, range) in [(1, 500), (4, 800)] {
        let (s, [ench, _]) = ench_passive_vs(HeroId::SVEN, 800, 7, &[(Ab::ENCHANT, rank)]);
        let view = s.view(ench).as_view();
        let enchant = view.abilities.iter().find(|a| a.id == Ab::ENCHANT);
        let told = enchant.expect("Enchant is on the bar").range;
        assert_eq!(told, Some(range), "at rank {rank}");
    }
}
