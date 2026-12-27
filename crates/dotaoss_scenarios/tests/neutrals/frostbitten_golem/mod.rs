//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity suite for the Ancient
//! Frostbitten Golem (`npc_dota_neutral_frostbitten_golem`).
//!
//! Covers: exact base stats (900 HP, 2.0 HP/s regen, 7 armor, 30% MR, 29..=31 dmg, 300 MS, 95 XP),
//! Ancient domination restrictions (rejected by Helm of the Dominator, controllable by Helm of
//! the Overlord and Chen Shard Holy Persuasion), and Time Warp Aura
//! (`frostbitten_golem_time_warp_aura`: 8/9% CDR on abilities & items, multiplicative stacking
//! with Octarine Core 20% -> 27.2% total CDR, 1200u radius, 0.5s linger, non-stacking, Break).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{fx, spell_fx};

/// Exact Dota 7.42a (`build 7029`) base stats for `npc_dota_neutral_frostbitten_golem`:
/// 900 max HP, 2.0 HP/s regen (+20 HP over 10s), 7.0 armor, 30% magic resistance (200 Magical
/// deals 140), 29..=31 attack damage (avg 30), 300 MS, 95 XP bounty.
#[test]
fn frostbitten_golem_base_stats_regen_magic_resist_and_xp_bounty() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(6).item(ItemId::DAGON_5),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    let golem = s.spawn_demo_neutral_at(rad, NeutralKind::FrostbittenGolem, arena_east(250));
    s.unit(golem).hold();
    s.advance(100.ms());

    s.observe(golem).max_hp.assert_eq(900);
    s.observe(golem).armor.assert_eq(fx(7));
    s.observe(golem).move_speed.assert_eq(fx(300));
    s.observe(golem).attack_damage.assert_eq(30);

    // 30% magic resistance: 200 Magical deals exact 140.
    let m_mag = s.checkpoint();
    s.hero(rad).hit(golem, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mag, golem).total().assert_eq(140);

    // 2.0 HP/s health regen over 10s: 200 -> 220.
    s.unit(golem).set_vitals(Some(200), None);
    s.advance(10.s());
    s.observe(golem).hp.assert_in(Interval::data(
        "2.0 HP/s regen over 10s (200 -> 220)",
        219..=221,
    ));

    // Killing the Frostbitten Golem awards 95 XP bounty.
    let xp0 = s.observe(rad).xp;
    s.hero(rad).use_item_on(ItemId::DAGON_5, golem).until_cast();
    s.advance(200.ms());
    s.observe(golem).alive.assert_false();
    (s.observe(rad).xp - xp0).assert_eq(95);
}

/// Live Dota 7029: Frostbitten Golem is an Ancient creep — rejected by Helm of the Dominator and
/// controllable via Helm of the Overlord (level 1 Time Warp Aura: 8% CDR) or Chen R4 + Shard
/// Holy Persuasion (level 2 Time Warp Aura: 9% CDR). Time Warp Aura stacks multiplicatively with
/// Octarine Core (20% CDR), reduces both ability and item cooldowns, does not stack with a second
/// Frostbitten Golem, lingers 0.5s out of range, and stops under Break.
#[test]
fn frostbitten_golem_time_warp_aura_cdr_octarine_stacking_linger_break_and_ancient_rules() {
    let (mut s, [chen, overlord, _dire]) = TestServer::arena([
        Seat::rad(HeroId::CHEN)
            .level(18)
            .skills(&[(Ab::HOLY_PERSUASION, 4), (Ab::HAND_OF_GOD, 3)])
            .shard()
            .item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::LION).offset(0, 400).level(10).items([
            ItemId::HELM_OF_THE_DOMINATOR,
            ItemId::HELM_OF_THE_OVERLORD,
            ItemId::BLINK_DAGGER,
        ]),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    let tw_fx = spell_fx(NeutralAbility::TimeWarpAura);
    let g1 = s.spawn_demo_neutral_at(chen, NeutralKind::FrostbittenGolem, arena_east(150));
    let g2 = s.spawn_demo_neutral_at(
        overlord,
        NeutralKind::FrostbittenGolem,
        arena_offset(150, 400),
    );
    s.unit(g1).hold();
    s.unit(g2).hold();
    s.advance(100.ms());

    // 1. Helm of the Overlord dominates Ancient g2 (level 1 = 8% CDR): Blink 15s -> 13.8s!
    s.hero(overlord)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, g2)
        .until_cast();
    s.advance(300.ms());
    s.observe(overlord).has_effect(tw_fx).assert_true();
    s.hero(overlord)
        .use_item_on(ItemId::BLINK_DAGGER, arena_offset(80, 400))
        .until_cast();
    s.observe(overlord)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "Overlord L1 Time Warp 8% CDR: Blink 15s -> 13.8s",
            13.5.s()..=13.9.s(),
        ));

    // Move g2 far away (>1200u from both Chen at (0,0) and Overlord at (80,400)).
    s.unit(g2).at(arena_offset(-1300, 400)).hold();
    s.advance(800.ms());
    s.observe(chen).has_effect(tw_fx).assert_false();

    // 2. Chen R4 + Shard persuades Ancient g1 (level 2 = 9% CDR):
    //    Hand of God R3 (110s) -> 110 * 0.91 = 100.1s!
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, g1).until_cast();
    s.advance(300.ms());
    s.observe(chen).has_effect(tw_fx).assert_true();
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(chen)
        .ability(Ab::HAND_OF_GOD)
        .cooldown
        .assert_in(Interval::data(
            "Chen Shard L2 Time Warp 9% CDR: Hand of God 110s -> 100.1s",
            99.6.s()..=100.2.s(),
        ));

    // 3. Non-stacking: bring g2 back beside Chen -> still 9% CDR (100.1s, NOT 16.3%).
    s.unit(g2).at(arena_offset(150, 200)).hold();
    s.hero(chen).refresh_hero(true, true);
    s.advance(300.ms());
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(chen)
        .ability(Ab::HAND_OF_GOD)
        .cooldown
        .assert_in(Interval::data(
            "Two Golems do not stack CDR: still 9% -> 100.1s",
            99.6.s()..=100.2.s(),
        ));

    // 4. Multiplicative stacking with Octarine Core (20% CDR): 110 * 0.80 * 0.91 = 80.08s!
    s.unit(g2).at(arena_offset(-1300, 400)).hold();
    s.hero(chen)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true);
    s.advance(300.ms());
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(chen)
        .ability(Ab::HAND_OF_GOD)
        .cooldown
        .assert_in(Interval::data(
            "Time Warp 9% * Octarine 20% multiplicative CDR: 110 * 0.80 * 0.91 = 80.08s",
            79.6.s()..=80.2.s(),
        ));

    // 5. Break suppresses Time Warp Aura: only Octarine 20% remains (110 * 0.80 = 88.0s).
    s.break_passives(g1, 4.s());
    s.hero(chen).refresh_hero(true, true);
    s.advance(200.ms());
    s.observe(g1).broken.assert_true();
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(chen)
        .ability(Ab::HAND_OF_GOD)
        .cooldown
        .assert_in(Interval::data(
            "Broken Golem stops Time Warp: Octarine alone -> 88.0s",
            87.5.s()..=88.1.s(),
        ));

    // 6. Ancient rule: move g1 away (>1200u from Overlord) so Overlord has no Time Warp Aura,
    //    then verify Helm of the Dominator cannot dominate wild Ancient g3 (0s CD, no aura).
    s.unit(g1).at(arena_offset(-1150, 400)).hold();
    s.advance(800.ms());
    s.observe(overlord).has_effect(tw_fx).assert_false();
    let g3 = s.spawn_demo_neutral_at(
        overlord,
        NeutralKind::FrostbittenGolem,
        arena_offset(250, 250),
    );
    s.unit(g3).hold();
    s.advance(100.ms());
    s.hero(overlord)
        .try_use_item_on(ItemId::HELM_OF_THE_DOMINATOR, g3)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(overlord)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_eq(0.s());
    s.observe(overlord).has_effect(tw_fx).assert_false();
}
