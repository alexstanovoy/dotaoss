//! Legacy non-VScript coverage preserved from the previous suite: Clinkz abilities on a non-Clinkz
//! Ability Draft body. These scenarios use fog of war, Ability Draft, buildings or gold, which the
//! live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot replay, so they run in dotaoss
//! only.

use dotaoss_proto::{AbilityId as Ab, DraftedKit, EffectId as Ef, HeroId, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, SeatSpec, TestServer, arena_east};

#[test]
fn clinkz_abilities_work_on_non_clinkz_body_in_ability_draft() {
    let (mut s, [sven, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId::of::<0>(),
                vec![
                    Ab::STRAFE,
                    Ab::SEARING_ARROWS,
                    Ab::DEATH_PACT,
                    Ab::SKELETON_WALK,
                ],
            ),
            DraftedKit::new(
                SlotId::of::<1>(),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1500)),
        ])
        .build();
    assert_eq!(
        (
            s.view(sven).ability_level(Ab::BURNING_BARRAGE),
            s.view(sven).ability_level(Ab::BURNING_ARMY)
        ),
        (Some(1), Some(1))
    );
    let as0 = s.view(sven).attack_speed;
    s.hero(sven)
        .hold()
        .cast(Ab::SKELETON_WALK)
        .until_cast()
        .hold()
        .cast(Ab::STRAFE)
        .until_cast()
        .hold();
    s.expect_effect(sven, Ef::CLINKZ_STRAFE);
    assert_eq!(
        s.view(sven).attack_speed - as0,
        dotaoss_proto::Fixed::from_int(240)
    );
    s.wait_until(1.s(), "drafted SW invis", |s| s.view(sven).is_invisible());
}
