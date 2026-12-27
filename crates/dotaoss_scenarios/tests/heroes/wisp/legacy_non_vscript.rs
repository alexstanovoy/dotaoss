//! Legacy Io / Wisp tests that genuinely require non-VScript-exportable harness features:
//! `.with_fog()` (`relocate_warnings`), Ability Draft (`DraftedKit`), `Cheat::ResetHero`,
//! and Tempest Double mutual-tether recursion guard.

use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::WISP)
}

#[test]
fn relocate_self_cast_warns_enemies_at_fountain_without_revealing_origin() {
    let (mut s, [io, foe]) = arena_fog([me().level(6).learn(Ab::WISP_RELOCATE, 1), pudge_at(3500)]);
    let fountain = dotaoss_core::fountain_landing_aim(
        dotaoss_core::map_of(dotaoss_core::DOTA_ID),
        Team::Radiant,
    );
    s.hero(io).cast_on(Ab::WISP_RELOCATE, io).until_cast();
    s.advance(0.2.s());
    assert!(s.entity_of(foe, io).is_none());
    let warnings = &s.view_of(foe).relocate_warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].destination, fountain);
}

#[test]
fn wisp_crowded_ability_draft_keeps_sub_abilities_castable_and_resets() {
    let (mut s, [io, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [Ab::WISP_TETHER, Ab::WISP_SPIRITS, Ab::RAZE_NEAR],
                Ab::FALSE_PROMISE,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
            DraftedKit::from_picks(
                SlotId::of::<2>(),
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(30)
                .skills(&[
                    (Ab::WISP_TETHER, 1),
                    (Ab::WISP_SPIRITS, 1),
                    (Ab::RAZE_NEAR, 1),
                    (Ab::FALSE_PROMISE, 1),
                ])
                .shard()
                .scepter(),
            pudge_at(1200),
            Seat::rad(Hero::SVEN).east(175),
        ])
        .build();
    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));
    // Break Tether is locked for a moment after the cast.
    s.advance(1.s());
    s.hero(io).cast(Ab::WISP_TETHER_BREAK).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER));
    s.hero(io)
        .cast(Ab::WISP_SPIRITS_IN)
        .until_cast()
        .cast(Ab::WISP_SPIRITS_OUT)
        .until_cast();
    let io_pos = s.view(io).pos;
    s.hero(io).cast_on(Ab::RAIN_OF_DESTINY, io_pos).until_cast();
    assert!(s.ground_zone_count(io, Ab::RAIN_OF_DESTINY) >= 1);

    s.hero(io).reset_hero();
    s.expect_no_effect(io, Ef::WISP_TETHER);
}

#[test]
fn wisp_mutual_tether_with_tempest_double_does_not_loop() {
    let (mut s, [io, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [Ab::WISP_TETHER, Ab::FIREBLAST, Ab::FADE_BOLT],
                Ab::TEMPEST_DOUBLE,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            me().at(ARENA_WEST)
                .level(30)
                .skills(&[(Ab::WISP_TETHER, 1), (Ab::TEMPEST_DOUBLE, 1)])
                .talent(TalentSlot::of::<6>()),
            pudge_at(250).level(30).passive(),
        ])
        .build();
    s.hero(io)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(150))
        .until_cast();
    let main_id = s.view(io).id;
    let double = s.require_unit(io, |u| {
        u.id != main_id && u.hero == Some(Hero::WISP) && !u.is_illusion
    });
    s.unit(double).stop();
    s.hero(io).cast_on(Ab::WISP_TETHER, double).until_cast();
    s.unit(double).cast_on(Ab::WISP_TETHER, io).until_cast();

    let log = s.measure(io, |s| {
        s.hero(io).attack(foe).until_hit().stop();
        s.advance(0.6.s());
    });
    let io_hits = log.damaged(foe).by_source_seat(io).amounts();
    let double_hits = log.damaged(foe).by_source(double.id()).amounts();
    assert!(!io_hits.is_empty());
    assert!(
        !double_hits.is_empty() && double_hits.len() <= 2,
        "{double_hits:?}"
    );
}
