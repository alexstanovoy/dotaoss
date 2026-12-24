//! What the client is told of Warlock beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: the burn of a Chaotic Offering golem is not told on whom it burns: live Dota 7029 shows modifier_warlock_golem_permanent_immolation_debuff for half a second at a time, dotaoss nothing"]
fn the_burn_of_a_golem_shows_on_whom_it_burns() {
    let (mut s, [warlock, sven]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .learn(Ab::CHAOTIC_OFFERING, 1),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(400))
        .until_cast();
    s.advance(1500.ms());
    // Control: the golem is there, and burns and beats him.
    s.observe(sven).alive.assert_true();
    assert!(s.view(sven).hp < s.view(sven).max_hp, "unhurt");
    let burns: Vec<_> = s
        .view(sven)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("golem"))
        .collect();
    assert_eq!(
        burns,
        ["modifier_warlock_golem_permanent_immolation_debuff"]
    );
}
