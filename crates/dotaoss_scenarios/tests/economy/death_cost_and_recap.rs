//! Protocol-only E2E + view-contract + replay-parity tests for death cost, death time,
//! gold split (reliable vs unreliable), item sell-price projection, and death recap.

use dotaoss_core::item_def;
use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId, DamageKind, DeathRecap, HeroId, Inflictor, ItemId, RecapAttacker, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::SeatedBuilder;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, item, offset,
};

fn recap_of(s: &TestServer, seat: SeatHandle) -> DeathRecap {
    s.player(seat)
        .kit()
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
            foe_row.as_view().death_time()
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
    assert_eq!(s.view(sf).item(ItemId::BOOTS).sell_price(), Some(500));
    assert_eq!(
        s.seen_hero(killer, sf).item(ItemId::BOOTS).sell_price(),
        None,
        "enemy must not see sell_price"
    );

    s.advance(10.5.s());
    assert_eq!(s.view(sf).item(ItemId::BOOTS).sell_price(), Some(250));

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
            dire_sees.as_view().gold(),
            dire_sees.as_view().reliable_gold(),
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
    assert!(s.player(sf).kit().is_none(), "no kit while alive");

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
    let kit = rad_player.kit().expect("fallen hero carries kit");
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

    assert_eq!(s.view_of(axe).seat_player(sf).unwrap().kit(), None);
    assert_eq!(s.view_of(lina).seat_player(sf).unwrap().kit(), None);
    assert_eq!(
        s.full_view()
            .seat_player(sf)
            .unwrap()
            .kit()
            .and_then(|k| k.recap.as_ref())
            .map(|r| r.total),
        Some(recap.total)
    );
    s.assert_all_replay_parity_since(mark);

    s.hero(sf).respawn();
    s.wait_respawn(sf);
    assert!(s.player(sf).kit().is_none(), "recap clears on respawn");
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

fn price_of(item: ItemId) -> i32 {
    item_def(item).expect("item in catalog").cost
}

fn arena_sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ]
}

fn pregame<const N: usize>(ticks: u32, seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .no_creeps()
        .rule(move |r| r.pregame_ticks = dotaoss_proto::Ticks::new(ticks))
        .all_vision(true)
        .seats(seats)
}

fn pregame_pair(pregame_ticks: u32, rad_gold: Option<i32>) -> (TestServer, [SeatHandle; 2]) {
    let rad = match rad_gold {
        Some(g) => Seat::rad(HeroId::SHADOW_FIEND).gold(g),
        None => Seat::rad(HeroId::SHADOW_FIEND),
    };
    pregame(pregame_ticks, [rad, Seat::dire(HeroId::SHADOW_FIEND)]).build()
}

#[test]
fn death_gold_loss_charges_nw_over_40_from_unreliable_only_including_items() {
    use dotaoss_core::rules;
    use dotaoss_proto::ItemId;

    let blink = ItemId::BLINK_DAGGER;
    let cost = price_of(blink);
    let (mut s, [r, d]) = pregame_pair(900, Some(600 + cost));
    s.hero(r).buy(blink);
    assert!(s.player(r).gold() == 600 && s.view(r).has_item(blink));
    s.hero(d).destroy(r);
    assert_eq!(
        s.player(r).gold(),
        600 - (600 + cost) / rules::DEATH_GOLD_LOSS_SHARE
    );

    let (mut cs, [cr, cd]) = pregame_pair(900, Some(cost + 20));
    cs.hero(cr).buy(blink);
    assert_eq!(cs.player(cr).gold(), 20);
    cs.hero(cd).destroy(cr);
    assert_eq!(cs.player(cr).gold(), 0);
}

#[test]
fn dead_hero_identity_cooldowns_and_fountain_respawn() {
    use dotaoss_core::DEMO_ID;
    use dotaoss_core::SHADOW_FIEND;
    use dotaoss_core::fountain_landing_aim;
    use dotaoss_core::map_of;
    use dotaoss_core::rules;
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::Team;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [r, d]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .with_fog()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .level(7)
                .learn(Ab::RAZE_NEAR, 2)
                .gold(1000),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.hero(r).buy(ItemId::BOOTS);
    let r_id = s.view(r).id;
    s.hero(r)
        .at(rules::DEMO_LANE_CORNERS[1])
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.expect_cooldown(r, Ab::RAZE_NEAR);

    s.hero(r).suicide();
    assert!(!s.is_alive(r) && s.try_view(r).is_none());
    assert_eq!(s.player(r).unit, Some(r_id));
    assert!(s.player(r).kit().is_some());
    let d_of_r = s.view_of(d).seat_player(r).unwrap();
    assert!(d_of_r.unit.is_none() && d_of_r.kit().is_none() && !d_of_r.respawn_left.is_zero());

    s.wait_for_respawn(r, 35.s());
    assert_eq!(s.view(r).id, r_id);
    assert_eq!(
        s.view(r).pos,
        fountain_landing_aim(map_of(DEMO_ID), Team::Radiant)
    );
    assert_eq!(
        (s.view(r).hp, s.view(r).mana),
        (s.view(r).max_hp, s.view(r).max_mana)
    );
    assert_eq!(s.player(r).level, 7);
    assert!(s.view(r).has_item(ItemId::BOOTS));
    assert_eq!(
        s.view(r).move_speed,
        Fixed::from_int(SHADOW_FIEND.move_speed + 45)
    );
    assert!(s.view(r).ability_ready(Ab::RAZE_NEAR));
}

#[test]
fn neutral_creep_kill_enforces_minimum_26s_respawn_timer() {
    use dotaoss_proto::UnitKind as Uk;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [r, d]) = TestServer::arena(arena_sf_pair()).with_spectator().build();
    s.spawn_neutrals();
    let home = s
        .full_view()
        .units()
        .filter(|u| u.kind == Uk::CreepNeutral)
        .min_by_key(|u| u.pos.distance_squared(ARENA_WEST))
        .expect("a camp spawned")
        .pos;
    s.hero(r).at(offset(home, 80, 0)).set_pools(1, 0);
    let neut = s.require_unit(r, |u| u.kind == Uk::CreepNeutral);
    s.hero(r).attack(neut);
    s.wait_death(r);
    let r_wait = s.player(r).respawn_remaining();
    assert_eq!(
        r_wait,
        s.view_of(d).seat_player(r).unwrap().respawn_remaining()
    );
    assert!(r_wait >= 25.s() && r_wait <= 26.1.s());
}
