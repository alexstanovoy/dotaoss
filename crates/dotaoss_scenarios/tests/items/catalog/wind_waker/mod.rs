//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Wind Waker (`item_wind_waker`) and
//! `item_recipe_wind_waker`.
//!
//! Covers: passive stats (+35 INT, +25 flat MS, +3.0 mana regen), auto-combine preserving starred
//! `item_cyclone*` cooldown, shared `"cyclone"` 19 s CD with Eul's Scepter, 175 mana cost, 550
//! cast range, 2.5 s cyclone (`modifier_wind_waker`) on self (invulnerable, basic-dispels debuffs,
//! movable while cycloned at `tornado_speed` vs hero MS), ally (invulnerable, basic-dispels
//! debuffs), and enemy (invulnerable, basic-dispels buffs, cancels TP Scroll, deals 50 magical
//! drop damage on landing), Linken's Sphere & BKB blocks, Silence vs Mute, standalone recipe,
//! and non-VScript 6800 g Secret Shop Mystic Staff / lock / disassemble / sellback checks.
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn wind_waker_passive_stats_combine_preserves_cyclone_cd_and_shared_cd() {
    // L1 Lina (STR 21 -> 620 HP, INT 28 -> 411 mana, dmg 53, MS 290, base mana_regen 0.0 -> 1.4/s):
    // + Wind Waker (+35 INT -> +420 mana = 831, +35 dmg = 88; +25 MS -> 315; +3.0 mana regen -> 6.15/s!):
    // Starred Eul's Scepter* preserves cooldown when combining with Mystic Staff + Recipe Wind Waker!
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_cyclone")
            .item("item_mystic_staff"),
        Seat::dire(HeroId::EARTHSHAKER).east(1200),
    ])
    .passive()
    .build();

    s.hero(lina).use_item_on("item_cyclone", lina).until_cast();
    s.advance(1.0.s());
    s.hero(lina).item("item_recipe_wind_waker");
    s.advance(100.ms());
    s.observe(lina).item("item_wind_waker").has.assert_true();
    s.observe(lina)
        .item("item_wind_waker")
        .cooldown
        .assert_in(Interval::data(
            "preserved Eul's 23s CD (~21.9s)",
            20.5.s()..=22.5.s(),
        ));

    // Wait out cyclone end (2.5 s total) then check exact stats & mana regen!
    s.advance(2.0.s());
    s.observe(lina).max_mana.assert_eq(831);
    s.observe(lina).attack_damage.assert_eq(88);
    s.observe(lina).move_speed.assert_eq(fx(315));

    // Sustained mana regen over 4.0 s: (63*0.05 + 3.0) = 6.15/s -> 4.0 s = 24.6 mana!
    s.hero(lina).set_vitals(None, Some(200));
    s.advance(100.ms());
    s.advance(4.0.s());
    s.observe(lina).mana.assert_in(Interval::data(
        "200 + 4.1s mana regen at 6.15/s = 225.2",
        223..=227,
    ));

    // Shared "cyclone" 19.0 s CD with Eul's Scepter + 175 mana cost!
    s.hero(lina).item("item_cyclone").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_wind_waker", lina)
        .until_cast();
    s.advance(100.ms());
    s.observe(lina)
        .item("item_wind_waker")
        .cooldown
        .assert_in(Interval::data("19s CD after 0.1s", 18.6.s()..=19.s()));
    s.observe(lina)
        .item("item_cyclone")
        .cooldown
        .assert_in(Interval::data(
            "shared cyclone 19s CD on Eul's",
            18.6.s()..=19.s(),
        ));
}

#[test]
fn wind_waker_self_moves_in_cyclone_dispels_ally_and_enemy_50_drop_damage() {
    let (mut s, [lina, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_wind_waker"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 200),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item("item_ghost")
            .item(ItemId::TOWN_PORTAL_SCROLL),
    ])
    .passive()
    .build();

    // 1. Self-cast while Silenced (L1 Lina + Wind Waker = 315 MS): basic-dispels Silence, makes Lina
    //    invulnerable for 2.5 s, AND Lina moves west while cycloned (~450..475 u in 1.5 s)!
    s.hero(lina).control(lina, ControlKind::Silence, 5.s());
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_wind_waker", lina)
        .until_cast();
    s.advance(100.ms());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(lina).invulnerable.assert_true();
    s.observe(lina).silenced.assert_false();

    s.hero(lina).move_to(dotaoss_testkit::arena_offset(-600, 0));
    s.advance(1.5.s());
    s.observe(lina).pos.assert_within(
        dotaoss_testkit::arena_offset(-460, 0),
        Interval::data(
            "self-cycloned Lina moves ~450..480 u west in 1.5s",
            Fixed::ZERO..=fx(80),
        ),
    );
    // Lands by +1.2 s (total 2.8 s > 2.5 s): no self-damage!
    s.advance(1.2.s());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe(lina).invulnerable.assert_false();
    s.observe(lina).hp.assert_eq(620);

    // 2. Ally-cast: basic-dispels debuffs on ally & makes ally invulnerable for 2.5 s with 0 drop dmg!
    s.hero(lina)
        .at(dotaoss_testkit::ARENA_WEST)
        .refresh_hero(true, true);
    s.hero(ally).control(ally, ControlKind::Silence, 5.s());
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_wind_waker", ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(ally).invulnerable.assert_true();
    s.observe(ally).silenced.assert_false();
    s.advance(2.6.s());
    s.observe(ally).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe(ally).hp.assert_eq(640);

    // 3. Enemy-cast: basic-dispels Ghost Scepter ethereal, cancels TP Scroll, and deals 50 magical drop
    //    damage on landing (L1 ES 27.25% MR -> 50 * 0.7275 = 36.375 dmg attributed to item_wind_waker)!
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let dire_fountain = s.fountain_pos(Team::Dire);
    s.hero(foe).use_item("item_ghost").until_cast();
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain);
    s.advance(300.ms());
    s.observe(foe).ethereal.assert_true();

    let m = s.checkpoint();
    s.hero(lina)
        .use_item_on("item_wind_waker", foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(foe).invulnerable.assert_true();
    s.observe(foe).ethereal.assert_false();
    // Mid-cyclone: 0 drop damage yet!
    s.observe_damage_since(m, foe)
        .by_item("item_wind_waker")
        .assert_eq(0);
    // Landing at 2.5 s (+2.5 s -> 2.7 s): 36..37 magical drop damage AND enemy never teleported!
    s.advance(2.5.s());
    s.observe(foe).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data("Wind Waker cancelled enemy TP Scroll", Fixed::ZERO..=fx(30)),
    );
    s.observe_damage_since(m, foe)
        .by_item("item_wind_waker")
        .assert_in(Interval::data(
            "50 magic drop dmg vs 27.25% MR = 36.375 (live and dotaoss log 37)",
            37..=37,
        ));
}

#[test]
fn wind_waker_linkens_bkb_mute_and_standalone_recipe() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_wind_waker"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item("item_sphere")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's blocks enemy Wind Waker.
    s.hero(lina)
        .use_item_on("item_wind_waker", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD popped", 13.s()..=14.s()));

    // 2. Under BKB (Debuff Immunity in 7.42a, with Linken's still on CD via single-actor refresh),
    //    Wind Waker attaches as a dormant debuff while BKB suppresses cyclone invulnerability/stun!
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_wind_waker", foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(foe).invulnerable.assert_false();
    s.observe(foe).stunned.assert_false();

    // 3. Mute blocks Wind Waker self-cast (keep reject last).
    s.hero(lina).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(lina)
        .try_use_item_on("item_wind_waker", lina)
        .expect_any_rejected();
}

#[test]
fn wind_waker_self_cyclone_moves_at_300_tornado_speed_not_hero_ms() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_wind_waker")
            .item("item_travel_boots_2"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    // Hero MS = 290 + 25 (Wind Waker) + 110 (BoT2) = 425, but tornado_speed = 300 u/s!
    s.observe(lina).move_speed.assert_eq(fx(425));
    s.hero(lina)
        .use_item_on("item_wind_waker", lina)
        .until_cast();
    s.advance(100.ms());
    // Control: Lina is cycloned in both engines before and after the movement window.
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_true();
    s.hero(lina).move_to(dotaoss_testkit::arena_offset(-800, 0));
    s.advance(1.5.s());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(lina).pos.assert_within(
        dotaoss_testkit::arena_offset(-460, 0),
        Interval::data(
            "tornado_speed 300 u/s * ~1.53 s = ~460 u (live 4 u off; 425 MS would give 637.5 u)",
            Fixed::ZERO..=fx(15),
        ),
    );
}

#[test]
fn wind_waker_standalone_recipe_is_non_activatable() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_recipe_wind_waker"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina).max_mana.assert_eq(411);
    s.hero(lina)
        .try_use_item("item_recipe_wind_waker")
        .expect_any_rejected();
}

/// Wind Waker interactions:
/// 1. Enemy cyclone duration (2.5 s) is unaffected by Status Resistance (Bulldoze 60% SR), and
///    Kaya & Sange (+10% spell amp) amplifies the 50 magical drop damage to 40 vs Spirit Breaker.
/// 2. Lotus Orb reflects Wind Waker onto the caster as an immovable enemy cyclone and deals 33
///    reflected magical drop damage on landing.
/// 3. Self-cast cyclone still moves at 300 u/s even while Silver Edge caps hero move speed at 200.
#[test]
fn wind_waker_status_resistance_kaya_lotus_and_silver_edge_move_speed() {
    let (mut s, [lina, sb, am]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_wind_waker")
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(350)
            .level(10)
            .learn(dotaoss_proto::AbilityId::BULLDOZE, 4)
            .item("item_lotus_orb")
            .item("item_heart"),
        Seat::dire(HeroId::ANTIMAGE)
            .offset(150, 180)
            .item("item_silver_edge"),
    ])
    .passive()
    .build();

    // 1. Bulldoze (60% SR) does not shorten the 2.5 s cyclone; Kaya amps drop dmg to 40.
    s.hero(sb)
        .cast(dotaoss_proto::AbilityId::BULLDOZE)
        .until_cast();
    let m_sr = s.checkpoint();
    s.hero(lina).use_item_on("item_wind_waker", sb).until_cast();
    s.advance(1.8.s());
    s.observe(sb).has_effect(Ef::WIND_WAKER).assert_true();
    s.advance(1.0.s());
    s.observe(sb).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe_damage_since(m_sr, sb)
        .by_item("item_wind_waker")
        .assert_eq(40);

    // 2. Lotus Orb reflects Wind Waker onto Lina: immovable mid-cyclone, 33 drop dmg on landing.
    s.hero(lina).refresh_hero(true, true);
    s.hero(sb).use_item_on("item_lotus_orb", sb).until_cast();
    let m_lot = s.checkpoint();
    s.hero(lina).use_item_on("item_wind_waker", sb).until_cast();
    s.advance(100.ms());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_true();
    s.hero(lina).move_to(dotaoss_testkit::arena_offset(-400, 0));
    s.advance(1.5.s());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_true();
    s.observe(lina).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data("reflected enemy cyclone cannot move", fx(0)..=fx(25)),
    );
    s.advance(1.2.s());
    s.observe(lina).has_effect(Ef::WIND_WAKER).assert_false();
    s.observe_damage_since(m_lot, lina)
        .by_item("item_wind_waker")
        .assert_eq(33);

    // 3. Silver Edge 200 MS cap does not restrict self-Wind Waker's 300 u/s tornado movement.
    s.hero(lina)
        .at(dotaoss_testkit::ARENA_WEST)
        .stop()
        .refresh_hero(true, true);
    s.hero(am).use_item("item_silver_edge").until_cast();
    s.advance(450.ms());
    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    s.observe(lina).move_speed.assert_eq(fx(200));
    s.hero(lina)
        .use_item_on("item_wind_waker", lina)
        .until_cast();
    s.advance(100.ms());
    s.hero(lina).move_to(dotaoss_testkit::arena_offset(-800, 0));
    s.advance(1.5.s());
    s.observe(lina).pos.assert_within(
        dotaoss_testkit::arena_offset(-450, 0),
        Interval::data("Wind Waker self-move under Silver Edge cap", fx(0)..=fx(30)),
    );
}
