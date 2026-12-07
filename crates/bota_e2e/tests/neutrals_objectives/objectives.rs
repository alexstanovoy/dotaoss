//! Migrated end-to-end tests for Dota 7.42a map objectives:
//! Outposts, Watchers, and Shrines of Wisdom.

use std::cell::RefCell;

use bota_core::{DOTA_ID, SIMULATED_OBJECTIVES, map_of, rules};
use bota_proto::{
    AbilityId, ControlKind, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot, ObjectiveKind,
    ObjectiveSet, Order, RulePreset, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, secs};

fn unit_at(s: &TestServer, viewer: SeatHandle, kind: UnitKind, at: Vec2) -> EntityId {
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == kind && u.pos == at)
        .unwrap_or_else(|| {
            panic!(
                "expected {kind:?} at {at:?} in seat {} view",
                viewer.index()
            )
        })
        .id
}

fn full_unit_at(s: &TestServer, kind: UnitKind, at: Vec2) -> bota_proto::UnitView {
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == kind && u.pos == at)
        .unwrap_or_else(|| panic!("expected {kind:?} at {at:?} in spectator view"))
        .clone()
}

fn fell_radiant_mid_t2(s: &mut TestServer, actor: SeatHandle) {
    let (_, _, t2_pos) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(lane, tier, _)| *lane == rules::LANE_MID && *tier == 2)
        .expect("Radiant mid T2");
    let prev_pos = s.view(actor).pos;
    s.hero(actor).at(t2_pos + Vec2::from_ints(0, -250));
    let t2_id = unit_at(s, actor, UnitKind::Tower, t2_pos);
    s.hero(actor).destroy(t2_id);
    s.wait_until(secs(1.0), "Radiant mid T2 destroyed", |s| {
        s.full_view()
            .units
            .iter()
            .all(|u| !(u.kind == UnitKind::Tower && u.pos == t2_pos && u.hp > 0))
    });
    s.hero(actor).at(prev_pos);
}

fn setup_dire_at_radiant_outpost(
    sides: &[Team],
    opened: bool,
) -> (TestServer, Vec<SeatHandle>, Vec2) {
    let specs: Vec<SeatSpec> = sides
        .iter()
        .map(|&team| match team {
            Team::Radiant => SeatSpec::radiant(HeroId::SHADOW_FIEND),
            Team::Dire => SeatSpec::dire(HeroId::SHADOW_FIEND),
            other => panic!("unexpected team {other:?}"),
        })
        .collect();
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .seats_vec(specs)
        .build();
    s.start_game();

    let outpost = map_of(DOTA_ID).outposts[0];
    assert_eq!(outpost.home, Team::Radiant);
    if opened {
        let dire = seats
            .iter()
            .copied()
            .find(|seat| seat.team() == Team::Dire)
            .expect("Dire seat");
        fell_radiant_mid_t2(&mut s, dire);
    }
    for (idx, &seat) in seats.iter().enumerate() {
        if seat.team() == Team::Dire {
            let spot = outpost.at + Vec2::from_ints(100 + 40 * idx as i32, 100);
            s.hero(seat).at(spot).face_toward(outpost.at);
        }
    }
    s.clear_events();
    (s, seats, outpost.at)
}

fn click_order(target: EntityId) -> Order {
    Order::Attack {
        target: Target::Unit(target),
    }
}

fn light_watcher(s: &mut TestServer, seat: SeatHandle, watcher_pos: Vec2) -> bool {
    let watcher_id = unit_at(s, seat, UnitKind::Watcher, watcher_pos);
    let _ = s.hero(seat).try_order(click_order(watcher_id));
    let began = s.wait_until_opt(secs(1.0), |s| {
        s.view(seat).has_status(StatusFlags::CHANNELLING)
    });
    if began {
        s.wait_for_status_end(seat, StatusFlags::CHANNELLING, secs(2.0));
    }
    began
}

// ============================================================================
// Outposts
// ============================================================================

#[test]
fn an_outpost_is_captured_by_a_six_second_channel_once_a_tier_two_tower_has_fallen() {
    // Locked before any Radiant tier-two tower falls.
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], false);
    let (_rad, dire) = (seats[0], seats[1]);
    assert_eq!(
        full_unit_at(&s, UnitKind::Outpost, outpost_pos).team,
        Team::Radiant
    );
    let outpost_id = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);
    let _ = s.hero(dire).try_order(click_order(outpost_id));
    s.advance(secs(7.0));
    assert_eq!(
        full_unit_at(&s, UnitKind::Outpost, outpost_pos).team,
        Team::Radiant,
        "every Radiant T2 stands: no capture"
    );

    // Opened once a Radiant T2 falls.
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], true);
    let (rad, dire) = (seats[0], seats[1]);
    let outpost_id = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);
    s.hero(dire).order(click_order(outpost_id));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    assert!(
        s.view(dire)
            .abilities
            .iter()
            .all(|a| a.id != AbilityId::CAPTURE),
        "hidden capture ability has no slot in view"
    );
    // Cancel and restart cleanly to time the full 6s channel.
    s.hero(dire).stop();
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, secs(0.5));

    let mark = s.checkpoint();
    s.hero(dire).order(click_order(outpost_id));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    let started = s.game_time();
    s.wait_until(secs(8.0), "Dire captures Radiant Outpost", |s| {
        s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Captured { .. }))
    });
    let elapsed = s.game_time() - started;
    assert!(
        (secs(5.9)..=secs(6.15)).contains(&elapsed),
        "Outpost capture takes 6s, got {elapsed:?}"
    );
    assert_eq!(
        full_unit_at(&s, UnitKind::Outpost, outpost_pos).team,
        Team::Dire
    );
    assert!(!s.view(dire).has_status(StatusFlags::CHANNELLING));

    let dire_ev = s
        .events_for(dire)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Captured { unit, team, by } => Some((unit, team, by)),
            _ => None,
        })
        .expect("Dire told of capture");
    assert_eq!(dire_ev.0, outpost_id);
    assert_eq!(dire_ev.1, Team::Dire);
    assert_eq!(dire_ev.2, s.entity_of(dire, dire));

    let rad_ev = s
        .events_for(rad)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Captured { team, by, .. } => Some((team, by)),
            _ => None,
        })
        .expect("Radiant told Outpost was lost");
    assert_eq!(
        rad_ev,
        (Team::Dire, None),
        "fogged losing team is told it was lost, not by whom"
    );
}

#[test]
fn two_capturers_share_the_six_seconds() {
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire, Team::Dire], true);
    let (d1, d2) = (seats[1], seats[2]);
    let o1 = unit_at(&s, d1, UnitKind::Outpost, outpost_pos);
    let o2 = unit_at(&s, d2, UnitKind::Outpost, outpost_pos);
    let mark = s.checkpoint();
    s.hero(d1).order(click_order(o1));
    s.hero(d2).order(click_order(o2));
    s.wait_until(secs(1.0), "both Dire heroes channel capture", |s| {
        s.view(d1).has_status(StatusFlags::CHANNELLING)
            && s.view(d2).has_status(StatusFlags::CHANNELLING)
    });
    let started = s.game_time();
    s.wait_until(secs(5.0), "two capturers finish in ~3s", |s| {
        s.events_for(d1)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Captured { .. }))
    });
    let elapsed = s.game_time() - started;
    assert!(
        (secs(2.85)..=secs(3.15)).contains(&elapsed),
        "two capturers halve capture time to 3s, got {elapsed:?}"
    );
}

#[test]
fn a_stun_or_a_move_breaks_the_capture_and_its_progress_is_lost() {
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], true);
    let dire = seats[1];
    let outpost_id = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);

    // Halfway stun breaks capture and resets progress.
    s.hero(dire).order(click_order(outpost_id));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(3.0));
    s.hero(dire).stun(dire, secs(0.4));
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, secs(0.5));
    s.wait_for_status_end(dire, StatusFlags::STUNNED, secs(1.0));

    // Halfway move also breaks capture and loses all progress.
    s.hero(dire).order(click_order(outpost_id));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(3.0));
    let away = s.view(dire).pos + Vec2::from_ints(0, 200);
    s.hero(dire).move_to(away);
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, secs(0.5));
    assert_eq!(
        full_unit_at(&s, UnitKind::Outpost, outpost_pos).team,
        Team::Radiant,
        "neither half channel captured the Outpost"
    );

    // Starting over takes the full 6s again.
    s.hero(dire).at(outpost_pos + Vec2::from_ints(140, 100));
    let mark = s.checkpoint();
    s.hero(dire).order(click_order(outpost_id));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    let started = s.game_time();
    s.wait_until(secs(8.0), "full recapture completes", |s| {
        s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Captured { .. }))
    });
    let elapsed = s.game_time() - started;
    assert!(
        (secs(5.9)..=secs(6.15)).contains(&elapsed),
        "progress was lost so full 6s channel is required, got {elapsed:?}"
    );
}

#[test]
fn the_home_side_retakes_its_outpost_with_no_tower_down() {
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], true);
    let (rad, dire) = (seats[0], seats[1]);
    let dire_outpost = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);
    s.hero(dire).order(click_order(dire_outpost));
    s.wait_until(secs(8.0), "Dire captures Radiant Outpost", |s| {
        full_unit_at(s, UnitKind::Outpost, outpost_pos).team == Team::Dire
    });

    // Every Dire tower still stands, yet Radiant can recapture its own home Outpost.
    s.hero(rad).at(outpost_pos + Vec2::from_ints(-150, -150));
    let rad_outpost = unit_at(&s, rad, UnitKind::Outpost, outpost_pos);
    s.hero(rad).order(click_order(rad_outpost));
    s.wait_until(secs(8.0), "Radiant retakes its own Outpost", |s| {
        full_unit_at(s, UnitKind::Outpost, outpost_pos).team == Team::Radiant
    });

    // Clicking an allied Outpost does not begin a capture channel.
    let _ = s.hero(rad).try_order(click_order(rad_outpost));
    s.advance(secs(0.2));
    assert!(!s.view(rad).has_status(StatusFlags::CHANNELLING));
}

#[test]
fn a_scroll_carries_to_an_outpost_its_side_holds() {
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], true);
    let dire = seats[1];
    let dire_home = map_of(DOTA_ID).fountains[1];
    let tp_max = bota_core::ITEMS[ItemId::TOWN_PORTAL_SCROLL.0 as usize]
        .scroll()
        .expect("TP scroll data")
        .max_distance;

    // Before capture: TP toward Radiant's Outpost lands at nearest Dire structure, not Radiant Outpost.
    s.hero(dire).at(dire_home + Vec2::from_ints(-600, -600));
    s.hero(dire).refresh();
    s.hero(dire).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(outpost_pos),
    });
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, secs(8.0));
    assert!(
        !s.view(dire).pos.within(outpost_pos, rules::units(tp_max)),
        "Radiant's Outpost takes no Dire TP scroll"
    );

    // Capture the Outpost, then TP to it.
    s.hero(dire).at(outpost_pos + Vec2::from_ints(150, 150));
    let outpost_id = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);
    s.hero(dire).order(click_order(outpost_id));
    s.wait_until(secs(8.0), "Dire captures Outpost", |s| {
        full_unit_at(s, UnitKind::Outpost, outpost_pos).team == Team::Dire
    });

    s.hero(dire)
        .at(dire_home + Vec2::from_ints(-600, -600))
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh();
    s.hero(dire).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(outpost_pos),
    });
    s.wait_for_status(dire, StatusFlags::CHANNELLING, secs(1.0));
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, secs(8.0));
    assert!(
        s.view(dire).pos.within(outpost_pos, rules::units(tp_max)),
        "Dire TP scroll lands at captured Outpost: {:?}",
        s.view(dire).pos
    );
}

#[test]
fn an_outpost_can_be_captured_while_silenced() {
    let (mut s, seats, outpost_pos) =
        setup_dire_at_radiant_outpost(&[Team::Radiant, Team::Dire], true);
    let dire = seats[1];
    let outpost_id = unit_at(&s, dire, UnitKind::Outpost, outpost_pos);

    s.hero(dire).control(dire, ControlKind::Silence, secs(12.0));
    assert!(s.view(dire).has_status(StatusFlags::SILENCED));
    s.hero(dire).order(click_order(outpost_id));
    s.wait_until(secs(8.0), "silenced Dire captures Outpost", |s| {
        full_unit_at(s, UnitKind::Outpost, outpost_pos).team == Team::Dire
    });
    assert!(s.view(dire).has_status(StatusFlags::SILENCED));
}

// ============================================================================
// Watchers
// ============================================================================

fn setup_watcher_scene() -> (TestServer, SeatHandle, SeatHandle, Vec2) {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(watcher_pos + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    (s, rad, dire, watcher_pos)
}

#[test]
fn a_watcher_channel_takes_one_second_even_with_an_opponent_beside_it() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    s.hero(dire).at(watcher_pos + Vec2::from_ints(-100, 0));

    for (seat, before, after) in [
        (rad, None, Some(Team::Radiant)),
        (dire, Some(Team::Radiant), None),
    ] {
        let wid = unit_at(&s, seat, UnitKind::Watcher, watcher_pos);
        s.hero(seat).order(click_order(wid));
        s.wait_for_status(seat, StatusFlags::CHANNELLING, secs(1.0));
        let started = s.game_time();
        assert_eq!(
            full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
            before
        );

        s.advance(secs(0.85));
        assert!(
            s.view(seat).has_status(StatusFlags::CHANNELLING),
            "Watcher channel not finished before 1.0s"
        );
        assert_eq!(
            full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
            before
        );

        s.wait_for_status_end(seat, StatusFlags::CHANNELLING, secs(0.5));
        let elapsed = s.game_time() - started;
        assert!(
            (secs(0.9)..=secs(1.15)).contains(&elapsed),
            "Watcher channel takes 1.0s, got {elapsed:?}"
        );
        assert_eq!(
            full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
            after
        );
    }
}

#[test]
fn a_lit_watcher_sees_for_its_side_by_day_and_night_for_seven_minutes() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        Some(Team::Radiant)
    );

    let rad_view = s.view_of(rad);
    let rad_w = rad_view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Radiant sees Watcher");
    assert!(
        rad_w.effects.iter().any(|e| e.id == EffectId::VISION_GRANT),
        "observing side sees VISION_GRANT"
    );
    let dire_view = s.view_of(dire);
    let dire_w = dire_view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos);
    assert!(
        dire_w.is_none_or(|w| !w.effects.iter().any(|e| e.id == EffectId::VISION_GRANT)),
        "fogged enemy does not see VISION_GRANT"
    );
    assert!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos)
            .effects
            .iter()
            .any(|e| e.id == EffectId::VISION_GRANT),
        "spectator sees VISION_GRANT"
    );

    // Move Radiant hero back to fountain so only the Watcher grants sight there.
    s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
    let ring = |reach: i32| {
        [(1, 0), (0, 1), (-1, 0), (0, -1)]
            .map(|(dx, dy)| watcher_pos + Vec2::from_ints(dx * reach, dy * reach))
    };
    let count_visible = |s: &mut TestServer, reach: i32, outside_vision: Option<i32>| -> usize {
        let mut seen = 0;
        for spot in ring(reach) {
            if s.hero(dire)
                .try_order(Order::Cheat {
                    cheat: bota_proto::Cheat::Teleport { at: spot },
                })
                .is_accepted()
            {
                s.advance(secs(0.1));
                let landed = s.view(dire).pos;
                if let Some(min_dist) = outside_vision
                    && landed.within(watcher_pos, rules::units(min_dist))
                {
                    continue;
                }
                if s.entity_of(rad, dire).is_some() {
                    seen += 1;
                }
            }
        }
        seen
    };

    // Day vision = 800.
    assert!(
        count_visible(&mut s, 750, None) > 0,
        "800 day vision sees at 750"
    );
    assert_eq!(
        count_visible(&mut s, 850, Some(810)),
        0,
        "800 day vision misses 850"
    );
    assert!(
        count_visible(&mut s, 550, None) > 0,
        "day vision sees at 550"
    );

    // Night vision = 450.
    s.time_of_day(true);
    s.advance(secs(0.1));
    assert_eq!(
        count_visible(&mut s, 550, Some(460)),
        0,
        "450 night vision misses 550"
    );
    assert!(
        count_visible(&mut s, 400, None) > 0,
        "450 night vision sees at 400"
    );

    // Leave Dire standing inside the 400-unit lit ring, then let 7 minutes expire.
    let lit_spot = ring(400)
        .into_iter()
        .find(|&spot| {
            s.hero(dire)
                .try_order(Order::Cheat {
                    cheat: bota_proto::Cheat::Teleport { at: spot },
                })
                .is_accepted()
                && {
                    s.advance(secs(0.1));
                    s.entity_of(rad, dire).is_some()
                }
        })
        .expect("a lit spot at 400");
    s.hero(dire).at(lit_spot);
    assert!(s.entity_of(rad, dire).is_some());

    s.advance(secs(420.0));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        None,
        "Watcher goes dark after 7 minutes"
    );
    assert!(
        s.entity_of(rad, dire).is_none(),
        "Dire unit hidden again once Watcher expires"
    );
}

#[test]
fn a_move_beside_the_shrine_watcher_routes_to_its_far_side_on_both_maps() {
    for preset in [RulePreset::Default, RulePreset::SoloMid] {
        let watcher_pos = map_of(DOTA_ID).watchers[9];
        let goal = watcher_pos + Vec2::from_ints(50, 0);
        let (mut s, [rad]) = TestServer::builder()
            .preset(preset)
            .no_creeps()
            .rule(|r| r.objectives = SIMULATED_OBJECTIVES)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(watcher_pos + Vec2::from_ints(-300, 0))
            ])
            .build();
        s.start_game();
        s.hero(rad).move_to(goal);
        s.wait_until(secs(8.0), "hero routes around Watcher to far side", |s| {
            s.view(rad).pos.within(goal, rules::units(24))
        });
    }
}

#[test]
fn a_hero_walks_onto_a_shrine_of_wisdom_and_stands_in_its_middle() {
    for preset in [RulePreset::Default, RulePreset::SoloMid] {
        for &shrine_pos in map_of(DOTA_ID).shrines {
            let (mut s, [rad]) = TestServer::builder()
                .preset(preset)
                .no_creeps()
                .rule(|r| r.objectives = SIMULATED_OBJECTIVES)
                .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(shrine_pos + Vec2::from_ints(-300, 0))])
                .build();
            s.start_game();
            s.hero(rad).move_to(shrine_pos);
            s.wait_until(secs(8.0), "hero walks onto Shrine middle", |s| {
                s.view(rad).pos.within(shrine_pos, rules::units(24))
            });
        }
    }
}

#[test]
fn the_other_side_puts_a_lit_watcher_out_for_two_minutes() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, watcher_pos));
    s.hero(dire).at(watcher_pos + Vec2::from_ints(-100, 0));
    assert!(light_watcher(&mut s, dire, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        None
    );

    // Nobody can relight it while disabled (2 minutes).
    assert!(!light_watcher(&mut s, rad, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        None
    );

    s.advance(secs(120.0));
    assert!(light_watcher(&mut s, dire, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        Some(Team::Dire)
    );
}

#[test]
fn a_watchers_vision_grant_is_told_only_to_its_recipient_and_full_view() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, watcher_pos));
    let grant = Some((Team::Radiant, rules::units(800)));

    let rad_grant = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Radiant Watcher")
        .vision_grant;
    assert_eq!(rad_grant, grant);
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).vision_grant,
        grant
    );

    // Even when Dire walks up to observe the Watcher, vision_grant stays private to Radiant.
    s.hero(dire).at(watcher_pos + Vec2::from_ints(-100, 0));
    let dire_grant = s
        .view_of(dire)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Dire observes Watcher")
        .vision_grant;
    assert_eq!(dire_grant, None);
}

#[test]
fn watcher_capture_is_hidden_until_the_observer_has_vision() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        None
    );
    assert!(light_watcher(&mut s, rad, watcher_pos));

    // Dire at fountain does not see lit_for.
    let dire_fog_lit = s
        .view_of(dire)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .and_then(|w| w.lit_for);
    assert_eq!(dire_fog_lit, None);

    // Dire walks into sight -> sees lit_for == Some(Radiant).
    s.hero(dire).at(watcher_pos + Vec2::from_ints(-100, 0));
    for lit in [
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        s.view_of(rad)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("rad watcher")
            .lit_for,
        s.view_of(dire)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("dire watcher")
            .lit_for,
    ] {
        assert_eq!(lit, Some(Team::Radiant));
    }

    // Dire disables it -> None for everyone.
    assert!(light_watcher(&mut s, dire, watcher_pos));
    for lit in [
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        s.view_of(rad)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("rad watcher")
            .lit_for,
        s.view_of(dire)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("dire watcher")
            .lit_for,
    ] {
        assert_eq!(lit, None);
    }
}

#[test]
fn disabling_a_watcher_removes_the_vision_grant_from_every_view() {
    let (mut s, rad, dire, watcher_pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, watcher_pos));
    s.hero(dire).at(watcher_pos + Vec2::from_ints(-100, 0));
    assert!(light_watcher(&mut s, dire, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).vision_grant,
        None
    );
    assert_eq!(
        s.view_of(rad)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("rad watcher")
            .vision_grant,
        None
    );
    assert_eq!(
        s.view_of(dire)
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
            .expect("dire watcher")
            .vision_grant,
        None
    );
}

#[test]
fn a_silenced_hero_can_light_a_watcher() {
    let (mut s, rad, _dire, watcher_pos) = setup_watcher_scene();
    s.hero(rad).control(rad, ControlKind::Silence, secs(3.0));
    assert!(s.view(rad).has_status(StatusFlags::SILENCED));
    assert!(light_watcher(&mut s, rad, watcher_pos));
    assert_eq!(
        full_unit_at(&s, UnitKind::Watcher, watcher_pos).lit_for,
        Some(Team::Radiant)
    );
}

// ============================================================================
// Shrines of Wisdom
// ============================================================================

fn setup_shrine_scene(
    activation_secs: u32,
    arm_immediately: bool,
    specs: Vec<SeatSpec>,
    seed: u64,
) -> (TestServer, Vec<SeatHandle>, Vec2) {
    let shrine_pos = map_of(DOTA_ID).shrines[0];
    let start_secs = if arm_immediately {
        activation_secs.saturating_sub(1)
    } else {
        activation_secs
    };
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .seed(seed)
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .at_game_time(start_secs)
        .seats_vec(specs)
        .build();
    if arm_immediately {
        s.wait_for_game_clock(activation_secs as i32, secs(2.0));
        s.advance(secs(0.1));
    }
    (s, seats, shrine_pos)
}

#[test]
fn shrine_gathering_is_hidden_until_the_observer_has_vision() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (rad, dire) = (seats[0], seats[1]);
    assert_eq!(
        full_unit_at(&s, UnitKind::Shrine, shrine_pos).gathering,
        None
    );

    s.hero(rad).at(shrine_pos + Vec2::from_ints(200, 0));
    s.advance(secs(1.0));
    let told = full_unit_at(&s, UnitKind::Shrine, shrine_pos)
        .gathering
        .expect("Shrine countdown running");
    assert_eq!(told.side, Team::Radiant);
    assert!(told.progress > 0 && told.progress < told.ticks, "{told:?}");

    // Fogged Dire does not see gathering progress.
    let dire_fog_g = s
        .view_of(dire)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .and_then(|u| u.gathering);
    assert_eq!(dire_fog_g, None);

    // Dire walks into sight outside the 300-unit capture ring -> sees the exact gathering ring.
    s.hero(dire).at(shrine_pos + Vec2::from_ints(400, 0));
    let rad_g = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .expect("rad shrine")
        .gathering
        .expect("rad sees gathering");
    let dire_g = s
        .view_of(dire)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .expect("dire shrine")
        .gathering
        .expect("dire sees gathering");
    assert_eq!(rad_g, dire_g);
}

#[test]
fn a_shrine_gathered_in_three_seconds_gives_two_hundred_then_four_hundred() {
    // Before 7:00 (at 6:56): standing in Shrine gives no gathering until 7:00.
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60 - 4,
        false,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (rad, dire) = (seats[0], seats[1]);
    s.hero(rad).at(shrine_pos + Vec2::from_ints(200, 0));
    s.advance(secs(3.5));
    assert_eq!(
        full_unit_at(&s, UnitKind::Shrine, shrine_pos).gathering,
        None,
        "Shrine does not start gathering before 7:00"
    );

    let mark = s.checkpoint();
    let xp_gap_before = s.player(rad).xp - s.player(dire).xp;
    s.wait_until(secs(2.0), "Shrine starts gathering at 7:00", |s| {
        full_unit_at(s, UnitKind::Shrine, shrine_pos)
            .gathering
            .is_some()
    });
    let started = s.game_time();
    s.wait_until(secs(4.5), "Shrine activates after 3s", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    });
    let elapsed = s.game_time() - started;
    assert!(
        (secs(2.85)..=secs(3.15)).contains(&elapsed),
        "Shrine gathering takes 3s, got {elapsed:?}"
    );
    let ev = s
        .events_for(rad)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated { team, xp, by, .. } => Some((team, xp, by)),
            _ => None,
        })
        .expect("ShrineActivated event");
    assert_eq!(ev, (Team::Radiant, 200, s.entity_of(rad, rad)));
    assert_eq!(
        (s.player(rad).xp - s.player(dire).xp) - xp_gap_before,
        200,
        "only Radiant receives 200 Shrine XP"
    );
    assert!(
        !s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. })),
        "fogged Dire is not told of Shrine activation"
    );

    // Second activation at 14:00 yields 400 XP (7.42: 200 + 200 per subsequent use).
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        14 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (rad, dire) = (seats[0], seats[1]);
    s.hero(rad).at(shrine_pos + Vec2::from_ints(200, 0));
    s.hero(dire).at(shrine_pos + Vec2::from_ints(400, 0));
    let mark = s.checkpoint();
    s.wait_until(secs(5.0), "14:00 Shrine activates", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    });
    let dire_ev = s
        .events_for(dire)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated { team, xp, by, .. } => Some((team, xp, by)),
            _ => None,
        })
        .expect("observing Dire sees ShrineActivated");
    assert_eq!(
        dire_ev,
        (Team::Radiant, 400, None),
        "observing enemy hears 400 XP without gatherer handle"
    );
}

#[test]
fn a_shrine_rewards_a_gatherer_and_the_least_experienced_ally() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (r0, r1, d0) = (seats[0], seats[1], seats[2]);
    s.hero(r0).experience(100);
    let before = [s.player(r0).xp, s.player(r1).xp, s.player(d0).xp];

    let mark = s.checkpoint();
    s.hero(r0).at(shrine_pos + Vec2::from_ints(200, 0));
    s.wait_until(secs(5.0), "Shrine activates", |s| {
        s.events_for(r0)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    });
    let passive = s.player(d0).xp - before[2];
    assert_eq!(
        [
            s.player(r0).xp - before[0] - passive,
            s.player(r1).xp - before[1] - passive,
        ],
        [200, 200],
        "gatherer and lowest-XP ally each receive 200 XP"
    );
}

#[test]
fn an_enemy_in_the_shrine_runs_its_countdown_back() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (rad, dire) = (seats[0], seats[1]);
    s.hero(rad).at(shrine_pos + Vec2::from_ints(200, 0));
    s.advance(secs(1.5));
    let half = full_unit_at(&s, UnitKind::Shrine, shrine_pos)
        .gathering
        .expect("Radiant gathering halfway");
    assert_eq!(half.side, Team::Radiant);

    // Dire enters to contest: countdown regresses at double rate.
    s.hero(dire).at(shrine_pos + Vec2::from_ints(0, 200));
    s.advance(secs(0.35));
    let contested = full_unit_at(&s, UnitKind::Shrine, shrine_pos)
        .gathering
        .expect("partially regressed gathering");
    assert!(
        contested.progress < half.progress - 10,
        "contested Shrine regresses quickly: {} -> {}",
        half.progress,
        contested.progress
    );

    // Radiant leaves -> Dire takes over the remaining progress directly without rewinding to zero.
    let mark = s.checkpoint();
    let takeover_start = s.game_time();
    s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
    s.wait_until(secs(4.0), "Dire finishes Shrine gathering", |s| {
        s.events_for(dire).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ShrineActivated {
                    team: Team::Dire,
                    ..
                }
            )
        })
    });
    let takeover_elapsed = s.game_time() - takeover_start;
    assert!(
        takeover_elapsed < secs(2.7),
        "Dire continued directly from unowned progress instead of full 3s, took {takeover_elapsed:?}"
    );
    assert_eq!(s.player(dire).xp - s.player(rad).xp, 200);
}

#[test]
fn a_banished_hero_alone_in_the_shrine_gathers_nothing_until_it_returns() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let od = seats[0];
    s.hero(od).at(shrine_pos + Vec2::from_ints(85, 0));
    let mark = s.checkpoint();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_cast_within(secs(1.0));
    // While banished for 4s, Shrine gathers nothing.
    s.advance(secs(3.5));
    assert_eq!(
        full_unit_at(&s, UnitKind::Shrine, shrine_pos).gathering,
        None,
        "banished hero stands in no Shrine zone"
    );
    assert!(
        !s.events_for(od)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );

    // Once Astral Imprisonment ends, OD gathers the Shrine in 3s.
    s.wait_until(secs(5.0), "OD gathers Shrine after banish ends", |s| {
        s.events_for(od).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ShrineActivated {
                    team: Team::Radiant,
                    xp: 200,
                    ..
                }
            )
        })
    });
}

#[test]
fn a_cycloned_hero_alone_in_the_shrine_still_gathers_it() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND).item("item_cyclone"),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let rad = seats[0];
    s.hero(rad).at(shrine_pos + Vec2::from_ints(85, 0));
    // Let 1.0s elapse, then Eul's self-cyclone (2.5s) so gathering both advances AND completes mid-cyclone.
    s.advance(secs(1.0));
    let mark = s.checkpoint();
    s.hero(rad)
        .use_item_on("item_cyclone", rad)
        .until_cast_within(secs(1.0));
    assert!(s.view(rad).has_status(StatusFlags::INVULNERABLE));

    let activated_while_cycloned = RefCell::new(false);
    s.wait_until(secs(3.0), "cycloned hero gathers Shrine", |s| {
        let done = s.events_for(rad).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ShrineActivated {
                    team: Team::Radiant,
                    xp: 200,
                    ..
                }
            )
        });
        if done {
            *activated_while_cycloned.borrow_mut() =
                s.view(rad).has_status(StatusFlags::INVULNERABLE);
        }
        done
    });
    assert!(
        *activated_while_cycloned.borrow(),
        "Shrine completed gathering while hero was still cycloned"
    );
}

#[test]
fn a_banished_enemy_in_the_shrine_does_not_run_its_countdown_back() {
    let (mut s, seats, shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        vec![
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    let (od, dire) = (seats[0], seats[1]);
    s.hero(od).at(shrine_pos + Vec2::from_ints(85, 0));
    s.hero(dire).at(shrine_pos + Vec2::from_ints(0, 85));
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, dire)
        .until_cast_within(secs(1.0));
    let mark = s.checkpoint();
    let started = s.game_time();
    s.wait_until(
        secs(4.5),
        "OD gathers uncontested while enemy is banished",
        |s| {
            s.events_for(od).since(mark).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::ShrineActivated {
                        team: Team::Radiant,
                        xp: 200,
                        ..
                    }
                )
            })
        },
    );
    let elapsed = s.game_time() - started;
    assert!(
        (secs(2.8)..=secs(3.25)).contains(&elapsed),
        "uncontested 3s gather while enemy banished, got {elapsed:?}"
    );
}

#[test]
fn a_banished_ally_in_the_shrine_is_never_drawn_as_its_gatherer() {
    for seed in 0..8u64 {
        let (mut s, seats, shrine_pos) = setup_shrine_scene(
            7 * 60,
            true,
            vec![
                SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                    .level(7)
                    .max_abilities(),
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
            ],
            seed,
        );
        let (od, ally) = (seats[0], seats[1]);
        s.hero(od).at(shrine_pos + Vec2::from_ints(85, 0));
        s.hero(ally).at(shrine_pos + Vec2::from_ints(0, 85));
        s.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, ally)
            .until_cast_within(secs(1.0));
        let mark = s.checkpoint();
        s.wait_until(secs(4.5), "Shrine activates with ally banished", |s| {
            s.events_for(od)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
        });
        let by = s
            .events_for(od)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::ShrineActivated { by, .. } => by,
                _ => None,
            });
        assert_eq!(
            by,
            s.entity_of(od, od),
            "seed {seed}: standing OD must be gatherer"
        );
    }
}

// ============================================================================
// Map rules & Glyph interaction
// ============================================================================

#[test]
fn the_mid_only_map_stands_no_objective_and_its_heroes_hold_no_hidden_slot() {
    for (preset, objectives) in [
        (
            RulePreset::SoloMid,
            bota_core::solo_mid_rules(map_of(DOTA_ID)).objectives,
        ),
        (RulePreset::Default, ObjectiveSet::NONE),
    ] {
        let (s, [rad, _dire]) = TestServer::builder()
            .preset(preset)
            .with_spectator()
            .rule(move |r| r.objectives = objectives)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        assert!(s.full_view().units.iter().all(|u| {
            !matches!(
                u.kind,
                UnitKind::Outpost | UnitKind::Watcher | UnitKind::Shrine
            )
        }));
        assert_eq!(s.view(rad).abilities.len(), 6, "{preset:?}: base kit only");
    }

    let (s, [rad, _dire]) = TestServer::builder()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let count = |kind| {
        s.full_view()
            .units
            .iter()
            .filter(|u| u.kind == kind)
            .count()
    };
    assert_eq!(
        [
            count(UnitKind::Outpost),
            count(UnitKind::Watcher),
            count(UnitKind::Shrine),
        ],
        [2, 10, 2]
    );
    assert!(
        bota_core::default_rules(map_of(DOTA_ID))
            .objectives
            .has(ObjectiveKind::Outposts)
    );
    let holders: Vec<Team> = map_of(DOTA_ID)
        .outposts
        .iter()
        .map(|o| full_unit_at(&s, UnitKind::Outpost, o.at).team)
        .collect();
    assert_eq!(holders, [Team::Radiant, Team::Dire]);
    assert_eq!(
        s.view(rad).abilities.len(),
        6,
        "hidden objective slots are omitted from hero views"
    );
}

#[test]
fn a_glyph_fortifies_the_buildings_and_leaves_a_held_outpost_bare() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .rule(|r| r.pregame_ticks = 0)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    // Wait for first Glyph charge at 3:00.
    s.wait_until(secs(190.0), "Radiant receives first Glyph charge", |s| {
        s.view_of(rad)
            .glyphs
            .iter()
            .any(|g| g.team == Team::Radiant && g.charges.is_some_and(|c| c >= 1))
    });

    s.hero(rad).glyph();
    let map = map_of(DOTA_ID);
    let fortified = |s: &TestServer, kind: UnitKind, at: Vec2| {
        full_unit_at(s, kind, at)
            .effects
            .iter()
            .any(|e| e.id == EffectId::FORTIFIED)
    };

    assert!(
        fortified(&s, UnitKind::Tower, map.radiant_towers[0].2),
        "tower fortified"
    );
    assert!(
        fortified(&s, UnitKind::Filler, map.fillers[0][0]),
        "filler fortified"
    );
    assert!(
        fortified(&s, UnitKind::Fountain, map.fountains[0]),
        "fountain fortified"
    );
    assert!(
        !fortified(&s, UnitKind::Outpost, map.outposts[0].at),
        "held Outpost is not fortified by Glyph"
    );
    assert!(
        !fortified(&s, UnitKind::Watcher, map.watchers[4]),
        "Watcher is not fortified by Glyph"
    );
    assert!(
        !fortified(&s, UnitKind::Shrine, map.shrines[0]),
        "Shrine is not fortified by Glyph"
    );
}

#[test]
fn objective_rules_roshan_decay_lotus_schedule_fountain_and_silenced_channels() {
    use bota_core::{DOTA_ID, ability_def, rules, rules_for};
    use bota_proto::{AbilityId, LotusTier, RulePreset};
    // OBJ-03: Roshan respawn decay floors [300s, 180s] -> (5)=[300,420], (7)=[300,300].
    assert_eq!(bota_core::ROSHAN_LAIR.respawn_bounds(5), [300, 420]);
    assert_eq!(bota_core::ROSHAN_LAIR.respawn_bounds(7), [300, 300]);

    // OBJ-05: Lotus Pool upgrade follows 4-tier 7.42a neutral schedule (Healing through 49:00,
    // jumping directly to Greater at 50:00 — verified in live Dota 7.42a build 6997).
    let sched = rules::Schedule::of(rules_for(DOTA_ID, RulePreset::Default).pregame_ticks);
    assert_eq!(
        bota_core::grown_at(sched.at_minute(36), sched),
        LotusTier::Healing
    );
    assert_eq!(
        bota_core::grown_at(sched.at_minute(49), sched),
        LotusTier::Healing
    );
    assert_eq!(
        bota_core::grown_at(sched.at_minute(50), sched),
        LotusTier::Greater
    );

    // OBJ-15: Fountain attack damage is 290 with 20 spread.
    assert_eq!(
        (
            bota_core::FOUNTAIN.damage,
            bota_core::FOUNTAIN.damage_spread
        ),
        (290, 20)
    );

    // OBJ-16: LAMP_USE and TWIN_GATE_WARP declare cast_while_silenced = true.
    assert!(
        ability_def(AbilityId::LAMP_USE)
            .unwrap()
            .cast_while_silenced()
    );
    assert!(
        ability_def(AbilityId::TWIN_GATE_WARP)
            .unwrap()
            .cast_while_silenced()
    );
}

#[test]
fn contested_shrine_regresses_at_2x_and_shares_countdown() {
    use bota_proto::{EffectId, HeroId, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // OBJ-04: Contested Shrine regresses at 2x and unowned countdown continues when other team stands alone.
    let (mut srv4, [axe4, sven4]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv4.start_game();
    srv4.set_game_time(418);
    let shrine = srv4
        .find_unit(axe4, |u| u.kind == UnitKind::Shrine)
        .unwrap();
    let shrine_pos = srv4.unit_view(shrine).pos;
    // Stand in vision of the Shrine (outside its 300u gather radius) so SHRINE_READY is not fog-redacted.
    srv4.hero(axe4).at(shrine_pos + Vec2::from_ints(500, 0));
    srv4.wait_until(secs(4.0), "Shrine becomes ready at 7:00", |s| {
        s.unit_view(shrine).has_effect(EffectId::SHRINE_READY)
    });
    srv4.hero(axe4).at(shrine_pos + Vec2::from_ints(50, 0));
    srv4.advance(secs(2.0));
    let after_rad = srv4.unit_view(shrine).gathering.unwrap().progress;
    assert!(
        after_rad >= 55,
        "OBJ-04: Radiant charged Shrine ({after_rad})"
    );

    srv4.hero(sven4).at(shrine_pos + Vec2::from_ints(-50, 0));
    srv4.advance(ms(333));
    let after_contested = srv4.unit_view(shrine).gathering.map_or(0, |g| g.progress);
    let contested_drop = after_rad.saturating_sub(after_contested);
    srv4.hero(axe4).at(ARENA_WEST);
    srv4.advance(ms(333));
    let after_dire_alone = srv4.unit_view(shrine).gathering.map_or(0, |g| g.progress);
    assert!(
        contested_drop >= 18 && after_dire_alone > after_contested,
        "OBJ-04: 2x contested regression (drop={contested_drop}) & Dire continues shared countdown ({after_contested}->{after_dire_alone})"
    );
}

#[test]
fn spirit_bear_and_summons_channel_map_objectives() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, secs};
    // 1. Spirit Bear channels Outpost CAPTURE on Dire Outpost (unlock Outposts by destroying Dire Mid T1+T2).
    let (mut srv9, [ld9, lycan9, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv9.start_game();
    // Destroy Dire T1 & T2 towers closest to mid river so Dire Outposts unlock for capture.
    let mid9 = Vec2::from_ints(8192, 8192);
    let mut dire_towers: Vec<_> =
        srv9.find_units(ld9, |u| u.kind == UnitKind::Tower && u.team == Team::Dire);
    dire_towers.sort_by_key(|&t| srv9.unit_view(t).pos.distance_squared(mid9));
    for t in dire_towers.into_iter().take(2) {
        srv9.hero(ld9).destroy(t);
    }
    srv9.hero(ld9).cast(AbilityId::SPIRIT_BEAR);
    srv9.hero(lycan9).cast(AbilityId::SUMMON_WOLVES);
    srv9.wait_until(secs(2.0), "Spirit Bear & Wolf spawn", |s| {
        s.find_unit(ld9, |u| u.kind == UnitKind::CreepHero)
            .is_some()
            && s.find_unit(lycan9, |u| u.kind == UnitKind::Summon)
                .is_some()
    });
    let bear = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    let wolf = srv9
        .find_unit(lycan9, |u| u.kind == UnitKind::Summon)
        .unwrap();
    // 1. Spirit Bear channels Outpost CAPTURE on Dire Outpost.
    let dire_op = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::Outpost && u.team == Team::Dire)
        .unwrap();
    let dire_op_pos = srv9.unit_view(dire_op).pos;
    srv9.unit(bear).at(dire_op_pos + Vec2::from_ints(-120, 0));
    srv9.unit(bear).attack(dire_op);
    srv9.wait_until(secs(1.5), "Spirit Bear channels Outpost capture", |s| {
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::CAPTURE)
    });
    // 2. Spirit Bear channels Watcher LAMP_USE.
    let watcher9 = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::Watcher)
        .unwrap();
    let w9_pos = srv9.unit_view(watcher9).pos;
    srv9.unit(bear).at(w9_pos + Vec2::from_ints(-90, 0));
    srv9.unit(bear).attack(watcher9);
    srv9.wait_until(secs(1.5), "Spirit Bear channels Watcher lamp", |s| {
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::LAMP_USE)
    });
    // 3. Both Spirit Bear and Lycan Wolf channel Twin Gate TWIN_GATE_WARP.
    let gate9_ld = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::TwinGate)
        .unwrap();
    let gate9_pos = srv9.unit_view(gate9_ld).pos;
    let gate9_ly = srv9
        .find_unit(lycan9, |u| {
            u.kind == UnitKind::TwinGate && u.pos == gate9_pos
        })
        .unwrap();
    srv9.unit(bear).at(gate9_pos + Vec2::from_ints(0, -140));
    srv9.unit(wolf).at(gate9_pos + Vec2::from_ints(140, 0));
    srv9.unit(bear).attack(gate9_ld);
    srv9.unit(wolf).attack(gate9_ly);
    srv9.wait_until(
        secs(1.5),
        "Spirit Bear & Lycan Wolf channel Twin Gate",
        |s| {
            s.unit_view(bear)
                .channel
                .is_some_and(|c| c.ability == AbilityId::TWIN_GATE_WARP)
                && s.unit_view(wolf)
                    .channel
                    .is_some_and(|c| c.ability == AbilityId::TWIN_GATE_WARP)
        },
    );
}

#[test]
fn watcher_state_change_cancels_competing_enemy_channel() {
    use bota_proto::{HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // OBJ-13: Watcher state change cancels competing enemy channel.
    let (mut srv13, [axe13, sven13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv13.start_game();
    let w_rad = srv13
        .find_unit(axe13, |u| u.kind == UnitKind::Watcher)
        .unwrap();
    let w_pos = srv13.unit_view(w_rad).pos;
    let w_dire = srv13
        .find_unit(sven13, |u| u.kind == UnitKind::Watcher && u.pos == w_pos)
        .unwrap();
    srv13.hero(axe13).at(w_pos + Vec2::from_ints(-90, 0));
    srv13.hero(sven13).at(w_pos + Vec2::from_ints(90, 0));
    srv13.hero(axe13).attack(w_rad);
    srv13.advance(ms(350));
    srv13.hero(sven13).attack(w_dire);
    srv13.wait_until(secs(2.0), "Radiant lights Watcher first", |s| {
        s.unit_view(w_rad).lit_for == Some(Team::Radiant)
    });
    srv13.advance(secs(1.0));
    assert_eq!(
        srv13.unit_view(w_rad).lit_for,
        Some(Team::Radiant),
        "OBJ-13: Dire's competing channel must cancel when Radiant lights the Watcher"
    );
}

#[test]
fn opposing_team_replay_hides_the_actor_of_a_public_capture_or_shrine() {
    use bota_core::DOTA_ID;
    use bota_core::DOTA_OUTPOSTS;
    use bota_core::DOTA_SHRINES;
    use bota_core::map_of;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    // 1. Outpost capture
    let outpost_pos = DOTA_OUTPOSTS
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let (_, _, t2_pos) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .unwrap();
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(outpost_pos + Vec2::from_ints(180, 0)),
            SeatSpec::dire(HeroId::SVEN).at(outpost_pos + Vec2::from_ints(0, 160)),
        ])
        .build();
    s.start_game();
    let t2 = s.require_unit(axe, |u| u.kind == UnitKind::Tower && u.pos == t2_pos);
    s.hero(axe).destroy(t2);
    s.disarm_all(&[axe, sven], secs(15.0));
    let outpost = s.require_unit(sven, |u| {
        u.kind == UnitKind::Outpost && u.pos == outpost_pos
    });
    let m_out = s.checkpoint();
    s.hero(sven).attack(outpost);
    s.wait_until(secs(8.0), "Radiant receives Dire Outpost capture", |srv| {
        srv.events_for(axe).since(m_out).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Captured {
                    team: Team::Dire,
                    ..
                }
            )
        })
    });
    assert!(s.entity_of(axe, sven).is_some());
    let live_out = s
        .events_for(axe)
        .since(m_out)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Captured {
                by,
                team: Team::Dire,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(live_out, Some(None));
    let replay_out = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::Captured {
                by,
                team: Team::Dire,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_out, Some(None));

    // 2. Shrine activation
    let shrine = DOTA_SHRINES[0];
    let (mut s2, [axe2, sven2]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(shrine + Vec2::from_ints(180, 0)),
            SeatSpec::dire(HeroId::SVEN).at(shrine + Vec2::from_ints(450, 0)),
        ])
        .build();
    s2.disarm_all(&[axe2, sven2], secs(10.0));
    s2.set_game_time(419);
    let m_shr = s2.checkpoint();
    s2.wait_until(secs(5.0), "Dire sees Radiant shrine activation", |srv| {
        srv.events_for(sven2).since(m_shr).all().any(|e| {
            matches!(
                e.kind,
                EventKind::ShrineActivated {
                    team: Team::Radiant,
                    xp: 200,
                    ..
                }
            )
        })
    });
    assert!(s2.entity_of(sven2, axe2).is_some());
    let live_shr = s2
        .events_for(sven2)
        .since(m_shr)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated {
                by,
                team: Team::Radiant,
                xp: 200,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(live_shr, Some(None));
    let replay_shr = s2
        .project_replay_events(Team::Dire)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated {
                by,
                team: Team::Radiant,
                xp: 200,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_shr, Some(None));
}

#[test]
fn fogged_wisdom_shrine_leaks_objective_ready_through_fog() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;

    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::SVEN), SeatSpec::dire(HeroId::AXE)])
        .build();
    s.set_game_time(419);
    s.advance(secs(2.0));
    let shrine_pos = s
        .view_of(sven)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Shrine)
        .min_by_key(|u| u.pos.x)
        .expect("Radiant Wisdom Shrine")
        .pos;
    let dire_before = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .unwrap()
        .objective_ready;
    s.hero(sven).at(shrine_pos);
    let mark = s.checkpoint();
    s.advance(secs(4.0));
    assert!(
        s.events_for(sven)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
    assert!(s.entity_of(axe, sven).is_none());
    assert!(
        !s.events_for(axe)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
    let dire_after = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .unwrap()
        .objective_ready;
    assert!(dire_before.is_none() && dire_after.is_none());

    let replay_views = s.project_replay_views(Team::Dire);
    assert!(
        replay_views.values().all(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
                .and_then(|u| u.objective_ready)
                .is_none()
        }),
        "replay TeamProjector must redact fogged Wisdom Shrine objective_ready"
    );
    let replay_events = s.project_replay_events(Team::Dire);
    assert!(
        !replay_events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
}
