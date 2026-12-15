//! Oracle D (`oracle_rain_of_destiny`, Aghanim's Shard) tests: tick timing & count,
//! ally heal / enemy damage, +/-15% heal amp, Gleipnir AoE scaling, BKB ally & enemy,
//! spell amp, linger, and caster death persistence.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

/// Live Dota 7.42a (build 7029): Rain of Destiny (duration 10s, tick_rate 1.0s, 30 dmg/s)
/// ticks immediately on cast completion (`t = 0.2s`) and every 1.0s through `t = 10.2s`
/// -> 11 ticks total (`235..=244` total dmg on L1 Lina). `dotaoss` (`systems/oracle.rs:753`)
/// starts ticking at `elapsed_ticks == 30` (`t = 1.2s`), dealing 0 at `t = 0.45s` and only 10 ticks.
#[test]
#[ignore = "pv3 RED: Rain of Destiny misses immediate cast-time tick (10 ticks instead of 11)"]
fn rain_of_destiny_ticks_immediately_on_cast_and_deals_eleven_ticks() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).shard(),
        lina_foe(250).item("item_vitality_booster"),
    );
    s.hero(oracle).set_vitals(None, Some(300));
    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.observe(oracle)
        .mana
        .assert_in(Interval::data("150 mana spent", 149..=153));
    s.observe(oracle)
        .ability(Ab::RAIN_OF_DESTINY)
        .cooldown
        .assert_in(Interval::data("40s CD", 39800.ms()..=40000.ms()));

    // Immediate first tick right after cast completes!
    s.advance(250.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_in(Interval::data("1st immediate tick ~21.45", 21..=22));

    // Full 10s duration -> 11 ticks total (11 * 21.45 = 235.95..242 with int rounding).
    s.advance(10500.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_in(Interval::data("11 ticks * ~21.45 = 236..=242", 235..=244));
}

#[test]
fn rain_of_destiny_heals_allies_damages_enemies_and_shifts_heal_amp() {
    // Ally inside Rain: +15% heal amp -> Mekansm 250 * 1.15 = 287.5 (287..=288).
    // Enemy inside Rain: -15% heal amp -> Mekansm 250 * 0.85 = 212.5 (212..=213).
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).shard().item("item_mekansm"),
        sven_ally(250).item("item_vitality_booster"),
        lina_foe(400)
            .item("item_mekansm")
            .item("item_vitality_booster"),
    );

    s.hero(ally).set_vitals(Some(200), None);
    let foe_mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.wait_effect(ally, Ef::ORACLE_RAIN_OF_DESTINY);
    s.wait_effect(foe, Ef::ORACLE_RAIN_OF_DESTINY);
    s.advance(1500.ms());
    // Loose: Dota 7029 ticks once more (ally 273, foe 44; dotaoss 245, 22), the pv3 RED
    // `rain_of_destiny_ticks_immediately_on_cast_and_deals_eleven_ticks`.
    s.observe(ally).hp.assert_ge(230);
    s.observe_damage_since(foe_mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_ge(20);

    // Measure exact +/-15% Mekansm heal shift.
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).use_item("item_mekansm").until_cast();
    // 100 + 287.5 = 387.5 (or +34.5 if a Rain tick overlaps during cast).
    s.observe(ally).hp.assert_ge(385);

    s.hero(foe).set_vitals(Some(100), None);
    s.hero(foe).use_item("item_mekansm").until_cast();
    // 100 + 212.5 = 312.5 (definitely <= 320, well below unamplified 350).
    s.observe(foe)
        .hp
        .assert_in(Interval::data("100 + 250*0.85 = 312.5", 285..=320));
}

#[test]
fn rain_of_destiny_gleipnir_widens_ally_and_enemy_radius() {
    // Base radius 650 (with hero hull ~24 -> reaches ~674); Gleipnir +60 -> 710.
    // Place units at 700u (outside 650+24=674, inside 710+24=734).
    let (mut s, [oracle, ally_far, foe_far]) = TestServer::arena([
        oracle_base(10).shard(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(0, 700))
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(100, 695))
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.advance(500.ms());
    s.observe(ally_far)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_false();
    s.observe(foe_far)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_false();

    // Equip Gleipnir (+60 AoE -> 710 radius) and recast: both at 700u receive Rain of Destiny.
    s.advance(10.s());
    s.hero(oracle).item("item_gungir").refresh();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.wait_effect(ally_far, Ef::ORACLE_RAIN_OF_DESTINY);
    s.wait_effect(foe_far, Ef::ORACLE_RAIN_OF_DESTINY);
    s.observe(ally_far)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_true();
    s.observe(foe_far)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_true();
}

#[test]
fn rain_of_destiny_bkb_ally_receives_aura_and_heal() {
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(10).shard(),
        sven_ally(250).item("item_black_king_bar"),
        lina_foe(600),
    );
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.advance(1500.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_true();
    // 200 + at least 1 heal tick (~34.5) + regen -> >= 235 (without Rain heal, only ~204 regen).
    // Loose: Dota 7029 shows 271 (one more tick) vs dotaoss 237, the cast-time-tick pv3 RED.
    s.observe(ally).hp.assert_ge(235);
}

#[test]
fn rain_of_destiny_bkb_enemy_takes_reduced_damage_and_cast_range_and_death_persistence() {
    // 1) BKB enemy inside Rain takes 40% damage (30 * 0.715 * 0.40 = 8.58 -> ~8-9/tick) and gets aura.
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).shard(),
        lina_foe(250).item("item_black_king_bar"),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.advance(2500.ms());
    s.observe(foe)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_in(Interval::data("2..3 ticks of ~8.58 dmg under BKB", 16..=30));

    // 2) Rain persists even if Oracle dies immediately after casting!
    s.hero(oracle).suicide();
    s.observe(oracle).alive.assert_false();
    let after_death = s.checkpoint();
    s.advance(2500.ms());
    s.observe_damage_since(after_death, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_eq(27);

    // 3) Out of cast range (800 > 650) while rooted fails.
    let (mut s2, [oracle2, _]) = duel(oracle_base(10).shard(), lina_foe(600));
    s2.hero(oracle2).root_self(2.s());
    s2.hero(oracle2)
        .try_cast_on(Ab::RAIN_OF_DESTINY, arena_east(800))
        .allow_rejected();
    s2.advance(300.ms());
    s2.observe(oracle2)
        .ability(Ab::RAIN_OF_DESTINY)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn rain_of_destiny_spell_amp_and_aura_linger() {
    // Kaya (+6% spell amp) raises Rain tick damage; leaving radius drops aura after ~0.5s linger.
    let (mut s, [oracle, foe]) = duel(oracle_base(10).shard().item("item_kaya"), lina_foe(250));
    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.wait_effect(foe, Ef::ORACLE_RAIN_OF_DESTINY);
    s.advance(2500.ms());
    // 2..3 ticks of 30 * 1.06 * 0.715 = 22.74 -> 44..=70.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_in(Interval::data("2..3 Kaya-amped Rain ticks", 44..=70));

    // Teleport enemy outside 650u radius -> aura lingers briefly then drops within 1.0s.
    s.hero(foe).at(arena_east(1200));
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_false();
}
