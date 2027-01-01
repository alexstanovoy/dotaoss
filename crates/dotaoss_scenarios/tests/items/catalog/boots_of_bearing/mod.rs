//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Boots of Bearing (`item_boots_of_bearing`).
//!
//! Covers: passive +8 STR, +65 MS (does not stack with other Boots), +18 HP regen/s (unbreakable
//! on attack or hero damage unlike Tranquil Boots), 1200-radius Swiftness aura (+15 MS, +2.5 HP
//! regen/s, non-stacking across two holders, 0.5 s linger, NOT widened by Chasm Stone),
//! Endurance active (30 s CD shared `"janggo"` with Drum, inherited from a Drum on
//! cooldown when combining, +50 AS, +15% MS for 6 s, radius widened by Chasm Stone, 1.5 s
//! unslowable window, basic dispellable, `IGNORE_CHANNEL` mid-TP Scroll), Silence allowed vs Mute
//! blocked, auto-combine from Tranquils + Drum + Ring of Tarrasque, and non-VScript
//! shop/lock/disassemble checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn boots_of_bearing_passive_stats_aura_and_unbreakable_on_combat() {
    // L1 Earthshaker (STR 22, MS 315, max_hp 640, base hp_regen 3.2/s):
    // + Boots of Bearing:
    //   - +8 STR -> max_hp = 800 (+160), hp_regen += 0.8
    //   - +65 boots MS + 15 aura MS = +80 MS -> 395 MS
    //   - +18 passive HP regen + 2.5 aura HP regen -> total 24.5 HP/s!
    //   - Attacking or taking hero damage does NOT break MS or HP regen (unlike Tranquil Boots)!
    //   - Adding Boots of Speed (+45 MS) does NOT stack with Boots of Bearing's +65 MS.
    let (mut s, [shaker, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_boots_of_bearing")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(90)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(shaker).max_hp.assert_eq(800);
    s.observe(shaker).move_speed.assert_eq(fx(395));
    s.observe(shaker)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_true();

    // Boots MS does not stack with Boots of Speed.
    s.hero(shaker).item("item_boots");
    s.advance(100.ms());
    s.observe(shaker).move_speed.assert_eq(fx(395));

    // Attacking AND taking enemy hero damage do NOT break Boots of Bearing MS or HP regen!
    s.hero(shaker).attack(foe).until_hit_on(foe);
    s.hero(shaker).stop();
    s.hero(foe).hit(shaker, 300, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(shaker).move_speed.assert_eq(fx(395));

    // Measure 5s HP regen right after combat: 24.5 * 5 = +122.5 HP.
    let hp0 = s.observe(shaker).hp;
    s.advance(5.s());
    (s.observe(shaker).hp - hp0).assert_in(Interval::data(
        "5s * 24.5/s unbreakable regen = 122.5",
        121..=124,
    ));
}

#[test]
fn boots_of_bearing_aura_radius_linger_and_no_double_stack() {
    // Carrier at ARENA_WEST, ally_in at +1100 (inside 1200), ally_out at +1250 (outside 1200).
    let (mut s, [carrier, ally_in, ally_out, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_boots_of_bearing"),
        Seat::rad(HeroId::LINA).east(1100),
        Seat::rad(HeroId::SNIPER).east(1250),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    // ally_in (L1 Lina, 290 MS) gets +15 MS -> 305; ally_out (L1 Sniper, 285 MS) stays 285.
    s.observe(ally_in)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_true();
    s.observe(ally_in).move_speed.assert_eq(fx(305));
    s.observe(ally_out)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_false();
    s.observe(ally_out).move_speed.assert_eq(fx(285));

    // Backpacking Boots of Bearing on carrier removes aura on ally_in after 0.5s linger!
    s.hero(carrier)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(1.0.s());
    s.observe(ally_in)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_false();
    s.observe(ally_in).move_speed.assert_eq(fx(290));

    // Restore carrier's Boots (wait > 6s mute) and equip a 2nd Boots of Bearing on ally_in:
    // does NOT double-stack the +15 aura MS (Lina: 290 + 65 + 15 = 370, NOT 385).
    s.advance(5.0.s());
    s.hero(carrier)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(ally_in).item("item_boots_of_bearing");
    s.advance(200.ms());
    s.observe(ally_in).move_speed.assert_eq(fx(370));
}

#[test]
fn boots_of_bearing_active_ms_unslowable_window_and_basic_dispel() {
    // Active grants +15% MS & +50 AS for 6s, unslowable for first 1.5s!
    let (mut s, [carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_boots_of_bearing"),
        Seat::rad(HeroId::LINA).east(400),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(600)
            .level(1)
            .learn(Ab::CRYSTAL_NOVA, 1),
    ])
    .passive()
    .build();

    s.hero(carrier)
        .use_item("item_boots_of_bearing")
        .until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_true();
    // Lina: (290 base + 15 aura) * 1.15 = 350.75 MS.
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Lina (290+15)*1.15 = 350.75 MS",
        fx(350)..=fx(351),
    ));
    s.observe(carrier)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_in(Interval::data("30s CD after 0.1s", 29.7.s()..=30.s()));

    // Crystal Nova (R1: 20% slow for 5s) cast during first 1.5s: ally is unslowable!
    s.hero(foe)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "unslowable during first 1.5s -> 350.75 MS",
        fx(350)..=fx(351),
    ));

    // After 1.5s unslowable expires (at ~2.0s), Crystal Nova's -20% slow applies (305 * 0.95 = 289.75).
    s.advance(1.5.s());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "post-1.5s slow applies: 305*(1+0.15-0.20) = 289.75",
        fx(289)..=fx(290),
    ));

    // Basic dispel removes Endurance active buff cleanly.
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_false();
}

#[test]
fn boots_of_bearing_shared_janggo_cd_ignores_tp_channel_auto_combines_and_mute_vs_silence() {
    // 1. Auto-combine from Tranquil Boots + Drum of Endurance + Ring of Tarrasque (0g recipe).
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_tranquil_boots")
            .item("item_ancient_janggo")
            .item("item_tpscroll"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.observe(hero)
        .item("item_boots_of_bearing")
        .has
        .assert_false();
    s.hero(hero).item("item_ring_of_tarrasque");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_boots_of_bearing")
        .has
        .assert_true();

    // 2. Shared "janggo" cooldown with Drum of Endurance + IGNORE_CHANNEL mid-TP Scroll!
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(hero).item("item_ancient_janggo").refresh();
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(hero).use_item("item_boots_of_bearing");
    s.advance(200.ms());
    s.observe(hero)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_true();
    s.observe(hero)
        .item("item_ancient_janggo")
        .cooldown
        .assert_in(Interval::data("shared janggo 30s CD", 29.5.s()..=30.s()));
    s.advance(3.0.s());
    s.observe(hero).pos.assert_within(
        fountain,
        Interval::data("TP completes with IGNORE_CHANNEL", Fixed::ZERO..=fx(800)),
    );

    // 3. Silence allows active; Mute blocks active (keep reject last).
    s.hero(hero)
        .refresh()
        .control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(hero).use_item("item_boots_of_bearing").until_cast();
    s.advance(100.ms());
    s.observe(hero)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_in(Interval::data("cast while Silenced", 29.7.s()..=30.s()));

    s.hero(hero).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item("item_boots_of_bearing")
        .expect_any_rejected();
}

#[test]
fn boots_of_bearing_aura_is_not_widened_by_chasm_stone() {
    // 1230 u is outside 1200 under both centre and hull-edge distance (1230 - 24 > 1200) and
    // inside the 1240 u a widened aura would reach. Control: an ally at 1100 u keeps the aura.
    let (mut s, [_carrier, ally_in, ally_edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_boots_of_bearing")
            .item("item_chasm_stone"),
        Seat::rad(HeroId::LINA).east(1100),
        Seat::rad(HeroId::SNIPER).east(1230),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    s.advance(200.ms());
    s.observe(ally_in).move_speed.assert_eq(fx(305));
    s.observe(ally_edge)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_false();
    s.observe(ally_edge).move_speed.assert_eq(fx(285));
}

#[test]
fn boots_of_bearing_endurance_radius_is_widened_by_chasm_stone() {
    // The active's 1200 u `radius` (unlike the aura) takes Chasm Stone's +40 AoE on live 7029.
    let (mut s, [carrier, ally_edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_boots_of_bearing")
            .item("item_chasm_stone"),
        Seat::rad(HeroId::SNIPER).east(1225),
        Seat::dire(HeroId::LINA).offset(0, 600),
    ])
    .passive()
    .build();

    s.hero(carrier)
        .use_item("item_boots_of_bearing")
        .until_cast();
    s.advance(100.ms());
    s.observe(carrier)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_true();
    s.observe(ally_edge)
        .has_effect(Ef::BOOTS_OF_BEARING_ACTIVE)
        .assert_true();
}

#[test]
fn boots_of_bearing_combined_from_a_drum_on_cooldown_inherits_the_shared_janggo_cooldown() {
    // The Drum is not a starred recipe part, yet the new Boots join the running "janggo" cooldown:
    // Drum 45 s CD - 1.1 s = 43.9 s (live 7029: 43.84 s).
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_tranquil_boots")
            .item("item_ancient_janggo"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(hero).use_item("item_ancient_janggo").until_cast();
    s.advance(1.0.s());
    s.hero(hero).item("item_ring_of_tarrasque");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_boots_of_bearing")
        .has
        .assert_true();
    s.observe(hero)
        .item("item_boots_of_bearing")
        .cooldown
        .assert_in(Interval::data(
            "Drum 45 s CD - 1.1 s = 43.9 s",
            43.7.s()..=44.s(),
        ));
}

/// The radius of Boots of Bearing is marked as one an AoE bonus widens: a Gleipnir adds its 60 to
/// the aura as to the active, whichever of the two items was bought first.
#[test]
#[ignore = "pv3 RED: the aura of Boots of Bearing keeps the radius it had as they were put on"]
fn boots_of_bearing_aura_widens_with_a_gleipnir_picked_up_later() {
    let (mut s, [carrier, edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .item("item_boots_of_bearing")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(1245).no_auto_attack(),
        Seat::dire(HeroId::LION).east(-1500).no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(1.s());
    s.observe(edge)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_false();
    s.hero(carrier).item("item_gungir");
    s.advance(1.s());
    s.observe(edge)
        .has_effect(Ef::BOOTS_OF_BEARING_AURA)
        .assert_true();
}
