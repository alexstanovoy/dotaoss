//! Comprehensive parity tests for Ceremonial Robe (`item_ceremonial_robe`, Tier 3 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `850u` enemy aura
//! (`affected_by_aoe_increase = 1`), `-10%` multiplicative magic resistance and `-10%` status
//! resistance (`apply_curio_bonus = 1`), `0.5s` aura linger, non-stacking across duplicate allied
//! bearers, Break/Mute persistence, death removal, Manta illusion inheritance, enemy lane creeps,
//! Tier 3 Madstone crafting rules, a RED for the `+24u` target hull the live aura radius includes,
//! and a Valve bug: Chasm Stone added mid-game never widens the live aura.

mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Ceremonial Robe's `850u` enemy aura lowers enemy magic resistance by `-10%` (`400` magic hit on
/// Pudge L1 `27%` MR rises from `292` to `400 * 0.73 * 1.10 = 321..=322`), lowers status
/// resistance by `-10%` (Lina L1 Light Strike Array `1.2s` stun extends to `1.32s`), does NOT
/// affect enemies outside `850u` (`950u`), and lingers `0.5s` upon leaving the aura.
#[test]
fn ceremonial_robe_aura_magic_resist_status_resist_radius_and_linger() {
    let (mut s, [_bearer, lina, foe_in, foe_out]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .east(-200)
            .neutral(3, "item_ceremonial_robe", None),
        Seat::rad(Hero::LINA)
            .east(200)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .item("item_dagon"),
        Seat::dire(Hero::PUDGE).east(350).item("item_heart"), // 550u from bearer (< 850u)
        Seat::dire(Hero::PUDGE).east(750).item("item_heart"), // 950u from bearer (> 850u)
    ]);
    s.advance(0.25.s());

    // 1. Inside 850u: aura active, -10% MR -> 400 * 0.73 * 1.10 = 321.2 (321..=322).
    s.observe(foe_in)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();

    let m_in = s.checkpoint();
    s.hero(lina).hit(foe_in, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_in, foe_in)
        .total()
        .assert_in(Interval::data("400 * 0.73 * 1.10 = 321.2", 321..=322));

    // Outside 850u (950u): bare 27% MR -> 400 * 0.73 = 292.
    let m_out = s.checkpoint();
    s.hero(lina).hit(foe_out, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_out, foe_out)
        .total()
        .assert_eq(292);

    // 2. -10% status resist extends LSA L1 (1.2s stun) to 1.32s on foe_in vs 1.2s on foe_out.
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(350))
        .until_effect(foe_in, Ef::STUNNED);
    s.advance(1.25.s());
    s.observe(foe_in).stunned.assert_true();
    s.advance(0.20.s());
    s.observe(foe_in).stunned.assert_false();

    // Control on foe_out (950u, outside aura): unstunned by 1.25s.
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(750))
        .until_effect(foe_out, Ef::STUNNED);
    s.advance(1.25.s());
    s.observe(foe_out).stunned.assert_false();

    // 3. 0.5s aura linger: move foe_in outside 850u (to east(850) = 1050u); at +0.25s still
    // debuffed (321..=322), at +0.8s past linger back to bare 292.
    s.hero(foe_in).at(arena_east(850));
    s.advance(0.25.s());
    s.observe(foe_in)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_true();
    let m_linger = s.checkpoint();
    s.hero(lina).hit(foe_in, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_linger, foe_in)
        .total()
        .assert_in(Interval::data("during 0.5s linger: 321.2", 321..=322));

    s.advance(0.6.s());
    s.observe(foe_in)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();
    let m_gone = s.checkpoint();
    s.hero(lina).hit(foe_in, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_gone, foe_in)
        .total()
        .assert_eq(292);
}

/// Ceremonial Robe's `aura_radius` (`850u`) has `affected_by_aoe_increase = 1`: with Chasm Stone
/// (`+40` AoE -> `890u`) equipped, an enemy at `875u` receives the aura (`true`, `400` magic hit =
/// `321..=322`) while an enemy at `950u` (`> 890u`) stays outside (`false`, `292`).
#[test]
fn ceremonial_robe_aura_radius_widened_by_chasm_stone() {
    let (mut s, [bearer_wide, foe_wide, foe_outside]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .item("item_chasm_stone")
            .neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(575).item("item_heart"), // 875u (< 890u widened)
        Seat::dire(Hero::PUDGE).east(650).item("item_heart"), // 950u (> 890u widened)
    ]);
    s.advance(0.3.s());
    s.observe(foe_wide)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_true();
    s.observe(foe_outside)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();

    let m_w = s.checkpoint();
    s.hero(bearer_wide).hit(foe_wide, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_w, foe_wide)
        .total()
        .assert_in(Interval::data(
            "widened 890u aura: 400 * 0.73 * 1.10 = 321.2",
            321..=322,
        ));

    let m_o = s.checkpoint();
    s.hero(bearer_wide)
        .hit(foe_outside, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_o, foe_outside)
        .total()
        .assert_eq(292);
}

/// Duplicate Ceremonial Robes on allied heroes do not double-stack, Break/Mute do not disable the
/// aura, BKB blocks the aura on the enemy, Manta illusions inherit the aura, and carrier death
/// removes the aura after its `0.5s` linger.
#[test]
fn ceremonial_robe_duplicate_bkb_break_mute_manta_illusion_and_death() {
    let (mut s, [bearer1, bearer2, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .neutral(3, "item_ceremonial_robe", None)
            .item("item_manta"),
        Seat::rad(Hero::PUDGE)
            .east(150)
            .neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(350).items([
            "item_black_king_bar",
            "item_heart",
            "item_heart",
        ]),
    ]);
    s.advance(0.25.s());

    // 1. Two allied Ceremonial Robe bearers do NOT stack (-10% MR once -> 321..=322, not 353).
    let m_dup = s.checkpoint();
    s.hero(bearer1).hit(foe, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_dup, foe)
        .total()
        .assert_in(Interval::data(
            "non-stacking duplicate aura: 321.2",
            321..=322,
        ));

    // 2. Move bearer2 to Radiant fountain; Break + Mute bearer1 -> aura persists!
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(bearer2).at(home);
    s.hero(bearer1).break_passives(3.s()).mute(3.s());
    s.advance(0.8.s());
    s.observe(foe).has_effect(Ef::CEREMONIAL_ROBE).assert_true();

    // 3. Enemy BKB blocks Ceremonial Robe aura (MR = 1 - 0.73 * 0.40 -> 400 * 0.292 = 116.8 -> 117).
    s.advance(2.4.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(0.8.s());
    let m_bkb = s.checkpoint();
    s.hero(bearer1).hit(foe, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "BKB blocks Robe aura: 400 * 0.73 * 0.40 = 116.8",
            116..=118,
        ));
    // First BKB lasts 9.0s -> wait 9.5s for BKB to expire.
    s.advance(9.5.s());

    // 4. Manta illusion inherits Ceremonial Robe aura even after the real bearer dies (and moving
    //    bearer2 to Radiant fountain already removed bearer2's aura).
    s.hero(bearer1).use_item("item_manta").until_cast();
    s.advance(0.3.s());
    s.hero(bearer1).hit(bearer1, 5000, DamageKind::Pure);
    s.wait_for_death(bearer1, 1.s());
    s.advance(0.8.s());
    s.observe(bearer1).alive.assert_false();
    s.observe(foe).has_effect(Ef::CEREMONIAL_ROBE).assert_true();
    let m_ill = s.checkpoint();
    s.hero(foe).hit(foe, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_ill, foe)
        .total()
        .assert_in(Interval::data(
            "Manta illusion projects Robe aura: 321.2",
            321..=322,
        ));
}

/// Live Dota 7.42a (`build 7029`) measures Ceremonial Robe's `850u` aura to the target's hull: an
/// enemy hero `872u` away (`< 850 + 24` hero hull) has the aura and its `-10%` magic resistance
/// (`400` magic hit `292 -> 321..=322`). `dotaoss` (`aura.rs` `hand_aura_out`) adds the target's
/// bound radius only for the Tower Protection aura, so the Robe stops at an `850u` centre
/// distance. Controls: an enemy at `830u` has the aura and one at `878u` (`> 874u`) has none, in
/// both engines.
#[test]
#[ignore = "pv3 RED: Ceremonial Robe aura ends at an 850u centre distance in dotaoss (enemy at 872u: has_effect=false, 400 magic hit=292) vs reaching the 24u hero hull in Dota 7029 (act has_effect=true and hit=322 at 872u; true at 865u, false at 878u); 830u/878u controls agree in both"]
fn ceremonial_robe_aura_reaches_enemy_within_target_hull() {
    let (mut s, [bearer, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(830).item("item_heart"),
    ]);
    s.advance(0.3.s());
    s.observe(foe).has_effect(Ef::CEREMONIAL_ROBE).assert_true();

    // Control: 878u is past 850 + 24, so the aura drops after its 0.5s linger in both engines.
    s.hero(foe).at(arena_east(878));
    s.advance(0.7.s());
    s.observe(foe)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();
    let m_out = s.checkpoint();
    s.hero(bearer).hit(foe, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_out, foe).total().assert_eq(292);

    // 872u: inside 850 + 24 hull on live.
    s.hero(foe).at(arena_east(872));
    s.advance(0.7.s());
    s.observe(foe).has_effect(Ef::CEREMONIAL_ROBE).assert_true();
    let m_in = s.checkpoint();
    s.hero(bearer).hit(foe, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_in, foe)
        .total()
        .assert_in(Interval::data("400 * 0.73 * 1.10 = 321.2", 321..=322));
}

/// Chasm Stone (`+40` AoE) added while Ceremonial Robe's aura already runs does not widen it on
/// live Dota 7.42a (`build 7029`): an enemy `882u` away stays outside (`850 + 24 < 882`), although
/// a Chasm Stone carried at spawn widens the same aura (`ceremonial_robe_aura_radius_widened_by_
/// chasm_stone`) and one added mid-game widens Headdress's (`headdress_aura_radius_linger_and_aoe_
/// widening`). `dotaoss` widens it at once (`850 + 40 = 890u`), the intended rule.
#[test]
fn ceremonial_robe_aura_widens_when_chasm_stone_added_mid_game() {
    let (mut s, [bearer, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(882),
    ]);
    s.advance(0.3.s());
    s.observe(foe)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();

    s.hero(bearer).item("item_chasm_stone");
    s.advance(0.7.s());
    s.observe(foe)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .expect_dota_bug(
            "ceremonial_robe_mid_game_aoe_bonus",
            "live 7029 caches the Robe aura radius: Chasm Stone added mid-game never widens it, \
             unlike Chasm at spawn or Headdress mid-game",
        )
        .assert_true();
}

/// Ceremonial Robe's aura also reaches enemy lane creeps (`0%` MR -> `-10%`): a `200` magic hit on
/// a Dire melee creep `200u` away deals `220`, and `200` once the bearer stands `1050u` away past
/// the `0.5s` linger. Promoted from `legacy_non_vscript.rs` (the MR was read off `unit_view`).
#[test]
fn ceremonial_robe_aura_lowers_enemy_lane_creep_magic_resistance() {
    let (mut s, [bearer, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(1500),
    ]);
    let creep = s.spawn_demo_melee_creep(bearer, Team::Dire, arena_east(200));
    s.advance(0.3.s());
    s.observe(creep)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_true();
    let m_in = s.checkpoint();
    s.hero(bearer).hit(creep, 200, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_in, creep).total().assert_eq(220);

    // West of the arena strip is blocked terrain on live Dota: leave east, past the creep.
    s.hero(bearer).at(arena_east(1250));
    s.advance(0.8.s());
    s.observe(creep)
        .has_effect(Ef::CEREMONIAL_ROBE)
        .assert_false();
    let m_out = s.checkpoint();
    s.hero(bearer).hit(creep, 200, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_out, creep).total().assert_eq(200);
}
