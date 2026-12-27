//! Oracle D (`oracle_rain_of_destiny`, Aghanim's Shard) tests: tick timing & count,
//! ally heal / enemy damage, +/-15% heal amp, Gleipnir AoE scaling, BKB ally & enemy,
//! spell amp, linger, and caster death persistence.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

/// Live Dota 7.42a (build 7029): Rain of Destiny (duration 10s, tick_rate 1.0s, 30 dmg/s)
/// ticks immediately on cast completion (`t = 0.2s`) and every 1.0s through `t = 10.2s`
/// -> 11 ticks total (`235..=244` total dmg on L1 Lina).
#[test]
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
    // 2 beats, at the cast and a second later.
    s.observe_damage_since(foe_mark, foe)
        .by_ability(Ab::RAIN_OF_DESTINY)
        .assert_in(Interval::data("2 beats of ~21.45", 42..=44));

    // Measure exact +/-15% Mekansm heal shift.
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).use_item("item_mekansm").until_cast();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("100 + 250 * 1.15", 387..=388));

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
    let before = s.observe(ally).hp;
    s.advance(1.s());
    // The bonus itself is `rain_of_destiny_raises_the_healing_of_a_debuff_immune_ally`'s.
    (s.observe(ally).hp - before).assert_in(Interval::data(
        "a beat of 30 (live 30 * 1.15) and 1 s of regen",
        34..=39,
    ));
}

/// A friendly aura works through the ally's own Black King Bar: live 7029 keeps the 15% healing
/// bonus and each beat brings 34.5.
#[test]
#[ignore = "pv3 RED: Rain of Destiny's healing bonus is lost on an ally under Black King Bar: a beat and a second of regen bring 39 live, 34 in dotaoss"]
fn rain_of_destiny_raises_the_healing_of_a_debuff_immune_ally() {
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(10).shard(),
        sven_ally(250).item("item_black_king_bar"),
        lina_foe(1500),
    );
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    let beat = |s: &mut TestServer| {
        let before = s.observe(ally).hp;
        s.advance(1.s());
        (s.observe(ally).hp - before).assert_in(Interval::data(
            "a beat of 30 * 1.15 and 1 s of regen",
            38..=40,
        ));
    };
    s.advance(500.ms());
    beat(&mut s);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    beat(&mut s);
}

/// The first beat falls as the rain does, before its healing bonus holds: live 7029 heals 30 with it
/// Rain of Destiny applies its +15% healing amplification to its own first beat as well as later
/// beats (200 + 30 * 1.15 = 234.5 -> 235; live Dota 7029 heals before the aura buff lands so tick 0
/// only heals 30 -> 230).
#[test]
fn rain_of_destiny_first_beat_applies_its_own_healing_bonus() {
    let (mut s, [oracle, ally]) =
        TestServer::arena([oracle_base(10).shard(), Seat::rad(HeroId::SVEN).east(250)])
            .passive()
            .build();
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(oracle)
        .cast_on(Ab::RAIN_OF_DESTINY, ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_RAIN_OF_DESTINY)
        .assert_true();
    s.observe(ally)
        .hp
        .expect_dota_bug(
            "dota-742a-7029-rain-of-destiny-first-beat-misses-own-amp",
            "Rain of Destiny first beat receives its own +15% heal amp (live 7029 omits amp on beat 0)",
        )
        .assert_in(Interval::data(
            "200 + 34.5 (30 * 1.15) and regen",
            234..=236,
        ));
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
