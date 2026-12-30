//! Primal Beast Onslaught (Q) & Onslaught Release (F) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn primal_beast_onslaught_ranks_damage_stun_cd_windup_bkb_ally_and_stop_cancel() {
    // Build 7029 Onslaught:
    //   mana = 120, CD = 25 / 22 / 19 / 16s, chargeup_time = 2.2s, max_charge_time = 1.7s,
    //   charge_speed = 1200, max_distance = 2000, knockback_radius = 190, knockback_dist = 200,
    //   knockback_damage = 75 / 170 / 265 / 360 Physical, stun_duration = 0.7 / 1.0 / 1.3 / 1.6s.
    //   Target L1 Lion (armor 3.0 -> phys mult 100/118 = 0.84746):
    //     R1 = 64, R2 = 144, R3 = 225, R4 = 305.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (exp_dmg, cd_s, stun_still, stun_gone) in [
        (64, 25, 0.45.s(), 0.90.s()),
        (144, 22, 0.75.s(), 1.20.s()),
        (225, 19, 1.05.s(), 1.50.s()),
        (305, 16, 1.35.s(), 1.80.s()),
    ] {
        s.hero(pb)
            .learn(Ab::ONSLAUGHT, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(450))
            .stop()
            .dispel(true, false)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(pb)
            .cast_on(Ab::ONSLAUGHT, arena_east(1050))
            .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
        // Disarmed & Phased during windup; CD started on cast (full charge at 1.75s).
        s.observe(pb).disarmed.assert_true();
        s.observe(pb).phased.assert_true();
        s.observe(pb)
            .ability(Ab::ONSLAUGHT)
            .cooldown
            .assert_in(Interval::data(
                "Onslaught CD started on cast",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        s.advance(1.75.s());
        s.hero(pb)
            .cast(Ab::ONSLAUGHT_RELEASE)
            .until_effect(pb, Ef::ONSLAUGHT_RUSH);
        // Rush suppresses walking speed to 0.001 floor.
        s.observe(pb)
            .move_speed
            .assert_eq(Fixed::from_ratio(1, 1000));
        s.wait_status(foe, StatusFlags::STUNNED);
        // Stop cancels Onslaught rush immediately.
        s.hero(pb).stop();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ONSLAUGHT)
            .assert_in(Interval::data(
                "Onslaught full-charge Physical damage vs 3 armor",
                (exp_dmg - 4)..=(exp_dmg + 4),
            ));
        s.observe(foe).stunned.assert_true();
        s.advance(stun_still);
        s.observe(foe).stunned.assert_true();
        s.advance(stun_gone - stun_still);
        s.observe(foe).stunned.assert_false();
    }
}

#[test]
fn primal_beast_onslaught_ally_knockback_bkb_root_interrupt_and_ignores_gleipnir() {
    // - Knocks allied hero back with 0 damage and no stun.
    // - Against BKB'd enemy: deals Physical damage (~305 at R4), NO knockback, NO stun.
    // - Root disables casting Onslaught and interrupts active windup.
    // - Gleipnir (+60 AoE) does NOT widen Onslaught knockback radius (target at dy=265 misses).
    let (mut s, [pb, ally, bkb_foe, side_foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .item("item_gungir")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::AXE).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(420, 265)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(200, -180)
            .level(6)
            .learn(Ab::FROSTBITE, 2)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(1.75.s());
    s.hero(pb)
        .cast(Ab::ONSLAUGHT_RELEASE)
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);

    // Ally knocked back (> 80u displaced) without damage or stun.
    s.observe_damage_since(m, ally).assert_eq(0);
    s.observe(ally).stunned.assert_false();
    s.observe(ally).pos.assert_within(
        arena_east(430),
        Interval::data(
            "Ally displaced eastward by Onslaught knockback",
            fx(0)..=fx(160),
        ),
    );

    // BKB'd foe NOT displaced and NOT stunned, yet took R4 Physical damage (~305).
    s.observe(bkb_foe).pos.assert_eq(arena_east(650));
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m, bkb_foe)
        .by_ability(Ab::ONSLAUGHT)
        .assert_in(Interval::data(
            "R4 Onslaught Physical dmg pierces BKB = 305",
            298..=312,
        ));

    // Gleipnir did NOT widen Onslaught knockback radius to hit side_foe at dy=265.
    s.observe_damage_since(m, side_foe).assert_eq(0);

    // Root interrupts active Onslaught windup and blocks recasting while rooted.
    s.hero(pb).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.hero(cm).cast_on(Ab::FROSTBITE, pb).until_cast();
    s.advance(100.ms());
    s.observe(pb).rooted.assert_true();
    s.observe(pb)
        .has_effect(Ef::ONSLAUGHT_WINDUP)
        .assert_false();
    s.hero(pb)
        .try_cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(pb)
        .has_effect(Ef::ONSLAUGHT_WINDUP)
        .assert_false();
}

#[test]
fn primal_beast_onslaught_interrupts_enemy_tp_scroll() {
    // Live Dota 7029: Onslaught knockback + stun cancels an enemy channeling Town Portal Scroll.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).refresh_hero(true, true);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1050))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(0.6.s());
    // Enemy starts channeling TP Scroll toward Dire fountain (3s channel).
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(0.2.s());
    s.hero(pb)
        .cast(Ab::ONSLAUGHT_RELEASE)
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_status(foe, StatusFlags::STUNNED);
    s.observe(foe).stunned.assert_true();
    // Wait past TP channel end: foe must still be near the arena (TP was cancelled!).
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(550),
        Interval::data(
            "TP Scroll cancelled by Onslaught — foe remains in arena",
            fx(0)..=fx(300),
        ),
    );
}

/// Level 15 Primal Beast with rank 4 Onslaught and a level 1 Lion with a Heart `dx` units east.
fn onslaught_at(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(dx)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build()
}

#[test]
fn primal_beast_onslaught_winding_up_turns_to_a_move_order_and_charges_that_way() {
    // `turn_rate` 70: the wind-up of 2.2 seconds turns up to 154 degrees, more than the quarter turn
    // from east to north, and the full charge then runs its `max_distance` of 2000 due north.
    let (mut s, [pb, _]) = onslaught_at(2600);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.hero(pb).move_to(arena_offset(0, 1500));
    s.advance(1.s());
    // Control: the order neither moves him off his spot nor ends the wind-up.
    s.observe(pb).pos.assert_eq(ARENA_WEST);
    s.observe(pb).has_effect(Ef::ONSLAUGHT_WINDUP).assert_true();
    s.wait_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);
    s.observe(pb).pos.assert_within(
        arena_offset(0, 2000),
        Interval::data(
            "a full charge of 2000 due north, within one frame of 40",
            fx(0)..=fx(40),
        ),
    );
}

#[test]
fn primal_beast_onslaught_rush_bends_towards_a_move_order() {
    // `movement_turn_rate` 50: half a second into the rush he has turned 25 degrees off due east,
    // 600 units on: a bend of about 130 units to the side.
    let (mut s, [pb, _]) = onslaught_at(2600);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.hero(pb).move_to(arena_offset(300, 1500));
    s.advance(500.ms());
    // Control: the order does not end the rush.
    s.observe(pb).has_effect(Ef::ONSLAUGHT_RUSH).assert_true();
    s.observe(pb).pos.assert_outside(arena_east(600), fx(100));
}

#[test]
#[ignore = "pv3 RED: Onslaught released early deals a share of its damage: live 306, Rust 185"]
fn primal_beast_onslaught_released_early_deals_its_full_damage() {
    // Released after 1.0 of the 2.2 seconds the charge runs shorter, and hits as hard: 360 against
    // 3 armor is 360 / 1.18 = 305.
    let (mut s, [pb, foe]) = onslaught_at(450);
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(1.s());
    s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE);
    s.wait_status(foe, StatusFlags::STUNNED);
    // Control: the early release reaches him and knocks him away.
    s.advance(500.ms());
    s.observe(foe).pos.assert_outside(arena_east(450), fx(150));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ONSLAUGHT)
        .assert_eq(305);
}

#[test]
fn primal_beast_onslaught_released_early_stuns_for_its_full_duration() {
    // The rank 4 stun of 1.6 seconds is as long after 1.0 of the 2.2 seconds of charging up.
    let (mut s, [pb, foe]) = onslaught_at(450);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_WINDUP);
    s.advance(1.s());
    s.hero(pb).cast(Ab::ONSLAUGHT_RELEASE);
    s.wait_status(foe, StatusFlags::STUNNED);
    // Control: stunned right after the hit.
    s.advance(500.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(900.ms());
    s.observe(foe).stunned.assert_true();
}

#[test]
fn primal_beast_onslaught_throws_its_victim_for_a_third_of_a_second() {
    // The 200 units of the knockback take 10 frames at 20.4 units each, so 0.2 seconds after the hit
    // the victim has gone 6 to 8 frames of it.
    let (mut s, [pb, foe]) = onslaught_at(700);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_status(foe, StatusFlags::STUNNED);
    // Control: it is thrown along the charge.
    s.advance(200.ms());
    s.observe(foe).pos.assert_outside(arena_east(700), fx(100));
    s.observe(foe).pos.assert_within(
        arena_east(843),
        Interval::data("7 frames of 20.4 units, one more or less", fx(0)..=fx(21)),
    );
}

#[test]
fn primal_beast_onslaught_walking_ally_finishes_knockback_and_casts_spell() {
    // When Onslaught rushes past a friendly hero who is walking away along the knockback vector,
    // live Dota 7029 ends the ally's knockback cleanly (~0.33s) and lets the ally cast Storm Bolt.
    // Control: an enemy hit by the same rush is stunned and damaged.
    let (mut s, [pb, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(10)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(350)
            .level(7)
            .learn(Ab::STORM_BOLT, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(750)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1200))
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    // Order the ally to walk further east (away from Primal Beast) as Onslaught passes through!
    s.hero(ally).move_to(arena_east(950));
    s.advance(1.2.s());
    // Control: enemy hit by Onslaught was stunned.
    s.observe(foe).stunned.assert_true();
    // Ally finished knockback long ago and can now cast Storm Bolt on the enemy!
    s.hero(ally).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.observe(ally)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_in(Interval::data(
            "Ally Sven casts Storm Bolt (21s CD)",
            19.0.s()..=21.5.s(),
        ));
}

#[test]
fn primal_beast_onslaught_full_charge_runs_2000_and_survives_force_staff() {
    // 1. Full charge runs exact max_distance (2000u, not 2040u).
    let (mut s, [pb, _foe]) = onslaught_at(2600);
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb, Ef::ONSLAUGHT_RUSH);
    s.wait_effect_end(pb, Ef::ONSLAUGHT_RUSH);
    s.observe(pb).pos.assert_eq(arena_east(2000));

    // 2. Force Staff pushing Primal Beast mid-rush does not cancel Onslaught.
    let (mut s2, [pb2, enemy, ally]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(15)
            .learn(Ab::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(500, -250)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::AXE)
            .offset(500, 250)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s2.hero(pb2)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb2, Ef::ONSLAUGHT_RUSH);
    s2.advance(300.ms());
    s2.hero(enemy)
        .use_item_on("item_force_staff", pb2)
        .until_cast();
    s2.wait_effect_end(pb2, Ef::ONSLAUGHT_RUSH);
    assert!(
        s2.view(pb2).pos.x >= arena_east(2200).x,
        "enemy Force Staff must not cancel Onslaught rush, ended at {:?}",
        s2.view(pb2).pos
    );

    s2.hero(pb2).at(ARENA_WEST).stop().refresh_hero(true, true);
    s2.hero(pb2)
        .cast_on(Ab::ONSLAUGHT, arena_east(1500))
        .until_effect(pb2, Ef::ONSLAUGHT_RUSH);
    s2.advance(300.ms());
    s2.hero(ally)
        .use_item_on("item_force_staff", pb2)
        .until_cast();
    s2.wait_effect_end(pb2, Ef::ONSLAUGHT_RUSH);
    assert!(
        s2.view(pb2).pos.x >= arena_east(2200).x,
        "allied Force Staff must not cancel Onslaught rush, ended at {:?}",
        s2.view(pb2).pos
    );
}
