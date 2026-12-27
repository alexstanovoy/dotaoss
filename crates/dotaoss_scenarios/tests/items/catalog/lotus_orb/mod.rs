//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Lotus Orb
//! (`item_lotus_orb`) and its paid recipe (`item_recipe_lotus_orb`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Lotus Orb (`item_lotus_orb`, 3850g = Perseverance 1400 + Platemail 1400 + Energy Booster 800 + Recipe 250):
/// +10 armor, +6.5 HP/s, +4.0 mana/s, +250 max mana.
/// Active Echo Shell (15s CD, 175 mana, 900u range, friendly heroes only, 5.0s duration):
/// - Applies Basic Dispel on cast (cleanses Silence/Root/Slow).
/// - Applies `modifier_item_lotus_orb_active` (undispellable by enemy basic dispel!).
/// - Reflects hostile unit-targeted spells & items (e.g. Dagon, Laguna Blade) without blocking the original.
#[test]
fn lotus_orb_auto_combine_stats_basic_dispel_reflection_and_duration() {
    let (mut s, [lion, ally, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart"),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 300))
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .level(6)
            .at(arena_east(400))
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_dagon")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Perseverance + Platemail + Energy Booster + Recipe Lotus Orb -> Lotus Orb.
    // L1 Lion: armor 3.0 -> 13.0, max_mana 303 -> 553.
    s.observe(lion).armor.assert_eq(Fixed::from_int(3));
    s.observe(lion).max_mana.assert_eq(303);
    s.hero(lion)
        .item("item_pers")
        .item("item_platemail")
        .item("item_energy_booster")
        .item("item_recipe_lotus_orb");
    s.advance(100.ms());
    s.observe(lion).item("item_lotus_orb").has.assert_true();
    s.observe(lion)
        .item("item_recipe_lotus_orb")
        .has
        .assert_false();
    s.observe(lion).armor.assert_eq(Fixed::from_int(13));
    s.observe(lion).max_mana.assert_eq(553);

    // 1. Cast Echo Shell on Silenced/Rooted ally (within 900u) -> Basic Dispel cleanses BOTH!
    s.hero(lina).control(ally, ControlKind::Silence, 4.s());
    s.hero(lina).control(ally, ControlKind::Root, 4.s());
    s.advance(100.ms());
    s.observe(ally).silenced.assert_true();
    s.observe(ally).rooted.assert_true();

    s.hero(lion)
        .use_item_on("item_lotus_orb", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally).silenced.assert_false();
    s.observe(ally).rooted.assert_false();
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.observe(lion)
        .item("item_lotus_orb")
        .cooldown
        .assert_in(Interval::data(
            "Lotus Orb 15.0s CD on cast",
            14.6.s()..=15.0.s(),
        ));
    // Echo Shell buff itself is undispellable by enemy basic dispel!
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();

    // 2. Hostile Dagon 1 (400 Magical) cast by Lina onto Echo-Shelled ally:
    // BOTH ally AND Lina take Dagon damage!
    // Ally Lion MR 27.375%: 400 * 0.72625 = 290.5 -> 290..291.
    // Lina L6 (INT 48 + Dagon 6 = 54 INT -> MR 25 + 54*0.125 = 31.75%): 400 * 0.6825 = 273!
    let m_dag = s.checkpoint();
    s.hero(lina).use_item_on("item_dagon", ally).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_dag, ally)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Original Dagon hits Echo-Shelled ally (290..291)",
            289..=292,
        ));
    s.observe_damage_since(m_dag, lina)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Reflected Dagon hits caster L6 Lina (273)",
            271..=275,
        ));

    // 3. Duration timeline: still active at ~2.5s, expired past 5.0s!
    s.advance(2.3.s());
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
    s.advance(2.7.s());
    s.observe(ally)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_false();

    // 4. Backpack 0.5x CD tick rate (use backpack("item_lotus_orb", 0) since Heart is in slot 0!).
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_lotus_orb", lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(lion).backpack("item_lotus_orb", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_lotus_orb")
        .cooldown
        .assert_in(Interval::data(
            "Lotus Orb backpack 0.5x CD (~12.8s)",
            12.3.s()..=13.3.s(),
        ));
}

/// Lotus Orb edge cases:
/// - Lotus + Linken's Sphere combo: Linken's blocks incoming Laguna Blade AND Lotus STILL reflects it!
/// - Lotus vs Lotus: NO infinite reflection loop (reflected Laguna Blade is NOT reflected back!).
/// - Neutral active item (Psychic Headband) is NOT reflected by Lotus Orb.
/// - Mute blocks Lotus Orb (Silence does NOT); cannot cast on enemies.
#[test]
fn lotus_orb_linkens_combo_no_loop_ignores_neutrals_and_mute_vs_silence() {
    let (mut s, [lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_lotus_orb")
            .item("item_sphere")
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .level(6)
            .at(arena_east(400))
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_lotus_orb")
            .item("item_heart")
            .item("item_heart")
            .neutral(2, "item_psychic_headband", None),
    ])
    .passive()
    .build();

    // 1. Lotus + Linken's combo AND Lotus vs Lotus (no loop!):
    // Both Lion (with Linken's) and Lina activate Echo Shell; Lina casts Laguna Blade on Lion:
    // - Linken's blocks Lina's Laguna Blade on Lion (0 dmg on Lion!).
    // - Lotus STILL reflects Laguna Blade back onto Lina (L6 Lina INT 48 -> MR 31% -> 450 * 0.69 = 310.5 -> 310..311!).
    // - Lina's Echo Shell does NOT reflect the reflected copy back onto Lion (0 dmg on Lion!).
    s.hero(lion)
        .use_item_on("item_lotus_orb", lion)
        .until_cast();
    s.hero(lina)
        .use_item_on("item_lotus_orb", lina)
        .until_cast();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, lion).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);
    s.observe_damage_since(m1, lina)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Reflected Laguna Blade instant hits L6 Lina (360 * 0.69 = 248.4)",
            248..=250,
        ));

    // 2. Neutral active (Psychic Headband push) is NOT reflected by Lotus Orb!
    s.hero(lion).at(ARENA_WEST).stop();
    s.hero(lina).at(arena_east(400)).stop();
    s.advance(100.ms());
    s.hero(lina).use_neutral_on(lion).until_cast();
    s.advance(500.ms());
    s.observe(lina).pos.assert_eq(arena_east(400));

    // 3. Cannot cast Lotus Orb on enemy; Mute blocks Lotus Orb; Silence allows self-cast (and dispels Silence!).
    s.hero(lion).refresh_hero(true, true);
    s.advance(5.s()); // wait for old Echo Shell expiry
    s.hero(lion)
        .try_use_item_on("item_lotus_orb", lina)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_lotus_orb")
        .cooldown
        .assert_eq(0.s());

    s.hero(lina).control(lion, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_lotus_orb", lion)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_false();
    s.advance(1.2.s());

    s.hero(lina).control(lion, ControlKind::Silence, 3.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_lotus_orb", lion)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion).silenced.assert_false();
    s.observe(lion)
        .has_effect(Ef::LOTUS_ORB_ACTIVE)
        .assert_true();
}

/// Live Dota 7.42a (`build 7029`): a spell reflected by Echo Shell uses the original caster's
/// Aghanim's Scepter upgrade state, not the Lotus Orb wearer's (Scepter Arc Warden Flux reflected
/// by a non-Scepter wearer silences Arc Warden; non-Scepter Flux reflected by a Scepter wearer
/// does not silence Arc Warden).
#[test]
fn lotus_orb_reflected_flux_inherits_casters_scepter_not_wearers() {
    let (mut s, [wearer, caster]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .at(ARENA_WEST)
            .items(["item_lotus_orb", "item_heart"]),
        Seat::dire(HeroId::ARC_WARDEN)
            .level(18)
            .at(arena_east(400))
            .skills(&[(Ab::FLUX, 4)])
            .items(["item_ultimate_scepter", "item_heart"]),
    ])
    .passive()
    .build();

    // 1. Caster WITH Scepter -> Wearer WITHOUT Scepter: reflected Flux silences caster!
    s.hero(wearer)
        .use_item_on("item_lotus_orb", wearer)
        .until_cast();
    s.advance(100.ms());
    s.hero(caster)
        .cast_on(Ab::FLUX, wearer)
        .until_effect(caster, Ef::FLUX_DEBUFF);
    s.observe(caster).silenced.assert_true();

    // 2. Caster drops Scepter, Wearer picks up Scepter: reflected Flux does NOT silence caster!
    s.wait_effect_end(caster, Ef::FLUX_DEBUFF);
    s.wait_effect_end(wearer, Ef::FLUX_DEBUFF);
    s.hero(caster)
        .drop_item("item_ultimate_scepter", arena_east(500));
    s.hero(wearer)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.hero(caster).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(wearer)
        .use_item_on("item_lotus_orb", wearer)
        .until_cast();
    s.advance(100.ms());
    s.hero(caster)
        .cast_on(Ab::FLUX, wearer)
        .until_effect(caster, Ef::FLUX_DEBUFF);
    s.observe(caster).silenced.assert_false();
}
