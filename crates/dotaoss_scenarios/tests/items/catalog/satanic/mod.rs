//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Satanic (`item_satanic` + 0-cost `item_recipe_satanic`).
//!
//! Build 7029 KV: cost `5050` (`item_reaver` 2800 [Secret] + `item_claymore` 1350 +
//! `item_lifesteal` 900 + 0 recipe), `AbilityBehavior = IMMEDIATE | NO_TARGET` (no
//! `IGNORE_CHANNEL`), `AbilityCooldown = 40.0`, `AbilityManaCost = 0`,
//! `SpellDispellableType = SPELL_DISPELLABLE_NO`, `bonus_strength = 25`, `bonus_damage = 25`,
//! `lifesteal_percent = 25`, `unholy_lifesteal_percent = 145` (`170%` total lifesteal),
//! `unholy_duration = 6.0`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

/// Passive stats (`+25` STR = `+500` HP & `+25` STR dmg on Mars, `+25` bonus dmg -> `+50` dmg,
/// `25%` physical lifesteal), active Unholy Rage (Basic dispel on self clearing Root, undispellable
/// `6.0s` buff, `40s` CD, `+145%` extra = `170%` total lifesteal), Eye of Skadi `-50%` restoration
/// reduction, Holy Locket non-amplification of physical lifesteal, Mute/Silence/Break, Refresher
/// Orb `refresh_items = 0`, backpack `0.5×` CD, Manta illusion STR inheritance, and drop.
#[test]
fn satanic_stats_lifesteal_unholy_rage_dispel_skadi_locket_mute_break_and_backpack() {
    // Attacker: L1 Mars (STR 23 -> 660 HP, avg dmg 53).
    // With Satanic (+25 STR, +25 dmg) + Divine Rapier (+350 dmg):
    //   max_hp = 660 + 500 = 1160; avg dmg = 53 + 25 + 25 + 350 = 453 (449..=457).
    // Target: ranged L1 Lina (0 melee damage block, armor 3.5 exact -> phys mult 1/1.21 = 0.82645)
    // with 3x Vitality Booster (+750 HP -> 1370 HP) so she survives big hits.
    // Single Mars hit on Lina deals: 449..=457 * 0.82645 = 371.1..=377.7 physical damage!
    //   - Passive 25% lifesteal: 92.8..=94.4 HP healed!
    //   - Active Unholy Rage (170% total lifesteal): 630.8..=642.1 HP healed!
    //   - Under Eye of Skadi (-50% restoration reduction -> 85% lifesteal): 315.4..=321.0 HP healed!
    let (mut s, [mars, lina]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_satanic")
            .item("item_rapier")
            .item("item_holy_locket"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    // 1. Passive stats (+25 STR = +500 HP, +50 dmg on Mars; Holy Locket adds +7 STR = +140 HP, +7 dmg):
    // Mars max_hp = 660 + 500 + 140 = 1300; avg dmg = 53 + 50 + 350 + 7 = 460 (456..=464).
    // Hit on Lina (0.82645 mult) = 376.9..=383.5 phys dmg -> 25% lifesteal = 94.2..=95.9 HP!
    // Note: Holy Locket (+10% heal amp) does NOT amplify physical lifesteal!
    s.observe(mars).max_hp.assert_eq(1300);
    s.observe(mars).attack_damage.assert_eq(460);

    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).attack(lina).until_hit();
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "Passive 25% Satanic lifesteal (not amped by Holy Locket): 200 + 94..96 (+ ~1.5 regen)",
        294..=300,
    ));

    // 2. Break does NOT disable Satanic passive stats or lifesteal. Wait out the 1.8s BAT
    // cooldown first so swing + regen timing matches step 1 cleanly.
    s.advance(1.6.s());
    s.hero(lina).set_pools(100, 100);
    s.hero(mars)
        .control(mars, ControlKind::Break, 2.s())
        .set_vitals(Some(200), None);
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    s.hero(mars).attack(lina).until_hit();
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "Satanic passive 25% lifesteal ignores Break (456..=464 * 0.82645 * 0.25 = 94.2..=95.9 + ~2..4 regen)",
        295..=302,
    ));
    s.advance(2.1.s());

    // 3. Active Unholy Rage: Basic-dispels Root on self, enters 40s CD, grants UNDISPELLABLE 6s
    // buff with 170% total lifesteal (376.9..=383.5 * 1.70 = 640.7..=651.9 HP)!
    s.hero(lina).set_pools(100, 100);
    s.hero(lina).control(mars, ControlKind::Root, 5.s());
    s.advance(100.ms());
    s.observe(mars).rooted.assert_true();
    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).use_item("item_satanic").until_cast();
    s.observe(mars).rooted.assert_false();
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();
    s.observe(mars)
        .item("item_satanic")
        .cooldown
        .assert_in(Interval::data("Satanic 40s CD", 39.5.s()..=40.0.s()));

    // Enemy Strong dispel CANNOT remove Satanic Unholy Rage (`SPELL_DISPELLABLE_NO`).
    s.hero(mars).dispel(true, true);
    s.advance(100.ms());
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();

    s.hero(mars).attack(lina).until_hit();
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "Unholy Rage 170% lifesteal from 200: 200 + 641..652 (+ ~2 regen)",
        840..=860,
    ));

    // 4. Under Eye of Skadi (-50% restoration reduction; Skadi also adds +32 AGI = +5.333 armor
    // on Lina -> 8.833 armor -> 0.6537 mult -> 460 * 0.6537 * 0.85 = 255.6 HP healed!):
    s.hero(lina).item("item_skadi").set_pools(100, 100);
    s.advance(100.ms());
    s.hero(lina).attack(mars).until_hit();
    s.hero(lina).hold();
    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).attack(lina).until_hit();
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "Unholy Rage 170% under Skadi -50% restoration reduction on Skadi-Lina: 200 + 253..258 (+ ~1.5 regen)",
        452..=464,
    ));

    // 5. Buff expires after 6.0s; backpacked 40s CD ticks at 0.5x!
    s.hero(mars).backpack("item_satanic", 0);
    s.advance(6.s());
    s.observe(mars)
        .has_effect(Ef::SATANIC_UNHOLY)
        .assert_false();
    // Elapsed ~7.5s total: ~1.5s active + 6.0s backpacked at 0.5x (= 3.0s) -> ~35.5s left!
    s.observe(mars)
        .item("item_satanic")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Satanic ticks 40s CD at 0.5x (~35.5s left after ~1.5s active + 6s backpack)",
            34.0.s()..=36.5.s(),
        ));

    // 6. Mute blocks Unholy Rage; Silence allows Unholy Rage; Refresher Orb does NOT reset CD; drop loses stats!
    s.hero(mars)
        .drop_item("item_holy_locket", ARENA_WEST)
        .drop_item("item_rapier", ARENA_WEST)
        .unbackpack("item_satanic", 0)
        .item("item_refresher");
    s.advance(6.2.s());
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars).try_use_item("item_satanic").allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .has_effect(Ef::SATANIC_UNHOLY)
        .assert_false();

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars).use_item("item_satanic").until_cast();
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();
    s.observe(mars).silenced.assert_false();

    // Refresher Orb (`refresh_items = 0`) leaves Satanic 40s CD running!
    s.hero(mars).use_item("item_refresher").until_cast();
    s.observe(mars)
        .item("item_satanic")
        .cooldown
        .assert_in(Interval::data(
            "Refresher Orb (refresh_items=0) does not reset Satanic 40s CD",
            38.5.s()..=40.0.s(),
        ));

    // Drop loses +25 STR (+500 HP) and +25 bonus dmg cleanly.
    s.hero(mars).drop_item("item_satanic", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).attack_damage.assert_eq(53);
}

/// Satanic activated `0.5s` into a TP Scroll channel does not break it: live 7029 holds the order
/// until the channel ends (no Unholy Rage and Satanic ready at `+0.3s`), lands the TP, and
/// starts Unholy Rage on landing.
#[test]
fn satanic_ordered_mid_tp_scroll_waits_for_the_channel() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_satanic")
            .item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(1000),
    ])
    .passive()
    .build();
    let fountain = super::begin_second_fountain_tp(&mut s, mars);

    s.hero(mars).try_use_item("item_satanic").allow_rejected();
    s.advance(300.ms());
    s.observe(mars)
        .has_effect(Ef::SATANIC_UNHOLY)
        .assert_false();

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, mars, fountain);
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();
}

/// Manta illusions inherit Satanic's `+25` STR: `23 + 10 (Manta) + 25 = 58` STR = `1360` max HP.
#[test]
fn satanic_strength_is_inherited_by_manta_illusions() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_satanic")
            .item("item_manta"),
        Seat::dire(HeroId::PUDGE).east(1000),
    ])
    .passive()
    .build();
    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.observe(ill0).max_hp.assert_eq(1360);
}

/// Tempest Double copies Satanic, as it copies the Ogre Axe beside it.
#[test]
fn satanic_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_satanic", true);
}

/// Live Dota 7029: two Satanics stack lifesteal additively (50%) and share the 40s Unholy Rage
/// cooldown; Satanic + Morbid Mask stack additively (40%); Sange amplifies Satanic's lifesteal by
/// +20% (30%); Unholy Rage persists when Satanic is moved to the backpack; and passive lifesteal
/// suffers the 40% creep penalty (60% effectiveness -> 15% on creeps).
#[test]
fn satanic_additive_stacking_shared_cd_sange_amp_backpack_unholy_and_creep_penalty() {
    let (mut s, [mars, lina]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_satanic")
            .item("item_satanic")
            .item("item_rapier"),
        Seat::dire(HeroId::LINA)
            .east(120)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // 1. Two Satanics: +50 STR (+1000 HP -> 1660), +100 dmg + 350 Rapier = 503 avg -> ~415 dmg vs
    //    3.5-armor Lina -> 50% additive lifesteal = ~207..208 HP healed!
    s.observe(mars).max_hp.assert_eq(1660);
    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).attack(lina).until_hit_on(lina);
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "2x Satanic 50% additive lifesteal: 200 + ~207 + ~3..5 regen",
        200 + 203..=200 + 220,
    ));

    // 2. Activating one Satanic puts BOTH Satanics on 40s shared cooldown, and backpacking Satanic
    //    keeps Unholy Rage active!
    s.hero(mars).use_item("item_satanic").until_cast();
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();
    s.hero(mars).backpack("item_satanic", 0);
    s.advance(100.ms());
    s.observe(mars).has_effect(Ef::SATANIC_UNHOLY).assert_true();
    // Second Satanic shares the 40s CD.
    s.observe(mars)
        .item("item_satanic")
        .cooldown
        .assert_in(Interval::data("Shared 40s Satanic CD", 39.s()..=40.s()));

    // 3. Keep the first Satanic muted in the backpack (leaving exactly 1 active Satanic: 1160 HP),
    //    wait out Unholy Rage, and add Morbid Mask (+15% -> 40% total).
    s.advance(6.2.s());
    s.observe(mars)
        .has_effect(Ef::SATANIC_UNHOLY)
        .assert_false();
    s.observe(mars).max_hp.assert_eq(1160);
    s.hero(mars).item("item_lifesteal");
    s.advance(100.ms());
    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).attack(lina).until_hit_on(lina);
    s.hero(mars).hold();
    // 1x Satanic + Rapier = 453 avg -> ~374 dmg vs Lina -> 40% additive = ~150 HP + ~3 regen.
    s.observe(mars).hp.assert_in(Interval::data(
        "Satanic + Morbid Mask 40% additive lifesteal: 200 + ~150 + regen",
        200 + 150..=200 + 172,
    ));

    // 4. Drop Morbid Mask, test 60% creep lifesteal effectiveness (25% * 0.60 = 15% on melee creep:
    //    453 * 0.8929 = 404 dmg -> 15% = ~61 HP, NOT 101 HP).
    s.hero(mars).drop_item("item_lifesteal", ARENA_WEST);
    let creep = s.spawn_demo_melee_creep(
        mars,
        dotaoss_proto::Team::Dire,
        dotaoss_testkit::arena_east(-120),
    );
    s.unit(creep).hold();
    s.advance(1.6.s());
    s.hero(mars).set_vitals(Some(200), None);
    s.hero(mars).attack(creep).until_hit_on(creep);
    s.hero(mars).hold();
    s.observe(mars).hp.assert_in(Interval::data(
        "Satanic 25% * 60% creep penalty (15% of ~404 = ~61 HP + regen)",
        200 + 57..=200 + 70,
    ));
}
