//! Protocol-only E2E + view-contract + replay-parity tests for death cost, death time,
//! gold split (reliable vs unreliable), item sell-price projection, and death recap.

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId, DamageKind, DeathRecap, HeroId, Inflictor, ItemId, RecapAttacker, UnitKind,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item, offset,
};

fn recap_of(s: &TestServer, seat: SeatHandle) -> DeathRecap {
    s.player(seat)
        .kit
        .as_ref()
        .expect("fallen hero carries kit")
        .recap
        .clone()
        .expect("fallen hero carries recap")
}

fn recap_has_hero(recap: &DeathRecap, hero: HeroId) -> bool {
    recap
        .rows
        .iter()
        .any(|r| r.attacker == RecapAttacker::Hero(hero))
}

fn kill_wait(s: &mut TestServer, killer: SeatHandle, victim: SeatHandle) {
    s.hero(killer).destroy(victim);
    s.wait_death(victim);
}

fn buyback_wait(s: &mut TestServer, hero: SeatHandle) {
    s.hero(hero).buyback();
    s.wait_respawn(hero);
}

fn recap_trio(sf_gold: i32) -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).gold(sf_gold),
        Seat::dire(HeroId::AXE).east(120),
        Seat::dire(HeroId::LINA).offset(0, 350),
    ])
    .build()
}

#[test]
fn death_cost_death_time_privacy_and_replay_parity() {
    let (mut s, [sf, killer]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).gold(6_000),
        Seat::dire(HeroId::AXE).east(150),
    ])
    .with_replay_parity()
    .with_spectator()
    .build();

    let mark = s.checkpoint();
    assert_eq!(
        dotaoss_core::player_death_cost(&s.player(sf)),
        Some(150),
        "6000 / 40 = 150"
    );
    assert_eq!(s.player(sf).death_time(), Some(12.s()));
    let foe_row = s.view_of(killer).seat_player(sf).expect("Radiant row");
    assert_eq!(
        (
            dotaoss_core::player_death_cost(&foe_row),
            foe_row.death_time
        ),
        (None, None)
    );
    assert_eq!(
        dotaoss_core::player_death_cost(&s.full_view().seat_player(sf).expect("spec")),
        Some(150)
    );

    kill_wait(&mut s, killer, sf);
    assert_eq!(s.player(sf).gold(), 5_850, "fall took exact death_cost");
    assert!(
        s.player(sf).respawn_remaining() >= 11.8.s() && s.player(sf).respawn_remaining() <= 12.s(),
        "respawn matches told death_time"
    );
    assert_eq!(
        dotaoss_core::player_death_cost(&s.player(sf)),
        Some(5_850 / 40)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn death_cost_capped_at_unreliable_gold_and_zero_when_reliable_only() {
    let (mut s, [sf, killer]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item("item_heart"),
        Seat::dire(HeroId::AXE),
    ])
    .build();

    s.grant_reliable_gold(sf, 400);
    s.set_unreliable_gold(sf, 0);
    assert_eq!(
        dotaoss_core::player_death_cost(&s.player(sf)),
        Some(0),
        "reliable-only purse has 0 death cost"
    );

    s.set_unreliable_gold(sf, 50);
    let rel_before = s.player(sf).reliable_gold();
    assert_eq!(
        dotaoss_core::player_death_cost(&s.player(sf)),
        Some(50),
        "capped at unreliable gold"
    );
    kill_wait(&mut s, killer, sf);
    let rel_after = s.player(sf).reliable_gold();
    assert!(rel_after >= rel_before, "reliable gold protected on death");
    assert_eq!(
        s.player(sf).gold() - rel_after,
        0,
        "only unreliable gold lost"
    );
}

#[test]
fn death_time_scales_with_hero_level() {
    for (level, expected_secs) in [(1_u8, 12.0), (10, 34.0), (25, 100.0), (30, 100.0)] {
        let (mut s, [h, k]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).level(level),
            Seat::dire(HeroId::AXE),
        ])
        .build();
        assert_eq!(
            s.player(h).death_time(),
            Some(expected_secs.s()),
            "level {level}"
        );
        kill_wait(&mut s, k, h);
        let rem = s.player(h).respawn_remaining();
        assert!(
            rem >= (expected_secs - 0.2).s() && rem <= expected_secs.s(),
            "level {level} respawn={rem:?}, expected {expected_secs}s"
        );
    }
}

#[test]
fn death_time_includes_buyback_penalty_then_clears() {
    let (mut s, [h, k]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).gold(50_000),
        Seat::dire(HeroId::AXE),
    ])
    .build();
    kill_wait(&mut s, k, h);
    buyback_wait(&mut s, h);
    assert_eq!(
        s.player(h).death_time(),
        Some(37.s()),
        "includes 25s buyback penalty"
    );
    kill_wait(&mut s, k, h);
    assert!(s.player(h).respawn_remaining() >= 36.5.s());
    assert_eq!(
        s.player(h).death_time(),
        Some(12.s()),
        "penalty paid with that fall"
    );
}

#[test]
fn fixed_respawn_match_ignores_buyback_penalty_in_death_time() {
    let (mut s, [h, k]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).gold(50_000),
        Seat::dire(HeroId::AXE),
    ])
    .fixed_respawn(5.s())
    .build();
    kill_wait(&mut s, k, h);
    buyback_wait(&mut s, h);
    assert_eq!(s.player(h).death_time(), Some(5.s()));
    kill_wait(&mut s, k, h);
    assert!(s.player(h).respawn_remaining() <= 5.s());
}

#[test]
fn gold_split_reliable_unreliable_and_sell_price_contract_with_replay_parity() {
    let (mut s, [sf, killer]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_replay_parity()
        .seats([Seat::rad(HeroId::SHADOW_FIEND), Seat::dire(HeroId::AXE)])
        .build();

    let split = |s: &TestServer| {
        let p = s.player(sf);
        (p.gold(), p.reliable_gold(), p.unreliable_gold().unwrap())
    };
    let mark = s.checkpoint();
    assert_eq!(split(&s), (rules::STARTING_GOLD, 0, rules::STARTING_GOLD));

    s.hero(sf).add_gold(400);
    assert_eq!(
        split(&s),
        (rules::STARTING_GOLD + 400, 0, rules::STARTING_GOLD + 400)
    );

    // Passive income after horn fills reliable gold only.
    s.start_game();
    s.advance(20.s());
    let (g1, r1, u1) = split(&s);
    assert!(r1 > 0, "passive income accrued reliable gold");
    assert_eq!(u1, rules::STARTING_GOLD + 400);
    assert_eq!(g1, r1 + u1);

    // Purchase spends unreliable first; sell_price starts at full 500g then halves after 10s.
    s.hero(sf).buy(ItemId::BOOTS);
    let (_, r2, u2) = split(&s);
    assert!(r2 >= r1, "reliable untouched by Boots purchase");
    assert_eq!(u2, rules::STARTING_GOLD + 400 - 500);
    assert_eq!(s.view(sf).item(ItemId::BOOTS).sell_price, Some(500));
    assert_eq!(
        s.seen_hero(killer, sf).item(ItemId::BOOTS).sell_price,
        None,
        "enemy must not see sell_price"
    );

    s.advance(10.5.s());
    assert_eq!(s.view(sf).item(ItemId::BOOTS).sell_price, Some(250));

    // Death deducts strictly from unreliable gold.
    let (_, r3, u3) = split(&s);
    let expected_loss = dotaoss_core::player_death_cost(&s.player(sf)).expect("death cost");
    assert!(expected_loss > 0);
    s.hero(killer).destroy(sf);
    s.wait_death(sf);
    let (g4, r4, u4) = split(&s);
    assert!(r4 >= r3, "reliable gold untouched on death");
    assert_eq!(u4, u3 - expected_loss);
    assert_eq!(g4, r4 + u4);

    let dire_sees = s.view_of(killer).seat_player(sf).unwrap();
    assert_eq!(
        (
            dire_sees.gold,
            dire_sees.reliable_gold,
            dire_sees.unreliable_gold()
        ),
        (None, None, None)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn death_recap_sources_damage_kinds_maxima_privacy_and_replay_parity() {
    let dagon = item("item_dagon");
    let (mut s, [sf, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::AXE).east(120),
        Seat::dire(HeroId::LINA)
            .offset(0, 350)
            .level(6)
            .skills(&[(AbilityId::DRAGON_SLAVE, 1), (AbilityId::LAGUNA_BLADE, 1)])
            .item(dagon),
    ])
    .with_replay_parity()
    .with_spectator()
    .build();

    let (alive_max_hp, alive_max_mana) = (s.view(sf).max_hp, s.view(sf).max_mana);
    assert!(s.player(sf).kit.is_none(), "no kit while alive");

    let mark = s.checkpoint();
    s.hero(sf).damage(50, DamageKind::Pure); // anonymous -> excluded from recap
    s.hero(axe).attack(sf).until_hit().stop();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_hit();
    s.hero(lina).use_item_on(dagon, sf).until_hit();
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, sf)
        .until_hit();
    if s.is_alive(sf) {
        s.hero(axe).attack(sf).until_death_of(sf);
    }

    let rad_player = s.player(sf);
    let kit = rad_player.kit.as_ref().expect("fallen hero carries kit");
    assert_eq!((kit.max_hp, kit.max_mana), (alive_max_hp, alive_max_mana));
    let recap = kit.recap.as_ref().expect("fallen hero carries recap");

    let log = s.events_for(sf).since(mark);
    let phys = log
        .damaged(sf)
        .kind(DamageKind::Physical)
        .positive()
        .total();
    let mag = log.damaged(sf).kind(DamageKind::Magical).positive().total();
    assert_eq!((recap.physical, recap.magical, recap.pure), (phys, mag, 0));
    assert_eq!(recap.total, phys + mag);

    let lina_row = recap
        .rows
        .iter()
        .find(|r| r.attacker == RecapAttacker::Hero(HeroId::LINA))
        .expect("Lina row present");
    assert!(
        lina_row
            .entries
            .iter()
            .any(|e| e.source == Inflictor::Ability(AbilityId::DRAGON_SLAVE))
    );
    assert!(
        lina_row
            .entries
            .iter()
            .any(|e| e.source == Inflictor::Item(dagon))
    );
    assert!(recap_has_hero(recap, HeroId::AXE));

    assert_eq!(s.view_of(axe).seat_player(sf).unwrap().kit, None);
    assert_eq!(s.view_of(lina).seat_player(sf).unwrap().kit, None);
    assert_eq!(
        s.full_view()
            .seat_player(sf)
            .unwrap()
            .kit
            .as_ref()
            .and_then(|k| k.recap.as_ref())
            .map(|r| r.total),
        Some(recap.total)
    );
    s.assert_all_replay_parity_since(mark);

    s.hero(sf).respawn();
    s.wait_respawn(sf);
    assert!(s.player(sf).kit.is_none(), "recap clears on respawn");
}

#[test]
fn death_recap_ten_second_window() {
    for (wait, expect_lina) in [(9.s(), true), (10.5.s(), false)] {
        let (mut s, [sf, axe, lina]) = recap_trio(0);
        s.hero(lina).attack(sf).until_hit().stop();
        s.advance(wait);
        s.hero(sf).set_pools(5, 100);
        s.hero(axe).attack(sf).until_death_of(sf);
        assert_eq!(
            recap_has_hero(&recap_of(&s, sf), HeroId::LINA),
            expect_lina,
            "Lina blow after {wait:?} should be counted={expect_lina}"
        );
    }
}

#[test]
fn death_recap_retains_prior_life_blows_within_ten_seconds() {
    let (mut s, [sf, axe, lina]) = recap_trio(50_000);
    s.hero(sf).set_pools(5, 100);
    s.hero(axe).attack(sf).until_death_of(sf);
    s.hero(sf).buyback();
    s.wait_respawn(sf);
    s.hero(sf).at(ARENA_WEST).set_pools(5, 100);
    s.hero(lina).attack(sf).until_death_of(sf);
    let recap = recap_of(&s, sf);
    assert!(recap_has_hero(&recap, HeroId::AXE));
    assert!(recap_has_hero(&recap, HeroId::LINA));
}

#[test]
fn death_recap_attributes_illusion_kill_to_owner_hero() {
    let (mut s, [sf, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::AXE).east(120).item("item_manta"),
    ])
    .build();
    let ill = s.spawn_manta_illusions(axe)[0];
    s.hero(axe).at(ARENA_EAST);
    s.hero(sf).set_pools(1, 100);
    s.unit(ill).attack(sf).until_death_of(sf);
    let recap = recap_of(&s, sf);
    assert_eq!(recap.killer.attacker, RecapAttacker::Hero(HeroId::AXE));
    assert!(
        recap
            .rows
            .iter()
            .any(|r| r.attacker == RecapAttacker::Hero(HeroId::AXE) && r.total > 0)
    );
}

#[test]
fn death_recap_records_lane_creep_killer_without_player() {
    let (mut s, [sf, _dire]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    let creep = s.spawn_wave_creep_at(sf, true, arena_east(90));
    let creep_pos = s.unit_view(creep).pos;
    s.hero(sf).at(offset(creep_pos, 70, 0)).set_pools(10, 100);
    let taken = s
        .measure(sf, |s| s.wait_death(sf))
        .damaged(sf)
        .positive()
        .total();
    let recap = recap_of(&s, sf);
    assert_eq!(recap.killer.player, None, "creep killer has no player");
    assert!(matches!(
        recap.killer.attacker,
        RecapAttacker::Unit {
            kind: UnitKind::CreepMelee,
            ..
        }
    ));
    assert!(recap.physical >= taken && taken > 0);
    assert_eq!(recap.total, recap.physical);
}
