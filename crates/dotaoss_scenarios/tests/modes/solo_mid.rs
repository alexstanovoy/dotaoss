//! Solo Mid (map2) victory/draw rules, rule overrides, Ancient fall, match stats, and numbered hero starts.

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::DEMO_ID;
use dotaoss_core::DOTA_ID;
use dotaoss_core::rules;
use dotaoss_core::wave_plan;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::Cheat;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::EventKind;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::Order;
use dotaoss_proto::RulePreset;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind as Uk;
use dotaoss_replay::meta::MetaRecord;
use dotaoss_replay::meta::Recorder;
use dotaoss_replay::meta::decode as decode_meta;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::has_ev;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatedBuilder;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::offset;
use std::collections::BTreeSet;

fn match_info(s: &TestServer) -> dotaoss_proto::MatchInfo {
    match s.match_start_msg() {
        dotaoss_proto::ServerMsg::MatchStart { info } => *info,
        other => panic!("expected MatchStart, got {other:?}"),
    }
}

fn sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]
}

fn arena_sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ]
}

fn solomid<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats(seats)
}

fn record_meta(s: &TestServer, with_view: bool) -> Vec<MetaRecord> {
    let mut rec = Recorder::new();
    rec.start(&match_info(s));
    if with_view {
        rec.view(s.full_view().as_view());
    }
    decode_meta(&rec.finish())
        .expect("valid replay meta")
        .records
}

fn cheat_ord(cheat: Cheat) -> IssuedOrder {
    dotaoss_client_sdk::IssuedOrder::cheat(cheat)
}

fn break_fountain_invuln(s: &mut TestServer, seat: SeatHandle) {
    let pos = s.view(seat).pos;
    s.hero(seat).move_to(offset(pos, 50, 0));
    s.wait_effect_end(seat, Ef::FOUNTAIN_INVULNERABLE);
}

fn kill_and_respawn(s: &mut TestServer, killer: SeatHandle, victim: SeatHandle) {
    s.hero(killer).destroy(victim);
    s.wait_for_respawn(victim, 3.s());
    break_fountain_invuln(s, victim);
}

fn mid_t1(s: &TestServer, viewer: SeatHandle, team: Team) -> dotaoss_testkit::UnitHandle {
    s.tower(viewer, team, rules::LANE_MID, 1)
}

fn assert_simultaneous_draw(by_tower: [bool; 2]) {
    let (mut s, [r, d]) = solomid(arena_sf_pair()).fixed_respawn(1.s()).build();
    if !by_tower[0] {
        kill_and_respawn(&mut s, d, r);
    }
    if !by_tower[1] {
        kill_and_respawn(&mut s, r, d);
    }
    let pick = |s: &mut TestServer, atk, vic, team, tower: bool| {
        if tower {
            let t = mid_t1(s, atk, team);
            s.hero(atk).damage_on(t, 1000, DamageKind::Pure);
            t.id()
        } else {
            s.entity_of(atk, vic).unwrap()
        }
    };
    let r_target = pick(&mut s, d, r, Team::Radiant, by_tower[0]);
    let d_target = pick(&mut s, r, d, Team::Dire, by_tower[1]);
    let dmg = |target| {
        cheat_ord(Cheat::Damage {
            target: Target::Unit(target),
            amount: dotaoss_proto::CheatDamage::of::<1000>(),
            kind: DamageKind::Pure,
        })
    };
    s.step_seat_orders(&[(r, dmg(d_target)), (d, dmg(r_target))]);
    let (winner, _) = s.wait_for_match_over(1.s());
    assert_eq!(
        winner,
        Team::Neutral,
        "simultaneous loss ({by_tower:?}) must draw"
    );
}

#[test]
fn solomid_spawns_mid_only_waves_and_none_before_horn() {
    let (mut s, [r, _]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .immortal_structures(false)
        .with_spectator()
        .all_vision(true)
        .seats(sf_pair())
        .build();

    assert!(s.lane_creeps(r, Team::Radiant).is_empty() && s.lane_creeps(r, Team::Dire).is_empty());
    s.advance(10.s());
    assert!(s.lane_creeps(r, Team::Radiant).is_empty());

    let plan = wave_plan(1);
    let per_side = (plan.melee + plan.ranged + plan.siege) as usize;
    s.wait_for_wave(r, Team::Radiant, 40.s());
    let (rad_c, dire_c) = (
        s.lane_creeps(r, Team::Radiant),
        s.lane_creeps(r, Team::Dire),
    );
    assert_eq!((rad_c.len(), dire_c.len()), (per_side, per_side));
    for (wave, spawns) in [
        (&rad_c, rules::RADIANT_CREEP_SPAWNS),
        (&dire_c, rules::DIRE_CREEP_SPAWNS),
    ] {
        for &c in wave {
            let p = s.unit_view(c).pos;
            let closest = spawns
                .iter()
                .enumerate()
                .min_by_key(|(_, pos)| p.distance_squared(**pos))
                .unwrap();
            assert_eq!(closest.0, usize::from(rules::LANE_MID), "wave at {p:?}");
        }
    }
}

#[test]
fn solomid_first_death_respawns_and_second_death_loses() {
    for (loser_idx, winner) in [(0usize, Team::Dire), (1usize, Team::Radiant)] {
        let (mut s, seats) = solomid(arena_sf_pair()).fixed_respawn(2.s()).build();
        let (loser, killer) = (seats[loser_idx], seats[1 - loser_idx]);
        let loser_id = s.view(loser).id;

        s.hero(killer).destroy(loser);
        assert!(
            !s.is_match_over()
                && s.player(loser).deaths == 1
                && !s.player(loser).respawn_left.is_zero()
        );
        s.wait_for_respawn(loser, 4.s());
        assert_eq!(s.view(loser).id, loser_id);
        break_fountain_invuln(&mut s, loser);

        s.hero(killer).destroy(loser);
        let (w, stats) = s.wait_for_match_over(2.s());
        assert_eq!((w, stats.slots[loser_idx].deaths), (winner, 2));
    }
}

#[test]
fn solomid_hero_lives_are_counted_per_side_across_seats() {
    let (mut s, [r0, d0, r1]) = solomid([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        Seat::rad(HeroId::AXE).at(offset(ARENA_WEST, 0, 200)),
    ])
    .build();
    s.hero(d0).destroy(r1);
    assert!(!s.is_match_over());
    s.hero(d0).destroy(r0);
    let (winner, stats) = s.wait_for_match_over(2.s());
    assert_eq!(
        (winner, stats.slots[0].deaths, stats.slots[2].deaths),
        (Team::Dire, 1, 1)
    );
}

#[test]
fn solomid_first_mid_tower_loss_ends_with_public_structure_reason() {
    for (loser, winner) in [(Team::Radiant, Team::Dire), (Team::Dire, Team::Radiant)] {
        let (mut s, seats) = solomid(sf_pair()).build();
        let killer = seats[usize::from(winner == Team::Dire)];
        let t1 = mid_t1(&s, killer, loser);
        let cp = s.checkpoint();

        s.hero(killer).destroy(t1);
        let (w, stats) = s.wait_for_match_over(2.s());
        assert_eq!(
            (w, stats.slots[0].deaths, stats.slots[1].deaths),
            (winner, 0, 0)
        );
        for seat in seats {
            assert!(has_ev(&s, seat, cp, |ev| {
                matches!(ev, EventKind::StructureDestroyed { unit, team, .. } if *unit == t1.id() && *team == loser)
            }));
        }
    }
}

#[test]
fn solomid_side_tier_ones_stand_invulnerable_unlike_full_map() {
    let (mut solo, [sr, sd]) = solomid([
        Seat::rad(HeroId::LINA).level(25).items([ItemId::RAPIER; 2]),
        Seat::dire(HeroId::LINA)
            .level(25)
            .items([ItemId::RAPIER; 2]),
    ])
    .build();
    for (team, attacker) in [(Team::Dire, sr), (Team::Radiant, sd)] {
        for lane in [rules::LANE_TOP, rules::LANE_BOT] {
            let t = solo.tower(attacker, team, lane, 1);
            let snap = solo.unit_view(t);
            assert!(snap.is_invulnerable());
            let (t_pos, hp0) = (snap.pos, snap.hp);
            solo.hero(attacker).at(offset(t_pos, 350, 0));
            let res = solo.hero(attacker).try_order(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(t.id()),
            });
            solo.advance(1.s());
            assert!((!res.is_accepted() || solo.unit_view(t).hp == hp0) && !solo.is_match_over());
        }
    }

    let (mut full, [fr, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .items([ItemId::RAPIER; 3]),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .immortal_structures(false)
    .build();
    let top_t1 = full.tower(fr, Team::Dire, rules::LANE_TOP, 1);
    assert!(!full.unit_view(top_t1).is_invulnerable());
    let pos = full.unit_view(top_t1).pos;
    full.hero(fr).at(offset(pos, 350, 0)).attack(top_t1);
    full.wait_gone_within(top_t1, 15.s());
}

#[test]
fn solomid_immortal_structures_survive_sustained_damage() {
    let (mut s, [r, _]) = solomid([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .items([ItemId::RAPIER; 3]),
        Seat::dire(HeroId::SHADOW_FIEND),
    ])
    .immortal_structures(true)
    .build();
    let t1 = s.tower(r, Team::Dire, rules::LANE_MID, 1);
    let t1_pos = s.unit_view(t1).pos;
    let cp = s.checkpoint();
    s.hero(r).at(offset(t1_pos, 350, 0)).attack(t1);
    s.advance(8.s());
    assert!(has_ev(&s, r, cp, |ev| {
        matches!(ev, EventKind::Damaged { target, amount, .. } if *target == t1.id() && *amount > 0)
    }));
    assert!(s.unit_view(t1).hp >= 1 && !s.is_match_over());
}

#[test]
fn solomid_immortal_heroes_survive_lethal_blows() {
    let (mut s, [lion, cm]) = solomid([
        Seat::rad(HeroId::LION)
            .at(ARENA_WEST)
            .level(25)
            .learn(Ab::FINGER_OF_DEATH, 3),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(offset(ARENA_WEST, 300, 0))
            .level(1),
    ])
    .immortal_heroes(true)
    .build();

    for _ in 0..3 {
        s.hero(lion)
            .refresh()
            .cast_on(Ab::FINGER_OF_DEATH, cm)
            .until_cast();
        s.advance(1.s());
        // Kept at 1 health, then up to a second of her regeneration.
        let regen = s.view(cm).hp_regen.to_f32().ceil() as i32;
        assert!(s.is_alive(cm) && (1..=1 + regen).contains(&s.view(cm).hp));
        assert!(s.player(cm).deaths == 0 && !s.is_match_over());
    }
}

#[test]
fn solomid_courier_death_does_not_spend_hero_life() {
    let (mut s, [r, d]) = solomid(sf_pair()).build();
    let courier = s.courier(r).expect("Radiant courier");
    s.hero(d).destroy(courier);
    assert!(s.player(r).deaths == 0 && !s.is_match_over());
}

#[test]
fn solomid_death_limit_and_fixed_respawn_overrides() {
    let (mut s, [r, d]) = solomid([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST).level(20),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .death_limit(4)
    .fixed_respawn(5.s())
    .build();

    for death in 1..=3u16 {
        s.hero(d).destroy(r);
        assert_eq!(s.player(r).deaths, death);
        assert!(!s.is_match_over());
        let rem = s.player(r).respawn_remaining();
        assert!(rem > 4.s() && rem <= 5.1.s());
        s.advance(4.s());
        assert!(!s.is_alive(r));
        s.wait_for_respawn(r, 2.s());
        break_fountain_invuln(&mut s, r);
    }
    s.hero(d).destroy(r);
    let (winner, stats) = s.wait_for_match_over(2.s());
    assert_eq!((winner, stats.slots[0].deaths), (Team::Dire, 4));
}

#[test]
fn solomid_simultaneous_same_kind_losses_draw() {
    assert_simultaneous_draw([false, false]);
    assert_simultaneous_draw([true, true]);
}

#[test]
fn solomid_simultaneous_mixed_hero_tower_losses_draw() {
    assert_simultaneous_draw([true, false]);
    assert_simultaneous_draw([false, true]);
}

#[test]
fn solomid_simultaneous_first_hero_deaths_continue_match() {
    let (mut s, [r, d]) = solomid(arena_sf_pair()).build();
    let sui = cheat_ord(Cheat::Suicide);
    s.step_seat_orders(&[(r, sui.clone()), (d, sui)]);
    assert!(!s.is_match_over() && s.player(r).deaths == 1 && s.player(d).deaths == 1);
}

#[test]
fn solomid_continues_past_ten_and_twenty_minutes_and_resolves_victory() {
    let (mut s, [r, _]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .immortal_structures(false)
        .at_game_time(19 * 60 + 58)
        .with_replay_parity()
        .all_vision(true)
        .seats(sf_pair())
        .build();
    assert!(s.clock_secs() >= 19 * 60 + 55 && !s.is_match_over());

    let g0 = s.player(r).gold();
    s.advance(5.s());
    assert!(s.clock_secs() >= 20 * 60 + 2 && !s.is_match_over() && s.player(r).gold() > g0);

    s.hero(r).buy(ItemId::BOOTS);
    assert!(s.view(r).has_item(ItemId::BOOTS));
    let t1 = mid_t1(&s, r, Team::Dire);
    s.hero(r).destroy(t1);
    let (winner, _) = s.wait_for_match_over(2.s());
    assert!(winner == Team::Radiant && s.is_match_over());
}

#[test]
fn default_maps_do_not_end_on_tower_or_second_hero_death() {
    for map_id in [DOTA_ID, DEMO_ID] {
        let (r_spot, d_spot) = if map_id == DEMO_ID {
            (rules::DEMO_LANE_CORNERS[0], rules::DEMO_LANE_CORNERS[1])
        } else {
            (ARENA_WEST, ARENA_EAST)
        };
        let (mut s, [r, d]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).at(r_spot),
            Seat::dire(HeroId::SHADOW_FIEND).at(d_spot),
        ])
        .map(map_id)
        .immortal_structures(false)
        .fixed_respawn(1.s())
        .with_replay_parity()
        .build();
        for _ in 0..2 {
            kill_and_respawn(&mut s, d, r);
        }
        assert!(!s.is_match_over());
        let t1 = mid_t1(&s, r, Team::Dire);
        s.hero(r).destroy(t1);
        assert!(!s.is_match_over());
    }
}

#[test]
fn solomid_replay_parity_preserves_result_stats_and_rule_overrides() {
    let (mut s, [r, _]) = solomid(sf_pair())
        .death_limit(10)
        .fixed_respawn(10.s())
        .build();
    let cp0 = s.checkpoint();
    let t1 = mid_t1(&s, r, Team::Dire);
    s.hero(r).destroy(t1);
    let (winner, stats) = s.wait_for_match_over(2.s());
    assert!(winner == Team::Radiant && !stats.duration.is_zero());
    s.assert_all_replay_parity_since(cp0);

    let info = match_info(&s);
    assert_eq!(
        (info.rules.death_limit, info.rules.fixed_respawn_ticks),
        (10, Some(dotaoss_proto::Ticks::new(300)))
    );
    let records = record_meta(&s, false);
    let rules_rec = records
        .iter()
        .find_map(|rec| match rec {
            MetaRecord::MatchRules(r) => Some(r),
            _ => None,
        })
        .expect("MatchRules record");
    assert_eq!(
        (rules_rec.death_limit, rules_rec.fixed_respawn_ticks),
        (10, Some(300))
    );
}

#[test]
fn ancient_fall_wins_and_simultaneous_both_ancients_draw() {
    let (mut s, [r, _]) = TestServer::arena(sf_pair())
        .immortal_structures(false)
        .with_replay_parity()
        .build();
    let dire_anc = s.ancient(r, Team::Dire);
    let cp = s.checkpoint();
    s.hero(r).destroy(dire_anc);
    let (winner, _) = s.wait_for_match_over(2.s());
    assert_eq!(winner, Team::Radiant);
    assert!(has_ev(&s, r, cp, |ev| {
        matches!(ev, EventKind::StructureDestroyed { unit, kind: Uk::Ancient, .. } if *unit == dire_anc.id())
    }));

    let (mut ds, [dr, dd]) = TestServer::arena(sf_pair())
        .immortal_structures(false)
        .with_replay_parity()
        .build();
    let (r_anc, d_anc) = (
        ds.ancient(dd, Team::Radiant).id(),
        ds.ancient(dr, Team::Dire).id(),
    );
    let kill = |id| {
        cheat_ord(Cheat::Destroy {
            target: Target::Unit(id),
        })
    };
    ds.step_seat_orders(&[(dr, kill(d_anc)), (dd, kill(r_anc))]);
    let (draw_w, _) = ds.wait_for_match_over(1.s());
    assert_eq!(draw_w, Team::Neutral);
}

#[test]
fn match_stats_record_hero_and_structure_damage() {
    let (mut s, [r, d]) = solomid([
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST).level(10),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 300, 0))
            .level(10),
    ])
    .build();
    let t1 = mid_t1(&s, r, Team::Dire);
    let t1_pos = s.unit_view(t1).pos;
    s.hero(r).attack(d).until_hit().stop();
    s.hero(r).at(offset(t1_pos, 350, 0)).attack(t1).until_hit();
    s.hero(r).destroy(t1);
    let (winner, stats) = s.wait_for_match_over(2.s());
    assert!(
        winner == Team::Radiant
            && stats.slots[0].hero_damage > 0
            && stats.slots[0].structure_damage > 0
    );
    assert_eq!(stats.slots[1].structure_damage, 0);
}

#[test]
fn numbered_hero_starts_and_overflow_cycling() {
    let specs: Vec<_> = (0..10u8)
        .map(|i| {
            if i % 2 == 0 {
                Seat::rad(HeroId::SHADOW_FIEND)
            } else {
                Seat::dire(HeroId::SHADOW_FIEND)
            }
        })
        .collect();
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .fixed_respawn(1.s())
        .all_vision(true)
        .seats_vec(specs)
        .build();
    let mut starts = BTreeSet::new();
    for &seat in &seats {
        let p = s.view(seat).pos;
        assert!(starts.insert((p.x.raw, p.y.raw)));
    }
    let s0_start = s.view(seats[0]).pos;
    s.hero(seats[0]).at(ARENA_WEST);
    s.hero(seats[1]).destroy(seats[0]);
    s.wait_for_respawn(seats[0], 3.s());
    assert_eq!(s.view(seats[0]).pos, s0_start);

    let (s8, st8) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats_vec((0..8).map(|_| Seat::rad(HeroId::SHADOW_FIEND)).collect())
        .build();
    assert_ne!(s8.view(st8[5]).pos, s8.view(st8[6]).pos);
    for (overflow, numbered) in [(5, 4), (6, 3), (7, 2)] {
        let (base, nudged) = (s8.view(st8[numbered]).pos, s8.view(st8[overflow]).pos);
        assert!(nudged != base && nudged.within(base, rules::units(64)));
    }
}
