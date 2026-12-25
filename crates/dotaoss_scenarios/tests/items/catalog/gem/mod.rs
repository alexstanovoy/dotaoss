//! Comprehensive parity tests for Gem of True Sight (`item_gem`).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `900u` True Sight radius
//! (`affected_by_aoe_increase = 1`, widened to `940u` by Chasm Stone `+40` AoE), active ground
//! True Sight scan (`12s` CD, `9.6s` Octarine, `300` cast range, `300` AoE, `4s` duration),
//! Mute/Silence/Root controls on active scan, Break/Mute persistence on passive True Sight,
//! drops on carrier death (`has == false` on dead carrier), non-backpackable rule, and a RED for
//! the scan ordered mid-TP Scroll.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, Order};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Passive `900u` True Sight reveals an invisible enemy (`item_invis_sword`, Shadow Blade) inside
/// `900u` (`840u` targetable by Dagon 5 -> deals `584` dmg) while NOT revealing at `925u` (allied
/// Lina attack-moving over the invisible foe deals `0` damage), and Break + Mute do NOT disable
/// passive True Sight.
#[test]
fn gem_passive_true_sight_radius_and_break_mute() {
    let (mut s, [carrier, spotter, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items(["item_gem", "item_dagon_5", "item_aether_lens"]),
        Seat::rad(Hero::LINA).east(400), // provides vision over east(540) and east(625) during night
        Seat::dire(Hero::PUDGE)
            .east(540) // 840u from carrier (< 900u)
            .items(["item_invis_sword", "item_heart", "item_heart"]),
    ]);

    // Enemy goes invisible via Shadow Blade (fade time 0.3s -> wait 0.5s).
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(foe).invisible.assert_true();

    // 840u is inside Gem's 900u passive True Sight -> Dagon 5 hits!
    let m_in = s.checkpoint();
    s.hero(carrier)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_in, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "840u revealed by Gem: 800 * 0.73 = 584",
            583..=585,
        ));

    // Break and Mute do NOT disable Gem's passive True Sight: spotter casts Dagon 5 while carrier
    // is Broken + Muted (carrier holds Gem; spotter has no True Sight of its own).
    s.hero(carrier).break_passives(3.s()).mute(3.s());
    s.hero(spotter).item("item_dagon_5");
    s.advance(0.15.s());
    let m_bm = s.checkpoint();
    s.hero(spotter)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_bm, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Gem True Sight persists under Break+Mute: 584",
            583..=585,
        ));

    // Move invisible foe to east(625) = 925u (> 900u bare) and wait 0.8s past True Sight's 0.5s
    // linger -> spotter attack-moving across east(625) cannot see foe and deals 0 damage.
    s.hero(foe).at(arena_east(625));
    s.advance(0.8.s());
    let m_out = s.checkpoint();
    s.hero(spotter).order(Order::Attack {
        target: dotaoss_proto::AttackTarget::Pos(arena_east(625)),
    });
    s.advance(0.9.s());
    s.hero(spotter).stop();
    s.observe_damage_since(m_out, foe).total().assert_eq(0);
}

/// Gem's passive True Sight radius (`900u`) has `affected_by_aoe_increase = 1`: bare `900u` does
/// not reveal an invisible enemy at `925u` (`0` damage from allied spotter attack-moving across
/// `east(625)`), whereas equipping Chasm Stone (`+40` AoE -> `940u`) reveals the enemy at `925u`
/// and allows Dagon 5 to hit for `584` damage.
#[test]
fn gem_passive_true_sight_widened_by_aoe_bonus() {
    let (mut s, [carrier, spotter, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .east(-300)
            .items(["item_gem", "item_dagon_5", "item_aether_lens"]),
        Seat::rad(Hero::LINA).east(400),
        Seat::dire(Hero::PUDGE)
            .east(625) // 925u from carrier (> 900u bare, < 940u with Chasm Stone)
            .items(["item_invis_sword", "item_heart", "item_heart"]),
    ]);

    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(foe).invisible.assert_true();

    // Bare 900u True Sight cannot see foe at 925u -> spotter attack-moving deals 0 damage.
    let m_bare = s.checkpoint();
    s.hero(spotter).order(Order::Attack {
        target: dotaoss_proto::AttackTarget::Pos(arena_east(625)),
    });
    s.advance(0.9.s());
    s.hero(spotter).stop();
    s.observe_damage_since(m_bare, foe).total().assert_eq(0);

    // Equip Chasm Stone (+40 AoE -> 940u True Sight): foe at 925u is now revealed!
    s.hero(carrier).item("item_chasm_stone");
    s.advance(0.25.s());
    let m_wide = s.checkpoint();
    s.hero(carrier)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_wide, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "925u revealed with Chasm Stone (+40 AoE): 584",
            583..=585,
        ));
}

/// Active Gem scan (`12s` CD, `9.6s` with Octarine Core, `300` cast range), Mute blocks while
/// Silence + Root allow active scan, and Gem drops on carrier death (`has == false`).
#[test]
fn gem_active_scan_cooldown_octarine_controls_and_drops_on_death() {
    let (mut s, [carrier, killer]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_gem"),
        Seat::dire(Hero::LINA).east(300),
    ]);

    // 1. Active ground scan puts Gem on 12s CD.
    s.hero(carrier)
        .use_item_on("item_gem", arena_east(200))
        .until_cast();
    s.observe(carrier)
        .item("item_gem")
        .cooldown
        .assert_in(Interval::data(
            "Gem active scan 12s CD",
            11.7.s()..=12.0.s(),
        ));

    // 2. Octarine Core (20% CDR) reduces active scan CD to 9.6s.
    s.hero(carrier)
        .refresh_hero(true, true)
        .item("item_octarine_core");
    s.hero(carrier)
        .use_item_on("item_gem", arena_east(200))
        .until_cast();
    s.observe(carrier)
        .item("item_gem")
        .cooldown
        .assert_in(Interval::data(
            "12s * 0.8 Octarine CDR = 9.6s",
            9.3.s()..=9.65.s(),
        ));

    // 3. Mute blocks active scan; Silence + Root allow active scan.
    s.hero(carrier).refresh_hero(true, true).mute(2.s());
    s.advance(0.1.s());
    s.hero(carrier)
        .try_use_item_on("item_gem", arena_east(200))
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(carrier)
        .item("item_gem")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.0.s());

    s.hero(carrier)
        .control(carrier, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(carrier)
        .use_item_on("item_gem", arena_east(200))
        .until_cast();
    s.observe(carrier)
        .item("item_gem")
        .cooldown
        .assert_in(Interval::data(
            "Gem scan cast under Silence+Root",
            9.3.s()..=9.65.s(),
        ));

    // 4. Killing carrier drops Gem on the ground (carrier no longer holds item_gem).
    s.hero(killer).hit(carrier, 5000, DamageKind::Pure);
    s.wait_for_death(carrier, 1.s());
    s.observe(carrier).alive.assert_false();
    s.observe(carrier).item("item_gem").has.assert_false();
}

/// Gem of True Sight's active scan (`POINT | AOE`, not `IMMEDIATE`) ordered mid-TP Scroll channel:
/// live Dota 7.42a (`build 7029`) drops the order (`item_cd == 0` mid-TP and after landing) and the
/// TP lands. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both
/// engines.
#[test]
fn gem_mid_tp_scroll_scan_order_is_dropped_and_tp_completes() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_gem", "item_tpscroll"]),
        sven_at(400),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item_on("item_gem", arena_east(200))
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(pudge).item("item_gem").cooldown.assert_eq(0.s());
    s.advance(3.2.s());
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_testkit::fixed!(1000));
    s.observe(pudge).item("item_gem").cooldown.assert_eq(0.s());
}

#[test]
fn gem_does_not_drop_on_aegis_reincarnation() {
    let (mut s, [sven, _]) = arena_passive([
        Seat::rad(Hero::SVEN).item("item_gem").item("item_aegis"),
        sven_at(900),
    ]);
    s.observe(sven).item("item_gem").has.assert_true();
    s.hero(sven).suicide();
    s.advance(5.5.s());
    s.observe(sven).alive.assert_true();
    s.observe(sven).item("item_aegis").has.assert_false();
    s.observe(sven).item("item_gem").has.assert_true();
}
