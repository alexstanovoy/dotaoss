//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Silver Edge
//! (`item_silver_edge`) and its paid recipe (`item_recipe_silver_edge`).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Team, Vec2};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Silver Edge (`item_silver_edge`, 5700g = Shadow Blade 3250 + Demon Edge 2200 + Recipe 250):
/// - Auto-combines from `item_invis_sword` + `item_demon_edge` + `item_recipe_silver_edge`.
/// - Stats: +70 dmg, +35 AS.
/// - Active Shadow Walk (`23s` CD, `75` mana, `shared_cd = shadow_blade`, `0.3s` fade, `17s` duration,
///   `+18%` MS, phased during fade, `300` bonus Physical backstab, **True Strike**, **5.0s Break**
///   `modifier_silver_edge_debuff` + **`200` max MS cap**!).
/// - Break is undispellable by BOTH Basic and Strong dispel!
#[test]
fn silver_edge_auto_combine_stats_fade_true_strike_backstab_break_200_ms_cap_and_undispellable() {
    let (mut s, [am, wr]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .at(arena_east(150))
            .skills(&[(Ab::WINDRUN, 1)])
            .item("item_travel_boots")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Shadow Blade + Demon Edge + Silver Edge Recipe.
    s.hero(am)
        .item("item_invis_sword")
        .item("item_demon_edge")
        .item("item_recipe_silver_edge");
    s.advance(100.ms());
    s.observe(am).item("item_silver_edge").has.assert_true();

    // Active Shadow Walk: 23s CD, 0.3s fade (phased during fade!), +18% MS (315 * 1.18 = 371.7 -> 371..=372).
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.observe(am)
        .item("item_silver_edge")
        .cooldown
        .assert_in(Interval::data("Silver Edge 23s CD", 22.5.s()..=23.0.s()));
    s.advance(100.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
    s.observe(am).invisible.assert_false();
    s.observe(am).phased.assert_true();
    s.advance(350.ms());
    s.observe(am).invisible.assert_true();
    s.observe(am).move_speed.assert_in(Interval::data(
        "Silver Edge +18% MS (315 * 1.18 = 371.7)",
        Fixed::from_int(371)..=Fixed::from_int(373),
    ));

    // Windranger activates Windrun (100% evasion + high MS > 400):
    // Silver Edge backstab has True Strike (ALWAYS hits through 100% evasion!), deals +300 Physical bonus,
    // applies 5.0s Break (`modifier_silver_edge_debuff`), and caps target MS at 200!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(100.ms());
    let m_bs = s.checkpoint();
    s.hero(am).attack(wr).until_hit_on(wr);
    s.hero(am).stop();
    // L1 AM (54..58) + Silver Edge (+70) + Backstab (+300) = 424..428 raw Physical;
    // L1 WR has ~2.83 armor (0.8548 mult) -> 362..366 damage!
    s.observe_damage_since(m_bs, wr)
        .total()
        .assert_in(Interval::data(
            "Silver Edge True Strike +300 backstab on Windrun WR (~364)",
            350..=380,
        ));
    s.observe(wr).broken.assert_true();
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(200));

    // Undispellable by BOTH Basic and Strong dispel!
    s.hero(wr).dispel(false, false);
    s.advance(100.ms());
    s.observe(wr).broken.assert_true();
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(200));

    s.hero(wr).dispel(true, false);
    s.advance(100.ms());
    s.observe(wr).broken.assert_true();
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(200));

    // Multi-beat 5.0s duration timeline: still broken & 200 MS at +3.5s, expired at +5.4s (MS restored to 380!).
    s.advance(3.3.s());
    s.observe(wr).broken.assert_true();
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(200));

    s.advance(1.9.s());
    s.observe(wr).broken.assert_false();
    s.observe(wr).move_speed.assert_eq(Fixed::from_int(375)); // WR 285 + Travel Boots 90 = 375
}

/// Silver Edge interactions:
/// - `IMMEDIATE | IGNORE_CHANNEL`: activating mid-TP Scroll keeps TP alive and completes to fountain!
/// - Shared `shadow_blade` 23s CD with Shadow Blade.
/// - Backpack `0.5x` CD tick rate; Mute blocks active, Silence allows active.
#[test]
fn silver_edge_ignore_channel_tp_shared_cd_mute_silence_and_backpack() {
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge")
            .item("item_invis_sword")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(300)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(am).refresh_hero(true, true);

    // 1. Mid-TP Scroll (`IGNORE_CHANNEL`): Silver Edge activates without cancelling TP!
    s.hero(am).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(3.2.s());
    s.observe(am).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Silver Edge IGNORE_CHANNEL keeps TP alive to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    s.observe(am).invisible.assert_true();

    // Shared `shadow_blade` CD probe outside TP: activating Silver Edge puts Shadow Blade on 23s CD?
    s.hero(am).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    s.observe(am)
        .item("item_silver_edge")
        .cooldown
        .assert_in(Interval::data("Silver Edge 23s CD", 22.4.s()..=23.0.s()));
    s.observe(am)
        .item("item_invis_sword")
        .cooldown
        .assert_in(Interval::data(
            "Shared shadow_blade 23s CD on Shadow Blade",
            22.4.s()..=23.0.s(),
        ));

    // 2. Backpack 0.5x CD tick rate (drop Shadow Blade first, backpack Silver Edge 6s -> drops ~3s).
    s.hero(am).drop_item("item_invis_sword", arena_east(50));
    s.advance(200.ms());
    s.hero(am).refresh_hero(true, true);
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.hero(am).backpack("item_silver_edge", 0);
    s.advance(6.s());
    s.observe(am)
        .item("item_silver_edge")
        .cooldown
        .assert_in(Interval::data(
            "Silver Edge 0.5x backpack CD (~23 - 3 = 20s)",
            19.2.s()..=20.6.s(),
        ));
    s.hero(am).unbackpack("item_silver_edge", 1);
    s.advance(6.2.s());

    // 3. Mute blocks Silver Edge; Silence allows Silver Edge.
    s.hero(am).refresh_hero(true, true);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.hero(am).refresh_hero(true, true);
    s.hero(foe).control(am, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(am).try_use_item("item_silver_edge").allow_rejected();
    s.advance(100.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_false();
    s.advance(1.2.s());

    s.hero(foe).control(am, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
}

/// Live Dota 7.42a (`7029`): Ranged Silver Edge backstab Break (`modifier_silver_edge_debuff`)
/// applies on projectile HIT, NOT at projectile launch. The attack launched (Shadow Walk is consumed
/// by `+550 ms` in both engines) and the target Blinked out of the projectile's path: live deals `0`
/// damage and leaves `status.broken == false`.
/// `dotaoss` (`actions.rs::apply_item_backstab`) applies `SilverEdgeBreak` at launch, leaving the
/// disjointed target Broken (`status.broken == true`).
#[test]
#[ignore = "pv3 RED: Ranged Silver Edge backstab applies Break at projectile launch instead of hit in dotaoss (live disjointed attack gives status.broken=false, damage_taken=0; dotaoss status.Broken expected == false, got true)"]
fn silver_edge_ranged_disjointed_attack_does_not_apply_break() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(550))
            .item("item_blink")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: non-disjointed ranged Silver Edge hit DOES apply Break and deal backstab damage.
    s.hero(lion).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop();
    s.observe(foe).broken.assert_true();
    s.advance(5.4.s());
    s.observe(foe).broken.assert_false();

    // Bug probe: ranged Lion launches Silver Edge attack from 550u (0.43s attack point, 900u/s projectile -> ~0.61s flight),
    // and foe Blinks east at +550ms (mid-flight!) to disjoint the projectile!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(550))
        .stop()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    let m_dis = s.checkpoint();
    s.hero(lion).attack(foe);
    s.advance(550.ms()); // attack point passed -> projectile launched and mid-flight!
    s.hero(lion).stop();
    // Launch proof (equal in both engines): the launch consumed Shadow Walk.
    s.observe(lion)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_false();
    s.hero(foe)
        .use_item_on("item_blink", arena_offset(1550, 0))
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_dis, foe).total().assert_eq(0);
    s.observe(foe).broken.assert_false();
}

/// Live Dota 7.42a (`7029`): an attack ordered out of Shadow Walk and stopped `200 ms` later — before
/// Anti-Mage's swing lands (live lands an uncancelled first swing 11..12 ticks after the order) —
/// keeps Shadow Walk: Silver Edge's buff and invisibility survive and no damage is dealt.
/// `dotaoss` lands a first swing 5 ticks after the order (plain attacks too: Anti-Mage hits at tick 5
/// vs live tick 11; a ranged Lion's first projectile hits at tick 23 vs live 28), so the stop comes
/// too late: the `348`-damage backstab lands and Shadow Walk ends.
/// Control (equal in both engines): an uncancelled attack ends Shadow Walk.
#[test]
#[ignore = "pv3 RED: an attack stopped 200 ms after the order still swings out of Silver Edge Shadow Walk in dotaoss (live keeps effect.modifier_item_silver_edge_windwalk=true, invisible, 0 damage; dotaoss effect.modifier_item_silver_edge_windwalk expected == true, got false after a 348-damage swing)"]
fn silver_edge_attack_stopped_before_the_swing_lands_keeps_shadow_walk() {
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_east(150))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(am).face_toward(arena_east(150));
    s.advance(100.ms());

    // Control: an uncancelled attack ends Shadow Walk within 18 ticks in both engines.
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe);
    s.advance(600.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_false();

    // Probe: stop 200 ms after the attack order, before live's swing lands.
    s.hero(am).stop().refresh_hero(true, true);
    s.advance(1.s());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe);
    s.advance(200.ms());
    s.hero(am).stop();
    s.advance(300.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
}
