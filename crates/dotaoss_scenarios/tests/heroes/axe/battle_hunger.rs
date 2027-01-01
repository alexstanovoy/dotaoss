//! Section D: W — Battle Hunger (`axe_battle_hunger`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_passive_vs_sven, fx};
use dotaoss_core::NeutralKind;
use dotaoss_proto::DemoUnit;
use dotaoss_proto::Vec2;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;

#[test]
fn battle_hunger_rank_sweep_mana_cd_range_dps_and_slow() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 50 / 60 / 70 / 80, CD = 20 / 15 / 10 / 5s, cast_point = 0.3s,
    // cast_range = 600 / 700 / 800 / 900, slow = 16 / 19 / 22 / 25%,
    // Pure DPS = 12 / 16 / 20 / 24, duration = 12s.
    for (rank, mana_cost, cd_s, range, slow_pct, dps) in [
        (1u8, 50, 20u64, 600, 16, 12),
        (2, 60, 15, 700, 19, 16),
        (3, 70, 10, 800, 22, 20),
        (4, 80, 5, 900, 25, 24),
    ] {
        let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, rank)], range);
        s.hero(axe).set_vitals(None, Some(300));
        s.hero(sven)
            .item(ItemId::HEART)
            .face_toward(arena_east(range + 400));
        s.advance(100.ms());

        s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
        s.observe(axe).pos.assert_eq(ARENA_WEST);
        s.observe(axe).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(axe)
            .ability(Ab::BATTLE_HUNGER)
            .cooldown
            .assert_in(Interval::data(
                "Battle Hunger CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();

        // Sven base MS 325, slowed by slow_pct% when facing away: 325 * (100 - slow_pct) / 100.
        s.advance(0.25.s());
        s.observe(sven).move_speed.assert_ratio(
            325 * (100 - slow_pct),
            100,
            "Sven facing-away Battle Hunger slow",
        );

        // Steady-state 2.0s window (t=0.25s..2.25s -> 4 ticks = 2 * dps Pure damage;
        // t=0 application tick is pinned separately by `battle_hunger_ticks_immediately_on_application_and_deals_25_ticks`).
        let m_steady = s.checkpoint();
        s.advance(2.0.s());
        s.observe_damage_since(m_steady, sven)
            .by_ability(Ab::BATTLE_HUNGER)
            .assert_eq(2 * dps);
    }
}

#[test]
fn battle_hunger_ticks_immediately_on_application_and_deals_25_ticks() {
    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 4)], 400);
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());
    // Control: the R4 steady-state 1.0s window (t=0.25s..1.25s) deals 24 Pure.
    let m = s.checkpoint();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();

    // t = 0.25s: it has already ticked once, at application (12 Pure).
    s.advance(0.25.s());
    let m_steady = s.checkpoint();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(12);

    // t = 0.75s (2 ticks = 24) and t = 1.25s (3 ticks = 36; steady 1.0s control = 24).
    s.advance(0.5.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);
    s.advance(0.5.s());
    s.observe_damage_since(m_steady, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(36);

    // t = 6.25s (13 ticks = 156) and t = 12.5s (past 12.0s expiry: 25 ticks = 300 total Pure).
    s.advance(5.0.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(156);

    s.advance(6.25.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_in(Interval::data(
            "R4 Battle Hunger 25 ticks * 12 = 300",
            300..=300,
        ));
}

#[test]
fn battle_hunger_facing_slow_and_axe_death_behavior() {
    // Facing towards Axe (0 deg or 60 deg off): 0% slow (325 MS).
    // Facing away from Axe (180 deg): 25% slow (243.75 MS).
    // Turning back towards Axe clears slow; killing Axe stops slow while DoT continues!
    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 4)], 400);
    s.hero(sven).item(ItemId::HEART).face_toward(axe);
    s.advance(100.ms());

    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.hero(sven).face_toward(axe);
    s.advance(150.ms());
    s.observe(sven).move_speed.assert_eq(fx(325));

    // 60 deg off Axe (< 90 deg): still NOT slowed (325 MS)!
    s.hero(sven).face_toward(offset(ARENA_WEST, 200, 346));
    s.advance(150.ms());
    s.observe(sven).move_speed.assert_eq(fx(325));

    // Face away from Axe (east): slowed by 25% (325 * 0.75 = 243.75)!
    s.hero(sven).face_toward(arena_east(900));
    s.advance(150.ms());
    s.observe(sven)
        .move_speed
        .assert_ratio(325 * 75, 100, "Sven 25% slow facing away");

    // Turn back towards Axe -> slow clears immediately!
    s.hero(sven).face_toward(axe);
    s.advance(150.ms());
    s.observe(sven).move_speed.assert_eq(fx(325));

    // Face away again, then kill Axe -> Battle Hunger DoT continues, facing slow clears!
    s.hero(sven).face_toward(arena_east(900));
    s.advance(150.ms());
    s.observe(sven)
        .move_speed
        .assert_ratio(325 * 75, 100, "Sven slowed before Axe death");
    s.hero(axe).suicide();
    s.wait_death(axe);
    // Measure steady 1.0s window after Axe death (2 ticks = 24 Pure in both engines).
    s.advance(0.2.s());
    let m_dead = s.checkpoint();
    s.advance(1.0.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe_damage_since(m_dead, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);
    s.observe(sven).move_speed.assert_eq(fx(325));
}

#[test]
fn battle_hunger_kaya_spell_amp_updates_dynamically_on_drop() {
    // L15R TalentSlot::of::<3>() (+8 DPS -> R4 24 + 8 = 32 Pure DPS = 16/tick).
    // Kaya (+6% spell amp): 16 * 1.06 = 16.96 -> 17/tick (68 over 4 ticks).
    let (mut s, [axe, sven]) = axe_passive_vs_sven(15, &[(Ab::BATTLE_HUNGER, 4)], 400);
    s.hero(axe).talent(TalentSlot::of::<3>()).item("item_kaya");
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());
    // In-test control: L15 INT 40 + 16 Kaya = 56 -> 747 max_mana; steady 2.0s window with Kaya = 68 Pure in both engines.
    s.observe(axe).max_mana.assert_eq(747);
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(0.25.s());
    let m1 = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_in(Interval::data(
            "L15R + Kaya (+6%) 4 steady ticks = 68",
            68..=68,
        ));

    // Drop Kaya adjacent and confirm max_mana drops to 555 before measuring the next 2.0s window!
    s.hero(axe)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(0.5.s());
    s.observe(axe).max_mana.assert_eq(555);

    let m2 = s.checkpoint();
    s.advance(2.0.s()); // 4 ticks: live Dota 7029 updates dynamically to 64.
    s.observe_damage_since(m2, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_in(Interval::data(
            "L15R unamped 4 ticks after Kaya drop = 64",
            64..=64,
        ));
}

#[test]
fn battle_hunger_l10l_move_speed_multi_unit_and_kill_clear() {
    // L10L TalentSlot::of::<0>() (`special_bonus_unique_axe_8`): +8% MS per affected unit (315 * 1.08 = 340.2).
    // Test: 1 hero (+8%), 2 heroes (+16% = 365.4), non-Shard recast refreshes (24 over 1.0s steady),
    // kill clears BH and drops Axe MS back to +8%, dispel clears Pudge BH and Axe MS back to 315.
    let (mut s, [axe, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::BATTLE_HUNGER, 4)
            .talent(TalentSlot::of::<0>())
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .offset(350, 200)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(315));

    // 1 affected hero -> +8% MS (340.2).
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(150.ms());
    s.observe(axe)
        .has_effect(Ef::BATTLE_HUNGER_SELF_MOVESPEED)
        .assert_true();
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 108, 100, "Axe +8% MS for 1 Battle Hunger target");

    // 2 affected heroes -> +16% MS (365.4).
    s.hero(axe)
        .refresh_hero(true, true)
        .cast_on(Ab::BATTLE_HUNGER, pudge)
        .until_cast();
    s.advance(150.ms());
    s.observe(axe).move_speed.assert_ratio(
        315 * 116,
        100,
        "Axe +16% MS for 2 Battle Hunger targets",
    );

    // Without Shard: recasting on Sven refreshes (still 1 DoT stream: 24 dmg over 1.0s steady).
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(0.25.s());
    let m_no_shard = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_no_shard, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);

    // Sven kills a Radiant creep -> clears Battle Hunger on Sven, Axe MS drops back to +8% (from Pudge)!
    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(250));
    s.unit(creep).set_vitals(Some(10), None);
    s.advance(100.ms());
    s.hero(sven).attack(creep);
    s.wait_death(creep);
    s.advance(150.ms());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 108, 100, "Axe back to +8% MS after Sven kill");

    // Dispel Pudge's Battle Hunger -> Axe MS drops cleanly back to 315!
    s.hero(pudge).dispel(false, false);
    s.advance(150.ms());
    s.observe(pudge)
        .has_effect(Ef::BATTLE_HUNGER)
        .assert_false();
    s.observe(axe).move_speed.assert_eq(fx(315));
}

#[test]
fn battle_hunger_shard_stacking_probe_owned_before_both_casts() {
    // Own Shard from setup before BOTH casts: check steady 1.0s DoT (48 if stacking, 24 if refreshing)
    // AND check L10L MS (+16% = 365.4 if per-stack, +8% = 340.2 if per-unit)!
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::BATTLE_HUNGER, 4)
            .talent(TalentSlot::of::<0>())
            .shard(),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(0.25.s());
    let m = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(48);
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 108, 100, "L10L MS with 2 Shard stacks on 1 hero");
}

#[test]
fn battle_hunger_dispel_bkb_linkens_lotus_ethereal_and_creep() {
    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 4)], 400);
    s.hero(sven)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb")
        .item("item_ghost")
        .item("item_black_king_bar");
    s.advance(100.ms());

    // Linken's blocks Battle Hunger.
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's triggered", 12.s()..=14.s()));

    // Lotus Orb reflects Battle Hunger onto Axe!
    s.hero(axe).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.hero(axe).face_toward(arena_east(-400));
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(150.ms());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe(axe).has_effect(Ef::BATTLE_HUNGER).assert_true();

    // Ghost Scepter (Ethereal) does NOT stop Battle Hunger Pure damage!
    s.hero(sven).use_item("item_ghost").until_cast();
    s.advance(0.1.s());
    let m_eth = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_eth, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);

    // Activating BKB dispels existing Battle Hunger!
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(150.ms());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();

    // Casting Battle Hunger onto active BKB hero applies it dormant (0 Pure damage while BKB holds)!
    s.hero(axe).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.advance(1.2.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.observe_damage_since(m_bkb, sven)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(0);

    // Can target enemy lane creep (steady 1.0s = 24 Pure)!
    s.hero(axe).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, creep).until_cast();
    s.observe(creep).has_effect(Ef::BATTLE_HUNGER).assert_true();
    s.advance(0.25.s());
    let m_c = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_c, creep)
        .by_ability(Ab::BATTLE_HUNGER)
        .assert_eq(24);
}

#[test]
fn battle_hunger_aether_lens_extends_range() {
    // R1 range 600 + Aether Lens 225 = 825 -> casts at 800u without moving!
    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 1)], 800);
    s.hero(axe).item("item_aether_lens");
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    s.observe(axe).pos.assert_eq(ARENA_WEST);
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();
}

#[test]
fn battle_hunger_duration_ignores_status_resistance() {
    // SnY (16% status resistance) does not shorten Battle Hunger from 12.0s to 10.08s: live Dota
    // 7029 keeps it active past 10.4s and expires it at 12.0s.
    let (mut s, [axe, sven]) = axe_passive_vs_sven(7, &[(Ab::BATTLE_HUNGER, 1)], 500);
    s.hero(sven)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    s.advance(100.ms());

    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, sven).until_cast();
    // In-test control: active at 9.6s in both engines.
    s.advance(9.6.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();

    // At 10.4s (> 10.08s, < 12.0s): still active.
    s.advance(0.8.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_true();

    // At 12.3s (past 12.0s): expired in both engines.
    s.advance(1.9.s());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn neutral(s: &mut TestServer, seat: SeatHandle, kind: NeutralKind, at: Vec2) -> UnitHandle {
    s.spawn_unit(seat, Team::Neutral, DemoUnit::Neutral { id: kind.id() }, at)
}

/// Live: 12.6 movement speed of Axe's 315 for a creep or a golem that hungers, 25.2 for a hero.
/// "Gives half speed when used on creeps".
#[test]
#[ignore = "pv3 RED: a hungering creep hastens Axe as much as a hero does"]
fn battle_hunger_on_a_creep_hastens_axe_half_as_much() {
    let (mut s, [axe, foe]) = arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::BATTLE_HUNGER, 4)
            .talent(TalentSlot::of::<0>()),
        Seat::dire(HeroId::SVEN).offset(0, 2500),
    ]);
    let dragon = neutral(&mut s, foe, NeutralKind::BlackDragon, arena_east(300));
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, dragon).until_cast();
    s.advance(100.ms());
    s.observe(axe)
        .move_speed
        .assert_ratio(315 * 104, 100, "315 and 4% for the creep");
}

/// Dota: the hungry kill, and an Aegis makes the death no less a kill.
#[test]
#[ignore = "pv3 RED: Battle Hunger goes on after the kill of a hero with an Aegis (live it ends)"]
fn battle_hunger_ends_on_the_kill_of_a_hero_with_an_aegis() {
    let (mut s, [axe, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(10).learn(Ab::BATTLE_HUNGER, 4),
        Seat::dire(HeroId::SVEN).east(300).level(10),
        Seat::rad(HeroId::LINA).offset(300, 300).item("item_aegis"),
    ])
    .passive()
    .build();
    s.hero(axe)
        .cast_on(Ab::BATTLE_HUNGER, sven)
        .until_effect(sven, Ef::BATTLE_HUNGER);
    s.hero(sven).hit(lina, 9000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::BATTLE_HUNGER).assert_false();
}
