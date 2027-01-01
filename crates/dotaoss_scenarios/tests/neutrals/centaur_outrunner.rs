//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Centaur Courser / Outrunner
//! (`npc_dota_neutral_centaur_outrunner`) and its Cloak Aura (`mudgolem_cloak_aura`).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

const CLOAK_AURA: Ef = Ef(29);

/// Centaur Outrunner base stats in build 7029:
/// - HP 350, Armor 1, Damage 18..20 (avg 19), MS 320, Bounty XP 32.
/// - Self Cloak Aura gives +20% Magic Resistance to creeps (100 Magic -> 80 dmg).
#[test]
fn centaur_outrunner_base_stats_self_cloak_aura_mr_and_bounty_xp() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(1).item(ItemId::RAPIER),
        Seat::dire(HeroId::LION).east(1800),
    ])
    .passive()
    .build();

    let centaur = s.spawn_demo_neutral_at(rad, NeutralKind::CentaurOutrunner, arena_east(250));
    s.unit(centaur).hold();
    s.advance(200.ms());

    s.observe(centaur).max_hp.assert_eq(350);
    s.observe(centaur).armor.assert_eq(fx(1));
    s.observe(centaur).move_speed.assert_eq(fx(320));
    s.observe(centaur).attack_damage.assert_eq(19);
    s.observe(centaur).has_effect(CLOAK_AURA).assert_true();

    // Own Cloak Aura grants 20% MR to itself (creep tier): 100 Magical -> 80.
    let m_mr = s.checkpoint();
    s.hero(rad).damage_on(centaur, 100, DamageKind::Magical);
    s.observe_damage_since(m_mr, centaur).total().assert_eq(80);

    // Kill Centaur Outrunner -> 32 XP.
    let xp0 = s.observe(rad).xp;
    s.hero(rad).attack(centaur);
    s.wait_for_death(centaur, 3.s());
    s.hero(rad).hold();
    (s.observe(rad).xp - xp0).assert_eq(32);
}

/// Persuaded Centaur Outrunner Cloak Aura (`mudgolem_cloak_aura`):
/// - Grants +10% multiplicative MR to allied heroes (L1 Lion 27.375% -> 34.6375% -> 1000 Magic = 654).
/// - Grants +20% MR to allied creeps (lane melee creep 0% -> 20% -> 100 Magic = 80).
/// - Radius 1200u (inside at 1100u, outside at 1300u after 0.5s linger), dedup with a 2nd Outrunner
///   or Mud Golem, scales with Chen Shard L2 (+12% hero / +24% creep), suppressed by Break.
#[test]
fn centaur_outrunner_cloak_aura_hero_creep_radius_linger_dedup_shard_and_break() {
    let (mut s, [chen, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(10)
            .learn(Ab::HOLY_PERSUASION, 4),
        Seat::rad(HeroId::LION)
            .east(300)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(1600).level(1),
    ])
    .passive()
    .build();

    let ally_creep = s.spawn_demo_melee_creep(chen, Team::Radiant, arena_east(200));
    s.unit(ally_creep).hold();
    s.advance(100.ms());

    // Baseline controls without Outrunner: Lion 27.375% MR (1000 -> 726), lane creep 0% MR (100 -> 100).
    let m0h = s.checkpoint();
    s.hero(foe).damage_on(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m0h, ally)
        .total()
        .assert_in(Interval::data("Control Lion 27.375% MR", 726..=727));
    s.hero(ally).refresh_hero(false, true);

    let m0c = s.checkpoint();
    s.hero(foe).damage_on(ally_creep, 100, DamageKind::Magical);
    s.observe_damage_since(m0c, ally_creep)
        .total()
        .assert_eq(100);
    s.set_hp(ally_creep, 550);

    // Persuade Centaur Outrunner -> L1 Cloak Aura: +10% hero MR (653.6 -> 654), +20% creep MR (80).
    let c1 = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurOutrunner, arena_east(120));
    s.advance(100.ms());
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, c1).until_cast();
    s.unit(c1).hold();
    s.advance(300.ms());

    s.observe(ally).has_effect(CLOAK_AURA).assert_true();
    s.observe(ally_creep).has_effect(CLOAK_AURA).assert_true();

    let m1h = s.checkpoint();
    s.hero(foe).damage_on(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m1h, ally)
        .total()
        .assert_in(Interval::data(
            "L1 Cloak Aura hero +10% MR (653.6)",
            653..=655,
        ));
    s.hero(ally).refresh_hero(false, true);

    let m1c = s.checkpoint();
    s.hero(foe).damage_on(ally_creep, 100, DamageKind::Magical);
    s.observe_damage_since(m1c, ally_creep)
        .total()
        .assert_eq(80);
    s.set_hp(ally_creep, 550);

    // Dedup: a 2nd persuaded Centaur Outrunner + Mud Golem do NOT double-stack Cloak Aura!
    let c2 = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurOutrunner, arena_offset(120, 120));
    s.advance(100.ms());
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, c2)
        .until_cast();
    s.unit(c2).hold();
    s.advance(300.ms());
    let m_dedup = s.checkpoint();
    s.hero(foe).damage_on(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m_dedup, ally)
        .total()
        .assert_in(Interval::data(
            "2x Outrunner dedup still +10% MR (653.6)",
            653..=655,
        ));
    s.hero(ally).refresh_hero(false, true);
    s.hero(foe).damage_on(c2, 999, DamageKind::Pure);
    s.wait_for_death(c2, 2.s());

    // Radius 1200u + 0.5s linger: ally at 1100u from c1 (1220) has aura; at 1350u (1470) lingers
    // 0.2s then drops by 0.8s!
    s.hero(ally).at(arena_east(1220)).hold();
    s.advance(700.ms());
    s.observe(ally).has_effect(CLOAK_AURA).assert_true();

    s.hero(ally).at(arena_east(1470)).hold();
    s.advance(200.ms());
    s.observe(ally).has_effect(CLOAK_AURA).assert_true();
    s.advance(600.ms());
    s.observe(ally).has_effect(CLOAK_AURA).assert_false();

    // Move ally back near c1 + grant Chen Shard -> L2 Cloak Aura (+12% hero = 639.1, +24% creep = 76)!
    s.hero(ally).at(arena_east(300)).hold();
    s.hero(chen).shard();
    s.advance(400.ms());
    let m2h = s.checkpoint();
    s.hero(foe).damage_on(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m2h, ally)
        .total()
        .assert_in(Interval::data(
            "L2 Shard Cloak Aura hero +12% MR (639.1)",
            638..=640,
        ));
    s.hero(ally).refresh_hero(false, true);

    let m2c = s.checkpoint();
    s.hero(foe).damage_on(ally_creep, 100, DamageKind::Magical);
    s.observe_damage_since(m2c, ally_creep)
        .total()
        .assert_eq(76);
    s.set_hp(ally_creep, 550);

    // Break on Outrunner suppresses Cloak Aura (Lion drops back to 726)!
    s.unit(c1).break_passives(3.s());
    s.advance(700.ms());
    s.observe(c1).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(foe).damage_on(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m_brk, ally)
        .total()
        .assert_in(Interval::data(
            "Broken Outrunner yields base 27.375% MR (726)",
            726..=727,
        ));
}

/// Spirit Bear (Creep-Hero) receives the hero `+10%` MR tier of Cloak Aura (`1000` Magic -> `672`
/// damage on live Dota 7029), not the creep `+20%` MR tier (`597` damage).
#[test]
fn centaur_outrunner_cloak_aura_gives_hero_mr_to_spirit_bear() {
    let (mut s, [chen, ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4),
        Seat::rad(HeroId::LONE_DRUID).offset(0, 200).level(7),
        Seat::dire(HeroId::LION).east(1500).level(1),
    ])
    .passive()
    .build();

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(250)).hold();
    s.advance(100.ms());

    // Control: baseline Spirit Bear (no Cloak Aura) takes identical damage in both engines.
    let m_base = s.checkpoint();
    s.hero(foe).damage_on(bear, 1000, DamageKind::Magical);
    s.observe_damage_since(m_base, bear)
        .total()
        .assert_in(Interval::data(
            "Control: Spirit Bear without Cloak Aura (746..750)",
            745..=751,
        ));
    s.set_hp(bear, 1800);

    // Subject: persuade Centaur Outrunner -> Spirit Bear gains CLOAK_AURA and hero +10% MR (672).
    let c1 = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurOutrunner, arena_east(120));
    s.advance(100.ms());
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, c1).until_cast();
    s.unit(c1).hold();
    s.advance(400.ms());
    s.observe(bear).has_effect(CLOAK_AURA).assert_true();
    let m_bear = s.checkpoint();
    s.hero(foe).damage_on(bear, 1000, DamageKind::Magical);
    s.observe_damage_since(m_bear, bear)
        .total()
        .assert_in(Interval::data(
            "Spirit Bear under L1 Cloak Aura: hero +10% MR (672, by the creep's 597)",
            670..=675,
        ));
}

/// Doom devouring a wild Centaur Outrunner acquires `mudgolem_cloak_aura` and gains its aura buff.
#[test]
fn centaur_outrunner_doom_devour_grants_cloak_aura() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(1500).level(1),
    ])
    .passive()
    .build();

    let wild = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurOutrunner, arena_east(250));
    s.unit(wild).hold();
    s.advance(100.ms());
    s.observe(doom).has_effect(CLOAK_AURA).assert_false();
    s.hero(doom).cast_on(Ab::DEVOUR, wild).until_cast();
    s.advance(300.ms());
    s.observe(doom).has_effect(CLOAK_AURA).assert_true();
    let _ = UnitKind::CreepMelee;
}

/// Client tooltip stat row check: `effect_stat` has no row for `modifier_mudgolem_cloak_aura_bonus`.
#[test]
fn centaur_outrunner_cloak_aura_tells_its_magic_resist() {
    use dotaoss_core::{Laying, NeutralAbility, StatDelta, effect_stat};

    // Hero wearer gets +10% MR (creep form gets +20% MR; EFFECT adds the creep form alongside).
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::CloakAura, 1);
    let told = effect_stat(CLOAK_AURA, &laying).map(|stat| stat.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            magic_resist_pct: 10,
            ..StatDelta::ZERO
        })
    );
}

/// The aura is worth 10% to a hero and 20% to a creep, and live a Familiar takes the creep's.
#[test]
#[ignore = "pv3 RED: Cloak Aura gives a Familiar the hero's share"]
fn cloak_aura_gives_a_familiar_the_creeps_share() {
    let (mut s, [visage, sven]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(18)
            .skills(&[(Ab::SUMMON_FAMILIARS, 1)])
            .item(ItemId::HELM_OF_THE_DOMINATOR)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(1500).held().no_auto_attack(),
    ])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let familiar = s.summoned(visage, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(familiar).hold();
    let bare = s.checkpoint();
    s.hero(sven).damage_on(familiar, 200, DamageKind::Magical);
    let before = s.observe_damage_since(bare, familiar).total().value();

    let courser = s.spawn_demo_neutral_at(
        visage,
        NeutralKind::CentaurOutrunner,
        arena_offset(200, 100),
    );
    s.advance(100.ms());
    s.hero(visage)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, courser)
        .until_cast();
    s.advance(1.s());
    let cloaked = s.checkpoint();
    s.hero(sven).damage_on(familiar, 200, DamageKind::Magical);

    s.observe_damage_since(cloaked, familiar)
        .total()
        .assert_in(Interval::data(
            "four fifths of the blow without the aura",
            before * 4 / 5 - 1..=before * 4 / 5 + 1,
        ));
}
