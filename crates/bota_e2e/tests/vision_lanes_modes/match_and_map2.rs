//! End-to-end tests for SoloMid (`map2`), match victory/draw conditions,
//! kill/assist attribution, gold/XP economy, net worth, respawns, fountain
//! invulnerability, numbered hero starts, and persistent hero counters.

use std::collections::BTreeSet;

use bota_client_core::IssuedOrder;
use bota_core::{
    DOTA_ID, SHADOW_FIEND, buyback_cost, fountain_landing_aim, hero_kill_xp, item_by_key, item_def,
    map_of, passive_gold_by, rules, wave_plan,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot, MapId,
    Order, RulePreset, RuneKind, ServerMsg, Target, Team, UnitKind, Vec2,
};
use bota_replay::meta::{MetaRecord, Recorder, decode as decode_meta, stat};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

fn price_of(item: ItemId) -> i32 {
    item_def(item).expect("item in catalog").cost
}

fn break_fountain_invuln(server: &mut TestServer, seat: SeatHandle) {
    let pos = server.view(seat).pos;
    server.hero(seat).move_to(pos + Vec2::from_ints(50, 0));
    server.advance(ms(100));
}

#[test]
fn solomid_spawns_mid_only_waves_and_none_before_horn() {
    let (mut server, [r, _d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .immortal_structures(false)
        .with_spectator()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    assert!(
        server.lane_creeps(r, Team::Radiant).is_empty()
            && server.lane_creeps(r, Team::Dire).is_empty(),
        "no lane creeps at pregame start"
    );
    server.advance(secs(10.0));
    assert!(
        server.lane_creeps(r, Team::Radiant).is_empty(),
        "no lane creeps during pregame"
    );

    let plan = wave_plan(1);
    let per_side = (plan.melee + plan.ranged + plan.siege) as usize;
    server.wait_for_wave(r, Team::Radiant, secs(40.0));
    let rad_creeps = server.lane_creeps(r, Team::Radiant);
    let dire_creeps = server.lane_creeps(r, Team::Dire);
    assert_eq!(rad_creeps.len(), per_side, "Radiant spawns 1 mid wave");
    assert_eq!(dire_creeps.len(), per_side, "Dire spawns 1 mid wave");
    for c in rad_creeps.iter().chain(&dire_creeps) {
        let p = server.unit_view(*c).pos;
        let off_diag = (p.x.to_int() - p.y.to_int()).abs();
        assert!(
            off_diag < 2500,
            "SoloMid creep must spawn on mid lane, got pos={p:?}"
        );
    }

    // Default full map (Map 0) spawns 3 lanes; 1-lane map (Map 1) spawns 1 lane.
    for (map_id, lane_count) in [(MapId(0), 3usize), (MapId(1), 1usize)] {
        let (mut srv, [sr, _sd]) = TestServer::builder()
            .map(map_id)
            .preset(RulePreset::Default)
            .rule(|r| r.pregame_ticks = 30)
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        srv.wait_for_wave(sr, Team::Radiant, secs(10.0));
        assert_eq!(
            srv.lane_creeps(sr, Team::Radiant).len() + srv.lane_creeps(sr, Team::Dire).len(),
            2 * lane_count * per_side,
            "map {map_id:?} wave count"
        );
    }
}

#[test]
fn solomid_first_death_respawns_and_second_death_loses() {
    for (loser_idx, winner) in [(0usize, Team::Dire), (1usize, Team::Radiant)] {
        let killer_idx = 1 - loser_idx;
        let (mut server, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .immortal_structures(false)
            .fixed_respawn(secs(2.0))
            .with_replay_parity()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let loser = seats[loser_idx];
        let killer = seats[killer_idx];
        let loser_id = server.view(loser).id;

        server.hero(killer).destroy(loser);
        server.advance(ms(100));
        assert!(!server.is_match_over(), "first death must not end SoloMid");
        assert_eq!(server.player(loser).deaths, 1);
        assert!(server.player(loser).respawn_left > 0);

        server.wait_for_respawn(loser, secs(4.0));
        assert_eq!(
            server.view(loser).id,
            loser_id,
            "respawned hero keeps same wire entity ID"
        );
        break_fountain_invuln(&mut server, loser);

        server.hero(killer).destroy(loser);
        let (w, stats) = server.wait_for_match_over(secs(2.0));
        assert_eq!(w, winner);
        assert_eq!(stats.slots[loser_idx].deaths, 2);
    }
}

#[test]
fn solomid_hero_lives_are_counted_per_side_across_seats() {
    let (mut server, [r0, d0, r1]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(0, 200)),
        ])
        .build();

    server.hero(d0).destroy(r1);
    server.advance(ms(100));
    assert!(!server.is_match_over());

    server.hero(d0).destroy(r0);
    let (winner, stats) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Dire);
    assert_eq!(stats.slots[0].deaths, 1);
    assert_eq!(stats.slots[2].deaths, 1);
}

#[test]
fn solomid_first_mid_tower_loss_ends_with_public_structure_reason() {
    for (loser, winner) in [(Team::Radiant, Team::Dire), (Team::Dire, Team::Radiant)] {
        let (mut server, seats) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .immortal_structures(false)
            .with_replay_parity()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        let killer = if winner == Team::Radiant {
            seats[0]
        } else {
            seats[1]
        };
        let t1 = server.tower(killer, loser, rules::LANE_MID, 1);
        let t1_id = t1.id();
        let cp = server.checkpoint();

        server.hero(killer).destroy(t1);
        let (w, stats) = server.wait_for_match_over(secs(2.0));
        assert_eq!(w, winner);
        assert_eq!(stats.slots[0].deaths, 0);
        assert_eq!(stats.slots[1].deaths, 0);

        for seat in seats {
            let destroyed = server
                .events_for(seat)
                .since(cp)
                .find(|ev| {
                    matches!(
                        ev,
                        EventKind::StructureDestroyed { unit, team, .. }
                            if *unit == t1_id && *team == loser
                    )
                })
                .is_some();
            assert!(
                destroyed,
                "seat {seat:?} must receive public StructureDestroyed for mid T1"
            );
        }
    }
}

#[test]
fn solomid_side_tier_ones_stand_invulnerable_unlike_full_map() {
    let (mut solo, [sr, sd]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .level(25)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER),
            SeatSpec::dire(HeroId::LINA)
                .level(25)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER),
        ])
        .build();

    for (team, attacker) in [(Team::Dire, sr), (Team::Radiant, sd)] {
        for lane in [rules::LANE_TOP, rules::LANE_BOT] {
            let t = solo.tower(attacker, team, lane, 1);
            let t_snap = solo.unit_view(t);
            assert!(
                t_snap.is_invulnerable(),
                "SoloMid {team:?} lane {lane} T1 must carry INVULNERABLE status"
            );
            let t_pos = t_snap.pos;
            let hp_before = t_snap.hp;
            solo.hero(attacker).at(t_pos + Vec2::from_ints(350, 0));
            let res = solo.hero(attacker).try_order(Order::Attack {
                target: Target::Unit(t.id()),
            });
            solo.advance(secs(1.0));
            assert!(
                !res.is_accepted() || solo.unit_view(t).hp == hp_before,
                "SoloMid side T1 must take zero damage"
            );
            assert!(!solo.is_match_over());
        }
    }

    // Contrast on default full map: side T1s are vulnerable and fall to attacks.
    let (mut full, [fr, _fd]) = TestServer::builder()
        .map(MapId(0))
        .preset(RulePreset::Default)
        .no_creeps()
        .immortal_structures(false)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .level(25)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let top_t1 = full.tower(fr, Team::Dire, rules::LANE_TOP, 1);
    assert!(
        !full.unit_view(top_t1).is_invulnerable(),
        "default map side T1 must not be invulnerable"
    );
    let pos = full.unit_view(top_t1).pos;
    full.hero(fr).at(pos + Vec2::from_ints(350, 0));
    full.hero(fr).attack(top_t1);
    full.wait_for_structure_down(fr, top_t1, secs(15.0));
}

#[test]
fn solomid_immortal_structures_survive_sustained_damage() {
    let (mut server, [r, _d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(true)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .level(25)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER)
                .item(ItemId::RAPIER),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
    let t1_id = t1.id();
    let t1_pos = server.unit_view(t1).pos;
    let cp = server.checkpoint();

    server.hero(r).at(t1_pos + Vec2::from_ints(350, 0));
    server.hero(r).attack(t1);
    server.advance(secs(8.0));

    let damaged = server
        .events_for(r)
        .since(cp)
        .find(|ev| {
            matches!(
                ev,
                EventKind::Damaged { target, amount, .. } if *target == t1_id && *amount > 0
            )
        })
        .is_some();
    assert!(damaged, "immortal tower still takes and reports damage");
    assert!(
        server.unit_view(t1).hp >= 1,
        "immortal tower stays at >= 1 HP"
    );
    assert!(!server.is_match_over());
}

#[test]
fn solomid_immortal_heroes_survive_lethal_blows() {
    let (mut server, [lion, cm]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_heroes(true)
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FINGER_OF_DEATH, 3),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(1),
        ])
        .build();

    for _ in 0..3 {
        server.hero(lion).refresh();
        server
            .hero(lion)
            .cast_on(AbilityId::FINGER_OF_DEATH, cm)
            .until_cast();
        server.advance(secs(1.0));
        assert!(server.is_alive(cm), "immortal hero stays alive");
        assert!(
            server.view(cm).hp >= 1 && server.view(cm).hp <= 25,
            "immortal hero clamped near 1 HP, got {}",
            server.view(cm).hp
        );
        assert_eq!(server.player(cm).deaths, 0);
        assert!(!server.is_match_over());
    }
}

#[test]
fn solomid_courier_death_does_not_spend_hero_life() {
    let (mut server, [r, d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let courier = server.courier(r).expect("Radiant courier");

    server.hero(d).destroy(courier);
    server.advance(ms(100));
    assert_eq!(server.player(r).deaths, 0);
    assert!(!server.is_match_over());
}

#[test]
fn solomid_death_limit_and_fixed_respawn_overrides() {
    let (mut server, [r, d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .death_limit(4)
        .fixed_respawn(secs(5.0))
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(20),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    for death in 1..=3u16 {
        server.hero(d).destroy(r);
        server.advance(ms(67));
        assert_eq!(server.player(r).deaths, death);
        assert!(
            !server.is_match_over(),
            "death {death} must not end a 4-death match"
        );
        let rem = server.player(r).respawn_remaining();
        assert!(
            rem > secs(4.0) && rem <= secs(5.1),
            "fixed 5s respawn override must apply at level 20, got {rem:?}"
        );
        server.advance(secs(4.0));
        assert!(
            !server.is_alive(r),
            "still dead before 5s fixed respawn expires"
        );
        server.wait_for_respawn(r, secs(2.0));
        break_fountain_invuln(&mut server, r);
    }

    server.hero(d).destroy(r);
    let (winner, stats) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Dire);
    assert_eq!(stats.slots[0].deaths, 4);
}

#[test]
fn solomid_simultaneous_both_sides_loss_draws_in_either_order() {
    for by_tower in [[false, false], [true, true], [true, false], [false, true]] {
        let (mut server, [r, d]) = TestServer::builder()
            .map(DOTA_ID)
            .preset(RulePreset::SoloMid)
            .no_creeps()
            .immortal_structures(false)
            .fixed_respawn(secs(1.0))
            .with_replay_parity()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();

        if !by_tower[0] {
            server.hero(d).destroy(r);
            server.wait_for_respawn(r, secs(3.0));
            break_fountain_invuln(&mut server, r);
        }
        if !by_tower[1] {
            server.hero(r).destroy(d);
            server.wait_for_respawn(d, secs(3.0));
            break_fountain_invuln(&mut server, d);
        }

        // Bring any tower victim below 1000 HP first, then deliver lethal Pure Cheat::Damage to both
        // victims in the exact same tick so both lethal hits resolve together in `resolve_hits` -> Draw!
        let r_target = if by_tower[0] {
            let t = server.tower(d, Team::Radiant, rules::LANE_MID, 1);
            server
                .hero(d)
                .damage_on(t, 1000, bota_proto::DamageKind::Pure);
            t.id()
        } else {
            server.entity_of(d, r).expect("Dire sees Radiant")
        };
        let d_target = if by_tower[1] {
            let t = server.tower(r, Team::Dire, rules::LANE_MID, 1);
            server
                .hero(r)
                .damage_on(t, 1000, bota_proto::DamageKind::Pure);
            t.id()
        } else {
            server.entity_of(r, d).expect("Radiant sees Dire")
        };

        server.step_seat_orders(&[
            (
                r,
                IssuedOrder::hero(Order::Cheat {
                    cheat: Cheat::Damage {
                        target: Target::Unit(d_target),
                        amount: 1000,
                        kind: bota_proto::DamageKind::Pure,
                    },
                }),
            ),
            (
                d,
                IssuedOrder::hero(Order::Cheat {
                    cheat: Cheat::Damage {
                        target: Target::Unit(r_target),
                        amount: 1000,
                        kind: bota_proto::DamageKind::Pure,
                    },
                }),
            ),
        ]);
        let (winner, _) = server.wait_for_match_over(secs(1.0));
        assert_eq!(
            winner,
            Team::Neutral,
            "simultaneous loss ({by_tower:?}) must draw"
        );
    }
}

#[test]
fn solomid_simultaneous_first_hero_deaths_continue_match() {
    let (mut server, [r, d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    server.step_seat_orders(&[
        (
            r,
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Suicide,
            }),
        ),
        (
            d,
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Suicide,
            }),
        ),
    ]);
    server.advance(ms(100));
    assert!(!server.is_match_over());
    assert_eq!(server.player(r).deaths, 1);
    assert_eq!(server.player(d).deaths, 1);
}

#[test]
fn solomid_continues_past_ten_and_twenty_minutes_and_resolves_victory() {
    let (mut server, [r, _d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .immortal_structures(false)
        .at_game_time(19 * 60 + 58)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    assert!(server.clock_secs() >= 19 * 60 + 55);
    assert!(!server.is_match_over());

    let gold_before = server.player(r).gold();
    server.advance(secs(5.0));
    assert!(server.clock_secs() >= 20 * 60 + 2);
    assert!(!server.is_match_over(), "SoloMid plays past 20 minutes");
    assert!(
        server.player(r).gold() > gold_before,
        "passive gold continues past 20 minutes"
    );

    server.hero(r).buy(ItemId::BOOTS);
    assert!(server.view(r).has_item(ItemId::BOOTS));

    let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
    server.hero(r).destroy(t1);
    let (winner, _) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Radiant);
    assert!(
        server.is_match_over(),
        "match permanently terminated after victory"
    );
}

#[test]
fn default_maps_do_not_end_on_tower_or_second_hero_death() {
    for map_id in [MapId(0), MapId(1)] {
        let (r_spot, d_spot) = if map_id == MapId(1) {
            (rules::DEMO_LANE_CORNERS[0], rules::DEMO_LANE_CORNERS[1])
        } else {
            (ARENA_WEST, ARENA_EAST)
        };
        let (mut server, [r, d]) = TestServer::builder()
            .map(map_id)
            .preset(RulePreset::Default)
            .no_creeps()
            .immortal_structures(false)
            .fixed_respawn(secs(1.0))
            .with_replay_parity()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(r_spot),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(d_spot),
            ])
            .build();

        for _ in 0..2 {
            server.hero(d).destroy(r);
            server.wait_for_respawn(r, secs(3.0));
            break_fountain_invuln(&mut server, r);
        }
        assert!(!server.is_match_over(), "map {map_id:?} survives 2 deaths");

        let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
        server.hero(r).destroy(t1);
        server.advance(ms(100));
        assert!(
            !server.is_match_over(),
            "map {map_id:?} survives mid T1 loss"
        );
    }
}

#[test]
fn solomid_replay_parity_preserves_result_stats_and_rule_overrides() {
    let (mut server, [r, _d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .death_limit(10)
        .fixed_respawn(secs(10.0))
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let cp0 = server.checkpoint();
    let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
    server.hero(r).destroy(t1);
    let (winner, stats) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Radiant);
    assert!(stats.duration > 0);
    server.assert_all_replay_parity_since(cp0);

    let records = TestServer::replay_records(&mut server);
    let info = records
        .iter()
        .find_map(|rec| match rec {
            bota_proto::ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info),
            _ => None,
        })
        .expect("MatchStart in replay");
    assert_eq!(info.rules.death_limit, 10);
    assert_eq!(info.rules.fixed_respawn_ticks, Some(300));
    let mut recorder = Recorder::new();
    recorder.start(info);
    let meta = decode_meta(&recorder.finish()).expect("valid replay meta");
    let rules_rec = meta
        .records
        .iter()
        .find_map(|rec| match rec {
            MetaRecord::MatchRules(r) => Some(r),
            _ => None,
        })
        .expect("MatchRules record");
    assert_eq!(rules_rec.death_limit, 10);
    assert_eq!(rules_rec.fixed_respawn_ticks, Some(300));
}

// ---------------------------------------------------------------------------
// Match flow: Ancients, kills, XP, gold pools, net worth, respawns, attribution
// ---------------------------------------------------------------------------

#[test]
fn ancient_fall_wins_and_simultaneous_both_ancients_draw() {
    let (mut server, [r, _d]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::Default)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let dire_ancient = server.ancient(r, Team::Dire);
    let anc_id = dire_ancient.id();
    let cp = server.checkpoint();

    server.hero(r).destroy(dire_ancient);
    let (winner, _) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Radiant);
    assert!(
        server
            .events_for(r)
            .since(cp)
            .find(|ev| matches!(
                ev,
                EventKind::StructureDestroyed { unit, kind: UnitKind::Ancient, .. } if *unit == anc_id
            ))
            .is_some()
    );

    let (mut draw_srv, [dr, dd]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::Default)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let r_anc = draw_srv.ancient(dd, Team::Radiant).id();
    let d_anc = draw_srv.ancient(dr, Team::Dire).id();
    draw_srv.step_seat_orders(&[
        (
            dr,
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Destroy {
                    target: Target::Unit(d_anc),
                },
            }),
        ),
        (
            dd,
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Destroy {
                    target: Target::Unit(r_anc),
                },
            }),
        ),
    ]);
    let (draw_w, _) = draw_srv.wait_for_match_over(secs(1.0));
    assert_eq!(draw_w, Team::Neutral);
}

#[test]
fn creep_last_hit_allied_xp_split_and_deny_rules() {
    let (mut server, [r0, r1, d0]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(0, 200)),
        ])
        .build();

    // Spawn a Dire melee creep near Radiant pair via CreateCreeps (enemy=true).
    server.create_creeps(r0, true, ARENA_WEST + Vec2::from_ints(80, 120));
    let creep = server
        .lane_creeps(r0, Team::Dire)
        .into_iter()
        .find(|&c| server.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    let g0 = server.player(r0).gold();
    let xp0 = server.player(r0).xp;
    let xp1 = server.player(r1).xp;

    server.hero(r0).destroy(creep);
    server.advance(ms(100));

    let paid = server.player(r0).gold() - g0;
    assert!(
        (rules::MELEE_CREEP_BOUNTY.min..=rules::MELEE_CREEP_BOUNTY.max).contains(&paid),
        "melee creep last hit paid {paid}, expected {:?}",
        rules::MELEE_CREEP_BOUNTY
    );
    assert_eq!(server.player(r0).creep_score.expect("cs").last_hits, 1);
    assert_eq!(server.player(r0).xp - xp0, rules::MELEE_CREEP_XP / 2);
    assert_eq!(server.player(r1).xp - xp1, rules::MELEE_CREEP_XP / 2);

    // Deny: Radiant kills own Radiant melee creep -> 1 deny, 0 gold, 0 XP for allies, reduced XP for Dire!
    server.create_creeps(r0, false, ARENA_WEST + Vec2::from_ints(80, 120));
    let own = server
        .lane_creeps(r0, Team::Radiant)
        .into_iter()
        .find(|&c| server.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Radiant melee creep");
    let g0_b = server.player(r0).gold();
    let xp0_b = server.player(r0).xp;
    let d_xp_b = server.player(d0).xp;

    server.hero(r0).destroy(own);
    server.advance(ms(100));
    assert_eq!(server.player(r0).creep_score.expect("cs").denies, 1);
    assert_eq!(server.player(r0).gold(), g0_b, "deny pays no gold");
    assert_eq!(server.player(r0).xp, xp0_b, "deny pays no XP to denier");
    assert_eq!(
        server.player(d0).xp - d_xp_b,
        rules::MELEE_CREEP_XP * rules::DENIED_XP_PCT / 100,
        "nearby enemy receives reduced denied XP"
    );
}

#[test]
fn hero_kill_bounty_first_blood_streak_and_assist_gold() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 3000)
        .fixed_respawn(secs(1.0))
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(4),
        ])
        .build();
    let d_id = server.entity_of(r, d).expect("d_id");
    let r_gold0 = server.player(r).gold();
    let d_gold0 = server.player(d).gold();
    let cp = server.checkpoint();

    server.hero(r).destroy(d);
    server.advance(ms(100));

    let r_gain = server.player(r).gold() - r_gold0;
    let d_loss = d_gold0 - server.player(d).gold();
    assert_eq!(
        d_loss,
        d_gold0 / rules::DEATH_GOLD_LOSS_SHARE,
        "death loss is NW / 40"
    );
    let killer_bounty = 100 + 40 + 135;
    let assist = bota_core::assist_gold(
        d_gold0 - d_loss,
        1,
        i64::from(r_gold0 + killer_bounty),
        i64::from(d_gold0 - d_loss),
    );
    assert_eq!(
        r_gain,
        killer_bounty + assist,
        "First Blood + level 4 + assist gold"
    );
    assert_eq!(server.player(r).kills, 1);
    assert_eq!(server.player(r).creep_score.expect("cs").last_hits, 0);
    assert_eq!(
        server.player(r).xp,
        hero_kill_xp(server.player(d).xp, 0, 4),
        "kill XP formula matches victim XP and level"
    );

    let died_bounty = server
        .events_for(r)
        .since(cp)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Died { unit, bounty, .. } if unit == d_id => bounty,
            _ => None,
        });
    assert_eq!(died_bounty, Some(r_gain));

    // Build a 3-kill streak on Radiant, then have Dire end it -> streak XP bonus!
    for _ in 0..2 {
        server.wait_for_respawn(d, secs(3.0));
        break_fountain_invuln(&mut server, d);
        server.hero(d).at(ARENA_WEST + Vec2::from_ints(150, 0));
        server.hero(r).destroy(d);
        server.advance(ms(100));
    }
    assert_eq!(server.player(r).kills, 3);
    server.wait_for_respawn(d, secs(3.0));
    break_fountain_invuln(&mut server, d);
    server.hero(d).at(ARENA_WEST + Vec2::from_ints(150, 0));

    let r_lvl = server.player(r).level;
    let r_xp = server.player(r).xp;
    let d_xp0 = server.player(d).xp;
    server.hero(d).destroy(r);
    server.advance(ms(100));
    assert_eq!(
        server.player(d).xp - d_xp0,
        hero_kill_xp(r_xp, 3, i32::from(r_lvl)),
        "ending a 3-kill streak pays truncated streak XP per victim level"
    );
}

#[test]
fn passive_gold_and_xp_start_after_horn_continue_while_dead_and_pay_reliable_gold() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 300) // 10s pregame so horn stays ahead of builder setup
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    assert_eq!(server.player(r).gold(), 600);
    assert_eq!(server.player(d).gold(), 600);

    server.advance(secs(1.0));
    assert_eq!(server.player(r).gold(), 600, "no passive gold before horn");
    assert_eq!(server.player(r).xp, 0, "no passive XP before horn");

    server.start_game();
    server.hero(d).destroy(r);
    server.advance(ms(67));
    assert!(!server.is_alive(r));
    let gold_at_death = server.player(r).gold();
    let xp_at_death = server.player(r).xp;

    server.advance(secs(6.0));
    assert!(
        server.player(r).gold() >= gold_at_death + 8,
        "passive gold continues while dead"
    );
    assert!(
        server.player(r).xp >= xp_at_death + 4,
        "passive XP continues while dead"
    );
    assert_eq!(passive_gold_by(120 * rules::TICKS_PER_SECOND), 180);
    assert_eq!(passive_gold_by(240 * rules::TICKS_PER_SECOND), 360);

    // Passive gold is RELIABLE (untouched by death gold loss).
    let (mut rel_srv, [rr, rd]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 0)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    rel_srv
        .hero(rr)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert!(rel_srv.player(rr).gold() <= 2);
    rel_srv.advance(secs(10.0));
    let before_death = rel_srv.player(rr).gold();
    assert!(before_death >= 14, "accumulated reliable passive gold");
    rel_srv.hero(rd).destroy(rr);
    rel_srv.advance(ms(67));
    assert!(
        rel_srv.player(rr).gold() >= before_death,
        "death penalty must not deduct from reliable passive gold"
    );
}

#[test]
fn death_gold_loss_charges_nw_over_40_from_unreliable_only_including_items() {
    let blink = ItemId::BLINK_DAGGER;
    let blink_cost = price_of(blink);
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(600 + blink_cost),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    server.hero(r).buy(blink);
    assert_eq!(server.player(r).gold(), 600);
    assert!(server.view(r).has_item(blink));

    let expected_loss = (600 + blink_cost) / rules::DEATH_GOLD_LOSS_SHARE;
    server.hero(d).destroy(r);
    server.advance(ms(67));
    assert_eq!(
        server.player(r).gold(),
        600 - expected_loss,
        "death loss must include Blink Dagger value in NW/40"
    );

    // Purse cap: when NW/40 exceeds remaining unreliable gold, purse floors at 0.
    let (mut cap_srv, [cr, cd]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(blink_cost + 20),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    cap_srv.hero(cr).buy(blink);
    assert_eq!(cap_srv.player(cr).gold(), 20);
    cap_srv.hero(cd).destroy(cr);
    cap_srv.advance(ms(67));
    assert_eq!(
        cap_srv.player(cr).gold(),
        0,
        "death loss never drives gold negative"
    );
}

#[test]
fn last_hits_and_objectives_pay_unreliable_gold_only() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    server
        .hero(r)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert_eq!(server.player(r).gold(), 0);

    let r_pos = server.view(r).pos;
    server.create_creeps(r, true, r_pos + Vec2::from_ints(120, 0));
    let creep = server
        .lane_creeps(r, Team::Dire)
        .into_iter()
        .next()
        .expect("Dire creep");
    server.hero(r).destroy(creep);
    server.advance(ms(67));
    let after_lh = server.player(r).gold();
    assert!(after_lh > 0, "creep kill awards gold");

    server.hero(d).destroy(r);
    server.advance(ms(67));
    assert!(
        server.player(r).gold() < after_lh,
        "creep bounty gold is unreliable and reduced by death penalty"
    );
}

#[test]
fn net_worth_and_buyback_track_half_price_sales_ground_items_and_charges() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 3000)
        .with_spectator()
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).gold(1200),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    server.hero(r).buy(ItemId::BOOTS);
    assert_eq!(server.player(r).current_net_worth, Some(1200));
    assert_eq!(
        server
            .full_view()
            .seat_player(r)
            .expect("spectator player")
            .current_net_worth,
        Some(1200)
    );
    assert_eq!(
        server
            .view_of(d)
            .seat_player(r)
            .expect("Dire player view")
            .current_net_worth,
        None,
        "enemy cannot see Radiant current net worth"
    );

    // Wait past horn + 10s full-refund window -> sell Boots at 50% -> NW drops by 250g!
    server.start_game();
    server.advance(secs(11.0));
    let gold_before_sell = server.player(r).gold();
    let nw_before_sell = server.player(r).current_net_worth.expect("NW before sell");
    server.hero(r).sell(ItemId::BOOTS);
    let sell_refund = price_of(ItemId::BOOTS) * rules::SELL_PCT / 100;
    assert!(
        (server.player(r).gold() - gold_before_sell - sell_refund).abs() <= 1,
        "post-grace Boots sell refunds 50% ({sell_refund}g)"
    );
    let nw_after_sell = server.player(r).current_net_worth.expect("NW after sell");
    assert!(
        (nw_before_sell - nw_after_sell - (price_of(ItemId::BOOTS) - sell_refund)).abs() <= 2,
        "selling Boots at 50% drops NW by 250g ({nw_before_sell} -> {nw_after_sell})"
    );

    // Drop an owned item on the ground -> owner's NW stays preserved!
    server.hero(r).buy(ItemId::BOOTS);
    let nw_before_drop = server.player(r).current_net_worth.expect("NW before drop");
    let drop_pos = server.view(r).pos + Vec2::from_ints(50, 0);
    server.hero(r).drop_item(ItemId::BOOTS, drop_pos);
    server.advance(ms(200));
    assert!(!server.view(r).has_item(ItemId::BOOTS));
    let nw_after_drop = server.player(r).current_net_worth.expect("NW after drop");
    assert!(
        nw_after_drop >= nw_before_drop && nw_after_drop <= nw_before_drop + 2,
        "owned ground item preserves owner's current net worth ({nw_before_drop} -> {nw_after_drop})"
    );

    // Consume 1 Tango charge on a planted Iron Branch tree -> remaining charges count in NW & meta!
    server.hero(r).buy(ItemId::TANGO).buy(ItemId::IRON_BRANCH);
    let tango_cost = price_of(ItemId::TANGO);
    let nw_before_tango = server.player(r).current_net_worth.expect("own NW");
    let tree_spot = server.view(r).pos + Vec2::from_ints(120, 0);
    server.hero(r).use_item_on(ItemId::IRON_BRANCH, tree_spot);
    server.advance(ms(200));
    server.hero(r).use_item_on(ItemId::TANGO, tree_spot);
    server.advance(ms(300));

    let nw_after_charge = server.player(r).current_net_worth.expect("own NW");
    assert!(
        nw_after_charge < nw_before_tango,
        "consuming branch + 1 Tango charge reduces NW ({nw_before_tango} -> {nw_after_charge})"
    );
    assert!(
        nw_after_charge >= nw_before_tango - price_of(ItemId::IRON_BRANCH) - tango_cost,
        "remaining Tango charges still count toward NW"
    );

    let records = TestServer::replay_records(&mut server);
    let info = records
        .iter()
        .find_map(|rec| match rec {
            bota_proto::ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info),
            _ => None,
        })
        .expect("MatchStart");
    let mut recorder = Recorder::new();
    recorder.start(info);
    recorder.view(server.full_view().as_view());
    let meta = decode_meta(&recorder.finish()).expect("valid meta");
    let sampled_nw = meta.records.iter().find_map(|rec| match rec {
        MetaRecord::Sample { stats, .. } => stats
            .iter()
            .find(|(k, _)| *k == stat::NET_WORTH)
            .map(|(_, v)| *v),
        _ => None,
    });
    assert_eq!(sampled_nw, Some(i64::from(nw_after_charge)));

    // Death + Buyback conserves gold accurately.
    server.hero(r).add_gold(2000);
    let nw_pre_death = server.player(r).current_net_worth.expect("own NW");
    let gold_pre_death = server.player(r).gold();
    server.hero(r).suicide();
    server.advance(ms(100));
    let loss = nw_pre_death / rules::DEATH_GOLD_LOSS_SHARE;
    assert!(
        (server.player(r).gold() - (gold_pre_death - loss)).abs() <= 2,
        "death loss deducts NW/40"
    );
    let bb_cost = buyback_cost(nw_pre_death - loss);
    let gold_pre_bb = server.player(r).gold();
    server.hero(r).buyback();
    server.advance(ms(100));
    assert!(server.is_alive(r), "buyback immediately revives hero");
    assert!(
        (server.player(r).gold() - (gold_pre_bb - bb_cost)).abs() <= 2,
        "buyback deducts exact buyback cost"
    );
}

#[test]
fn dead_hero_identity_cooldowns_and_fountain_respawn() {
    let (mut server, [r, d]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .level(7)
                .learn(AbilityId::RAZE_NEAR, 2)
                .gold(1000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    server.hero(r).buy(ItemId::BOOTS);
    let r_id = server.view(r).id;

    server.hero(r).at(rules::DEMO_LANE_CORNERS[1]);
    server.hero(r).cast(AbilityId::RAZE_NEAR).until_cast();
    assert!(
        !server.view(r).ability_ready(AbilityId::RAZE_NEAR),
        "Raze Near is on cooldown before death"
    );

    server.hero(r).suicide();
    server.advance(ms(100));

    assert!(!server.is_alive(r));
    assert!(server.try_view(r).is_none(), "dead hero stands nowhere");
    assert_eq!(
        server.player(r).unit,
        Some(r_id),
        "own side knows dead hero identity"
    );
    assert_eq!(
        server.view_of(d).seat_player(r).expect("d player").unit,
        None,
        "enemy does not see dead hero wire unit ID"
    );
    assert!(
        server.player(r).kit.is_some(),
        "own side retains kit view while dead"
    );
    assert!(
        server
            .view_of(d)
            .seat_player(r)
            .expect("d player")
            .kit
            .is_none(),
        "enemy does not receive dead hero kit"
    );
    assert!(
        server
            .view_of(d)
            .seat_player(r)
            .expect("d player")
            .respawn_left
            > 0,
        "respawn timer is visible to both teams"
    );

    server.wait_for_respawn(r, secs(35.0));
    assert_eq!(server.view(r).id, r_id, "respawns as exact same unit ID");
    assert_eq!(
        server.view(r).pos,
        fountain_landing_aim(map_of(MapId(1)), Team::Radiant),
        "respawns at Radiant fountain landing"
    );
    assert_eq!(server.view(r).hp, server.view(r).max_hp, "full HP");
    assert_eq!(server.view(r).mana, server.view(r).max_mana, "full mana");
    assert_eq!(server.player(r).level, 7, "level preserved");
    assert!(server.view(r).has_item(ItemId::BOOTS), "items preserved");
    assert_eq!(
        server.view(r).move_speed,
        Fixed::from_int(SHADOW_FIEND.move_speed + 45),
        "boots speed active immediately"
    );
    assert!(
        server.view(r).ability_ready(AbilityId::RAZE_NEAR),
        "cooldown ticked down while dead"
    );
}

#[test]
fn neutral_creep_kill_enforces_minimum_26s_respawn_timer() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    server.spawn_neutrals();
    let home = server
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::CreepNeutral)
        .expect("spawned camp neutral")
        .pos;
    server
        .hero(r)
        .at(home + Vec2::from_ints(80, 0))
        .set_pools(1, 0);
    let neut_id = server
        .view_of(r)
        .units()
        .find(|u| u.kind == UnitKind::CreepNeutral)
        .expect("Radiant sees camp neutral")
        .id;
    let neut = server.unit_handle(r, neut_id);
    server.hero(r).attack(neut);
    server.wait_for_death(r, secs(8.0));

    let r_wait = server.player(r).respawn_remaining();
    let d_wait = server
        .view_of(d)
        .seat_player(r)
        .expect("Dire sees respawn")
        .respawn_remaining();
    assert_eq!(
        r_wait, d_wait,
        "respawn timer shown identically to both sides"
    );
    assert!(
        r_wait >= secs(25.0) && r_wait <= secs(26.1),
        "neutral kill respawn must be ~26s, got {r_wait:?}"
    );
}

#[test]
fn hero_xp_level_thresholds_and_level_30_at_66600() {
    let (mut server, [r, _d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    server.hero(r).experience(66_599);
    assert_eq!(server.player(r).level, 29);
    server.hero(r).experience(1);
    assert_eq!(server.player(r).level, 30);

    let increments = [
        0, 250, 400, 550, 800, 850, 925, 1050, 1150, 1225, 1300, 1375, 1450, 1525, 1600, 1675,
        1750, 1825, 1900, 2000, 2200, 2400, 2600, 2800, 3000, 4000, 5000, 6000, 7000, 8000,
    ];
    let mut total = 0;
    for (idx, inc) in increments.into_iter().enumerate() {
        total += inc;
        assert_eq!(rules::XP_THRESHOLDS[idx], total, "level {}", idx + 1);
    }
    assert_eq!(hero_kill_xp(36_600, 0, 25), 4858);
    assert_eq!(hero_kill_xp(60_000, 0, 29), 4858);
}

#[test]
fn match_stats_record_hero_and_structure_damage() {
    let (mut server, [r, d]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .immortal_structures(false)
        .with_replay_parity()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(10),
        ])
        .build();
    let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
    let t1_pos = server.unit_view(t1).pos;

    server.hero(r).attack(d).until_hit();
    server.hero(r).stop();

    server.hero(r).at(t1_pos + Vec2::from_ints(350, 0));
    let t_hp0 = server.unit_view(t1).hp;
    server.hero(r).attack(t1);
    server.wait_until(secs(3.0), "Radiant damages Dire T1", |s| {
        s.unit_view(t1).hp < t_hp0
    });

    server.hero(r).destroy(t1);
    let (winner, stats) = server.wait_for_match_over(secs(2.0));
    assert_eq!(winner, Team::Radiant);
    assert!(stats.slots[0].hero_damage > 0, "recorded hero damage");
    assert!(
        stats.slots[0].structure_damage > 0,
        "recorded structure damage"
    );
    assert_eq!(stats.slots[1].structure_damage, 0, "Dire hit no building");
}

#[test]
fn fountain_respawn_invulnerability_order_rules_linger_and_autoattack_suppression() {
    let setup_risen = || {
        let (mut server, [r, d]) = TestServer::builder()
            .no_creeps()
            .fixed_respawn(secs(1.0))
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .gold(1000)
                    .item(ItemId::IRON_BRANCH),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        assert!(
            !server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE),
            "hero does not start match with FountainInvulnerable"
        );
        server.hero(d).destroy(r);
        server.wait_for_respawn(r, secs(3.0));
        assert!(
            server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE),
            "respawned hero holds FountainInvulnerable"
        );
        assert!(server.view(r).is_invulnerable());
        (server, r, d)
    };

    // Shop, swap, learn preserve FountainInvulnerable; Move (direct or queued) breaks it!
    {
        let (mut server, r, _d) = setup_risen();
        server.hero(r).buy(ItemId::TANGO);
        assert!(server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));

        server.hero(r).move_item(ItemSlot(0), ItemSlot(1));
        server.advance(ms(67));
        assert!(server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));

        server.hero(r).sell_slot(ItemSlot(1));
        server.advance(ms(67));
        assert!(server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));

        server.hero(r).order(Order::Learn {
            slot: AbilitySlot(0),
        });
        server.advance(ms(67));
        assert!(server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));

        server.hero(r).move_to(Vec2::ZERO);
        server.advance(ms(100));
        assert!(!server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));
        assert!(!server.view(r).is_invulnerable());
    }

    // Queued Move also breaks FountainInvulnerable.
    {
        let (mut server, r, _d) = setup_risen();
        server.hero(r).order_queued(Order::Move {
            target: Target::Pos(Vec2::ZERO),
        });
        server.advance(ms(100));
        assert!(!server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));
    }

    // Auto-attack suppression while untouchable + Rejuvenation linger drop outside fountain:
    {
        let (mut server, r, d) = setup_risen();
        // Let Fountain Rejuvenation aura refresh on risen hero; stage a stationary Dire demo creep
        // right beside ARENA_WEST so it stays in place while r waits out the 3.0s linger!
        server.advance(ms(200));
        server.hero(d).at(ARENA_WEST + Vec2::from_ints(150, 0));
        server
            .hero(d)
            .demo_spawn_unit(bota_proto::DemoUnit::LaneCreep {
                kind: UnitKind::CreepMelee,
                tier: bota_proto::CreepTier::Normal,
            });
        let creep = server.require_unit(d, |u| u.kind == UnitKind::CreepMelee);
        while server.unit_view(creep).team != Team::Dire {
            server.unit(creep).demo_swap_team();
        }
        server
            .unit(creep)
            .at(ARENA_WEST + Vec2::from_ints(150, 0))
            .hold();
        server
            .hero(d)
            .at(ARENA_EAST + Vec2::from_ints(1500, 0))
            .hold();
        server.hero(r).cheat(Cheat::Teleport { at: ARENA_WEST });
        assert!(
            server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE),
            "invulnerability lingers with fountain Rejuvenation after leaving fountain"
        );
        let creep_hp0 = server.unit_view(creep).hp;
        server.advance(secs(1.0));
        assert!(server.view(r).has_effect(EffectId::FOUNTAIN_INVULNERABLE));
        assert_eq!(
            server.unit_view(creep).hp,
            creep_hp0,
            "risen hero must not auto-attack while untouchable"
        );

        server.wait_for_effect_end(r, EffectId::FOUNTAIN_INVULNERABLE, secs(4.0));
        server.wait_until(secs(3.0), "hero engages enemy after buff lifts", |s| {
            s.try_unit_view_for(r, creep)
                .is_none_or(|c| c.hp < creep_hp0)
        });
    }
}

#[test]
fn arcane_rune_cast_rates_visible_to_allies_and_spectator_only() {
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    server.hero(r).demo_rune(RuneKind::Arcane);
    server.advance(ms(100));
    let rune_id = server
        .view_of(r)
        .rune_of_kind(RuneKind::Arcane)
        .expect("spawned Arcane rune")
        .id;
    server.hero(r).take(rune_id);
    server.wait_for_effect(r, EffectId::RUNE_ARCANE, secs(3.0));

    assert_eq!(
        server.view(r).cast_rates,
        Some((7_500, 7_000)),
        "own side sees Arcane cast rates"
    );
    assert_eq!(
        server
            .full_view()
            .seat_hero(r)
            .expect("spectator unit")
            .cast_rates,
        Some((7_500, 7_000)),
        "spectator sees Arcane cast rates"
    );
    assert_eq!(
        server
            .view_of(d)
            .seat_hero(r)
            .expect("Dire sees Radiant")
            .cast_rates,
        None,
        "enemy sees hero without Arcane cast rates"
    );
}

#[test]
fn kill_credit_20s_window_sole_vs_shared_creep_finish_and_fogged_assists() {
    // Case 1: Sole hero damager -> Radiant creep finishes Dire hero -> credited to sole damager, 0 self-assist!
    {
        let (mut server, [_r0, r1, d0]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(60, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            ])
            .build();
        let r1_dire_id = server.entity_of(d0, r1).expect("Dire sees r1");
        let d0_dire_id = server.view(d0).id;

        server.hero(r1).attack(d0).until_hit();
        server.hero(r1).stop();
        server.create_creeps(r1, false, ARENA_WEST + Vec2::from_ints(120, 0));
        server.hero(r1).at(ARENA_WEST + Vec2::from_ints(-1200, 0));
        server.hero(d0).set_pools(1, 0);
        let cp = server.checkpoint();
        server.wait_for_death(d0, secs(5.0));

        assert_eq!(server.player(r1).kills, 1, "sole damager gets kill");
        assert_eq!(server.player(r1).assists, 0, "no self-assist");
        let died = server
            .events_for(d0)
            .since(cp)
            .all()
            .find_map(|e| match &e.kind {
                EventKind::Died {
                    unit,
                    credited_hero,
                    assists,
                    ..
                } if *unit == d0_dire_id => Some((credited_hero.as_deref().copied(), *assists)),
                _ => None,
            })
            .expect("public Died event");
        assert_eq!(died.0, Some(r1_dire_id));
        assert_eq!(died.1, 0);
    }

    // Case 2: After 20s window expires, creep finish has NO credited hero and NO assists!
    {
        let (mut server, [r0, d0]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            ])
            .build();
        let d0_rad_id = server.entity_of(r0, d0).expect("Radiant sees d0");

        server.hero(r0).attack(d0).until_hit();
        server.hero(r0).stop();
        server.hero(r0).at(ARENA_WEST + Vec2::from_ints(-1500, 0));

        server.advance(secs(21.0));
        server.create_creeps(r0, false, ARENA_WEST + Vec2::from_ints(120, 0));
        server.hero(d0).set_pools(1, 0);
        let cp = server.checkpoint();
        server.wait_for_death(d0, secs(5.0));

        assert_eq!(server.player(r0).kills, 0);
        assert_eq!(server.player(r0).assists, 0);
        let died = server
            .events_for(r0)
            .since(cp)
            .all()
            .find_map(|e| match &e.kind {
                EventKind::Died {
                    unit,
                    credited_hero,
                    assists,
                    ..
                } if *unit == d0_rad_id => Some((credited_hero.as_deref().copied(), *assists)),
                _ => None,
            })
            .expect("Died event");
        assert_eq!(died.0, None, "expired damager not credited");
        assert_eq!(died.1, 0, "expired damager gets no assist");
    }

    // Case 3: TWO Radiant damagers -> creep finish has NO sole credited hero, BOTH get assists;
    // previous-life damage cleared after respawn!
    {
        let (mut server, [r0, r1, d0]) = TestServer::builder()
            .no_creeps()
            .fixed_respawn(secs(1.0))
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(60, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(140, 0)),
            ])
            .build();
        let d0_rad_id = server.entity_of(r0, d0).expect("Radiant sees d0");

        server.hero(r0).attack(d0).until_hit();
        server.hero(r0).stop();
        server.hero(r1).attack(d0).until_hit();
        server.hero(r1).stop();
        server.create_creeps(r1, false, ARENA_WEST + Vec2::from_ints(140, 0));
        server.hero(r0).at(ARENA_WEST + Vec2::from_ints(-1200, 0));
        server.hero(r1).at(ARENA_WEST + Vec2::from_ints(-1200, 100));
        server.hero(d0).set_pools(1, 0);
        let cp = server.checkpoint();
        server.wait_for_death(d0, secs(5.0));

        assert_eq!(server.player(r0).kills, 0);
        assert_eq!(server.player(r1).kills, 0);
        assert_eq!(server.player(r0).assists, 1);
        assert_eq!(server.player(r1).assists, 1);
        let died = server
            .events_for(r0)
            .since(cp)
            .all()
            .find_map(|e| match &e.kind {
                EventKind::Died {
                    unit,
                    credited_hero,
                    assists,
                    ..
                } if *unit == d0_rad_id => Some((credited_hero.as_deref().copied(), *assists)),
                _ => None,
            })
            .expect("shared creep finish Died");
        assert_eq!(died.0, None);
        assert_eq!(died.1, 0b11);

        server.wait_for_respawn(d0, secs(3.0));
        break_fountain_invuln(&mut server, d0);
        server.hero(d0).at(ARENA_WEST + Vec2::from_ints(140, 0));
        server.hero(d0).set_pools(1, 0);
        server.wait_until(secs(5.0), "d0 dies again to creep", |s| {
            s.player(d0).deaths == 2
        });
        assert_eq!(server.player(r0).assists, 1, "no stale assist");
        assert_eq!(server.player(r1).assists, 1, "no stale assist");
    }
}

#[test]
fn structure_destroyed_event_reports_kind_lane_tier_and_ranged() {
    let (mut server, [r, _d]) = TestServer::builder()
        .no_creeps()
        .immortal_structures(false)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let t1 = server.tower(r, Team::Dire, rules::LANE_MID, 1);
    let t1_id = t1.id();
    let cp = server.checkpoint();

    server.hero(r).destroy(t1);
    server.advance(ms(100));

    let found = server
        .events_for(r)
        .since(cp)
        .all()
        .find_map(|e| match e.kind {
            EventKind::StructureDestroyed {
                unit,
                kind,
                lane,
                tier,
                ranged,
                ..
            } if unit == t1_id => Some((kind, lane, tier, ranged)),
            _ => None,
        });
    assert_eq!(
        found,
        Some((UnitKind::Tower, Some(rules::LANE_MID), Some(1), None))
    );
}

#[test]
fn numbered_hero_starts_and_overflow_cycling() {
    let mut specs = Vec::new();
    for i in 0..10u8 {
        if i % 2 == 0 {
            specs.push(SeatSpec::radiant(HeroId::SHADOW_FIEND));
        } else {
            specs.push(SeatSpec::dire(HeroId::SHADOW_FIEND));
        }
    }
    let (mut server, seats) = TestServer::builder()
        .map(MapId(0))
        .no_creeps()
        .fixed_respawn(secs(1.0))
        .all_vision(true)
        .seats_vec(specs)
        .build();

    let mut starts = BTreeSet::new();
    for &seat in &seats {
        let p = server.view(seat).pos;
        assert!(
            starts.insert((p.x.raw, p.y.raw)),
            "seat {seat:?} must have a distinct numbered hero start"
        );
    }

    let s0_start = server.view(seats[0]).pos;
    server.hero(seats[0]).at(ARENA_WEST);
    server.hero(seats[1]).destroy(seats[0]);
    server.wait_for_respawn(seats[0], secs(3.0));
    assert_eq!(
        server.view(seats[0]).pos,
        s0_start,
        "respawns at own numbered start"
    );

    let rad8: Vec<_> = (0..8)
        .map(|_| SeatSpec::radiant(HeroId::SHADOW_FIEND))
        .collect();
    let (srv8, st8) = TestServer::builder()
        .map(MapId(0))
        .no_creeps()
        .all_vision(true)
        .seats_vec(rad8)
        .build();
    assert_ne!(srv8.view(st8[5]).pos, srv8.view(st8[6]).pos);
    for (overflow, numbered) in [(5, 4), (6, 3), (7, 2)] {
        let base = srv8.view(st8[numbered]).pos;
        let nudged = srv8.view(st8[overflow]).pos;
        assert_ne!(nudged, base);
        assert!(
            nudged.within(base, rules::units(64)),
            "overflow seat {overflow} must nudge near seat {numbered}"
        );
    }
}

#[test]
fn duel_victory_and_scepter_synthesis_persist_through_death_and_aegis() {
    let (mut server, [lc, cm]) = TestServer::builder()
        .no_creeps()
        .fixed_respawn(secs(1.0))
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(1),
        ])
        .build();

    server.hero(cm).set_pools(1, 0);
    server.hero(lc).cast_on(AbilityId::DUEL, cm).until_cast();
    server.wait_for_effect(lc, EffectId::DUEL_DAMAGE_BOOST, secs(5.0));

    // Aegis reincarnation preserves Duel victory bonus.
    server.hero(lc).item(ItemId::AEGIS);
    server.hero(cm).respawn();
    server.advance(ms(100));
    server.hero(cm).destroy(lc);
    server.wait_until(secs(8.0), "Aegis reincarnates LC", |s| s.is_alive(lc));
    assert!(
        server.view(lc).has_effect(EffectId::DUEL_DAMAGE_BOOST),
        "Duel victory bonus persists through Aegis"
    );

    // True death without Aegis preserves Duel victory bonus.
    server.hero(cm).destroy(lc);
    server.wait_for_respawn(lc, secs(3.0));
    assert!(
        server.view(lc).has_effect(EffectId::DUEL_DAMAGE_BOOST),
        "Duel victory bonus persists through true death"
    );

    // Alchemist Scepter Synthesis persists through death!
    let (mut alc_srv, [alc, axe, dire]) = TestServer::builder()
        .no_creeps()
        .fixed_respawn(secs(1.0))
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .item("item_ultimate_scepter"),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    alc_srv.hero(alc).use_item_on("item_ultimate_scepter", axe);
    alc_srv.wait_for_effect(alc, EffectId::ALCHEMIST_SCEPTER_SYNTH, secs(3.0));

    alc_srv.hero(dire).destroy(alc);
    alc_srv.wait_for_respawn(alc, secs(3.0));
    assert!(
        alc_srv
            .view(alc)
            .has_effect(EffectId::ALCHEMIST_SCEPTER_SYNTH),
        "Alchemist Scepter Synthesis buff persists through death"
    );
}

#[test]
fn roshan_scepter_auto_consumes_on_full_bag_and_stays_dropped_when_blessed() {
    let roshan_scepter = item_by_key("item_ultimate_scepter_roshan").expect("roshan scepter");
    let (mut server, [r, d]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();

    for _ in 0..9 {
        server.hero(r).item(ItemId::IRON_BRANCH);
    }
    assert_eq!(
        server.view(r).items.iter().flatten().count(),
        9,
        "all 9 bag slots full"
    );

    let drop_pos = ARENA_WEST + Vec2::from_ints(50, 0);
    server
        .hero(d)
        .item(roshan_scepter)
        .drop_item(roshan_scepter, drop_pos);
    server.advance(ms(200));
    let loot1 = server
        .view_of(r)
        .loot
        .iter()
        .find(|l| l.item == roshan_scepter)
        .expect("dropped Roshan Scepter")
        .id;

    server.hero(r).take(loot1);
    server.wait_until(secs(3.0), "Roshan Scepter auto-consumed", |s| {
        s.player(r).has_scepter_blessing()
    });
    assert!(
        server.view_of(r).loot.iter().all(|l| l.id != loot1),
        "loot consumed off the ground"
    );

    // Second Roshan Scepter dropped for already-blessed full 9/9 hero stays on ground.
    server
        .hero(d)
        .item(roshan_scepter)
        .drop_item(roshan_scepter, drop_pos);
    server.advance(ms(200));
    let loot2 = server
        .view_of(r)
        .loot
        .iter()
        .find(|l| l.item == roshan_scepter)
        .expect("second dropped Roshan Scepter")
        .id;
    let _ = server.hero(r).try_order(Order::Take {
        target: Target::Unit(loot2),
    });
    server.advance(ms(500));
    assert!(
        server.view_of(r).loot.iter().any(|l| l.id == loot2),
        "already-blessed full hero leaves second Roshan Scepter on the ground"
    );
}

#[test]
fn clockwerk_eaten_chainmail_preserves_net_worth() {
    let (mut server, [cw, _d]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.pregame_ticks = 900)
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP).gold(2000),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let chainmail_cost = price_of(ItemId::CHAINMAIL);
    let nw0 = server.player(cw).current_net_worth.expect("own NW");

    server.hero(cw).buy(ItemId::CHAINMAIL);
    server.hero(cw).use_item_on(ItemId::CHAINMAIL, cw);
    server.advance(ms(200));
    assert!(
        !server.view(cw).has_item(ItemId::CHAINMAIL),
        "Chainmail consumed"
    );
    assert_eq!(
        server.player(cw).current_net_worth,
        Some(nw0),
        "consuming Chainmail preserves its {chainmail_cost}g cost in Net Worth"
    );
}

#[test]
fn all_pick_timer_and_fallback_hero_base_hp() {
    use bota_core::rules;
    // ECON-16 & COMB-27: All Pick 75s timer & fallback hero base HP 200.
    assert_eq!(rules::PICK_SECS, 75);
    assert_eq!((rules::HERO_HP, bota_core::HERO.max_hp), (200, 200));
}
