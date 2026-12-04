//! Who sees what, and what each side is told.

use bota_core::{CAMPS, CellGrid, MAPS, MELEE_CREEP, RANGED_CREEP, map_of, rules};

use crate::game::{Entity, Event, Health, World, wire_id};
use bota_proto::{
    EntityId, EventKind, Fixed, HeroId, ItemId, MapId, ProjectileModel, Target, Team, UnitKind,
    Vec2,
};

use super::support::*;

#[test]
fn a_world_built_on_a_map_stands_its_buildings_full() {
    let map = map_of(MapId(1));
    let world = World::on_map(map);
    assert_eq!(
        world.entities.len(),
        map_buildings(map),
        "every building and nothing else"
    );
    let view = world.view_full();
    assert_eq!(view.units.len(), world.entities.len());
    let tower = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower)
        .expect("a tower stands");
    assert_eq!(tower.hp, rules::TOWER_TIER_HP[0], "built and full");
    assert_eq!(tower.max_hp, rules::TOWER_TIER_HP[0]);
    assert!(
        !view.units.iter().any(|u| u.kind == UnitKind::Ancient),
        "no Ancient stands on the demo map"
    );
}

#[test]
fn both_sides_are_always_told_of_every_building() {
    let map = map_of(MapId(1));
    let world = World::on_map(map);
    let standing = map_buildings(map);
    let view = world.view(Team::Radiant);
    assert_eq!(
        view.units.len(),
        standing,
        "every building on the map is told, whosever it is"
    );
    let dire_fountain = map.fountains[1];
    assert!(
        view.units.iter().any(|u| u.pos == dire_fountain),
        "including the one across the map it has no eyes on"
    );
}

#[test]
fn a_unit_across_the_map_is_still_kept_from_a_side() {
    let map = map_of(MapId(1));
    let mut world = World::on_map(map);
    let far = world.spawn_unit(&MELEE_CREEP, Team::Dire, map.fountains[1]);
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, far),
        "a creep is not a building"
    );
    let view = world.view(Team::Radiant);
    assert!(
        !view.units.iter().any(|u| u.id == wire_id(far)),
        "and the fog keeps it back"
    );
}

#[test]
fn a_unit_still_standing_never_reads_as_empty() {
    let mut world = World::new();
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::ZERO);
    world.settle();
    world.health.insert(
        creep,
        Health {
            hp: Fixed::from_ratio(1, 4),
        },
    );
    let view = world.view_full();
    let shown = view.units.first().expect("one unit").hp;
    assert_eq!(shown, 1, "a quarter of a point still shows as one");
}

#[test]
fn a_side_sees_what_stands_inside_its_sight() {
    let mut world = World::new();
    let watcher = hero_at(&mut world, Vec2::from_ints(1000, 1000));
    let near = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(1200, 1000));
    let far = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(9000, 9000));
    world.settle();
    world.step();
    let seen_near = world.visibility.get(near).expect("worked out this tick");
    assert!(seen_near.by(Team::Radiant), "close enough");
    assert!(seen_near.by(Team::Dire), "its own side always");
    let seen_far = world.visibility.get(far).expect("worked out this tick");
    assert!(!seen_far.by(Team::Radiant), "out of sight");
    let view = world.view(Team::Radiant);
    let ids: Vec<_> = view.units.iter().map(|u| u.id).collect();
    assert!(ids.contains(&wire_id(watcher)));
    assert!(ids.contains(&wire_id(near)));
    assert!(!ids.contains(&wire_id(far)), "fog holds it back");
}

#[test]
fn a_blow_on_a_hidden_ward_is_told_only_to_a_side_whose_true_sight_finds_it() {
    let mut world = World::new();
    world.sight_scratch.verify_fresh_trace();
    let spot = Vec2::from_ints(3000, 3000);
    hero_at(&mut world, spot + Vec2::from_ints(300, 0));
    let ward = world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Dire, spot),
        1_000,
        (None, None),
    );
    world.settle();
    assert!(
        world.can_see_point(Team::Radiant, spot),
        "the hero sees the ground the ward stands on"
    );
    let told_of_blow = |world: &mut World, team| {
        // A swing: a ward takes nothing from what is no attack.
        world.push_hit(None, ward, 10, bota_proto::DamageKind::Physical, None);
        let blow = world.hits.back_mut().expect("just laid");
        blow.attack = true;
        blow.striker = Some(bota_core::Striker::Other);
        let events = world.step();
        crate::game::perspective::visible_events(&events, Some(team))
            .iter()
            .any(|kind| matches!(kind, bota_proto::EventKind::Damaged { target, .. } if *target == wire_id(ward)))
    };
    assert!(
        !told_of_blow(&mut world, Team::Radiant),
        "seeing the ground is not seeing the ward"
    );
    assert!(told_of_blow(&mut world, Team::Dire), "its own side is told");
    world.spawn_ward(
        &bota_core::SENTRY_WARD,
        (Team::Radiant, spot + Vec2::from_ints(200, 0)),
        1_000,
        (None, None),
    );
    world.settle();
    assert!(
        told_of_blow(&mut world, Team::Radiant),
        "true sight finds it, and the blow is told"
    );
}

#[test]
fn a_ranged_attack_puts_a_missile_where_a_side_can_see_it() {
    let mut world = World::new();
    let archer = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    let mark = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    world.fill_pools(archer);
    world.fill_pools(mark);
    let flew = (0..40).any(|_| {
        world.step();
        !world.view_full().projectiles.is_empty()
    });
    assert!(
        flew,
        "a ranged hero throws something the client is told about"
    );
    let view = world.view(Team::Radiant);
    assert!(
        !view.projectiles.is_empty(),
        "and its own side is told of it"
    );
}

#[test]
fn a_missile_names_who_let_it_go_and_whom_it_homes_on_while_the_side_sees_them() {
    // Dota's tracking missile shows whom it homes on and who let it go.
    let mut world = World::new();
    let archer = world.spawn_unit(&RANGED_CREEP, Team::Radiant, Vec2::from_ints(5000, 5000));
    let mark = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    let thrown = (0..40).any(|_| {
        world.step();
        !world.view_full().projectiles.is_empty()
    });
    assert!(thrown, "the archer lets a missile go");
    // The other side's sight takes in the missile on the next tick.
    world.step();
    for side in [None, Some(Team::Radiant), Some(Team::Dire)] {
        let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
        let shot = view.projectiles[0];
        assert_eq!(shot.source, Some(wire_id(archer)), "{side:?}");
        assert_eq!(shot.target, Some(wire_id(mark)), "{side:?}");
    }
    world.transform.get_mut(archer).expect("standing").pos = Vec2::from_ints(1000, 1000);
    world.settle();
    let view = world.view(Team::Dire);
    assert!(
        view.unit(wire_id(archer)).is_none(),
        "the Dire side lost sight of it"
    );
    let shot = view.projectiles[0];
    assert_eq!(
        shot.source, None,
        "so the missile does not say who let it go"
    );
    assert_eq!(
        shot.target,
        Some(wire_id(mark)),
        "but still whom it homes on"
    );
}

#[test]
fn a_fogged_attackers_missile_shows_its_look_but_not_who_let_it_go() {
    // Dota draws a missile out of the fog with its own particle: the
    // projectile carries its look, never its thrower.
    let mut world = World::new();
    let archer = world.spawn_unit(&RANGED_CREEP, Team::Radiant, Vec2::from_ints(5000, 5000));
    world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    let thrown = (0..40).any(|_| {
        world.step();
        !world.view_full().projectiles.is_empty()
    });
    assert!(thrown, "the archer lets a missile go");
    world.step();
    world.transform.get_mut(archer).expect("standing").pos = Vec2::from_ints(1000, 1000);
    world.settle();
    for side in [None, Some(Team::Radiant), Some(Team::Dire)] {
        let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
        let shot = view.projectiles[0];
        assert_eq!(shot.model, Some(ProjectileModel::RangedCreep), "{side:?}");
        assert_eq!(shot.team, Team::Radiant, "{side:?}");
    }
    let view = world.view(Team::Dire);
    assert!(
        view.unit(wire_id(archer)).is_none(),
        "the Dire side lost sight of the archer"
    );
    assert_eq!(
        view.projectiles[0].source, None,
        "so its missile shows how it looks but not who let it go"
    );
}

#[test]
fn a_missile_is_seen_from_the_tick_it_is_thrown() {
    let mut world = World::new();
    world.spawn_unit(&RANGED_CREEP, Team::Radiant, Vec2::from_ints(5000, 5000));
    world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    let missile = (0..40)
        .find_map(|_| {
            world.step();
            world
                .entities
                .iter()
                .find(|e| world.projectile.get(*e).is_some())
        })
        .expect("the archer threw something");
    assert!(
        world
            .visibility
            .get(missile)
            .is_some_and(|s| s.by(Team::Radiant)),
        "its own side has it"
    );
}

#[test]
fn hero_death_leaves_3s_ground_vision_linger() {
    let mut world = World::new();
    let at = Vec2::from_ints(8000, 8000);
    let victim = seat_hero(&mut world, 0, Team::Radiant, at);
    let killer = seat_hero(&mut world, 1, Team::Dire, at + Vec2::from_ints(300, 0));
    world.settle();
    world.push_hit(
        Some(killer),
        victim,
        100_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    world.step();
    assert!(!world.alive(victim), "the hero fell");
    assert!(
        world.can_see_point(Team::Radiant, at + Vec2::from_ints(300, 0)),
        "death leaves lingering ground vision around the corpse"
    );
    // Still visible just before 3.0s (90 ticks) elapse.
    run(&mut world, rules::HERO_DEATH_VISION_TICKS - 2);
    assert!(
        world.can_see_point(Team::Radiant, at + Vec2::from_ints(300, 0)),
        "death vision lingers for the full 3.0s window"
    );
    // Expires after 3.0s.
    run(&mut world, 3);
    assert!(
        !world.can_see_point(Team::Radiant, at + Vec2::from_ints(300, 0)),
        "death vision expires after 3.0s"
    );
}

/// A Dire archer that cannot walk and swings once every five seconds,
/// reaching far enough to strike down a cliff.
const CLIFF_ARCHER: bota_core::UnitDef = bota_core::UnitDef {
    max_hp: 8_000,
    attack_range: 700,
    attack_time: 5_000,
    move_speed: 0,
    ..RANGED_CREEP
};

#[test]
fn warm_vision_matches_fresh_sight_when_a_viewer_moves_uphill_or_gains_flying_vision() {
    let mut world = World::new();
    world.sight_scratch.verify_fresh_trace();
    let (low, _, high) = nearby_elevations(&world.ground);
    let target = world.spawn_unit(&POST, Team::Dire, high);
    let viewer = world.spawn_unit(&POST, Team::Radiant, low);
    world.settle();
    assert!(!world.sees_now(Team::Radiant, target));

    world.moved(viewer, low, high);
    world.refresh_sight();
    assert!(world.sees_now(Team::Radiant, target));
    let hits = world.sight_scratch.cached_line_hits();
    world.refresh_sight();
    assert!(world.sees_now(Team::Radiant, target));
    assert!(world.sight_scratch.cached_line_hits() > hits);

    world.moved(viewer, high, low);
    world.refresh_sight();
    assert!(!world.sees_now(Team::Radiant, target));
    world.stats.get_mut(viewer).unwrap().flying_vision = true;
    world.refresh_sight();
    assert!(world.sees_now(Team::Radiant, target));
    world.stats.get_mut(viewer).unwrap().flying_vision = false;
    world.refresh_sight();
    assert!(!world.sees_now(Team::Radiant, target));
}

#[test]
fn a_strike_from_high_ground_shows_the_striker_to_the_side_struck_for_two_seconds() {
    let mut world = World::new();
    let (low, _, high) = nearby_elevations(&world.ground);
    let archer = world.spawn_unit(&CLIFF_ARCHER, Team::Dire, high);
    let mark = world.spawn_unit(&UPHILL_TEST_TARGET, Team::Radiant, low);
    world.settle();
    world.fill_pools(mark);
    let shown = |world: &World| {
        let listed = world
            .view(Team::Radiant)
            .units
            .iter()
            .any(|unit| unit.id == wire_id(archer));
        assert_eq!(
            listed,
            world.can_see(Team::Radiant, archer),
            "the view tells exactly what the side sees"
        );
        listed
    };
    assert!(!shown(&world), "from below, high ground is fog");
    let struck = (0..60)
        .find(|_| {
            world.step();
            world.exposure.get(archer).is_some()
        })
        .map(|_| world.tick)
        .expect("the archer strikes within two seconds");
    assert!(
        shown(&world),
        "the strike exposes the attacker on the same tick it launches"
    );
    for _ in 1..rules::STRIKE_REVEAL_TICKS {
        world.step();
        assert!(
            shown(&world),
            "tick {}: still shown {} ticks after the strike",
            world.tick,
            world.tick - struck
        );
    }
    world.step();
    assert!(!shown(&world), "and gone after two seconds");
    assert!(
        world.can_see(Team::Dire, mark),
        "the striker's own sight is its own business"
    );
}

#[test]
fn the_dire_mid_tier_two_tower_does_not_see_into_the_camp_behind_its_trees() {
    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    // By day, when the tower sees furthest.
    world.tick = world.schedule().horn;
    world.settle();
    let tower = map
        .dire_towers
        .iter()
        .find(|(lane, tier, _)| *lane == rules::LANE_MID && *tier == 2)
        .map(|(_, _, at)| *at)
        .expect("Dire has a mid tier-two tower");
    // neutralcamp_evil_5, in the woods north-west of the tower.
    let camp = CAMPS
        .iter()
        .position(|camp| camp.pos == Vec2::from_ints(10280, 11796))
        .expect("the camp is on the map");
    let home = CAMPS[camp].pos;
    let reach = rules::units(rules::TOWER_DAY_VISION);
    assert!(
        tower.within(home, reach),
        "the camp lies inside the tower's sight radius"
    );
    // Where its neutrals stand and idle: within two hundred of its spot.
    let inner = rules::units(200);
    for dy in (-200..=200).step_by(25) {
        for dx in (-200..=200).step_by(25) {
            let at = home + Vec2::from_ints(dx, dy);
            if at.within(home, inner) {
                assert!(
                    !world.can_see_point(Team::Dire, at),
                    "Dire sees {at:?} in the camp through the trees"
                );
            }
        }
    }
    // As far off down the open lane, the tower sees plainly.
    let lane = tower + Vec2::from_ints(-1211, -897);
    assert!(tower.within(lane, reach));
    assert!(
        world.can_see_point(Team::Dire, lane),
        "the open lane is in sight"
    );
}

/// A row of nine trees two cells apart on open low ground far off the demo
/// lane, the spacing most of the Dota forest stands at.
const TREE_ROW: [(i16, i16); 9] = {
    let mut row = [(0, 0); 9];
    let mut i = 0;
    while i < row.len() {
        row[i] = (2048 + 128 * i as i16, 2048);
        i += 1;
    }
    row
};

/// The demo map's ground with nothing but [`TREE_ROW`] for a forest.
fn row_terrain() -> &'static crate::game::MapTerrain {
    static ROW: std::sync::OnceLock<crate::game::MapTerrain> = std::sync::OnceLock::new();
    ROW.get_or_init(|| crate::game::MapTerrain {
        trees: TREE_ROW.into(),
        ..crate::game::demo_terrain().clone()
    })
}

/// A world on the demo map and [`row_terrain`] with a Radiant hero a quelling blade in hand
/// south of the row's middle tree, and that tree.
pub(crate) fn a_hero_below_the_row() -> (World, crate::game::Entity, Vec2) {
    let mut world = World::on_terrain(&MAPS[1], row_terrain());
    let middle = Vec2::from_ints(2560, 2048);
    let hero = seated_hero(
        &mut world,
        middle + Vec2::from_ints(0, -320),
        HeroId::SHADOW_FIEND,
    );
    hand_item(&mut world, hero, ItemId::QUELLING_BLADE, 0);
    world.settle();
    (world, hero, middle)
}

/// A Dire post that never walks.
const POST: bota_core::UnitDef = bota_core::UnitDef {
    move_speed: 0,
    ..MELEE_CREEP
};

#[test]
fn a_row_of_trees_two_cells_apart_is_a_closed_wall_to_sight() {
    let (mut world, hero, middle) = a_hero_below_the_row();
    let stand = world.transform.get(hero).expect("hero").pos;
    // Aimed across the row between two trunks, where single-cell trees
    // left a gap.
    let across = world.spawn_unit(&POST, Team::Dire, middle + Vec2::from_ints(192, 320));
    // The same distance along the row's own side, in the open.
    let beside = world.spawn_unit(&POST, Team::Dire, stand + Vec2::from_ints(-640, 0));
    world.settle();
    assert!(world.can_see(Team::Radiant, beside), "open ground is seen");
    assert!(
        !world.can_see(Team::Radiant, across),
        "the row shuts sight between its trunks"
    );
}

#[test]
fn a_felled_tree_opens_a_gap_in_the_row_and_its_regrowth_shuts_it() {
    let (mut world, hero, middle) = a_hero_below_the_row();
    world.sight_scratch.verify_fresh_trace();
    let behind = world.spawn_unit(&POST, Team::Dire, middle + Vec2::from_ints(0, 320));
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, behind),
        "the tree stands between"
    );
    assert!(
        world.use_item(hero, 0, Target::Pos(middle), &mut Vec::new()),
        "the blade reaches the tree"
    );
    world.step();
    assert!(
        world.can_see(Team::Radiant, behind),
        "with the tree down, the gap shows what stands behind it"
    );
    run(
        &mut world,
        rules::TREE_REGROW_TICKS + rules::TICKS_PER_SECOND,
    );
    assert_eq!(world.trees.felled().count(), 0, "the tree grew back");
    assert!(!world.can_see(Team::Radiant, behind), "and shuts the gap");
}

#[test]
fn the_client_pictures_the_servers_sight_cell_for_cell() {
    use bota_client_core::{AckPolicy, ClientSession, MatchStatic, SessionOptions, SightGround};
    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    // The forest changed: the trees round the camp beside the Dire mid
    // tier-two tower down, and one put up in the open by the tower.
    let camp = Vec2::from_ints(10280, 11796);
    for (index, at) in crate::game::tree_positions(map, crate::game::terrain_of(map))
        .into_iter()
        .enumerate()
    {
        if at.within(camp, rules::units(500)) {
            world
                .trees
                .fell(crate::game::Tree::Rooted(index), world.tick);
        }
    }
    let tower = Vec2::from_ints(11712, 11328);
    world
        .trees
        .plant(tower + Vec2::from_ints(-400, 0), world.tick + 100);
    world.lay_sight_block();
    let home = Vec2::from_ints(1500, 1500);
    seated_hero(&mut world, home, HeroId::SHADOW_FIEND);
    world.settle();
    let config = super::support::config_on(MapId(0));
    let mut session = ClientSession::spectator(
        MatchStatic::new(&config.info()).expect("a match"),
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    );
    session
        .ingest_snapshot(world.view(Team::Dire), &mut ())
        .expect("a snapshot");
    let view = session.current().expect("a snapshot came");
    let ground = SightGround::lay(session.statics(), Some(view)).expect("the sight grid");
    assert!(ground.fits(view));
    let n = rules::GRID_CELLS;
    let mut lit = vec![false; n * n];
    ground.lit(view, Team::Dire, &mut lit);
    let reach = rules::TOWER_DAY_VISION / rules::GRID_CELL_SIZE + 1;
    let (tx, ty) = CellGrid::cell_of(tower).expect("on the map");
    let mut differ = Vec::new();
    let mut seen = 0;
    for cy in ty - reach as usize..=ty + reach as usize {
        for cx in tx - reach as usize..=tx + reach as usize {
            let server = world.can_see_point(Team::Dire, CellGrid::cell_center((cx, cy)));
            seen += usize::from(server);
            if server != lit[cy * n + cx] {
                differ.push((cx, cy, server));
            }
        }
    }
    assert!(seen > 1000, "the tower sees a wide field");
    assert!(differ.is_empty(), "the client differs at {differ:?}");
}

#[test]
fn a_dire_grant_lights_only_dires_cells_as_the_server_sees_them() {
    use crate::game::Modifier;
    use bota_client_core::{MatchStatic, SightGround};
    use bota_core::{ModifierKind, WATCHER, WATCHER_DAY_VISION, WATCHER_NIGHT_VISION};

    let mut world = World::on_map(map_of(MapId(0)));
    let buildings: Vec<_> = world.entities.iter().collect();
    for building in buildings {
        world.despawn(building);
    }
    let at = bota_core::DOTA_WATCHERS[4];
    let watcher = world.spawn_unit(&WATCHER, Team::Neutral, at);
    world.put_modifier(
        watcher,
        Modifier::new(
            ModifierKind::VisionGrant {
                side: Team::Dire,
                day: WATCHER_DAY_VISION,
                night: WATCHER_NIGHT_VISION,
            },
            None,
            None,
            None,
        ),
    );
    world.settle();
    // 2f459989 split map/rules; the client must enable the same build-6997 base fields.
    let config = super::support::config_on(MapId(0));
    let statics = MatchStatic::new(&config.info()).expect("the match");
    for side in [Team::Dire, Team::Radiant] {
        let view = world.view(side);
        let ground = SightGround::lay(&statics, Some(&view)).expect("the sight grid");
        let n = rules::GRID_CELLS;
        let mut lit = vec![false; n * n];
        ground.lit(&view, side, &mut lit);
        for (index, &client) in lit.iter().enumerate() {
            let point = CellGrid::cell_center((index % n, index / n));
            assert_eq!(
                client,
                world.can_see_point(side, point),
                "{side:?} at {point:?}"
            );
            assert_eq!(
                client,
                ground.sees(&view, side, point),
                "point and grid agree"
            );
        }
        assert!(
            lit.iter().any(|lit| *lit),
            "each side's base fields provide permanent sight"
        );
        assert_eq!(
            ground.sees(&view, side, at),
            side == Team::Dire,
            "the neutral watcher's grant still belongs only to Dire"
        );
        for field in world
            .active_base_blockers()
            .iter()
            .filter(|field| field.team == side)
        {
            assert!(
                ground.sees(&view, side, field.at),
                "the owning side sees its permanent field"
            );
        }
    }
}

/// Whether a side is told of a unit, and how far its own hero sees, as the
/// side's view of the current tick says.
fn told_and_hero_sight(world: &World, mark: Entity) -> (bool, i32) {
    let view = world.view(Team::Radiant);
    let hero = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero)
        .expect("its own hero is always told");
    let told = view.units.iter().any(|u| u.id == wire_id(mark));
    (told, hero.vision_radius.unwrap().to_int())
}

#[test]
fn a_heros_sight_is_night_vision_through_the_pregame_and_the_night_and_day_vision_by_day() {
    let between = (rules::HERO_DAY_VISION + rules::HERO_NIGHT_VISION) / 2;
    let mut world = World::new();
    world.sight_scratch.verify_fresh_trace();
    hero_at(&mut world, Vec2::from_ints(1000, 1000));
    let mark = world.spawn_unit(
        &MELEE_CREEP,
        Team::Dire,
        Vec2::from_ints(1000 + between, 1000),
    );
    world.settle();
    let mut seen = Vec::new();
    while world.tick < world.schedule().horn + 2 * rules::HALF_DAY_TICKS {
        let (told, sight) = told_and_hero_sight(&world, mark);
        let night = bota_core::time_of_day(world.tick, world.schedule()).night;
        let sees = if night {
            rules::HERO_NIGHT_VISION
        } else {
            rules::HERO_DAY_VISION
        };
        assert_eq!((told, sight), (!night, sees), "on tick {}", world.tick);
        if seen.last() != Some(&night) {
            seen.push(night);
        }
        world.step();
    }
    assert_eq!(
        seen,
        [true, false, true],
        "the pregame is night, the horn breaks the first day, the night falls five minutes on"
    );
    let dawn = world.schedule().horn + 2 * rules::HALF_DAY_TICKS;
    assert_eq!(world.tick, dawn);
    assert!(
        told_and_hero_sight(&world, mark).0,
        "and the second dawn opens the fog over it again"
    );
}

#[test]
fn a_tier_one_tower_sees_less_far_by_night_than_the_towers_behind_it() {
    let mut world = World::on_map(map_of(MapId(0)));
    world.tick = world.schedule().horn + rules::HALF_DAY_TICKS;
    world.settle();
    let view = world.view_full();
    let sight_of = |tier: u8| {
        let tower = world
            .entities
            .iter()
            .find(|e| world.tier.get(*e).is_some_and(|t| t.0 == tier))
            .expect("every tier stands");
        view.units
            .iter()
            .find(|u| u.id == wire_id(tower))
            .expect("every building is told")
            .vision_radius
            .unwrap()
            .to_int()
    };
    assert_eq!(sight_of(1), 800);
    for tier in 2..=4 {
        assert_eq!(sight_of(tier), 1100, "tier {tier}");
    }
}

/// The view of everything says which sides see each unit, missile and
/// ground item exactly as the sides' own views hold them, through a lane
/// fight in the fog; a side's view never says it.
#[test]
fn the_whole_map_says_which_sides_see_what_as_their_views_hold_it() {
    let config = super::local::mid_config();
    let mut world = World::for_match(&config, config.rng());
    let (mut told, mut unseen) = (0, 0);
    for _ in 0..40 {
        run(&mut world, 60);
        let full = world.view_full();
        let sides = [Team::Radiant, Team::Dire].map(|team| world.view(team));
        for side in &sides {
            assert!(side.units.iter().all(|unit| unit.seen_by.is_none()));
            assert!(side.projectiles.iter().all(|shot| shot.seen_by.is_none()));
            assert!(side.loot.iter().all(|item| item.seen_by.is_none()));
        }
        for (team, side) in [Team::Radiant, Team::Dire].into_iter().zip(&sides) {
            for unit in &full.units {
                let seen = unit.seen_by.expect("the whole map says").by(team);
                assert_eq!(seen, side.units.iter().any(|held| held.id == unit.id));
                told += 1;
                unseen += usize::from(!seen);
            }
            for shot in &full.projectiles {
                let seen = shot.seen_by.expect("the whole map says").by(team);
                assert_eq!(seen, side.projectiles.iter().any(|held| held.id == shot.id));
            }
            for item in &full.loot {
                let seen = item.seen_by.expect("the whole map says").by(team);
                assert_eq!(seen, side.loot.iter().any(|held| held.id == item.id));
            }
        }
    }
    assert!(
        unseen > 0 && unseen < told,
        "the fog hid some units, not all"
    );
}

fn item_use_events(world: &mut World, seat: u8, item: ItemId, target: Target) -> Vec<Event> {
    let order = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot(0),
        target,
    };
    let slot = bota_proto::SlotId(seat);
    assert_eq!(world.validate_order(slot, None, &order), Ok(()));
    let mut events = world.advance_trusted(&[crate::game::Command {
        slot,
        unit: None,
        queue: false,
        seq: 0,
        order,
    }]);
    for _ in 0..90 {
        if events.iter().any(|event| {
            matches!(event.kind(),
            EventKind::ItemUsed { item: used, .. } if used == item)
        }) {
            break;
        }
        events.extend(world.step());
    }
    events
}

fn item_point_told(events: &[Event], viewer: Option<Team>, item: ItemId) -> Option<Vec2> {
    crate::game::perspective::visible_events(events, viewer)
        .iter()
        .find_map(|event| match event {
            EventKind::ItemUsed { item: used, at, .. } if *used == item => Some(*at),
            _ => None,
        })
        .expect("a visible user still tells the item use")
}

fn item_target_told(events: &[Event], viewer: Option<Team>, item: ItemId) -> Option<EntityId> {
    crate::game::perspective::visible_events(events, viewer)
        .iter()
        .find_map(|event| match event {
            EventKind::ItemUsed {
                item: used, target, ..
            } if *used == item => Some(*target),
            _ => None,
        })
        .expect("a visible user still tells the item use")
}

#[test]
fn a_blink_destination_is_told_only_to_sides_that_see_it() {
    for side in [Team::Radiant, Team::Dire] {
        let other = if side == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        for destination_seen in [false, true] {
            let mut world = World::new();
            let landing = Vec2::from_ints(2600, 1000);
            let watch = Vec2::from_ints(if destination_seen { 2100 } else { 1000 }, 1000);
            seat_hero(&mut world, 0, other, watch);
            let blinker = seat_hero(&mut world, 1, side, Vec2::from_ints(1500, 1000));
            hand_item(&mut world, blinker, ItemId::BLINK_DAGGER, 0);
            world.settle();
            assert!(world.sees_now(other, blinker), "the watcher sees the start");
            assert_eq!(world.can_see_point(other, landing), destination_seen);
            let events = item_use_events(&mut world, 1, ItemId::BLINK_DAGGER, Target::Pos(landing));
            assert_eq!(world.pos(blinker), Some(landing), "the real order blinked");
            assert_eq!(world.can_see_point(other, landing), destination_seen);
            for (viewer, expected) in [
                (None, Some(landing)),
                (Some(side), Some(landing)),
                (Some(other), destination_seen.then_some(landing)),
            ] {
                let at = item_point_told(&events, viewer, ItemId::BLINK_DAGGER);
                assert_eq!(
                    at, expected,
                    "viewer {viewer:?}: a fogged destination stays private"
                );
            }
        }
    }
}

#[test]
fn an_item_used_on_a_hidden_unit_does_not_reveal_its_position_on_visible_ground() {
    for side in [Team::Radiant, Team::Dire] {
        let other = if side == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        let (mut world, taker) =
            super::runes::rune_under_hero(&[side, side, other], bota_proto::RuneKind::Invisibility);
        world.step();
        let caster = super::runes::hero(&world, 1);
        let watcher = super::runes::hero(&world, 2);
        let at = world.pos(taker).expect("the rune taker");
        world.transform.get_mut(caster).unwrap().pos = at + Vec2::from_ints(100, 0);
        world.transform.get_mut(watcher).unwrap().pos = at + Vec2::from_ints(300, 0);
        run(&mut world, 90);
        hand_item(&mut world, caster, ItemId::HEALING_SALVE, 1);
        world.health.get_mut(taker).unwrap().hp -= Fixed::from_int(100);
        world.settle();
        assert!(world.sees_now(other, caster));
        assert!(world.can_see_point(other, at), "the ground is visible");
        assert!(!world.sees_now(other, taker), "the unit is invisible");
        let events = item_use_events(
            &mut world,
            1,
            ItemId::HEALING_SALVE,
            Target::Unit(wire_id(taker)),
        );
        assert!(!world.sees_now(other, taker));
        for (viewer, expected) in [
            (None, Some(at)),
            (Some(side), Some(at)),
            (Some(other), None),
        ] {
            let at = item_point_told(&events, viewer, ItemId::HEALING_SALVE);
            assert_eq!(
                at, expected,
                "viewer {viewer:?}: visible ground cannot expose an invisible unit"
            );
            assert_eq!(
                item_target_told(&events, viewer, ItemId::HEALING_SALVE),
                expected.map(|_| wire_id(taker)),
                "the hidden target's id is private too"
            );
        }
    }
}

#[test]
fn a_hero_that_blinks_out_of_sight_is_not_shown_where_it_landed() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let blinker = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1500, 1000));
    hand_item(&mut world, blinker, ItemId::BLINK_DAGGER, 0);
    world.settle();
    assert!(world.view(Team::Radiant).unit(wire_id(blinker)).is_some());
    let from = world.pos(blinker);
    let landing = Vec2::from_ints(2600, 1000);
    let order = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: Target::Pos(landing),
    };
    world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    for _ in 0..30 {
        if world.pos(blinker) != from {
            break;
        }
        world.step();
    }
    assert_eq!(world.pos(blinker), Some(landing), "it blinked");
    assert!(
        world.view(Team::Radiant).unit(wire_id(blinker)).is_none(),
        "the night hides the landing from the side it left on the very tick it lands"
    );
}

/// Razes from Shadow Fiend on high ground, unseen from below, until what
/// the raze struck falls; every event of those ticks.
fn raze_from_the_fog(world: &mut World, fiend: Entity, slot: u8, mark: Entity) -> Vec<Event> {
    assert!(
        !world.can_see(Team::Radiant, fiend),
        "from below, the cliff is fog"
    );
    let mut events = cast(world, slot, Target::None);
    for _ in 0..60 {
        if !world.alive(mark) {
            return events;
        }
        events.extend(world.step());
    }
    panic!("the raze never brought its mark down");
}

/// What a side is told of a blow on a unit and of its fall: the blow's
/// dealer, then the killer.
fn dealers_told(
    events: &[Event],
    team: Team,
    mark: Entity,
) -> (Option<EntityId>, Option<EntityId>) {
    let told = crate::game::perspective::visible_events(events, Some(team));
    let source = told.iter().find_map(|kind| match kind {
        EventKind::Damaged { source, target, .. } if *target == wire_id(mark) => Some(*source),
        _ => None,
    });
    let killer = told.iter().find_map(|kind| match kind {
        EventKind::Died { killer, unit, .. } if *unit == wire_id(mark) => Some(*killer),
        _ => None,
    });
    (
        source.expect("the blow is told"),
        killer.expect("the fall is told"),
    )
}

#[test]
fn a_creep_razed_from_the_fog_never_names_the_fiend_to_its_side() {
    let (mut world, fiend, spot, slot) = fiend_across_a_cliff(false);
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, spot);
    world.settle();
    world.health.insert(creep, health(1));
    let events = raze_from_the_fog(&mut world, fiend, slot, creep);
    assert_eq!(
        dealers_told(&events, Team::Radiant, creep),
        (None, None),
        "a side that does not see the dealer is told nobody dealt it"
    );
    assert_eq!(
        dealers_told(&events, Team::Dire, creep),
        (Some(wire_id(fiend)), Some(wire_id(fiend))),
        "the dealer's own side knows its own"
    );
}

#[test]
fn a_hero_razed_from_the_fog_learns_its_killer_from_the_kill_feed_alone() {
    let (mut world, fiend, spot, slot) = fiend_across_a_cliff(false);
    let hero = seat_hero(&mut world, 1, Team::Radiant, spot);
    world.settle();
    world.health.insert(hero, health(1));
    let events = raze_from_the_fog(&mut world, fiend, slot, hero);
    assert_eq!(
        dealers_told(&events, Team::Radiant, hero),
        (None, Some(wire_id(fiend))),
        "the blow names nobody; the hero's fall is announced with its killer"
    );
}

#[test]
fn a_level_gained_out_of_sight_is_told_to_its_own_side_alone() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let far = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(9000, 9000));
    world.settle();
    let level_ups = |events: &[Event], team| {
        crate::game::perspective::visible_events(events, Some(team))
            .iter()
            .filter(|kind| matches!(kind, EventKind::LevelUp { unit, .. } if *unit == wire_id(far)))
            .count()
    };
    let mut events = Vec::new();
    world.grant_xp(1, rules::XP_THRESHOLDS[1], &mut events);
    assert_eq!(level_ups(&events, Team::Dire), 1, "its own side is told");
    assert_eq!(level_ups(&events, Team::Radiant), 0, "the fog keeps it");
    if let Some(at) = world.transform.get_mut(far) {
        at.pos = Vec2::from_ints(1300, 1000);
    }
    world.settle();
    let mut events = Vec::new();
    world.grant_xp(
        1,
        rules::XP_THRESHOLDS[2] - rules::XP_THRESHOLDS[1],
        &mut events,
    );
    assert_eq!(
        level_ups(&events, Team::Radiant),
        1,
        "a level seen gained is told"
    );
}

/// One of the big map's trees with open ground beside it that no Dire
/// building sees: its index and where it stands.
fn a_tree_out_of_dire_sight(world: &World) -> (u32, Vec2) {
    world
        .trees
        .spots()
        .iter()
        .enumerate()
        .find(|(_, at)| {
            world.clearance.stands_clear(**at + Vec2::from_ints(120, 0))
                && world.clearance.stands_clear(**at + Vec2::from_ints(240, 0))
                && !world.can_see_point(Team::Dire, **at + Vec2::from_ints(240, 0))
        })
        .map(|(index, at)| (index as u32, *at))
        .expect("some tree stands in the fog")
}

/// Seat 0 uses the item in its first slot on a spot, and the world runs
/// until the forest has changed.
fn use_on_the_forest(world: &mut World, at: Vec2) -> Vec<Event> {
    let before = (world.trees.felled().count(), world.trees.planted().len());
    let order = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: Target::Pos(at),
    };
    let mut events = seat_order(world, order);
    for _ in 0..60 {
        if (world.trees.felled().count(), world.trees.planted().len()) != before {
            return events;
        }
        events = world.step();
    }
    panic!("the item took the forest");
}

/// The tree events of a tick a side is told: where each tree fell, by
/// whom, and where each grew back.
fn trees_told(events: &[Event], team: Team) -> (Vec<(Vec2, Option<EntityId>)>, Vec<Vec2>) {
    let (mut felled, mut grown) = (Vec::new(), Vec::new());
    for event in events.iter().filter(|event| event.visible_to().tells(team)) {
        match event.kind() {
            EventKind::TreeFelled { at, by } => {
                felled.push((at, by.filter(|_| event.source_told_to().tells(team))));
            }
            EventKind::TreeGrew { at } => grown.push(at),
            _ => {}
        }
    }
    (felled, grown)
}

/// Puts a unit somewhere else and works sight out afresh.
fn put(world: &mut World, unit: Entity, at: Vec2) {
    if let Some(transform) = world.transform.get_mut(unit) {
        transform.pos = at;
    }
    world.settle();
}

/// A Tango eats its tree: the tree is consumed (Liquipedia *Tango*,
/// Devour: "Consumes a tree"), told as it falls to the side that sees it,
/// and grows back after Dota's three minutes, though not while a unit stands
/// within 150 of its spot (Liquipedia *Trees*, Respawn Time), told as it
/// grows to who sees it. A side that sees neither keeps the forest as it last
/// saw it until it looks (since 2014 Dota shows no tree falling or growing in
/// the fog).
#[test]
fn a_tango_eats_its_tree_which_grows_back_in_three_minutes_once_nobody_stands_by() {
    let mut world = World::on_map(map_of(MapId(0)));
    let (index, tree) = a_tree_out_of_dire_sight(&world);
    let eater = seat_hero(&mut world, 0, Team::Radiant, tree + Vec2::from_ints(120, 0));
    let looker = seat_hero(&mut world, 1, Team::Dire, map_of(MapId(0)).fountains[1]);
    hand_item(&mut world, eater, ItemId::TANGO, 3);
    world.settle();
    let felled = |world: &World, side: Option<Team>| {
        let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
        view.felled_trees.contains(&index)
    };
    let events = use_on_the_forest(&mut world, tree);
    let eaten_at = world.tick;
    assert!(felled(&world, None), "the tree is down");
    let by = Some(wire_id(eater));
    assert_eq!(
        trees_told(&events, Team::Radiant),
        (vec![(tree, by)], vec![]),
        "the eater's side sees it fall"
    );
    assert_eq!(
        trees_told(&events, Team::Dire),
        (vec![], vec![]),
        "the other side is told nothing"
    );
    assert!(
        felled(&world, Some(Team::Radiant)),
        "the eater's side has it down"
    );
    assert!(
        !felled(&world, Some(Team::Dire)),
        "the other side still has it standing"
    );
    put(&mut world, looker, tree + Vec2::from_ints(240, 0));
    assert!(felled(&world, Some(Team::Dire)), "until it looks");
    put(&mut world, looker, map_of(MapId(0)).fountains[1]);
    let aside = tree + Vec2::from_ints(rules::TREE_REGROW_CLEAR + 40, 0);
    put(&mut world, eater, aside);
    // Dota's three minutes (±1s respawn jitter), not whatever the rules hold.
    world.tick = eaten_at + 3 * 60 * rules::TICKS_PER_SECOND - rules::TICKS_PER_SECOND - 3;
    for _ in 0..2 {
        let events = world.step();
        assert!(
            felled(&world, None),
            "with nobody by it, it is still down before the three-minute jitter window"
        );
        assert_eq!(trees_told(&events, Team::Radiant), (vec![], vec![]));
    }
    world.tick = eaten_at + 3 * 60 * rules::TICKS_PER_SECOND + rules::TICKS_PER_SECOND;
    put(&mut world, eater, tree + Vec2::from_ints(120, 0));
    for _ in 0..3 {
        let events = world.step();
        assert!(
            felled(&world, None),
            "the eater stands by it: it does not grow under him"
        );
        assert_eq!(trees_told(&events, Team::Radiant), (vec![], vec![]));
    }
    put(
        &mut world,
        eater,
        tree + Vec2::from_ints(rules::TREE_REGROW_CLEAR + 40, 0),
    );
    let events = world.step();
    assert!(!felled(&world, None), "with nobody by it, it grew back");
    assert_eq!(
        trees_told(&events, Team::Radiant),
        (vec![], vec![tree]),
        "where the eater sees it"
    );
    assert_eq!(trees_told(&events, Team::Dire), (vec![], vec![]));
    assert!(!felled(&world, Some(Team::Radiant)), "and has it standing");
    assert!(
        felled(&world, Some(Team::Dire)),
        "the other side, gone, still has it down"
    );
}

#[test]
fn a_tree_planted_in_the_fog_shows_only_once_the_other_side_looks() {
    let mut world = World::on_map(map_of(MapId(0)));
    let (_, tree) = a_tree_out_of_dire_sight(&world);
    let planter = seat_hero(&mut world, 0, Team::Radiant, tree + Vec2::from_ints(120, 0));
    let looker = seat_hero(&mut world, 1, Team::Dire, map_of(MapId(0)).fountains[1]);
    hand_item(&mut world, planter, ItemId::IRON_BRANCH, 1);
    world.settle();
    let spot = tree + Vec2::from_ints(240, 0);
    let planted = |world: &World, side: Option<Team>| {
        let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
        view.planted_trees.contains(&spot)
    };
    use_on_the_forest(&mut world, spot);
    assert!(planted(&world, None), "a tree stands");
    assert!(planted(&world, Some(Team::Radiant)));
    assert!(!planted(&world, Some(Team::Dire)), "nobody of Dire saw it");
    put(&mut world, looker, spot + Vec2::from_ints(120, 0));
    assert!(planted(&world, Some(Team::Dire)), "until one looks");
    put(&mut world, looker, map_of(MapId(0)).fountains[1]);
    run(&mut world, planted_tree_ticks() + 1);
    assert!(!planted(&world, None), "it went in its time");
    assert!(
        !planted(&world, Some(Team::Radiant)),
        "where the planter saw"
    );
    assert!(
        planted(&world, Some(Team::Dire)),
        "while the other side, gone, still has it standing"
    );
}

#[test]
fn the_scoreboard_shows_an_enemy_hero_as_it_was_last_seen() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    world.settle();
    let scored = |world: &World, side: Option<Team>| {
        let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
        let player = view
            .player(bota_proto::SlotId(1))
            .expect("every seat is scored");
        let score = player.creep_score.map(|score| score.last_hits);
        (player.level, player.xp, player.seen_at, score)
    };
    world.seats[1].last_hits = 4;
    world.grant_xp(1, rules::XP_THRESHOLDS[1], &mut Vec::new());
    world.step();
    let seen_on = world.tick;
    let seen = (2, rules::XP_THRESHOLDS[1]);
    assert_eq!(
        scored(&world, Some(Team::Radiant)),
        (seen.0, 0, Some(seen_on), None),
        "seen now, with its experience and creep score withheld"
    );
    put(&mut world, enemy, Vec2::from_ints(9000, 9000));
    world.grant_xp(1, rules::XP_THRESHOLDS[3], &mut Vec::new());
    world.step();
    assert_eq!(
        scored(&world, Some(Team::Radiant)),
        (seen.0, 0, Some(seen_on), None),
        "out of sight, the level as of the tick last seen and experience withheld"
    );
    let now = (4, rules::XP_THRESHOLDS[1] + rules::XP_THRESHOLDS[3]);
    let tick = Some(world.tick);
    assert_eq!(
        scored(&world, Some(Team::Dire)),
        (now.0, now.1, tick, Some(4)),
        "its own side"
    );
    assert_eq!(
        scored(&world, None),
        (now.0, now.1, tick, Some(4)),
        "a view of everything"
    );
    put(&mut world, enemy, Vec2::from_ints(1300, 1000));
    assert_eq!(
        scored(&world, Some(Team::Radiant)),
        (now.0, 0, tick, None),
        "seen again, level updated while experience stays withheld"
    );
}

#[test]
fn a_hero_never_seen_is_scored_as_a_match_starts_it_and_says_so() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(9000, 9000));
    world.settle();
    world.grant_xp(1, rules::XP_THRESHOLDS[2], &mut Vec::new());
    world.step();
    let player = world
        .view(Team::Radiant)
        .player(bota_proto::SlotId(1))
        .cloned()
        .expect("scored");
    assert_eq!(
        (player.level, player.xp, player.seen_at),
        (1, 0, None),
        "never seen: no tick to be as of"
    );
}

/// An enemy hero's item cooldowns are its side's to know (Dota 2016-03-25: "Fixed being able to
/// see enemy item cooldowns in the item tooltips"; Liquipedia, Items: the other side's Ctrl+Alt
/// ping says only that an item "could be on cooldown"): of an Infused Raindrops just spent on a
/// block, its own side and a view of everything see the wait, the other side none, though it
/// sees the item and its charges.
#[test]
fn an_enemy_heros_item_cooldowns_stay_with_its_side() {
    let mut world = World::new();
    let ours = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    hand_item(&mut world, enemy, ItemId::INFUSED_RAINDROP, 6);
    world.step();
    world.push_hit(
        Some(ours),
        enemy,
        300,
        bota_proto::DamageKind::Magical,
        None,
    );
    world.step();
    let raindrop = |side: Option<Team>| {
        shown(&world, side, enemy).items[0].map(|item| (item.cooldown_left > 0, item.charges))
    };
    assert_eq!(
        raindrop(Some(Team::Dire)),
        Some((true, Some(5))),
        "its own side"
    );
    assert_eq!(
        raindrop(None),
        Some((true, Some(5))),
        "a view of everything"
    );
    assert_eq!(
        raindrop(Some(Team::Radiant)),
        Some((false, Some(5))),
        "the other side sees the item and its charges, not its wait"
    );
}

#[test]
fn an_enemy_hero_in_sight_keeps_its_unspent_points_and_its_sale_marks_to_itself() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    world.grant_xp(1, rules::XP_THRESHOLDS[1], &mut Vec::new());
    if let Some(bag) = world.inventory.get_mut(enemy) {
        bag.slots[0] = Some(crate::game::ItemStack {
            for_sale: true,
            ..fresh_stack(ItemId::IRON_BRANCH, 0)
        });
    }
    world.step();
    let plans = |side: Option<Team>| {
        let unit = shown(&world, side, enemy);
        let points = unit
            .abilities
            .iter()
            .find_map(|ability| ability.learnable.filter(|p| *p));
        let sale = unit
            .items
            .iter()
            .flatten()
            .find_map(|item| item.selling.filter(|s| *s));
        let withheld = unit
            .abilities
            .iter()
            .all(|ability| ability.learnable.is_none())
            && unit
                .items
                .iter()
                .flatten()
                .all(|item| item.selling.is_none());
        (points, sale, withheld)
    };
    assert_eq!(
        plans(Some(Team::Dire)),
        (Some(true), Some(true), false),
        "its own side knows"
    );
    assert_eq!(
        plans(None),
        (Some(true), Some(true), false),
        "and a view of everything"
    );
    assert_eq!(
        plans(Some(Team::Radiant)),
        (None, None, true),
        "the other side sees its abilities and items, and is told nothing of its plans for them"
    );
}

#[test]
fn a_hero_that_blinks_into_sight_is_shown_and_may_be_named_on_that_view() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let blinker = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(2600, 1000));
    hand_item(&mut world, blinker, ItemId::BLINK_DAGGER, 0);
    world.settle();
    assert!(world.view(Team::Radiant).unit(wire_id(blinker)).is_none());
    let from = world.pos(blinker);
    let landing = Vec2::from_ints(1500, 1000);
    let order = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: Target::Pos(landing),
    };
    world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    for _ in 0..30 {
        if world.pos(blinker) != from {
            break;
        }
        world.step();
    }
    assert_eq!(world.pos(blinker), Some(landing), "it blinked");
    assert!(
        world.view(Team::Radiant).unit(wire_id(blinker)).is_some(),
        "the view of the tick it lands shows it where it landed"
    );
    let attack = bota_proto::Order::Attack {
        target: Target::Unit(wire_id(blinker)),
    };
    assert_eq!(
        world.validate_order(bota_proto::SlotId(0), None, &attack),
        Ok(()),
        "and an order given on that view may name it"
    );
}

#[test]
fn a_missile_let_go_where_a_side_has_sight_is_shown_on_that_very_tick() {
    let mut world = World::new();
    hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5100, 5000));
    let archer = world.spawn_unit(&RANGED_CREEP, Team::Dire, Vec2::from_ints(5500, 5000));
    world.settle();
    world.fill_pools(archer);
    let missile = (0..90)
        .find_map(|_| {
            world.step();
            world.entities.iter().find(|entity| {
                world.projectile.get(*entity).is_some()
                    && world.team.get(*entity) == Some(&Team::Dire)
            })
        })
        .expect("the archer lets a missile go");
    assert!(
        world
            .view(Team::Radiant)
            .projectiles
            .iter()
            .any(|shown| shown.id == wire_id(missile)),
        "the side whose sight it flies in is shown it as it is let go"
    );
}

/// What Radiant is told of who brought one of its buildings down, a Dire
/// unit standing out of its sight by Dire's fountain.
fn killer_told_of_a_fall(kind: UnitKind, killer_is_hero: bool) -> Option<EntityId> {
    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    let far = map.fountains[1];
    let killer = if killer_is_hero {
        seat_hero(&mut world, 1, Team::Dire, far)
    } else {
        world.spawn_unit(&MELEE_CREEP, Team::Dire, far)
    };
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, killer),
        "the killer is out of sight"
    );
    let building = world
        .entities
        .iter()
        .find(|e| world.kind.get(*e) == Some(&kind) && world.team.get(*e) == Some(&Team::Radiant))
        .expect("Radiant has one");
    let mut events = Vec::new();
    world.bury(vec![(building, Some(killer))], &mut events);
    crate::game::perspective::visible_events(&events, Some(Team::Radiant))
        .iter()
        .find_map(|told| match told {
            EventKind::Died { unit, killer, .. } if *unit == wire_id(building) => Some(*killer),
            _ => None,
        })
        .expect("a building's fall is told to both sides")
}

#[test]
fn the_feed_names_the_hero_that_razed_a_barracks_or_a_tower_and_no_other_killer() {
    assert!(
        killer_told_of_a_fall(UnitKind::Barracks, true).is_some(),
        "\"Barracks has been destroyed by\" a player"
    );
    assert!(
        killer_told_of_a_fall(UnitKind::Tower, true).is_some(),
        "\"destroyed a tower\""
    );
    assert_eq!(
        killer_told_of_a_fall(UnitKind::Tower, false),
        None,
        "\"a tower was destroyed by The Dire\": a creep is not named"
    );
}

/// Every kind of unit there is stands in one world and has its sight worked out, by day and by
/// night: none sees farther than the farthest sight a client works within
/// (`bota_core::MAX_VISION`, which the sight pass asserts for every unit). The kinds that stand
/// on their own are listed by hand (`bota_core::FIXED_UNIT_DEFS`): a new one left off it is
/// caught by the sight pass's assertion in whatever test first stands it, not here.
#[test]
fn every_kind_of_unit_sees_within_the_farthest_sight_there_is() {
    use bota_core::{FIXED_UNIT_DEFS, HEROES, ITEMS, MAX_VISION, NEUTRALS, UnitDef, UseSpec};
    let wards = ITEMS
        .iter()
        .flat_map(|item| match item.effect {
            UseSpec::Ward { units, .. } => units,
            _ => &[],
        })
        .map(|ward| ward.unit());
    let every: Vec<&'static UnitDef> = FIXED_UNIT_DEFS
        .into_iter()
        .chain(HEROES.iter().map(|hero| hero.unit))
        .chain(NEUTRALS.iter().map(|neutral| &neutral.def))
        .chain(wards)
        .collect();
    for def in &every {
        assert!(def.day_vision.max(def.night_vision) <= MAX_VISION);
    }
    let (mut world, _) = match_hero();
    let spot = an_empty_spot(&world);
    for def in &every {
        world.spawn_unit(def, Team::Radiant, spot);
    }
    world.settle();
    // Then the other half of the day.
    let first = world.time_of_day().night;
    let turned = (0..rules::TICKS_PER_SECOND * 60 * 20).find(|_| {
        world.step();
        world.time_of_day().night != first
    });
    assert!(turned.is_some(), "the day turns");
    world.settle();
}

/// A walkable cell crossed by a sloping installed pit edge: its center is on the
/// requested side and a nearby viewer is on the other, without a terrain-height change.
pub(crate) fn pit_boundary_pair(
    world: &World,
    zone: &bota_core::PitZone,
    target_inside: bool,
) -> (Vec2, Vec2, (usize, usize)) {
    let corners: Vec<_> = zone
        .corners
        .iter()
        .filter_map(|p| CellGrid::cell_of(*p))
        .collect();
    let low_x = corners
        .iter()
        .map(|p| p.0)
        .min()
        .expect("pit")
        .saturating_sub(1);
    let high_x = (corners.iter().map(|p| p.0).max().expect("pit") + 1).min(rules::GRID_CELLS - 1);
    let low_y = corners
        .iter()
        .map(|p| p.1)
        .min()
        .expect("pit")
        .saturating_sub(1);
    let high_y = (corners.iter().map(|p| p.1).max().expect("pit") + 1).min(rules::GRID_CELLS - 1);
    let half = rules::GRID_CELL_SIZE / 2 - 1;
    for y in low_y..=high_y {
        for x in low_x..=high_x {
            let at = CellGrid::cell_center((x, y));
            if zone.contains(at) != target_inside || !world.clearance.stands_clear(at) {
                continue;
            }
            for (dx, dy) in [(-half, -half), (-half, half), (half, -half), (half, half)] {
                let from = at + Vec2::from_ints(dx, dy);
                if zone.contains(from) != target_inside && world.clearance.stands_clear(from) {
                    return (from, at, (x, y));
                }
            }
        }
    }
    panic!("installed pit has no walkable same-cell boundary pair for inside={target_inside}");
}

#[test]
fn pit_client_fog_matches_server_point_and_grid_sight_across_each_boundary_in_both_directions() {
    use bota_client_core::{AckPolicy, ClientSession, MatchStatic, SessionOptions, SightGround};
    let map = map_of(MapId(0));
    let cfg = super::support::config_on(MapId(0));
    let statics = MatchStatic::new(&cfg.info()).expect("real full-map metadata");
    for zone in map.boss_zones {
        for target_inside in [false, true] {
            let mut world = World::on_map(map);
            let others: Vec<_> = world.entities.iter().collect();
            for unit in others {
                world.despawn(unit);
            }
            let (from, at, cell) = pit_boundary_pair(&world, zone, target_inside);
            assert_eq!(CellGrid::cell_of(from), Some(cell));
            assert_eq!(world.ground.tier(from), world.ground.tier(at));
            let hero = seated_hero(&mut world, from, HeroId::SHADOW_FIEND);
            world.settle();
            assert!(!world.can_see_point(Team::Radiant, at));
            assert!(world.can_see_point(Team::Radiant, from));
            let mut session = ClientSession::spectator(
                std::sync::Arc::clone(&statics),
                SessionOptions {
                    ack: AckPolicy::Never,
                    ..SessionOptions::default()
                },
            );
            session
                .ingest_snapshot(world.view(Team::Radiant), &mut ())
                .expect("server snapshot");
            let view = session.current().expect("snapshot");
            let ground = SightGround::lay(session.statics(), Some(view)).expect("client sight");
            assert!(
                !ground.sees(view, Team::Radiant, at),
                "client point query must respect the pit edge"
            );
            let mut lit = vec![false; rules::GRID_CELLS * rules::GRID_CELLS];
            ground.lit(view, Team::Radiant, &mut lit);
            assert!(
                !lit[cell.1 * rules::GRID_CELLS + cell.0],
                "the rendered fog cell stays dark"
            );
            world.transform.get_mut(hero).expect("hero").pos = at;
            world.step();
            assert!(world.can_see_point(Team::Radiant, at));
            session
                .ingest_snapshot(world.view(Team::Radiant), &mut ())
                .expect("next snapshot");
            let view = session.current().expect("snapshot");
            assert!(ground.sees(view, Team::Radiant, at));
            ground.lit(view, Team::Radiant, &mut lit);
            assert!(lit[cell.1 * rules::GRID_CELLS + cell.0]);
        }
    }
}

/// The end of a match lifts the fog, as Dota's does: on the tick the loser's Ancient falls, each
/// side's view holds what its sight did not reach a tick before, and every point of the map is
/// seen. On the full map (the Ancient falls to a blow) and in solo mid (its tower decides it, and
/// its Ancient is destroyed on that tick).
#[test]
fn the_fall_of_an_ancient_lifts_the_fog_for_both_sides_on_the_full_map_and_in_solo_mid() {
    for (preset, kind) in [
        (bota_proto::RulePreset::Default, UnitKind::Ancient),
        (bota_proto::RulePreset::SoloMid, UnitKind::Tower),
    ] {
        let map = MapId(0);
        let cfg = crate::game::MatchConfig {
            cheats: true,
            map,
            rules: bota_core::rules_for(map, preset),
            ..config()
        };
        let mut world = World::for_match(&cfg, cfg.rng());
        let hidden = world.spawn_unit(&MELEE_CREEP, Team::Dire, map_of(map).fountains[1]);
        run(&mut world, 1);
        let shown = |world: &World| {
            world
                .view(Team::Radiant)
                .units
                .iter()
                .any(|u| u.id == wire_id(hidden))
        };
        let far = map_of(map).fountains[1];
        assert!(
            !shown(&world),
            "{map:?}: the Dire creep is kept from Radiant"
        );
        assert!(!world.can_see_point(Team::Radiant, far), "{map:?}: fog");
        let target = world
            .entities
            .iter()
            .find(|&entity| {
                world.kind.get(entity) == Some(&kind) && world.team.get(entity) == Some(&Team::Dire)
            })
            .expect("a Dire building to fell");
        seat_order(
            &mut world,
            bota_proto::Order::Cheat {
                cheat: bota_proto::Cheat::Destroy {
                    target: Target::Unit(wire_id(target)),
                },
            },
        );
        assert_eq!(world.victor(), Some(Team::Radiant), "{map:?}: decided");
        assert!(
            shown(&world),
            "{map:?}: the end shows Radiant the Dire creep"
        );
        assert!(world.can_see_point(Team::Radiant, far), "{map:?}: no fog");
        assert!(
            world
                .view(Team::Dire)
                .units
                .iter()
                .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero),
            "{map:?}: and Dire the Radiant hero"
        );
    }
}

#[test]
fn enemy_ability_cooldown_and_cheat_mana_cost_rate_stay_with_its_side() {
    let mut world = World::new();
    world.cheats = true;
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    world.settle();
    world.advance_trusted(&[
        crate::game::Command {
            slot: bota_proto::SlotId(1),
            unit: None,
            order: bota_proto::Order::Learn {
                slot: bota_proto::AbilitySlot(0),
            },
            queue: false,
            seq: 0,
        },
        crate::game::Command {
            slot: bota_proto::SlotId(1),
            unit: None,
            order: bota_proto::Order::Cheat {
                cheat: bota_proto::Cheat::ApplyModifier {
                    target: Target::None,
                    spec: bota_proto::ModifierSpec {
                        mana_cost_rate: 5_000,
                        ..bota_proto::ModifierSpec::NOMINAL
                    },
                    ticks: 300,
                },
            },
            queue: false,
            seq: 1,
        },
    ]);
    world.abilities.get_mut(enemy).expect("book").slots[0].cooldown = 90;
    let base_cost = bota_core::ability_mana_cost(bota_proto::AbilityId::RAZE_NEAR, 1);
    assert!(base_cost > 0);
    let own = shown(&world, Some(Team::Dire), enemy);
    let spec = shown(&world, None, enemy);
    let foe = shown(&world, Some(Team::Radiant), enemy);
    for (label, view) in [("own", &own), ("spectator", &spec)] {
        assert_eq!(view.abilities[0].level, Some(1), "{label} level");
        assert_eq!(view.abilities[0].cooldown_left, 90, "{label} cooldown");
        assert_eq!(
            view.abilities[0].mana_cost,
            Some(base_cost / 2),
            "{label} cheated mana cost"
        );
    }
    assert_eq!(
        foe.abilities[0].level, None,
        "enemy ability level is private"
    );
    assert_eq!(
        foe.abilities[0].cooldown_left, 0,
        "enemy ability cooldown_left must be zeroed"
    );
    assert_eq!(
        foe.abilities[0].mana_cost, None,
        "enemy ability mana_cost must not leak hidden cheat mana_cost_rate_bp"
    );
}

#[test]
fn enemy_cast_view_is_withheld_while_action_phase_and_spectator_remain() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let enemy = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    world.settle();
    world.advance_trusted(&[
        crate::game::Command {
            slot: bota_proto::SlotId(1),
            unit: None,
            order: bota_proto::Order::Learn {
                slot: bota_proto::AbilitySlot(0),
            },
            queue: false,
            seq: 0,
        },
        crate::game::Command {
            slot: bota_proto::SlotId(1),
            unit: None,
            order: bota_proto::Order::Cast {
                slot: bota_proto::AbilitySlot(0),
                target: Target::None,
            },
            queue: false,
            seq: 1,
        },
    ]);
    let own = shown(&world, Some(Team::Dire), enemy);
    let spec = shown(&world, None, enemy);
    let foe = shown(&world, Some(Team::Radiant), enemy);
    for (label, view) in [("own", &own), ("spectator", &spec)] {
        let cast = view.cast.expect("cast view preserved");
        assert_eq!(
            cast.ability,
            Some(bota_proto::AbilityId::RAZE_NEAR),
            "{label}"
        );
        assert!(cast.goes_off_in > 0, "{label}");
    }
    assert_eq!(foe.cast, None, "enemy CastView must be cleared");
    assert_ne!(
        foe.statuses.bits & bota_proto::StatusFlags::CASTING,
        0,
        "enemy still observes CASTING status"
    );
    assert!(
        matches!(
            foe.action_phase,
            Some(bota_proto::ActionPhaseView {
                phase: bota_proto::UnitActionPhase::CastPoint,
                ..
            })
        ),
        "enemy still observes ActionPhaseView::CastPoint"
    );
}

#[test]
fn enemy_hero_aggro_target_and_swing_are_withheld_while_ally_and_spectator_preserve_them() {
    let mut world = World::new();
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let dire = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1200, 1000));
    world.settle();
    world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        order: bota_proto::Order::Attack {
            target: Target::Unit(wire_id(radiant)),
        },
        queue: false,
        seq: 0,
    }]);
    let mut swinging = false;
    for _ in 0..30 {
        let own_view = world.view(Team::Dire);
        if own_view
            .aggro
            .iter()
            .any(|entry| entry.unit == wire_id(dire) && entry.swing.is_some())
        {
            swinging = true;
            break;
        }
        world.step();
    }
    assert!(swinging, "Dire hero enters attack windup against Radiant");
    let aggro_for = |viewer: Option<Team>| {
        let view = viewer.map_or_else(|| world.view_full(), |team| world.view(team));
        view.aggro
            .iter()
            .find(|entry| entry.unit == wire_id(dire))
            .copied()
    };
    for (label, viewer) in [("own", Some(Team::Dire)), ("spectator", None)] {
        let entry = aggro_for(viewer).expect("aggro entry preserved");
        assert_eq!(entry.target, Some(wire_id(radiant)), "{label} target");
        let swing = entry.swing.expect("swing preserved");
        assert_eq!(swing.target, wire_id(radiant), "{label} swing target");
        assert!(swing.strike_in > 0, "{label} strike_in");
    }
    assert_eq!(
        aggro_for(Some(Team::Radiant)),
        None,
        "enemy hero AggroView target and swing must be withheld"
    );
    let foe_unit = shown(&world, Some(Team::Radiant), dire);
    assert!(
        matches!(
            foe_unit.action_phase,
            Some(bota_proto::ActionPhaseView {
                phase: bota_proto::UnitActionPhase::AttackWindup,
                ..
            })
        ),
        "enemy still observes ActionPhaseView::AttackWindup"
    );
}

#[test]
fn visible_illusion_updates_seen_at_and_freezes_spawn_inventory_against_fogged_purchases() {
    let mut world = World::new();
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let dire = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1300, 1000));
    hand_item(&mut world, dire, ItemId::IRON_BRANCH, 1);
    world.settle();
    world.step();

    // Move Dire real hero to fog, spawn an illusion of Dire in Radiant's sight.
    put(&mut world, dire, Vec2::from_ints(14000, 14000));
    let illusion =
        super::illusions::stand_in_illusion(&mut world, dire, Vec2::from_ints(1300, 1000));
    world.step();
    let seen_tick = world.tick;
    let player_view = world
        .view(Team::Radiant)
        .player(bota_proto::SlotId(1))
        .cloned()
        .expect("dire player");
    assert_eq!(
        player_view.seen_at,
        Some(seen_tick),
        "visible enemy illusion must refresh PlayerView.seen_at just like the real hero (S2)"
    );

    // Real hero in fog receives a new item (Blink Dagger); the visible lane illusion must NOT leak it.
    hand_item(&mut world, dire, ItemId::BLINK_DAGGER, 1);
    world.step();
    let shown_illusion = shown(&world, Some(Team::Radiant), illusion);
    let shown_items: Vec<ItemId> = shown_illusion
        .items
        .iter()
        .flatten()
        .map(|item| item.id)
        .collect();
    assert_eq!(
        shown_items,
        vec![ItemId::IRON_BRANCH],
        "fogged real-hero item purchase must not leak onto visible illusion (S3)"
    );
    let _ = radiant;
}

#[test]
fn fogged_travel_boots_hides_channel_landing_and_cancellation() {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let dire = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(14000, 14000));
    let fog_creep = world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2::from_ints(12000, 12000),
    );
    hand_item(&mut world, dire, ItemId::TRAVEL_BOOTS, 1);
    world.settle();

    assert!(world.begin_teleport(
        dire,
        Target::Unit(wire_id(fog_creep)),
        bota_core::Scroll {
            min_distance: 70,
            max_distance: 575,
            sight_radius: 200,
        },
        90,
    ));
    assert!(
        world.view(Team::Radiant).teleports.is_empty(),
        "enemy Boots of Travel teleport to fogged creep must not leak in WorldView.teleports (S4)"
    );
    assert_eq!(world.view(Team::Dire).teleports.len(), 1);
    assert_eq!(world.view_full().teleports.len(), 1);

    // Cancel and completion of a fogged Boots of Travel teleport must also withhold
    // EventKind::Teleported from the unseen enemy while delivering it to the caster's
    // side and spectators.
    world.break_teleport(dire);
    let cancel_events = std::mem::take(&mut world.events);
    assert!(
        crate::game::perspective::visible_events(&cancel_events, Some(Team::Radiant))
            .iter()
            .all(|e| !matches!(e, EventKind::Teleported { .. })),
        "fogged BoT cancellation must not leak EventKind::Teleported to enemy"
    );
    assert!(
        crate::game::perspective::visible_events(&cancel_events, Some(Team::Dire))
            .iter()
            .any(|e| matches!(e, EventKind::Teleported { landed: false, .. })),
        "own side receives EventKind::Teleported on BoT cancel"
    );
    assert!(
        crate::game::perspective::visible_events(&cancel_events, None)
            .iter()
            .any(|e| matches!(e, EventKind::Teleported { landed: false, .. })),
        "spectators receive EventKind::Teleported on BoT cancel"
    );

    assert!(world.begin_teleport(
        dire,
        Target::Unit(wire_id(fog_creep)),
        bota_core::Scroll {
            min_distance: 70,
            max_distance: 575,
            sight_radius: 200,
        },
        90,
    ));
    world.teleport_to(dire, usize::from(bota_proto::ItemSlot::TOWN_PORTAL.0));
    let land_events = std::mem::take(&mut world.events);
    assert!(
        crate::game::perspective::visible_events(&land_events, Some(Team::Radiant))
            .iter()
            .all(|e| !matches!(e, EventKind::Teleported { .. })),
        "fogged BoT landing must not leak EventKind::Teleported to enemy"
    );
    assert!(
        crate::game::perspective::visible_events(&land_events, Some(Team::Dire))
            .iter()
            .any(|e| matches!(e, EventKind::Teleported { landed: true, .. })),
        "own side receives EventKind::Teleported on BoT landing"
    );
    assert!(
        crate::game::perspective::visible_events(&land_events, None)
            .iter()
            .any(|e| matches!(e, EventKind::Teleported { landed: true, .. })),
        "spectators receive EventKind::Teleported on BoT landing"
    );
}

#[test]
fn fogged_lotus_pluck_and_hooked_rune_do_not_leak_across_fog() {
    use bota_core::{DOTA_LOTUS_POOLS, PLUCK_TICKS, POOL_MAX_LOTUSES};
    use bota_proto::{EventKind, LotusTier, ObjectiveKind, ObjectiveSet, Pick, RuneKind, SlotId};

    let mut cfg = config_on(MapId(0));
    cfg.rules.runes = bota_proto::RuneSet::ALL;
    cfg.rules.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools);
    cfg.picks = vec![
        Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: bota_proto::HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId(1),
            team: Team::Dire,
            hero: bota_proto::HeroId::SHADOW_FIEND,
        },
    ];
    let mut world = World::for_match(&cfg, cfg.rng());
    let pool = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&bota_proto::UnitKind::LotusPool)
                && world.pos(e) == Some(DOTA_LOTUS_POOLS[0])
        })
        .expect("pool");
    world.pool.get_mut(pool).expect("pool").lotuses = POOL_MAX_LOTUSES;
    world.pool.get_mut(pool).expect("pool").tier = LotusTier::Healing;
    let radiant = world.seats[0].unit.expect("radiant");
    let dire = world.seats[1].unit.expect("dire");

    // Dire first sees the pool full at POOL_MAX_LOTUSES (6), then leaves to fog.
    put(
        &mut world,
        dire,
        DOTA_LOTUS_POOLS[0] + Vec2::from_ints(300, 0),
    );
    world.step();
    assert_eq!(
        world
            .view(Team::Dire)
            .pools
            .iter()
            .find(|p| p.id == wire_id(pool))
            .expect("pool view")
            .lotuses,
        POOL_MAX_LOTUSES
    );

    put(&mut world, radiant, DOTA_LOTUS_POOLS[0]);
    put(&mut world, dire, Vec2::from_ints(14000, 14000));

    let mut dire_saw_pluck = false;
    let mut dire_saw_gathering = false;
    let mut radiant_saw_gathering = false;
    let mut full_saw_gathering = false;
    for _ in 0..(PLUCK_TICKS[0] + 3) {
        let events = world.step();
        if crate::game::perspective::visible_events(&events, Some(Team::Dire))
            .iter()
            .any(|e| matches!(e, EventKind::LotusPlucked { .. }))
        {
            dire_saw_pluck = true;
        }
        if shown(&world, Some(Team::Dire), pool).gathering.is_some() {
            dire_saw_gathering = true;
        }
        if shown(&world, Some(Team::Radiant), pool).gathering.is_some() {
            radiant_saw_gathering = true;
        }
        if shown(&world, None, pool).gathering.is_some() {
            full_saw_gathering = true;
        }
        if world.pool.get(pool).expect("pool").lotuses == POOL_MAX_LOTUSES - 1 {
            break;
        }
    }
    assert!(
        !dire_saw_pluck,
        "LotusPlucked in fog must not be broadcast to unseen enemy team (S5)"
    );
    assert!(
        !dire_saw_gathering,
        "LotusPool UnitView.gathering must be hidden from an enemy without vision of the pool"
    );
    assert!(
        radiant_saw_gathering && full_saw_gathering,
        "gathering side and spectators must still see LotusPool UnitView.gathering"
    );

    // Move Radiant away after plucking 1 lotus in fog (pool now holds 5, Dire thinks 6).
    put(&mut world, radiant, Vec2::from_ints(1000, 1000));
    world.step();
    let dire_pool = world
        .view(Team::Dire)
        .pools
        .into_iter()
        .find(|p| p.id == wire_id(pool))
        .expect("pool view");
    assert_eq!(
        dire_pool.lotuses, POOL_MAX_LOTUSES,
        "unseen enemy Lotus Pool count must remain at last known value until scouted (S5)"
    );

    // Next 3-minute lotus growth tick: pool grows from 5 back to 6 in fog.
    // Dire (without vision of the pool) must NOT receive EventKind::LotusGrown,
    // while spectators DO receive it, and a team with vision of the pool also receives it.
    put(
        &mut world,
        radiant,
        DOTA_LOTUS_POOLS[0] + Vec2::from_ints(300, 0),
    );
    world.settle();
    let three_min = world.schedule().at_minute(3);
    world.tick = three_min - 1 - world.clock_shift.game;
    let growth_events = world.step();
    assert!(
        crate::game::perspective::visible_events(&growth_events, Some(Team::Dire))
            .iter()
            .all(|e| !matches!(e, EventKind::LotusGrown { pool: id, .. } if *id == wire_id(pool))),
        "unseen LotusGrown must not leak fogged pluck to enemy who last saw the pool full"
    );
    assert!(
        crate::game::perspective::visible_events(&growth_events, Some(Team::Radiant))
            .iter()
            .any(|e| matches!(e, EventKind::LotusGrown { pool: id, .. } if *id == wire_id(pool))),
        "team with vision of the pool receives EventKind::LotusGrown"
    );
    assert!(
        crate::game::perspective::visible_events(&growth_events, None)
            .iter()
            .any(|e| matches!(e, EventKind::LotusGrown { pool: id, .. } if *id == wire_id(pool))),
        "spectators receive EventKind::LotusGrown"
    );

    // Radiant plucks once more while Dire gains vision mid-pluck: Dire now sees gathering and updated count.
    put(&mut world, radiant, DOTA_LOTUS_POOLS[0]);
    world.step();
    assert_eq!(shown(&world, Some(Team::Dire), pool).gathering, None);
    put(
        &mut world,
        dire,
        DOTA_LOTUS_POOLS[0] + Vec2::from_ints(500, 0),
    );
    world.step();
    assert!(
        shown(&world, Some(Team::Dire), pool).gathering.is_some(),
        "once Dire gains vision of the Lotus Pool, UnitView.gathering is shown"
    );
    for _ in 0..(PLUCK_TICKS[0] + 3) {
        world.step();
        if world.pool.get(pool).expect("pool").lotuses == POOL_MAX_LOTUSES - 1 {
            break;
        }
    }
    let dire_pool_seen = world
        .view(Team::Dire)
        .pools
        .into_iter()
        .find(|p| p.id == wire_id(pool))
        .expect("pool view");
    assert_eq!(dire_pool_seen.lotuses, POOL_MAX_LOTUSES - 1);

    // S6: Hero walking to a rune stops chasing when the rune moves into fog.
    let rune_spot = world.map.rune_spots[0].at;
    put(&mut world, radiant, rune_spot - Vec2::from_ints(400, 0));
    put(&mut world, dire, Vec2::from_ints(14000, 14000));
    world.put_rune(RuneKind::Haste, 0);
    world.step();
    let rune = world
        .entities
        .iter()
        .find(|&e| world.rune.get(e).is_some())
        .expect("rune");
    assert!(world.take_item(radiant, wire_id(rune)));
    world.step();
    assert!(
        world.handling.get(radiant).is_some(),
        "walking to visible rune"
    );

    // Displace the rune into fog where Radiant cannot see it.
    world.transform.get_mut(rune).expect("rune pos").pos = Vec2::from_ints(13000, 13000);
    world.step();
    assert!(
        world.handling.get(radiant).is_none(),
        "hero must stop homing onto a rune moved into fog (S6)"
    );
}

#[test]
fn enemy_fountain_teleport_requires_sight_of_landing() {
    let mut world = World::on_map(map_of(MapId(0)));
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let from = Vec2::from_ints(14000, 12000);
    let dire = seat_hero(&mut world, 1, Team::Dire, from);
    world.settle();
    assert!(world.begin_teleport(
        dire,
        Target::None,
        bota_core::Scroll {
            min_distance: 70,
            max_distance: 575,
            sight_radius: 200,
        },
        90,
    ));
    let landing = world.view(Team::Dire).teleports[0].destination;
    assert!(!world.can_see_point(Team::Radiant, landing));
    assert!(!world.shows(Team::Radiant, dire));
    assert!(world.view(Team::Radiant).teleports.is_empty());
    put(&mut world, radiant, from + Vec2::from_ints(100, 0));
    world.settle();
    assert!(world.shows(Team::Radiant, dire));
    assert!(!world.can_see_point(Team::Radiant, landing));
    assert!(world.view(Team::Radiant).teleports.is_empty());

    put(&mut world, radiant, landing);
    world.settle();
    assert_eq!(world.view(Team::Radiant).teleports.len(), 1);
}

#[test]
fn rocket_barrage_projectile_hides_an_unseen_target_vector() {
    use crate::game::{TrackingPayload, TrackingProjectile};

    let mut world = World::new();
    let from = Vec2::from_ints(2000, 2000);
    let to = Vec2::from_ints(10000, 10000);
    let owner = seat_hero(&mut world, 0, Team::Radiant, from);
    let target = seat_hero(&mut world, 1, Team::Dire, to);
    let missile = world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        TrackingProjectile {
            owner,
            target,
            last_pos: to,
            speed: 1000,
            disjointable: true,
            payload: TrackingPayload::RocketBarrage {
                damage: 10,
                damage_amp_bp: 0,
                shard_missile: false,
            },
        },
    );
    world.settle();
    let includes_missile = |view: bota_proto::WorldView| {
        view.projectiles
            .iter()
            .any(|proj| proj.id == wire_id(missile))
    };
    assert!(!world.shows(Team::Radiant, target));
    assert!(includes_missile(world.view_full()));
    assert!(!includes_missile(world.view(Team::Radiant)));
    put(&mut world, owner, to + Vec2::from_ints(100, 0));
    world.settle();
    assert!(includes_missile(world.view(Team::Radiant)));
}

/// An attack's missile that is a homing one: the view tells it homes even while the side cannot see its target,
/// which it then keeps back, and a mark standing in the world is never told to home.
#[test]
fn missile_tells_it_homes_while_its_unseen_target_is_withheld() {
    use crate::game::{Category, HitEffect, Laid, Mark, Projectile, Riders, Transform};

    let mut world = World::new();
    let from = Vec2::from_ints(2000, 2000);
    let to = Vec2::from_ints(10000, 10000);
    let owner = seat_hero(&mut world, 0, Team::Radiant, from);
    let target = seat_hero(&mut world, 1, Team::Dire, to);
    let at = Transform {
        pos: from,
        facing: bota_proto::Angle::default(),
    };
    let missile = world.spawn();
    world.transform.insert(missile, at);
    world.set_team(missile, Team::Radiant);
    world.projectile.insert(
        missile,
        Projectile {
            proc: None,
            speed: Fixed::from_int(900),
            source: Some(owner),
            inflictor: None,
            model: Some(ProjectileModel::Hero(HeroId::SHADOW_FIEND)),
            target,
            damage: 1,
            kind: bota_proto::DamageKind::Physical,
            damage_amp_bp: rules::NOMINAL_BP,
            launch_tier: 0,
            can_miss_uphill: true,
            pierces: false,
            pierced: Vec::new(),
            pierce_amp_bp: rules::NOMINAL_BP,
            effect: HitEffect::None,
            striker: Some(bota_core::Striker::of(UnitKind::Hero, true)),
            laid: Laid::NONE,
            riders: Riders::NONE,
            category: Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
        },
    );
    let mark = world.spawn();
    world.transform.insert(mark, at);
    world.set_team(mark, Team::Radiant);
    world.mark.insert(
        mark,
        Mark {
            ability: bota_proto::AbilityId::REQUIEM,
            owner,
        },
    );
    world.settle();
    let told = |world: &World, entity: Entity| {
        world
            .view(Team::Radiant)
            .projectiles
            .into_iter()
            .find(|proj| proj.id == wire_id(entity))
            .expect("the side's own missile is told")
    };
    assert!(!world.shows(Team::Radiant, target));
    let unseen = told(&world, missile);
    assert_eq!(unseen.target, None, "an unseen target is withheld");
    assert!(unseen.homing, "yet the missile is told to home");
    assert!(!told(&world, mark).homing, "a mark flies no line to a unit");

    put(&mut world, owner, to + Vec2::from_ints(100, 0));
    let seen = told(&world, missile);
    assert_eq!(seen.target, Some(wire_id(target)));
    assert!(seen.homing);
}

#[test]
fn unseen_lotus_pluck_does_not_stop_public_growth_estimate() {
    use bota_core::{DOTA_LOTUS_POOLS, PLUCK_TICKS};

    let mut cfg = config_on(MapId(0));
    cfg.rules.objectives = bota_proto::ObjectiveSet::of(bota_proto::ObjectiveKind::LotusPools);
    let mut world = World::for_match(&cfg, cfg.rng());
    let at = DOTA_LOTUS_POOLS[0];
    let pool = world
        .entities
        .iter()
        .find(|&e| world.pool.contains(e) && world.pos(e) == Some(at))
        .expect("pool");
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let dire = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(14000, 14000));
    world.pool.get_mut(pool).expect("pool").lotuses = 2;
    put(&mut world, radiant, at);
    put(&mut world, dire, Vec2::from_ints(14000, 14000));
    world.settle();
    assert!(!world.can_see_point(Team::Dire, at));
    for _ in 0..PLUCK_TICKS[0] + 3 {
        world.step();
    }
    assert_eq!(world.pool.get(pool).expect("pool").lotuses, 1);
    let estimate = |world: &World| {
        world
            .view(Team::Dire)
            .pools
            .into_iter()
            .find(|p| p.id == wire_id(pool))
            .expect("pool view")
            .lotuses
    };
    assert_eq!(estimate(&world), 2);
    put(&mut world, radiant, Vec2::from_ints(1000, 1000));
    world.tick = world.schedule().at_minute(3) - 1 - world.clock_shift.game;
    world.step();
    assert_eq!(world.pool.get(pool).expect("pool").lotuses, 2);
    assert_eq!(estimate(&world), 3);
}

#[test]
fn outside_true_sight_reveals_inside_pit_with_ordinary_vision() {
    let map = map_of(MapId(0));
    for zone in map.boss_zones {
        let mut world = World::on_map(map);
        let others: Vec<_> = world.entities.iter().collect();
        for unit in others {
            world.despawn(unit);
        }
        let (outside, inside, _) = pit_boundary_pair(&world, zone, true);
        let inside_observer = seated_hero(&mut world, inside, HeroId::SHADOW_FIEND);
        let hidden = world.spawn_ward(
            &bota_core::SENTRY_WARD,
            (Team::Dire, inside),
            1000,
            (None, None),
        );
        let outside_sentry = world.spawn_ward(
            &bota_core::SENTRY_WARD,
            (Team::Radiant, outside),
            1000,
            (None, None),
        );
        world.settle();
        assert!(world.can_see_point(Team::Radiant, inside));
        assert!(world.shows(Team::Radiant, hidden));

        world.despawn(outside_sentry);
        let gem_carrier = seated_hero(&mut world, outside, HeroId::AXE);
        super::hero_harness::give_item(
            &mut world,
            gem_carrier,
            bota_proto::SlotId(0),
            ItemId::GEM_OF_TRUE_SIGHT,
        );
        world.settle();
        assert!(world.shows(Team::Radiant, hidden));

        world.despawn(inside_observer);
        world.settle();
        assert!(!world.can_see_point(Team::Radiant, inside));
        assert!(!world.shows(Team::Radiant, hidden));
    }
}

#[test]
fn cliff_vision_requires_the_flying_vision_flag() {
    use crate::game::Modifier;
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::EffectId;

    let (mut world, viewer, high_ground, _) = fiend_across_a_cliff(true);
    let target = a_creep_at(&mut world, Team::Radiant, high_ground);
    assert!(!world.can_see(Team::Dire, target));
    for (flags, visible) in [
        (ModFlags::FLIES, false),
        (ModFlags::FLIES.and(ModFlags::FLYING_VISION), true),
    ] {
        let flight = ModifierKind::StatMod {
            effect: EffectId::TINY_TOSS,
            stackable: false,
            delta: StatDelta::ZERO,
            flags,
        };
        world.put_modifier(viewer, Modifier::new(flight, Some(viewer), None, None));
        world.settle();
        assert_eq!(world.can_see(Team::Dire, target), visible);
    }
}

#[test]
fn native_flying_neutral_grants_flying_vision() {
    let mut world = World::new();
    let flyer = world.spawn_neutral(bota_core::NeutralKind::WildkinTornado, Vec2::ZERO, 0, 0);
    world.settle();
    let stats = world.stats.get(flyer).unwrap();
    assert!(stats.flies);
    assert!(stats.flying_vision);
}

/// A radiant hero chasing a dire one by night on open ground, a tick after
/// it was told to attack it (or to follow it): the dire hero, well inside
/// the night sight, has a Blink Dagger. The world, the chaser and its mark.
fn a_chase_by_night(attack: bool) -> (World, Entity, Entity) {
    use bota_proto::{Order, SlotId};
    let mut world = World::new();
    world.cheats = true;
    let chaser = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 3000));
    let mark = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(1700, 3000));
    hand_item(&mut world, mark, ItemId::BLINK_DAGGER, 0);
    world.settle();
    let target = Target::Unit(wire_id(mark));
    let order = if attack {
        Order::Attack { target }
    } else {
        Order::Move { target }
    };
    assert_eq!(world.validate_order(SlotId(0), None, &order), Ok(()));
    world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    world.step();
    assert!(world.shows(Team::Radiant, mark), "the chase is in sight");
    let chasing = world.orders.get(chaser).map(|orders| orders.current);
    assert!(
        matches!(
            chasing,
            Some(crate::game::UnitOrder::Attack { .. } | crate::game::UnitOrder::Follow { .. })
        ),
        "{chasing:?}"
    );
    (world, chaser, mark)
}

/// Seat 1 gives its hero one order, and the world advances one tick.
fn dire_order(world: &mut World, order: bota_proto::Order) {
    world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
}

/// Two worlds that differ only in where a hidden hero went: the radiant
/// side is shown the same, tick after tick, its chaser's steps included.
fn assert_radiant_told_alike(mut one: World, mut other: World, mark: Entity, ticks: u32) {
    for tick in 0..ticks {
        assert!(!one.shows(Team::Radiant, mark) && !other.shows(Team::Radiant, mark));
        assert_eq!(
            one.view(Team::Radiant),
            other.view(Team::Radiant),
            "{tick} ticks after the mark vanished, the radiant views differ"
        );
        one.step();
        other.step();
    }
}

#[test]
fn a_chaser_does_not_follow_a_blink_out_of_sight_north_or_south() {
    let (world, _, mark) = a_chase_by_night(true);
    let from = world.pos(mark).expect("standing");
    let blinked = |dy: i32| {
        let mut world = world.clone();
        // Facing east, it comes round as far to the north as to the south.
        world.transform.get_mut(mark).expect("standing").facing = bota_proto::Angle { brads: 0 };
        let landing = from + Vec2::from_ints(0, dy);
        dire_order(
            &mut world,
            bota_proto::Order::Use {
                slot: bota_proto::ItemSlot(0),
                target: Target::Pos(landing),
            },
        );
        for _ in 0..30 {
            if world.pos(mark) != Some(from) {
                break;
            }
            world.step();
        }
        assert_eq!(world.pos(mark), Some(landing), "it blinked");
        world
    };
    assert_radiant_told_alike(blinked(1000), blinked(-1000), mark, 20);
}

#[test]
fn a_chaser_does_not_follow_a_teleport_out_of_sight_north_or_south() {
    let (world, _, mark) = a_chase_by_night(true);
    let from = world.pos(mark).expect("standing");
    let teleported = |dy: i32| {
        let mut world = world.clone();
        let at = from + Vec2::from_ints(0, dy);
        world.cheat(
            bota_proto::SlotId(1),
            Some(mark),
            bota_proto::Cheat::Teleport { at },
            &mut Vec::new(),
        );
        assert_eq!(world.pos(mark), Some(at), "it was teleported");
        world.step();
        world
    };
    assert_radiant_told_alike(teleported(1500), teleported(-1500), mark, 20);
}

#[test]
fn a_follower_does_not_follow_a_hero_that_turned_invisible_and_walked_north_or_south() {
    // Who steps first goes by a coin drawn every tick: a few starts cover
    // the mark stepping before its follower and after it.
    for wait in 0..4 {
        let (mut world, _, mark) = a_chase_by_night(false);
        let east = world.pos(mark).expect("standing") + Vec2::from_ints(3000, 0);
        dire_order(
            &mut world,
            bota_proto::Order::Move {
                target: Target::Pos(east),
            },
        );
        run(&mut world, 10 + wait);
        assert!(world.shows(Team::Radiant, mark), "it walks away in sight");
        let from = world.pos(mark).expect("walking");
        // It fades as the tick's sight has been had, and veers a little north
        // or south: a turn small enough to step on the same tick.
        let walked = |dy: i32| {
            let mut world = world.clone();
            put_on(
                &mut world,
                mark,
                bota_core::ModifierKind::RuneInvisibility,
                600,
            );
            for held in &mut world.modifiers.get_mut(mark).expect("its modifiers").0 {
                if held.kind == bota_core::ModifierKind::RuneInvisibility {
                    held.ticks_left = Some(600 - bota_core::INVISIBILITY_FADE_TICKS);
                }
            }
            let target = Target::Pos(from + Vec2::from_ints(2000, dy));
            dire_order(&mut world, bota_proto::Order::Move { target });
            world
        };
        assert_radiant_told_alike(walked(300), walked(-300), mark, 20);
    }
}

fn seat_specific_hero(world: &mut World, slot: u8, team: Team, hero: HeroId, at: Vec2) -> Entity {
    let unit = world.spawn_hero(team, at, bota_proto::SlotId(slot), hero);
    let mut seat =
        crate::game::Seat::new(bota_proto::SlotId(slot), team, hero, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

#[test]
fn visible_enemy_ability_view_hides_upgraded_range() {
    use bota_proto::{AbilityId, HeroUpgrades};

    let mut world = World::new();
    let spot = Vec2::from_ints(2000, 2000);
    seat_hero(&mut world, 0, Team::Radiant, spot);
    let bane = seat_specific_hero(
        &mut world,
        1,
        Team::Dire,
        HeroId::BANE,
        spot + Vec2::from_ints(250, 0),
    );
    world.abilities.get_mut(bane).expect("book").slots[0].level = 4;
    world.seats[1].upgrades.shard = true;
    world.seats[1].upgrades.scepter_blessing = true;
    world.settle();
    let expected_own = world.ability_cast_range(bane, AbilityId::ENFEEBLE, 4, false);
    let static_base = bota_core::ability_range(AbilityId::ENFEEBLE, HeroUpgrades::default());
    assert_ne!(expected_own, static_base);

    let range_in = |team| {
        world
            .view(team)
            .unit(wire_id(bane))
            .expect("Bane")
            .abilities
            .iter()
            .find(|ab| ab.id == AbilityId::ENFEEBLE)
            .expect("Enfeeble")
            .range
    };
    assert_eq!(range_in(Team::Dire), Some(expected_own));
    assert_eq!(
        range_in(Team::Radiant),
        None,
        "enemy AbilityView.range must not leak hidden upgrades or learned level scaling"
    );
}

#[test]
fn visible_enemy_ability_view_hides_contextual_sub_ability_swaps() {
    use bota_proto::{AbilityId, AbilitySlot, Order, SlotId};

    let mut world = World::new();
    let spot = Vec2::from_ints(2000, 2000);
    seat_hero(&mut world, 0, Team::Radiant, spot);
    let io = seat_specific_hero(
        &mut world,
        1,
        Team::Dire,
        HeroId::WISP,
        spot + Vec2::from_ints(250, 0),
    );
    let ally = seat_hero(&mut world, 2, Team::Dire, spot + Vec2::from_ints(500, 0));
    world.abilities.get_mut(io).expect("book").slots[0].level = 1;
    world.settle();
    world.fill_pools(io);
    let order = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Unit(wire_id(ally)),
    };
    assert_eq!(world.validate_order(SlotId(1), None, &order), Ok(()));
    world.advance_trusted(&[crate::game::Command {
        slot: SlotId(1),
        unit: None,
        queue: false,
        seq: 0,
        order,
    }]);
    for _ in 0..30 {
        if world.is_wisp_tethered(io) {
            break;
        }
        world.step();
    }
    assert!(world.is_wisp_tethered(io));
    let ids_in = |team| -> Vec<_> {
        world
            .view(team)
            .unit(wire_id(io))
            .expect("Io")
            .abilities
            .iter()
            .map(|ab| ab.id)
            .collect()
    };
    assert!(ids_in(Team::Dire).contains(&AbilityId::WISP_TETHER_BREAK));
    let enemy_ids = ids_in(Team::Radiant);
    assert!(
        !enemy_ids.contains(&AbilityId::WISP_TETHER_BREAK)
            && enemy_ids.contains(&AbilityId::WISP_TETHER),
        "enemy Io AbilityView must not leak contextual sub-ability swaps: {enemy_ids:?}"
    );
}

fn isolated_fogged_tree(world: &World, team: Team, clear_radius: Fixed) -> (usize, Vec2) {
    let spots = world.trees.spots();
    spots
        .iter()
        .copied()
        .enumerate()
        .find(|&(i, spot)| {
            !world.can_see_point(team, spot)
                && world.tree_clearance.stands_clear(spot)
                && spots
                    .iter()
                    .enumerate()
                    .all(|(j, other)| j == i || !other.within(spot, clear_radius))
        })
        .expect("an isolated fogged rooted tree on walkable terrain")
}

fn close_cells_around_except(world: &mut World, keep_spot: Vec2, radius: Fixed) {
    let mut cells = world.clearance.terrain().clone();
    let keep = CellGrid::cell_of(keep_spot).expect("tree cell");
    for cy in 0..rules::GRID_CELLS {
        for cx in 0..rules::GRID_CELLS {
            let center = Vec2::from_ints(
                cx as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                cy as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
            );
            if (cx, cy) != keep && center.within(keep_spot, radius) {
                cells.close_cell(cx, cy);
            }
        }
    }
    world.clearance = crate::game::Clearance::from_cells(cells.clone());
    world.tree_clearance = crate::game::Clearance::from_cells(cells);
}

#[test]
fn order_put_admission_does_not_leak_fogged_felled_or_planted_trees() {
    use bota_proto::{ItemSlot, Order, RejectReason, SlotId};

    let map = map_of(MapId(1));
    let mut world = World::on_map(map);
    let hero = seat_hero(&mut world, 0, Team::Radiant, map.fountains[0]);
    hand_item(&mut world, hero, ItemId::IRON_BRANCH, 0);
    world.settle();

    let (tree_idx, tree_spot) =
        isolated_fogged_tree(&world, Team::Radiant, rules::units(rules::TREE_RADIUS));
    let put = |pos| Order::Put {
        slot: ItemSlot(0),
        target: Target::Pos(pos),
    };
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(tree_spot)),
        Err(RejectReason::ClosedGround)
    );
    world.trees.fell(crate::game::Tree::Rooted(tree_idx), 0);
    world.lay_passability();
    world.settle();
    assert!(!world.can_see_point(Team::Radiant, tree_spot));
    assert!(
        world.clearance.stands_clear(tree_spot),
        "live clearance opened"
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(tree_spot)),
        Err(RejectReason::ClosedGround),
        "felling a tree in fog must not turn Order::Put from ClosedGround to Ok"
    );

    let open_fog = (0..20)
        .map(|i| map.fountains[1] + Vec2::from_ints(-600 - i * 80, -600))
        .find(|&spot| {
            !world.can_see_point(Team::Radiant, spot) && world.clearance.stands_clear(spot)
        })
        .expect("an open fogged spot");
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(open_fog)),
        Ok(())
    );
    world.trees.plant(open_fog, 1_000);
    world.lay_passability();
    world.settle();
    assert!(
        !world.clearance.stands_clear(open_fog),
        "live clearance closed"
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(open_fog)),
        Ok(()),
        "planting a tree in fog must not turn Order::Put from Ok to ClosedGround"
    );
}

#[test]
fn muerta_dead_shot_admission_does_not_leak_fogged_felled_or_planted_trees() {
    use bota_proto::{AbilitySlot, Order, RejectReason, SlotId};

    let map = map_of(MapId(1));
    let mut world = World::on_map(map);
    let muerta = seat_specific_hero(
        &mut world,
        0,
        Team::Radiant,
        HeroId::MUERTA,
        map.fountains[0],
    );
    world.abilities.get_mut(muerta).expect("book").slots[0].level = 1;
    world.settle();
    world.fill_pools(muerta);

    let (tree_idx, tree_spot) = world
        .trees
        .spots()
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, spot)| !world.can_see_point(Team::Radiant, spot))
        .expect("a fogged rooted tree");
    let cast = |pos| Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(pos),
    };
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(tree_spot)),
        Ok(())
    );
    world.trees.fell(crate::game::Tree::Rooted(tree_idx), 0);
    world.lay_passability();
    world.settle();
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(tree_spot)),
        Ok(()),
        "felling a tree in fog must not change DEAD_SHOT order admission"
    );

    let open_fog = (0..30)
        .map(|i| map.fountains[1] + Vec2::from_ints(-600 - i * 80, -600))
        .find(|&spot| {
            !world.can_see_point(Team::Radiant, spot)
                && world.trees.nearest(spot, rules::units(200)).is_none()
        })
        .expect("an open fogged spot away from trees");
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(open_fog)),
        Err(RejectReason::WrongTargetKind)
    );
    world.trees.plant(open_fog, 1_000);
    world.lay_passability();
    world.settle();
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(open_fog)),
        Err(RejectReason::WrongTargetKind),
        "planting a tree in fog must not turn DEAD_SHOT order admission from Err to Ok"
    );
}

#[test]
fn known_tree_changes_update_order_put_and_dead_shot_admission() {
    use bota_proto::{AbilitySlot, ItemSlot, Order, RejectReason, SlotId};

    let map = map_of(MapId(1));
    let mut world = World::on_map(map);
    let muerta = seat_specific_hero(
        &mut world,
        0,
        Team::Radiant,
        HeroId::MUERTA,
        map.fountains[0],
    );
    hand_item(&mut world, muerta, ItemId::IRON_BRANCH, 0);
    world.abilities.get_mut(muerta).expect("book").slots[0].level = 1;
    world.settle();
    world.fill_pools(muerta);

    let (tree_idx, tree_spot) = isolated_fogged_tree(&world, Team::Radiant, rules::units(160));
    world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Radiant, tree_spot),
        1_000,
        (None, None),
    );
    world.settle();
    assert!(world.can_see_point(Team::Radiant, tree_spot));
    let put = |pos| Order::Put {
        slot: ItemSlot(0),
        target: Target::Pos(pos),
    };
    let cast = |pos| Order::Cast {
        slot: AbilitySlot(0),
        target: Target::Pos(pos),
    };
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(tree_spot)),
        Err(RejectReason::ClosedGround)
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(tree_spot)),
        Ok(())
    );

    // Visibly felling the tree opens Order::Put and removes the DEAD_SHOT tree target.
    world.trees.fell(crate::game::Tree::Rooted(tree_idx), 0);
    world.lay_passability();
    world.settle();
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(tree_spot)),
        Ok(())
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(tree_spot)),
        Err(RejectReason::WrongTargetKind)
    );

    // Visibly planting a tree closes Order::Put and enables DEAD_SHOT tree targeting.
    world.trees.plant(tree_spot, 1_000);
    world.lay_passability();
    world.settle();
    assert_eq!(
        world.validate_order(SlotId(0), None, &put(tree_spot)),
        Err(RejectReason::ClosedGround)
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &cast(tree_spot)),
        Ok(())
    );
}

fn fogged_outpost_tp_world(
    aim: Vec2,
) -> (World, Entity, Entity, bota_proto::Order, bota_core::Scroll) {
    let mut world = World::new();
    let hero = seat_hero(&mut world, 0, Team::Radiant, CellGrid::cell_center((5, 5)));
    let enemy = seat_hero(&mut world, 1, Team::Dire, CellGrid::cell_center((60, 60)));
    close_cells_around_except(&mut world, aim, rules::units(700));
    world.spawn_unit(
        &bota_core::OUTPOST,
        Team::Radiant,
        aim - Vec2::from_ints(200, 0),
    );
    world.lay_passability();
    world.settle();
    world.fill_pools(hero);
    let tp = bota_proto::Order::Use {
        slot: bota_proto::ItemSlot(bota_proto::TOWN_PORTAL_SLOT as u8),
        target: Target::Pos(aim),
    };
    let scroll = bota_core::item_def(ItemId::TOWN_PORTAL_SCROLL)
        .and_then(|def| def.scroll())
        .expect("TP scroll");
    (world, hero, enemy, tp, scroll)
}

#[test]
fn tp_scroll_admission_does_not_leak_fogged_trees_or_fissures() {
    use bota_proto::{RejectReason, SlotId};

    let aim = CellGrid::cell_center((40, 40));
    let (mut world, hero, enemy, tp, scroll) = fogged_outpost_tp_world(aim);
    assert!(!world.can_see_point(Team::Radiant, aim));
    assert_eq!(world.validate_order(SlotId(0), None, &tp), Ok(()));

    // Fogged planted tree blocks live landing, but admission stays Ok.
    world.trees.plant(aim, 1_000);
    world.lay_passability();
    world.settle();
    assert!(
        world
            .scroll_destination(hero, Target::Pos(aim), scroll)
            .is_none()
    );
    assert_eq!(world.validate_order(SlotId(0), None, &tp), Ok(()));

    // Sight of the planted tree rejects TP admission.
    let ward = world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Radiant, aim),
        1_000,
        (None, None),
    );
    world.settle();
    assert_eq!(
        world.validate_order(SlotId(0), None, &tp),
        Err(RejectReason::WrongTargetKind)
    );

    // Remove sight and fell the tree in fog: live landing reopens, admission stays refused.
    world.bury(vec![(ward, None)], &mut Vec::new());
    world.settle();
    let planted_id = world.trees.planted()[0].id;
    world.trees.fell(crate::game::Tree::Planted(planted_id), 0);
    world.lay_passability();
    world.settle();
    assert!(
        world
            .scroll_destination(hero, Target::Pos(aim), scroll)
            .is_some()
    );
    assert_eq!(
        world.validate_order(SlotId(0), None, &tp),
        Err(RejectReason::WrongTargetKind)
    );

    // Restoring sight reopens TP admission, unaffected by a fissure across `aim`.
    world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Radiant, aim),
        1_000,
        (None, None),
    );
    world.fissures.push(crate::game::Fissure {
        caster: enemy,
        team: Team::Dire,
        start: aim - Vec2::from_ints(0, 300),
        end: aim + Vec2::from_ints(0, 300),
        wall_radius: 120,
        expires_at: world.tick + 300,
        shard: false,
    });
    world.settle();
    assert_eq!(world.validate_order(SlotId(0), None, &tp), Ok(()));
}

fn assert_single_target_reveal_contract(name: &str, mark_kind: bota_core::ModifierKind) {
    use crate::game::Modifier;
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::EffectId;

    let mut world = World::new();
    let caster = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let marked_spot = Vec2::from_ints(5000, 5000);
    let marked = seat_hero(&mut world, 1, Team::Dire, marked_spot);
    let adjacent_ally = seat_hero(
        &mut world,
        2,
        Team::Dire,
        marked_spot + Vec2::from_ints(80, 0),
    );
    let adjacent_ward = world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Dire, marked_spot + Vec2::from_ints(0, 80)),
        600,
        (None, None),
    );
    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::INVISIBLE,
    };
    world.put_modifier(marked, Modifier::new(invis, None, None, Some(300)));
    world.put_modifier(adjacent_ally, Modifier::new(invis, None, None, Some(300)));
    world.put_modifier(
        marked,
        Modifier::new(mark_kind, Some(caster), None, Some(300)),
    );
    world.settle();

    assert!(
        world.can_see(Team::Radiant, marked),
        "{name} must reveal marked target"
    );
    assert!(
        !world.can_see(Team::Radiant, adjacent_ally),
        "{name} must not reveal adjacent ally"
    );
    assert!(
        !world.can_see(Team::Radiant, adjacent_ward),
        "{name} must not reveal adjacent ward"
    );

    let bystander = a_creep_at(
        &mut world,
        Team::Dire,
        marked_spot + Vec2::from_ints(50, -50),
    );
    assert!(world.can_see(Team::Radiant, bystander));
    world.kill_by_hp_removal(caster, marked);
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, bystander),
        "{name} must stop on target death"
    );
}

fn assert_frostbite_reveals_in_sight_but_not_through_fog() {
    use crate::game::Modifier;
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::EffectId;

    let mut world = World::new();
    let spot = Vec2::from_ints(2000, 2000);
    let cm = seat_specific_hero(&mut world, 0, Team::Radiant, HeroId::CRYSTAL_MAIDEN, spot);
    let foe = seat_hero(&mut world, 1, Team::Dire, spot + Vec2::from_ints(200, 0));
    world.settle();
    assert!(world.cast_frostbite(cm, 3, Target::Unit(wire_id(foe))));

    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::INVISIBLE,
    };
    world.put_modifier(foe, Modifier::new(invis, None, None, Some(300)));
    world.settle();
    assert!(
        world.can_see(Team::Radiant, foe),
        "Frostbite must reveal an invisible target while in ordinary sight"
    );

    world.transform.get_mut(cm).unwrap().pos = spot + Vec2::from_ints(4000, 0);
    world.refresh_sight();
    assert!(
        !world.can_see(Team::Radiant, foe),
        "Frostbite must not keep the target visible through fog when no viewer is in range"
    );
}

#[test]
fn corrosive_haze_thirst_track_and_soul_damage_reveal_only_marked_living_target() {
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::EffectId;

    let marks = [
        (
            "corrosive_haze",
            ModifierKind::StatMod {
                effect: EffectId::SLARDAR_AMPLIFY_DAMAGE,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::REVEALED,
            },
        ),
        (
            "thirst_vision",
            ModifierKind::StatMod {
                effect: EffectId::BLOODSEEKER_THIRST_VISION,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::REVEALED,
            },
        ),
        (
            "bounty_hunter_track",
            ModifierKind::StatMod {
                effect: EffectId::BOUNTY_HUNTER_TRACK,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::REVEALED,
            },
        ),
        (
            "visage_soul_damage",
            ModifierKind::SoulDamage {
                effect: EffectId::ESSENCE_DISTILLER_DAMAGE,
                dps: 30,
                current_hp_pct: 0,
                restoration_cut_pct: 40,
                true_sight_and_vision: true,
                since: 0,
                damage_amp_bp: 10_000,
            },
        ),
    ];
    for (name, mark_kind) in marks {
        assert_single_target_reveal_contract(name, mark_kind);
    }
    assert_frostbite_reveals_in_sight_but_not_through_fog();
}

#[test]
fn gem_active_scan_and_dropped_gem_sight_operate_independently_with_provenance() {
    let mut world = World::new();
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(2000, 2000));
    let scan_spot = Vec2::from_ints(2600, 2000);
    let dire_ward = world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Dire, scan_spot),
        600,
        (None, None),
    );
    world.settle();
    assert!(!world.can_see(Team::Radiant, dire_ward));

    // Active Gem scan reveals the enemy Observer Ward at scan_spot.
    assert!(world.use_gem_scan(radiant, Target::Pos(scan_spot), 300, 120, 1200));
    world.settle();
    assert!(
        world.can_see(Team::Radiant, dire_ward),
        "active Gem scan must reveal enemy ward within scan radius"
    );

    // A dropped Gem at another spot gives ordinary ground vision to the dropper's team without True Sight.
    let drop_spot = Vec2::from_ints(6000, 6000);
    let dropped_ward = world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Dire, drop_spot + Vec2::from_ints(50, 0)),
        600,
        (None, None),
    );
    let visible_creep = a_creep_at(&mut world, Team::Dire, drop_spot + Vec2::from_ints(100, 0));
    let stack =
        crate::game::ItemStack::granted(ItemId::GEM_OF_TRUE_SIGHT, bota_proto::SlotId(0), 0, 1);
    world.lay_loot_from(radiant, stack, drop_spot);
    world.settle();
    assert!(
        world.can_see(Team::Radiant, visible_creep),
        "dropped Gem must grant ordinary vision around its drop spot"
    );
    assert!(
        !world.can_see(Team::Radiant, dropped_ward),
        "dropped Gem must not grant True Sight while lying on the ground"
    );
}

#[test]
fn a_mischief_creep_projection_uses_only_the_disguise_definition() {
    use bota_proto::{HeroId, Team};
    let mut fx = super::hero_harness::HeroTestFixture::new(HeroId::MONKEY_KING, 1000);
    assert!(fx.world.cast_mischief(fx.hero));
    fx.world.refresh_stats();
    let view = fx.world.view(Team::Dire);
    let unit = view
        .unit(crate::game::wire_id(fx.hero))
        .expect("visible disguise");
    let disguise = &bota_core::MELEE_CREEP;
    assert_eq!(unit.kind, disguise.kind);
    assert_eq!((unit.hp, unit.max_hp), (disguise.max_hp, disguise.max_hp));
    assert_eq!(
        (unit.mana, unit.max_mana),
        (disguise.max_mana, disguise.max_mana)
    );
    assert_eq!(unit.bound, bota_proto::Fixed::from_int(disguise.bound));
    assert_eq!(unit.creep_tier, disguise.tier);
    assert!(unit.items.is_empty() && unit.abilities.is_empty() && unit.owner.is_none());
}

#[test]
fn cross_seat_disguising_illusion_masks_owner_slot_when_mimicked_hero_is_fogged() {
    use crate::game::{IllusionLifetime, IllusionSpec};
    use bota_proto::{HeroId, Team};

    let mut world = World::new();
    let rad_pos = Vec2::from_ints(4000, 4000);
    let dire_fog_pos = Vec2::from_ints(14000, 14000);
    let _rad = seat_hero(&mut world, 0, Team::Radiant, rad_pos);
    let gyro = seat_hero(&mut world, 5, Team::Dire, dire_fog_pos);
    let sd = seat_hero(&mut world, 8, Team::Dire, dire_fog_pos);
    world.hero.insert(gyro, HeroId::GYROCOPTER);
    world.hero.insert(sd, HeroId::SHADOW_DEMON);
    let illusion = world
        .spawn_illusion(IllusionSpec {
            owner: sd,
            template_unit: gyro,
            pos: rad_pos + Vec2::from_ints(200, 0),
            facing: bota_proto::Angle::default(),
            dealt_bp: 5000,
            taken_bp: 20000,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: Some(bota_proto::Inflictor::Ability(
                bota_proto::AbilityId::DISRUPTION,
            )),
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("spawn Disruption illusion");
    world.refresh_stats();
    world.refresh_sight();

    // Own side (Dire) retains caster's owner slot (SlotId(8)) so Shadow Demon can control it.
    let dire_view = world.view(Team::Dire);
    let dire_ill = dire_view
        .unit(crate::game::wire_id(illusion))
        .expect("own side sees illusion");
    assert_eq!(dire_ill.owner, Some(bota_proto::SlotId(8)));

    // Enemy side (Radiant) sees only the illusion (real Gyrocopter is in fog) and must see
    // Gyrocopter's slot (SlotId(5)), not Shadow Demon's slot (SlotId(8)).
    let rad_view = world.view(Team::Radiant);
    assert!(
        rad_view.unit(crate::game::wire_id(gyro)).is_none(),
        "real Gyrocopter must be in fog"
    );
    let rad_ill = rad_view
        .unit(crate::game::wire_id(illusion))
        .expect("enemy sees visible illusion");
    assert_eq!(
        rad_ill.owner,
        Some(bota_proto::SlotId(5)),
        "enemy view of cross-seat disguising illusion must mask owner to mimicked hero's slot"
    );
}

#[test]
fn wire_observation_permissions_match_replay_projection() {
    use bota_proto::{SlotId, StatusFlags, TimeOfDayOverride};
    let mut world = World::new();
    let at = Vec2::from_ints(1000, 1000);
    seat_hero(&mut world, 0, Team::Radiant, at);
    let enemy = seat_hero(&mut world, 1, Team::Dire, at + Vec2::from_ints(100, 0));
    seat_hero(&mut world, 2, Team::Dire, at + Vec2::from_ints(200, 0));
    world.settle();
    world.seats[1].abandoned = true;
    let stats = world.stats.get_mut(enemy).unwrap();
    stats.flying_vision = true;
    stats.true_sight = Fixed::from_int(500);
    world.phoenix.supernova_day_until = world.tick + 30;

    let raw = world.view_full();
    let live = world.view(Team::Radiant);
    let replay = bota_replay::project::project_view_for_team(&raw, Team::Radiant);
    let full_enemy = raw.unit(wire_id(enemy)).unwrap();
    assert!(full_enemy.vision_radius.is_some());
    assert_eq!(full_enemy.true_sight_radius, Some(Fixed::from_int(500)));
    assert_eq!(full_enemy.controllable_by, Some(1 << 2));
    assert_eq!(
        full_enemy.statuses.bits & StatusFlags::PRIVATE,
        StatusFlags::FLYING_VISION
    );
    for projected in [&live, &replay] {
        let enemy = projected.unit(wire_id(enemy)).unwrap();
        assert_eq!(
            (
                enemy.vision_radius,
                enemy.true_sight_radius,
                enemy.controllable_by
            ),
            (None, None, None)
        );
        assert_eq!(enemy.statuses.bits & StatusFlags::PRIVATE, 0);
        assert_eq!(projected.player(SlotId(1)).unwrap().reliable_gold, None);
        assert!(projected.player(SlotId(1)).unwrap().abandoned);
        assert!(
            projected
                .talents
                .iter()
                .all(|talent| talent.slot == SlotId(0))
        );
        assert_eq!(projected.time_of_day_override, Some(TimeOfDayOverride::Day));
    }
    let allied = world.view(Team::Dire);
    assert_eq!(
        allied.unit(wire_id(enemy)).unwrap().controllable_by,
        Some(1 << 2)
    );
    assert_eq!(allied.player(SlotId(1)).unwrap().reliable_gold, Some(0));
    assert!(allied.talents.iter().all(|talent| talent.slot != SlotId(0)));

    world.stats.get_mut(enemy).unwrap().true_sight_immune = true;
    let raw = world.view_full();
    assert_eq!(
        raw.unit(wire_id(enemy)).unwrap().statuses.bits & StatusFlags::PRIVATE,
        StatusFlags::PRIVATE
    );
    let live = world.view(Team::Radiant);
    let replay = bota_replay::project::project_view_for_team(&raw, Team::Radiant);
    assert!(live.unit(wire_id(enemy)).is_none());
    assert!(replay.unit(wire_id(enemy)).is_none());
}

#[test]
fn projectiles_zones_remnants_and_wards_follow_live_and_replay_sight() {
    use super::hero_harness::HeroTestFixture;
    use crate::game::{GroundWave, TrackingPayload, TrackingProjectile, WavePayload, WaveShape};
    use bota_proto::{AbilityId, Angle, HeroId, Inflictor, ItemId, Target, Team, Vec2};

    let mut fixture = HeroTestFixture::new(HeroId::FACELESS_VOID, 4500);
    let earth = fixture.spawn_seated(2, Team::Radiant, HeroId::EARTH_SPIRIT, (60, 0));
    let ember = fixture.spawn_seated(3, Team::Radiant, HeroId::EMBER_SPIRIT, (120, 0));
    let doctor = fixture.spawn_seated(4, Team::Radiant, HeroId::WITCH_DOCTOR, (180, 0));
    fixture.set_level_and_skills(ember, 6, [0, 0, 0, 1]);
    let (owner, foe, center) = (fixture.hero, fixture.foe, fixture.mid);
    let world = &mut fixture.world;
    world.all_vision = false;
    let aim = Target::Pos(center + Vec2::from_ints(100, 0));
    assert!(world.cast_stone_caller(earth, 0, Target::Pos(center + Vec2::from_ints(270, 0))));
    assert!(world.cast_fire_remnant(ember, 0, aim).is_some());
    assert!(world.death_ward_begins(doctor, aim).is_some());
    let stone = world.earth_spirit.stones[0].id;
    let fire = world.ember_spirit.remnants[0].id;
    let ward = world
        .timed_summons
        .last()
        .expect("Death Ward summon")
        .entity;
    world.spawn_ground_wave(
        Angle::default(),
        Team::Radiant,
        GroundWave::new(
            owner,
            center,
            (1000, 0),
            300,
            1000,
            WaveShape::TravelOnly,
            WavePayload::Travel(AbilityId::ROCKET_FLARE),
        ),
    );
    assert!(world.throw_grenade(owner, aim, ItemId::BLOODSLINGER));
    world.spawn_tracking_projectile(
        center,
        Team::Radiant,
        TrackingProjectile {
            owner,
            target: foe,
            last_pos: world.pos(foe).expect("target position"),
            speed: 2000,
            disjointable: true,
            payload: TrackingPayload::ItemEffect {
                item: ItemId::HARPOON,
                source_team: Team::Radiant,
                blockable: true,
                reflected: false,
            },
        },
    );
    assert!(world.cast_smoke_screen(owner, 0, aim));
    assert!(world.cast_chronosphere(owner, 0, aim));

    for enemy_can_see in [false, true] {
        if enemy_can_see {
            world.transform.get_mut(foe).expect("enemy body").pos =
                center + Vec2::from_ints(450, 0);
        }
        world.refresh_sight();
        let full = world.view_full();
        for side in [Team::Radiant, Team::Dire] {
            let own = side == Team::Radiant;
            let visible = own || enemy_can_see;
            let live = world.view(side);
            let replay = bota_replay::project::TeamProjector::new(side).project_view(&full);
            for view in [live, replay] {
                for (unit, expected) in [(stone, own), (fire, own), (ward, visible)] {
                    let body = world
                        .pos(unit)
                        .zip(world.kind.get(unit).copied())
                        .expect("summoned body");
                    assert_eq!(
                        view.units.iter().any(|unit| (unit.pos, unit.kind) == body),
                        expected,
                        "{side:?} sees {unit:?} at {body:?}",
                    );
                }
                for (inflictor, expected) in [
                    (Inflictor::Ability(AbilityId::ROCKET_FLARE), visible),
                    (Inflictor::Item(ItemId::BLOODSLINGER), visible),
                    (Inflictor::Item(ItemId::HARPOON), enemy_can_see),
                ] {
                    assert_eq!(
                        view.projectiles
                            .iter()
                            .any(|shot| shot.inflictor == Some(inflictor)),
                        expected
                    );
                }
                for ability in [AbilityId::SMOKE_SCREEN, AbilityId::CHRONOSPHERE] {
                    let zone = view
                        .ground_zones
                        .iter()
                        .find(|zone| zone.ability == ability);
                    assert_eq!(zone.is_some(), visible);
                    if let Some(zone) = zone {
                        assert_eq!(zone.remaining_ticks > 0, own);
                    }
                }
            }
        }
    }
}
