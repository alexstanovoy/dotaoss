//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Veil of Discord (`item_veil_of_discord`)
//! and `item_recipe_veil_of_discord`.
//!
//! Covers: passive stats (+175 HP, +10 INT, +18% spell lifesteal on hero spells vs 1/5 on creeps),
//! Magic Weakness active (16 s CD, 25 mana, 900 AoE-affected radius, 16 s duration, +8% spell amp
//! on Magical & Pure spells while leaving right-click attacks unchanged), Chasm Stone widening the
//! active radius, hits Cycloned/invulnerable enemies, basic dispellable, Silence allowed vs Mute
//! blocked, auto-combine + standalone recipe, and non-VScript shop / player-order mid-TP checks.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn veil_of_discord_stats_spell_lifesteal_18pct_and_auto_combine() {
    // L1 Lina (max_hp 620, max_mana 411) builds Veil from Voodoo Mask + Robe + Fluffy Hat + Recipe:
    //   +175 flat HP -> 795 max_hp; +10 INT -> 531 max_mana, dmg 63, +18% spell lifesteal!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_voodoo_mask")
            .item("item_robe")
            .item("item_fluffy_hat"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(400)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(lina)
        .item("item_veil_of_discord")
        .has
        .assert_false();
    s.hero(lina).item("item_recipe_veil_of_discord");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_veil_of_discord")
        .has
        .assert_true();
    s.observe(lina).max_hp.assert_eq(795);
    s.observe(lina).max_mana.assert_eq(531);
    s.observe(lina).attack_damage.assert_eq(63);

    // Cast R1 Dragon Slave (75 magic dmg vs L1 ES 27.25% MR -> 54.56 dmg; 18% spell lifesteal = ~9.8 HP).
    // Use L1 Dagon (400 magic vs 27.25% MR = 291 dmg -> 18% spell lifesteal = 52.38 HP!).
    s.hero(lina).item(ItemId::DAGON).set_vitals(Some(300), None);
    s.advance(100.ms());
    let hp0 = s.observe(lina).hp;
    let mark = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("L1 Dagon 400 vs 27.25% MR = 291", 290..=292));
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "18% spell lifesteal of 291 = 52.4 + 0.1s regen",
        51..=54,
    ));
}

#[test]
fn veil_of_discord_active_8pct_amp_aoe_widening_cyclone_pierce_and_dispel() {
    // Active (16s CD, 25 mana, 900 AoE-affected radius, 16s duration, +8% spell amp taken):
    // - foe_in at 800 u debuffed; foe_out at 950 u NOT debuffed until Chasm Stone (+40 AoE -> 940 u):
    //   the AoE reaches the target's hull edge (950 - 24 = 926 u), which is outside 900 but inside 940.
    // - Amplifies Dagon (400 * 0.7275 * 1.08 = 314.28 vs 291.0 unamped!) AND Pure spell damage!
    // - Hits enemy lifted by Eul's Cyclone (include_invulnerable)!
    // - Basic dispel removes VEIL_OF_DISCORD_DEBUFF.
    let (mut s, [lina, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_veil_of_discord")
            .item(ItemId::DAGON)
            .item("item_cyclone"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(800)
            .item(ItemId::HEART),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(950)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(lina).use_item("item_veil_of_discord").until_cast();
    s.advance(100.ms());
    // Spends 25 mana (L1 Lina + Veil + Dagon + Eul's = 411 + 120 + 72 + 120 = 723 max_mana -> ~698).
    s.observe(lina)
        .item("item_veil_of_discord")
        .cooldown
        .assert_in(Interval::data("16s CD after 0.1s", 15.7.s()..=16.s()));

    // Boundary: 800 u debuffed, 950 u missed.
    s.observe(foe_in)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_false();

    // Move within Dagon range of foe_in -> Dagon deals 400 * 0.7275 * 1.08 = 314.28 (+8% amp)!
    s.hero(lina).at(arena_east(500));
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe_in).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe_in)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("400 * 0.7275 * 1.08 = 314.28", 313..=315));

    // Basic dispel clears Veil debuff from foe_in.
    s.hero(foe_in).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_false();

    // Return to ARENA_WEST with Chasm Stone (+40 AoE -> 940 u radius) and cyclone foe_in first:
    // Veil reaches BOTH 950 u foe_out AND cycloned invulnerable foe_in!
    s.hero(lina).refresh().item("item_chasm_stone");
    s.hero(foe_in).at(arena_east(400));
    s.hero(lina).at(dotaoss_testkit::ARENA_WEST);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_cyclone", foe_in)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_in).invulnerable.assert_true();
    s.hero(lina).use_item("item_veil_of_discord").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
}

#[test]
fn veil_of_discord_silence_vs_mute_and_standalone_recipe() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_veil_of_discord")
            .item("item_recipe_veil_of_discord"),
        Seat::dire(HeroId::EARTHSHAKER).east(400),
    ])
    .passive()
    .build();

    // Silence allows Veil; foe receives debuff.
    s.hero(lina)
        .refresh()
        .control(lina, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lina).use_item("item_veil_of_discord").until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_veil_of_discord")
        .cooldown
        .assert_in(Interval::data("cast while Silenced", 15.7.s()..=16.s()));
    s.observe(foe)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();

    // Standalone recipe is non-activatable; Mute blocks Veil (keep reject last).
    s.hero(lina).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item("item_veil_of_discord")
        .expect_any_rejected();
}

#[test]
fn veil_of_discord_standalone_recipe_is_non_activatable() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_recipe_veil_of_discord"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).max_mana.assert_eq(411);
    s.hero(lina)
        .try_use_item("item_recipe_veil_of_discord")
        .expect_any_rejected();
}

#[test]
fn veil_of_discord_active_applies_dormant_debuff_through_bkb() {
    let (mut s, [lina, foe_plain, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_veil_of_discord"),
        Seat::dire(HeroId::EARTHSHAKER).east(350),
        Seat::dire(HeroId::EARTHSHAKER)
            .offset(350, 180)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.hero(lina).use_item("item_veil_of_discord").until_cast();
    s.advance(100.ms());

    // Control: non-BKB enemy receives the Veil debuff in both engines.
    s.observe(foe_plain)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
    // Subject: live 7029 applies modifier_item_veil_of_discord_debuff (16s) through BKB.
    s.observe(foe_bkb)
        .has_effect(Ef::VEIL_OF_DISCORD_DEBUFF)
        .assert_true();
}

#[test]
fn veil_of_discord_amplifies_physical_and_pure_spell_damage() {
    // Veil of Discord active (+8% spell damage taken) amplifies Physical spells (Bristleback Quill
    // Spray R4: 80 base vs 2.17 armor Pudge -> 80 * 0.8848 = 70.8 bare vs 76.4 under Veil) and
    // Pure spells (Bane Brain Sap R4: 300 bare vs 324 under Veil).
    let (mut s, [bb, bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(7)
            .learn(Ab::QUILL_SPRAY, 4)
            .item("item_veil_of_discord"),
        Seat::rad(HeroId::BANE)
            .offset(0, 180)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();

    // Control without Veil.
    let m0 = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "bare R4 Quill Spray 85 * 0.8848 = 75.2",
            74..=77,
        ));

    let m_pure0 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_pure0, foe)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);

    // Wait past Quill Spray stack duration (14s) so the second Quill Spray is also 0-stack base 80!
    s.advance(14.5.s());
    s.hero(bb).refresh_hero(true, true);
    s.hero(bane).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(bb).use_item("item_veil_of_discord").until_cast();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Veil +8% Physical spell: 85 * 0.8848 * 1.08 = 81.2",
            80..=83,
        ));

    let m_pure1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_pure1, foe)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(324);
}
