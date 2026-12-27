//! Preserved DotaOSS-only legacy Alchemist assertions whose exact properties are not yet
//! observable via VScript IR (`player().gold()`, `current_net_worth`, `Verdict::Illegal`,
//! `Roshan`, `ResetHero`, and exact Q16.16 `attack_time` ms).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, Order, RejectReason, RuneKind, TalentSlot, Target,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, east};

fn pickup_bounty_rune(s: &mut TestServer, picker: SeatHandle, earner: SeatHandle) -> i32 {
    let spot = s.view(picker).pos;
    let (rune, rpos) = s.spawn_and_find_rune(picker, RuneKind::Bounty, spot);
    s.hero(picker).at(rpos).hold();
    let g0 = s.player(earner).gold();
    s.hero(picker).take(Target::Unit(rune));
    s.wait_until(1.5.s(), "Bounty rune gold", |s| {
        s.player(earner).gold() > g0
    });
    s.player(earner).gold() - g0
}

#[test]
fn alchemist_legacy_greed_gold_bounty_net_worth_foreign_scepter_roshan_and_bat_ms() {
    // 1. Greevil's Greed creep gold, Bounty Rune 2x (80 vs 40 under Break), and ResetHero cleanup.
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .build();
    let c1 = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(100));
    let g0 = s.player(a).gold();
    s.hero(a).destroy(c1);
    assert!(s.player(a).gold() > g0);
    s.expect_effect(a, Ef::GOBLINS_GREED);
    assert_eq!(pickup_bounty_rune(&mut s, a, a), 80);
    s.break_passives(a, 5.s());
    assert_eq!(pickup_bounty_rune(&mut s, a, a), 40);
    s.hero(a).reset_hero();
    s.expect_no_effect(a, Ef::GOBLINS_GREED);

    // 2. Dead Alchemist receives only base team Bounty Rune gold (40).
    let (mut s, [a, _, lion]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::LION).east(150),
    ])
    .build();
    s.hero(a).suicide();
    assert!(!s.is_alive(a));
    assert_eq!(pickup_bounty_rune(&mut s, lion, a), 40);

    // 3. Enemy illusion kill pays only base 2 gold bounty (no Greed bonus).
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(1),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    let ill = s.spawn_rune_illusions(foe)[0];
    let g0 = s.player(a).gold();
    s.hero(a).destroy(ill);
    assert_eq!(s.player(a).gold() - g0, 2);

    // 4. Borrowed foreign Scepter cannot be gifted (`Verdict::Illegal(ItemRestricted)`).
    let (mut s, [a, _, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_ultimate_scepter"),
    ])
    .build();
    s.hero(sven)
        .drop_item("item_ultimate_scepter", arena_east(50));
    let loot = s.wait_for_loot(a, "item_ultimate_scepter", 1.s());
    s.hero(a).take(Target::Unit(loot));
    s.wait_for_item(a, "item_ultimate_scepter", 1.s());
    let (slot, sid) = (
        s.view(a).item_slot("item_ultimate_scepter"),
        s.entity_of(a, sven).unwrap(),
    );
    assert_eq!(
        s.hero(a).assert_exact_parity(Order::Use {
            slot,
            target: Target::Unit(sid)
        }),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    assert!(!s.player(sven).has_scepter_blessing() && s.view(a).has_item("item_ultimate_scepter"));

    // 5. Gifted Scepter adds 4200 to ally net worth.
    let (mut s, [a, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.start_game();
    let (nw0, g0) = (
        s.player(axe).current_net_worth().unwrap(),
        s.player(axe).gold(),
    );
    s.hero(a).use_item_on("item_ultimate_scepter", axe);
    s.wait_until(1.5.s(), "ally Scepter blessing", |s| {
        s.player(axe).has_scepter_blessing()
    });
    assert_eq!(
        (s.player(axe).current_net_worth().unwrap() - nw0) - (s.player(axe).gold() - g0),
        4200
    );

    // 6. Corrosive Weaponry does not apply to Roshan.
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .at(east(dotaoss_core::ROSHAN_DAY_PIT, 120))
            .learn(Ab::CORROSIVE_WEAPONRY, 1),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .build();
    s.hero(a).invulnerable(true);
    let rosh = s.roshan(a).unwrap();
    s.hero(a).attack(rosh).until_hit_on(rosh);
    s.expect_no_effect(rosh, Ef::CORROSIVE_WEAPONRY);

    // 7. Chemical Rage exact wire `attack_time` ms formula (BAT 1.7 -> 1.0 -> 0.9 with L20R).
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .skills(&[(Ab::CHEMICAL_RAGE, 3)]),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    let check_bat = |s: &TestServer, bat_ms: i64| {
        let v = s.view(a);
        let speed = i64::from(dotaoss_core::exact_attack_speed(v.as_view()).raw);
        assert_eq!(
            i64::from(v.attack_time.millis()),
            bat_ms * 100 * 65536 / speed
        );
    };
    check_bat(&s, 1700);
    s.hero(a)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(a, Ef::CHEMICAL_RAGE);
    check_bat(&s, 1000);
    s.hero(a).talent(TalentSlot::of::<5>());
    check_bat(&s, 900);
}
