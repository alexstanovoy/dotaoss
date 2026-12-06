//! Attack-point facts follow the attacker's visibility, independently of the victim's.

use super::support::{advance_validated, seated_hero};
use crate::game::{Entity, Event, World, wire_id};
use bota_core::{MELEE_CREEP, UnitDef};
use bota_proto::{
    EventKind, FrameReader, HeroId, Order, ServerMsg, Target, Team, Vec2, encode_frame_to_vec,
};

const OBSERVER: UnitDef = UnitDef {
    max_hp: 30_000,
    damage: 0,
    acquisition: 0,
    move_speed: 0,
    day_vision: 1000,
    night_vision: 1000,
    ..MELEE_CREEP
};
const VICTIM: UnitDef = UnitDef {
    day_vision: 0,
    night_vision: 0,
    ..OBSERVER
};
const NEAR_OBSERVER: UnitDef = UnitDef {
    day_vision: 200,
    night_vision: 200,
    ..OBSERVER
};

fn launched(hero: HeroId, watcher: Vec2) -> (World, Entity, Entity, Vec<Event>) {
    launched_with_observer(hero, watcher, &OBSERVER)
}

fn launched_with_observer(
    hero: HeroId,
    watcher: Vec2,
    observer: &'static UnitDef,
) -> (World, Entity, Entity, Vec<Event>) {
    let mut world = World::new();
    let attacker = seated_hero(&mut world, Vec2::from_ints(1000, 1000), hero);
    let position = if hero == HeroId::PUDGE {
        Vec2::from_ints(1100, 1000)
    } else {
        Vec2::from_ints(1500, 1000)
    };
    let target = world.spawn_unit(&VICTIM, Team::Neutral, position);
    world.spawn_unit(observer, Team::Dire, watcher);
    world.settle();
    let mut events = advance_validated(
        &mut world,
        None,
        Order::Attack {
            target: Target::Unit(wire_id(target)),
        },
    );
    for _ in 0..60 {
        if events.iter().any(|event| is_launch(&event.kind())) {
            return (world, attacker, target, events);
        }
        events = world.step();
    }
    panic!("an attack reaching its attack point must emit AttackLaunched");
}

fn is_launch(event: &EventKind) -> bool {
    matches!(event, EventKind::AttackLaunched { .. })
}

fn received(world: &World, events: &[Event], viewer: Option<Team>) -> Vec<EventKind> {
    let events = crate::game::perspective::visible_events(events, viewer);
    let frame = encode_frame_to_vec(&ServerMsg::Events {
        tick: world.tick,
        events,
    })
    .expect("encode");
    let mut reader = FrameReader::new();
    reader.push(&frame);
    match reader.next_message::<ServerMsg>().expect("decode") {
        Some(ServerMsg::Events { tick, events }) => {
            assert_eq!(tick, world.tick);
            events.into_iter().filter(is_launch).collect()
        }
        other => panic!("expected event frame, got {other:?}"),
    }
}

#[test]
fn ranged_and_melee_attack_points_are_told_to_the_attackers_side() {
    for hero in [HeroId::SHADOW_FIEND, HeroId::PUDGE] {
        let (world, attacker, target, events) = launched(hero, Vec2::from_ints(5000, 5000));
        assert_eq!(
            received(&world, &events, Some(Team::Radiant)),
            vec![EventKind::AttackLaunched {
                attacker: wire_id(attacker),
                target: Some(wire_id(target))
            }]
        );
    }
}

#[test]
fn a_side_that_cannot_see_the_attacker_receives_no_launch_fact() {
    let (world, attacker, _, events) = launched(HeroId::SHADOW_FIEND, Vec2::from_ints(5000, 5000));
    assert!(!world.can_see(Team::Dire, attacker));
    assert!(received(&world, &events, Some(Team::Dire)).is_empty());
}

#[test]
fn a_side_that_sees_the_attacker_receives_the_launch_fact() {
    let (world, attacker, _, events) = launched(HeroId::SHADOW_FIEND, Vec2::from_ints(1000, 1500));
    assert!(world.can_see(Team::Dire, attacker));
    assert_eq!(received(&world, &events, Some(Team::Dire)).len(), 1);
}

#[test]
fn a_full_spectator_or_replay_receives_the_launch_fact() {
    let (world, attacker, target, events) =
        launched(HeroId::SHADOW_FIEND, Vec2::from_ints(5000, 5000));
    assert_eq!(
        received(&world, &events, None),
        vec![EventKind::AttackLaunched {
            attacker: wire_id(attacker),
            target: Some(wire_id(target))
        }]
    );
}

#[test]
fn attacker_visibility_does_not_reveal_a_target_hidden_from_the_viewer() {
    let (world, attacker, target, events) = launched_with_observer(
        HeroId::SHADOW_FIEND,
        Vec2::from_ints(900, 1000),
        &NEAR_OBSERVER,
    );
    assert!(world.can_see(Team::Dire, attacker));
    assert!(!world.can_see(Team::Dire, target));
    assert_eq!(
        received(&world, &events, Some(Team::Dire)),
        vec![EventKind::AttackLaunched {
            attacker: wire_id(attacker),
            target: None
        }]
    );
}

#[test]
fn item_use_cancels_attack_windup_before_launch() {
    use bota_proto::{ItemId, ItemSlot};

    let mut world = World::new();
    let attacker = seated_hero(
        &mut world,
        Vec2::from_ints(1000, 1000),
        HeroId::SHADOW_FIEND,
    );
    let target = world.spawn_unit(&VICTIM, Team::Neutral, Vec2::from_ints(1400, 1000));
    super::support::hand_item(&mut world, attacker, ItemId::BLOOD_GRENADE, 1);
    world.settle();
    advance_validated(
        &mut world,
        None,
        Order::Attack {
            target: Target::Unit(wire_id(target)),
        },
    );
    for _ in 0..8 {
        world.step();
    }
    assert!(matches!(
        world.action.get(attacker).map(|a| a.state),
        Some(crate::game::ActionState::Attack {
            phase: crate::game::ActionPhase::Before { .. },
            ..
        })
    ));
    let mut events = advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(Vec2::from_ints(1200, 1000)),
        },
    );
    assert!(
        !matches!(
            world.action.get(attacker).map(|a| a.state),
            Some(crate::game::ActionState::Attack { .. })
        ),
        "Order::Use must immediately clear active pre-launch attack windup"
    );
    for _ in 0..8 {
        events.extend(world.step());
    }
    assert!(
        !events.iter().any(|e| is_launch(&e.kind())),
        "cancelled windup must not launch at its original attack point"
    );
}

#[test]
fn item_use_after_attack_launch_does_not_roll_back_projectile() {
    use bota_proto::{ItemId, ItemSlot};

    let (mut world, attacker, target, _) =
        launched(HeroId::SHADOW_FIEND, Vec2::from_ints(5000, 5000));
    super::support::hand_item(&mut world, attacker, ItemId::BLOOD_GRENADE, 1);
    let hp_before = world.health.get(target).expect("hp").hp;
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(Vec2::from_ints(1200, 1000)),
        },
    );
    for _ in 0..30 {
        world.step();
    }
    assert!(
        world.health.get(target).expect("hp").hp < hp_before,
        "Order::Use after AttackLaunched must not cancel the already-launched attack"
    );
}

fn fire_accurate_shot(
    world: &mut World,
    attacker: Entity,
    low: Vec2,
    high: Vec2,
    target: Entity,
) -> bool {
    use crate::game::{MissileCx, missile_system};

    world.hits.clear();
    let missile = world.spawn();
    world.transform.insert(
        missile,
        crate::game::Transform {
            pos: high - Vec2::from_ints(1, 0),
            facing: bota_proto::Angle::default(),
        },
    );
    world.set_team(missile, Team::Radiant);
    world.projectile.insert(
        missile,
        crate::game::Projectile {
            proc: None,
            speed: bota_proto::Fixed::from_int(3000),
            source: Some(attacker),
            inflictor: None,
            model: Some(bota_proto::ProjectileModel::Hero(HeroId::SHADOW_FIEND)),
            target,
            damage: 50,
            kind: bota_proto::DamageKind::Physical,
            damage_amp_bp: bota_core::rules::NOMINAL_BP,
            striker: Some(bota_core::Striker::of(bota_proto::UnitKind::Hero, true)),
            pierces: true,
            pierced: Vec::new(),
            pierce_amp_bp: bota_core::rules::NOMINAL_BP,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
            crit_item: None,
            launch_tier: world.ground.tier(low),
            can_miss_uphill: true,
        },
    );
    let mut orphans = Vec::new();
    missile_system(MissileCx {
        entities: &mut world.entities,
        projectile: &mut world.projectile,
        transform: &mut world.transform,
        team: &mut world.team,
        visibility: &mut world.visibility,
        health: &world.health,
        stats: &world.stats,
        kind: &world.kind,
        ground: &world.ground,
        hits: &mut world.hits,
        orphans: &mut orphans,
        resolved: &mut Vec::new(),
        distortion_fields: &[],
    });
    world
        .hits
        .iter()
        .find(|h| h.target == target)
        .expect("hit")
        .uphill
}

#[test]
fn accurate_ranged_shot_preserves_uphill_flag_against_buildings_only() {
    let mut world = World::new();
    let (low, _level, high) = super::support::nearby_elevations(&world.ground);
    let attacker = seated_hero(&mut world, low, HeroId::SHADOW_FIEND);
    let tower = world.spawn_unit(&bota_core::TOWERS[0], Team::Dire, high);
    let hero_foe = world.spawn_hero(Team::Dire, high, bota_proto::SlotId(1), HeroId::PUDGE);
    world.settle();
    assert!(
        fire_accurate_shot(&mut world, attacker, low, high, tower),
        "accurate shot on uphill building keeps uphill=true"
    );
    assert!(
        !fire_accurate_shot(&mut world, attacker, low, high, hero_foe),
        "accurate shot on uphill hero clears uphill"
    );
}
