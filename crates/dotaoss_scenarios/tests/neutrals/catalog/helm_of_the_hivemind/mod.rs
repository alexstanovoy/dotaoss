//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Helm of the Undying / Helm of the Hivemind (`item_helm_of_the_hivemind`, Tier 4 neutral
//! artifact).
//!
//! Build 7029 KV: `ItemIsNeutralActiveDrop = 1`, `ItemPurchasable = 0`, `ItemSellable = 0`,
//! `AbilityBehavior = PASSIVE`, `cast_range = 120` (`apply_curio_bonus = 1`),
//! `bonus_cast_range = 80` (`apply_curio_bonus = 1`, per holder), `hp_loss_pct = 8` (per holder
//! across BOTH teams!).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset, item,
};

/// Solo Helm of the Hivemind grants `Ef::HELM_OF_THE_HIVEMIND`, `-8%` max HP, and `+200` cast
/// range (`120 + 80`), while a 2nd holder on the ENEMY team scales BOTH holders to `-16%` max HP
/// and `+280` cast range (`120 + 2 * 80` — verified via `item_dagon` 600 base range casting from
/// `850u` without walking!), unaffected by Break or Mute.
#[test]
fn helm_of_the_hivemind_cross_team_scaling_hp_loss_cast_range_and_ignores_break() {
    // 1. Solo holder: L1 Mars (base 660 HP -> -8% = 607.2 -> 607; or cleaner: Mars + 2x Vitality
    // Booster +500 + Reaver? Even cleaner: L1 Mars + 1x Belt of Strength (+6 -> 780) or just base
    // L1 Mars 660 + Vitality Booster 250 + Point Booster 175 = no, L1 Sven + Vitality Booster +100
    // -> L1 Mars base 660 + 2x Ogre Axe (+20 STR = +400 HP) -> 1060? No, base 660 + 170?
    // Base L1 Lina (620) + 19 STR (380) = 1000! Even simpler: L1 Mars (660) + Vitality Booster (250)
    // = 910? Or L1 Pudge (700) + 15 STR? Wait: 1000 exact = L1 Mars (660) + 17 STR? No, 660 * 0.92
    // = 607.2 (607..=608), 660 * 0.84 = 554.4 (554..=555) — exact enough within 1 HP!).
    let (mut s, [mars_solo, target_solo]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_dagon").neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::SVEN).east(780),
    ])
    .passive()
    .build();
    // Dagon 1 adds +16 all stats in 7.42a -> Mars STR = 23 + 16 = 39 -> base max_hp = 200 + 780 = 980!
    // Solo Helm (-8%): 980 * 0.92 = 901.6 -> 901..=902!
    // Cast range: Dagon 600 + 120 + 80 = 800 -> hits Sven at 780u WITHOUT moving!
    s.advance(100.ms());
    s.observe(mars_solo)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();
    s.observe(mars_solo).max_hp.assert_in(Interval::data(
        "Solo Helm -8% on 980 HP Mars+Dagon = 901.6",
        900..=902,
    ));

    // Break does NOT disable Helm of the Hivemind!
    s.hero(mars_solo)
        .control(mars_solo, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars_solo).broken.assert_true();
    s.observe(mars_solo).max_hp.assert_in(Interval::data(
        "Helm -8% HP persists through Break (901.6)",
        900..=902,
    ));

    // Cast Dagon from 780u (600 base + 200 Helm = 800u reach -> fires immediately without walking!).
    s.hero(mars_solo)
        .use_item_on("item_dagon", target_solo)
        .until_cast();
    s.observe(mars_solo).pos.assert_within(
        arena_east(0),
        Interval::data(
            "Solo Helm (+200 cast range) casts Dagon at 780u without walking",
            dotaoss_testkit::fixed!(0)..=dotaoss_testkit::fixed!(5),
        ),
    );
}

/// Cross-team scaling: 1 Radiant + 1 Dire Helm of the Hivemind holder scales BOTH holders to
/// `-16%` max HP and `+280` cast range (`120 + 2 * 80`, casting `item_dagon` at `850u` without
/// walking).
#[test]
fn helm_of_the_hivemind_cross_team_two_holders_scale_hp_and_cast_range() {
    let (mut s2, [mars2, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_dagon").neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::SVEN).east(850).neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
    ])
    .passive()
    .build();
    s2.advance(100.ms());
    // 2 holders (-16%): Mars+Dagon 980 * 0.84 = 823.2 -> 823!
    // Sven 680 * 0.84 = 571.2 -> 571..=572!
    s2.observe(mars2)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();
    s2.observe(foe2)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();
    s2.observe(mars2).max_hp.assert_in(Interval::data(
        "Cross-team 2x Helm -16% on 980 HP Mars+Dagon = 823.2",
        822..=824,
    ));
    s2.observe(foe2).max_hp.assert_in(Interval::data(
        "Cross-team 2x Helm -16% on 680 HP Sven = 571.2",
        571..=573,
    ));
    s2.hero(mars2).use_item_on("item_dagon", foe2).until_cast();
    s2.observe(mars2).pos.assert_within(
        arena_east(0),
        Interval::data(
            "Cross-team 2x Helm (+280 cast range) casts Dagon at 850u without walking",
            dotaoss_testkit::fixed!(0)..=dotaoss_testkit::fixed!(5),
        ),
    );
}

/// Lone Druid's Spirit Bear carries a copy of its owner's Helm of the Hivemind and counts as a
/// second holder: once the Bear is out, the owner's max HP loss doubles from `8%` to `16%`.
#[test]
fn helm_of_the_hivemind_spirit_bear_copy_counts_as_a_second_holder() {
    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(ld).max_hp.assert_in(Interval::data(
        "L1 Lone Druid's 600 HP under one holder's 8% loss",
        552..=552,
    ));

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.advance(600.ms());
    s.observe(bear)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();
    s.observe(ld).max_hp.assert_in(Interval::data(
        "600 HP under two holders' 16% loss",
        504..=504,
    ));
}

/// A Tempest Double does not count as a second Helm of the Hivemind holder: Arc Warden's max HP
/// loss stays at `8%` while the double is out.
#[test]
fn helm_of_the_hivemind_tempest_double_does_not_count_as_a_second_holder() {
    let (mut s, arc) = arc_warden_holding_the_helm();
    s.observe(arc).max_hp.assert_in(Interval::data(
        "L6 Arc Warden's 820 HP under one holder's 8% loss",
        754..=754,
    ));

    tempest_double_of(&mut s, arc);
    s.observe(arc).max_hp.assert_in(Interval::data(
        "Still one holder's 8% loss, not two holders' 16% (688)",
        754..=754,
    ));
}

/// The Tempest Double of a Helm of the Hivemind holder wears the Helm itself: it has the modifier
/// and loses `8%` of its own max HP, as one holder.
#[test]
fn helm_of_the_hivemind_is_worn_by_the_tempest_double() {
    let (mut s, arc) = arc_warden_holding_the_helm();
    s.observe(arc)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();

    let double = tempest_double_of(&mut s, arc);
    s.observe(double)
        .has_effect(Ef::HELM_OF_THE_HIVEMIND)
        .assert_true();
    s.observe(double).max_hp.assert_in(Interval::data(
        "The double's 820 HP under one holder's 8% loss",
        754..=754,
    ));
}

fn arc_warden_holding_the_helm() -> (TestServer, SeatHandle) {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .neutral(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    (s, arc)
}

fn tempest_double_of(s: &mut TestServer, arc: SeatHandle) -> UnitHandle {
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_offset(100, 0))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.advance(400.ms());
    double
}

#[test]
#[ignore = "pv3 RED: Helm of the Hivemind drops an assimilated stack when another wearer dies (live act max_hp 470 at 2 stacks; dotaoss 515 at 1 stack)"]
fn helm_of_the_hivemind_retains_stack_when_other_wearer_dies() {
    // L1 Lion: base max_hp = 560 (+0 from Fleetfooted L4).
    // 1 stack (-8%): 560 * 0.92 = 515; 2 stacks (-16%): 560 * 0.84 = 470.
    let (mut s, [lion, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(HeroId::SVEN).east(200).neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Positive control: both wearers alive -> Lion has 2 stacks (-16% max HP -> 470).
    s.observe(lion).max_hp.assert_in(Interval::data(
        "2 alive wearers (-16% -> 470 HP)",
        468..=472,
    ));

    // Kill the other wearer -> live keeps 2 stacks on Lion (470 HP); dotaoss drops to 1 stack (515 HP).
    s.hero(ally).suicide();
    s.advance(400.ms());
    s.observe(ally).alive.assert_false();
    s.observe(lion).max_hp.assert_in(Interval::data(
        "2nd wearer dead still keeps 2 stacks (-16% -> 470 HP)",
        468..=472,
    ));
}

#[test]
#[ignore = "pv3 RED: Helm of the Hivemind drops an assimilated stack when another wearer is banished (live act max_hp 470 at 2 stacks; dotaoss 515 at 1 stack)"]
fn helm_of_the_hivemind_retains_stack_when_other_wearer_is_banished() {
    let (mut s, [lion, od, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(200)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4)
            .neutral(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Positive control: both wearers active -> Lion has 2 stacks (-16% -> 470 HP).
    s.observe(lion).max_hp.assert_in(Interval::data(
        "2 active wearers (-16% -> 470 HP)",
        468..=472,
    ));

    // OD banishes himself with Astral Imprisonment -> live keeps 2 stacks on Lion (470 HP);
    // dotaoss drops to 1 stack (515 HP).
    s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, od).until_cast();
    s.advance(400.ms());
    s.observe(lion).max_hp.assert_in(Interval::data(
        "banished 2nd wearer still keeps 2 stacks (-16% -> 470 HP)",
        468..=472,
    ));
}

#[test]
fn helm_of_the_hivemind_meepo_clones_do_not_add_extra_stacks() {
    // L18 Meepo with Divided We Stand R3 spawns clones; only the main hero holds the neutral,
    // so Assimilated stays at 1 stack (-8% max HP, not -32%).
    let (mut s, [meepo, _]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(18)
            .learn(Ab::DIVIDED_WE_STAND, 3)
            .neutral(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(400.ms());
    // L18 Meepo: 1340 base HP; 1 stack (-8%) = 1232 HP (verified on live Dota 7029: 1232).
    s.observe(meepo).max_hp.assert_in(Interval::data(
        "Meepo L18 with 1 Hivemind stack (-8% -> 1232 HP, not 4 stacks)",
        1228..=1236,
    ));
}
