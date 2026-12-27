//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Silver Edge
//! (`item_silver_edge`) and its paid recipe (`item_recipe_silver_edge`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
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

    // Shared `shadow_blade` CD probe outside TP: activating Silver Edge puts Shadow Blade on 23s CD.
    // Read at +200ms (6 ticks): past live's 4-tick shared-CD propagation and on its 0.1s grid.
    s.hero(am).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(200.ms());
    s.observe(am)
        .item("item_silver_edge")
        .cooldown
        .assert_eq_10hz(22_800.ms());
    s.observe(am)
        .item("item_invis_sword")
        .cooldown
        .assert_eq_10hz(22_800.ms());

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
/// by `+550 ms`) and the target Blinked out of the projectile's path: it takes `0` damage and stays
/// `status.broken == false`.
#[test]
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

    // Ranged Lion launches Silver Edge attack from 550u (0.43s attack point, 900u/s projectile -> ~0.61s flight),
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
    // Launch proof: the launch consumed Shadow Walk.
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

/// Live Dota 7.42a (`7029`): an attack ordered out of Shadow Walk and stopped before its attack
/// point keeps Shadow Walk: Silver Edge's buff and invisibility survive and no damage is dealt.
/// Anti-Mage's attack point is `0.3 / 1.6 = 0.1875 s`, so the stop comes `100 ms` after the order.
/// Control: an uncancelled attack ends Shadow Walk.
#[test]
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

    // Control: an uncancelled attack ends Shadow Walk.
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe);
    s.advance(600.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_false();

    // Stopped halfway to the attack point.
    s.hero(am).stop().refresh_hero(true, true);
    s.advance(1.s());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    let m = s.checkpoint();
    s.hero(am).attack(foe);
    s.advance(100.ms());
    s.hero(am).stop();
    s.advance(400.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
    s.observe(am).invisible.assert_true();
    s.observe_damage_since(m, foe).total().assert_eq(0);
}

/// A swing begins with the order of an attacker that is in range and faces its target, and falls an
/// attack point later: Anti-Mage's out of Shadow Walk after `0.1875 s`.
///
/// Dota's behavior is wrong here. Live Dota 7.42a (`7029`) lets the attacker stand for `5..9` ticks
/// before the first swing of an order, another number for the same order each time, while a walk, a
/// cast and every later swing of the attack start at once. No script value names the wait: it is the
/// phase of the engine's own thinking (registered in `tools/valve_quirks.tsv`).
#[test]
fn silver_edge_first_swing_falls_an_attack_point_after_the_order() {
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
    .expect_dota_bug(
        "dota-742a-7029-first-swing-waits-for-a-think",
        "live Dota 7029 begins the first swing of an attack order 5..9 ticks after it (falls 11..15 ticks after the order, not 6)",
    )
    .build();
    s.hero(am).face_toward(arena_east(150));
    s.advance(100.ms());
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe);
    s.advance(233.ms());
    s.observe(am)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_false();
}

/// For the 0.3 s of the fade nothing calls Shadow Walk off: a spell cast in it goes off, and the
/// invisibility still comes.
#[test]
#[ignore = "pv3 RED: a spell cast while Silver Edge fades calls the invisibility off: half a second later live reads invisible, dotaoss visible"]
fn silver_edge_fades_out_through_a_spell() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(10)
            .learn(Ab::FLAME_GUARD, 1)
            .item("item_silver_edge"),
        Seat::dire(HeroId::PUDGE).east(900).level(10),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(ember).use_item("item_silver_edge").until_cast();
    s.advance(500.ms());
    s.observe(ember).invisible.assert_true();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(500.ms());
    // Control: once he has faded, the same spell gives him away.
    s.observe(ember).invisible.assert_false();
    s.hero(ember).refresh_hero(true, true);
    s.hero(ember).use_item("item_silver_edge").until_cast();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(500.ms());
    s.observe(ember).has_effect(Ef::FLAME_GUARD).assert_true();
    s.observe(ember).invisible.assert_true();
}

/// Silver Edge backstab Break and 200 MS cap are blocked by BKB, cap Dark Seer Surge Haste at
/// 200 MS, and are shortened by Status Resistance (Sange & Yasha 16%: 5.0s -> 4.2s).
#[test]
fn silver_edge_bkb_blocks_break_caps_surge_haste_and_respects_status_resistance() {
    let (mut s, [am, ds, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .at(ARENA_WEST)
            .item("item_silver_edge"),
        Seat::dire(HeroId::DARK_SEER)
            .offset(150, 180)
            .level(10)
            .learn(Ab::SURGE, 4),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(10)
            .item("item_black_king_bar")
            .item("item_sange_and_yasha")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. BKB prevents Silver Edge Break and 200 MS cap.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).broken.assert_false();
    s.observe(foe)
        .move_speed
        .assert_ratio(693, 2, "BKB Axe keeps 346.5 MS (not capped at 200)");

    // 2. After BKB ends: Silver Edge Break caps Surge Haste at 200 MS and SnY cuts 5.0s -> 4.2s.
    s.advance(9.5.s());
    s.hero(am).refresh_hero(true, true);
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).broken.assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(200));

    s.hero(ds).cast_on(Ab::SURGE, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(200));

    s.advance(4.25.s());
    s.observe(foe).broken.assert_false();
}
