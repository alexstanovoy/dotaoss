//! Earthbind (Q), Poof (W), and Ransack (E) tests for Meepo.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{MEEPO_CLONE_KEY, fx, meepo_vs};

#[test]
fn meepo_earthbind_rank_sweep_flight_l10l_dispel_sr_bkb_and_aoe() {
    // Earthbind (Q): mana 70/80/90/100, CD 16/14/12/10s (-1.5s L10L `TalentSlot::of::<0>()` = 8.5s at R4),
    // range 750/900/1050/1200, cast point 0.3s, speed 1200 u/s, radius 220 (+60 Gleipnir = 280),
    // duration 2.0s (S&Y 16% SR -> 1.68s), Basic-dispellable (Lotus), dormant under BKB.
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(12)
            .skills(&[(Ab::EARTHBIND, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(600)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // Rank sweep R1..R4: mana 70/80/90/100, CD 16/14/12/10s.
    for (rank, mana_cost, cd_ms) in [
        (1u8, 70, 16_000u64),
        (2, 80, 14_000),
        (3, 90, 12_000),
        (4, 100, 10_000),
    ] {
        if rank > 1 {
            s.hero(meepo).learn(Ab::EARTHBIND, 1);
        }
        s.hero(meepo).refresh_hero(true, true);
        s.set_mana(meepo, 400);
        s.hero(meepo)
            .cast_on(Ab::EARTHBIND, arena_east(600))
            .until_cast();
        s.observe(meepo).mana.assert_in(Interval::data(
            "Earthbind mana cost 70/80/90/100",
            (400 - mana_cost - 2)..=(400 - mana_cost + 5),
        ));
        s.observe(meepo)
            .ability(Ab::EARTHBIND)
            .cooldown
            .assert_in(Interval::data(
                "Earthbind CD 16/14/12/10s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        if rank == 1 {
            // Flight timeline at 600u / 1200 u/s = 0.5s: in-flight at 0.2s (not rooted),
            // landed at 0.65s (rooted), still rooted at 2.1s (+1.6s into 2.0s root), gone at 2.75s!
            s.advance(200.ms());
            s.observe(foe).has_effect(Ef::EARTHBIND).assert_false();
            s.advance(450.ms());
            s.observe(foe).has_effect(Ef::EARTHBIND).assert_true();
            s.observe(foe).rooted.assert_true();
            s.advance(1.45.s());
            s.observe(foe).rooted.assert_true();
            s.advance(700.ms());
            s.observe(foe).has_effect(Ef::EARTHBIND).assert_false();
            s.observe(foe).rooted.assert_false();
        } else {
            s.advance(2.8.s());
        }
    }

    // L10L (`TalentSlot::of::<0>()` -1.5s CD -> 8.5s at R4) + Basic dispel via Lotus Orb!
    s.hero(meepo)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(600))
        .until_cast();
    s.observe(meepo)
        .ability(Ab::EARTHBIND)
        .cooldown
        .assert_in(Interval::data("R4 + L10L CD = 8.5s", 8250.ms()..=8550.ms()));
    s.wait_effect(foe, Ef::EARTHBIND);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::EARTHBIND).assert_false();
    s.observe(foe).rooted.assert_false();

    // Status Resistance (S&Y 16% -> 2.0 * 0.84 = 1.68s): rooted at +1.4s, expired at +1.85s!
    s.hero(foe).item("item_sange_and_yasha");
    s.hero(meepo).refresh_hero(true, true);
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(600))
        .until_effect(foe, Ef::EARTHBIND);
    s.advance(1.4.s());
    s.observe(foe).rooted.assert_true();
    s.advance(500.ms());
    s.observe(foe).rooted.assert_false();

    // AoE bonus: radius 220 (+60 Gleipnir = 280). Aim at east(600), foe at east(850) (250u away):
    // missed without Gleipnir, rooted WITH Gleipnir!
    s.hero(foe).at(arena_east(850)).hold();
    s.hero(meepo).refresh_hero(true, true);
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(600))
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::EARTHBIND).assert_false();

    s.hero(meepo).item("item_gungir").refresh_hero(true, true);
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(600))
        .until_effect(foe, Ef::EARTHBIND);
    s.observe(foe).rooted.assert_true();
}

#[test]
fn meepo_earthbind_l20r_true_strike_and_bkb_dormant_root() {
    // 1. L20R (`TalentSlot::of::<5>()`): attacks on Earthbound target gain True Strike (hits Windrun 100% evasion!).
    //    Control (before L20R): 0 attack damage during Windrun; after L20R: attacks connect!
    // 2. BKB: Earthbind cast while foe has 1s of BKB remaining is dormant during BKB (not rooted)
    //    and roots foe once BKB ends!
    let (mut s, [meepo, wr]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(20)
            .skills(&[(Ab::EARTHBIND, 4)])
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::dire(HeroId::WINDRUNNER)
            .level(7)
            .east(120)
            .skills(&[(Ab::WINDRUN, 4)])
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control without L20R: Windrun (100% evasion) -> 0 attack damage while Earthbound!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(120))
        .until_effect(wr, Ef::EARTHBIND);
    let m_ctrl = s.checkpoint();
    s.hero(meepo).attack(wr);
    s.advance(1.5.s());
    s.hero(meepo).stop();
    s.observe_damage_since(m_ctrl, wr).by_attack().assert_eq(0);

    // With L20R (`TalentSlot::of::<5>()`): Earthbound Windranger is hit cleanly through Windrun!
    s.advance(4.s());
    s.hero(meepo)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(120))
        .until_effect(wr, Ef::EARTHBIND);
    let m_ts = s.checkpoint();
    s.hero(meepo).attack(wr).until_hit_on(wr);
    s.hero(meepo).stop();
    s.observe_damage_since(m_ts, wr)
        .by_attack()
        .assert_in(Interval::data("one attack of Meepo on Windranger", 72..=80));

    // Dormant Earthbind under BKB: BKB lasts 9.0s -> cast Earthbind at t=8.0s (lands ~8.1s):
    // at t=8.5s BKB still active (not rooted); at t=9.4s BKB expired -> rooted!
    s.advance(2.5.s());
    s.hero(meepo).refresh_hero(true, true);
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    s.hero(meepo)
        .cast_on(Ab::EARTHBIND, arena_east(120))
        .until_cast();
    s.advance(500.ms());
    s.observe(wr).rooted.assert_false();
    s.advance(1.0.s());
    s.observe(wr).rooted.assert_true();
}

#[test]
fn meepo_poof_rank_sweep_double_hit_l15l_l25l_kaya_bkb_cancel_root_and_aoe() {
    // Poof (W): mana 80, CD 12/10/8/6s, cast point 1.5s (-0.75s L25L `TalentSlot::of::<6>()` = 0.75s),
    // radius 400 (+60 Gleipnir = 460), damage 50/80/110/140 (+40 L15L `TalentSlot::of::<2>()` = 180) Magical.
    // Self-poof hits target inside 400u TWICE (departure + arrival = 2 * dmg * 0.73 on L1 Sven):
    //   R1: 100 * 0.73 = 73.0
    //   R2: 160 * 0.73 = 116.8
    //   R3: 220 * 0.73 = 160.6
    //   R4: 280 * 0.73 = 204.4
    //   R4 + L15L: 360 * 0.73 = 262.8
    //   R4 + L15L + Kaya (+6%): 360 * 0.7738 = 278.57
    //   R4 + L15L + Kaya vs BKB (0.30952): 360 * 0.30952 = 111.43
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO).level(25).skills(&[(Ab::POOF, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Cast cancel mid-1.5s windup: 0 mana spent, 0 CD, 0 damage!
    s.set_mana(meepo, 400);
    let m_cancel = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo);
    s.advance(600.ms());
    s.hero(meepo).stop();
    s.advance(1.2.s());
    s.observe(meepo)
        .ability(Ab::POOF)
        .cooldown
        .assert_eq(0.ms());
    s.observe_damage_since(m_cancel, foe)
        .by_ability(Ab::POOF)
        .assert_eq(0);

    // Rank sweep R1..R4: mana 80, CD 12/10/8/6s, double-hit damage!
    for (rank, cd_ms, lo, hi) in [
        (1u8, 12_000u64, 72, 74),
        (2, 10_000, 116, 118),
        (3, 8_000, 160, 162),
        (4, 6_000, 203, 206),
    ] {
        if rank > 1 {
            s.hero(meepo).learn(Ab::POOF, 1);
        }
        s.hero(meepo).refresh_hero(true, true);
        s.set_mana(meepo, 400);
        let m = s.checkpoint();
        s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
        s.observe(meepo).mana.assert_in(Interval::data(
            "Poof mana cost = 80 (400 -> ~320)",
            318..=332,
        ));
        s.observe(meepo)
            .ability(Ab::POOF)
            .cooldown
            .assert_in(Interval::data(
                "Poof CD 12/10/8/6s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::POOF)
            .assert_in(Interval::data("Poof R1..R4 double-hit on L1 Sven", lo..=hi));
    }

    // L15L (+40 dmg -> 180/burst -> 262.8) + L25L (-0.75s cast point -> 0.75s: completes in <1.0s!)
    // + Kaya (+6% -> 278.6)!
    s.hero(meepo)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo);
    // With L25L (0.75s cast point), lands before 1.0s! (Without L25L, 1.5s would deal 0 at 1.0s!)
    s.advance(1.0.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "R4 + L15L double-hit (lands <1.0s via L25L) = 262.8",
            261..=265,
        ));

    s.hero(meepo).item("item_kaya").refresh_hero(true, true);
    let m_kaya = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "R4 + L15L + Kaya double-hit = 278.6",
            277..=281,
        ));

    // BKB: Poof deals reduced Magical damage through BKB (360 * 0.30952 = 111.4)!
    s.hero(meepo).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "Poof vs BKB (+60% MR): 360 * 0.30952 = 111.4",
            110..=114,
        ));

    // Gleipnir (+60 AoE -> 460 radius): foe at east(435) missed without Gleipnir, hit WITH Gleipnir!
    s.advance(9.2.s());
    s.hero(foe).at(arena_east(435)).hold();
    s.hero(meepo).refresh_hero(true, true);
    let m_miss = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::POOF)
        .assert_eq(0);

    s.hero(meepo).item("item_gungir").refresh_hero(true, true);
    let m_aoe = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, meepo).until_cast();
    s.observe_damage_since(m_aoe, foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "Gleipnir widens Poof to 460u (hits 435u)",
            277..=281,
        ));
}

#[test]
fn meepo_poof_cross_map_to_clone_own_illusion_and_root_disables() {
    // 1. Cross-map Poof onto clone deals 1 burst at departure (140 * 0.73 = 102.2) AND 1 burst at
    //    arrival (140 * 0.73 = 102.2) and teleports main Meepo to clone's position.
    // 2. Poof can teleport to own Manta illusion.
    // 3. Root disables Poof (`ROOT_DISABLES`).
    let far = arena_east(1000);
    let (mut s, [meepo, dep_foe, arr_foe, rooter]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .skills(&[(Ab::POOF, 4), (Ab::DIVIDED_WE_STAND, 1)])
            .item("item_manta"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(180)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .at(far + Vec2::from_ints(150, 0))
            .item(ItemId::HEART),
        Seat::dire(HeroId::MEEPO)
            .level(7)
            .at(far + Vec2::from_ints(300, 0))
            .skills(&[(Ab::EARTHBIND, 4)]),
    ])
    .passive()
    .build();

    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(clone).at(far).hold();
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(meepo).cast_on(Ab::POOF, clone).until_cast();
    s.observe(meepo).pos.assert_within(
        far,
        Interval::data("Meepo poofs across map to clone", fx(0)..=fx(200)),
    );
    s.observe_damage_since(m0, dep_foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "Departure burst = 140 * 0.73 = 102.2",
            101..=104,
        ));
    s.observe_damage_since(m0, arr_foe)
        .by_ability(Ab::POOF)
        .assert_in(Interval::data(
            "Arrival burst = 140 * 0.73 = 102.2",
            101..=104,
        ));

    // Root disables Poof (`ROOT_DISABLES`): enemy Meepo Earthbinds main -> Poof stays off CD!
    s.hero(meepo).refresh_hero(true, true);
    s.hero(rooter)
        .cast_on(Ab::EARTHBIND, far)
        .until_effect(meepo, Ef::EARTHBIND);
    s.hero(meepo).try_cast_on(Ab::POOF, meepo).allow_rejected();
    s.advance(1.7.s());
    s.observe(meepo)
        .ability(Ab::POOF)
        .cooldown
        .assert_eq(0.ms());

    // After root expires, Poof to own Manta illusion back near ARENA_WEST!
    s.advance(1.0.s());
    s.hero(meepo).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let ill = s.illusion(meepo, 0);
    s.unit(ill).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.hero(meepo).cast_on(Ab::POOF, ill).until_cast();
    s.observe(meepo).pos.assert_within(
        ARENA_WEST,
        Interval::data("Meepo poofs onto own Manta illusion", fx(0)..=fx(200)),
    );
}

#[test]
fn meepo_ransack_rank_sweep_l20l_all_bodies_heal_creeps_bkb_and_break() {
    // Ransack (E): Pure health steal 7/10/13/16 (+6 L20L `TalentSlot::of::<4>()` = 22) vs heroes,
    // 60% vs creeps (4.2/6/7.8/9.6; 13.2 with L20L), pierces BKB, heals ALL living Meepo bodies,
    // disabled by Break (Nyx Vendetta).
    // No auto-attacks: an idle Meepo next to Sven would land extra Ransack heals at random phases.
    let (mut s, [meepo, foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(20)
            .skills(&[(Ab::RANSACK, 1), (Ab::DIVIDED_WE_STAND, 2)])
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(110)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    let c0 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    let c1 = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 1);
    s.unit(c0).at(arena_east(-250)).hold();
    s.unit(c1).at(arena_east(-350)).hold();
    s.advance(100.ms());

    // Rank sweep R1..R4 + L20L: exact Pure damage 7, 10, 13, 16, 22!
    for (rank, expected) in [(1u8, 7), (2, 10), (3, 13), (4, 16)] {
        if rank > 1 {
            s.hero(meepo).learn(Ab::RANSACK, 1);
        }
        let m = s.checkpoint();
        s.hero(meepo).attack(foe).until_hit_on(foe);
        s.hero(meepo).stop();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::RANSACK)
            .assert_eq(expected);
        s.advance(100.ms());
    }

    // L20L (`TalentSlot::of::<4>()` +6 -> 22 Pure) + heals ALL living Meepo bodies (main + both distant clones)!
    // Wait out the attack cooldown first, so the window from `set_hp` to the hit is one attack point.
    s.hero(meepo).talent(TalentSlot::of::<4>());
    s.advance(2.s());
    s.set_hp(meepo, 600);
    s.set_hp(c0, 600);
    s.set_hp(c1, 600);
    let m_l20 = s.checkpoint();
    s.hero(meepo).attack(foe).until_hit_on(foe);
    s.hero(meepo).stop();
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::RANSACK)
        .assert_eq(22);
    // 600 + 22 Ransack heal + 2..4 L20 regen (6.35/s) until the hit: live Dota 7029 reads 626 on
    // all three bodies; dotaoss reads 625/624/624 because each `set_hp` costs it one regen tick.
    let healed = || Interval::data("Every Meepo body healed +22 by one Ransack hit", 624..=626);
    s.observe(meepo).hp.assert_in(healed());
    s.observe(c0).hp.assert_in(healed());
    s.observe(c1).hp.assert_in(healed());

    // 60% against creeps: L20L 22 * 0.60 = 13.2 -> 13!
    let creep = s.spawn_demo_melee_creep(meepo, Team::Dire, arena_offset(0, -110));
    s.unit(creep)
        .root_self(15.s())
        .hold()
        .at(arena_offset(0, -110));
    s.advance(100.ms());
    let m_cr = s.checkpoint();
    s.hero(meepo).attack(creep).until_hit_on(creep);
    s.hero(meepo).stop();
    s.observe_damage_since(m_cr, creep)
        .by_ability(Ab::RANSACK)
        .assert_in(Interval::data(
            "Ransack vs creep = 60% of 22 = 13.2",
            13..=14,
        ));

    // Break (Nyx Vendetta) disables Ransack -> 0 Ransack damage!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(meepo).until_hit_on(meepo);
    s.hero(nyx).stop();
    let m_brk = s.checkpoint();
    s.hero(meepo).attack(foe).until_hit_on(foe);
    s.hero(meepo).stop();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::RANSACK)
        .assert_eq(0);
}

#[test]
fn meepo_ransack_pierces_bkb() {
    // Live Dota 7029 PASS: Ransack (`SPELL_IMMUNITY_ENEMIES_YES`) deals full 22 Pure damage through BKB
    // (in-test control without BKB: 22 Pure).
    // dotaoss FAIL: `on_attack_landed_meepo` checks `struck_by_area_spells` which blocks BKB, dealing 0!
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(20)
            .skills(&[(Ab::RANSACK, 4)])
            .talent(TalentSlot::of::<4>()),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(110)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    let m_ctrl = s.checkpoint();
    s.hero(meepo).attack(foe).until_hit_on(foe);
    s.hero(meepo).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::RANSACK)
        .assert_eq(22);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(meepo).attack(foe).until_hit_on(foe);
    s.hero(meepo).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::RANSACK)
        .assert_eq(22);
}

#[test]
fn meepo_ransack_heal_modified_by_holy_locket_and_skadi() {
    // Probes whether Ransack heal is amplified by Holy Locket (+10%) and reduced by Skadi (-50%).
    let (mut s, [meepo, foe]) = meepo_vs(20, &[(Ab::RANSACK, 4)], HeroId::LION, 110);
    s.hero(meepo).talent(TalentSlot::of::<4>()); // 22 steal
    s.hero(foe).item(ItemId::HEART).item("item_skadi");

    // 1. Control + Holy Locket (+10% -> 22 * 1.10 = 24.2) over 5 hits? Single hit with exact delta!
    // Use 4 attacks with 2 Hyperstones so +10% (+8.8) and -50% (-44) are unmistakable!
    s.hero(meepo)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_holy_locket");
    s.set_hp(meepo, 500);
    for _ in 0..4 {
        s.hero(meepo).attack(foe).until_hit_on(foe);
        s.hero(meepo).stop();
    }
    // 4 * 24.2 = 96.8 heal + ~12 regen (over ~2s) -> ~609!
    s.observe(meepo).hp.assert_in(Interval::data(
        "4 Ransack hits w/ Holy Locket (+10%): +97 heal + ~12 regen (500 -> ~609)",
        598..=622,
    ));

    // 2. Hit by Skadi (-50% restoration reduction for 3s) before 4 attacks:
    // 4 * 12.1 = 48.4 heal + ~6 regen -> ~554 minus Lion attack (~60) -> ~494!
    s.hero(foe).attack(meepo).until_hit_on(meepo);
    s.hero(foe).stop();
    s.set_hp(meepo, 500);
    for _ in 0..4 {
        s.hero(meepo).attack(foe).until_hit_on(foe);
        s.hero(meepo).stop();
    }
    s.observe(meepo).hp.assert_in(Interval::data(
        "4 Ransack hits w/ Skadi (-50%): +48 heal + ~6 regen (500 -> ~554)",
        542..=568,
    ));
}

/// Earthbind does not interrupt non-TP channeling (Lich Sinister Gaze), Poof can teleport onto a
/// dug-in (`MEEPO_PETRIFY`) clone, and Ransack R3 deals 7 Pure per hit against creeps (5 hits = 35).
#[test]
fn meepo_earthbind_non_tp_channel_poof_dug_clone_and_ransack_creep() {
    let (mut s, [meepo, lich]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(15)
            .skills(&[
                (Ab::EARTHBIND, 4),
                (Ab::POOF, 4),
                (Ab::RANSACK, 3),
                (Ab::DIVIDED_WE_STAND, 1),
            ])
            .scepter()
            .item("item_hyperstone"),
        Seat::dire(HeroId::LICH)
            .level(10)
            .east(450)
            .learn(Ab::SINISTER_GAZE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, MEEPO_CLONE_KEY, 0);
    s.unit(clone).at(arena_offset(0, -300)).hold();

    // Earthbind does not interrupt non-TP channeling (Sinister Gaze stays active).
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, meepo)
        .until_effect(meepo, Ef::LICH_SINISTER_GAZE);
    s.unit(clone)
        .at(arena_east(250))
        .hold()
        .cast_on(Ab::EARTHBIND, arena_east(450))
        .until_effect(lich, Ef::EARTHBIND);
    s.advance(150.ms());
    s.observe(meepo)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();

    // Main Meepo can Poof onto a dug-in (`MEEPO_PETRIFY`) clone.
    s.advance(2.5.s());
    s.unit(clone).at(arena_offset(0, -300)).hold();
    s.unit(clone).cast(Ab::MEEPO_PETRIFY).until_cast();
    s.advance(150.ms());
    s.observe(clone).has_effect(Ef::MEEPO_PETRIFY).assert_true();
    s.hero(meepo)
        .cast_on(Ab::POOF, arena_offset(0, -300))
        .until_cast();
    s.observe(meepo).pos.assert_within(
        arena_offset(0, -300),
        Interval::data("Poof onto dug-in clone", fx(0)..=fx(200)),
    );

    // Ransack R3 vs creeps: 5 hits deal 35 Pure total.
    s.hero(meepo).at(ARENA_WEST).hold();
    let creep = s.spawn_demo_melee_creep(meepo, Team::Dire, arena_offset(0, -110));
    s.unit(creep).hold();
    let m_cr = s.checkpoint();
    for _ in 0..5 {
        s.hero(meepo).attack(creep).until_hit_on(creep);
        s.hero(meepo).stop();
    }
    s.observe_damage_since(m_cr, creep)
        .by_ability(Ab::RANSACK)
        .assert_eq(35);
}

/// Live 7029 (`w17_02`): Meepo's Manta illusions do NOT proc Ransack (`meepo.rs:211` omits
/// `!self.wears_illusion(by)`).
#[test]
#[ignore = "pv3 RED: R4-057 Meepo Manta illusion procs Ransack damage and heal (meepo.rs:211)"]
fn meepo_manta_illusion_does_not_proc_ransack() {
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(18)
            .learn(Ab::RANSACK, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(18)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(meepo).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(meepo, 0);
    s.unit(ill).at(arena_east(120)).hold();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).hold();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::RANSACK)
        .assert_eq(0);
}
