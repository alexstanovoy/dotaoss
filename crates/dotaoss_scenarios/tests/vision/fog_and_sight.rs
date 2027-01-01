//! Fog of War, day/night/corpse sight, ramp/tree sight, wall blockers, True Sight rules, and hero vision grants.

use dotaoss_core::CampKind;
use dotaoss_core::CellGrid;
use dotaoss_core::DOTA_ID;
use dotaoss_core::NeutralAbility;
use dotaoss_core::NeutralKind;
use dotaoss_core::ROSHAN_DAY_PIT;
use dotaoss_core::SightBlock;
use dotaoss_core::item_def;
use dotaoss_core::map_of;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilityId;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::EffectId;
use dotaoss_proto::EventKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::StatusFlags as Sf;
use dotaoss_proto::StatusFlags;
use dotaoss_proto::TalentSlot;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind as Uk;
use dotaoss_proto::UnitKind;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::arena_fog_plain as arena_fog;
use dotaoss_scenarios::helpers::arena_fog_replay;
use dotaoss_scenarios::helpers::find_flat_isolated_tree;
use dotaoss_scenarios::helpers::fountain;
use dotaoss_scenarios::helpers::has_ev;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST as ARENA;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatedBuilder;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east as east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::item;
use dotaoss_testkit::offset;

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

const FAR_DIRE: Vec2 = Vec2::from_ints(15_000, 15_000);

fn fog_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_fog()
}

fn plant_ward(s: &mut TestServer, seat: SeatHandle, it: ItemId, at: Vec2) {
    s.hero(seat).use_item_on(it, at).until_cast();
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
            && s.view(rad).vision_radius() == Some(Fixed::from_int(1800))
            && s.can_see(rad, dire)
    );
    s.hero(dire).at(offset(ARENA_WEST, 1900, 0));
    assert!(!s.can_see(rad, dire));

    s.time_of_day(true);
    assert_eq!(s.view(rad).vision_radius(), Some(Fixed::from_int(800)));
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

/// Dota reveals a hero partway up this ramp from its base during daylight: a ramp counts as high
/// ground only from three quarters of its rise up.
#[test]
fn dotaoss_bug_ascending_ramp_target_is_visible_from_below_by_day() {
    let foot = Vec2::from_ints(11248, 14948);
    let approach = Vec2::from_ints(12038, 14948);
    let ramp = Vec2::from_ints(12198, 14948);
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).at(foot).passive(),
        Seat::dire(HeroId::SVEN).at(approach).passive(),
    ])
    .day()
    .with_fog()
    .build();
    s.advance(166.ms());
    assert!(
        s.can_see(kunkka, sven),
        "Kunkka sees Sven at the ramp's approach"
    );
    s.hero(sven).at(ramp);
    s.advance(166.ms());
    assert!(
        s.can_see(kunkka, sven),
        "Kunkka sees Sven partway up the ramp"
    );
}

#[test]
fn batrider_firefly_grants_flying_movement_without_flying_vision() {
    let (mut s, [bat, _]) = arena_fog_replay([
        Seat::rad(HeroId::BATRIDER)
            .at(ARENA)
            .learn(AbilityId::FIREFLY, 1),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ]);
    s.hero(bat)
        .cast(AbilityId::FIREFLY)
        .until_cast_within(1.s());
    s.wait_for_status(bat, StatusFlags::FLYING_MOVEMENT, 1.5.s());
    s.expect_no_status(bat, StatusFlags::FLYING_VISION);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.hero(HeroId::BATRIDER)
            .map(|u| u.has_status(StatusFlags::FLYING_VISION))
    });
}

#[test]
fn dark_willow_terrorize_keeps_the_feared_target_visible_in_fog() {
    let (mut s, [willow, axe]) = arena_fog([
        Seat::rad(HeroId::DARK_WILLOW)
            .at(ARENA)
            .level(6)
            .learn(AbilityId::TERRORIZE, 1),
        Seat::dire(HeroId::AXE).at(east(200)),
    ]);
    let aim = s.view(axe).pos;
    s.hero(willow)
        .cast_on(AbilityId::TERRORIZE, aim)
        .until_effect(axe, EffectId::DARK_WILLOW_FEAR);
    s.hero(axe).at(Vec2::from_ints(13_000, 13_000));
    s.expect_effect(axe, EffectId::DARK_WILLOW_FEAR);
    assert!(s.view_of(willow).seat_hero(axe).is_some());
}

#[test]
fn invoker_sun_strike_reveals_remote_enemies_before_impact() {
    let (mut s, [invoker, axe]) = arena_fog([
        Seat::rad(HeroId::INVOKER)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(11_300, 11_000)),
    ]);
    for _ in 0..3 {
        s.hero(invoker).cast(AbilityId::EXORT);
    }
    s.hero(invoker).cast(AbilityId::INVOKE);
    s.advance(100.ms());
    assert!(s.view_of(invoker).seat_hero(axe).is_none());

    let (target, hp0) = (s.view(axe).pos, s.view(axe).hp);
    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, target)
        .until_cast_within(1.s());
    s.wait_until(1.2.s(), "Sun Strike reveals Axe before impact", |s| {
        s.view_of(invoker).seat_hero(axe).is_some()
    });
    assert_eq!(s.view(axe).hp, hp0);
    s.wait_until(2.5.s(), "Sun Strike damages Axe", |s| s.view(axe).hp < hp0);
}

#[test]
fn hoodwink_bushwhack_prevents_a_trapped_hero_from_granting_vision() {
    let center = arena_offset(250, 0);
    let (mut s, [hoodwink, axe]) = arena_fog([
        Seat::rad(HeroId::HOODWINK)
            .at(center + Vec2::from_ints(0, -230))
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(center + Vec2::from_ints(0, -100)),
    ]);
    s.plant_tree(hoodwink, center);
    assert!(s.view(axe).vision_radius().is_some_and(|r| r > Fixed::ZERO));
    s.hero(hoodwink)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, center)
        .until_cast_within(1.5.s());
    s.wait_for_status(axe, StatusFlags::STUNNED, 1.5.s());
    assert_eq!(s.view(axe).vision_radius(), Some(Fixed::ZERO));
}

#[test]
fn grimstroke_soulbind_grants_vision_of_both_latched_heroes_in_fog() {
    let center = arena_offset(350, 0);
    let (mut s, [grim, axe, sven]) = arena_fog([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(center + Vec2::from_ints(200, 0)),
        Seat::dire(HeroId::SVEN).at(center + Vec2::from_ints(270, 100)),
    ]);
    let fountain = s.view(grim).pos;
    assert!(s.view_of(grim).seat_hero(axe).is_none() && s.view_of(grim).seat_hero(sven).is_none());

    s.hero(grim)
        .at(center)
        .cast_on(AbilityId::SOULBIND, axe)
        .until_cast_within(1.5.s());
    s.wait_for_status(axe, StatusFlags::LEASHED, 1.5.s());
    s.wait_for_status(sven, StatusFlags::LEASHED, 1.5.s());
    s.hero(grim).at(fountain);
    s.advance(150.ms());
    assert!(s.view_of(grim).seat_hero(axe).is_some() && s.view_of(grim).seat_hero(sven).is_some());
}

#[test]
fn hoodwink_sharpshooter_vision_talent_reveals_invisible_heroes_during_charge() {
    let (mut s, [hoodwink, axe]) = arena_fog([
        Seat::rad(HeroId::HOODWINK)
            .at(arena_offset(600, 600))
            .level(18)
            .max_abilities()
            .level(20)
            .talent(TalentSlot::of::<5>())
            .refresh(),
        Seat::dire(HeroId::AXE)
            .at(arena_offset(1200, 600))
            .item("item_invis_sword"),
    ]);
    s.hero(axe)
        .use_item("item_invis_sword")
        .until_cast_within(1.s());
    s.wait_for_status(axe, StatusFlags::INVISIBLE, 1.5.s());
    assert!(s.view_of(hoodwink).seat_hero(axe).is_none());

    let aim = s.view(axe).pos;
    s.hero(hoodwink)
        .cast_on(AbilityId::HOODWINK_SHARPSHOOTER, aim);
    s.wait_for_effect(hoodwink, EffectId::HOODWINK_SHARPSHOOTER_WINDUP, 1.5.s());
    s.wait_until(1.s(), "L20 Sharpshooter reveals invisible hero", |s| {
        s.view_of(hoodwink).seat_hero(axe).is_some()
    });
}

#[test]
fn monkey_king_tree_dance_limits_daytime_vision_while_perched() {
    let (mut s, [mk, _]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            Seat::rad(HeroId::MONKEY_KING)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            Seat::dire(HeroId::AXE).at(east(1200)),
        ])
        .build();
    s.plant_tree(mk, east(120));
    let tree = s.view_of(mk).planted_trees.first().unwrap().pos;
    s.hero(mk)
        .cast_on(AbilityId::TREE_DANCE, tree)
        .until_effect(mk, EffectId::TREE_DANCE_PERCH);
    assert_eq!(s.view(mk).vision_radius().map(Fixed::to_int), Some(700));
}

#[test]
fn hurricane_pike_keeps_its_attack_target_visible_after_pushing_them_into_fog() {
    let (mut s, [drow, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .at_game_time(310)
        .seats([
            Seat::rad(HeroId::DROW_RANGER)
                .at(ARENA)
                .item("item_hurricane_pike"),
            Seat::dire(HeroId::AXE).at(east(220)),
        ])
        .build();
    assert!(s.view_of(drow).seat_hero(axe).is_some());
    s.hero(drow)
        .use_item_on("item_hurricane_pike", axe)
        .until_effect(drow, EffectId::HURRICANE_PIKE_RANGE);
    s.advance(0.8.s());

    let night_sight = i64::from(Fixed::from_int(800).raw);
    assert!(s.view(drow).pos.distance_squared(s.view(axe).pos) > night_sight * night_sight);
    assert!(s.view_of(drow).seat_hero(axe).is_some());
}

#[test]
fn radigull_eggs_keep_their_reveal_delay_in_snapshots() {
    let (mut s, [axe, sven]) = arena_fog([
        Seat::rad(HeroId::AXE).at(ARENA),
        Seat::dire(HeroId::SVEN).at(east(550)),
    ]);
    let gull = s.dominate_neutral(axe, NeutralKind::Radigull, east(250));
    s.unit(gull)
        .cast_on(NeutralAbility::Eggstremism.id(), east(600))
        .until_cast_within(1.5.s());
    let egg_count = |s: &TestServer, viewer| {
        s.view_of(viewer)
            .units()
            .filter(|u| {
                u.team == Team::Radiant
                    && u.kind == UnitKind::WardCombat
                    && u.pos.within(east(500), Fixed::from_int(280))
            })
            .count()
    };
    assert_eq!((egg_count(&s, axe), egg_count(&s, sven)), (0, 0));
    s.wait_until(1.s(), "both sides see 2 eggs after 0.3s delay", |s| {
        egg_count(s, axe) == 2 && egg_count(s, sven) == 2
    });
}

#[test]
fn rod_of_atos_cripple_reveals_an_enemy_who_fades_with_shadow_amulet() {
    let (mut s, [lion, axe]) = arena_fog([
        Seat::rad(HeroId::LION).at(ARENA).item("item_rod_of_atos"),
        Seat::dire(HeroId::AXE)
            .at(east(250))
            .item("item_shadow_amulet"),
    ]);
    s.hero(axe).use_item_on("item_shadow_amulet", axe);
    s.hero(lion).use_item_on("item_rod_of_atos", axe);
    s.wait_for_status(axe, StatusFlags::ROOTED, 1.5.s());
    s.wait_for_status(axe, StatusFlags::INVISIBLE, 2.s());
    assert!(s.view(axe).is_rooted() && s.view(axe).is_invisible());
    assert!(s.view_of(lion).seat_hero(axe).is_some());
}

#[test]
fn winters_curse_grants_fog_vision_around_its_primary_target() {
    let afar = Vec2::from_ints(5200, 5000);
    let (mut s, [wyvern, axe, sven]) = arena_fog([
        Seat::rad(HeroId::WINTER_WYVERN)
            .at(afar)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
        Seat::dire(HeroId::SVEN).at(east(430)),
    ]);
    assert!(s.view_of(wyvern).seat_hero(sven).is_none());
    s.hero(wyvern)
        .at(ARENA)
        .cast_on(AbilityId::WINTERS_CURSE, axe)
        .until_effect(axe, EffectId::WINTERS_CURSE_AURA);
    s.hero(wyvern).at(afar);
    s.expect_effect(axe, EffectId::WINTERS_CURSE_AURA);
    assert!(s.view_of(wyvern).seat_hero(sven).is_some());
}

#[test]
fn winters_curse_reveals_its_primary_target_when_moonlight_shadow_fades_in() {
    let (mut s, [wyvern, axe, _, mirana]) = arena_fog([
        Seat::rad(HeroId::WINTER_WYVERN)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(18)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).at(east(430)),
        Seat::dire(HeroId::MIRANA)
            .at(east(950))
            .level(18)
            .max_abilities()
            .refresh(),
    ]);
    s.hero(wyvern)
        .cast_on(AbilityId::WINTERS_CURSE, axe)
        .until_cast_within(1.5.s());
    s.hero(mirana)
        .cast(AbilityId::MOONLIGHT_SHADOW)
        .until_cast_within(1.5.s());
    s.wait_for_status(mirana, StatusFlags::INVISIBLE, 3.s());
    s.expect_effect(axe, EffectId::WINTERS_CURSE_AURA);
    s.expect_effect(axe, EffectId::MOONLIGHT_SHADOW);
    assert!(s.view_of(wyvern).seat_hero(axe).is_some());
}

/// A fallen hero leaves his side a small circle of sight, not his own full sight, for a moment.
#[test]
#[ignore = "pv3 RED: a dead hero's sight reaches less than 500 (live by day and by night; dotaoss his whole day sight)"]
fn a_fallen_hero_does_not_go_on_seeing_700_away() {
    let (mut s, [watcher, lina, near, far]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).east(-900).passive(),
        Seat::rad(HeroId::LINA).east(800).passive(),
        Seat::dire(HeroId::PUDGE).east(1150).passive(),
        Seat::dire(HeroId::AXE).east(1500).passive(),
    ])
    .with_fog()
    .day()
    .build();
    s.advance(200.ms());
    // Control: only Lina is near enough to see either of them.
    s.observe_visible(watcher, far).assert_true();
    s.hero(lina).suicide();
    s.advance(500.ms());
    s.observe_visible(watcher, near).assert_true();
    s.observe_visible(watcher, far).assert_false();
}
