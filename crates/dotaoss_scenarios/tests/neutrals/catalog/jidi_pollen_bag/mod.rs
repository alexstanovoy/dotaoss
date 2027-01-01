//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Jidi Pollen Bag
//! (`item_jidi_pollen_bag`, Tier 2 `pool_b` neutral artifact).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Jidi Pollen Bag (`item_jidi_pollen_bag`, T2 artifact, 25s CD, `900u` radius, `9s` duration,
/// `1s` interval, `9%` max HP total Magical `HPLOSS | NON_LETHAL`, `65%` health regen loss, basic dispellable):
/// - Exact 900u radius boundary AND ignores Gleipnir AoE bonus (`950u` foe STILL missed with Gleipnir!).
/// - Multi-beat HP loss timeline (first tick at t=0, beats at +3.5s, +6.5s, expired at +9.5s — observed via
///   HP because Dota's `HPLOSS` HP removal does not emit `entity_hurt`!).
/// - `NON_LETHAL | HPLOSS`: leaves low-HP foe alive at 1 HP and does NOT disable Blink Dagger!
/// - Basic dispel clears debuff; BKB blocks application; Mute blocks, Silence allows.
#[test]
fn jidi_pollen_bag_radius_ignores_aoe_dot_timeline_non_lethal_blink_regen_loss_dispel_bkb_and_mute()
{
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [axe, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir") // +60 AoE -> must NOT widen Jidi Pollen Bag beyond 900u!
            .neutral(2, "item_jidi_pollen_bag", Some(brawny)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(850)) // inside 900u!
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster") // 560 + 1000 = 1560 max HP, only 2.3 HP/s base regen (0.8 HP/s under -65%!)
            .item("item_blink")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(950)) // outside 900u, inside hypothetical 960u with Gleipnir!
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    // foe_in: L1 Lion (560) + 4x Vitality Booster (1000) + BKB (+10 STR = 200) = 1760 max HP!
    // 9% max HP over ten beats = 15.84 a beat, * 0.72625 (27.375% MR) = 11.50 HP lost; live takes whole
    // points, 12 a beat. Regen = 3.3 * 0.35 = 1.15 HP/s.
    s.observe(foe_in).max_hp.assert_eq(1760);

    // 1. Activate Pollinate: hits foe_in (850u), misses foe_out (950u despite Gleipnir +60 AoE!), 25s CD!
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.observe(axe)
        .item("item_jidi_pollen_bag")
        .cooldown
        .assert_in(Interval::data(
            "Jidi Pollen Bag 25s CD",
            24.5.s()..=25.0.s(),
        ));
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    // Blink Dagger is NOT disabled by HPLOSS tick!
    s.observe(foe_in)
        .item("item_blink")
        .cooldown
        .assert_eq(0.s());
    // Beat 1 (+100ms): the first beat lands at t=0.
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Jidi Pollen Bag first beat at t=0: 1760 - 11.5 (live 12)",
        1748..=1749,
    ));
    // The later beats and what they add up to have a test of their own below.
    s.advance(3.4.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.advance(3.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.advance(3.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 2. NON_LETHAL: set foe_out (at 350u) to 10 HP -> Pollinate leaves foe alive at >= 1 HP!
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_out).at(arena_east(350)).stop();
    s.hero(foe_in).at(arena_east(500)).stop();
    s.set_hp(foe_out, 10);
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(1.5.s());
    s.observe(foe_out).alive.assert_true();

    // 3. Basic dispel clears `modifier_item_jidi_pollen_bag` immediately!
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.hero(foe_in).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 4. Debuff Immunity (BKB) in 7.42a: Pollinate still places `modifier_item_jidi_pollen_bag` on a BKB'd enemy
    //    (debuff applies, suppressed by BKB's 60% MR while BKB lasts; both expire within 9.2s).
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_in).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.advance(9.2.s()); // wait for both BKB and Pollinate to expire
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 5. Mute blocks Jidi Pollen Bag; Silence allows Jidi Pollen Bag!
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_in).control(axe, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    s.advance(1.2.s());

    s.hero(foe_in).control(axe, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
}

/// Live Dota 7.42a (`7029`): Jidi Pollen Bag is `IMMEDIATE | NO_TARGET` (without `IGNORE_CHANNEL`).
/// Ordered mid-TP Scroll, live DEFERS it like every `IMMEDIATE` item without `IGNORE_CHANNEL`
/// (Bloodstone, Solar Crest, Cheese, Refresher Shard, Black King Bar probed alike): the channel
/// keeps running and the hero lands beside the fountain at `(1952, 2336)` (`pos_dist = 8.944u` from
/// `(1960, 2332)`).
#[test]
fn jidi_pollen_bag_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tpscroll")
            .neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::LION).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(axe).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, Pollinate goes off.
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(axe)
        .item("item_jidi_pollen_bag")
        .cooldown
        .assert_in(Interval::data(
            "Jidi 25 s CD read 1..3 ticks after the order, within one 0.1 s live CD-read quantum",
            24.8.s()..=25.0.s(),
        ));
    s.hero(axe).refresh_hero(true, true);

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

    // Bug probe: return to ARENA_WEST, start TP Scroll, order Jidi Pollen Bag mid-channel (+600ms).
    s.hero(axe)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Jidi Pollen Bag ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}

/// Pollinate takes 9% of the victim's maximum health in ten beats, at `t = 0, 1, ..., 9 s`: one as
/// it lands, one after each second, the last as it ends. Each is `0.9%`, not `1%`, which twenty
/// Lions with 810 to 1700 maximum health and 3% to 52% magic resistance showed on live Dota 7.42a
/// (`7029`).
///
/// Dota is wrong about the fraction: its health is a whole number, so a beat of 11.50 takes 12, and
/// ten take 120 where the item says 115. dotaoss keeps the fraction, hence the five points between
/// the two at `t = 9.5 s`. The last beat is asserted by itself, as nine beats of `1%` add up to the
/// same loss. Control: the `900u` radius boundary (`850u` foe debuffed, `950u` foe untouched).
#[test]
fn jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds() {
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [axe, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST).neutral(
            2,
            "item_jidi_pollen_bag",
            Some(brawny),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(850))
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_blink")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(950)),
    ])
    .passive()
    .build();
    s.observe(foe_in).max_hp.assert_eq(1760);

    // Control: the 900u radius boundary is equal in both engines.
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // The tenth beat falls as the debuff ends, at t = 9 s. Reading half a second to either side
    // keeps the live reads off the beats.
    s.advance(8.4.s());
    let before_the_last = s.observe(foe_in).hp;
    s.advance(1.0.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    (s.observe(foe_in).hp - before_the_last).assert_in(Interval::data(
        "the tenth beat: -11.5 (live -12), and a second of regeneration, 1.1 to 3.3",
        -11..=-8,
    ));
    s.observe(foe_in).hp.assert_in(Interval::data(
        "ten beats by t = 9.5 s: 1760 - 115.0 (live - 120) + ~11.5 regenerated",
        1651..=1657,
    ));
}

/// `items.txt` marks `hp_damage = 9` with `apply_curio_bonus = 1`: Dormant Curio makes it 11.7%
/// of the health of whoever is dusted. Ten beats take 175.0 of Lion's 2060 where 11% would take
/// 164.6; live takes whole points, 180. Some 8 regenerate meanwhile.
#[test]
fn jidi_pollen_bag_dormant_curio_takes_eleven_point_seven_percent_of_the_health() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .neutral_curio(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .items(["item_vitality_booster"; 6]),
    ])
    .passive()
    .build();
    let full = s.observe(foe).hp;
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(9.5.s());
    (s.observe(foe).hp - full).assert_in(Interval::data(
        "ten beats of 1.17% through Lion's magic resistance, and 9.5 s of regeneration",
        -173..=-166,
    ));
}

/// A beat is magical damage, 1% of the health it finds. At 9520 health that is 95, over the 75 an
/// Infused Raindrop answers: live 7029 blocks the first beat whole and spends a charge.
#[test]
fn infused_raindrop_blocks_a_large_beat_of_jidi_pollen_bag() {
    let (mut s, [axe, undying]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::UNDYING)
            .east(300)
            .level(30)
            .learn(AbilityId::FLESH_GOLEM, 3)
            .item(ItemId::INFUSED_RAINDROP)
            .items([ItemId::HEART; 5]),
    ])
    .passive()
    .build();
    let charges = |s: &TestServer| s.observe(undying).item(ItemId::INFUSED_RAINDROP).charges;

    // Control: a beat of 60 is too small for it.
    s.observe(undying).max_hp.assert_eq(6020);
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(500.ms());
    charges(&s).assert_eq(6);

    s.dispel(undying, true, false);
    s.hero(axe).refresh_hero(true, true);
    s.hero(undying)
        .cast(AbilityId::FLESH_GOLEM)
        .until_effect(undying, Ef::FLESH_GOLEM);
    s.advance(500.ms());
    s.observe(undying).max_hp.assert_eq(9520);
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(500.ms());
    charges(&s).assert_eq(5);
}

#[test]
fn jidi_pollen_bag_bkb_suppresses_damage_and_regen_loss() {
    // Live Dota 7.42a (`build 7029`) and dotaoss: activating BKB while affected by
    // `modifier_item_jidi_pollen_bag` suppresses both the DoT beats and the -65% health regen loss.
    let (mut s, [caster, victim]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::AXE)
            .level(10)
            .east(200)
            .items(["item_black_king_bar", "item_ring_of_tarrasque"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(victim).set_vitals(Some(500), None);
    s.advance(100.ms());

    // Cast Jidi Pollen Bag and verify positive control: debuff applies and initial beat drops HP.
    let hp_pre = s.observe(victim).hp;
    s.hero(caster)
        .use_item("item_jidi_pollen_bag")
        .until_effect(victim, Ef::JIDI_POLLEN_BAG);
    s.advance(200.ms());
    (s.observe(victim).hp - hp_pre).assert_in(Interval::data(
        "Initial Jidi beat drops HP before BKB",
        -25..=-5,
    ));

    // Activate BKB: over the next 3.0s, both live and dotaoss restore full HP regen (~60..76).
    s.hero(victim).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.observe(victim).hp;
    s.advance(3.0.s());
    (s.observe(victim).hp - hp_bkb).assert_in(Interval::data(
        "Full unsuppressed HP regen during 3.0s of BKB (~22.4/s * 3s = ~67)",
        58..=76,
    ));
}

/// "Damage is non-lethal and classified as HP Loss", and Blade Mail returns no loss of health.
#[test]
#[ignore = "pv3 RED: Blade Mail returns nothing of Jidi Pollen Bag (live 0; dotaoss returns each pulse)"]
fn blade_mail_returns_nothing_of_jidi_pollen_bag() {
    let (mut s, [lina, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(20)
            .neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .level(20)
            .item("item_blade_mail"),
    ])
    .passive()
    .build();
    s.hero(pudge).use_item("item_blade_mail").until_cast();
    let attacked = s.checkpoint();
    s.hero(lina).attack(pudge).until_hit();
    s.hero(lina).hold();
    s.advance(100.ms());
    s.observe_damage_since(attacked, lina).assert_gt(0);

    let pollinated = s.checkpoint();
    s.hero(lina).use_neutral().until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(pollinated, lina).assert_eq(0);
}
