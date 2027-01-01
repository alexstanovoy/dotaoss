//! Noxious Plague (R) scenarios for Venomancer.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use super::fx;

#[test]
fn venomancer_noxious_plague_ranks_dot_host_slow_natural_spread_dispel_scepter_lotus_and_l25r() {
    // Noxious Plague R1..R3:
    // cd: 100/90/80 (-35s Scepter -> 45s), mana: 200/250/300, duration: 4.0s,
    // impact: 150/200/250, DoT: 2/3/4% (+2% L25R TalentSlot::of::<7>() -> 6%) max-HP/s every 0.25s,
    // host-only -50% slow (Axe 315 -> 157.5; nearby Pudge 280 unchanged!),
    // Natural expiry spreads Noxious Plague + copies Venomancer's Gale, Poison Sting, and Snakebite onto Pudge,
    // Basic Dispel triggers immediate spread while Primary DoT keeps ticking on original host,
    // Scepter: -35s CD (45s), -20% MR, and full impact damage on spread!
    // Lotus Orb reflects Noxious Plague onto Venomancer!
    let (mut s, [v, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(25)
            .skills(&[
                (Ab::VENOMOUS_GALE, 1),
                (Ab::SNAKEBITE, 1),
                (Ab::NOXIOUS_PLAGUE, 1),
            ])
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. R1 Noxious Plague (100s CD) + host-only -50% slow (Axe 157.5, Pudge stays 280)!
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.observe(v)
        .ability(Ab::NOXIOUS_PLAGUE)
        .cooldown
        .assert_in(Interval::data(
            "R1 Noxious Plague 100s CD",
            99.7.s()..=100.0.s(),
        ));
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Noxious Plague host -50% slow (315 * 0.50 = 157.5)",
        fx(157)..=fx(158),
    ));
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
        .assert_false();

    // 2. Apply Poison Sting + Gale + Snakebite on Axe, let Noxious Plague naturally expire (4.0s) ->
    //    spreads Noxious Plague + copies Gale, Poison Sting, and Snakebite onto Pudge!
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(300))
        .until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE, 1.0.s());
    s.hero(v).cast_on(Ab::SNAKEBITE, axe).until_cast();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();

    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 4.8.s());
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();

    // 3. Basic Dispel on a fresh R1 Noxious Plague host triggers spread while primary DoT continues on Axe!
    s.advance(16.0.s());
    s.hero(v).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.hero(pudge).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    let m_disp = s.checkpoint();
    s.hero(axe).dispel(false, false);
    s.advance(1.2.s());
    s.observe_damage_since(m_disp, axe)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Primary Noxious Plague continues ticking on host after Basic Dispel (~45)",
            35..=65,
        ));
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_true();

    // 4. Upgrade to R3 + Scepter (-35s CD -> 45s, full 250 impact on spread) + L25R (+2% -> 6% max-HP/s)!
    s.advance(10.0.s());
    s.hero(v)
        .learn(Ab::NOXIOUS_PLAGUE, 2)
        .scepter()
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.hero(pudge).set_pools(100, 100);
    s.advance(100.ms());

    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.observe(v)
        .ability(Ab::NOXIOUS_PLAGUE)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R3 Noxious Plague 45s CD",
            44.7.s()..=45.0.s(),
        ));
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    let m_spread = s.checkpoint();
    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 4.8.s());
    s.observe_damage_since(m_spread, pudge)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_eq(214); // the spread's impact and the first beat

    // 5. Lotus Orb reflects Noxious Plague onto Venomancer!
    s.advance(10.0.s());
    s.hero(v).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(v, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.observe(v)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_true();
}

#[test]
fn venomancer_noxious_plague_basic_dispel_spread_copies_gale_sting_and_snakebite() {
    // Control: natural 4.0s expiry of Noxious Plague spreads Gale + Poison Sting + Snakebite onto Pudge in both engines.
    // Test: Basic Dispel on host Axe triggers Noxious Plague spread AND still copies Gale + Poison Sting + Snakebite
    // onto Pudge on live Dota 7029 (true/true/true), whereas dotaoss dispels them first so Pudge gets false/false/false!
    let (mut s, [v, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(6).skills(&[
            (Ab::VENOMOUS_GALE, 1),
            (Ab::SNAKEBITE, 1),
            (Ab::NOXIOUS_PLAGUE, 1),
        ]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: natural expiry spreads Gale + Poison Sting + Snakebite!
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(300))
        .until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE, 1.0.s());
    s.hero(v).cast_on(Ab::SNAKEBITE, axe).until_cast();
    s.wait_for_effect(pudge, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 4.8.s());
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();

    // Wait for all debuffs to expire, reapply on Axe, then Basic Dispel Axe!
    s.advance(16.0.s());
    s.hero(v).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.hero(pudge).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(300))
        .until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE, 1.0.s());
    s.hero(v).cast_on(Ab::SNAKEBITE, axe).until_cast();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();

    s.hero(axe).dispel(false, false);
    s.advance(0.5.s());
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();
}

#[test]
fn venomancer_noxious_plague_scepter_dispel_spread_damage() {
    // Positive control (same cast, no Scepter): R3 impact 250 + t=0 tick on host Axe matches in BOTH engines.
    // Failing contract: with Scepter (mres_reduce 20), the host impact and the Basic-dispel spread onto Pudge
    // deal less on live Dota 7029 than in dotaoss (no Kaya involved).
    let (mut s, [v, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(18)
            .learn(Ab::NOXIOUS_PLAGUE, 3),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Control: non-Scepter R3 host impact 250 + t=0 tick on Axe (live act 199 in 2 runs)",
            198..=200,
        ));

    // Let the 4.0s debuff expire, add Scepter, recast. Pudge keeps the Plague this one spreads:
    // four of its beats fall into the window measured below.
    s.advance(4.4.s());
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_false();
    s.hero(v).scepter().refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Scepter R3 host impact + t=0 tick on Axe (live act 203 in 2 runs; dotaoss 241)",
            202..=204,
        ));
    let m = s.checkpoint();
    s.hero(axe).dispel(false, false);
    s.advance(0.95.s());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Scepter dispel-spread on Pudge over 0.95s without Kaya: the impact and four beats",
            250..=252,
        ));
}

#[test]
fn venomancer_noxious_plague_kaya_drop_before_scepter_spread_is_dynamic() {
    // Control: Scepter R3 Noxious Plague host Axe takes ~295..310 (impact + ticks); spread to Pudge over 1.05s:
    //   live Dota 7029: 282 (with Kaya held) -> 267 (after dropping Kaya before spread, dynamic -6%!)
    let (mut s, [v, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(18)
            .learn(Ab::NOXIOUS_PLAGUE, 3)
            .scepter()
            .item(ItemId::KAYA),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Scepter spread with Kaya held -> live 282.
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    let m_ctrl = s.checkpoint();
    s.hero(axe).dispel(false, false);
    s.advance(1.05.s());
    s.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Scepter spread with Kaya held (live act 282)",
            280..=284,
        ));

    // Wait 10s so all spreads expire cleanly, recast on Axe, drop Kaya BEFORE spread -> live 267.
    s.advance(10.0.s());
    s.hero(v).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.hero(pudge).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.hero(v)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.3.s());
    let m_drop = s.checkpoint();
    s.hero(axe).dispel(false, false);
    s.advance(1.05.s());
    s.observe_damage_since(m_drop, pudge)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_in(Interval::data(
            "Scepter spread after dropping Kaya before spread (live act 267 in 2/2 runs)",
            265..=269,
        ));
}

/// Live Dota 7.42a (`build 7029`): Noxious Plague's initial impact is non-lethal (leaves 1 HP),
/// and its t=0 DoT beat is lethal and kills the 1-HP hero on the same tick.
#[test]
fn venomancer_noxious_plague_t0_dot_kills_low_hp_hero() {
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(6)
            .learn(Ab::NOXIOUS_PLAGUE, 1),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    s.hero(axe).set_pools(1, 100);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_hit_on(axe);
    s.advance(100.ms());
    s.observe(axe).alive.assert_false();
}

#[test]
fn venomancer_noxious_plague_first_health_tick_lands_at_impact() {
    // Promoted from legacy (event-log timestamps). KV: impact 250 (R3), DoT 4% max-HP/s every 0.25s.
    // Mid-beat +0.1s after the debuff appears holds the impact AND the t=0 max-HP tick (174 + 12 = 186 on
    // L18 Axe, live 7029);
    // +0.1s later (still before the 0.25s tick) the total is unchanged.
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(18)
            .learn(Ab::NOXIOUS_PLAGUE, 3),
        Seat::dire(HeroId::AXE).east(200).level(18),
    ])
    .passive()
    .build();
    let m = s.checkpoint();
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.advance(100.ms());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_eq(186);
    s.advance(100.ms());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_eq(186);
}

#[test]
fn venomancer_noxious_plague_reinfection_preserves_remaining_duration() {
    // Promoted from legacy (`effect_remaining` view). R1 debuff_duration = 4.0s; recasting on the same host
    // at +2.5s does NOT refresh it: present at +3.7s, gone at +4.3s after the first impact.
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(6)
            .learn(Ab::NOXIOUS_PLAGUE, 1),
        Seat::dire(HeroId::AXE).east(250).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.advance(2.5.s());
    s.hero(veno).refresh_hero(true, true);
    s.hero(veno).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.advance(1.2.s());
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_true();
    s.advance(600.ms());
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_false();
}

#[test]
fn venomancer_noxious_plague_takes_the_debuffs_of_a_host_that_dies() {
    let (mut s, [v, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(6)
            .skills(&[(Ab::VENOMOUS_GALE, 1), (Ab::NOXIOUS_PLAGUE, 1)]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 260)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(v).cast_on(Ab::NOXIOUS_PLAGUE, axe).until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 1.5.s());
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(300))
        .until_cast();
    s.wait_for_effect(axe, Ef::VENOMANCER_VENOMOUS_GALE, 1.0.s());
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_false();

    s.hero(v).hit(axe, 50_000, DamageKind::Pure);
    s.advance(500.ms());
    s.observe(axe).alive.assert_false();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_true();
}

/// Venomancer, the first host of his Plague, and another enemy within its spread.
fn plague_trio() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(20)
            .learn(Ab::NOXIOUS_PLAGUE, 3)
            .passive(),
        Seat::dire(HeroId::AXE)
            .level(20)
            .item(ItemId::HEART)
            .east(500)
            .passive(),
        Seat::dire(HeroId::LION)
            .level(20)
            .item(ItemId::HEART)
            .offset(700, 300)
            .passive(),
    ])
    .build()
}

#[test]
#[ignore = "pv3 RED: the first spread of Noxious Plague strikes nobody without a Scepter"]
fn noxious_plague_strikes_with_its_impact_on_the_first_spread() {
    let (mut s, [venomancer, host, next]) = plague_trio();
    s.hero(venomancer)
        .cast_on(Ab::NOXIOUS_PLAGUE, host)
        .until_effect(host, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    let mark = s.checkpoint();
    s.wait_for_effect(next, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 5.s());
    // The impact's 250 and a beat of 1% of his health, against a beat of some 18 alone.
    s.observe_damage_since(mark, next)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_ge(150);
}

#[test]
#[ignore = "pv3 RED: Noxious Plague never returns to a host it has left"]
fn noxious_plague_returns_to_its_first_host_on_the_second_spread() {
    let (mut s, [venomancer, host, next]) = plague_trio();
    s.hero(venomancer)
        .cast_on(Ab::NOXIOUS_PLAGUE, host)
        .until_effect(host, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.wait_for_effect(next, Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY, 5.s());
    // Four seconds on the second host, then the flight back.
    s.advance(500.ms());
    let mark = s.checkpoint();
    s.advance(5.s());
    s.observe_damage_since(mark, host)
        .by_ability(Ab::NOXIOUS_PLAGUE)
        .assert_ge(1);
}
