//! Comprehensive parity scenarios for Chipped Vest (`item_chipped_vest`, Tier 1 neutral
//! artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 1 (`0:00`, craft cost `6` Madstone, `pool_a`),
//! `PASSIVE`, `hp_regen = 0`, `damage_return_hero = 40`, `damage_return_creep = 20` (physical
//! reflected damage on landed attacks, mitigated by attacker armor and damage block).

mod legacy_non_vscript;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId, HeroId, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::ab_key;

#[test]
fn chipped_vest_returns_40_to_ranged_and_melee_heroes_20_to_creeps_and_zero_on_miss() {
    let windrun = ab_key("windrunner_windrun");
    // Windrunner with Chipped Vest + Quickened L1 (+14 MS only, 0 HP/regen/armor).
    // Windrun gives 100% evasion so we can verify missed attacks return 0!
    let (mut s, [wr, ranged_foe, melee_foe]) = TestServer::arena([
        Seat::rad(HeroId::WINDRUNNER)
            .level(6)
            .learn(windrun, 1)
            .neutral(
                1,
                "item_chipped_vest",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LINA).east(450),
        Seat::dire(HeroId::SVEN).east(120),
    ])
    .passive()
    .build();

    // 1) Ranged hero (L1 Lina, armor 3.5 -> mult ~0.826, 0 damage block -> exact ~33 phys return).
    let m_ranged = s.checkpoint();
    s.hero(ranged_foe).attack(wr).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_ranged, ranged_foe)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "40 phys return to L1 Lina (3.5 armor -> ~33)",
            30..=35,
        ));

    // 2) Melee hero (L1 Sven, armor 3.0 -> 34 unblocked vs 21 if 50% innate 16-block procs in live;
    //    see RED chipped_vest_return_blocked_by_damage_block for the exact Damage Block check!).
    let m_melee = s.checkpoint();
    s.hero(melee_foe).attack(wr).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_melee, melee_foe)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "40 phys return to L1 Sven (21 blocked .. 35 unblocked; see damage block RED)",
            20..=36,
        ));

    // 3) Enemy lane creep (2 armor -> mult ~0.893 -> 20 * 0.893 = ~18 phys return).
    let lane_creep = s.spawn_demo_melee_creep(wr, Team::Dire, arena_east(-120));
    s.advance(100.ms());
    let m_lane = s.checkpoint();
    s.unit(lane_creep).attack(wr).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_lane, lane_creep)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "20 phys return to lane creep (2 armor -> ~18)",
            15..=20,
        ));

    // 4) Neutral creep (Kobold, 0 armor -> 20 phys return; spawned clear of lane_creep).
    let neutral = s.spawn_demo_neutral_at(wr, NeutralKind::Kobold, arena_east(-260));
    s.advance(100.ms());
    let m_neutral = s.checkpoint();
    s.unit(neutral).attack(wr).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_neutral, neutral)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "20 phys return to Kobold (0 armor -> 20)",
            18..=21,
        ));

    // 5) Missed attack (Windrun 100% evasion): returns 0 Chipped Vest damage!
    s.hero(wr).cast(windrun).until_cast();
    let m_miss = s.checkpoint();
    s.hero(melee_foe).attack(wr);
    s.advance(1.8.s());
    s.hero(melee_foe).stop();
    s.observe_damage_since(m_miss, melee_foe)
        .by_item("item_chipped_vest")
        .assert_eq(0);
}

#[test]
fn chipped_vest_break_and_mute_do_not_disable_return() {
    // Use ranged attacker (Lina, 0 innate melee damage block) so exact 40 -> ~33 return is deterministic!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                1,
                "item_chipped_vest",
                Some(item("item_enhancement_quickened")),
            )
            .item("item_vanguard"),
        Seat::dire(HeroId::LINA).east(450),
    ])
    .passive()
    .build();

    // 1) Break does NOT disable Chipped Vest passive return.
    s.hero(lion).break_passives(4.s());
    let m_break = s.checkpoint();
    s.hero(foe).attack(lion).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_break, foe)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "Chipped Vest returns ~33 phys while Broken",
            30..=35,
        ));

    // 2) Mute does NOT disable Chipped Vest passive return.
    s.advance(4.2.s());
    s.hero(lion).mute(4.s());
    let m_mute = s.checkpoint();
    s.hero(foe).attack(lion).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_mute, foe)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "Chipped Vest returns ~33 phys while Muted",
            30..=35,
        ));
}

#[test]
#[ignore = "pv3 RED: item_chipped_vest 40 physical return is fully blocked by Tidehunter L4 Kraken Shell in live Dota 7029 (act=0; broken-shell control 33 in both engines), whereas dotaoss skips damage block on the reflected hit (got 33)"]
fn chipped_vest_return_damage_blocked_by_damage_block() {
    // Tidehunter with L4 Kraken Shell (100% physical damage block >= 60) attacks the Chipped Vest
    // wearer: live 7029 blocks the vest's 40 physical return to 0.
    let (mut s, [lion, tide]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_chipped_vest",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(120)
            .level(7)
            .learn(AbilityId::KRAKEN_SHELL, 4),
    ])
    .passive()
    .build();

    // Control: with Kraken Shell broken the same Tidehunter swing takes the full return
    // (40 physical x0.825 for Tidehunter L7 armor = 33) in both engines.
    s.hero(tide).break_passives(1.5.s());
    let m0 = s.checkpoint();
    s.hero(tide).attack(lion).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m0, tide)
        .by_item("item_chipped_vest")
        .assert_eq(33);
    s.advance(2.0.s());

    let m = s.checkpoint();
    s.hero(tide).attack(lion).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m, tide)
        .by_item("item_chipped_vest")
        .assert_eq(0);
}
