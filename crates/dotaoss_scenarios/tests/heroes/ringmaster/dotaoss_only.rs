//! What the client is told of Ringmaster beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: whom the Wheel of Wonder draws in is still told as merely looking at it: live Dota 7029 shows modifier_ringmaster_wheel_mesmerize_pull, dotaoss modifier_ringmaster_wheel_mesmerize_facing"]
fn whom_the_wheel_draws_in_is_told_as_drawn_and_not_as_looking() {
    let (mut s, [rm, lina]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(12)
            .learn(Ab::WHEEL_OF_WONDER, 2)
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(700, 350)
            .facing(arena_east(700))
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(700))
        .until_cast();
    s.advance(2.s());
    s.observe(lina).silenced.assert_true();
    let spells: Vec<_> = s
        .view(lina)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("mesmerize"))
        .collect();
    assert_eq!(spells, ["modifier_ringmaster_wheel_mesmerize_pull"]);
}
