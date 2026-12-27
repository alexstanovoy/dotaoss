//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Glimmer Cape (`item_glimmer_cape`)
//! and its paid recipe (`item_recipe_glimmer_cape`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{DamageKind, EffectId, Fixed, HeroId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn glimmer_cape_recipe_combine_passive_mr_stacking() {
    // Glimmer Cape (`item_glimmer_cape`, cost 2150):
    //   Recipe: item_shadow_amulet* (900) + item_shawl (450) + item_recipe_glimmer_cape (800) = 2150.
    //   Passive: +20% MR (stacks multiplicatively with hero MR and duplicate Glimmer Capes).
    // Lion L1 base MR: 25% + 19*0.125% = 27.375% -> 500 magic = 500 * 0.72625 = 363.1 -> 363..364.
    // 1x Glimmer Cape (+20% MR): 363.125 * 0.80 = 290.5 -> 290..291.
    // 2x Glimmer Cape (+20% x2): 363.125 * 0.64 = 232.4 -> 232..234.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart"),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    // Control: standalone recipe grants zero MR.
    s.hero(lion).item("item_recipe_glimmer_cape");
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(lion, 500, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m0, lion).assert_in(Interval::data(
        "500 magic on Lion (27.375% MR) = 363.1..364",
        363..=365,
    ));

    // Combine into 1x Glimmer Cape -> 500 * 0.72625 * 0.80 = 290.5..291.
    s.hero(lion).item("item_shadow_amulet").item("item_shawl");
    s.advance(200.ms());
    s.observe(lion).item("item_glimmer_cape").has.assert_true();
    s.observe(lion)
        .item("item_recipe_glimmer_cape")
        .has
        .assert_false();
    s.set_hp(lion, 1200);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(lion, 500, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m1, lion).assert_in(Interval::data(
        "500 magic with 1x Glimmer Cape (0.72625 * 0.80) = 290.5..291",
        290..=292,
    ));

    // 2x Glimmer Cape -> multiplicative MR: 500 * 0.72625 * 0.64 = 232.4..233.
    s.hero(lion).item("item_glimmer_cape");
    s.advance(100.ms());
    s.set_hp(lion, 1200);
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(lion, 500, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m2, lion).assert_in(Interval::data(
        "500 magic with 2x Glimmer Cape (0.72625 * 0.64) = 232.4..233",
        232..=234,
    ));
}

#[test]
fn glimmer_cape_fade_flat_ms_magic_barrier_and_secondary_fade() {
    // Active (`CD 15s`, `mana 125`, `cast_range 600`, `duration 5.0s`):
    //   - `initial_fade_delay = 0.5s`, `secondary_fade_delay = 0.5s`.
    //   - Flat `+20` MS ONLY after fade completes (290 during fade -> 310 after fade).
    //   - Magic barrier `375` absorbs Magical damage (after MR!), ignores Pure,
    //     and persists even when invis is broken by attacking.
    //   - Basic dispel strips BOTH invisibility AND the 375 magic barrier.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_glimmer_cape")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .passive()
            .item("item_heart")
            .item("item_gem"),
    ])
    .build();

    s.observe(lion).mana.assert_eq(303);
    s.hero(lion)
        .use_item_on("item_glimmer_cape", lion)
        .until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Glimmer 125 mana cost: 303 - 125 = 178",
        177..=180,
    ));
    s.observe(lion)
        .item("item_glimmer_cape")
        .cooldown
        .assert_in(Interval::data("Glimmer 15s CD", 14.5.s()..=15.0.s()));

    // During initial 0.5s fade (at 0.25s): NOT invisible yet, NO +20 MS yet (still 290).
    s.advance(250.ms());
    s.observe(lion).invisible.assert_false();
    s.observe(lion).move_speed.assert_eq(fx(290));

    // After 0.5s fade (at 0.75s): invisible == true, flat +20 MS -> 310!
    s.advance(500.ms());
    s.observe(lion).invisible.assert_true();
    s.observe(lion).move_speed.assert_eq(fx(310));

    // Pure damage (100) bypasses the magic-only barrier completely.
    let mp = s.checkpoint();
    s.hero(foe).damage_on(lion, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mp, lion).assert_eq(100);

    // Attacking breaks invis -> enters 0.5s secondary fade (MS drops back to 290), barrier STILL absorbs!
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(lion).invisible.assert_false();
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Magic damage while barrier active: 1000 * 0.72625 * 0.80 = 581.0 post-MR; minus 375 barrier = 206!
    let mm = s.checkpoint();
    s.hero(foe).damage_on(lion, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(mm, lion).assert_in(Interval::data(
        "1000 magic * 0.581 = 581 minus 375 Glimmer barrier = 206",
        205..=208,
    ));

    // After 0.6s more: re-faded back to invisible (310 MS) while buff still within 5s!
    s.advance(600.ms());
    s.observe(lion).invisible.assert_true();
    s.observe(lion).move_speed.assert_eq(fx(310));

    // Basic dispel removes Glimmer invis + modifier completely.
    s.dispel(lion, false, true);
    s.advance(100.ms());
    s.observe(lion).invisible.assert_false();
    s.observe(lion)
        .has_effect(EffectId::GLIMMER_CAPE_FADE)
        .assert_false();
    s.observe(lion).move_speed.assert_eq(fx(290));
}

#[test]
fn glimmer_cape_tp_ignore_channel_and_recipe_non_activatable() {
    // 1. Self-casting Glimmer Cape mid-TP Scroll does NOT cancel TP (`IGNORE_CHANNEL`).
    // 2. Standalone `item_recipe_glimmer_cape` cannot be activated.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_glimmer_cape")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(lion).refresh();
    s.advance(100.ms());
    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).use_item_on("item_tpscroll", fpos);
    s.advance(300.ms());
    s.hero(lion).use_item_on("item_glimmer_cape", lion);
    s.advance(3.2.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(2000));

    // Standalone recipe cannot be activated (hard-stopping rejection placed last).
    s.hero(lion).item("item_recipe_glimmer_cape");
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item("item_recipe_glimmer_cape")
        .expect_any_rejected();
}

#[test]
fn glimmer_cape_upgrade_from_shadow_amulet_on_cd_starts_ready() {
    // Live Dota 7.42a (`7029`): Shadow Amulet and Glimmer Cape do NOT share an
    // `AbilitySharedCooldown` group, so upgrading Shadow Amulet while on 18s CD into Glimmer Cape
    // yields a ready Glimmer Cape (`item_cd.item_glimmer_cape == 0s`); live passes a cooldown on
    // only within a shared group (Meteor Hammer -> Starforge has no star yet keeps 23.41s).
    // Control: upgrading Blink Dagger on CD into Swift Blink (shared cooldown `"blink"`) DOES inherit
    // Blink's cooldown (~14.8s) in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink")
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    // Control: Blink -> Swift Blink DOES carry CD (~14.8s) in both engines.
    s.hero(lion)
        .use_item_on("item_blink", arena_east(200))
        .until_cast();
    s.hero(lion)
        .item("item_eagle")
        .item("item_recipe_swift_blink");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Control: Swift Blink inherits Blink CD on upgrade",
            14.0.s()..=15.0.s(),
        ));

    // Shadow Amulet -> Glimmer Cape starts ready (0s CD) on live Dota 7.42a!
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.hero(lion)
        .item("item_shawl")
        .item("item_recipe_glimmer_cape");
    s.advance(200.ms());
    s.observe(lion).item("item_glimmer_cape").has.assert_true();
    s.observe(lion)
        .item("item_glimmer_cape")
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn glimmer_cape_fade_bonus_and_barrier_persist_after_backpacking_the_cape() {
    // The Glimmer Cape buff lives on its target: moved to the backpack 0.1s after the self-cast,
    // the cape still lets the fade finish (invisible, +20 MS -> 310) and its 375 magic barrier
    // soak 400 * 0.72625 = 290.5 magic completely (equal in both engines).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_glimmer_cape")
            .item("item_heart"),
        Seat::dire(HeroId::LION).level(1).east(600).item("item_gem"),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_glimmer_cape", lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(lion).backpack("item_glimmer_cape", 0);
    s.advance(800.ms());
    s.observe(lion).invisible.assert_true();
    s.observe(lion).move_speed.assert_eq(fx(310));
    let m = s.checkpoint();
    s.hero(foe).damage_on(lion, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m, lion).assert_eq(0);
}

/// Glimmer Cape active invisibility does not grant phased movement on live Dota 7029, casts on
/// an allied hero within 600u without walking, and reaches an ally at 750u with Aether Lens.
#[test]
fn glimmer_cape_ally_cast_range_aether_lens_and_not_phased() {
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_glimmer_cape"),
        Seat::rad(HeroId::LION).level(1).east(550),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast Glimmer Cape on ally at 550u (< 600u cast range): Lion does NOT walk, ally fades into invis (+20 MS, not phased).
    s.hero(lion)
        .use_item_on("item_glimmer_cape", ally)
        .until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.advance(250.ms());
    s.observe(ally).invisible.assert_false();
    s.advance(500.ms());
    s.observe(ally).invisible.assert_true();
    s.observe(ally).move_speed.assert_eq(fx(310));
    s.observe(ally).phased.assert_false();

    // With Aether Lens (+200 cast range -> 800u): casts on ally at 750u without walking.
    s.hero(lion)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.hero(ally).at(arena_east(750)).hold();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_glimmer_cape", ally)
        .until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.advance(750.ms());
    s.observe(ally).invisible.assert_true();
}
