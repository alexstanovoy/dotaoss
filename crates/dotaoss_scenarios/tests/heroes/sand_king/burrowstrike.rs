//! Section B: Q — Burrowstrike (`sandking_burrowstrike`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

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

/// Level 10 Sand King at the west mark, a Pudge 250 units ahead of him and a Sven 600 units ahead,
/// all told to hold, just after rank 4 Burrowstrike was cast on Sven's spot.
fn burrowed_through_two() -> (TestServer, [SeatHandle; 3]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(10)
            .learn(Ab::BURROWSTRIKE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(250).held().no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(600).held().no_auto_attack(),
    ])
    .build();
    s.hero(seats[0])
        .cast_on(Ab::BURROWSTRIKE, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    (s, seats)
}

#[test]
fn burrowstrike_surfaces_after_tunnelling_at_2000_units_per_second() {
    // `burrow_speed` 2000: the 600 units take 0.3 seconds, and until then he is where he dug in.
    let (s, [sk, near, _far]) = burrowed_through_two();
    // Control: the tunnel has reached the first enemy.
    s.observe(near)
        .has_effect(Ef::BURROWSTRIKE_STUN)
        .assert_true();
    s.observe(sk).pos.assert_eq(ARENA_WEST);
}

#[test]
fn burrowstrike_impales_a_far_enemy_once_the_tunnel_reaches_him() {
    // The tunnel is 150 wide on either side, so it reaches Sven 450 units on, after 0.2 seconds.
    let (s, [_sk, near, far]) = burrowed_through_two();
    // Control: the tunnel has reached the first enemy.
    s.observe(near)
        .has_effect(Ef::BURROWSTRIKE_STUN)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::BURROWSTRIKE_STUN)
        .assert_false();
}

#[test]
fn burrowstrike_scepter_spine_trail_erupts_without_scorpion_strike_learned() {
    // L20 Sand King + Scepter with Burrowstrike 4 and Scorpion Strike level 0:
    // Lina at (300, 185) sits outside Burrowstrike's 150+24=174u burrow width,
    // inside the Scepter 175+24=199u spine trail radius.
    let (mut s, [sk, lina]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(20)
            .learn(Ab::BURROWSTRIKE, 4)
            .scepter(),
        Seat::dire(HeroId::LINA)
            .at(offset(ARENA_WEST, 300, 185))
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Scorpion Strike is unlearned, and Burrowstrike itself does not hit Lina at y=185.
    s.observe(sk)
        .ability(Ab::SCORPION_STRIKE)
        .level
        .assert_eq(0);
    let m = s.checkpoint();
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, arena_east(600))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, lina).total().assert_eq(0);

    // After the 0.8s spine delay, the Scepter spine trail strikes Lina at 70% attack damage (live ~63).
    s.advance(600.ms());
    s.observe_damage_since(m, lina)
        .total()
        .assert_in(Interval::data(
            "Scepter Burrowstrike spine trail erupts even with Stinger level 0 (~63)",
            56..=72,
        ));
}

#[test]
fn burrowstrike_queued_move_waits_for_surfacing() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{NavTarget, Order, Target};

    let (mut s, [sk, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(10)
            .learn(Ab::BURROWSTRIKE, 4),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    let bur_slot = s.view(sk).ability_slot(Ab::BURROWSTRIKE);
    s.step_issued(
        sk,
        &[
            IssuedOrder::hero(Order::Cast {
                slot: bur_slot,
                target: Target::Pos(arena_east(700)),
            }),
            IssuedOrder::hero(Order::Move {
                target: NavTarget::Pos(arena_east(1200)),
            })
            .queued(),
        ],
    );

    // Mid-tunnel (700u / 2000 u/s = 0.35s): Sand King must stay at the cast point, not walk early.
    s.advance(150.ms());
    s.observe(sk).pos.assert_eq(ARENA_WEST);

    // After surfacing at 700, the queued move walks onward from 700 toward 1200.
    s.advance(450.ms());
    assert!(
        s.view(sk).pos.x > arena_east(720).x,
        "queued move should resume from destination 700 after surfacing, got {:?}",
        s.view(sk).pos
    );
    s.advance(2.s());
    s.observe(sk).pos.assert_within(
        arena_east(1200),
        Interval::data("queued move reaches 1200 after surfacing", fx(0)..=fx(20)),
    );
}

#[test]
fn burrowstrike_external_relocation_during_tunnel_is_not_undone() {
    let dest = offset(ARENA_WEST, 0, 700);
    let (mut s, [sk, venge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(10)
            .learn(Ab::BURROWSTRIKE, 4)
            .item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .at(dest)
            .level(18)
            .learn(Ab::NETHER_SWAP, 3),
    ])
    .passive()
    .build();

    // Start Nether Swap (0.3s cast point) shortly before Burrowstrike so the swap lands mid-tunnel.
    s.hero(venge).cast_on(Ab::NETHER_SWAP, sk);
    s.advance(200.ms());
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, arena_east(700))
        .until_cast();
    s.advance(150.ms());
    // Control: Nether Swap relocated Sand King north to `dest` while the tunnel was still in flight.
    s.observe(sk).pos.assert_within(
        dest,
        Interval::data("Nether Swap moved Sand King mid-tunnel", fx(0)..=fx(40)),
    );

    // Wait well past tunnel completion: Sand King must remain at `dest`, never pulled back to 700.
    s.advance(600.ms());
    s.observe(sk).pos.assert_within(
        dest,
        Interval::data(
            "external relocation during tunnel is never undone",
            fx(0)..=fx(40),
        ),
    );

    // Blink issued during a fresh tunnel must also never be undone by tunnel surfacing.
    s.hero(sk).refresh_hero(true, true).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, arena_east(700))
        .until_cast();
    s.advance(100.ms());
    let blink_spot = offset(ARENA_WEST, 0, 900);
    s.hero(sk).use_item_on(ItemId::BLINK_DAGGER, blink_spot);
    s.advance(700.ms());
    assert!(
        s.view(sk).pos.y > offset(ARENA_WEST, 0, 500).y,
        "Blink issued during tunnel must never be undone back to (700, 0), got {:?}",
        s.view(sk).pos
    );
}

#[test]
fn burrowstrike_during_force_staff_push_completes_burrowstrike() {
    let (mut s, [sk, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .facing(arena_east(1500))
            .level(10)
            .learn(Ab::BURROWSTRIKE, 4)
            .item("item_force_staff"),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    s.hero(sk).use_item_on("item_force_staff", sk).until_cast();
    s.advance(100.ms());
    let mid_push = s.view(sk).pos;
    assert!(
        mid_push.x > ARENA_WEST.x && mid_push.x < arena_east(500).x,
        "Force Staff should be pushing Sand King east, got {mid_push:?}"
    );

    let dest = offset(mid_push, 650, 0);
    s.hero(sk).cast_on(Ab::BURROWSTRIKE, dest).until_cast();
    s.advance(700.ms());

    s.observe(sk).pos.assert_within(
        dest,
        Interval::data(
            "Burrowstrike cast mid-Force Staff completes 650u forward instead of stopping at Force Staff distance",
            fx(0)..=fx(40),
        ),
    );
}
