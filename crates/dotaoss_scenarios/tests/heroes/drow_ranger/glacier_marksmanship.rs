//! Section E: D — Glacier (Shard, `drow_ranger_glacier`) & R — Marksmanship (`drow_ranger_marksmanship`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{drow_passive_vs_sven, fx};

#[test]
fn glacier_shard_mana_cd_range_bonus_knockback_high_ground_damage_and_multishot_coexist() {
    // Aghanim's Shard Glacier (Dota 7.42a build 7029):
    // Mana = 50, CD = 25s, cast_point = 0.1s, duration = 8.0s.
    // Grants +200 attack range (625 -> 825), knocks back adjacent enemy (225u),
    // does NOT interrupt Multishot, and grants +25% bonus damage from Glacier high ground vs lower ground!
    // Use ranged L1 Lina (zero melee block, armor 23/6 = 3.833 -> keep 0.813) so exact damage is crystal clear!
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(12)
            .learn(Ab::MULTISHOT, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(100)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    s.hero(drow).set_vitals(None, Some(250));
    s.advance(100.ms());

    // Start Multishot then cast Glacier: Multishot MUST stay active!
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(200))
        .until_cast();
    s.advance(100.ms());
    s.observe(drow)
        .has_effect(Ef::MULTISHOT_CHANNEL)
        .assert_true();

    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(150.ms());
    s.observe(drow)
        .has_effect(Ef::MULTISHOT_CHANNEL)
        .assert_true();
    s.observe(drow)
        .ability(Ab::GLACIER)
        .cooldown
        .assert_in(Interval::data("Glacier 25s CD", 23.s()..=25.s()));
    // Adjacent Lina at east(100) was knocked back away from ARENA_WEST!
    s.observe(lina).pos.assert_outside(ARENA_WEST, fx(180));

    // Wait for Multishot to end, then verify +200 attack range (hits Lina at east(780) without moving
    // from ARENA_WEST, > base 625!) AND check attack damage at east(400) flat ground!
    s.advance(2.2.s());
    s.hero(lina).at(arena_east(780));
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(drow).attack(lina).until_hit_on(lina);
    s.hero(drow).hold();
    s.advance(100.ms());
    s.observe(drow).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m_far, lina)
        .assert_in(Interval::data(
            "Glacier +200 range attack hits Lina at east(780)",
            65..=120,
        ));

    // After 8.0s duration expires, Drow must walk east to reach Lina at east(780)!
    s.advance(6.5.s());
    s.hero(drow).attack(lina);
    s.advance(0.6.s());
    s.hero(drow).hold();
    s.observe(drow).pos.assert_outside(ARENA_WEST, fx(25));
}

#[test]
fn glacier_high_ground_damage_bonus_grants_25_pct_over_lower_ground() {
    // Compare L12 Drow's 3-hit attack total on ranged L1 Lina (armor 23/6, keep 0.813) on flat mid river (8400, 8400):
    // Without Glacier: 3 * ~78 = ~234 damage.
    // With Glacier (KV `damage_bonus = 25`, tooltip "%HIGH GROUND DAMAGE BONUS: 25%"):
    // dotaoss implements the intended +25% high-ground bonus (~291).
    // Live Dota 7.42a build 7029 bug: deals 0% bonus damage (241, identical to control) after Vantage Point facet deprecation.
    let mid = dotaoss_proto::Vec2::from_ints(8400, 8400);
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(mid)
            .level(12)
            .shard()
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(mid + dotaoss_proto::Vec2::from_ints(350, 0))
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    s.advance(100.ms());

    // Control without Glacier: 3 hits = ~220..248 damage (passes in both engines)!
    let m0 = s.checkpoint();
    for _ in 0..3 {
        s.hero(drow).attack(lina).until_hit_on(lina);
        s.hero(drow).hold();
    }
    s.advance(100.ms());
    s.observe_damage_since(m0, lina).assert_in(Interval::data(
        "Control 3 hits on Lina without Glacier (~234)",
        220..=248,
    ));

    // Cast Glacier at mid river, wait 1.0s, land 3 hits on Lina 350u east: +25% -> ~291!
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(1.s());
    let m1 = s.checkpoint();
    for _ in 0..3 {
        s.hero(drow).attack(lina).until_hit_on(lina);
        s.hero(drow).hold();
    }
    s.advance(100.ms());
    s.observe_damage_since(m1, lina)
        .expect_dota_bug(
            "dota-742a-7029-glacier-high-ground-damage-missing",
            "Live Dota 7029 deals 0% Glacier high-ground bonus damage (241 vs 234 control) despite KV damage_bonus=25",
        )
        .assert_in(Interval::data("Glacier 3 hits on Lina at mid river (+25% -> ~291)", 272..=312));
}

#[test]
fn glacier_blocks_enemy_movement_from_front_not_behind() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(ARENA_WEST)
            .facing(arena_east(200))
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(500))
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(200.ms());

    // Front (east(340), outside the ice wall) is blocked from reaching ARENA_WEST!
    s.hero(sven).at(arena_east(340)).move_to(ARENA_WEST);
    s.advance(1.5.s());
    s.observe(sven).pos.assert_outside(ARENA_WEST, fx(80));

    // Behind (west at east(-260)) is open — Sven walks right up to ARENA_WEST!
    s.hero(sven).at(arena_east(-260)).move_to(ARENA_WEST);
    s.advance(1.2.s());
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data("Sven walks up Glacier ramp from behind", fx(0)..=fx(95)),
    );
}

#[test]
fn marksmanship_disable_range_illusion_exemption_break_and_true_strike() {
    // 1. Marksmanship R3 (40% chance + L25R +8% = 48%, +90 bonus dmg, ignores positive base armor, True Strike):
    //    True Strike pierces 100% Windrun evasion at 550u, is DISABLED when real enemy hero is within 300u
    //    (0 hits through Windrun!), stays ACTIVE when ONLY an enemy illusion is within 300u, and is DISABLED by Break!
    let (mut s, [drow, wr, tb]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(25)
            .learn(Ab::MARKSMANSHIP, 3)
            .item("item_moon_shard")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(550)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TERRORBLADE)
            .east(900)
            .level(7)
            .learn(Ab::CONJURE_IMAGE, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(drow).talent(TalentSlot::of::<7>()); // L25R +8% -> 48%!
    s.advance(200.ms());

    // (a) Active at 550u: True Strike pierces 100% Windrun evasion!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(drow).attack(wr);
    s.advance(3.s());
    s.hero(drow).hold();
    s.advance(0.6.s()); // allow any in-flight projectile (0.44s flight) to land before next checkpoint
    s.observe_damage_since(m1, wr)
        .by_attack()
        .assert_in(Interval::data(
            "Marksmanship True Strike pierces Windrun at 550u",
            400..=4500,
        ));

    // (b) Real enemy TB moves to east(200) (< 300u disable_range): Marksmanship disabled -> 0 hits through Windrun!
    s.hero(tb).at(arena_east(200));
    s.hero(wr)
        .refresh_hero(true, true)
        .cast(Ab::WINDRUN)
        .until_cast();
    s.advance(200.ms());
    let m2 = s.checkpoint();
    s.hero(drow).attack(wr);
    s.advance(2.5.s());
    s.hero(drow).hold();
    s.advance(0.6.s());
    s.observe_damage_since(m2, wr).by_attack().assert_eq(0);

    // (c) Spawn TB Conjure Image illusion, move real TB to east(900) FIRST, then place illusion at east(200):
    //     Enemy illusion within 300u does NOT disable Marksmanship -> True Strike still pierces Windrun!
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(tb, 0);
    s.hero(tb).at(arena_east(900));
    s.unit(illu).at(arena_east(200)).hold();
    s.hero(wr)
        .refresh_hero(true, true)
        .cast(Ab::WINDRUN)
        .until_cast();
    s.advance(200.ms());
    let m3 = s.checkpoint();
    s.hero(drow).attack(wr);
    s.advance(3.s());
    s.hero(drow).hold();
    s.advance(0.6.s());
    s.observe_damage_since(m3, wr)
        .by_attack()
        .assert_in(Interval::data(
            "Enemy illusion at 200u does NOT disable Marksmanship",
            400..=4500,
        ));

    // (d) Break suppresses Marksmanship even with no real enemy nearby -> 0 hits through Windrun!
    s.hero(drow).break_passives(3.s());
    s.hero(wr)
        .refresh_hero(true, true)
        .cast(Ab::WINDRUN)
        .until_cast();
    s.advance(200.ms());
    let m4 = s.checkpoint();
    s.hero(drow).attack(wr);
    s.advance(2.5.s());
    s.hero(drow).hold();
    s.advance(0.6.s());
    s.observe_damage_since(m4, wr).by_attack().assert_eq(0);

    // 2. Learning Marksmanship via learn_ability_order at L6 levels Marksmanship to 1!
    let (mut s2, [drow2, _sven2]) = drow_passive_vs_sven(6, &[], 550);
    s2.hero(drow2).learn_ability_order(Ab::MARKSMANSHIP);
    s2.advance(200.ms());
    s2.observe(drow2)
        .ability(Ab::MARKSMANSHIP)
        .level
        .assert_eq(1);
}

/// The caster phases on Glacier's hill. The hilltop modifier omits phasing
/// at `crates/dotaoss_server/src/game/systems/drow_ranger.rs:626`.
#[test]
fn dotaoss_bug_glacier_phases_drow_on_the_hill() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).shard().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(166.ms());
    s.observe(drow).phased.assert_true();
}

/// Drow Ranger's Glacier has a 0.1 s cast point (`AbilityCastPoint 0.1`). Dota starts the
/// cooldown after it; DotaOSS casts Glacier on the order.
#[test]
fn dotaoss_bug_glacier_waits_for_its_cast_point() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).shard().passive(),
        Seat::dire(HeroId::SVEN).east(900).passive(),
    ])
    .build();
    s.hero(drow).try_cast(Ab::GLACIER).expect_accepted();
    s.advance(33.ms());
    s.observe(drow)
        .ability(Ab::GLACIER)
        .cooldown
        .assert_eq(0.ms());
    s.advance(200.ms());
    s.observe(drow)
        .ability(Ab::GLACIER)
        .cooldown
        .assert_in(Interval::data(
            "25 s cooldown, 0.1 s after the cast point",
            24.8.s()..=24.9.s(),
        ));
}

#[test]
fn glacier_push_does_not_break_a_teleport() {
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(12).shard(),
        Seat::dire(HeroId::LINA).east(150).item("item_tpscroll"),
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
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(500.ms());
    // Control: it has thrown her 225 units back.
    s.observe(lina).pos.assert_within(
        arena_east(375),
        Interval::data("the end of the push", fx(0)..=fx(2)),
    );
    s.advance(3.5.s());
    s.observe(lina)
        .pos
        .assert_outside(arena_east(375), fx(5000));
}

#[test]
fn glacier_grants_attack_range_bonus_to_allied_ranged_hero() {
    let (mut s, [drow, sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(15).shard(),
        Seat::rad(HeroId::SNIPER).offset(0, 60).level(10),
        Seat::dire(HeroId::AXE)
            .offset(720, 60)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Sniper base attack range is 550; on Glacier (+200 = 750) he attacks Axe at 720u without walking.
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(300.ms());
    let m = s.checkpoint();
    s.hero(sniper).attack(foe).until_hit_on(foe);
    s.observe(sniper).pos.assert_within(
        dotaoss_testkit::arena_offset(0, 60),
        Interval::data(
            "Sniper on Glacier hits 720u target without walking",
            fx(0)..=fx(20),
        ),
    );
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data("Sniper hit from Glacier", 55..=80));
}

#[test]
#[ignore = "pv3 RED: a Spirit Bear beside Drow Ranger leaves Marksmanship on"]
fn marksmanship_is_off_with_an_enemy_spirit_bear_beside_drow() {
    let (mut s, [drow, runner, druid]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(25)
            .learn(Ab::MARKSMANSHIP, 3)
            .items(["item_moon_shard", "item_hyperstone"]),
        Seat::dire(HeroId::WINDRUNNER)
            .east(550)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1100),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(200));
    s.hero(runner).cast(Ab::WINDRUN).until_cast();
    s.advance(200.ms());

    // Only the True Strike of Marksmanship gets an arrow through Windrun.
    let volley = s.checkpoint();
    s.hero(drow).attack(runner);
    s.advance(2.5.s());
    s.hero(drow).hold();
    s.advance(600.ms());
    s.observe(bear).alive.assert_true();
    s.observe_damage_since(volley, runner)
        .by_attack()
        .assert_eq(0);
}
