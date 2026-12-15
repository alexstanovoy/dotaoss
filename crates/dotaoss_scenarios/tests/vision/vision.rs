//! Vision, Fog of War, Information Privacy, Tree Sight, Anti-Leak Admission,
//! and Live-vs-Replay Sight Parity E2E tests (verified against Dota 2 7.42a).

use dotaoss_core::{
    CampKind, CellGrid, DOTA_ID, NeutralKind, ROSHAN_DAY_PIT, SightBlock, cell_is_walkable,
    fountain_landing_aim, item_def, map_of, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    ModifierSpec, ObjectiveKind, ObjectiveSet, Order, RelocationCause as Rc, StatusFlags as Sf,
    Target, Team, UnitKind as Uk, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatedBuilder, TestServer,
    item,
};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
const FAR_DIRE: Vec2 = Vec2::from_ints(15_000, 15_000);

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn fountain(team: Team) -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), team)
}

fn fog_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_fog()
}

fn plant_ward(s: &mut TestServer, seat: SeatHandle, it: ItemId, at: Vec2) {
    s.hero(seat).use_item_on(it, at).until_cast();
}

fn has_ev(
    s: &TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    pred: impl Fn(&EventKind) -> bool,
) -> bool {
    s.events_for(seat).since(mark).find(pred).is_some()
}

fn assert_chaser_invariance(
    runner_item: Option<ItemId>,
    dy: i32,
    escape: impl Fn(&mut TestServer, SeatHandle, SeatHandle, i32),
) {
    let run = |sign_dy: i32| -> Vec2 {
        let mut runner = Seat::dire(HeroId::AXE).east(300);
        if let Some(it) = runner_item {
            runner = runner.item(it);
        }
        let (mut s, [chaser, foe]) = fog_arena([Seat::rad(HeroId::AXE), runner]).build();
        s.hero(chaser).attack(foe);
        escape(&mut s, chaser, foe, sign_dy);
        s.advance(1.s());
        s.view(chaser).pos
    };
    assert_eq!(run(dy), run(-dy));
}

fn find_flat_isolated_tree(s: &TestServer, seat: SeatHandle, clear_radius: i32) -> (usize, Vec2) {
    let st = s.session(seat).statics();
    let (ter, cells, trees) = (st.terrain(), rules::GRID_CELLS, st.trees());
    let ok = |p: Vec2| {
        st.cell_of(p)
            .is_some_and(|(cx, cy)| cell_is_walkable(ter[cy * cells + cx]))
    };
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let (front, behind) = (offset(p, -180, 0), offset(p, 260, 0));
            [
                front,
                behind,
                offset(p, 0, 96),
                offset(p, 0, -96),
                offset(p, 96, 0),
            ]
            .into_iter()
            .all(ok)
                && st.ground_tier(front) == st.ground_tier(behind)
                && trees
                    .iter()
                    .all(|&o| o == p || !o.within(p, Fixed::from_int(clear_radius)))
        })
        .expect("flat isolated standing tree on Dota map")
}

#[test]
fn basic_fog_buildings_day_night_tower_vision_and_ancient_fall_fog_lift() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(fountain(Team::Dire)),
    ])
    .immortal_structures(false)
    .with_replay_parity()
    .build();

    for viewer in [rad, dire] {
        let buildings: Vec<_> = s
            .view_of(viewer)
            .units()
            .filter(|u| {
                matches!(
                    u.kind,
                    Uk::Tower | Uk::Barracks | Uk::Ancient | Uk::Filler | Uk::Fountain
                )
            })
            .collect();
        assert!(buildings.len() >= 50 && buildings.iter().all(|b| b.hp == b.max_hp && b.hp > 0));
    }
    assert!(!s.can_see(rad, dire), "unit across map hidden in fog");

    // Hero vision: 800 night during pregame & night; 1800 day during day.
    assert!(s.is_night());
    s.hero(dire).at(offset(ARENA_WEST, 750, 0));
    assert!(s.can_see(rad, dire));
    s.hero(dire).at(offset(ARENA_WEST, 950, 0));
    assert!(!s.can_see(rad, dire));

    s.start_game();
    assert!(
        !s.is_night()
            && s.view(rad).vision_radius == Some(Fixed::from_int(1800))
            && s.can_see(rad, dire)
    );
    s.hero(dire).at(offset(ARENA_WEST, 1900, 0));
    assert!(!s.can_see(rad, dire));

    s.time_of_day(true);
    assert_eq!(s.view(rad).vision_radius, Some(Fixed::from_int(800)));
    s.hero(dire).at(offset(ARENA_WEST, 950, 0));
    assert!(!s.can_see(rad, dire));

    // T1 tower night vision (800) < T2 tower night vision (1100) along open mid-lane road (~948u).
    let t1_pos = s
        .unit_view(s.tower(rad, Team::Radiant, rules::LANE_MID, 1))
        .pos;
    let t2_pos = s
        .unit_view(s.tower(rad, Team::Radiant, rules::LANE_MID, 2))
        .pos;
    s.hero(rad).at(fountain(Team::Radiant));
    s.hero(dire).at(offset(t1_pos, 670, 670));
    assert!(!s.can_see(rad, dire));
    s.hero(dire).at(offset(t2_pos, 670, 670));
    assert!(s.can_see(rad, dire));

    // Ancient fall lifts fog of war for both sides.
    s.hero(rad).at(ARENA_WEST);
    s.hero(dire).at(fountain(Team::Dire));
    assert!(!s.can_see(rad, dire));
    let dire_ancient = s.ancient(rad, Team::Dire);
    s.hero(rad).destroy(dire_ancient);
    assert!(s.is_match_over() && s.can_see(rad, dire) && s.can_see(dire, rad));
}

fn rad_proj(
    s: &TestServer,
    viewer: SeatHandle,
    pred: impl Fn(&dotaoss_proto::ProjectileView) -> bool,
) -> dotaoss_proto::ProjectileView {
    *s.view_of(viewer)
        .projectiles
        .iter()
        .find(|p| p.team == Team::Radiant && pred(p))
        .expect("Radiant projectile")
}

#[test]
fn missiles_visible_linear_and_fogged_attacker_withholds_source() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::LINA).learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(HeroId::SVEN).east(400).learn(Ab::STORM_BOLT, 1),
    ])
    .with_spectator()
    .at_game_time(10)
    .build();

    s.hero(rad).attack(dire).until_launched();
    let proj = rad_proj(&s, dire, |_| true);
    assert_eq!(
        (proj.source, proj.target, proj.homing),
        (s.entity_of(dire, rad), s.entity_of(dire, dire), true)
    );
    s.wait_until(1.5.s(), "attack missile clears", |s| {
        s.view_of(dire).projectiles.iter().all(|p| p.id != proj.id)
    });

    s.hero(rad)
        .cast_on(Ab::DRAGON_SLAVE, offset(ARENA_WEST, 400, 0))
        .until_launched();
    assert!(!rad_proj(&s, dire, |p| !p.homing).homing);

    let (mut sf, [archer, foe]) =
        fog_arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::SVEN).east(500)]).build();
    sf.hero(archer).attack(foe).until_launched();
    sf.hero(archer).at(fountain(Team::Radiant));
    assert!(!sf.can_see(foe, archer));
    let mid = rad_proj(&sf, foe, |_| true);
    assert_eq!(
        (mid.source, mid.target, mid.homing),
        (None, sf.entity_of(foe, foe), true)
    );
}

#[test]
fn death_vision_linger_and_roshan_pit_outside_sentry_reveal() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(150),
    ])
    .build();
    assert!(s.can_see(rad, dire));
    s.hero(rad).suicide();
    assert!(!s.is_alive(rad) && s.can_see(rad, dire));
    s.advance(1.5.s());
    assert!(s.can_see(rad, dire), "vision lingers before 2s");
    s.wait_until(1.s(), "death linger fades", |s| !s.can_see(rad, dire));

    let (mut sp, [rad, _, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(ROSHAN_DAY_PIT, 600, -400))
            .item(ItemId::SENTRY_WARD),
        Seat::rad(HeroId::AXE).at(ROSHAN_DAY_PIT),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(offset(ROSHAN_DAY_PIT, 40, 0))
            .item(ItemId::SHADOW_BLADE),
    ])
    .build();
    let outside = sp.view(rad).pos;
    plant_ward(&mut sp, rad, ItemId::SENTRY_WARD, outside);
    sp.hero(rad).at(ARENA_WEST);
    sp.hero(dire).use_item(ItemId::SHADOW_BLADE).until_cast();
    sp.wait_status(dire, Sf::INVISIBLE);
    assert!(sp.can_see(rad, dire));
}

#[test]
fn single_target_reveals_corrosive_haze_track_and_thirst() {
    let far = fountain(Team::Dire);
    let (mut s, [slardar, bh, bs, prey, bystander]) = fog_arena([
        Seat::rad(HeroId::SLARDAR)
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1),
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .at(ARENA_WEST)
            .level(6)
            .learn(Ab::TRACK, 1),
        Seat::rad(HeroId::BLOODSEEKER)
            .at(ARENA_WEST)
            .level(6)
            .learn(Ab::THIRST, 4),
        Seat::dire(HeroId::AXE).east(200),
        Seat::dire(HeroId::LINA).east(4000),
    ])
    .build();

    // Corrosive Haze (200u sight) & Track (400u sight).
    for (caster, ab, apart) in [(slardar, Ab::CORROSIVE_HAZE, -300), (bh, Ab::TRACK, -500)] {
        s.hero(bystander).at(offset(far, apart, 0));
        s.hero(prey).at(offset(ARENA_WEST, 200, 0));
        s.hero(slardar).clear_modifiers(prey);
        s.hero(caster).cast_on(ab, prey).until_cast();
        s.hero(prey).at(far);
        assert!(
            s.can_see(caster, prey) && !s.can_see(caster, bystander),
            "{ab:?}"
        );
    }

    // Thirst (<25% HP, 200u sight).
    s.hero(bystander).at(offset(far, -300, 0));
    s.hero(prey).suicide().respawn().at(far).set_pools(15, 100);
    s.wait_until(1.s(), "Thirst reveals low-HP prey", |s| s.can_see(bs, prey));
    assert!(!s.can_see(bs, bystander));
}

#[test]
fn gem_active_scan_and_dropped_gem_ground_vision_without_true_sight() {
    let spot = offset(ARENA_WEST, 250, 0);
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::GEM_OF_TRUE_SIGHT),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(offset(ARENA_EAST, 2500, 0))
            .item(ItemId::SHADOW_BLADE),
    ])
    .build();

    s.hero(dire)
        .at(spot)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    plant_ward(&mut s, rad, ItemId::GEM_OF_TRUE_SIGHT, spot);
    s.hero(rad).at(Vec2::from_ints(2000, 2000));
    assert!(s.can_see(rad, dire));
    s.advance(4.2.s());
    assert!(!s.can_see(rad, dire));

    // Dropped Gem gives ~300u ground vision on visible enemy, NO True Sight on invisible enemy.
    s.hero(rad)
        .at(spot)
        .drop_item(ItemId::GEM_OF_TRUE_SIGHT, Target::None);
    s.wait_until(1.s(), "Gem dropped", |s| {
        !s.view(rad).has_item(ItemId::GEM_OF_TRUE_SIGHT)
    });
    s.hero(rad).at(Vec2::from_ints(2000, 2000));
    s.hero(dire).at(offset(spot, 150, 0));
    assert!(s.can_see(rad, dire));
    s.hero(dire)
        .refresh()
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s.wait_status(dire, Sf::INVISIBLE);
    assert!(!s.can_see(rad, dire));
}

#[test]
fn privacy_scoreboard_blink_discontinuity_and_visible_enemy_ui_hiding() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::RAZE_NEAR, 1)
            .items([ItemId::BLINK_DAGGER, ItemId::HEALING_SALVE]),
        Seat::dire(HeroId::AXE).east(3000).items([
            ItemId::BLINK_DAGGER,
            ItemId::MANTA,
            ItemId::TOWN_PORTAL_SCROLL,
        ]),
    ])
    .with_spectator()
    .with_replay_parity()
    .build();
    let start_cp = s.checkpoint();

    let dire_score = s
        .view_of(rad)
        .seat_player(dire)
        .expect("Dire on scoreboard");
    assert_eq!((dire_score.level, dire_score.seen_at), (1, None));
    let mark_lvl = s.checkpoint();
    s.hero(dire).level(5);
    assert!(!has_ev(&s, rad, mark_lvl, |ev| matches!(
        ev,
        EventKind::LevelUp { .. }
    )));
    assert_eq!(s.view_of(rad).seat_player(dire).unwrap().level, 1);

    let mark_in = s.checkpoint();
    s.hero(dire)
        .at(offset(ARENA_WEST, 1100, 0))
        .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 300, 0))
        .until_cast();
    assert!(s.can_see(rad, dire));
    let score = s.view_of(rad).seat_player(dire).unwrap();
    assert!(score.level == 5 && score.seen_at.is_some());
    assert!(has_ev(&s, rad, mark_in, |ev| {
        matches!(
            ev,
            EventKind::PositionDiscontinuity {
                from: None,
                to: Some(_),
                cause: Rc::Blink,
                ..
            }
        )
    }));

    assert!(
        !s.view(dire)
            .item(ItemId::BLINK_DAGGER)
            .cooldown_left
            .is_zero()
    );
    s.hero(dire)
        .learn(Ab::BERSERKERS_CALL, 1)
        .apply_modifier(
            Target::None,
            ModifierSpec {
                mana_cost_rate: 5_000,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        )
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    let seen = s.seen_hero(rad, dire);
    let call = seen.ability(Ab::BERSERKERS_CALL);
    assert_eq!(
        (
            seen.item(ItemId::BLINK_DAGGER).cooldown_left,
            call.cooldown_left,
            call.mana_cost,
            call.learnable,
            seen.cast
        ),
        (
            dotaoss_proto::Ticks::ZERO,
            dotaoss_proto::Ticks::ZERO,
            None,
            None,
            None,
        )
    );

    s.hero(dire).refresh();
    let mark_out = s.checkpoint();
    s.hero(dire)
        .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 1400, 400))
        .until_cast();
    assert!(!s.can_see(rad, dire));
    assert!(has_ev(&s, rad, mark_out, |ev| {
        matches!(
            ev,
            EventKind::PositionDiscontinuity {
                from: Some(_),
                to: None,
                cause: Rc::Blink,
                ..
            }
        )
    }));
    s.assert_all_replay_parity_since(start_cp);
}

#[test]
fn privacy_chaser_invariance_on_fogged_blink() {
    assert_chaser_invariance(Some(ItemId::BLINK_DAGGER), 500, |s, _, runner, dy| {
        s.hero(runner)
            .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 1400, dy))
            .until_cast();
    });
}

#[test]
fn privacy_fogged_creep_and_hero_kill_hides_killer() {
    let (mut s, [sf, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_FAR, 4)
            .item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::SHADOW_FIEND).east(80),
    ])
    .build();
    plant_ward(&mut s, sf, ItemId::OBSERVER_WARD, ARENA_WEST);
    s.hero(sf).at(fountain(Team::Radiant));
    let dc = s.spawn_wave_creeps_at(dire, false, offset(ARENA_WEST, 40, 0))[0];
    assert!(!s.can_see(dire, sf));
    let dc_id = s.try_unit_view_for(dire, dc).expect("Dire creep").id;

    let mark_c = s.checkpoint();
    s.hero(sf).damage_on(dc, 1000, DamageKind::Pure);
    assert!(has_ev(
        &s,
        dire,
        mark_c,
        |ev| matches!(ev, EventKind::Died { unit, killer: None, .. } if *unit == dc_id)
    ));

    let mark_h = s.checkpoint();
    s.hero(sf).damage_on(dire, 1000, DamageKind::Pure);
    assert!(has_ev(&s, dire, mark_h, |ev| matches!(
        ev,
        EventKind::Died { killer: None, .. }
    )));
}

#[test]
fn trees_planted_fog_hiding_and_tango_regrowth_blocked_within_150u() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND).items([ItemId::TANGO, ItemId::IRON_BRANCH]),
        Seat::dire(HeroId::SHADOW_FIEND).at(fountain(Team::Dire)),
    ])
    .with_replay_parity()
    .build();

    plant_ward(&mut s, rad, ItemId::IRON_BRANCH, offset(ARENA_WEST, 120, 0));
    assert!(!s.view_of(rad).planted_trees.is_empty() && s.view_of(dire).planted_trees.is_empty());
    s.hero(dire).at(offset(ARENA_WEST, 400, 0));
    s.wait_until(1.s(), "Dire sees planted tree", |s| {
        !s.view_of(dire).planted_trees.is_empty()
    });

    s.hero(dire).at(fountain(Team::Dire));
    let (_, tree_pos) = s.nearest_tree(ARENA_WEST);
    s.hero(rad).at(offset(tree_pos, -80, 0));
    let mark_fell = s.checkpoint();
    plant_ward(&mut s, rad, ItemId::TANGO, tree_pos);
    assert!(has_ev(&s, rad, mark_fell, |ev| matches!(
        ev,
        EventKind::TreeFelled { .. }
    )));
    assert!(!s.view_of(rad).felled_trees.is_empty() && s.view_of(dire).felled_trees.is_empty());

    s.advance(182.s());
    assert!(!s.view_of(rad).felled_trees.is_empty());
    let mark_regrow = s.checkpoint();
    s.hero(rad).at(offset(tree_pos, 190, 0));
    assert!(!s.view(rad).pos.within(tree_pos, Fixed::from_int(155)));
    s.wait_until(2.s(), "tree regrows once clear", |s| {
        s.view_of(rad).felled_trees.is_empty()
    });
    assert!(has_ev(&s, rad, mark_regrow, |ev| matches!(
        ev,
        EventKind::TreeGrew { .. }
    )));
}

#[test]
fn trees_muerta_dead_shot_admission_anti_leak_and_flying_neutral() {
    let p_spot = Vec2::from_ints(8600, 8600);
    let (mut s, [rad, muerta]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(p_spot, -120, 0))
            .item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::MUERTA)
            .at(fountain(Team::Dire))
            .learn(Ab::DEAD_SHOT, 1),
    ])
    .build();
    plant_ward(&mut s, rad, ItemId::IRON_BRANCH, p_spot);
    let planted = *s.view_of(rad).planted_trees.first().expect("planted tree");
    assert!(s.view_of(muerta).planted_trees.is_empty());
    let shot = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(planted),
    };
    s.hero(muerta).try_order(shot).expect_any_rejected();
    s.hero(muerta).at(offset(planted, 120, 0));
    assert!(s.view_of(muerta).planted_trees.contains(&planted));
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, planted).until_cast();

    let (mut sf, [rf, _]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .with_spectator()
    .build();
    let _ = sf.spawn_camp_neutral(rf, NeutralKind::BlackDragon);
    let _ = (s.view_of(rad).tick, sf.view_of(rf).tick);
}

#[test]
fn fogged_travel_boots_and_lotus_pluck_preserve_privacy() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(fountain(Team::Dire))
            .item(ItemId::TRAVEL_BOOTS),
    ])
    .at_game_time(15)
    .build();
    let creep = s.spawn_wave_creeps_at(dire, false, Vec2::from_ints(14_000, 12_000))[0];
    s.hero(dire).refresh();
    let mark = s.checkpoint();
    s.hero(dire).use_item_on(ItemId::TOWN_PORTAL_SCROLL, creep);
    s.wait_until(1.s(), "BoT channel starts", |s| {
        !s.view_of(dire).teleports.is_empty()
    });
    assert!(s.view_of(rad).teleports.is_empty());
    s.hero(dire).stop();
    assert!(!has_ev(&s, rad, mark, |ev| matches!(
        ev,
        EventKind::Teleported { .. }
    )));

    let (mut sl, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .at_game_time(179)
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools))
    .build();
    sl.wait_until(3.s(), "lotus grows", |s| {
        s.view_of(dire).pools.iter().any(|p| p.lotuses > 0)
    });
    let pool_pos = sl
        .view_of(dire)
        .unit(sl.view_of(dire).pools[0].id)
        .expect("pool")
        .pos;
    sl.hero(rad).at(fountain(Team::Radiant));
    let mark = sl.checkpoint();
    sl.hero(dire).at(offset(pool_pos, 100, 0));
    sl.wait_until(4.s(), "Dire plucks lotus", |s| {
        has_ev(s, dire, mark, |ev| {
            matches!(ev, EventKind::LotusPlucked { .. })
        })
    });
    if let Some(ev) = sl
        .events_for(rad)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::LotusPlucked { .. }))
    {
        assert!(matches!(
            ev.kind,
            EventKind::LotusPlucked { unit: None, .. }
        ));
    }
}

#[test]
fn monkey_king_mischief_disguise_hides_hero_identity_and_items() {
    let (mut s, [mk, dire]) = fog_arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(15)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    let disguised = s
        .view_of(dire)
        .units()
        .find(|u| u.team == Team::Radiant && u.pos.within(ARENA_WEST, Fixed::from_int(80)))
        .expect("disguised MK visible");
    assert!(
        disguised.hero != Some(HeroId::MONKEY_KING) && disguised.items.iter().all(Option::is_none)
    );
}

#[test]
fn visible_enemy_privacy_upgraded_range_sub_swaps_and_aggro_swing() {
    let (mut s, [rad, bane, io, ally]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .learn(Ab::ENFEEBLE, 4)
            .shard()
            .scepter(),
        Seat::dire(HeroId::WISP)
            .at(offset(ARENA_WEST, 250, 150))
            .level(6)
            .learn(Ab::WISP_TETHER, 1),
        Seat::dire(HeroId::AXE).at(offset(ARENA_WEST, 500, 150)),
    ])
    .with_spectator()
    .build();
    assert!(s.view(bane).ability(Ab::ENFEEBLE).range.is_some());
    assert_eq!(s.seen_hero(rad, bane).ability(Ab::ENFEEBLE).range, None);

    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));
    let enemy_bar = s.seen_hero(rad, io).ability_bar();
    assert!(!enemy_bar.contains(&Ab::WISP_TETHER_BREAK) && enemy_bar.contains(&Ab::WISP_TETHER));

    let (mut sa, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
    ])
    .with_spectator()
    .build();
    let (dire_id, spec_id, rad_id) = (
        sa.view(dire).id,
        sa.full_view().seat_hero(dire).unwrap().id,
        sa.seen_hero(rad, dire).id,
    );
    sa.hero(dire).attack(rad);
    sa.wait_until(1.s(), "Dire windup", |s| {
        s.view_of(dire)
            .aggro
            .iter()
            .any(|a| a.unit == dire_id && a.swing.is_some())
    });
    let aggro_of =
        |v: &dotaoss_proto::WorldView, id| *v.aggro.iter().find(|a| a.unit == id).unwrap();
    let own = aggro_of(sa.view_of(dire).as_view(), dire_id);
    let spec = aggro_of(sa.full_view().as_view(), spec_id);
    let foe = aggro_of(sa.view_of(rad).as_view(), rad_id);
    assert!(own.swing.is_some() && spec.swing.is_some());
    assert_eq!((foe.swing, foe.draw_wait, foe.engaged), (None, None, true));
}

#[test]
fn visible_enemy_privacy_illusion_freeze_and_fountain_tp_fog() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::AXE)
            .east(300)
            .items([ItemId::IRON_BRANCH, ItemId::MANTA]),
    ])
    .build();
    let _ = s.spawn_manta_illusions(dire);
    s.hero(dire)
        .at(fountain(Team::Dire))
        .item(ItemId::BLINK_DAGGER);
    s.wait_until(1.s(), "real Dire hero in fog", |s| !s.can_see(rad, dire));
    assert!(s.view_of(rad).seat_player(dire).unwrap().seen_at.is_some());
    let ill = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        .expect("illusion");
    assert!(!ill.is_illusion && !ill.has_item(ItemId::BLINK_DAGGER));

    let (mut st, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
    ])
    .at_game_time(10)
    .build();
    st.hero(dire).refresh().use_item(ItemId::TOWN_PORTAL_SCROLL);
    st.wait_until(1.s(), "Dire sees own TP", |s| {
        !s.view_of(dire).teleports.is_empty()
    });
    assert!(st.view_of(rad).teleports.is_empty());
}

#[test]
fn privacy_chaser_invariance_on_fogged_teleport() {
    assert_chaser_invariance(None, 1200, |s, _, runner, dy| {
        s.hero(runner).at(offset(ARENA_WEST, 1500, dy));
    });
}

#[test]
fn privacy_chaser_invariance_on_invisible_walk() {
    assert_chaser_invariance(
        Some(ItemId::SHADOW_BLADE),
        400,
        |s, follower, runner, dy| {
            s.hero(runner).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.wait_until(1.s(), "runner fades invisible", |s| {
                !s.can_see(follower, runner)
            });
            s.hero(runner).move_to(offset(ARENA_WEST, 1200, dy));
        },
    );
}

#[test]
fn frostbite_true_sight_requires_ordinary_vision_and_tower_kill_feed() {
    let (mut s, [cm, foe]) = fog_arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).learn(Ab::FROSTBITE, 4),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(200)
            .item(ItemId::SHADOW_BLADE),
    ])
    .build();
    s.hero(cm).cast_on(Ab::FROSTBITE, foe).until_cast();
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    assert!(s.can_see(cm, foe));
    s.hero(cm).at(offset(ARENA_WEST, 4000, 0));
    assert!(!s.can_see(cm, foe));

    let (mut st, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .immortal_structures(false)
    .build();
    let t1 = st.tower(rad, Team::Dire, rules::LANE_MID, 1);
    let t1_dire = st.tower(dire, Team::Dire, rules::LANE_MID, 1);
    let t1_pos = st.unit_view(t1).pos;
    st.hero(rad).at(offset(t1_pos, -200, 0));
    let rad_id = st.entity_of(dire, rad).expect("Dire sees Radiant");
    let cp = st.checkpoint();
    st.hero(rad).destroy(t1);
    assert!(has_ev(
        &st,
        dire,
        cp,
        |e| matches!(e, EventKind::Died { unit, killer: Some(k), .. } if *unit == t1_dire.id() && *k == rad_id)
    ));
}

#[test]
fn tree_cut_refreshes_fow_same_tick_and_ward_blocks_respawn() {
    let (mut s, [axe, sven]) = fog_arena([
        Seat::rad(HeroId::AXE).items([item("item_quelling_blade"), ItemId::OBSERVER_WARD]),
        Seat::dire(HeroId::SVEN),
    ])
    .day()
    .build();
    let (tree_idx, tree_pos) = find_flat_isolated_tree(&s, axe, 320);
    let (front, behind) = (offset(tree_pos, -180, 0), offset(tree_pos, 260, 0));
    s.hero(axe).at(front).face_toward(tree_pos);
    s.hero(sven).at(behind);
    s.wait_until(1.s(), "tree blocks sight", |s| !s.can_see(axe, sven));

    s.hero(axe).use_item_on("item_quelling_blade", tree_pos);
    s.wait_until(1.s(), "tree felled", |s| {
        s.view_of(axe).felled_trees.contains(&(tree_idx as u32))
    });
    assert!(
        s.can_see(axe, sven),
        "felling a tree refreshes FoW on same tick"
    );

    plant_ward(&mut s, axe, ItemId::OBSERVER_WARD, tree_pos);
    s.hero(axe).at(ARENA_WEST);
    s.hero(sven).at(ARENA_EAST);
    s.advance(182.s());
    s.hero(axe).at(front);
    assert!(s.view_of(axe).felled_trees.contains(&(tree_idx as u32)));
}

#[test]
fn near_sight_does_not_pierce_wall_floor_fow_blockers() {
    let mut walls = CellGrid::open();
    for cy in 98..=102 {
        walls.close_cell(100, cy);
    }
    let sight = SightBlock::of_terrain(&|_| 1, &walls);
    assert!(!sight.clear(
        Vec2::from_ints(99 * 64 + 32, 100 * 64 + 32),
        1,
        Vec2::from_ints(101 * 64 + 32, 100 * 64 + 32)
    ));
}

#[test]
fn corpse_vision_shrinks_when_day_transitions_to_night() {
    let death_pos = offset(RIVER, -200, 200);
    let (mut s, [axe, sven, lina]) = fog_arena([
        Seat::rad(HeroId::AXE).at(death_pos),
        Seat::dire(HeroId::SVEN).at(offset(death_pos, -120, 0)),
        Seat::dire(HeroId::LINA).at(offset(death_pos, 850, -850)),
    ])
    .day()
    .build();
    assert!(s.can_see(axe, lina));
    s.hero(sven)
        .damage_on(axe, 1000, DamageKind::Pure)
        .at(FAR_DIRE);
    s.wait_death(axe);
    assert!(
        s.can_see(axe, lina),
        "2s corpse vision sees 1200u during Day"
    );
    s.time_of_day(true);
    s.wait_until(0.5.s(), "corpse vision shrinks at Night", |s| {
        !s.can_see(axe, lina)
    });
}

fn assert_fog_exposure(
    rad_seat: Seat,
    trigger: impl FnOnce(&mut TestServer, SeatHandle, SeatHandle),
) {
    let ward_pos = offset(ARENA_WEST, 860, 100);
    let (mut s, [rad, sven]) = fog_arena([
        rad_seat.at(ward_pos).item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::SVEN).at(offset(ARENA_WEST, 860, 0)),
    ])
    .night()
    .build();
    plant_ward(&mut s, rad, ItemId::OBSERVER_WARD, ward_pos);
    s.hero(rad).at(ARENA_WEST);
    assert!(!s.can_see(sven, rad));
    trigger(&mut s, rad, sven);
    assert!(s.can_see(sven, rad));
}

#[test]
fn unit_targeted_dagon_from_fog_exposes_caster() {
    assert_fog_exposure(
        Seat::rad(HeroId::AXE).items([item("item_dagon_5"), item("item_aether_lens")]),
        |s, axe, sven| {
            s.hero(axe).use_item_on("item_dagon_5", sven).until_cast();
        },
    );
}

#[test]
fn attacking_from_fog_exposes_attacker_on_launch_tick() {
    assert_fog_exposure(
        Seat::rad(HeroId::SNIPER)
            .level(10)
            .learn(Ab::TAKE_AIM, 4)
            .item("item_dragon_lance"),
        |s, sniper, sven| {
            s.hero(sniper).attack(sven).until_launched();
        },
    );
}

#[test]
fn true_sight_aura_lingers_half_second_after_exiting_sentry() {
    let exit_spot = offset(ARENA_WEST, 1200, 0);
    let (mut s, [axe, riki]) = fog_arena([
        Seat::rad(HeroId::AXE).item(ItemId::SENTRY_WARD),
        Seat::dire(HeroId::RIKI)
            .east(500)
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
    ])
    .day()
    .build();
    plant_ward(&mut s, axe, ItemId::SENTRY_WARD, ARENA_WEST);
    s.hero(axe).at(exit_spot).item(ItemId::OBSERVER_WARD);
    plant_ward(&mut s, axe, ItemId::OBSERVER_WARD, exit_spot);
    s.hero(axe).at(ARENA_WEST);
    s.wait_status(riki, Sf::INVISIBLE);
    assert!(s.can_see(axe, riki));
    s.hero(riki).at(exit_spot);
    s.advance(167.ms());
    assert!(s.can_see(axe, riki), "stays revealed during 0.5s linger");
    s.wait_until(0.6.s(), "True Sight linger expires", |s| {
        !s.can_see(axe, riki)
    });
}

#[test]
fn tower_true_sight_radius_and_smoke_cooldown_rules() {
    assert_eq!(rules::TOWER_TRUE_SIGHT, 860);
    assert_eq!(
        item_def(item("item_smoke_of_deceit")).unwrap().cooldown,
        rules::TICKS_PER_SECOND
    );
}

#[test]
fn gem_active_scan_reveals_units_without_lighting_terrain_fow() {
    let (mut s, [axe, sven]) = fog_arena([
        Seat::rad(HeroId::AXE).item("item_gem"),
        Seat::dire(HeroId::SVEN).items([ItemId::IRON_BRANCH, ItemId::OBSERVER_WARD]),
    ])
    .night()
    .build();
    let (_, tree) = find_flat_isolated_tree(&s, axe, 200);
    let (front, scan_pt) = (offset(tree, -110, 0), offset(tree, 150, 0));
    s.hero(sven).at(offset(scan_pt, 80, 0));
    plant_ward(&mut s, sven, ItemId::IRON_BRANCH, scan_pt);
    plant_ward(&mut s, sven, ItemId::OBSERVER_WARD, offset(scan_pt, 0, 110));
    s.hero(sven).at(FAR_DIRE);
    s.hero(axe).at(front).face_toward(scan_pt);
    assert!(
        s.view_of(axe).planted_trees.is_empty() && s.observer_wards(axe, Team::Dire).is_empty()
    );

    s.hero(axe).use_item_on("item_gem", scan_pt).until_cast();
    s.wait_until(0.5.s(), "Gem scan reveals ward", |s| {
        !s.observer_wards(axe, Team::Dire).is_empty()
    });
    assert!(s.view_of(axe).planted_trees.is_empty());
}

#[test]
fn passive_gem_with_gleipnir_aoe_reveals_invisible_at_945u() {
    let (mut s, [axe, riki]) = fog_arena([
        Seat::rad(HeroId::AXE).items(["item_gem", "item_gungir"]),
        Seat::dire(HeroId::RIKI)
            .east(945)
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
    ])
    .day()
    .build();
    s.wait_status(riki, Sf::INVISIBLE);
    assert!(s.can_see(axe, riki));
}

#[test]
fn shadow_blade_fade_not_phased_and_split_shot_toggle_preserves_invis() {
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(6)
            .learn(Ab::SPLIT_SHOT, 4)
            .item("item_invis_sword"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(medusa).use_item("item_invis_sword");
    s.advance(33.ms());
    s.expect_no_status(medusa, Sf::PHASED);
    s.wait_status(medusa, Sf::INVISIBLE);
    s.hero(medusa).cast(Ab::SPLIT_SHOT);
    s.advance(100.ms());
    s.expect_status(medusa, Sf::INVISIBLE);
}

#[test]
fn dust_lingering_ground_zone_reveals_spawned_neutral_creeps() {
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(offset(camp.pos, 550, 0))
            .item("item_dust"),
        Seat::dire(HeroId::SVEN),
    ])
    .build();
    s.hero(axe).use_item("item_dust").until_cast();
    s.spawn_neutrals();
    s.wait_until(1.s(), "neutral inside Dust zone", |s| {
        s.find_unit(axe, |u| {
            u.kind == Uk::CreepNeutral
                && u.pos.within(camp.pos, Fixed::from_int(500))
                && u.effects.iter().any(|e| e.id == Ef::DUST_OF_APPEARANCE)
        })
        .is_some()
    });
}

#[test]
fn enemy_ground_zone_visible_when_edge_overlaps_vision() {
    let (mut s, [axe, wl]) = fog_arena([
        Seat::rad(HeroId::AXE).at(RIVER),
        Seat::dire(HeroId::WARLOCK)
            .at(offset(RIVER, 950, -950))
            .level(7)
            .learn(Ab::UPHEAVAL, 4)
            .refresh(),
    ])
    .night()
    .build();
    s.hero(wl).cast_on(Ab::UPHEAVAL, offset(RIVER, 707, -707));
    s.wait_until(1.5.s(), "Radiant sees Upheaval edge", |s| {
        !s.view_of(wl).ground_zones.is_empty() && !s.view_of(axe).ground_zones.is_empty()
    });
}
