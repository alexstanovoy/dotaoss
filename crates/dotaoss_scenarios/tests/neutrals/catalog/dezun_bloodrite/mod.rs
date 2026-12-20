//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Dezun Bloodrite
//! (`item_dezun_bloodrite`, Tier 4 neutral artifact).
//!
//! Covers: 25% of mana cost paid as HP removal on both hero abilities and active items (while
//! still paying 100% mana), non-lethal floor at 1 HP, does not trigger Blink Dagger 3 s damage
//! lockout or cancel Healing Salve, Break invariance, +20% AoE widening (`aoe_pct`) on Veil of
//! Discord (900 -> 1080 u) vs control, and non-VScript Tier 4 Madstone crafting + Dormant Curio
//! +26% AoE potency checks.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn dezun_bloodrite_25pct_hp_removal_on_abilities_and_items_non_lethal_and_no_blink_cancel() {
    // L1 Lina (620 HP, 411 mana) with Dezun Bloodrite (T4) + Fleetfooted (only +115 MS):
    // - Casting Dagon 1 (120 mana) spends 120 mana AND removes 25% = 30 HP!
    // - Casting R1 Dragon Slave (90 mana) spends 90 mana AND removes 25% = 22.5 HP!
    // - HP removal is non-lethal (at 10 HP, casting Dagon leaves Lina alive at 1 HP!),
    //   does NOT trigger Blink Dagger's 3 s damage-taken lockout, and persists through Break!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item(ItemId::DAGON)
            .item(ItemId::BLINK_DAGGER)
            .neutral(
                4,
                "item_dezun_bloodrite",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(400)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Active item cast (Dagon 1: 120 mana -> -30 HP removal, Blink CD stays 0!).
    let hp0 = s.observe(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    (hp0 - s.observe(lina).hp).assert_in(Interval::data(
        "Dagon 120 mana * 25% = 30 HP removal",
        28..=31,
    ));
    s.observe(lina)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_eq(0.s());

    // 2. Hero ability cast (R1 Dragon Slave: 90 mana -> -22.5 HP removal) while Broken!
    s.hero(lina).refresh_hero(true, true).break_passives(2.s());
    s.advance(100.ms());
    let hp1 = s.observe(lina).hp;
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    (hp1 - s.observe(lina).hp).assert_in(Interval::data(
        "Dragon Slave 90 mana * 25% = 22.5 HP removal (Break invariant)",
        21..=24,
    ));

    // 3. Non-lethal at low HP (10 HP, cast 120-mana Dagon -> survives at 1..2 HP!).
    s.hero(lina)
        .refresh_hero(true, true)
        .set_vitals(Some(10), None);
    s.advance(100.ms());
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe(lina).alive.assert_true();
    s.observe(lina).hp.assert_in(Interval::data(
        "non-lethal floor at 1 HP + 0.1s regen",
        1..=2,
    ));
}

#[test]
fn dezun_bloodrite_20pct_aoe_widens_veil_of_discord_900_to_1080() {
    // Veil of Discord debuff_radius = 900 (affected_by_aoe_increase = 1):
    // - Control Lina without Dezun Bloodrite misses enemy at 1000 u (> 900 + 24 hull = 924).
    // - Dezun Bloodrite (+20% AoE -> 900 * 1.20 = 1080 u) hits enemy at 1000 u and misses at 1150 u!
    let (mut s, [lina_ctrl, lina_db, foe_1000, foe_1150]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_veil_of_discord"),
        Seat::rad(HeroId::LINA)
            .offset(0, 100)
            .item("item_veil_of_discord")
            .neutral(
                4,
                "item_dezun_bloodrite",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::EARTHSHAKER).east(1000),
        Seat::dire(HeroId::EARTHSHAKER).east(1150),
    ])
    .passive()
    .build();

    // Control Lina at ARENA_WEST misses foe_1000 (1000 u > 924).
    s.hero(lina_ctrl)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_1000)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_false();

    // Dezun Bloodrite Lina moved to ARENA_WEST hits foe_1000 (1000 <= 1080) and misses foe_1150 (1150 > 1104)!
    s.hero(lina_ctrl).at(dotaoss_testkit::arena_offset(-300, 0));
    s.hero(lina_db).at(dotaoss_testkit::ARENA_WEST);
    s.advance(100.ms());
    s.hero(lina_db)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_1000)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
    s.observe(foe_1150)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_false();
}
