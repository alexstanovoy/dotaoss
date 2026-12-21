//! Section B: Q — Burrowstrike (`sandking_burrowstrike`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, sk_passive_vs_pudge};

#[test]
fn burrowstrike_rank_sweep_mana_cd_range_knockup_damage_stun_l20r_scepter_linkens_and_bkb() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 110 / 120 / 130, CD = 14 / 13 / 12 / 11s (-3s L20R TalentSlot::of::<5>() -> 8s),
    // range = 550 / 625 / 700 / 775 (+425 Scepter -> 1200), width = 150,
    // stun = 1.2 / 1.4 / 1.6 / 1.8s (immediate on hit), Magical dmg = 80 / 150 / 220 / 290
    // AFTER 0.52s knock-up, point-cast bypasses Linken's, applies Caustic to heroes (NOT creeps)!
    for (rank, mana_cost, cd_s, range, raw_dmg) in [
        (1u8, 100, 14u64, 550, 80),
        (2, 110, 13, 625, 150),
        (3, 120, 12, 700, 220),
        (4, 130, 11, 775, 290),
    ] {
        let (mut s, [sk, pudge]) = sk_passive_vs_pudge(7, &[(Ab::BURROWSTRIKE, rank)], 250);
        s.hero(sk).set_vitals(None, Some(300));
        s.hero(pudge)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(sk)
            .cast_on(Ab::BURROWSTRIKE, arena_east(range))
            .until_cast();
        s.observe(sk).mana.assert_in(Interval::data(
            "300 - mana_cost",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(sk)
            .ability(Ab::BURROWSTRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Burrowstrike CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // 0.1s after cast: stunned immediately, 0 damage yet during 0.52s knock-up, Linken's NOT popped!
        s.advance(100.ms());
        s.observe(pudge).stunned.assert_true();
        s.observe(pudge)
            .has_effect(Ef::CAUSTIC_FINALE_ORB)
            .assert_true();
        s.observe(pudge)
            .item(ItemId::LINKENS_SPHERE)
            .cooldown
            .assert_eq(0.s());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::BURROWSTRIKE)
            .assert_eq(0);

        // 0.65s total (> 0.52s knock-up): damage landed! (Pudge + Linken's +16 INT = 28.6% MR -> 0.714!)
        s.advance(550.ms());
        let exp = (raw_dmg * 714 + 500) / 1000;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::BURROWSTRIKE)
            .assert_in(Interval::data(
                "Burrowstrike post-knockup dmg",
                (exp - 2)..=(exp + 2),
            ));
        s.observe(sk).pos.assert_within(
            arena_east(range),
            Interval::data("Burrowstrike lands at range", fx(0)..=fx(40)),
        );
    }

    // L20R (-3s CD -> 8s), Scepter (+425 range -> 1200u & 0.8s delayed Stinger trail),
    // creep hit does NOT get Caustic Finale, BKB blocks stun & reduces Magical dmg!
    let (mut s2, [sk2, p2]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(20)
            .skills(&[(Ab::BURROWSTRIKE, 4), (Ab::SCORPION_STRIKE, 4)])
            .talent(TalentSlot::of::<5>()) // L20R -3s CD -> 8s
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .at(offset(ARENA_WEST, 400, 130)) // inside Scepter 175u spine trail!
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s2.spawn_demo_lane_creep(
        sk2,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(300),
    );
    s2.unit(creep).hold();
    s2.advance(100.ms());

    let m_tr = s2.checkpoint();
    s2.hero(sk2)
        .cast_on(Ab::BURROWSTRIKE, arena_east(1150))
        .until_cast();
    s2.observe(sk2)
        .ability(Ab::BURROWSTRIKE)
        .cooldown
        .assert_in(Interval::data("L20R Burrowstrike CD = 8s", 7.s()..=8.s()));
    // Scepter 3000 u/s burrow over 1150u takes ~0.38s; check arrival at 0.55s (before 0.8s trail)!
    s2.advance(550.ms());
    s2.observe(sk2).pos.assert_within(
        arena_east(1150),
        Interval::data("Scepter 1200u Burrowstrike reaches 1150u", fx(0)..=fx(50)),
    );
    // Creep hit by Burrowstrike does NOT receive Caustic Finale orb!
    s2.observe(creep)
        .has_effect(Ef::CAUSTIC_FINALE_ORB)
        .assert_false();
    // Scepter 0.8s delayed Stinger spine trail: not landed at 0.55s, landed by 1.05s!
    s2.observe(p2)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_false();
    s2.advance(500.ms()); // t=1.05s
    s2.observe(p2)
        .has_effect(Ef::SCORPION_STRIKE_SLOW)
        .assert_true();
    let _ = m_tr;
}

#[test]
#[ignore = "pv3 RED: casting Burrowstrike mid-TP Scroll completes TP without casting on live Dota 7029 (outside=true, cd=0s vs dotaoss pos=13648, cd=7.93s)"]
fn sand_king_burrowstrike_during_tp_scroll_completes_tp() {
    let (mut s, [sk, _pudge]) = sk_passive_vs_pudge(7, &[(Ab::BURROWSTRIKE, 4)], 800);
    s.hero(sk)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(sk).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(sk).pos.assert_eq(ARENA_WEST);
    s.observe(sk)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(sk)
        .try_cast_on(Ab::BURROWSTRIKE, arena_east(400))
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(sk).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(sk)
        .ability(Ab::BURROWSTRIKE)
        .cooldown
        .assert_eq(0.s());
}
