//! Section C: W — Pounce (`slark_pounce`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{quiet, sturdy};
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, slark_passive_vs};

#[test]
fn pounce_rank_sweep_mana_cd_leash_duration_and_essence_shift_stacks() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 75, CD = 24 / 20 / 16 / 12s, distance = 700, leash_duration = 2.5 / 2.75 / 3.0 / 3.25s,
    // essence_stacks = 1 / 2 / 3 / 4 (+3 AGI each -> +3 / +6 / +9 / +12 Slark attack damage!).
    for (rank, cd_s, leash_ms, stacks) in [
        (1u8, 24u64, 2500u64, 1),
        (2, 20, 2750, 2),
        (3, 16, 3000, 3),
        (4, 12, 3250, 4),
    ] {
        let (mut s, [slark, sven]) = TestServer::arena([
            Seat::rad(HeroId::SLARK)
                .level(7)
                .learn(Ab::POUNCE, rank)
                .facing(arena_east(300)),
            Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(slark).set_vitals(None, Some(200)).disarm_self(2.s());
        s.advance(100.ms());
        // L7 Slark AGI = 21 + 6*1.5 = 30 -> avg dmg = 38 + 30 = 68!
        s.observe(slark).attack_damage.assert_eq(68);

        s.hero(slark).cast(Ab::POUNCE).until_cast();
        s.observe(slark)
            .mana
            .assert_in(Interval::data("Pounce 75 mana cost", 124..=127));
        s.observe(slark)
            .ability(Ab::POUNCE)
            .cooldown
            .assert_in(Interval::data(
                "Pounce rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Latch happens at ~300u / 933 = ~0.32s!
        s.advance(0.55.s());
        s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();
        s.observe(slark).attack_damage.assert_eq(68 + stacks * 3);

        // Still leashed 0.3s before end, cleared 0.35s after!
        s.advance(Duration::from_millis(leash_ms - 550));
        s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();
        s.advance(650.ms());
        s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_false();
    }
}

#[test]
fn pounce_leash_clamp_blocks_blink_and_force_bkb_suppresses_l10l_root_and_scepter_distance() {
    // 1. L10L TalentSlot::of::<0>() (+0.5s leash -> 3.75s at R4) + 400u leash walk clamp + blocks Blink & Force Staff
    //    + BKB suppresses leash allowing walk past 450u & Force Staff full 600u!
    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(10)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(300)),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .items([ItemId::BLINK_DAGGER, ItemId::FORCE_STAFF])
            .item("item_black_king_bar")
            .item("item_travel_boots"),
    ])
    .passive()
    .build();
    s.hero(slark).talent(TalentSlot::of::<0>());
    s.advance(100.ms());

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(0.55.s());
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();

    // Blink Dagger and Force Staff are both blocked while leashed!
    s.hero(sven)
        .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .allow_rejected();
    s.hero(sven)
        .try_use_item_on(ItemId::FORCE_STAFF, sven)
        .allow_rejected();
    s.advance(0.25.s());
    s.observe(sven).pos.assert_within(
        arena_east(300),
        Interval::data("Leash blocks Blink Dagger and Force Staff", fx(0)..=fx(20)),
    );

    // Walking east is clamped within leash_radius (cannot reach east(1400) -> stays inside east(740))!
    s.hero(sven).move_to(arena_east(1400));
    s.advance(2.5.s()); // ~3.0s after latch: still leashed (< L10L 3.75s!), held back by leash!
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.observe(sven).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Leash holds Sven well short of east(1400) target",
            fx(0)..=fx(430),
        ),
    );
    s.hero(sven).hold();
    s.advance(1.1.s()); // now past 3.75s -> unleashed!
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_false();

    // Re-latch and activate BKB: Force Staff now pushes full 600u past leash radius!
    s.hero(slark).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(sven)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(0.55.s());
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.hero(sven)
        .use_item("item_black_king_bar")
        .until_cast()
        .use_item_on(ItemId::FORCE_STAFF, sven)
        .until_cast();
    s.advance(0.6.s());
    s.observe(sven).pos.assert_outside(arena_east(300), fx(520));

    // 2. Root disables Pounce + unlatched base distance 700u vs Scepter distance 900u!
    let (mut s2, [slark2, _sven2]) = slark_passive_vs(12, &[(Ab::POUNCE, 4)], HeroId::SVEN, 1400);
    s2.hero(slark2).control(slark2, ControlKind::Root, 1.5.s());
    s2.advance(100.ms());
    s2.hero(slark2).try_cast(Ab::POUNCE).allow_rejected();
    s2.advance(0.3.s());
    s2.observe(slark2).pos.assert_eq(ARENA_WEST);
    s2.advance(1.5.s());

    // Base Pounce leaps 700u east (facing 45 deg -> use move_to/face_toward east(1000) first)!
    s2.hero(slark2).move_to(arena_east(40));
    s2.advance(0.25.s());
    s2.hero(slark2).at(ARENA_WEST).hold();
    s2.hero(slark2).cast(Ab::POUNCE).until_cast();
    s2.advance(1.0.s());
    s2.observe(slark2).pos.assert_within(
        arena_east(700),
        Interval::data("Base Pounce leaps 700u", fx(0)..=fx(45)),
    );

    // Scepter Pounce leaps 900u!
    s2.hero(slark2)
        .at(ARENA_WEST)
        .scepter()
        .refresh_hero(true, true);
    s2.advance(100.ms());
    s2.hero(slark2).cast(Ab::POUNCE).until_cast();
    s2.advance(1.2.s());
    s2.observe(slark2).pos.assert_within(
        arena_east(900),
        Interval::data("Scepter Pounce leaps 900u", fx(0)..=fx(45)),
    );
    let _ = (Ef::POUNCE_LEASH, offset);
}

#[test]
fn pounce_leash_anchors_at_slarks_latch_position_not_targets() {
    // Live Dota 7.42a build 7029: Pounce Leash is anchored at Slark's latch position (~east(187)),
    // so an enemy at east(300) walking east stops at ~east(582) (187 + 395).
    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(10)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(300)),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::BLINK_DAGGER)
            .item("item_travel_boots"),
    ])
    .passive()
    .build();
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(0.55.s());
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();

    // In-test control: Blink Dagger is blocked by Pounce Leash in both engines!
    s.hero(sven)
        .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(sven).pos.assert_within(
        arena_east(300),
        Interval::data("Control: Pounce Leash blocks Blink Dagger", fx(0)..=fx(20)),
    );

    // Walking east is clamped at Slark's latch anchor + 400u (~east(582)), NOT east(700)!
    s.hero(sven).move_to(arena_east(1400));
    s.advance(2.0.s());
    s.observe(sven).pos.assert_within(
        arena_east(582),
        Interval::data(
            "Pounce Leash stops Sven at Slark latch pos + 400u (~east(582), not east(700))",
            fx(0)..=fx(45),
        ),
    );
}

/// Live Dota 7029 verified (probe P-07): a newly created Scepter charge pool starts at full
/// capacity (2 charges) once live's 3-tick pool initialization think settles (`settle_charge_pool`),
/// allowing two consecutive Pounce casts immediately without waiting 12 s to recharge.
#[test]
fn pounce_scepter_starts_with_two_charges_after_pool_settles() {
    let (mut s, [slark, _sven]) = slark_passive_vs(12, &[(Ab::POUNCE, 4)], HeroId::SVEN, 1400);
    // In-test control: R4 Pounce has no charges without Scepter.
    s.observe(slark).ability(Ab::POUNCE).level.assert_eq(4);
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(0);

    // Acquire Scepter without refreshing and wait past live's 3-tick charge-pool init think.
    s.hero(slark).scepter();
    s.settle_charge_pool();
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(2);

    // Both charges are immediately castable back-to-back.
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(1);
    s.advance(1.0.s());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(0);
}

/// Slark starts attacking the hero caught by Pounce even with idle auto-attack off.
#[test]
fn dotaoss_bug_pounce_starts_attacking_the_leashed_hero() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).learn(Ab::POUNCE, 1).passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(slark).face_toward(arena_east(300));
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.wait_for_damage_on(slark, sven, 2.s());
    s.observe_damage(sven).by_attack().assert_in(Interval::data(
        "one hit of 56..=62 and the 3 of a stack, past 2.5 armor, with or without his block of 16",
        37..=57,
    ));
}

#[test]
fn pounce_leash_breaks_a_teleport() {
    let (mut s, [slark, lina]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).level(12).learn(Ab::POUNCE, 4),
        Seat::dire(HeroId::LINA).east(300).item("item_tpscroll"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let fountain = s.fountain_pos(lina.team());
    s.hero(lina)
        .refresh_hero(true, true)
        .use_item_on("item_tpscroll", fountain);
    s.advance(300.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(700.ms());
    // Control: he has caught her.
    s.observe(lina).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.advance(4.s());
    s.observe(lina).pos.assert_within(
        arena_east(300),
        Interval::data("where she stood", fx(0)..=fx(50)),
    );
}

/// Live Dota 7029: Pounce ignores enemy illusions completely, leaping straight through an enemy
/// Terrorblade Conjure Image illusion to land the full 700 u without latching or leashing it.
#[test]
fn pounce_passes_through_enemy_illusions_without_latching() {
    let (mut s, [slark, tb]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(700)),
        Seat::dire(HeroId::TERRORBLADE)
            .east(1200)
            .level(7)
            .learn(Ab::CONJURE_IMAGE, 4),
    ])
    .passive()
    .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).at(arena_east(250)).hold();
    s.advance(100.ms());

    // Control: the enemy illusion stands squarely in Slark's eastward Pounce path.
    s.observe(ill).pos.assert_eq(arena_east(250));
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(1.0.s());

    s.observe(ill).has_effect(Ef::POUNCE_LEASH).assert_false();
    s.observe(slark).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Slark leaps full 700 u past the enemy illusion",
            fx(0)..=fx(45),
        ),
    );
}

/// Live Dota 7029: hitting Slark with Lion Hex mid-Pounce does not interrupt the leap; Slark
/// finishes the full 700 u leap while Hexed.
#[test]
fn pounce_leap_finishes_full_distance_when_hexed_mid_air() {
    let (mut s, [slark, lion]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(700)),
        Seat::dire(HeroId::LION)
            .offset(300, 350)
            .level(7)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(150.ms());
    // Control: Slark has already started leaping east (~140 u).
    s.observe(slark).pos.assert_outside(ARENA_WEST, fx(80));
    s.hero(lion).cast_on(Ab::HEX, slark).until_cast();
    s.advance(0.8.s());

    s.observe(slark).hexed.assert_true();
    // Both live Dota 7029 and dotaoss let Slark finish the full 700 u Pounce leap while Hexed.
    s.observe(slark).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Hex does not interrupt Pounce mid-leap (Slark lands 700 u east)",
            fx(0)..=fx(45),
        ),
    );
}

/// Live Dota 7029: hitting Slark with a Root (Crystal Maiden Frostbite) mid-Pounce does not
/// interrupt the leap; Slark finishes the full 700 u jump while rooted.
#[test]
fn pounce_leap_finishes_full_distance_when_rooted_mid_air() {
    let (mut s, [slark, cm]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(700)),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(250, 350)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(100.ms());
    // Control: Slark has already started leaping east (~93 u).
    s.observe(slark).pos.assert_outside(ARENA_WEST, fx(50));
    s.hero(cm).cast_on(Ab::FROSTBITE, slark).until_cast();
    s.advance(0.9.s());

    s.observe(slark).rooted.assert_true();
    s.observe(slark).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Frostbite root does not interrupt Pounce mid-leap (Slark lands 700 u east)",
            fx(0)..=fx(45),
        ),
    );
}

/// Live Dota 7029: an ally casting Force Staff on a Pounce-leashed hero does not break the leash
/// or push the hero out of the 400 u leash radius.
#[test]
fn ally_force_staff_does_not_push_a_pounce_leashed_hero_out_of_leash() {
    let (mut s, [slark, sven, ally]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(300)),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::HEART)
            .facing(arena_east(1200)),
        Seat::dire(HeroId::LION)
            .offset(300, 260)
            .item(ItemId::FORCE_STAFF),
    ])
    .passive()
    .build();

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(0.55.s());
    s.hero(slark).hold();
    // Control: Sven is leashed by Pounce at east(300) in both engines.
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();

    s.hero(ally)
        .try_use_item_on(ItemId::FORCE_STAFF, sven)
        .allow_rejected();
    s.advance(0.6.s());
    // Live keeps Sven leashed and does not push him 600 u east out of the leash.
    s.observe(sven).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.observe(sven).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Ally Force Staff does not push Sven out of Pounce Leash",
            fx(0)..=fx(120),
        ),
    );
}

/// Live Dota 7029: Aghanim's Scepter overrides Pounce's charge restore time to 12 s even at rank 1
/// (whose base non-Scepter cooldown is 24 s).
#[test]
fn pounce_scepter_rank_one_charge_restores_in_twelve_seconds() {
    let (mut s, [slark, _sven]) = slark_passive_vs(6, &[(Ab::POUNCE, 1)], HeroId::SVEN, 1400);
    s.hero(slark).scepter();
    s.settle_charge_pool();
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(2);

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(1);
    s.advance(10.5.s());
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(1);
    s.advance(2.5.s()); // 13.0 s > 12.0 s Scepter restore (< 24 s base R1 CD)
    s.observe(slark).ability(Ab::POUNCE).charges.assert_eq(2);
}

#[test]
#[ignore = "pv3 RED: Pounce stops where it catches a hero (live 121 from him; dotaoss 90)"]
fn pounce_stops_where_it_catches_a_hero() {
    // Live: Slark leaps by 31.1 a tick, catches Axe 650 away once 121.1 from him, and stands
    // there: 528.9 from the start. The same with Scepter steps of 40 (680.0 of 800).
    let (mut s, [slark, axe]) = TestServer::arena([
        quiet(Seat::rad(HeroId::SLARK).level(20).learn(Ab::POUNCE, 4)),
        sturdy(HeroId::AXE, 650),
    ])
    .facing_each_other()
    .build();
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(1.s());
    // Control: he has him.
    s.observe(axe).has_effect(Ef::POUNCE_LEASH).assert_true();
    // The first step within 120 and the 24 of Axe's hull cannot end nearer than a step less.
    s.observe(slark)
        .pos
        .assert_outside(arena_east(650), Fixed::from_int(112));
}
