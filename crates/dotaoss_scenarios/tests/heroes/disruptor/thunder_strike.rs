//! Thunder Strike (Q) ranks, timelines, talents (L10L, L25L), AoE/Gleipnir, cast range,
//! dispels, Linken's/Lotus, BKB, Kaya drop, corpse-strike, and Refresher scenarios for Disruptor.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{disruptor_passive_vs_axe, fx, use_bkb};

#[test]
fn disruptor_thunder_strike_all_ranks_mana_cd_timeline_and_slow() {
    // Thunder Strike R1..R4:
    // mana: 115/120/125/130, cd: 18/15/12/9, damage: 30/60/90/120 Magical, 4 strikes every 2.0s (t=0,2,4,6s),
    // slow: -100% MS & -100 AS for 0.3s on each strike (Axe 315 MS -> 100 floor MS during 0.3s slow).
    // L10 Disruptor max_mana = 75 + floor(21 + 9*2.9)*12 = 75 + 47*12 = 639.
    // L1 Axe MR = 25% + 18*0.1% = 26.8% -> mult = 0.732 -> 30->22, 60->44, 90->66, 120->88.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[], 350);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(639);

    for (mana, cd_s, strike_dmg) in [
        (115i32, 18u64, 22i32),
        (120, 15, 44),
        (125, 12, 66),
        (130, 9, 88),
    ] {
        s.hero(disr)
            .learn(Ab::THUNDER_STRIKE, 1)
            .refresh_hero(true, true);
        s.hero(foe).dispel(true, false).set_pools(100, 100);
        s.advance(150.ms());

        let m = s.checkpoint();
        s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();

        s.observe(disr).mana.assert_in(Interval::data(
            "Thunder Strike mana remaining from 639",
            (639 - mana)..=(639 - mana + 3),
        ));
        s.observe(disr)
            .ability(Ab::THUNDER_STRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Thunder Strike rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        // t = 0.1s: 1st strike landed + 100% slow active (MS clamped to 100 floor!).
        // (Note: Ef::THUNDER_STRIKE_SLOW maps to modifier_disruptor_thunder_strike_slow instead of
        // live's modifier_disruptor_thunderstrike_slow, so verify slow directly via move_speed.)
        s.advance(100.ms());
        s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_true();
        s.observe(foe).move_speed.assert_eq(fx(100));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::THUNDER_STRIKE)
            .assert_in(Interval::data(
                "t=0 strike 1 damage",
                (strike_dmg - 1)..=(strike_dmg + 1),
            ));

        // t = 0.5s: 0.3s slow expired (MS back to 315).
        s.advance(400.ms());
        s.observe(foe).move_speed.assert_eq(fx(315));

        // t = 2.5s (after strike 2), t = 4.5s (after strike 3), t = 6.7s (after strike 4 + expiry).
        s.advance(2.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::THUNDER_STRIKE)
            .assert_in(Interval::data(
                "2 strikes cumulative",
                (strike_dmg * 2 - 2)..=(strike_dmg * 2 + 2),
            ));

        s.advance(2.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::THUNDER_STRIKE)
            .assert_in(Interval::data(
                "3 strikes cumulative",
                (strike_dmg * 3 - 2)..=(strike_dmg * 3 + 2),
            ));

        s.advance(2.2.s());
        s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::THUNDER_STRIKE)
            .assert_in(Interval::data(
                "4 strikes full duration",
                (strike_dmg * 4 - 3)..=(strike_dmg * 4 + 3),
            ));
    }
}

#[test]
fn disruptor_thunder_strike_talents_l10l_consecutive_and_l25l_ten_fast_strikes() {
    // L10L TalentSlot::of::<0>(): +15 damage per consecutive strike (R4: 120, 135, 150, 165 -> raw 570 -> ~418 on Axe).
    // L25L TalentSlot::of::<6>(): +6 strikes (10 total) & -50% interval (1.0s instead of 2.0s) -> t=0,1,...,9s!
    // Combined L10L + L25L: 120+135+...+255 = 1875 raw -> ~1369..1373 Magical on L1 Axe.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(25, &[(Ab::THUNDER_STRIKE, 4)], 350);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(disr).talent(TalentSlot::of::<0>());
    s.advance(100.ms());

    // 1. L10L only: strikes at t=0, 2, 4, 6s -> raw 120, 255, 405, 570 (~88, 187, 296, 418).
    let m1 = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data("L10L strike 1 (120 raw)", 86..=90));
    s.advance(2.0.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data("L10L strikes 1+2 (255 raw)", 184..=190));
    s.advance(4.2.s());
    s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data("L10L all 4 strikes (570 raw)", 413..=422));

    // 2. Add L25L (+6 strikes, -50% interval = 10 strikes every 1.0s):
    // t=1.5s = 2 strikes (255 raw -> 187), t=4.5s = 5 strikes (750 raw -> 549), t=9.7s = 10 strikes (1875 raw -> ~1369).
    s.hero(disr)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "L25L+L10L t=1.5s (2 strikes @ 1s interval)",
            184..=190,
        ));
    s.advance(3.0.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "L25L+L10L t=4.5s (5 strikes = 750 raw)",
            544..=555,
        ));
    s.advance(5.2.s());
    s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_false();
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "L25L+L10L all 10 strikes (1875 raw)",
            1364..=1384,
        ));
}

#[test]
fn disruptor_thunder_strike_aoe_gleipnir_and_cast_range_aether() {
    // radius = 260 (affected_by_aoe_increase = 1 -> Gleipnir +60 = 320).
    // cast_range = 800 (+225 Aether Lens -> 1025).
    let (mut s, [disr, primary, near_foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(7)
            .skills(&[(Ab::THUNDER_STRIKE, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(560)
            .level(1)
            .item(ItemId::HEART), // 210u from primary (< 260)
        Seat::dire(HeroId::PUDGE)
            .east(655)
            .level(1)
            .item(ItemId::HEART), // 305u from primary (> 260+24=284, < 320+24=344)
    ])
    .passive()
    .build();

    // Bare 260u AoE: hits near_foe (210u), misses edge_foe (305u).
    let m0 = s.checkpoint();
    s.hero(disr)
        .cast_on(Ab::THUNDER_STRIKE, primary)
        .until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m0, near_foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data("near_foe at 210u hit by 260u AoE", 84..=92));
    s.observe_damage_since(m0, edge_foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_eq(0);

    // Gleipnir (+60 -> 320u): edge_foe at 305u IS now hit!
    s.hero(primary).dispel(true, false);
    s.hero(disr).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(disr)
        .cast_on(Ab::THUNDER_STRIKE, primary)
        .until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, edge_foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "edge_foe at 305u hit by Gleipnir 320u AoE",
            84..=94,
        ));

    // Cast range 800u bare vs 1025u with Aether Lens:
    s.hero(primary).dispel(true, false).at(arena_east(960));
    s.hero(disr)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(disr)
        .cast_on(Ab::THUNDER_STRIKE, primary)
        .until_effect(primary, Ef::THUNDER_STRIKE);
    s.observe(disr).pos.assert_eq(ARENA_WEST);
}

#[test]
fn disruptor_thunder_strike_dispel_linkens_lotus_and_bkb() {
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::THUNDER_STRIKE, 4)], 350);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Thunder Strike.
    let m_link = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_false();
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_eq(0);

    // 2. Lotus Orb reflects Thunder Strike onto Disruptor.
    s.hero(disr).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(disr)
        .cast_on(Ab::THUNDER_STRIKE, foe)
        .until_effect(foe, Ef::THUNDER_STRIKE);
    s.wait_for_effect(disr, Ef::THUNDER_STRIKE, 1.s());
    s.observe(disr).has_effect(Ef::THUNDER_STRIKE).assert_true();

    // 3. Basic dispel removes Thunder Strike; BKB reduces Magical damage (~34..36) and prevents slow (MS 315).
    s.hero(disr).dispel(true, false).refresh_hero(true, true);
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::THUNDER_STRIKE).assert_false();

    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).move_speed.assert_eq(fx(315));
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "BKB 60% MR reduces R4 120 to ~34..36",
            34..=37,
        ));
}

#[test]
fn disruptor_thunder_strike_kaya_drop_mid_duration_is_dynamic() {
    // L10 Disruptor max_mana = 639 (+192 Kaya = 831). Kaya = +6% spell amp.
    // Positive control: Strike 1 with Kaya deals 93 in both engines.
    // After dropping Kaya (max_mana -> 639), Strike 2 deals 88.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::THUNDER_STRIKE, 4)], 350);
    s.hero(disr).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(831);

    let m1 = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "Control: Strike 1 with Kaya (+6% -> 93)",
            92..=95,
        ));

    // Drop Kaya before strike 2 (at t=2.0s), confirm max_mana drops to 639, check strike 2 damage!
    // Wait out the cast backswing first: a drop ordered inside it lands a few ticks late on live, which the
    // oracle's 1-tick drop-order check reports as a raw read (`partial` in 3 of 6 runs).
    s.advance(500.ms());
    s.hero(disr)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(300.ms());
    s.observe(disr).max_mana.assert_eq(639);
    let m2 = s.checkpoint();
    s.advance(1.9.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "Strike 2 after dropping Kaya (live 88)",
            86..=90,
        ));
}

#[test]
fn disruptor_thunder_strike_continues_striking_corpse_on_target_death() {
    // Positive control: Strike 1 hits bystander at 100u from primary (88 in both engines).
    // Kill primary before Strike 2: live keeps striking at corpse position (88) vs dotaoss skips dead unit (0).
    let (mut s, [disr, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(10)
            .skills(&[(Ab::THUNDER_STRIKE, 4)]),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(350).level(1),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(disr)
        .cast_on(Ab::THUNDER_STRIKE, victim)
        .until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, bystander)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data("Control: strike 1 hits bystander", 86..=90));

    s.set_hp(victim, 10);
    s.hit(disr, victim, 500, DamageKind::Pure);
    s.wait_death(victim);
    let m2 = s.checkpoint();
    s.advance(2.3.s());
    s.observe_damage_since(m2, bystander)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "Strike 2 still hits bystander at corpse location after primary dies",
            86..=90,
        ));
}

#[test]
fn disruptor_thunder_strike_refresher_recast_refreshes_not_stacks() {
    // Refresher double-cast of Thunder Strike on same target refreshes duration rather than stacking a 2nd instance.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::THUNDER_STRIKE, 4)], 350);
    s.hero(disr).item("item_refresher");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(500.ms());
    s.hero(disr)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::THUNDER_STRIKE, foe)
        .until_cast();
    s.advance(150.ms());
    let m_after = s.checkpoint();
    // Over next 2.3s: 1 strike (~88) because recast refreshed rather than stacking 2 periodic timers!
    s.advance(2.3.s());
    s.observe_damage_since(m_after, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(Interval::data(
            "Refresher recast fires 1 periodic strike (~88)",
            85..=91,
        ));
}

#[test]
#[ignore = "pv3 RED: a Thunder Strike cast again on its victim starts over with a strike of its own, where live Dota 7029 only makes it last longer: 0.2 s after the second cast live has dealt 88, dotaoss 176"]
fn disruptor_thunder_strike_cast_again_on_its_victim_keeps_its_beat() {
    // R4: 120 Magical on L1 Axe, at once and every 2 s.
    let (mut s, [disr, foe]) = disruptor_passive_vs_axe(10, &[(Ab::THUNDER_STRIKE, 4)], 350);
    s.hero(disr).item("item_refresher");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(disr).cast_on(Ab::THUNDER_STRIKE, foe).until_cast();
    s.advance(500.ms());
    let one = || Interval::data("120 past Axe's 26.75% MR", 87..=89);
    // Control: the first strike comes with the first cast.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(one());
    s.hero(disr)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::THUNDER_STRIKE, foe)
        .until_cast();
    s.advance(200.ms());
    // Control: the second cast went off.
    s.observe(disr)
        .ability(Ab::THUNDER_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "R4 9 s cooldown, begun again 0.2 s ago",
            8.6.s()..=8.9.s(),
        ));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::THUNDER_STRIKE)
        .assert_in(one());
}
