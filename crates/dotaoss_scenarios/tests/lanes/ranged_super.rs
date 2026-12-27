//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Super Ranged Lane Creep
//! (`npc_dota_creep_goodguys_ranged_upgraded` / `npc_dota_creep_badguys_ranged_upgraded`).

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Super Ranged Creep base stats in build 7029:
/// - HP 475, HP regen 2.0/s, Mana 500, Mana regen 0.75/s, Armor 1.0, MR 0%,
///   Attack damage 46..51 (avg 48), MS 325, Range 500, BAT 1.0, Bounty XP 22.
#[test]
fn ranged_super_base_stats_regen_mr_damage_cadence_and_bounty_xp() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(900)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let super_ranged = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Super,
        arena_east(400),
    );
    s.unit(super_ranged).hold();
    s.advance(100.ms());

    s.observe(super_ranged).max_hp.assert_eq(475);
    s.observe(super_ranged).max_mana.assert_eq(500);
    s.observe(super_ranged).armor.assert_eq(fx(1));
    s.observe(super_ranged).move_speed.assert_eq(fx(325));
    s.observe(super_ranged).attack_damage.assert_eq(48);

    // 0% Magic Resistance: 100 Magical damage deals exact 100.
    let m_mr = s.checkpoint();
    s.hero(rad)
        .damage_on(super_ranged, 100, DamageKind::Magical);
    s.observe_damage_since(m_mr, super_ranged)
        .total()
        .assert_eq(100);

    // 2.0 HP/s regeneration over 5.0s: 375 -> 385 (+10).
    let hp0 = s.observe(super_ranged).hp;
    s.advance(5.s());
    (s.observe(super_ranged).hp - hp0).assert_in(Interval::data(
        "Super Ranged Creep 2.0 HP/s regen over 5s = +10",
        9..=11,
    ));

    // 0.75 MP/s regeneration over 4.0s from 100 mana: 100 -> 103 (+3).
    s.set_mana(super_ranged, 100);
    s.advance(4.s());
    s.observe(super_ranged).mana.assert_in(Interval::data(
        "Super Ranged Creep 0.75 MP/s regen over 4s = 103",
        102..=104,
    ));

    // Attack against ranged hero Lina (3.5 armor -> factor 100/121):
    // Piercing vs hero = 50% (46..51 * 0.50 * 100/121 = 19.0..21.07 -> floor..=ceil = 19..=22).
    let m_atk = s.checkpoint();
    s.unit(super_ranged).attack(rad).until_hit_on(rad);
    s.unit(super_ranged).hold();
    s.observe_damage_since(m_atk, rad)
        .by_attack()
        .assert_in(Interval::data(
            "Super Ranged Creep piercing 50% of 46..51 vs Lina 3.5 armor (19..=22)",
            19..=22,
        ));

    // Kill Super Ranged Creep -> pays exact 22 XP to killer.
    let xp0 = s.observe(rad).xp;
    s.hero(rad).at(arena_east(250)).hold();
    s.hero(rad).attack(super_ranged);
    s.wait_for_death(super_ranged, 3.s());
    s.hero(rad).hold();
    (s.observe(rad).xp - xp0).assert_eq(22);
    let _ = dire;
}

/// Super Ranged Creep (`Level = 5` in build 7029) requires rank 3+ Holy Persuasion (`level_req = 5`):
/// rank 1 (`level_req = 3`) and rank 2 (`level_req = 4`) must refuse it, while rank 3 succeeds.
#[test]
fn ranged_super_level_five_requires_rank_three_holy_persuasion() {
    let (mut s, [chen, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(10)
            .learn(Ab::HOLY_PERSUASION, 2),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    let normal_melee = s.spawn_demo_lane_creep(
        chen,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(200),
    );
    let super_ranged_r2 = s.spawn_demo_lane_creep(
        chen,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Super,
        arena_east(320),
    );
    let super_ranged_r3 = s.spawn_demo_lane_creep(
        chen,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Super,
        arena_east(420),
    );
    s.unit(normal_melee).hold();
    s.unit(super_ranged_r2).hold();
    s.unit(super_ranged_r3).hold();
    s.advance(100.ms());

    // Positive control: R2 Holy Persuasion (level_req 4) persuades a normal Melee Creep (level 3).
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, normal_melee)
        .until_cast();
    s.observe(normal_melee)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();

    // Subject: R2 Holy Persuasion (level_req 4) MUST refuse a Super Ranged Creep (level 5)!
    s.hero(chen).refresh_hero(true, true);
    s.hero(chen)
        .try_cast_on(Ab::HOLY_PERSUASION, super_ranged_r2)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(super_ranged_r2)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_false();

    // Rank 3 Holy Persuasion (level_req 5) succeeds on Super Ranged Creep!
    s.hero(chen)
        .learn(Ab::HOLY_PERSUASION, 1)
        .refresh_hero(true, true);
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, super_ranged_r3)
        .until_cast();
    s.observe(super_ranged_r3)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

/// Super Ranged Creep interacts with Frostbite 4x creep damage, Quelling Blade +8 melee bonus,
/// and Hand of Midas transmutation.
#[test]
fn ranged_super_frostbite_quelling_blade_and_midas_interactions() {
    let (mut s, [cm, am, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::FROSTBITE, 4)
            .item(ItemId::HAND_OF_MIDAS),
        Seat::rad(HeroId::ANTIMAGE)
            .offset(0, 140)
            .level(1)
            .item("item_quelling_blade"),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    let sr1 = s.spawn_demo_lane_creep(
        cm,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Super,
        arena_east(250),
    );
    let sr2 = s.spawn_demo_lane_creep(
        cm,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Super,
        arena_east(420),
    );
    s.unit(sr1).hold();
    s.unit(sr2).hold();
    s.advance(100.ms());

    // Quelling Blade (+8 melee vs 1-armor Super Ranged Creep, factor 1/1.06 = 0.9434):
    // AM 54..58 + 8 = 62..66 -> * 0.9434 = 58..63 (without QB would be 50..55).
    s.hero(am).at(arena_east(160)).hold();
    let m_qb = s.checkpoint();
    s.hero(am).attack(sr1).until_damage_on(sr1);
    s.hero(am).hold();
    s.observe_damage_since(m_qb, sr1)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Quelling (+8) vs 1-armor Super Ranged Creep = 58..63",
            58..=63,
        ));

    // Frostbite 4x creep damage (100 per 0.25s tick vs 0% MR -> 100 at +370ms).
    let m_fb = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, sr1).until_cast();
    s.advance(370.ms());
    s.observe_damage_since(m_fb, sr1)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(100);

    // Hand of Midas kills Super Ranged Creep cleanly.
    s.hero(cm).use_item_on(ItemId::HAND_OF_MIDAS, sr2);
    s.wait_for_death(sr2, 2.s());
    s.observe(sr2).alive.assert_false();
}
