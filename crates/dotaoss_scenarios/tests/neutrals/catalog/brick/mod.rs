//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Brick (`item_brick`, Tier 2 neutral artifact).
//!
//! Build 7029 KV: `ItemIsNeutralActiveDrop = 1`, `ItemPurchasable = 0`, `ItemSellable = 0`,
//! `AbilityBehavior = UNIT_TARGET`, `AbilityUnitDamageType = DAMAGE_TYPE_PHYSICAL`,
//! `AbilityCooldown = 30`, `AbilityCastRange = 600`, `damage = 150` (`apply_curio_bonus = 1`),
//! `barrier_damage = 200` (`apply_curio_bonus = 1`), `projectile_speed = 1400`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

/// Brick launches a `1400 u/s` physical projectile (`30s` CD, `600` cast range) that deals `150`
/// physical damage (armor-mitigated, credited to `item_brick`), ignores Linken's Sphere, pierces
/// BKB (physical), drains Pipe/Pavise barriers before touching HP, is blocked by Mute (not
/// Silence), and ignores Break.
#[test]
fn brick_projectile_timeline_physical_dmg_barrier_drain_linkens_bkb_mute_and_silence() {
    // Target: ranged L1 Lina (armor 3.5 exact -> phys mult 1/1.21 = 0.82645).
    // Linken's target: ranged L1 Lion (zero melee damage block! Base AGI 15 + Linken's 16 = 31 AGI
    // -> armor 31/6 = 5.1667 -> phys mult 1/1.31 = 0.76336 -> 150 * 0.76336 = 114.5)!
    // Brick 150 physical dmg on 3.5-armor Lina: 150 * 0.82645 = 123.97 -> 124 (123..=125)!
    // Flight 500u at 1400 u/s = 0.357s -> mid-flight at 0.15s: 0 dmg; at 0.55s: landed!
    let (mut s, [mars, lina, lion]) = TestServer::arena([
        Seat::rad(HeroId::MARS).neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    // 1. Throw Brick at 3.5-armor Lina at 500u: enters 30s CD, mid-flight 0 dmg, lands for ~124!
    let m_hit = s.checkpoint();
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.observe(mars)
        .item("item_brick")
        .cooldown
        .assert_in(Interval::data("Brick 30s CD", 29.5.s()..=30.0.s()));
    s.advance(150.ms());
    s.observe_damage_since(m_hit, lina)
        .by_item("item_brick")
        .assert_eq(0);
    s.advance(400.ms());
    s.observe_damage_since(m_hit, lina)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick 150 physical on 3.5-armor Lina (150/1.21 = 123.97)",
            123..=125,
        ));

    // 2. Brick drains barriers (Pipe + Pavise -> 200 barrier drain + 150 physical absorbed by
    // Pipe 425 magical barrier + Pavise 300 physical barrier) so Lina's HP stays untouched!
    s.hero(mars).refresh_hero(true, true);
    s.hero(lina)
        .item("item_pipe")
        .item("item_pavise")
        .set_pools(100, 100);
    s.advance(100.ms());
    s.hero(lina).use_item("item_pipe").until_cast();
    s.hero(lina).use_item_on("item_pavise", lina).until_cast();
    s.advance(100.ms());
    // Check HP stays at full max HP (Lina 620 + BKB +10 STR (+200) + Pavise (+175) = 995; check
    // exact live max HP once Pavise is equipped!).
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.advance(600.ms());
    s.observe(lina).hp.assert_in(Interval::data(
        "Brick fully absorbed by Pipe + Pavise barriers (Lina + BKB + Pavise = 995)",
        990..=1000,
    ));

    // 3. Brick ignores Linken's Sphere (Linken's CD stays 0, ranged Lion takes exact Brick damage!).
    s.hero(mars).refresh_hero(true, true);
    let m_link = s.checkpoint();
    s.hero(mars).use_neutral_on(lion).until_cast();
    s.advance(500.ms());
    s.observe(lion)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    // Lion (base armor 3.0 + Linken's 16/6 = 5.667 -> mult 1/1.34 = 0.7463 -> 150 * 0.7463 = 111.94)!
    s.observe_damage_since(m_link, lion)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick pierces Linken's on ranged 5.67-armor Lion: 111.94",
            111..=113,
        ));

    // 4. Mute blocks Brick; Silence & Break allow Brick, and physical Brick pierces active BKB!
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_brick", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars).item("item_brick").cooldown.assert_eq(0.s());

    s.advance(2.1.s());
    s.hero(lina)
        .dispel(false, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(mars)
        .control(mars, ControlKind::Silence, 2.s())
        .control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(mars).use_neutral_on(lina).until_cast();
    s.advance(600.ms());
    // Lina with Pavise (+3 armor -> 6.5 armor -> mult 1/(1+0.39) = 0.7194 -> 150 * 0.7194 = 107.9)!
    s.observe_damage_since(m_bkb, lina)
        .by_item("item_brick")
        .assert_in(Interval::data(
            "Brick physical pierces BKB on 6.5-armor Lina: 107.9",
            106..=110,
        ));
}
