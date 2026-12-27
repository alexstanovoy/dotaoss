//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Cheese (`item_cheese`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, Fixed, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Cheese (`item_cheese`, 1000g unpurchasable, `ITEM_FULLY_SHAREABLE`, 1 charge, 40s CD):
/// - Restores 2500 HP and 1500 mana instantaneously, deleting item at 0 charges.
/// - Fully shareable: giving Cheese to an ally lets the ally consume it for full HP/mana restore!
/// - Blocked by Mute, allowed by Silence.
#[test]
fn cheese_restore_2500_hp_1500_mana_shareability_and_mute() {
    // 3x Skadi (+66 STR/+66 INT + 750 HP/mana) + 1x Octarine (+400 HP/+625 mana) gives 3170 max HP
    // and 2458 max mana on L1 Axe so the full +2500 HP / +1500 mana restore never caps.
    let (mut s, [axe, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi")
            .item("item_skadi")
            .item("item_skadi")
            .item("item_octarine_core")
            .item("item_cheese"),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_east(120))
            .item("item_skadi")
            .item("item_skadi")
            .item("item_skadi")
            .item("item_octarine_core"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    s.observe(axe).item("item_cheese").charges.assert_eq(1);

    // 1. Set Axe to 400 HP and 200 mana -> consuming Cheese restores +2500 HP (2900) and +1500 mana (1700),
    //    and deletes the 1-charge Cheese!
    s.set_hp(axe, 400);
    s.set_mana(axe, 200);
    s.advance(100.ms());
    s.hero(axe).use_item("item_cheese");
    s.advance(200.ms());
    s.observe(axe).item("item_cheese").has.assert_false();
    s.observe(axe).hp.assert_in(Interval::data(
        "Cheese restores +2500 HP (400 -> 2900 + regen)",
        2898..=2920,
    ));
    s.observe(axe).mana.assert_in(Interval::data(
        "Cheese restores +1500 mana (200 -> 1700 + regen)",
        1698..=1720,
    ));

    // 2. Mute blocks Cheese; Silence allows Cheese.
    s.hero(axe).item("item_cheese").refresh_hero(true, true);
    s.set_hp(axe, 400);
    s.set_mana(axe, 200);
    s.hero(foe).control(axe, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(axe).try_use_item("item_cheese").allow_rejected();
    s.advance(100.ms());
    s.observe(axe).item("item_cheese").has.assert_true();
    s.advance(1.2.s());

    s.hero(foe).control(axe, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(axe).use_item("item_cheese");
    s.advance(200.ms());
    s.observe(axe).item("item_cheese").has.assert_false();
    s.observe(axe).hp.assert_in(Interval::data(
        "Silence allows Cheese (+2500 HP from ~418 -> ~2918)",
        2905..=2950,
    ));

    // 3. `ITEM_FULLY_SHAREABLE`: Axe hands a fresh Cheese (off CD!) to ally Lion -> ally consumes it for +2500 HP / +1500 mana!
    s.hero(axe).item("item_cheese");
    s.advance(100.ms());
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).put_item("item_cheese", ally);
    s.advance(300.ms());
    s.observe(ally).item("item_cheese").has.assert_true();
    s.observe(ally)
        .item("item_cheese")
        .cooldown
        .assert_eq(0.s());
    s.set_hp(ally, 300);
    s.set_mana(ally, 150);
    s.advance(100.ms());
    s.hero(ally).use_item("item_cheese");
    s.advance(200.ms());
    s.observe(ally).item("item_cheese").has.assert_false();
    s.observe(ally).hp.assert_in(Interval::data(
        "Shared Cheese restores +2500 HP on ally (300 -> 2800)",
        2798..=2820,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Shared Cheese restores +1500 mana on ally (150 -> 1650)",
        1648..=1670,
    ));
}

/// Live Dota 7.42a (`7029`): Cheese is `IMMEDIATE | NO_TARGET` (without `IGNORE_CHANNEL`). Ordered
/// mid-TP Scroll, live DEFERS it: the channel keeps running (Cheese still held and HP `305` 100 ms
/// after the order), the hero lands beside the fountain at `(1952, 2336)` (`pos_dist = 8.944u` from
/// `(1960, 2332)`) and the Cheese is eaten as the channel ends (gone, HP full 3.8 s after the TP
/// began).
#[test]
fn cheese_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_cheese")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(axe).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, the Cheese is eaten.
    s.hero(axe).try_use_item("item_cheese").allow_rejected();
    s.advance(100.ms());
    s.observe(axe).item("item_cheese").has.assert_false();
    s.hero(axe).item("item_cheese").refresh_hero(true, true);
    s.advance(100.ms());

    // Control: uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Bug probe: return to ARENA_WEST, start TP Scroll, order Cheese mid-channel (+600ms).
    s.hero(axe)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.set_hp(axe, 300);
    s.advance(100.ms());
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(axe).try_use_item("item_cheese").allow_rejected();
    s.advance(3.2.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Cheese ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    // The order still went off in both engines (live at the end of the channel): the last charge is gone.
    s.observe(axe).item("item_cheese").has.assert_false();
}

#[test]
fn cheese_is_reduced_by_vile_phial_heal_reduction() {
    // Verified live on Dota 7.42a build 7029: under enemy Vile Phial Toxic Tincture (-35% heal
    // reduction), both Faerie Fire (85 * 0.65 -> 56 HP) and Cheese (2500 * 0.65 -> 1626 HP) are
    // reduced by 35% in both engines.
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi")
            .item("item_skadi")
            .item("item_skadi")
            .item("item_octarine_core")
            .item("item_faerie_fire")
            .item("item_cheese"),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .at(arena_east(120))
            .item("item_hyperstone")
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", None),
    ])
    .passive()
    .build();

    for _ in 0..4 {
        s.hero(foe).attack(axe).until_hit();
        s.hero(foe).hold();
    }
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(dotaoss_testkit::effect("modifier_item_vile_phial_poison"))
        .assert_true();

    // Control: Vile Phial cuts Faerie Fire (85) by 35% to ~56 HP.
    s.set_hp(axe, 400);
    s.advance(100.ms());
    let ff0 = s.observe(axe).hp;
    s.hero(axe).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(axe).hp - ff0).assert_in(Interval::data(
        "Vile Phial cuts Faerie Fire 85 * 0.65 = 55.25 (+regen -> 56)",
        52..=60,
    ));

    // Cheese (2500) is likewise cut by 35% to 1625 (+regen -> 1626) in both engines.
    s.set_hp(axe, 400);
    s.advance(100.ms());
    let ch0 = s.observe(axe).hp;
    s.hero(axe).use_item("item_cheese").until_cast();
    s.advance(100.ms());
    (s.observe(axe).hp - ch0).assert_in(Interval::data(
        "Vile Phial cuts Cheese 2500 * 0.65 = 1625 (+regen -> 1626)",
        1610..=1640,
    ));
}
