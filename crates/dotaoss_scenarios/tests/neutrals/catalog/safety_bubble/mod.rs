//! Dota 7.42a (`build 7029`) parity tests for Safety Bubble (`item_safety_bubble`, T2 artifact).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

mod legacy_non_vscript;

#[test]
fn safety_bubble_barrier_all_types_recharge_timer_reset_self_damage_controls_death_and_manta() {
    // Safety Bubble (T2 artifact, `shield = 125`, `restore_time = 8s`):
    // - All-damage barrier absorbing Physical, Magical, and Pure enemy damage.
    // - Recharges to full 125 after 8.0s without taking enemy damage (even after breaking to 0).
    // - Any enemy damage — including damage fully absorbed by the barrier — resets the 8s timer.
    // - Self-damage (Abaddon Mist Coil L1 = 38 Pure) bypasses Safety Bubble and does NOT reset
    //   the 8s timer.
    // - Persists through Mute, Break, and hero death/respawn.
    // - Manta illusions inherit the 125 barrier (absorbing post-amplification 300% damage).
    let (mut s, [abaddon, bane, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .item(ItemId::MANTA)
            .skills(&[(Ab::MIST_COIL, 1)])
            .neutral(
                2,
                "item_safety_bubble",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::BANE)
            .level(1)
            .east(350)
            .skills(&[(Ab::BRAIN_SAP, 1)]), // L1 Brain Sap = exact 90 Pure!
        Seat::dire(HeroId::LION)
            .level(1)
            .east(480)
            .skills(&[(Ab::EARTH_SPIKE, 1)]), // L1 Earth Spike = 95 Magical (~61 after 35.3% MR)!
    ])
    .passive()
    .build();

    // 1. All-damage barrier (Magical + Physical both soaked cleanly):
    //    Lion Earth Spike L1 (~65 Magical) + 1 Lion auto-attack (~42..47 Physical) = ~107..112 < 125 -> 0 dmg!
    let m_mix = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, abaddon).until_cast();
    s.advance(1600.ms()); // Past 1.1s Earth Spike stun.
    s.hero(lion).attack(abaddon).until_launched().stop().hold();
    s.advance(700.ms()); // Wait for projectile impact (until_hit waits for damage_taken > 0).
    s.observe_damage_since(m_mix, abaddon).total().assert_eq(0);

    // 2. Exact 125 capacity check with Pure damage (Bane L1 Brain Sap = 90 Pure):
    //    Wait 8.5s for full recharge -> 1st Brain Sap (90 Pure) = 0 dmg (35 shield left);
    //    refresh Bane -> 2nd Brain Sap (90 Pure) = exact 55 dmg (broken to 0)!
    s.advance(8500.ms());
    s.hero(bane).refresh_hero(true, true);
    let m_cap1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_cap1, abaddon).total().assert_eq(0);

    s.hero(bane).refresh_hero(true, true);
    let m_cap2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_cap2, abaddon)
        .total()
        .assert_eq(55);

    // 3. Broken-to-0 timeline (3+ beats):
    //    - At +4.0s (still broken): Brain Sap (90 Pure) deals full 90 AND resets 8s clock!
    //    - At +5.0s (9s since break, only 5s since last hit -> STILL broken!): Brain Sap deals 90!
    //    - At +8.5s (no enemy damage > 8s -> recharged to full 125!): Brain Sap deals 0!
    s.advance(4.s());
    s.hero(bane).refresh_hero(true, true);
    s.set_hp(abaddon, 600);
    let m_b1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_b1, abaddon).total().assert_eq(90);

    s.advance(5.s());
    s.hero(bane).refresh_hero(true, true);
    s.set_hp(abaddon, 600);
    let m_b2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_b2, abaddon).total().assert_eq(90);

    s.advance(8500.ms());
    s.hero(bane).refresh_hero(true, true);
    s.set_hp(abaddon, 600);
    let m_b3 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_b3, abaddon).total().assert_eq(0);

    // 4. Fully-absorbed hit ALSO resets the 8.0s timer:
    //    Wait 8.5s (full 125) -> 1st Lion Earth Spike L1 (95 * 0.647 = ~61.5 Magical -> 0 dmg, ~63.5 left)
    //    -> wait 5.0s -> 2nd Lion Earth Spike L1 (~61.5 Magical -> 0 dmg, ~2.0 left, RESETS 8s clock!)
    //    -> wait 5.0s (10s since 1st hit, ONLY 5s since 2nd absorbed hit) -> Brain Sap L1 (90 Pure)
    //    breaks remaining ~2.0 shield -> ~88 dmg (NOT 0)!
    s.advance(8500.ms());
    s.hero(lion).refresh_hero(true, true);
    let m_r0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, abaddon).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_r0, abaddon).total().assert_eq(0);

    s.advance(5.s());
    s.hero(lion).refresh_hero(true, true);
    let m_r1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, abaddon).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_r1, abaddon).total().assert_eq(0);

    s.advance(5.s());
    s.hero(bane).refresh_hero(true, true);
    let m_r2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_r2, abaddon)
        .total()
        .assert_in(Interval::data(
            "Brain Sap (90 Pure) 5s after absorbed Earth Spike breaks remaining ~2 shield -> 87..89",
            86..=90,
        ));

    // 5. Self-damage (Abaddon Mist Coil L1 = 38 Pure) bypasses Safety Bubble AND does NOT reset
    //    the 8.0s recharge timer!
    s.advance(8500.ms()); // Recharged to full 125.
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast(); // 35 left, 8s clock starts.
    s.advance(4.s());
    s.set_hp(abaddon, 600);
    let m_self0 = s.checkpoint();
    s.hero(abaddon).cast_on(Ab::MIST_COIL, bane).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_self0, abaddon)
        .total()
        .assert_eq(38);
    // Wait 4.5s more (8.5s since Bane Brain Sap, only 4.5s since self-damage) -> recharged to 125!
    s.advance(4500.ms());
    s.hero(bane).refresh_hero(true, true);
    let m_self1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_self1, abaddon)
        .total()
        .assert_eq(0);

    // 6. Mute & Break: Safety Bubble still absorbs enemy damage!
    s.advance(8500.ms());
    s.hero(bane).refresh_hero(true, true);
    s.hero(abaddon).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    let m_mb = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_mb, abaddon).total().assert_eq(0);

    // 7. Manta illusion inherits 125 barrier (takes 300% incoming damage, does NOT inherit Mystical MR!):
    //    Point-target Lion Earth Spike L1 (100 Magical) onto ill1 at east(0):
    //    Illusion base 25% MR -> 100 * 0.75 * 3 = 225 -> minus 125 Safety Bubble = 100 dmg!
    s.advance(2500.ms());
    s.hero(lion).refresh_hero(true, true);
    s.hero(abaddon).use_item(ItemId::MANTA);
    s.advance(200.ms());
    let ill1 = s.illusion(abaddon, 0);
    let ill2 = s.illusion(abaddon, 1);
    s.hero(abaddon).destroy(ill2);
    s.unit(ill1).stop();
    s.hero(abaddon).at(arena_east(900)); // Move real Abaddon behind Lion so Earth Spike only hits ill1!
    s.unit(ill1).at(arena_east(0));
    let m_ill = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(0))
        .until_cast();
    s.advance(1100.ms()); // Earth Spike travels 480u (~0.3s) and deals damage on landing (+0.5s air)!
    s.observe_damage_since(m_ill, ill1)
        .total()
        .assert_in(Interval::data(
            "Manta illusion takes 100*0.75*3=225 Magic minus 125 Safety Bubble = 98..102",
            98..=102,
        ));
    s.hero(abaddon).destroy(ill1);
    s.hero(abaddon).at(arena_east(0));

    // 8. Death & respawn: shield has 35 left from Step 6 (only ~3s elapsed), so 1 Brain Sap (90 Pure)
    //    breaks the remaining 35 shield and deals 55 > 20 HP, killing Abaddon cleanly! Wait respawn,
    //    move to clear fountain invulnerability, wait 8.5s -> 125 barrier is restored!
    s.hero(bane).refresh_hero(true, true);
    s.set_hp(abaddon, 20);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(200.ms());
    s.observe(abaddon).alive.assert_false();
    s.advance(15.s());
    s.observe(abaddon).alive.assert_true();
    s.hero(abaddon).at(arena_east(0));
    s.hero(abaddon).move_to(arena_east(40)); // Clear fountain respawn invulnerability!
    s.advance(500.ms());
    s.hero(abaddon).at(arena_east(0)).stop().hold();
    s.advance(8500.ms());
    s.hero(bane).refresh_hero(true, true);
    let m_resp = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_resp, abaddon).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Safety Bubble does not reset its 8s recharge timer when absorbing enemy lane creep damage (live: leaked damage=55..69; dotaoss: 0)"]
fn safety_bubble_lane_creep_damage_absorbs_and_resets_eight_second_timer() {
    // Live Dota 7029: enemy lane creep attacks are absorbed by Safety Bubble AND reset its 8.0s
    // recharge timer, just like enemy hero damage.
    // Control: lane creep hit is fully absorbed (0 HP damage); waiting 8.5s with no hits refills
    // the 125 barrier completely.
    let (mut s, [abaddon, bane]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .item(ItemId::HEART)
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::BANE)
            .level(1)
            .east(350)
            .learn(Ab::BRAIN_SAP, 1),
    ])
    .passive()
    .build();

    // Hit with Brain Sap (90 Pure -> 35 shield left), wait 5.0s, let a Dire melee creep hit once
    // (absorbed by remaining 35 shield -> resets 8s timer!), wait 5.0s (10s since Brain Sap, only
    // 5s since creep hit -> NOT recharged!), then Brain Sap breaks residual ~15..35 shield and leaks ~56 HP!
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(5.0.s());
    let creep = s.spawn_demo_melee_creep(abaddon, dotaoss_proto::Team::Dire, arena_east(110));
    let m_cr = s.checkpoint();
    s.unit(creep).attack(abaddon).until_launched().hold();
    s.advance(400.ms());
    s.observe_damage_since(m_cr, abaddon).total().assert_eq(0);
    s.hero(abaddon).destroy(creep);

    s.advance(5.0.s());
    s.hero(bane).refresh_hero(true, true);
    let m_after_cr = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_after_cr, abaddon)
        .total()
        .assert_in(Interval::data(
            "Creep hit reset 8s timer -> Brain Sap leaks ~56..85 HP (dotaoss 0)",
            50..=90,
        ));
}

#[test]
fn safety_bubble_hp_removal_does_not_reset_eight_second_timer() {
    // Live Dota 7029: HP-removal damage (Necrophos Heartstopper Aura) bypasses Safety Bubble
    // without depleting it and does NOT reset its 8.0s recharge timer.
    // Control: Heartstopper Aura actively drains Abaddon's HP throughout the 8.5s window.
    let (mut s, [abaddon, bane, _necro]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::BANE)
            .level(1)
            .east(350)
            .learn(Ab::BRAIN_SAP, 1),
        Seat::dire(HeroId::NECROPHOS)
            .level(10)
            .east(-220)
            .learn(Ab::HEARTSTOPPER_AURA, 4),
    ])
    .passive()
    .build();

    // Deplete 90 of 125 shield with Brain Sap (35 left), then stand inside Heartstopper Aura for 8.5s.
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    let hp_before_hs = s.observe(abaddon).hp;
    s.advance(8.5.s());
    // Control: Heartstopper Aura lowered HP via HP-removal during the 8.5s window.
    (s.observe(abaddon).hp - hp_before_hs).assert_in(Interval::data(
        "Control: Heartstopper Aura HP-removal lowered HP over 8.5s",
        -250..=-40,
    ));

    // Subject: Safety Bubble still recharged to full 125 despite Heartstopper Aura -> Brain Sap deals 0!
    s.hero(bane).refresh_hero(true, true);
    let m_hp = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_hp, abaddon)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Dying with a depleted Safety Bubble deletes its state so respawning refills the 125 barrier immediately before 8s (live: Brain Sap dmg=90; dotaoss: 0)"]
fn safety_bubble_does_not_recharge_early_upon_respawn() {
    // Live Dota 7029: dying with a depleted (0) Safety Bubble and respawning before 8.0s have
    // elapsed does NOT reset/refill the barrier early — Bane's 90 Pure Brain Sap immediately after
    // respawn deals full 90 HP damage (whereas waiting 8.5s refills the 125 barrier and absorbs it).
    let (mut s, [abaddon, bane]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::BANE)
            .level(1)
            .east(350)
            .learn(Ab::BRAIN_SAP, 1),
    ])
    .passive()
    .build();

    // Break Safety Bubble completely and kill Abaddon (2x 90 Pure = 180 > 125 + 20 HP).
    s.set_hp(abaddon, 20);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(200.ms());
    s.observe(abaddon).alive.assert_false();

    // Immediately respawn Abaddon (do NOT wait 8s!), clear fountain invulnerability via a tiny
    // move step, move back to Bane, and hit with 90 Pure -> takes full 90 HP (barrier still empty!).
    s.hero(abaddon).respawn();
    s.advance(200.ms());
    s.hero(abaddon).at(arena_east(0)).move_to(arena_east(40));
    s.advance(300.ms());
    s.hero(abaddon).hold();
    s.advance(100.ms());
    s.hero(bane).refresh_hero(true, true);
    let m_resp = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_resp, abaddon)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(90);

    // Control: after waiting 8.5s undisturbed, Safety Bubble refills to 125 and absorbs 90 Pure.
    s.advance(8.5.s());
    s.hero(bane).refresh_hero(true, true);
    let m_refill = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_refill, abaddon)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(0);
}
