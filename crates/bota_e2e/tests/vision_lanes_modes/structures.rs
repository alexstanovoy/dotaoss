//! Towers, Buildings, Fountain, and Backdoor Protection E2E tests (verified against Dota 2 7.42a).

use std::time::Duration;

use bota_core::{barracks_ranged_at, fountain_pos, map_of, rules};
use bota_proto::{
    AbilityId, DamageKind, DemoUnit, EffectId, EventKind, Fixed, HeroId, ItemId, MapId,
    ModifierSpec, Order, ProjectileModel, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatSpec, SpawnModifier, SpawnSelector, TestServer, ms, secs,
};

#[test]
fn buildings_match_742a_table_and_ranged_barracks_classification_is_positional() {
    // 1. Default map: Ancient (4500/23/12), Melee Rax (2200/15/5), Ranged Rax (1300/9/0),
    //    Fillers (1000/10/0), and positional `barracks_ranged_at` classification.
    let (s, [rad, _dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let map = map_of(MapId(0));
    let mut seen = 0usize;
    for unit in s.view_of(rad).units() {
        let (armor, regen) = match (unit.kind, unit.max_hp) {
            (UnitKind::Ancient, 4500) => (23, 12),
            (UnitKind::Barracks, 2200) => (15, 5),
            (UnitKind::Barracks, 1300) => (9, 0),
            (UnitKind::Filler, 1000) => (10, 0),
            (
                UnitKind::Tower
                | UnitKind::Fountain
                | UnitKind::Hero
                | UnitKind::Courier
                | UnitKind::Outpost
                | UnitKind::Watcher
                | UnitKind::Shrine
                | UnitKind::LotusPool
                | UnitKind::TwinGate
                | UnitKind::Roshan
                | UnitKind::Tormentor,
                _,
            ) => {
                continue;
            }
            other => panic!("unexpected building/unit stats: {other:?}"),
        };
        assert_eq!(unit.armor, Fixed::from_int(armor), "{:?}", unit.kind);
        assert_eq!(
            unit.hp_regen.to_f32().round() as i32,
            regen,
            "{:?}",
            unit.kind
        );
        if unit.kind == UnitKind::Barracks {
            assert_eq!(
                barracks_ranged_at(map, unit.team, unit.pos),
                Some(unit.max_hp == 1300)
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 2 + 12 + 14);

    // 2. Spawn-modifier-scaled barracks HP still classifies 6 melee + 6 ranged by position.
    let (s, [_rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .spawn_modifiers(vec![SpawnModifier::match_long(
            SpawnSelector::kind(UnitKind::Barracks),
            ModifierSpec {
                max_hp: 17_000,
                ..ModifierSpec::NOMINAL
            },
        )])
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let mut ranged: Vec<Option<bool>> = s
        .view_of(dire)
        .units()
        .filter(|u| u.kind == UnitKind::Barracks)
        .map(|u| barracks_ranged_at(map, u.team, u.pos))
        .collect();
    ranged.sort_unstable();
    assert_eq!(ranged, [[Some(false); 6], [Some(true); 6]].concat());
}

#[test]
fn fountain_missile_model_omnidirectional_fire_rate_fury_swipes_splash_and_true_sight() {
    let map = map_of(MapId(0));
    let rad_fnt = fountain_pos(map, Team::Radiant);
    let dire_fnt = fountain_pos(map, Team::Dire);

    // 1. Fountain shots carry `ProjectileModel::Fountain`, shoot omnidirectionally at 0.15s BAT
    //    (14 hits in 2s from first hit) across 5 Radiant angles + Dire fountain.
    for (side_idx, (dx, dy)) in [(1000, 0), (900, 450), (700, 700), (450, 900), (0, 1000)]
        .into_iter()
        .enumerate()
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let dummy = s.spawn_demo_dummy(rad);
        s.hero(rad).apply_modifier(
            dummy,
            ModifierSpec {
                max_hp: 15_000,
                ..ModifierSpec::NOMINAL
            },
            secs(60.0),
        );
        let mark = s.checkpoint();
        s.unit(dummy).at(rad_fnt + Vec2::from_ints(dx, dy));
        if side_idx == 0 {
            s.wait_until(secs(1.0), "fountain launches projectile", |srv| {
                srv.view_of(rad)
                    .projectiles
                    .iter()
                    .any(|p| p.model == Some(ProjectileModel::Fountain) && p.team == Team::Radiant)
            });
        }
        s.wait_until(secs(1.0), "first fountain hit lands", |srv| {
            srv.events_for(rad)
                .since(mark)
                .damaged_unit(dummy.id())
                .any()
        });
        let first_t = s
            .events_for(rad)
            .since(mark)
            .damaged_unit(dummy.id())
            .times()[0];
        s.advance(secs(2.0));
        let hits: Vec<Duration> = s
            .events_for(rad)
            .since(mark)
            .damaged_unit(dummy.id())
            .times()
            .into_iter()
            .filter(|&t| t >= first_t && t < first_t + secs(2.0))
            .collect();
        assert_eq!(
            hits.len(),
            14,
            "side {side_idx}: 0.15s BAT yields 14 hits in 2.0s, got {}",
            hits.len()
        );
    }

    // Dire fountain also shoots a Radiant enemy hero within 1200 reach.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(dire_fnt + Vec2::from_ints(-700, -700)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let mark = s.checkpoint();
        s.wait_for_damage_on(rad, rad, secs(1.0));
        assert!(s.events_for(rad).since(mark).damaged(rad).any());
    }

    // 2. Fury Swipes stacks (+3/stack on direct hit, 12s duration refreshed by last hit),
    //    25% splash in 250u (no stacks on splashed target), and 25% accuracy through evasion.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let near = rad_fnt + Vec2::from_ints(900, 0);
        let d0 = s.spawn_demo_dummy(rad);
        let d1 = s.spawn_demo_dummy(rad);
        let big_hp = ModifierSpec {
            max_hp: 20_000,
            ..ModifierSpec::NOMINAL
        };
        s.hero(rad).apply_modifier(d0, big_hp, secs(60.0));
        s.hero(rad).apply_modifier(d1, big_hp, secs(60.0));
        let mark = s.checkpoint();
        s.unit(d0).at(near);
        s.unit(d1).at(near + Vec2::from_ints(0, 200));
        s.advance(secs(2.0));

        let log = s.events_for(dire).since(mark);
        let d0_hits = log.damaged_unit(d0.id()).amounts();
        let d1_hits = log.damaged_unit(d1.id()).amounts();
        let (shot_u, splash_u, shots, splashes) =
            if d1_hits.iter().sum::<i32>() > d0_hits.iter().sum::<i32>() {
                (d1, d0, d1_hits, d0_hits)
            } else {
                (d0, d1, d0_hits, d1_hits)
            };
        assert!(shots.len() >= 10, "{shots:?}");
        for (idx, &dmg) in shots.iter().enumerate() {
            let stacks = idx as i32 + 1;
            let lo = 290 + stacks * 3;
            let hi = 310 + stacks * 3;
            assert!(
                (lo..=hi).contains(&dmg),
                "shot {stacks}: {dmg} outside {lo}..={hi}"
            );
        }
        assert!(splashes.len() + 1 >= shots.len(), "every shot splashes");
        for (&sp, &full) in splashes.iter().zip(&shots) {
            let expected = (full * 25) / 100;
            assert!((sp - expected).abs() <= 1, "splash {sp} vs 25% of {full}");
        }
        let worn = s
            .unit_view(shot_u)
            .effect(EffectId::FOUNTAIN_DAMAGE)
            .expect("direct target shows FOUNTAIN_DAMAGE");
        assert_eq!(worn.stacks, Some(shots.len() as u32));
        assert!(
            s.unit_view(splash_u)
                .effect(EffectId::FOUNTAIN_DAMAGE)
                .is_none(),
            "splash applies no Fury Swipes stacks"
        );

        // Move out of reach: wait 3s for all in-flight shots (3000u / 1400 u/s ≈ 2.14s) to land
        // and renew the 12s stack timer, then verify stacks expire cleanly 12s after that last hit!
        s.unit(shot_u).at(rad_fnt + Vec2::from_ints(3000, 0));
        s.unit(splash_u).at(rad_fnt + Vec2::from_ints(3000, 200));
        s.advance(secs(3.0));
        let last_hit_t = s
            .events_for(dire)
            .since(mark)
            .damaged_unit(shot_u.id())
            .times()
            .into_iter()
            .max()
            .expect("at least one hit");
        s.wait_until(
            secs(13.0),
            "fountain damage stacks expire after 12s",
            |srv| {
                srv.unit_view(shot_u)
                    .effect(EffectId::FOUNTAIN_DAMAGE)
                    .is_none()
            },
        );
        let elapsed = s.game_time().saturating_sub(last_hit_t);
        assert!(
            elapsed >= secs(11.9) && elapsed <= secs(12.2),
            "stacks should hold 12s from last shot, held {elapsed:?}"
        );
    }

    // 3. Fountain True Sight reveals hidden wards inside 1800u (cardinal & diagonal) and shoots
    //    inside 1200u, while wards beyond 1800u remain hidden even with allied plain sight nearby.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(rad_fnt + Vec2::from_ints(2200, 0))
                    .item(ItemId::OBSERVER_WARD)
                    .item(ItemId::OBSERVER_WARD)
                    .item(ItemId::OBSERVER_WARD)
                    .item(ItemId::OBSERVER_WARD),
            ])
            .build();
        // Plant the 3 far wards first along the open southern base corridor (>1400u from Radiant T4
        // True Sight and >1600u from Bot T3):
        //   - 2100u east: hidden
        //   - (1750, 260) => 1769u off-axis (<= 1800 + 8): revealed by Fountain True Sight
        //   - (1820, 260) => 1838u off-axis (> 1800 + 8): hidden even with plain sight beside it
        let desired_far = [
            rad_fnt + Vec2::from_ints(2100, 0),
            rad_fnt + Vec2::from_ints(1720, 320),
            rad_fnt + Vec2::from_ints(1860, 320),
        ];
        let mut far_spots = Vec::new();
        for want in desired_far {
            s.hero(dire).at(want);
            let planted_at = s.view(dire).pos;
            s.hero(dire)
                .use_item_on(ItemId::OBSERVER_WARD, planted_at)
                .until_cast();
            far_spots.push(planted_at);
            s.advance(secs(1.1));
        }
        assert!(
            far_spots[1].within(rad_fnt, rules::units(1808)),
            "inside off-axis ward stays within 1808u of fountain"
        );
        assert!(
            !far_spots[2].within(rad_fnt, rules::units(1808)),
            "outside off-axis ward stays beyond 1808u of fountain"
        );
        // Place Radiant hero beside the 1838u ward to provide plain sight (not True Sight).
        s.hero(rad).at(far_spots[2] + Vec2::from_ints(120, 0));
        s.hero(dire).at(far_spots[2] + Vec2::from_ints(40, 0));
        s.advance(ms(100));

        assert!(
            s.can_see_seat(rad, dire),
            "plain hero beyond 1800 is visible via Radiant hero plain sight"
        );
        let rad_seen_wards = s.observer_wards(rad, Team::Dire);
        let seen_near = |wards: &[bota_testkit::UnitHandle], spot: Vec2| {
            wards
                .iter()
                .any(|&w| s.unit_view(w).pos.within(spot, Fixed::from_int(30)))
        };
        assert!(
            !seen_near(&rad_seen_wards, far_spots[0]),
            "ward at 2100u hidden"
        );
        assert!(
            seen_near(&rad_seen_wards, far_spots[1]),
            "ward at 1769u off-axis revealed"
        );
        assert!(
            !seen_near(&rad_seen_wards, far_spots[2]),
            "ward at 1838u off-axis hidden despite plain sight"
        );

        // Now plant a ward at (2740, 3160): outside trigger_no_wards (diagonal edge y=3129 at x=2740)
        // and inside Fountain's 1352u attack reach & 1800u True Sight -> revealed immediately and shot down!
        let near_ward = Vec2::from_ints(2740, 3160);
        s.hero(dire).at(Vec2::from_ints(3050, 3450));
        s.hero(dire)
            .use_item_on(ItemId::OBSERVER_WARD, near_ward)
            .until_cast();
        let rad_seen_after = s.observer_wards(rad, Team::Dire);
        assert!(
            rad_seen_after
                .iter()
                .any(|&w| s.unit_view(w).pos.within(near_ward, Fixed::from_int(80))),
            "ward inside fountain attack reach revealed immediately"
        );
        // Move Dire hero back outside fountain reach so Fountain targets and destroys near_ward.
        s.hero(dire).at(far_spots[2] + Vec2::from_ints(40, 0));
        s.wait_until(secs(4.0), "fountain shoots down near ward", |srv| {
            !srv.observer_wards(dire, Team::Dire)
                .iter()
                .any(|&w| srv.unit_view(w).pos.within(near_ward, Fixed::from_int(80)))
        });
        assert!(
            s.observer_wards(dire, Team::Dire)
                .iter()
                .any(|&w| srv_pos_near(&s, w, far_spots[0], 80)),
            "ward outside fountain reach survives"
        );
    }
}

fn srv_pos_near(s: &TestServer, unit: bota_testkit::UnitHandle, spot: Vec2, r: i32) -> bool {
    s.try_unit_view(unit)
        .is_some_and(|u| u.pos.within(spot, Fixed::from_int(r)))
}

#[test]
fn every_tower_tier_matches_742a_stats_damage_range_and_non_drifting_cadence() {
    let specs = [
        (1u8, 1800, 12, (88, 92)),
        (2, 2500, 16, (170, 174)),
        (3, 2500, 16, (170, 174)),
        (4, 2600, 21, (170, 174)),
    ];
    for (tier, hp, armor, (low, high)) in specs {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let tower = if tier == 4 {
            s.tier4_towers(rad, Team::Radiant)[0]
        } else {
            s.tower(rad, Team::Radiant, rules::LANE_MID, tier)
        };
        let tv = s.unit_view(tower);
        assert_eq!(tv.kind, UnitKind::Tower);
        // 7.42a: T4 gains +4 bonus armor per standing barracks (+24 while all 6 barracks stand).
        let expected_armor = if tier == 4 { armor + 24 } else { armor };
        assert_eq!(
            (tv.max_hp, tv.armor),
            (hp, Fixed::from_int(expected_armor)),
            "tier {tier}"
        );
        let tpos = tv.pos;
        // Destroy the sibling T4 when testing T4 so only one tower shoots the dummy.
        if tier == 4 {
            let sibling = s.tier4_towers(rad, Team::Radiant)[1];
            s.hero(rad).destroy(sibling);
        }
        let dummy = s.spawn_demo_dummy(rad);
        s.hero(rad).apply_modifier(
            dummy,
            ModifierSpec {
                max_hp: 15_000,
                ..ModifierSpec::NOMINAL
            },
            secs(60.0),
        );
        let mark = s.checkpoint();
        s.unit(dummy).at(tpos + Vec2::from_ints(400, 0));
        let tower_id = tower.id();
        let dummy_id = dummy.id();
        s.wait_until(secs(3.0), "tower lands first shot", |srv| {
            srv.events_for(rad)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), target, .. } if *src == tower_id && *target == dummy_id))
                .is_some()
        });
        let first_t = s
            .events_for(rad)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), target, .. } if *src == tower_id && *target == dummy_id))
            .expect("first shot")
            .time;
        s.advance(secs(30.5));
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
                    && e.time <= first_t + secs(30.0) =>
                {
                    Some((e.time, amount))
                }
                _ => None,
            })
            .collect();
        let in_window = shots.len() - 1;
        assert!(
            (36..=37).contains(&in_window),
            "tier {tier}: expected 36..=37 shots in 30s (0.9 BAT / 110 AS), got {in_window}"
        );
        // No cadence drift: shot k lands within ±40ms of k * (0.9 / 1.1) s.
        // Check exact damage range on the first 15 shots (strictly above Target Dummy's 50% HP floor).
        for (k, &(t, dmg)) in shots.iter().enumerate() {
            let elapsed = t.saturating_sub(first_t).as_secs_f64();
            let expected = (k as f64) * (0.9 / 1.1);
            assert!(
                (elapsed - expected).abs() <= 0.04,
                "tier {tier} shot {k}: elapsed={elapsed:.3}s expected={expected:.3}s"
            );
            if k < 15 {
                assert!(
                    (low..=high).contains(&dmg),
                    "tier {tier} shot {k}: dmg {dmg} not in {low}..={high}"
                );
            }
        }
        assert!(
            shots.iter().any(|&(_, d)| d == low) && shots.iter().any(|&(_, d)| d == high),
            "tier {tier}: damage range bounds both observed"
        );
    }
}

#[test]
fn tower_and_barracks_kill_and_deny_bounties_match_742a() {
    // 1. Tower T1 kill (100 fixed LH + 75 team = 175 striker, 75 remote ally, 0 enemy).
    {
        let (mut s, [striker, ally, enemy]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .level(25)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER),
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        let t1 = s.tower(striker, Team::Dire, rules::LANE_MID, 1);
        let t1_pos = s.unit_view(t1).pos;
        s.hero(striker).at(t1_pos + Vec2::from_ints(-300, -300));
        let before = [striker, ally, enemy].map(|h| s.player(h).gold());
        let mark = s.checkpoint();
        s.hero(striker).attack(t1);
        s.wait_for_structure_down(striker, t1, secs(12.0));
        let delta = [striker, ally, enemy].map(|h| s.player(h).gold() - before[h.index()]);
        assert_eq!(delta, [175, 75, 0], "T1 kill: 100 LH + 75 team");
        let died_bounty = s
            .events_for(striker)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == t1.id()));
        assert!(
            matches!(
                died_bounty.map(|e| &e.kind),
                Some(EventKind::Died {
                    bounty: Some(175),
                    denied: false,
                    ..
                })
            ),
            "Died event reports 175 bounty: {died_bounty:?}"
        );
    }

    // 2. 5v5 Dire T1 deny pays 37 gold to all 10 seats (185 Radiant + 185 Dire).
    {
        let mut specs = Vec::new();
        for _ in 0..5 {
            specs.push(
                SeatSpec::radiant(HeroId::LINA)
                    .level(25)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER),
            );
        }
        for _ in 0..5 {
            specs.push(
                SeatSpec::dire(HeroId::LINA)
                    .level(25)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER),
            );
        }
        let (mut s, seats) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .seats_vec(specs)
            .build();
        let rad = seats[0];
        let denier = seats[5];
        let t1 = s.tower(denier, Team::Dire, rules::LANE_MID, 1);
        let t1_pos = s.unit_view(t1).pos;
        s.hero(rad).at(t1_pos + Vec2::from_ints(-300, -300));
        s.hero(denier).at(t1_pos + Vec2::from_ints(300, 300));
        // Drop T1 below 10% deny threshold (<180 HP) via real attacks.
        s.hero(rad).attack(t1);
        s.wait_until(secs(12.0), "Dire T1 drops into deny range", |srv| {
            srv.unit_view(t1).hp < 180
        });
        s.hero(rad).stop().at(ARENA_WEST);
        let before: Vec<i32> = seats.iter().map(|&h| s.player(h).gold()).collect();
        let mark = s.checkpoint();
        s.hero(denier).attack(t1);
        s.wait_for_structure_down(denier, t1, secs(5.0));
        let delta: Vec<i32> = seats
            .iter()
            .enumerate()
            .map(|(i, &h)| s.player(h).gold() - before[i])
            .collect();
        assert_eq!(
            delta,
            vec![37; 10],
            "T1 deny pays 37 to every seat on both teams"
        );
        assert_eq!(delta[..5].iter().sum::<i32>(), 185);
        assert_eq!(delta[5..].iter().sum::<i32>(), 185);
        let died = s
            .events_for(denier)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == t1.id()));
        assert!(
            matches!(
                died.map(|e| &e.kind),
                Some(EventKind::Died {
                    bounty: Some(37),
                    denied: true,
                    ..
                })
            ),
            "Died event reports 37 deny bounty: {died:?}"
        );
    }

    // 3. Melee Barracks (125 team + 100 LH = 225) and Ranged Barracks (100 team + 100 LH = 200).
    for (ranged, team_share) in [(false, 125), (true, 100)] {
        let (mut s, [striker, ally, enemy]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .level(25)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER)
                    .item(ItemId::RAPIER),
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        for tier in 1..=3 {
            let t = s.tower(striker, Team::Dire, rules::LANE_MID, tier);
            s.hero(striker).destroy(t);
        }
        let rax = s.barracks(striker, Team::Dire, rules::LANE_MID, ranged);
        let rpos = s.unit_view(rax).pos;
        // Bring a Radiant creep nearby to disable backdoor protection before finishing!
        s.create_creeps(striker, false, rpos + Vec2::from_ints(-250, -250));
        s.hero(striker).at(rpos + Vec2::from_ints(-300, -300));
        s.advance(ms(100));
        let before = [striker, ally, enemy].map(|h| s.player(h).gold());
        let mark = s.checkpoint();
        s.hero(striker).attack(rax);
        s.wait_for_structure_down(striker, rax, secs(15.0));
        let delta = [striker, ally, enemy].map(|h| s.player(h).gold() - before[h.index()]);
        assert_eq!(
            delta,
            [team_share + 100, team_share, 0],
            "barracks ranged={ranged}"
        );
        let died = s
            .events_for(striker)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == rax.id()));
        assert!(matches!(
            died.map(|e| &e.kind),
            Some(EventKind::Died { bounty: Some(b), .. }) if *b == team_share + 100
        ));
    }
}

#[test]
fn tier_one_tower_shots_to_kill_melee_and_ranged_creeps_before_and_after_upgrade() {
    for (game_secs, upgrades, want_melee_hp, want_ranged_hp) in
        [(10, 0, 550, 300), (460, 1, 562, 312)]
    {
        for (kind, want_hp, armor) in [
            (UnitKind::CreepMelee, want_melee_hp, 2),
            (UnitKind::CreepRanged, want_ranged_hp, 0),
        ] {
            let (mut s, [rad, _dire]) = TestServer::builder()
                .no_creeps()
                .all_vision(true)
                .at_game_time(game_secs)
                .seats([
                    SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
                ])
                .build();
            let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
            let tpos = s.unit_view(t1).pos;
            // Spawn a real Dire wave right beside Radiant mid T1, destroy all creeps except one of `kind`.
            s.create_creeps(rad, true, tpos + Vec2::from_ints(350, 350));
            let creeps = s.lane_creeps(rad, Team::Dire);
            let victim = creeps
                .iter()
                .copied()
                .find(|&c| s.unit_view(c).kind == kind)
                .expect("creep of kind");
            for c in creeps {
                if c != victim {
                    s.hero(rad).destroy(c);
                }
            }
            let v = s.unit_view(victim);
            assert_eq!(v.max_hp, want_hp, "upgrades={upgrades} {kind:?} HP");
            assert_eq!(v.armor, Fixed::from_int(armor), "{kind:?} armor");
            let mark = s.checkpoint();
            s.wait_until(secs(15.0), "T1 kills creep", |srv| {
                srv.try_unit_view(victim).is_none()
            });
            let shots = s
                .events_for(rad)
                .since(mark)
                .all()
                .filter(|e| matches!(e.kind, EventKind::Damaged { source: Some(src), target, .. } if src == t1.id() && target == victim.id()))
                .count();
            let through = |roll: i32| roll * 100 / (100 + 6 * armor);
            let least = (want_hp as usize).div_ceil(through(92) as usize);
            let most = ((want_hp + 4) as usize).div_ceil(through(88) as usize);
            assert!(
                (least..=most).contains(&shots),
                "{kind:?} (upgrades={upgrades}): fell in {shots} shots, expected {least}..={most}"
            );
        }
    }
}

#[test]
fn tower_aggro_500u_trigger_deaggro_cooldown_out_of_reach_and_same_tick_race() {
    // 1. Tower drops hero walking out of attack reach even when kept in Dire vision.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .at_game_time(10)
            .immortal_heroes(true)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        let t1 = s.tower(dire, Team::Dire, rules::LANE_MID, 1);
        let tpos = s.unit_view(t1).pos;
        s.hero(rad).at(tpos + Vec2::from_ints(-300, -300));
        // Dire lookout further along Radiant's escape path keeps Radiant in Dire day vision (1800u).
        s.hero(dire).at(tpos + Vec2::from_ints(-700, -700));
        s.wait_until(secs(1.0), "Dire T1 targets Radiant hero", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, rad)
        });
        s.hero(rad).move_to(tpos + Vec2::from_ints(-1400, -1400));
        s.wait_until(secs(4.0), "tower drops out-of-reach hero", |srv| {
            srv.aggro_target(dire, t1).is_none()
        });
        assert!(s.can_see_seat(dire, rad), "hero still in Dire vision");
    }

    // 2. Manual ally A-click de-aggro has 2.5s cooldown AND demotes hero even when closer
    //    than a farther Siege creep, working both inside 500u and at 650u (within 868u reach).
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        let t1 = s.tower(dire, Team::Dire, rules::LANE_MID, 1);
        let tpos = s.unit_view(t1).pos;
        // Spawn allied Siege creep farther from tower (600u) than Radiant hero (300u).
        s.hero(rad).at(tpos + Vec2::from_ints(-600, 0));
        s.hero(rad).demo_spawn_unit(DemoUnit::LaneCreep {
            kind: UnitKind::CreepSiege,
            tier: bota_proto::CreepTier::Normal,
        });
        let siege = s.require_unit(rad, |u| u.kind == UnitKind::CreepSiege);
        // Swap siege to Radiant if it spawned on Demo team.
        if s.unit_view(siege).team != Team::Radiant {
            s.unit(siege).demo_swap_team();
            if s.unit_view(siege).team != Team::Radiant {
                s.unit(siege).demo_swap_team();
            }
        }
        s.unit(siege).at(ARENA_WEST).hold();
        s.hero(rad).at(tpos + Vec2::from_ints(-300, 0)).hold();
        s.hero(dire).at(tpos + Vec2::from_ints(1000, 0)).hold();
        // Let T1 lock onto Radiant hero naturally (without spending hero-aggro cooldown yet!).
        s.wait_until(secs(1.0), "T1 naturally targets Radiant hero", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, rad)
        });
        s.unit(siege).at(tpos + Vec2::from_ints(-600, 0)).hold();
        // First A-click on full-HP allied Siege + stop sheds tower onto farther Siege.
        s.hero(rad).attack(siege);
        s.hero(rad).stop();
        s.wait_until(
            secs(0.5),
            "first de-aggro switches T1 to farther Siege",
            |srv| srv.aggro_target(dire, t1) == srv.try_unit_view_for(dire, siege).map(|u| u.id),
        );

        // Re-pull onto hero via 500u hero-aggro (fresh, not on cooldown!), then immediately
        // attempt a 2nd de-aggro inside the 2.5s de-aggro cooldown -> fails!
        s.advance(secs(0.3));
        s.hero(rad).attack(dire);
        s.wait_until(secs(1.0), "T1 re-aggros hero", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, rad)
        });
        s.hero(rad).attack(siege);
        s.hero(rad).stop();
        s.advance(ms(150));
        assert_eq!(
            s.aggro_target(dire, t1),
            s.entity_of(dire, rad),
            "second de-aggro within 2.5s cooldown must not shed tower"
        );

        // Wait past 2.5s cooldown & move hero to 650u (outside 500u trigger, inside 868u reach):
        // de-aggro works across full tower reach!
        s.advance(secs(2.6));
        s.hero(rad).at(tpos + Vec2::from_ints(-650, 0));
        assert_eq!(s.aggro_target(dire, t1), s.entity_of(dire, rad));
        s.hero(rad).attack(siege);
        s.hero(rad).stop();
        s.wait_until(
            secs(0.5),
            "de-aggro works again after 2.5s at 650u",
            |srv| srv.aggro_target(dire, t1) == srv.try_unit_view_for(dire, siege).map(|u| u.id),
        );

        // Verify 500u hero-aggro trigger: attacking Dire hero at 650u (>500u) does NOT pull T1!
        s.advance(secs(3.1));
        s.hero(rad).attack(dire);
        s.advance(ms(200));
        assert_eq!(
            s.aggro_target(dire, t1),
            s.try_unit_view_for(dire, siege).map(|u| u.id),
            "attack order at 650u (>500u) does not pull tower aggro"
        );
        // Move to 450u (<=500u) while victim stays 1000u away -> pulls T1!
        s.hero(rad).at(tpos + Vec2::from_ints(-450, 0));
        s.advance(secs(3.1));
        s.hero(rad).attack(dire);
        s.wait_until(secs(0.5), "attack order at 450u pulls tower aggro", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, rad)
        });
    }

    // 3. Same-tick Call::Off (hero_a) then Call::On (hero_b) keeps hero_b targeted; plus
    //    tower prioritizes sieging catapult over idle hero and ignores unseen (Shadow Dance) aggro.
    {
        let (mut s, [hero_a, hero_b, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE),
                SeatSpec::radiant(HeroId::SLARK)
                    .level(6)
                    .learn(AbilityId::SHADOW_DANCE, 1),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let t1 = s.tower(dire, Team::Dire, rules::LANE_MID, 1);
        let tpos = s.unit_view(t1).pos;
        s.create_creeps(hero_a, false, tpos + Vec2::from_ints(-220, 0));
        let ally_creep = s.lane_creeps(hero_a, Team::Radiant)[0];
        s.hero(hero_a).at(tpos + Vec2::from_ints(-300, 0)).hold();
        s.hero(hero_b).at(tpos + Vec2::from_ints(-400, 0)).hold();
        s.hero(dire).at(tpos + Vec2::from_ints(250, 0)).hold();
        // Pull tower onto hero_a first.
        s.hero(hero_a).attack(dire);
        s.wait_until(secs(1.0), "T1 targets hero_a", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, hero_a)
        });
        let dire_id_for_b = s.entity_of(hero_b, dire).expect("hero_b sees dire");
        let creep_id_for_a = s.try_unit_view_for(hero_a, ally_creep).expect("creep").id;
        // Same simulation tick: hero_a de-aggros (Call::Off) and hero_b attacks Dire (Call::On).
        s.step_seat_orders(&[
            (
                hero_a,
                bota_client_core::IssuedOrder::hero(Order::Attack {
                    target: Target::Unit(creep_id_for_a),
                }),
            ),
            (
                hero_b,
                bota_client_core::IssuedOrder::hero(Order::Attack {
                    target: Target::Unit(dire_id_for_b),
                }),
            ),
        ]);
        s.advance(ms(100));
        assert_eq!(
            s.aggro_target(dire, t1),
            s.entity_of(dire, hero_b),
            "same-tick Call::On after Call::Off keeps hero_b targeted"
        );

        // Unseen Shadow Dance (true-sight immune) attack order does NOT pull tower aggro.
        s.hero(hero_b).stop();
        s.advance(secs(3.1)); // wait out hero_a's 3s hero-aggro cooldown
        s.hero(hero_a).attack(dire);
        s.wait_until(secs(2.0), "T1 switches back to hero_a", |srv| {
            srv.aggro_target(dire, t1) == srv.entity_of(dire, hero_a)
        });
        s.hero(hero_b).cast(AbilityId::SHADOW_DANCE).until_cast();
        assert!(
            !s.can_see_seat(dire, hero_b),
            "Shadow Dance hides Slark from T1 True Sight"
        );
        s.hero(hero_b).attack(dire);
        s.advance(ms(200));
        assert_eq!(
            s.aggro_target(dire, t1),
            s.entity_of(dire, hero_a),
            "unseen Shadow Dance hero cannot draw tower aggro"
        );
    }
}

#[test]
fn tower_aggro_priority_follows_live_742a_tiers() {
    // Priority tiers around Radiant T1:
    //   1) enemy unit attacking allied hero
    //   2) enemy unit attacking tower (including sieging catapult over idle hero)
    //   3) enemy unit attacking allied creep
    //   4) idle enemy melee creep
    //   5) idle enemy siege creep
    //   6) enemy courier
    // Place higher-priority units FARTHER than lower-priority units so distance cannot confound.
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    let origin = s.unit_view(t1).pos;
    // Spawn all Dire demo creeps far from T1 first so T1 doesn't lock onto an early unit via
    // hold-target before all 6 tiers are staged together.
    s.hero(rad).at(ARENA_WEST);
    s.hero(rad).demo_spawn_unit(DemoUnit::LaneCreep {
        kind: UnitKind::CreepMelee,
        tier: bota_proto::CreepTier::Normal,
    });
    let ally_creep = s.require_unit(rad, |u| u.kind == UnitKind::CreepMelee);
    if s.unit_view(ally_creep).team != Team::Radiant {
        s.unit(ally_creep).demo_swap_team();
    }
    s.hero(dire).at(ARENA_EAST);
    let spawn_dire_creep = |srv: &mut TestServer, kind: UnitKind| {
        let before: Vec<_> = srv.find_units(dire, |u| u.kind == kind);
        srv.hero(dire).demo_spawn_unit(DemoUnit::LaneCreep {
            kind,
            tier: bota_proto::CreepTier::Normal,
        });
        let u = srv
            .find_units(dire, |u| u.kind == kind)
            .into_iter()
            .find(|h| !before.contains(h))
            .expect("spawned creep");
        while srv.unit_view(u).team != Team::Dire {
            srv.unit(u).demo_swap_team();
        }
        srv.unit(u).at(ARENA_EAST).hold();
        u
    };

    let p1_atk_hero = spawn_dire_creep(&mut s, UnitKind::CreepMelee);
    let p2_atk_tower = spawn_dire_creep(&mut s, UnitKind::CreepSiege);
    let p3_atk_ally = spawn_dire_creep(&mut s, UnitKind::CreepMelee);
    let p4_idle_creep = spawn_dire_creep(&mut s, UnitKind::CreepMelee);
    let p5_idle_siege = spawn_dire_creep(&mut s, UnitKind::CreepSiege);
    let p6_courier = s.courier(dire).expect("Dire courier");
    s.unit(p6_courier).at(ARENA_EAST).hold();
    // Wait out courier's 3.0s fountain shelter invulnerability linger after leaving Dire fountain!
    s.advance(secs(3.2));

    // Place Radiant hero right beside p1 and ally_creep right beside p3 so their melee swings start
    // immediately; place higher-priority enemies farther from T1 than lower-priority enemies!
    s.hero(rad).at(origin + Vec2::from_ints(460, 80)).hold();
    s.unit(ally_creep)
        .at(origin + Vec2::from_ints(380, 80))
        .hold();
    s.unit(p1_atk_hero)
        .at(origin + Vec2::from_ints(460, 0))
        .attack(rad);
    s.unit(p2_atk_tower)
        .at(origin + Vec2::from_ints(420, 0))
        .attack(t1);
    s.unit(p3_atk_ally)
        .at(origin + Vec2::from_ints(380, 0))
        .attack(ally_creep);
    s.unit(p4_idle_creep)
        .at(origin + Vec2::from_ints(340, 0))
        .hold();
    s.unit(p5_idle_siege)
        .at(origin + Vec2::from_ints(300, 0))
        .hold();
    // Place courier on opposite side of T1 so ally_creep/rad don't melee-kill it during p1..p5!
    s.unit(p6_courier)
        .at(origin + Vec2::from_ints(-240, 0))
        .hold();
    // Wait until p1 is actively attacking rad (within attack swing) and force T1 to pick fresh
    // by spawning a temporary decoy if needed; here T1 had no target yet until p1 entered first!

    for (label, expected) in [
        ("p1 attacking hero", p1_atk_hero),
        ("p2 attacking tower (siege)", p2_atk_tower),
        ("p3 attacking ally creep", p3_atk_ally),
        ("p4 idle creep", p4_idle_creep),
        ("p5 idle siege", p5_idle_siege),
        ("p6 courier", p6_courier),
    ] {
        let view = s
            .try_unit_view_for(rad, expected)
            .unwrap_or_else(|| panic!("{label} missing before targeting check"));
        let want_id = Some(view.id);
        let diag = format!(
            "T1 targets {label} (pos={:?}, hp={}/{}, statuses={:?}, current_aggro={:?})",
            view.pos,
            view.hp,
            view.max_hp,
            view.statuses,
            s.aggro_target(rad, t1)
        );
        s.wait_until(secs(1.5), &diag, |srv| srv.aggro_target(rad, t1) == want_id);
        s.hero(rad).destroy(expected);
    }
}

#[test]
fn backdoor_protection_tiers_damage_reduction_heal_rate_and_creep_linger() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .level(20)
                .item(ItemId::MANTA)
                .item("item_reaver")
                .item("item_reaver")
                .item("item_reaver"),
        ])
        .build();

    // 1. T2, T3, T4, Barracks, Ancient show untimed BACKDOOR_PROTECTION to both sides; T1 never does.
    let shows_bd = |srv: &TestServer, viewer, unit| {
        srv.try_unit_view_for(viewer, unit).is_some_and(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::BACKDOOR_PROTECTION && e.ticks_left.is_none())
        })
    };
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    let t2 = s.tower(rad, Team::Radiant, rules::LANE_MID, 2);
    let t3 = s.tower(rad, Team::Radiant, rules::LANE_MID, 3);
    for side in [rad, dire] {
        assert!(!shows_bd(&s, side, t1), "T1 has no backdoor protection");
        assert!(shows_bd(&s, side, t2), "T2 shows backdoor protection");
        assert!(shows_bd(&s, side, t3), "T3 shows backdoor protection");
    }

    // 2. T2 backdoor reduces hero attack by 50% and heals at 90 HP/s.
    s.hero(dire).destroy(t1);
    let t2_pos = s.unit_view(t2).pos;
    s.hero(dire).at(t2_pos + Vec2::from_ints(220, 0));
    s.hero(dire).attack(t2).until_hit();
    s.hero(dire).stop();
    let after_hit = s.unit_view(t2).hp;
    assert!(after_hit < s.unit_view(t2).max_hp, "Sven damages T2");
    s.advance(secs(1.0));
    let healed = s.unit_view(t2).hp - after_hit;
    assert!(
        (85..=95).contains(&healed) || s.unit_view(t2).hp == s.unit_view(t2).max_hp,
        "backdoor protection mends ~90 HP/s on T2, got +{healed}"
    );

    // 3. Base Melee Barracks: 50% hero reduction, 75% illusion reduction (vs 40% open illusion
    //    structure ratio), creep arrival removes protection, 15.5s linger after creep dies.
    s.hero(dire).destroy(t2);
    s.hero(dire).destroy(t3);
    let rax = s.barracks(rad, Team::Radiant, rules::LANE_MID, false);
    let rpos = s.unit_view(rax).pos;
    assert!(shows_bd(&s, rad, rax) && shows_bd(&s, dire, rax));

    // Measure protected hero attack & protected Manta illusion attack on melee rax.
    s.hero(dire).at(rpos + Vec2::from_ints(220, 0));
    s.hero(dire).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(0.5), "Manta illusions spawn", |srv| {
        srv.find_units(dire, |u| u.is_illusion && u.hero == Some(HeroId::SVEN))
            .len()
            >= 2
    });
    let illu = s.find_units(dire, |u| u.is_illusion && u.hero == Some(HeroId::SVEN))[0];
    s.unit(illu).at(rpos + Vec2::from_ints(220, 40)).stop();
    let other_illu = s.find_units(dire, |u| u.is_illusion && u.hero == Some(HeroId::SVEN))[1];
    s.hero(rad).destroy(other_illu);

    let hit_rax = |srv: &mut TestServer, is_hero: bool| -> i32 {
        let mark = srv.checkpoint();
        if is_hero {
            srv.hero(dire).attack(rax).until_hit();
            srv.hero(dire).stop();
        } else {
            srv.unit(illu).attack(rax).until_hit();
            srv.unit(illu).stop();
        }
        let src = if is_hero {
            srv.entity_of(dire, dire).expect("dire")
        } else {
            illu.id()
        };
        srv.events_for(dire)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(s),
                    target,
                    amount,
                    ..
                } if s == src && target == rax.id() => Some(amount),
                _ => None,
            })
            .expect("attack hit rax")
    };

    let prot_hero = hit_rax(&mut s, true);
    let prot_illu = hit_rax(&mut s, false);
    // Wait 6s -> backdoor mends hero+illusion damage on rax back to full HP.
    s.advance(secs(6.0));
    assert_eq!(s.unit_view(rax).hp, s.unit_view(rax).max_hp);
    // Pure damage check for exact 2x ratio & 15.5s linger without attack-roll variance.
    let mark = s.checkpoint();
    s.hero(dire).damage_on(rax, 400, DamageKind::Physical);
    let held_spell = s
        .events_for(dire)
        .since(mark)
        .damaged_unit(rax.id())
        .amounts()[0];

    // Bring Dire creep near Radiant Ancient -> drops backdoor protection.
    s.create_creeps(
        dire,
        false,
        rules::RADIANT_ANCIENT_POS + Vec2::from_ints(600, 0),
    );
    s.wait_until(secs(1.0), "enemy creep drops base backdoor", |srv| {
        !shows_bd(srv, dire, rax)
    });

    let open_hero = hit_rax(&mut s, true);
    let open_illu = hit_rax(&mut s, false);
    // Manta melee illusion inherits 33% base damage and deals 40% structure damage (~13.2% of hero);
    // under backdoor, hero is cut by 50% and illusion is cut by 75%!
    assert!(
        (open_illu as f64 / open_hero as f64 - 0.132).abs() <= 0.04,
        "open Manta melee illusion ({open_illu}) should be ~13.2% (33% * 40%) of open hero ({open_hero})"
    );
    assert!(
        (prot_hero as f64 / open_hero as f64 - 0.50).abs() <= 0.06,
        "protected hero ({prot_hero}) should be ~50% of open hero ({open_hero})"
    );
    assert!(
        (prot_illu as f64 / open_illu as f64 - 0.25).abs() <= 0.06,
        "protected illusion ({prot_illu}) should be ~25% of open illusion ({open_illu})"
    );

    let mark = s.checkpoint();
    s.hero(dire).damage_on(rax, 400, DamageKind::Physical);
    let open_spell = s
        .events_for(dire)
        .since(mark)
        .damaged_unit(rax.id())
        .amounts()[0];
    assert!((open_spell - 2 * held_spell).abs() <= 1);
    let hp_unprotected = s.unit_view(rax).hp;
    s.advance(secs(1.0));
    assert!(
        s.unit_view(rax).hp < s.unit_view(rax).max_hp && s.unit_view(rax).hp <= hp_unprotected + 10,
        "unprotected damage does not trigger 90 HP/s backdoor heal"
    );

    // Kill Dire creeps -> still open at 15.0s, protected again by 16.0s!
    s.kill_creeps(bota_proto::CreepSide::Dire);
    s.advance(secs(15.0));
    assert!(!shows_bd(&s, dire, rax), "still open at 15.0s");
    s.wait_until(secs(1.5), "backdoor re-arms after 15.5s", |srv| {
        shows_bd(srv, dire, rax)
    });
}

#[test]
fn t4_tower_armor_scales_with_standing_allied_barracks() {
    use bota_core::DOTA_ID;
    use bota_proto::{Fixed, HeroId, Team, UnitKind};
    use bota_testkit::{SeatSpec, TestServer, ms};
    // OBJ-01: T4 towers gain +4 bonus armor per standing allied barracks (21 + 6*4 = 45; drops to 41 when 1 falls).
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let rad_barracks = srv.find_units(axe, |u| {
        u.kind == UnitKind::Barracks && u.team == Team::Radiant
    });
    assert_eq!(
        rad_barracks.len(),
        6,
        "OBJ-01: all 6 Radiant barracks stand"
    );
    let rad_anc_pos = srv
        .find_unit(axe, |u| {
            u.kind == UnitKind::Ancient && u.team == Team::Radiant
        })
        .map(|u| srv.unit_view(u).pos)
        .unwrap();
    let t4 = srv
        .find_units(axe, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv.unit_view(t).pos.distance_squared(rad_anc_pos))
        .unwrap();
    assert_eq!(
        srv.unit_view(t4).armor,
        Fixed::from_int(45),
        "OBJ-01: T4 tower with 6 allied barracks has 45 armor (21 + 6*4)"
    );
    let rax_for_sven = srv
        .find_unit(sven, |u| {
            u.kind == UnitKind::Barracks && u.team == Team::Radiant
        })
        .unwrap();
    srv.hero(sven).destroy(rax_for_sven);
    srv.advance(ms(100));
    assert_eq!(
        srv.unit_view(t4).armor,
        Fixed::from_int(41),
        "OBJ-01: destroying 1 allied barracks drops T4 armor by 4 (45 -> 41)"
    );
}
