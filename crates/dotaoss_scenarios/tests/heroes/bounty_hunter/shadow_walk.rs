//! Shadow Walk (`bounty_hunter_wind_walk`) and Aghanim's Shard Friendly Shadow
//! (`bounty_hunter_wind_walk_ally`) tests for Bounty Hunter.

use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_offset};

use super::fx;

#[test]
fn shadow_walk_ranks_fade_ms_phased_undispellable_invis_break_stun_and_bkb() {
    // Shadow Walk: mana 50, CD 18/17/16/15s, duration 20/25/30/35s, fade_time 1.0/0.75/0.5/0.25s,
    // bonus_move_speed_pct 9/12/15/18%, stun_duration 0.9/1.1/1.3/1.5s, phased, undispellable.
    // BH base MS = 325: R1 (+9%) = 354.25, R4 (+18%) = 383.5.
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(10)
            .learn(Ab::SHADOW_WALK, 1),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(bh).move_speed.assert_eq(fx(325));

    // R1: CD 18s, fade 1.0s (not invisible at 0.5s, invisible + phased + 354.25 MS at 1.2s).
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.observe(bh)
        .ability(Ab::SHADOW_WALK)
        .cooldown
        .assert_in(Interval::data("R1 Shadow Walk CD 18s", 17.5.s()..=18.0.s()));
    s.advance(500.ms());
    s.observe(bh).invisible.assert_false();
    s.advance(700.ms());
    s.observe(bh).invisible.assert_true();
    s.observe(bh).phased.assert_true();
    s.observe(bh).move_speed.assert_in(Interval::data(
        "R1 Shadow Walk +9% MS = 354.25",
        Fixed::from_ratio(353, 1)..=Fixed::from_ratio(356, 1),
    ));

    // Undispellable (survives Basic and Strong dispel).
    s.dispel(bh, false, true);
    s.dispel(bh, true, true);
    s.observe(bh).invisible.assert_true();

    // Attacking out of R1 Shadow Walk breaks invis and stuns foe for 0.9s (stunned at 0.5s, free at 1.1s).
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(bh).invisible.assert_false();
    s.observe(foe).stunned.assert_true();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();

    // R4: CD 15s, fade 0.25s, MS +18% = 383.5, stun 1.5s (stunned at 1.1s, free at 1.7s).
    s.hero(bh)
        .learn(Ab::SHADOW_WALK, 3)
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_WALK)
        .until_cast();
    s.observe(bh)
        .ability(Ab::SHADOW_WALK)
        .cooldown
        .assert_in(Interval::data("R4 Shadow Walk CD 15s", 14.5.s()..=15.0.s()));
    s.advance(400.ms());
    s.observe(bh).invisible.assert_true();
    s.observe(bh).move_speed.assert_in(Interval::data(
        "R4 Shadow Walk +18% MS = 383.5",
        Fixed::from_ratio(382, 1)..=Fixed::from_ratio(385, 1),
    ));
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(foe).stunned.assert_true();
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_true();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();

    // Invis-break stun does NOT pierce BKB.
    s.hero(bh)
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_WALK)
        .until_cast();
    s.advance(400.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(bh).invisible.assert_false();
    s.observe(foe).stunned.assert_false();
}

#[test]
fn shadow_walk_l15r_damage_reduction_ignore_channel_tp_and_spell_invis_rules() {
    // 1. L15R TalentSlot::of::<3>(): 20% incoming damage reduction while Shadow Walk invisible.
    //    L15 BH MR = 25% + 0.75 * (20 + 14*1.9) * 0.1% = 28.495% -> keep 0.71505.
    //    Visible Dagon R1 (400 raw): 400 * 0.71505 = 286.
    //    Invis L15R (-20%): 286 * 0.80 = 229!
    // 2. Casting Track does NOT break Shadow Walk invis; casting Shuriken Toss DOES break invis.
    // 3. Casting Shadow Walk while channeling TP Scroll does NOT cancel TP Scroll (`IGNORE_CHANNEL`).
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .skills(&[(Ab::SHURIKEN_TOSS, 1), (Ab::SHADOW_WALK, 4), (Ab::TRACK, 1)])
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_dagon", "item_gem"]),
    ])
    .passive()
    .build();
    s.hero(bh)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Control: visible Dagon = 277.
    let m0 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", bh).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, bh)
        .by_item("item_dagon")
        .assert_in(Interval::data("Visible L15 BH Dagon dmg = 277", 274..=280));

    // Under Shadow Walk (faded) with L15R: -20% incoming damage -> 222! (Gem lets foe target BH.)
    s.hero(foe).refresh_hero(true, true);
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(400.ms());
    s.observe(bh)
        .has_effect(Ef::BOUNTY_HUNTER_WIND_WALK)
        .assert_true();
    let m1 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", bh).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, bh)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Shadow Walk + L15R (-20%) Dagon dmg = 222",
            218..=226,
        ));

    // Move Gem-carrying foe outside 900u True Sight radius so BH's invisible status is clear.
    s.hero(foe).at(arena_offset(1300, 0)).hold();
    s.advance(300.ms());
    s.observe(bh).invisible.assert_true();

    // 2. Track (1000u range -> move foe to 1000u or cast from 400u? Use second enemy or move to 950u!)
    // Move foe to 950u (> 900u Gem True Sight, <= 1000u Track range) for Track, then 350u for Shuriken!
    s.hero(foe).at(arena_offset(950, 0)).hold();
    s.advance(200.ms());
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    s.observe(bh).invisible.assert_true();
    s.hero(foe).at(arena_offset(350, 0)).hold();
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh)
        .has_effect(Ef::BOUNTY_HUNTER_WIND_WALK)
        .assert_false();

    // 3. Shadow Walk during TP Scroll channel does NOT cancel TP Scroll!
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh)
        .use_item_on("item_tpscroll", fountain(Team::Radiant));
    s.advance(300.ms());
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(3.5.s());
    s.observe(bh).pos.assert_within(
        fountain(Team::Radiant),
        Interval::data(
            "Shadow Walk did not cancel TP Scroll to Radiant fountain",
            fx(0)..=fx(400),
        ),
    );
}

#[test]
fn shard_friendly_shadow_cd_scaling_ally_invis_stun_self_enemy_reject_and_unlearned() {
    // Shard:
    // - Shadow Walk CD reduced by 5s (18/17/16/15 -> 13/12/11/10s; check live Dota charges/CD!).
    // - Friendly Shadow (`bounty_hunter_wind_walk_ally`): CD scales with Shadow Walk rank (13/12/11/10s),
    //   refuses caster self-cast and enemy targets, grants NO invis when Shadow Walk is level 0,
    //   preserves BH's own Shadow Walk invis, fades ally in 0.5s, and lets ally stun on invis-break!
    let (mut s, [bh, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).level(12).shard(),
        Seat::rad(HeroId::SVEN).offset(200, 0),
        Seat::dire(HeroId::SVEN).east(350).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Unlearned Shadow Walk: Friendly Shadow casts cleanly but grants NO invisibility.
    s.observe(bh).ability(Ab::SHADOW_WALK).level.assert_eq(0);
    s.observe(bh)
        .ability(Ab::FRIENDLY_SHADOW)
        .level
        .assert_eq(1);
    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    s.advance(800.ms());
    s.observe(ally).invisible.assert_false();

    // 2. Friendly Shadow CD scales with Shadow Walk rank (R1=13s, R2=12s, R3=11s, R4=10s).
    for (rank, exp_cd) in [
        (1, 12.5.s()..=13.1.s()),
        (2, 11.5.s()..=12.1.s()),
        (3, 10.5.s()..=11.1.s()),
        (4, 9.5.s()..=10.1.s()),
    ] {
        s.hero(bh)
            .learn(Ab::SHADOW_WALK, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
        s.observe(bh)
            .ability(Ab::FRIENDLY_SHADOW)
            .cooldown
            .assert_in(Interval::data(
                &format!("R{rank} Friendly Shadow CD"),
                exp_cd,
            ));
    }

    // 3. Self-cast and enemy target are rejected; BH's own Shadow Walk CD is 10s at R4 with Shard.
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh)
        .try_cast_on(Ab::FRIENDLY_SHADOW, bh)
        .allow_rejected();
    s.hero(bh)
        .try_cast_on(Ab::FRIENDLY_SHADOW, foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(bh)
        .ability(Ab::FRIENDLY_SHADOW)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(foe)
        .has_effect(Ef::BOUNTY_HUNTER_WIND_WALK)
        .assert_false();

    // 4. BH Shadow Walk CD with Shard (10s at R4), Friendly Shadow preserves BH invis,
    //    ally fades in 0.5s, and ally's attack out of invis stuns foe!
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.observe(bh)
        .ability(Ab::SHADOW_WALK)
        .cooldown
        .assert_in(Interval::data(
            "R4 Shard Shadow Walk CD 10s",
            9.5.s()..=10.1.s(),
        ));
    s.advance(400.ms());
    s.observe(bh).invisible.assert_true();
    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    s.observe(bh).invisible.assert_true();
    s.advance(600.ms());
    s.observe(ally).invisible.assert_true();

    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe(ally).invisible.assert_false();
    s.observe(foe).stunned.assert_true();
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(bh).at(ARENA_WEST).hold();
}

#[test]
fn shadow_walk_shard_charges_and_ally_l15r_reduction_probe() {
    // Probe live Dota 7029 on:
    // 1. Does Shard grant 2 charges on Shadow Walk (`AbilityChargeRestoreTime: 15/14/13/12` in KV)?
    //    Cast Shadow Walk, break invis with attack, immediately cast Shadow Walk again!
    // 2. Does Friendly Shadow give ally BH's L15R 20% damage reduction while ally is invisible?
    let (mut s, [bh, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .learn(Ab::SHADOW_WALK, 4)
            .shard(),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(180, 0)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(320)
            .items(["item_dagon", "item_gem", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(bh)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Cast Shadow Walk with Shard -> check if CD is 0 (2 charges) or 10s (no charges).
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.observe(bh)
        .ability(Ab::SHADOW_WALK)
        .cooldown
        .assert_in(Interval::data(
            "R4 Shard Shadow Walk CD (10s vs 0s if charges)",
            9.5.s()..=10.1.s(),
        ));

    // 2. Friendly Shadow on L1 Sven ally (292 visible Dagon vs 234 with 20% reduction):
    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::BOUNTY_HUNTER_WIND_WALK)
        .assert_true();
    let m_ally = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ally, ally)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Friendly Shadow ally Dagon with BH L15R (234 if inherited)",
            230..=238,
        ));
}

#[test]
#[ignore = "pv3 RED: Shadow Walk grants +9% MS (354.25) and L15R -20% damage reduction (222 Dagon) immediately during fade in live Dota 7029, whereas dotaoss delays both until fade finishes (325 MS, 277 Dagon)"]
fn shadow_walk_applies_ms_and_l15r_reduction_during_fade() {
    // Live Dota 7029: during R1 Shadow Walk's 1.0s fade time (at t=0.5s, while `invisible == false`),
    // BH already has +9% move speed (354.25) and L15R -20% damage reduction (222 Dagon vs 277).
    // dotaoss (`bounty_hunter.rs:331-336`) applies StatDelta::ZERO during fade (325 MS, 277 Dagon).
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .learn(Ab::SHADOW_WALK, 1)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_dagon", "item_gem"]),
    ])
    .passive()
    .build();
    s.hero(bh)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.advance(100.ms());

    // In-test control passing in both engines: before Shadow Walk, MS=325 and Dagon=277.
    s.observe(bh).move_speed.assert_eq(fx(325));
    let m_ctrl = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", bh).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, bh)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control before Shadow Walk: Dagon = 277",
            277..=277,
        ));

    // Cast R1 Shadow Walk (1.0s fade) and check at 0.5s (still fading, `invisible == false`).
    s.hero(foe).refresh_hero(true, true);
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(500.ms());
    s.observe(bh).invisible.assert_false();
    // Live Dota 7029 applies +9% MS (354.25) and -20% damage reduction (222) during fade!
    s.observe(bh).move_speed.assert_in(Interval::data(
        "Mid-fade R1 Shadow Walk +9% MS = 354.25",
        Fixed::from_ratio(1417, 4)..=Fixed::from_ratio(1417, 4),
    ));
    let m_fade = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", bh).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_fade, bh)
        .by_item("item_dagon")
        .assert_in(Interval::data("Mid-fade L15R -20% Dagon = 222", 222..=222));
}

#[test]
#[ignore = "pv3 RED: a missed attack (Tinker Laser blind) does not consume Shadow Walk in live Dota 7029 (BH stays invisible and the next landed hit stuns), whereas dotaoss consumes it at attack launch (actions.rs consume_wind_walk_on_attack: visible, no stun)"]
fn shadow_walk_survives_blinded_missed_attack_and_next_hit_stuns() {
    // R4 Shadow Walk (0.25s fade, 1.5s stun on the attack that breaks it) under R4 Tinker Laser
    // (4.5s 100% blind): the blinded swing misses; once the blind ends, the next swing lands.
    let (mut s, [bh, tinker]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(10)
            .skills(&[(Ab::SHADOW_WALK, 4)]),
        Seat::dire(HeroId::TINKER)
            .level(6)
            .east(120)
            .learn(Ab::LASER, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, bh).until_cast();
    s.advance(100.ms());
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(400.ms());
    // In-test control passing in both engines: faded into Shadow Walk.
    s.observe(bh).invisible.assert_true();

    let m_miss = s.checkpoint();
    s.hero(bh).attack(tinker);
    s.advance(1.0.s());
    s.hero(bh).stop();
    // In-test control passing in both engines: the blinded swing misses.
    s.observe_damage_since(m_miss, tinker).assert_eq(0);
    s.observe(tinker).stunned.assert_false();
    // Live Dota 7029: the miss leaves Shadow Walk in place.
    s.observe(bh).invisible.assert_true();

    // After the blind, the next landed swing is the one that breaks Shadow Walk: it stuns.
    s.advance(3.5.s());
    s.hero(bh).attack(tinker).until_hit_on(tinker);
    s.hero(bh).stop();
    s.observe(tinker).stunned.assert_true();
}
