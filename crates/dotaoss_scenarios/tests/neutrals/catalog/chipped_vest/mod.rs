//! Comprehensive parity scenarios for Chipped Vest (`item_chipped_vest`, Tier 1 neutral
//! artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 1 (`0:00`, craft cost `6` Madstone, `pool_a`),
//! `PASSIVE`, `hp_regen = 0`, `damage_return_hero = 40`, `damage_return_creep = 20` (physical
//! reflected damage on landed attacks, mitigated by attacker armor and damage block).

mod legacy_non_vscript;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId, HeroId, Team};
use dotaoss_scenarios::Build as _;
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
    //    see chipped_vest_return_damage_blocked_by_damage_block for the exact Damage Block check!).
    let m_melee = s.checkpoint();
    s.hero(melee_foe).attack(wr).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(m_melee, melee_foe)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "40 phys return to L1 Sven (21 blocked .. 35 unblocked)",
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

/// Live Dota 7.42a (`build 7029`): Debuff Immunity (Black King Bar) on the attacker blocks
/// Chipped Vest's physical damage return completely (0 damage returned and Blink Dagger is NOT
/// placed on its 3s damage lockout), whereas an un-BKB'd attack returns ~33 physical damage.
#[test]
fn chipped_vest_bkb_attacker_takes_zero_return_and_keeps_blink_ready() {
    let (mut s, [lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                1,
                "item_chipped_vest",
                Some(item("item_enhancement_quickened")),
            )
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .east(350)
            .items(["item_black_king_bar", "item_blink"]),
    ])
    .passive()
    .build();

    s.advance(3500.ms());
    // Control: without BKB, Lina's attack takes ~33 physical return from Chipped Vest.
    let m0 = s.checkpoint();
    s.hero(lina).attack(lion).until_hit_on(lion);
    s.hero(lina).stop();
    s.advance(200.ms());
    s.observe_damage_since(m0, lina)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data("un-BKB Lina takes ~33 return", 31..=35));
    s.advance(3500.ms());

    // Probe: with BKB active, Chipped Vest returns 0 damage and Blink stays at 0s CD.
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(lina).attack(lion).until_hit_on(lion);
    s.hero(lina).stop();
    s.advance(200.ms());
    s.observe_damage_since(m1, lina)
        .by_item("item_chipped_vest")
        .assert_eq(0);
    s.observe(lina)
        .item("item_blink")
        .cooldown
        .assert_eq(0.ms());
}

/// Live Dota 7.42a (`build 7029`): Chipped Vest treats Lone Druid's Spirit Bear
/// (`ConsideredHero = 1`) as a hero (40 damage return, not 20 creep return).
#[test]
#[ignore = "pv3 RED: Chipped Vest returns creep damage (20) instead of hero damage (40) to Spirit Bear (ConsideredHero=1): 10 hits live 7029 deal 379/345 (2/2 stability runs, with 50% innate 16-block; real-hero control 34==34), dotaoss 220"]
fn chipped_vest_returns_hero_damage_to_spirit_bear() {
    let (mut s, [lion, druid, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                1,
                "item_chipped_vest",
                Some(item("item_enhancement_quickened")),
            )
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::LONE_DRUID).east(260).level(1),
        Seat::dire(HeroId::LINA).east(350),
    ])
    .passive()
    .build();

    // Control: real hero (L1 Lina, 3.5 armor -> 0.8264) takes 40 hero return (~33 dmg) on 1 hit.
    let m0 = s.checkpoint();
    s.hero(lina).attack(lion).until_hit_on(lion);
    s.hero(lina).stop();
    s.advance(200.ms());
    s.observe_damage_since(m0, lina)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "Control: real hero Lina takes ~33 hero return",
            31..=35,
        ));
    s.hero(lina).at(arena_east(1200)).hold();

    s.hero(druid).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(
        druid,
        AbilityId::SPIRIT_BEAR,
        "npc_dota_lone_druid_bear1",
        0,
    );
    s.unit(bear).at(arena_east(120)).stop();
    s.hero(druid).at(arena_east(800)).hold();
    s.advance(200.ms());

    // 10 hits from bare L1 Spirit Bear (110 AS, BAT 1.5 -> 1.3636s/hit -> hit 10 lands at 12.27s,
    // hit 11 at 13.64s -> 12.8s after first hit guarantees 10 hits with >0.5s clearance both sides).
    // Bear armor = -1 (mult 1.0566):
    //   Hero return (40): even with 10/10 innate 16-blocks = 254; expected 5 blocks = 338; max 423.
    //   Creep return (20): 0 blocks = 211; 5 blocks = 127.
    let m = s.checkpoint();
    s.unit(bear).attack(lion).until_hit_on(lion);
    s.advance(12.8.s());
    s.unit(bear).stop();
    s.advance(300.ms());
    s.observe_damage_since(m, bear)
        .by_item("item_chipped_vest")
        .assert_in(Interval::data(
            "10 hits from Spirit Bear vs Chipped Vest: hero 40 return -> 250..=430 (vs creep 20 return <= 220)",
            250..=430,
        ));
}
