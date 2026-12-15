//! End-to-end tests for SoloMid (`map2`), match victory/draw conditions,
//! kill/assist attribution, gold/XP economy, net worth, respawns, fountain
//! invulnerability, numbered hero starts, and persistent hero counters.

use std::collections::BTreeSet;

use dotaoss_client::IssuedOrder;
use dotaoss_core::{
    DEMO_ID, DOTA_ID, HERO, SHADOW_FIEND, assist_gold, buyback_cost, fountain_landing_aim,
    hero_kill_xp, item_by_key, item_def, map_of, passive_gold_by, rules, wave_plan,
};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed,
    HeroId, ItemId, ItemSlot, Order, RulePreset, RuneKind, Target, Team, UnitKind as Uk, Vec2,
};
use dotaoss_replay::meta::{MetaRecord, Recorder, decode as decode_meta, stat};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatedBuilder, TestServer,
};

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn price_of(item: ItemId) -> i32 {
    item_def(item).expect("item in catalog").cost
}

fn match_info(s: &TestServer) -> dotaoss_proto::MatchInfo {
    match s.match_start_msg() {
        dotaoss_proto::ServerMsg::MatchStart { info } => info,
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

fn has_ev(
    s: &TestServer,
    seat: SeatHandle,
    cp: Checkpoint,
    f: impl Fn(&EventKind) -> bool,
) -> bool {
    s.events_for(seat).since(cp).find(f).is_some()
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
    IssuedOrder::hero(Order::Cheat { cheat })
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

fn spawn_melee(
    s: &mut TestServer,
    seat: SeatHandle,
    enemy: bool,
    pos: Vec2,
) -> dotaoss_testkit::UnitHandle {
    s.spawn_wave_creeps_at(seat, enemy, pos)
        .into_iter()
        .find(|&c| s.unit_view(c).kind == Uk::CreepMelee)
        .unwrap()
}

fn died_credit(
    s: &TestServer,
    seat: SeatHandle,
    cp: Checkpoint,
    victim: EntityId,
) -> (Option<EntityId>, u16) {
    s.events_for(seat)
        .since(cp)
        .all()
        .find_map(|e| match &e.kind {
            EventKind::Died {
                unit,
                credited_hero,
                assists,
                ..
            } if *unit == victim => Some((credited_hero.as_deref().copied(), *assists)),
            _ => None,
        })
        .unwrap()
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
            amount: 1000,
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
fn default_maps_spawn_expected_lane_wave_counts() {
    let plan = wave_plan(1);
    let per_side = (plan.melee + plan.ranged + plan.siege) as usize;
    for (map_id, lane_count) in [(DOTA_ID, 3usize), (DEMO_ID, 1usize)] {
        let (mut s, [r, _]) = TestServer::builder()
            .map(map_id)
            .preset(RulePreset::Default)
            .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(30))
            .all_vision(true)
            .seats(sf_pair())
            .build();
        s.wait_for_wave(r, Team::Radiant, 10.s());
        assert_eq!(
            s.lane_creeps(r, Team::Radiant).len() + s.lane_creeps(r, Team::Dire).len(),
            2 * lane_count * per_side
        );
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
                target: Target::Unit(t.id()),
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
    s.step_seat_orders(&[(r, sui), (d, sui)]);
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
fn creep_last_hit_allied_xp_split_and_deny_rules() {
    let (mut s, [r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(100),
        Seat::dire(HeroId::SHADOW_FIEND).at(offset(ARENA_WEST, 0, 200)),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(900))
    .build();

    let spot = offset(ARENA_WEST, 80, 120);
    let creep = spawn_melee(&mut s, r0, true, spot);
    let (g0, xp0, xp1) = (s.player(r0).gold(), s.player(r0).xp, s.player(r1).xp);
    s.hero(r0).destroy(creep);
    let paid = s.player(r0).gold() - g0;
    assert!((rules::MELEE_CREEP_BOUNTY.min..=rules::MELEE_CREEP_BOUNTY.max).contains(&paid));
    assert_eq!(s.player(r0).creep_score.unwrap().last_hits, 1);
    assert_eq!(
        (s.player(r0).xp - xp0, s.player(r1).xp - xp1),
        (rules::MELEE_CREEP_XP / 2, rules::MELEE_CREEP_XP / 2)
    );

    let own = spawn_melee(&mut s, r0, false, spot);
    let (g0_b, xp0_b, d_xp_b) = (s.player(r0).gold(), s.player(r0).xp, s.player(d0).xp);
    s.hero(r0).destroy(own);
    assert_eq!(
        (
            s.player(r0).creep_score.unwrap().denies,
            s.player(r0).gold(),
            s.player(r0).xp
        ),
        (1, g0_b, xp0_b)
    );
    assert_eq!(
        s.player(d0).xp - d_xp_b,
        rules::MELEE_CREEP_XP * rules::DENIED_XP_PCT / 100
    );
}

#[test]
fn hero_kill_bounty_first_blood_streak_and_assist_gold() {
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(150).level(4),
    ])
    .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(3000))
    .fixed_respawn(1.s())
    .build();
    let d_id = s.entity_of(r, d).unwrap();
    let (r_gold0, d_gold0) = (s.player(r).gold(), s.player(d).gold());
    let cp = s.checkpoint();
    s.hero(r).destroy(d);

    let (r_gain, d_loss) = (s.player(r).gold() - r_gold0, d_gold0 - s.player(d).gold());
    assert_eq!(d_loss, d_gold0 / rules::DEATH_GOLD_LOSS_SHARE);
    let killer_bounty = 100 + 40 + 135;
    let assist = assist_gold(
        d_gold0 - d_loss,
        1,
        i64::from(r_gold0 + killer_bounty),
        i64::from(d_gold0 - d_loss),
    );
    assert_eq!(r_gain, killer_bounty + assist);
    assert_eq!(
        (
            s.player(r).kills,
            s.player(r).creep_score.unwrap().last_hits
        ),
        (1, 0)
    );
    assert_eq!(s.player(r).xp, hero_kill_xp(s.player(d).xp, 0, 4));
    let died_bounty = s.events_for(r).since(cp).all().find_map(|e| match e.kind {
        EventKind::Died { unit, bounty, .. } if unit == d_id => bounty,
        _ => None,
    });
    assert_eq!(died_bounty, Some(r_gain));

    let respawn_d = |s: &mut TestServer| {
        s.wait_for_respawn(d, 3.s());
        break_fountain_invuln(s, d);
        s.hero(d).at(offset(ARENA_WEST, 150, 0));
    };
    for _ in 0..2 {
        respawn_d(&mut s);
        s.hero(r).destroy(d);
    }
    assert_eq!(s.player(r).kills, 3);
    respawn_d(&mut s);

    let (r_lvl, r_xp, d_xp0) = (s.player(r).level, s.player(r).xp, s.player(d).xp);
    s.hero(d).destroy(r);
    assert_eq!(
        s.player(d).xp - d_xp0,
        hero_kill_xp(r_xp, 3, i32::from(r_lvl))
    );
}

#[test]
fn passive_gold_and_xp_start_after_horn_continue_while_dead_and_pay_reliable_gold() {
    let (mut s, [r, d]) = TestServer::arena(arena_sf_pair())
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(300))
        .build();
    assert_eq!((s.player(r).gold(), s.player(d).gold()), (600, 600));
    s.advance(1.s());
    assert_eq!((s.player(r).gold(), s.player(r).xp), (600, 0));

    s.start_game();
    s.hero(d).destroy(r);
    assert!(!s.is_alive(r));
    let (g_dead, xp_dead) = (s.player(r).gold(), s.player(r).xp);
    s.advance(6.s());
    assert!(s.player(r).gold() >= g_dead + 8 && s.player(r).xp >= xp_dead + 4);
    assert_eq!(passive_gold_by(120 * rules::TICKS_PER_SECOND), 180);
    assert_eq!(passive_gold_by(240 * rules::TICKS_PER_SECOND), 360);

    // Passive gold is reliable (untouched by death gold loss).
    let (mut rs, [rr, rd]) = pregame_pair(0, None);
    rs.hero(rr)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert!(rs.player(rr).gold() <= 2);
    rs.advance(10.s());
    let before = rs.player(rr).gold();
    assert!(before >= 14);
    rs.hero(rd).destroy(rr);
    assert!(rs.player(rr).gold() >= before);
}

#[test]
fn death_gold_loss_charges_nw_over_40_from_unreliable_only_including_items() {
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
fn last_hits_and_objectives_pay_unreliable_gold_only() {
    let (mut s, [r, d]) = pregame_pair(900, None);
    s.hero(r)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert_eq!(s.player(r).gold(), 0);
    let r_pos = s.view(r).pos;
    let creep = s.spawn_wave_creeps_at(r, true, offset(r_pos, 120, 0))[0];
    s.hero(r).destroy(creep);
    let after_lh = s.player(r).gold();
    assert!(after_lh > 0);
    s.hero(d).destroy(r);
    assert!(s.player(r).gold() < after_lh);
}

#[test]
fn net_worth_and_buyback_track_half_price_sales_ground_items_and_charges() {
    let (mut s, [r, d]) = pregame(
        3000,
        [
            Seat::rad(HeroId::SHADOW_FIEND).gold(1200),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    )
    .with_spectator()
    .with_replay_parity()
    .build();
    s.hero(r).buy(ItemId::BOOTS);
    assert_eq!(s.player(r).current_net_worth, Some(1200));
    assert_eq!(
        s.full_view().seat_player(r).unwrap().current_net_worth,
        Some(1200)
    );
    assert_eq!(s.view_of(d).seat_player(r).unwrap().current_net_worth, None);

    s.start_game();
    s.advance(11.s());
    let (g0, nw0) = (s.player(r).gold(), s.player(r).current_net_worth.unwrap());
    s.hero(r).sell(ItemId::BOOTS);
    let refund = price_of(ItemId::BOOTS) * rules::SELL_PCT / 100;
    // Passive income pays at most one gold in the tick the sale takes.
    assert!((0..=1).contains(&(s.player(r).gold() - g0 - refund)));
    // The only non-item change, including any passive income, is the observed gold delta.
    assert_eq!(
        s.player(r).current_net_worth.unwrap(),
        nw0 - price_of(ItemId::BOOTS) + (s.player(r).gold() - g0)
    );

    // Owned ground item preserves owner's NW.
    s.hero(r).buy(ItemId::BOOTS);
    let nw_drop = s.player(r).current_net_worth.unwrap();
    let drop_pos = offset(s.view(r).pos, 50, 0);
    s.hero(r).drop_item(ItemId::BOOTS, drop_pos);
    s.wait_until(1.s(), "Boots dropped", |s| {
        !s.view(r).has_item(ItemId::BOOTS)
    });
    let nw_after = s.player(r).current_net_worth.unwrap();
    assert!((nw_drop..=nw_drop + 2).contains(&nw_after));

    // Consuming Iron Branch + 1 Tango charge reduces NW while keeping remaining charges.
    s.hero(r).buy(ItemId::TANGO).buy(ItemId::IRON_BRANCH);
    let nw_t = s.player(r).current_net_worth.unwrap();
    let tree_spot = offset(s.view(r).pos, 120, 0);
    s.hero(r)
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast();
    s.hero(r).use_item_on(ItemId::TANGO, tree_spot).until_cast();
    let nw_charge = s.player(r).current_net_worth.unwrap();
    assert!(
        nw_charge < nw_t
            && nw_charge >= nw_t - price_of(ItemId::IRON_BRANCH) - price_of(ItemId::TANGO)
    );

    let sampled_nw = record_meta(&s, true).iter().find_map(|rec| match rec {
        MetaRecord::Sample { stats, .. } => stats
            .iter()
            .find(|(k, _)| *k == stat::NET_WORTH)
            .map(|(_, v)| *v),
        _ => None,
    });
    assert_eq!(sampled_nw, Some(i64::from(nw_charge)));

    // Death + Buyback conserves gold.
    s.hero(r).add_gold(2000);
    let (nw_pre, g_pre) = (s.player(r).current_net_worth.unwrap(), s.player(r).gold());
    s.hero(r).suicide();
    let loss = nw_pre / rules::DEATH_GOLD_LOSS_SHARE;
    // Passive income pays at most one gold in the tick the death takes.
    assert!((0..=1).contains(&(s.player(r).gold() - (g_pre - loss))));
    let bb_cost = buyback_cost(nw_pre - loss);
    let g_bb = s.player(r).gold();
    s.hero(r).buyback();
    assert!(s.is_alive(r) && (0..=1).contains(&(s.player(r).gold() - (g_bb - bb_cost))));
}

#[test]
fn dead_hero_identity_cooldowns_and_fountain_respawn() {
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
    assert!(s.player(r).kit.is_some());
    let d_of_r = s.view_of(d).seat_player(r).unwrap();
    assert!(d_of_r.unit.is_none() && d_of_r.kit.is_none() && !d_of_r.respawn_left.is_zero());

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

#[test]
fn hero_xp_level_thresholds_and_level_30_at_66600() {
    let (mut s, [r, _]) = TestServer::arena(sf_pair())
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(900))
        .build();
    s.hero(r).experience(66_599);
    assert_eq!(s.player(r).level, 29);
    s.hero(r).experience(1);
    assert_eq!(s.player(r).level, 30);

    let increments = [
        0, 250, 400, 550, 800, 850, 925, 1050, 1150, 1225, 1300, 1375, 1450, 1525, 1600, 1675,
        1750, 1825, 1900, 2000, 2200, 2400, 2600, 2800, 3000, 4000, 5000, 6000, 7000, 8000,
    ];
    let mut total = 0;
    for (idx, inc) in increments.into_iter().enumerate() {
        total += inc;
        assert_eq!(rules::XP_THRESHOLDS[idx], total, "level {}", idx + 1);
    }
    assert_eq!(
        (hero_kill_xp(36_600, 0, 25), hero_kill_xp(60_000, 0, 29)),
        (4858, 4858)
    );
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

fn setup_risen_fountain_hero() -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [r, d]) = TestServer::builder()
        .no_creeps()
        .fixed_respawn(1.s())
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .gold(1000)
                .item(ItemId::IRON_BRANCH),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.expect_no_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(d).destroy(r);
    s.wait_for_respawn(r, 3.s());
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    assert!(s.view(r).is_invulnerable());
    (s, r, d)
}

#[test]
fn fountain_respawn_invulnerability_order_and_queue_rules() {
    // Shop, swap, sell, learn preserve FountainInvulnerable; Move breaks it.
    let (mut s, r, _) = setup_risen_fountain_hero();
    s.hero(r).buy(ItemId::TANGO);
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).move_item(ItemSlot(0), ItemSlot(1));
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).sell_slot(ItemSlot(1));
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).order(Order::Learn {
        slot: AbilitySlot(0),
    });
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).move_to(Vec2::ZERO);
    s.wait_effect_end(r, Ef::FOUNTAIN_INVULNERABLE);
    assert!(!s.view(r).is_invulnerable());

    // Queued Move also breaks FountainInvulnerable.
    let (mut s2, r2, _) = setup_risen_fountain_hero();
    s2.hero(r2).order_queued(Order::Move {
        target: Target::Pos(Vec2::ZERO),
    });
    s2.wait_effect_end(r2, Ef::FOUNTAIN_INVULNERABLE);
}

#[test]
fn fountain_respawn_invulnerability_linger_and_autoattack_suppression() {
    let (mut s, r, d) = setup_risen_fountain_hero();
    s.advance(200.ms());
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, offset(ARENA_WEST, 150, 0));
    s.unit(creep).hold();
    s.hero(d).at(offset(ARENA_EAST, 1500, 0)).hold();
    s.hero(r).cheat(Cheat::Teleport { at: ARENA_WEST });
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);

    let hp0 = s.unit_view(creep).hp;
    s.advance(1.s());
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    assert_eq!(
        s.unit_view(creep).hp,
        hp0,
        "risen hero must not auto-attack while untouchable"
    );

    s.wait_effect_end(r, Ef::FOUNTAIN_INVULNERABLE);
    s.wait_until(3.s(), "hero engages enemy after buff lifts", |s| {
        s.try_unit_view_for(r, creep).is_none_or(|c| c.hp < hp0)
    });
}

#[test]
fn arcane_rune_cast_rates_visible_to_allies_and_spectator_only() {
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(150),
    ])
    .with_spectator()
    .build();
    s.grant_rune(r, RuneKind::Arcane);
    s.wait_effect(r, Ef::RUNE_ARCANE);
    assert_eq!(s.view(r).cast_rates, Some((7_500, 7_000)));
    assert_eq!(
        s.full_view().seat_hero(r).unwrap().cast_rates,
        Some((7_500, 7_000))
    );
    assert_eq!(s.seen_hero(d, r).cast_rates, None);
}

#[test]
fn kill_credit_sole_damager_and_20s_expiry_window() {
    // 1. Sole hero damager -> Radiant creep finishes Dire hero -> credited to sole damager, 0 self-assist.
    let (mut s, [_r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(60),
        Seat::dire(HeroId::SHADOW_FIEND).east(120),
    ])
    .with_fog()
    .build();
    let (r1_dire_id, d0_id) = (s.entity_of(d0, r1).unwrap(), s.view(d0).id);
    s.hero(r1).attack(d0).until_hit().stop();
    s.create_creeps(r1, false, offset(ARENA_WEST, 120, 0));
    s.hero(r1).at(offset(ARENA_WEST, -1200, 0));
    s.hero(d0).set_pools(1, 0);
    let cp = s.checkpoint();
    s.wait_death(d0);
    assert_eq!((s.player(r1).kills, s.player(r1).assists), (1, 0));
    assert_eq!(died_credit(&s, d0, cp, d0_id), (Some(r1_dire_id), 0));

    // 2. After 20s window expires, creep finish has no credited hero and no assists.
    let (mut s2, [r0, d0]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SHADOW_FIEND).east(120),
    ])
    .build();
    let d0_rad_id = s2.entity_of(r0, d0).unwrap();
    s2.hero(r0)
        .attack(d0)
        .until_hit()
        .stop()
        .at(offset(ARENA_WEST, -1500, 0));
    s2.advance(21.s());
    s2.create_creeps(r0, false, offset(ARENA_WEST, 120, 0));
    s2.hero(d0).set_pools(1, 0);
    let cp = s2.checkpoint();
    s2.wait_death(d0);
    assert_eq!((s2.player(r0).kills, s2.player(r0).assists), (0, 0));
    assert_eq!(died_credit(&s2, r0, cp, d0_rad_id), (None, 0));
}

#[test]
fn kill_credit_shared_creep_finish_and_respawn_clears_stale_assists() {
    let (mut s, [r0, r1, d0]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::AXE).east(60),
        Seat::dire(HeroId::SHADOW_FIEND).east(140),
    ])
    .fixed_respawn(1.s())
    .build();
    let d0_rad_id = s.entity_of(r0, d0).unwrap();
    s.hero(r0).attack(d0).until_hit().stop();
    s.hero(r1).attack(d0).until_hit().stop();
    s.create_creeps(r1, false, offset(ARENA_WEST, 140, 0));
    s.hero(r0).at(offset(ARENA_WEST, -1200, 0));
    s.hero(r1).at(offset(ARENA_WEST, -1200, 100));
    s.hero(d0).set_pools(1, 0);
    let cp = s.checkpoint();
    s.wait_death(d0);

    assert_eq!(
        (
            s.player(r0).kills,
            s.player(r1).kills,
            s.player(r0).assists,
            s.player(r1).assists
        ),
        (0, 0, 1, 1)
    );
    assert_eq!(died_credit(&s, r0, cp, d0_rad_id), (None, 0b11));

    s.wait_for_respawn(d0, 3.s());
    break_fountain_invuln(&mut s, d0);
    s.hero(d0).at(offset(ARENA_WEST, 140, 0)).set_pools(1, 0);
    s.wait_until(5.s(), "d0 dies again to creep", |s| {
        s.player(d0).deaths == 2
    });
    assert_eq!((s.player(r0).assists, s.player(r1).assists), (1, 1));
}

#[test]
fn structure_destroyed_event_reports_kind_lane_tier_and_ranged() {
    let (mut s, [r, _]) = TestServer::arena(sf_pair())
        .immortal_structures(false)
        .build();
    let t1 = s.tower(r, Team::Dire, rules::LANE_MID, 1);
    let cp = s.checkpoint();
    s.hero(r).destroy(t1);
    let found = s.events_for(r).since(cp).all().find_map(|e| match e.kind {
        EventKind::StructureDestroyed {
            unit,
            kind,
            lane,
            tier,
            ranged,
            ..
        } if unit == t1.id() => Some((kind, lane, tier, ranged)),
        _ => None,
    });
    assert_eq!(
        found,
        Some((Uk::Tower, Some(rules::LANE_MID), Some(1), None))
    );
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

#[test]
fn duel_victory_and_scepter_synthesis_persist_through_death_and_aegis() {
    let (mut s, [lc, cm]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(120).level(1),
    ])
    .fixed_respawn(1.s())
    .build();
    s.hero(cm).set_pools(1, 0);
    s.hero(lc)
        .cast_on(Ab::DUEL, cm)
        .until_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(lc).item(ItemId::AEGIS);
    s.hero(cm).respawn();
    s.hero(cm).destroy(lc);
    s.wait_until(8.s(), "Aegis reincarnates LC", |s| s.is_alive(lc));
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(cm).destroy(lc);
    s.wait_for_respawn(lc, 3.s());
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    let (mut sa, [alc, axe, dire]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .fixed_respawn(1.s())
    .build();
    sa.hero(alc)
        .use_item_on("item_ultimate_scepter", axe)
        .until_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
    sa.hero(dire).destroy(alc);
    sa.wait_for_respawn(alc, 3.s());
    sa.expect_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
}

#[test]
fn roshan_scepter_auto_consumes_on_full_bag_and_stays_dropped_when_blessed() {
    let rs = item_by_key("item_ultimate_scepter_roshan").unwrap();
    let (mut s, [r, d]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(80),
    ])
    .build();
    for _ in 0..9 {
        s.hero(r).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(s.view(r).items.iter().flatten().count(), 9);

    let drop_pos = offset(ARENA_WEST, 50, 0);
    let drop_and_find = |s: &mut TestServer| -> EntityId {
        s.hero(d).item(rs).drop_item(rs, drop_pos);
        s.wait_for_loot(r, rs, 1.s())
    };
    let loot1 = drop_and_find(&mut s);
    s.hero(r).take(loot1);
    s.wait_until(3.s(), "Roshan Scepter auto-consumed", |s| {
        s.player(r).has_scepter_blessing()
    });
    assert!(s.view_of(r).loot.iter().all(|l| l.id != loot1));

    let loot2 = drop_and_find(&mut s);
    s.hero(r)
        .try_order(Order::Take {
            target: Target::Unit(loot2),
        })
        .allow_rejected();
    s.advance(500.ms());
    assert!(s.view_of(r).loot.iter().any(|l| l.id == loot2));
}

#[test]
fn clockwerk_eaten_chainmail_preserves_net_worth() {
    let (mut s, [cw, _]) = pregame(
        900,
        [
            Seat::rad(HeroId::RATTLETRAP).gold(2000),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
    )
    .build();
    let nw0 = s.player(cw).current_net_worth.unwrap();
    s.hero(cw)
        .buy(ItemId::CHAINMAIL)
        .use_item_on(ItemId::CHAINMAIL, cw)
        .until_cast();
    assert!(!s.view(cw).has_item(ItemId::CHAINMAIL));
    assert_eq!(s.player(cw).current_net_worth, Some(nw0));
}

#[test]
fn all_pick_timer_and_fallback_hero_base_hp() {
    assert_eq!(rules::PICK_SECS, 75);
    assert_eq!((rules::HERO_HP, HERO.max_hp), (200, 200));
}
