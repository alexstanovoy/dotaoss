//! Comprehensive parity scenarios for Idol of Scree'Auk (`item_idol_of_screeauk`, Tier 3
//! neutral artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 3 (`30:00`, craft cost `10` Madstone, `pool_a`),
//! `NO_TARGET`, `30 s` CD, `0` mana, `SPELL_DISPELLABLE_YES`, `duration = 6.5`
//! (`apply_curio_bonus = 1`), `slow_resist = 60`, `evasion = 40`, phased movement.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn idol_of_screeauk_phased_60pct_slow_resist_6_5s_duration_30s_cd_and_basic_dispel() {
    // L1 Lion (base MS 290) + Idol of Scree'Auk + Brawny L3 (0 MS, 0 evasion).
    let (mut s, [lion, cm, oracle]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            3,
            "item_idol_of_screeauk",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(450)
            .level(6)
            .learn(AbilityId::CRYSTAL_NOVA, 1),
        Seat::dire(HeroId::ORACLE)
            .east(-450)
            .level(6)
            .learn(AbilityId::FORTUNES_END, 1),
    ])
    .passive()
    .build();

    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).phased.assert_false();

    // 1) Cast Idol of Scree'Auk: 30 s CD, phased, +60% slow resist!
    // Crystal Nova (-20% slow) * (1 - 0.60) = -8% slow -> 290 * 0.92 = 266.8 MS!
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_idol_of_screeauk")
        .cooldown
        .assert_in(Interval::data("30 s Idol CD", 29.4.s()..=30.1.s()));
    s.observe(lion).phased.assert_true();

    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "60% slow resist on -20% Crystal Nova -> -8% (266.8 MS)",
        fx(265)..=fx(268),
    ));

    // Timeline check: still phased at +5.5 s, expired by +7.0 s!
    s.advance(5.3.s());
    s.observe(lion).phased.assert_true();
    s.advance(1.5.s());
    s.observe(lion).phased.assert_false();

    // Control without Idol: Crystal Nova gives full -20% slow (290 * 0.8 = 232 MS)!
    s.hero(cm).refresh_hero(true, true);
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(lion).move_speed.assert_eq(fx(232));

    // 2) SPELL_DISPELLABLE_YES: enemy Oracle Fortune's End basic-dispels Idol of Scree'Auk!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).phased.assert_true();
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.advance(700.ms());
    s.observe(lion).phased.assert_false();
}

#[test]
fn idol_of_screeauk_silence_break_allow_mute_blocks_and_tp_channel() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_brawny")),
            )
            .item("item_tpscroll"),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    // Silence & Break allow casting Idol of Scree'Auk.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).phased.assert_true();

    // Wait out, then Mute rejects Idol of Scree'Auk (put rejected check last).
    s.advance(7.0.s());
    s.hero(lion).refresh_hero(true, true).mute(3.s());
    s.hero(lion)
        .try_use_item("item_idol_of_screeauk")
        .expect_any_rejected();
}

#[test]
fn idol_of_screeauk_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_brawny")),
            )
            .items(["item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_idol_of_screeauk")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_idol_of_screeauk")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 29.3)",
            29.0.s()..=29.4.s(),
        ));
}

#[test]
fn idol_of_screeauk_usable_while_rooted_and_not_inherited_by_manta_illusions() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_manta").neutral(
            3,
            "item_idol_of_screeauk",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(400)
            .item("item_rod_of_atos"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Root Lion with Rod of Atos -> Idol of Scree'Auk is still usable while rooted.
    s.hero(foe)
        .use_item_on("item_rod_of_atos", lion)
        .until_cast();
    s.advance(400.ms());
    s.observe(lion).rooted.assert_true();
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).phased.assert_true();

    // Casting Manta Style keeps Idol buff on hero (dispel only removes debuffs), and illusions
    // do not inherit the active False Flight buff.
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(lion).phased.assert_true();
    s.observe(ill).phased.assert_false();
}
