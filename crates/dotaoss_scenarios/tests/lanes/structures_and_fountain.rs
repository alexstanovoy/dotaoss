//! Towers, Buildings, Fountain, and Backdoor Protection E2E tests (verified against Dota 2 7.42a).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::rad;
use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::{DOTA_ID, barracks_ranged_at, fountain_pos, map_of, rules};
use dotaoss_proto::{
    AbilityId as Ab, CreepSide, CreepTier, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed,
    HeroId, ItemId, ModifierSpec, Order, ProjectileModel, Team, UnitKind as Uk, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Interval, Seat, SeatHandle, SeatedBuilder,
    SpawnModifier, SpawnSelector, TestServer, UnitHandle, arena_east, fixed,
};

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn sf_arena() -> SeatedBuilder<2> {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
}

fn spawn_dummy_hp(s: &mut TestServer, seat: SeatHandle, max_hp: i32) -> UnitHandle {
    let dummy = s.spawn_demo_dummy(seat);
    let spec = ModifierSpec {
        max_hp,
        ..ModifierSpec::NOMINAL
    };
    s.hero(seat).apply_modifier(dummy, spec, 60.s());
    dummy
}

fn has_backdoor(s: &TestServer, viewer: SeatHandle, unit: UnitHandle) -> bool {
    s.try_unit_view_for(viewer, unit).is_some_and(|u| {
        u.effects
            .iter()
            .any(|e| e.id == Ef::BACKDOOR_PROTECTION && e.time.is_none())
    })
}

fn mid_t1_pos(s: &TestServer, viewer: SeatHandle, team: Team) -> (UnitHandle, Vec2) {
    let t = s.tower(viewer, team, rules::LANE_MID, 1);
    (t, s.unit_view(t).pos)
}

fn bounty_trio() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::LINA).level(25).items([ItemId::RAPIER; 3]),
        Seat::rad(HeroId::AXE).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_structures(false)
    .build()
}

fn wait_aggro(s: &mut TestServer, viewer: SeatHandle, unit: UnitHandle, want: Option<EntityId>) {
    s.wait_until(2.s(), "tower aggro transitions", |srv| {
        srv.aggro_target(viewer, unit) == want
    });
}

fn assert_died_bounty(
    s: &TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    id: EntityId,
    want_bounty: i32,
    want_denied: Option<bool>,
) {
    let kind = s
        .events_for(seat)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == id))
        .map(|e| &e.kind);
    let seat_slot = s.player(seat).slot;
    let bounty: i32 = s
        .events_for(seat)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                to,
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty | dotaoss_proto::GoldWhy::Team,
                        ..
                    },
                from: Some(u),
                ..
            } if to == seat_slot && u == id => Some(amount),
            _ => None,
        })
        .sum();
    match kind {
        Some(EventKind::Died { denied, .. }) => {
            assert_eq!(bounty, want_bounty);
            if let Some(d) = want_denied {
                assert_eq!(*denied, d);
            }
        }
        other => panic!("expected Died(bounty={want_bounty}), got {other:?}"),
    }
}

fn assert_tower_tier_cadence(tier: u8, hp: i32, armor: i32, low: i32, high: i32) {
    let (mut s, [rad, _]) = sf_arena().immortal_structures(false).build();
    let tower = if tier == 4 {
        let t4s = s.tier4_towers(rad, Team::Radiant);
        s.hero(rad).destroy(t4s[1]);
        t4s[0]
    } else {
        s.tower(rad, Team::Radiant, rules::LANE_MID, tier)
    };
    let tv = s.unit_view(tower);
    let expected_armor = if tier == 4 { armor + 24 } else { armor };
    assert_eq!(
        (tv.kind, tv.max_hp, tv.armor),
        (Uk::Tower, hp, Fixed::from_int(expected_armor)),
        "tier {tier}"
    );
    let tpos = tv.pos;
    let dummy = spawn_dummy_hp(&mut s, rad, 15_000);
    let mark = s.checkpoint();
    s.unit(dummy).at(offset(tpos, 400, 0));
    let (tower_id, dummy_id) = (tower.id(), dummy.id());
    let is_shot = |ev: &EventKind| matches!(ev, EventKind::Damaged { source: Some(src), target, .. } if *src == tower_id && *target == dummy_id);
    let first_t = s
        .wait_event_within(rad, mark, 3.s(), "tower first shot", is_shot)
        .time;
    s.advance(30.5.s());
    let shots: Vec<(Duration, i32)> = s
        .events_for(rad)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                ..
            } if src == tower_id
                && target == dummy_id
                && e.time >= first_t
                && e.time <= first_t + 30.s() =>
            {
                Some((e.time, amount))
            }
            _ => None,
        })
        .collect();
    // 9/11 s apart, 37 shots fit in 30 s (the 37th after the first is due at 30.27 s).
    assert_eq!(shots.len() - 1, 36, "tier {tier}: got {}", shots.len() - 1);
    for (k, &(t, dmg)) in shots.iter().enumerate() {
        // The two shots are rounded independently onto the first available frame.
        // Subtracting their times leaves floor or ceil of k × 9/11 s at 30 Hz.
        let numerator = i32::try_from(k).unwrap() * 9 * 30;
        let frames = dotaoss_scenarios::frames(t - first_t);
        let schedule = numerator / 11..=(numerator + 10) / 11;
        assert!(
            schedule.contains(&frames),
            "tier {tier} shot {k} at {frames} frames outside {schedule:?}"
        );
        if k < 15 {
            assert!(
                (low..=high).contains(&dmg),
                "tier {tier} shot {k}: {dmg} not in {low}..={high}"
            );
        }
    }
    assert!(shots.iter().any(|&(_, d)| d == low) && shots.iter().any(|&(_, d)| d == high));
}

fn assert_t1_shots_to_kill(game_secs: u32, upgrades: u8, want_melee_hp: i32, want_ranged_hp: i32) {
    for (kind, want_hp, armor) in [
        (Uk::CreepMelee, want_melee_hp, 2),
        (Uk::CreepRanged, want_ranged_hp, 0),
    ] {
        let (mut s, [rad, _]) = sf_arena().at_game_time(game_secs).build();
        let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
        let tpos = s.unit_view(t1).pos;
        let creeps = s.spawn_wave_creeps_at(rad, true, offset(tpos, 350, 350));
        let victim = *creeps
            .iter()
            .find(|&&c| s.unit_view(c).kind == kind)
            .expect("creep of kind");
        for c in creeps {
            if c != victim {
                s.hero(rad).destroy(c);
            }
        }
        assert_eq!(
            (s.unit_view(victim).max_hp, s.unit_view(victim).armor),
            (want_hp, Fixed::from_int(armor))
        );
        let mark = s.checkpoint();
        s.wait_gone_within(victim, 15.s());
        let shots = s
            .events_for(rad)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::Damaged { source: Some(src), target, .. } if src == t1.id() && target == victim.id()))
            .count();
        let through = |roll: i32| roll * 100 / (100 + 6 * armor);
        let (least, most) = (
            (want_hp as usize).div_ceil(through(92) as usize),
            ((want_hp + 4) as usize).div_ceil(through(88) as usize),
        );
        assert!(
            (least..=most).contains(&shots),
            "{kind:?} (upgrades={upgrades}): {shots} not in {least}..={most}"
        );
    }
}

#[test]
fn buildings_match_742a_table_and_ranged_barracks_classification_is_positional() {
    let map = map_of(DOTA_ID);
    let (s, [rad, _]) = sf_arena().build();
    let mut seen = 0usize;
    for unit in s.view_of(rad).units() {
        let (armor, regen) = match (unit.kind, unit.max_hp) {
            (Uk::Ancient, 4500) => (23, 12),
            (Uk::Barracks, 2200) => (15, 5),
            (Uk::Barracks, 1300) => (9, 0),
            (Uk::Filler, 1000) => (10, 0),
            (Uk::Ancient | Uk::Barracks | Uk::Filler, hp) => {
                panic!("unexpected building stats: {:?} hp={hp}", unit.kind)
            }
            _ => continue,
        };
        assert_eq!(
            (unit.armor, unit.hp_regen.to_f32().round() as i32),
            (Fixed::from_int(armor), regen)
        );
        if unit.kind == Uk::Barracks {
            assert_eq!(
                barracks_ranged_at(map, unit.team, unit.pos),
                Some(unit.max_hp == 1300)
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 2 + 12 + 14);

    let mod_hp = ModifierSpec {
        max_hp: 17_000,
        ..ModifierSpec::NOMINAL
    };
    let (s2, [_, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .spawn_modifiers(vec![SpawnModifier::match_long(
            SpawnSelector::kind(Uk::Barracks),
            mod_hp,
        )])
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let mut ranged: Vec<Option<bool>> = s2
        .view_of(dire)
        .units()
        .filter(|u| u.kind == Uk::Barracks)
        .map(|u| barracks_ranged_at(map, u.team, u.pos))
        .collect();
    ranged.sort_unstable();
    assert_eq!(ranged, [[Some(false); 6], [Some(true); 6]].concat());
}

#[test]
fn fountain_omnidirectional_fire_rate_and_missile_model() {
    let map = map_of(DOTA_ID);
    let (rad_fnt, dire_fnt) = (
        fountain_pos(map, Team::Radiant),
        fountain_pos(map, Team::Dire),
    );
    let (mut s, [rad, _]) = sf_arena().build();
    for (idx, (dx, dy)) in [(1000, 0), (900, 450), (700, 700), (450, 900), (0, 1000)]
        .into_iter()
        .enumerate()
    {
        let dummy = spawn_dummy_hp(&mut s, rad, 15_000);
        let mark = s.checkpoint();
        s.unit(dummy).at(offset(rad_fnt, dx, dy));
        if idx == 0 {
            s.wait_until(1.s(), "fountain missile", |s| {
                s.view_of(rad)
                    .projectiles
                    .iter()
                    .any(|p| p.model == Some(ProjectileModel::Fountain) && p.team == Team::Radiant)
            });
        }
        s.wait_until(1.s(), "first fountain hit", |s| {
            s.events_for(rad).since(mark).damaged_unit(dummy.id()).any()
        });
        let first_t = s
            .events_for(rad)
            .since(mark)
            .damaged_unit(dummy.id())
            .times()[0];
        s.advance(2.s());
        let hits = s
            .events_for(rad)
            .since(mark)
            .damaged_unit(dummy.id())
            .times()
            .into_iter()
            .filter(|&t| t >= first_t && t < first_t + 2.s())
            .count();
        assert_eq!(hits, 14, "angle {idx}: 0.15s BAT yields 14 hits in 2.0s");
        s.unit(dummy).remove_hero();
        s.advance(0.5.s());
    }

    let (mut sd, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(offset(dire_fnt, -700, -700)),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .immortal_heroes(true)
    .build();
    let mark = sd.checkpoint();
    sd.wait_for_damage_on(rad, rad, 1.s());
    assert!(sd.events_for(rad).since(mark).damaged(rad).any());
}

#[test]
fn fountain_fury_swipes_stacks_splash_and_twelve_second_expiry() {
    let rad_fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let (mut s, [rad, dire]) = sf_arena().build();
    let near = offset(rad_fnt, 900, 0);
    let (d0, d1) = (
        spawn_dummy_hp(&mut s, rad, 20_000),
        spawn_dummy_hp(&mut s, rad, 20_000),
    );
    let mark = s.checkpoint();
    s.unit(d0).at(near);
    s.unit(d1).at(offset(near, 0, 200));
    s.advance(2.s());

    let log = s.events_for(dire).since(mark);
    let (d0_hits, d1_hits) = (
        log.damaged_unit(d0.id()).amounts(),
        log.damaged_unit(d1.id()).amounts(),
    );
    let (shot_u, splash_u, shots, splashes) =
        if d1_hits.iter().sum::<i32>() > d0_hits.iter().sum::<i32>() {
            (d1, d0, d1_hits, d0_hits)
        } else {
            (d0, d1, d0_hits, d1_hits)
        };
    assert!(
        shots.len() >= 10 && splashes.len() + 1 >= shots.len(),
        "{shots:?}"
    );
    for (idx, &dmg) in shots.iter().enumerate() {
        let stacks = idx as i32 + 1;
        assert!(
            (290 + stacks * 3..=310 + stacks * 3).contains(&dmg),
            "shot {stacks}: {dmg}"
        );
    }
    for (&sp, &full) in splashes.iter().zip(&shots) {
        // A quarter of the unrounded shot; the shot and the splash each round to whole health.
        assert_eq!(sp, (full + 3) / 4);
    }
    assert_eq!(
        s.unit_view(shot_u)
            .effect(Ef::FOUNTAIN_DAMAGE)
            .unwrap()
            .stacks,
        Some(shots.len() as u32)
    );
    s.expect_no_effect(splash_u, Ef::FOUNTAIN_DAMAGE);

    s.unit(shot_u).at(offset(rad_fnt, 3000, 0));
    s.unit(splash_u).at(offset(rad_fnt, 3000, 200));
    s.advance(3.s());
    let last_hit_t = s
        .events_for(dire)
        .since(mark)
        .damaged_unit(shot_u.id())
        .times()
        .into_iter()
        .max()
        .expect("hit");
    s.wait_for_effect_end(shot_u, Ef::FOUNTAIN_DAMAGE, 13.s());
    let elapsed = s.game_time().saturating_sub(last_hit_t);
    assert!(
        elapsed >= 11.9.s() && elapsed <= 12.2.s(),
        "held {elapsed:?}"
    );
}

#[test]
fn fountain_true_sight_1800u_bounds_and_shoots_near_wards() {
    let rad_fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(offset(rad_fnt, 2200, 0))
            .items([ItemId::OBSERVER_WARD; 4]),
    ])
    .with_fog()
    .immortal_heroes(true)
    .build();

    let mut far_spots = Vec::new();
    for want in [
        offset(rad_fnt, 2100, 0),
        offset(rad_fnt, 1720, 320),
        offset(rad_fnt, 1860, 320),
    ] {
        s.hero(dire).at(want);
        let at = s.view(dire).pos;
        s.hero(dire)
            .use_item_on(ItemId::OBSERVER_WARD, at)
            .until_cast();
        far_spots.push(at);
        s.advance(1.1.s());
    }
    assert!(
        far_spots[1].within(rad_fnt, rules::units(1808))
            && !far_spots[2].within(rad_fnt, rules::units(1808))
    );

    s.hero(rad).at(offset(far_spots[2], 120, 0));
    s.hero(dire).at(offset(far_spots[2], 40, 0));
    s.wait_until(0.5.s(), "plain sight reveals Dire", |s| {
        s.can_see(rad, dire)
    });

    let seen_near = |s: &TestServer, viewer, spot: Vec2, r: i32| {
        s.observer_wards(viewer, Team::Dire)
            .into_iter()
            .any(|w| s.unit_view(w).pos.within(spot, Fixed::from_int(r)))
    };
    assert!(
        !seen_near(&s, rad, far_spots[0], 30)
            && seen_near(&s, rad, far_spots[1], 30)
            && !seen_near(&s, rad, far_spots[2], 30)
    );

    let near_ward = Vec2::from_ints(2740, 3160);
    s.hero(dire)
        .at(Vec2::from_ints(3050, 3450))
        .use_item_on(ItemId::OBSERVER_WARD, near_ward)
        .until_cast();
    assert!(seen_near(&s, rad, near_ward, 80));
    s.hero(dire).at(offset(far_spots[2], 40, 0));
    s.wait_until(4.s(), "fountain shoots near ward", |s| {
        !seen_near(s, dire, near_ward, 80)
    });
    assert!(seen_near(&s, dire, far_spots[0], 80));
}

#[test]
fn tower_tier1_stats_damage_range_and_non_drifting_cadence() {
    assert_tower_tier_cadence(1, 1800, 12, 88, 92);
}

#[test]
fn tower_tier2_stats_damage_range_and_non_drifting_cadence() {
    assert_tower_tier_cadence(2, 2500, 16, 170, 174);
}

#[test]
fn tower_tier3_stats_damage_range_and_non_drifting_cadence() {
    assert_tower_tier_cadence(3, 2500, 16, 170, 174);
}

#[test]
fn tower_tier4_stats_damage_range_and_non_drifting_cadence() {
    assert_tower_tier_cadence(4, 2600, 21, 170, 174);
}

#[test]
fn tower_t1_kill_and_5v5_deny_bounties_match_742a() {
    let (mut s, [striker, ally, enemy]) = bounty_trio();
    let (t1, t1_pos) = mid_t1_pos(&s, striker, Team::Dire);
    s.hero(striker).at(offset(t1_pos, -300, -300));
    let before = [striker, ally, enemy].map(|h| s.player(h).gold());
    let mark = s.checkpoint();
    s.hero(striker).attack(t1);
    s.wait_gone_within(t1, 12.s());
    assert_eq!(
        [striker, ally, enemy].map(|h| s.player(h).gold() - before[h.index()]),
        [175, 75, 0]
    );
    assert_died_bounty(&s, striker, mark, t1.id(), 175, Some(false));

    let mut specs: Vec<_> = (0..5)
        .map(|_| Seat::rad(HeroId::LINA).level(25).items([ItemId::RAPIER; 3]))
        .collect();
    specs.extend((0..5).map(|_| {
        Seat::dire(HeroId::LINA)
            .level(25)
            .items([ItemId::RAPIER; 2])
    }));
    let (mut s5, seats) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats_vec(specs)
        .build();
    let (rad, denier) = (seats[0], seats[5]);
    let (t1, t1_pos) = mid_t1_pos(&s5, denier, Team::Dire);
    s5.hero(rad).at(offset(t1_pos, -300, -300)).attack(t1);
    s5.hero(denier).at(offset(t1_pos, 300, 300));
    s5.wait_until(12.s(), "T1 in deny range", |s| s.unit_view(t1).hp < 180);
    s5.hero(rad).stop().at(ARENA_WEST);
    let before: Vec<i32> = seats.iter().map(|&h| s5.player(h).gold()).collect();
    let mark = s5.checkpoint();
    s5.hero(denier).attack(t1);
    s5.wait_gone_within(t1, 5.s());
    let delta: Vec<i32> = seats
        .iter()
        .enumerate()
        .map(|(i, &h)| s5.player(h).gold() - before[i])
        .collect();
    assert_eq!(delta, vec![37; 10]);
    assert_eq!(
        (
            delta[..5].iter().sum::<i32>(),
            delta[5..].iter().sum::<i32>()
        ),
        (185, 185)
    );
    assert_died_bounty(&s5, denier, mark, t1.id(), 37, Some(true));
}

#[test]
fn barracks_melee_and_ranged_kill_bounties_match_742a() {
    for (ranged, team_share) in [(false, 125), (true, 100)] {
        let (mut s, [striker, ally, enemy]) = bounty_trio();
        for tier in 1..=3 {
            let t = s.tower(striker, Team::Dire, rules::LANE_MID, tier);
            s.hero(striker).destroy(t);
        }
        let rax = s.barracks(striker, Team::Dire, rules::LANE_MID, ranged);
        let rpos = s.unit_view(rax).pos;
        s.create_creeps(striker, false, offset(rpos, -250, -250));
        s.hero(striker).at(offset(rpos, -300, -300));
        s.wait_until(1.s(), "backdoor drops", |s| !has_backdoor(s, striker, rax));
        let before = [striker, ally, enemy].map(|h| s.player(h).gold());
        let mark = s.checkpoint();
        s.hero(striker).attack(rax);
        s.wait_gone_within(rax, 15.s());
        assert_eq!(
            [striker, ally, enemy].map(|h| s.player(h).gold() - before[h.index()]),
            [team_share + 100, team_share, 0]
        );
        assert_died_bounty(&s, striker, mark, rax.id(), team_share + 100, None);
    }
}

#[test]
fn tier_one_tower_shots_to_kill_creeps_before_upgrade() {
    assert_t1_shots_to_kill(10, 0, 550, 300);
}

#[test]
fn tier_one_tower_shots_to_kill_creeps_after_first_upgrade() {
    assert_t1_shots_to_kill(460, 1, 562, 312);
}

#[test]
fn tower_aggro_drops_out_of_reach_and_deaggro_cooldown_500u_trigger() {
    let (mut s, [rad, dire]) = TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)])
        .with_fog()
        .at_game_time(10)
        .immortal_heroes(true)
        .build();
    let (t1, tpos) = mid_t1_pos(&s, dire, Team::Dire);
    s.hero(rad).at(offset(tpos, -300, -300));
    s.hero(dire).at(offset(tpos, -700, -700));
    let rad_id = s.entity_of(dire, rad);
    wait_aggro(&mut s, dire, t1, rad_id);
    s.hero(rad).move_to(offset(tpos, -1400, -1400));
    s.wait_until(4.s(), "tower drops hero", |s| {
        s.aggro_target(dire, t1).is_none()
    });
    assert!(s.can_see(dire, rad));

    let (mut s2, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_heroes(true)
    .build();
    let (t1, tpos) = mid_t1_pos(&s2, dire, Team::Dire);
    let siege = s2.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        Uk::CreepSiege,
        CreepTier::Normal,
        ARENA_WEST,
    );
    s2.unit(siege).hold();
    s2.hero(rad).at(offset(tpos, -300, 0)).hold();
    s2.hero(dire).at(offset(tpos, 1000, 0)).hold();
    let (rad_id, siege_id) = (
        s2.entity_of(dire, rad),
        s2.try_unit_view_for(dire, siege).map(|u| u.id),
    );
    let tap_siege = |s: &mut TestServer| {
        s.hero(rad).attack(siege);
        s.hero(rad).stop();
    };
    wait_aggro(&mut s2, dire, t1, rad_id);
    s2.unit(siege).at(offset(tpos, -600, 0)).hold();
    tap_siege(&mut s2);
    wait_aggro(&mut s2, dire, t1, siege_id);

    s2.advance(0.3.s());
    s2.hero(rad).attack(dire);
    wait_aggro(&mut s2, dire, t1, rad_id);
    tap_siege(&mut s2);
    s2.advance(150.ms());
    assert_eq!(s2.aggro_target(dire, t1), rad_id);

    s2.advance(2.6.s());
    s2.hero(rad).at(offset(tpos, -650, 0));
    assert_eq!(s2.aggro_target(dire, t1), rad_id);
    tap_siege(&mut s2);
    wait_aggro(&mut s2, dire, t1, siege_id);

    s2.advance(3.1.s());
    s2.hero(rad).attack(dire);
    s2.advance(200.ms());
    assert_eq!(s2.aggro_target(dire, t1), siege_id);
    s2.hero(rad).at(offset(tpos, -450, 0));
    s2.advance(3.1.s());
    s2.hero(rad).attack(dire);
    wait_aggro(&mut s2, dire, t1, rad_id);
}

#[test]
fn tower_aggro_same_tick_race_and_shadow_dance_immunity() {
    let (mut s, [hero_a, hero_b, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SLARK).level(6).learn(Ab::SHADOW_DANCE, 1),
        Seat::dire(HeroId::AXE),
    ])
    .with_fog()
    .immortal_heroes(true)
    .build();
    let (t1, tpos) = mid_t1_pos(&s, dire, Team::Dire);
    let ally_creep = s.spawn_wave_creeps_at(hero_a, false, offset(tpos, -220, 0))[0];
    s.hero(hero_a).at(offset(tpos, -300, 0)).hold();
    s.hero(hero_b).at(offset(tpos, -400, 0)).hold();
    s.hero(dire).at(offset(tpos, 250, 0)).hold();

    let (a_id, b_id) = (s.entity_of(dire, hero_a), s.entity_of(dire, hero_b));
    s.hero(hero_a).attack(dire);
    wait_aggro(&mut s, dire, t1, a_id);
    let dire_id = s.entity_of(hero_b, dire).expect("dire");
    let creep_id = s.try_unit_view_for(hero_a, ally_creep).expect("creep").id;
    let atk = |u| {
        IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(u),
        })
    };
    s.step_seat_orders(&[(hero_a, atk(creep_id)), (hero_b, atk(dire_id))]);
    s.advance(100.ms());
    assert_eq!(s.aggro_target(dire, t1), b_id);

    s.hero(hero_b).stop();
    s.advance(3.1.s());
    s.hero(hero_a).attack(dire);
    wait_aggro(&mut s, dire, t1, a_id);
    s.hero(hero_b).cast(Ab::SHADOW_DANCE).until_cast();
    assert!(!s.can_see(dire, hero_b));
    s.hero(hero_b).attack(dire);
    s.advance(200.ms());
    assert_eq!(s.aggro_target(dire, t1), a_id);
}

#[test]
fn tower_aggro_priority_follows_live_742a_tiers() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_heroes(true)
    .build();
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    let origin = s.unit_view(t1).pos;

    let ally_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, ARENA_WEST);
    let mut spawn_dire = |kind| {
        let u = s.spawn_demo_lane_creep(dire, Team::Dire, kind, CreepTier::Normal, ARENA_EAST);
        s.unit(u).hold();
        u
    };
    let (p1, p2, p3, p4, p5) = (
        spawn_dire(Uk::CreepMelee),
        spawn_dire(Uk::CreepSiege),
        spawn_dire(Uk::CreepMelee),
        spawn_dire(Uk::CreepMelee),
        spawn_dire(Uk::CreepSiege),
    );
    let p6 = s.courier(dire).expect("Dire courier");
    s.unit(p6).at(ARENA_EAST).hold();
    s.advance(3.2.s());

    s.hero(rad).at(offset(origin, 460, 80)).hold();
    s.unit(ally_creep).at(offset(origin, 380, 80)).hold();
    s.unit(p1).at(offset(origin, 460, 0)).attack(rad);
    s.unit(p2).at(offset(origin, 420, 0)).attack(t1);
    s.unit(p3).at(offset(origin, 380, 0)).attack(ally_creep);
    s.unit(p4).at(offset(origin, 340, 0)).hold();
    s.unit(p5).at(offset(origin, 300, 0)).hold();
    s.unit(p6).at(offset(origin, -240, 0)).hold();

    for expected in [p1, p2, p3, p4, p5, p6] {
        let want_id = Some(s.try_unit_view_for(rad, expected).expect("tier unit").id);
        wait_aggro(&mut s, rad, t1, want_id);
        s.hero(rad).destroy(expected);
    }
}

#[test]
fn backdoor_protection_tiers_damage_reduction_heal_rate_and_creep_linger() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST).level(20).items([
            "item_manta",
            "item_reaver",
            "item_reaver",
            "item_reaver",
        ]),
    ])
    .immortal_structures(false)
    .build();

    let (t1, t2, t3) = (
        s.tower(rad, Team::Radiant, rules::LANE_MID, 1),
        s.tower(rad, Team::Radiant, rules::LANE_MID, 2),
        s.tower(rad, Team::Radiant, rules::LANE_MID, 3),
    );
    for side in [rad, dire] {
        assert!(
            !has_backdoor(&s, side, t1) && has_backdoor(&s, side, t2) && has_backdoor(&s, side, t3)
        );
    }

    s.hero(dire).destroy(t1);
    let t2_pos = s.unit_view(t2).pos;
    s.hero(dire)
        .at(offset(t2_pos, 220, 0))
        .attack(t2)
        .until_hit()
        .stop();
    let after_hit = s.unit_view(t2).hp;
    assert!(after_hit < s.unit_view(t2).max_hp);
    s.advance(1.s());
    let healed = s.unit_view(t2).hp - after_hit;
    // 90 health a second, up to the maximum.
    assert_eq!(
        healed,
        rules::BACKDOOR_HEAL_PER_SECOND.min(s.unit_view(t2).max_hp - after_hit)
    );

    s.hero(dire).destroy(t2).destroy(t3);
    let rax = s.barracks(rad, Team::Radiant, rules::LANE_MID, false);
    let rpos = s.unit_view(rax).pos;
    assert!(has_backdoor(&s, rad, rax) && has_backdoor(&s, dire, rax));

    s.hero(dire).at(offset(rpos, 220, 0));
    let illus = s.spawn_manta_illusions(dire);
    let illu = illus[0];
    s.unit(illu).at(offset(rpos, 220, 40)).stop();
    s.hero(rad).destroy(illus[1]);

    let hit_rax = |s: &mut TestServer, is_hero: bool| -> i32 {
        let mark = s.checkpoint();
        let src = if is_hero {
            s.hero(dire).attack(rax).until_hit().stop();
            s.view(dire).id
        } else {
            s.unit(illu).attack(rax).until_hit().stop();
            illu.id()
        };
        s.events_for(dire)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(u),
                    target,
                    amount,
                    ..
                } if u == src && target == rax.id() => Some(amount),
                _ => None,
            })
            .expect("attack hit rax")
    };

    let (prot_hero, prot_illu) = (hit_rax(&mut s, true), hit_rax(&mut s, false));
    s.wait_until(6.s(), "BD heals rax", |s| {
        s.unit_view(rax).hp == s.unit_view(rax).max_hp
    });

    let mark = s.checkpoint();
    s.hero(dire).damage_on(rax, 400, DamageKind::Physical);
    let held_spell = s
        .events_for(dire)
        .since(mark)
        .damaged_unit(rax.id())
        .amounts()[0];

    s.create_creeps(dire, false, offset(rules::RADIANT_ANCIENT_POS, 600, 0));
    s.wait_until(1.s(), "creep drops BD", |s| !has_backdoor(s, dire, rax));

    let (open_hero, open_illu) = (hit_rax(&mut s, true), hit_rax(&mut s, false));
    // Manta copies base damage, excluding item attack bonuses. Apply the image's
    // 33% output and 40% structure factor, then hero vs building (50%), armor
    // and backdoor protection (50% for heroes and 25% for illusions).
    let armor = s.unit_view(rax).armor;
    let check = |unit: &dotaoss_proto::UnitView, ill: bool, open: i32, protected: i32| {
        let hit = |raw, bd| {
            let damage = dotaoss_core::Damage::whole(raw);
            let damage = if ill {
                damage.percent(33).percent(40)
            } else {
                damage
            };
            damage
                .percent(50)
                .mitigate(DamageKind::Physical, armor, 0)
                .percent(bd)
                .ceil()
        };
        for (value, bd) in [(open, 100), (protected, if ill { 25 } else { 50 })] {
            assert!(
                (hit(unit.attack_damage_min, bd)..=hit(unit.attack_damage_max, bd))
                    .contains(&value),
                "{value} with {bd}%"
            );
        }
    };
    check(s.view(dire).as_view(), false, open_hero, prot_hero);
    check(s.unit_view(illu).as_view(), true, open_illu, prot_illu);

    let mark = s.checkpoint();
    s.hero(dire).damage_on(rax, 400, DamageKind::Physical);
    let open_spell = s
        .events_for(dire)
        .since(mark)
        .damaged_unit(rax.id())
        .amounts()[0];
    assert_eq!(held_spell, (open_spell + 1) / 2);
    let hp_unprot = s.unit_view(rax).hp;
    s.advance(1.s());
    assert!(s.unit_view(rax).hp < s.unit_view(rax).max_hp && s.unit_view(rax).hp <= hp_unprot + 10);

    s.kill_creeps(CreepSide::Dire);
    s.advance(15.s());
    assert!(!has_backdoor(&s, dire, rax));
    s.wait_until(1.5.s(), "BD re-arms", |s| has_backdoor(s, dire, rax));
}

#[test]
fn t4_tower_armor_scales_with_standing_allied_barracks() {
    let (mut s, [axe, sven]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)])
            .immortal_structures(false)
            .build();
    assert_eq!(
        s.find_units(axe, |u| u.kind == Uk::Barracks && u.team == Team::Radiant)
            .len(),
        6
    );
    let t4 = s.tier4_towers(axe, Team::Radiant)[0];
    assert_eq!(s.unit_view(t4).armor, Fixed::from_int(45));
    let rax = s.require_unit(sven, |u| u.kind == Uk::Barracks && u.team == Team::Radiant);
    s.hero(sven).destroy(rax);
    s.wait_until(0.5.s(), "T4 armor drops to 41", |s| {
        s.unit_view(t4).armor == Fixed::from_int(41)
    });
}

/// Siege creep vs Dire mid Tier 1 Tower applies 250% Reinforced scaling against 12 armor
/// (35..46 * 2.5 / 1.72 = 50.87..66.86 -> 50..=67; verified identical on live Dota 7029).
#[test]
fn siege_creep_vs_tower_damage() {
    use dotaoss_proto::CreepTier;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_proto::UnitKind;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::offset;

    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .build();
    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        offset(t1_pos, -250, 0),
    );
    let dmg = s
        .measure(rad, |s| {
            s.unit(siege).attack(dire_t1).until_hit();
        })
        .damaged(dire_t1)
        .by_source(siege.id())
        .total();
    // Dire mid T1 has 12 armor -> multiplier = 1 - (0.06*12)/(1 + 0.06*12) = 1/1.72.
    // Siege creep `AttackDamageMin..Max` 35..46 * 2.5 / 1.72 = 50.87..66.86: whole 50..=67.
    assert!(
        (50..=67).contains(&dmg),
        "expected 250% Siege vs T1 damage in 50..=67, got {dmg}"
    );
}

#[test]
fn radiant_base_spot_west_of_mid_tier_three_gets_tower_armor() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let own = s.observe(pudge).armor.into_inner();
    // Dota world (-3900, -3500): the tower aura's +5 armor applies there in Dota too.
    s.hero(pudge).at(Vec2::from_ints(4292, 4692));
    s.advance(1.s());
    s.observe(pudge).armor.assert_eq(own + fixed!(5));
}

/// Dota disarms a respawned hero during fountain protection. The protection in
/// `crates/dotaoss_server/src/game/systems/stats.rs:4138` sets only invulnerability.
#[test]
fn dotaoss_bug_fountain_respawn_protection_disarms_the_hero() {
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [antimage, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).passive(),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .build();
    s.hit(sven, antimage, 5000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(antimage).alive.assert_false();
    s.hero(antimage).respawn();
    s.wait_respawn(antimage);
    s.advance(166.ms());
    s.observe(antimage).invulnerable.assert_true();
    s.observe(antimage).disarmed.assert_true();
    s.observe(antimage).ethereal.assert_true();
}

#[test]
fn fountain_invulnerable_persists_across_buy_learn_swap_and_glyph() {
    use dotaoss_core::DOTA_ID;
    use dotaoss_proto::AbilitySlot;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::ItemSlot;
    use dotaoss_proto::Order;
    use dotaoss_proto::StatusFlags;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([Seat::rad(HeroId::AXE).gold(2000), Seat::dire(HeroId::SVEN)])
        .build();
    s.advance(271.s());
    s.hero(sven).destroy(axe);
    s.wait_for_death(axe, 1.s());
    s.hero(axe).respawn();
    s.wait_for_respawn(axe, 1.s());
    s.expect_status(axe, StatusFlags::INVULNERABLE);
    s.hero(axe).buy(ItemId::IRON_BRANCH).order(Order::Learn {
        slot: AbilitySlot::of::<0>(),
    });
    let br = s.view(axe).slot_of(ItemId::IRON_BRANCH).unwrap();
    s.hero(axe)
        .order(Order::Swap {
            from: br,
            to: ItemSlot::of::<4>(),
        })
        .seat_order(dotaoss_proto::SeatOrder::Glyph);
    s.expect_status(axe, StatusFlags::INVULNERABLE);
}

#[test]
fn dire_fountain_rejuvenation_aura_reaches_1340u() {
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::pt;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let df = s.unit_view(s.fountain(sven, Team::Dire)).pos;
    s.hero(sven).at(df + pt(-947, -947));
    s.advance(400.ms());
    s.expect_effect(sven, EffectId::FOUNTAIN);
}

fn sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]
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
    use dotaoss_proto::AbilitySlot;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::ItemId;
    use dotaoss_proto::ItemSlot;
    use dotaoss_proto::Order;
    use dotaoss_proto::Vec2;

    // Shop, swap, sell, learn preserve FountainInvulnerable; Move breaks it.
    let (mut s, r, _) = setup_risen_fountain_hero();
    s.hero(r).buy(ItemId::TANGO);
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<1>());
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).sell_slot(ItemSlot::of::<1>());
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).order(Order::Learn {
        slot: AbilitySlot::of::<0>(),
    });
    s.expect_effect(r, Ef::FOUNTAIN_INVULNERABLE);
    s.hero(r).move_to(Vec2::ZERO);
    s.wait_effect_end(r, Ef::FOUNTAIN_INVULNERABLE);
    assert!(!s.view(r).is_invulnerable());

    // Queued Move also breaks FountainInvulnerable.
    let (mut s2, r2, _) = setup_risen_fountain_hero();
    s2.hero(r2).order_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(Vec2::ZERO),
    });
    s2.wait_effect_end(r2, Ef::FOUNTAIN_INVULNERABLE);
}

#[test]
fn fountain_respawn_invulnerability_linger_and_autoattack_suppression() {
    use dotaoss_proto::Cheat;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::Team;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::offset;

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
fn structure_destroyed_event_reports_kind_lane_tier_and_ranged() {
    use dotaoss_core::rules;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::Team;
    use dotaoss_proto::UnitKind as Uk;
    use dotaoss_testkit::TestServer;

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

/// Parity contract (code audit): Tier 4 towers receive `+4` Barracks Reinforcement armor per
/// standing allied barracks: 21 base + 24 = 45 with all 6 standing, and 41 once one has fallen.
#[test]
fn tier4_tower_drops_barracks_reinforcement_armor_when_allied_barracks_falls() {
    let (mut s, [striker, _ally, enemy]) = bounty_trio();
    for tier in 1..=3 {
        let t = s.tower(striker, Team::Dire, rules::LANE_MID, tier);
        s.hero(striker).destroy(t);
    }
    let t4s = s.tier4_towers(enemy, Team::Dire);
    assert_eq!(t4s.len(), 2, "control: both Dire Tier 4 towers exist");
    let t4 = t4s[0];
    assert_eq!(
        s.try_unit_view_for(enemy, t4)
            .expect("Dire T4 visible to Dire")
            .armor,
        Fixed::from_int(45),
        "control: Tier 4 tower starts at 21 base + 6*4 Barracks Reinforcement = 45 armor"
    );

    let rax = s.barracks(striker, Team::Dire, rules::LANE_MID, false);
    let rpos = s.unit_view(rax).pos;
    s.create_creeps(striker, false, offset(rpos, -250, -250));
    s.hero(striker).at(offset(rpos, -300, -300));
    s.wait_until(1.s(), "backdoor drops", |s| !has_backdoor(s, striker, rax));
    s.hero(striker).attack(rax);
    s.wait_gone_within(rax, 15.s());
    s.advance(100.ms());

    assert_eq!(
        s.try_unit_view_for(enemy, t4)
            .expect("Dire T4 visible to Dire")
            .armor,
        Fixed::from_int(41),
        "Tier 4 tower must settle to 21 base + 5*4 = 41 armor once a Dire barracks falls"
    );
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

fn summon_golem(s: &mut TestServer, warlock: SeatHandle, at: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(at))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    // The stun of its landing passes first.
    s.advance(1500.ms());
    s.unit(golem).at(arena_east(at)).hold();
    golem
}

/// 100 and a fifth of Demolish, halved, through 12 armor: 34.9 a blow.
#[test]
#[ignore = "pv3 RED: a Spirit Bear deals a building twice what it should"]
fn spirit_bear_attack_on_a_tower_is_halved() {
    let (mut s, [druid, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(18),
        Seat::dire(HeroId::AXE).east(2500),
    ])
    .immortal_structures(false)
    .immortal_heroes(true)
    .build();
    let tower = s.tower(axe, Team::Dire, 1, 1);
    let at = s.unit_view(tower).pos;
    let bear = summon_bear(&mut s, druid, 180);
    s.hero(druid).at(offset(at, -900, 0));
    s.unit(bear).at(offset(at, -250, 0));
    // Control: the tower and the attack are those the rule was read with.
    s.observe(tower).armor.assert_eq(fixed!(12));
    s.observe(bear).attack_damage.assert_eq(100);
    let blow = s.checkpoint();
    s.unit(bear).attack(tower).until_hit_on(tower);
    s.unit(bear).stop();
    s.advance(100.ms());
    s.observe_damage_since(blow, tower)
        .assert_in(Interval::data("100 * 1.2 * 0.5 / 1.72 = 34.9", 34..=36));
}

/// A tower protects the creep-heroes of its side with its heroes: +5 armor at the second tier.
#[test]
#[ignore = "pv3 RED: a tower's protection leaves out a Warlock's Golem"]
fn tower_protection_reaches_a_creep_hero() {
    let (mut s, [warlock, axe]) = TestServer::arena([
        rad(HeroId::WARLOCK, 6, &[(Ab::CHAOTIC_OFFERING, 1)]),
        Seat::dire(HeroId::AXE).east(2500),
    ])
    .immortal_heroes(true)
    .build();
    let tower = s.tower(axe, Team::Radiant, 1, 2);
    let at = s.unit_view(tower).pos;
    let golem = summon_golem(&mut s, warlock, 300);
    let (own, bare) = (s.view(warlock).armor, s.unit_view(golem).armor);
    s.hero(warlock).at(offset(at, -250, -250));
    s.unit(golem).at(offset(at, 300, -300)).hold();
    s.advance(1.s());
    // Control: the hero who called it has the five.
    assert_eq!(s.view(warlock).armor, own + fixed!(5));
    assert_eq!(s.unit_view(golem).armor, bare + fixed!(5));
}
