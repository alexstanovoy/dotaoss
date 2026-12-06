//! The other side cannot tell a hero from its illusions by anything it is
//! told; the hero's own side can.

use bota_core::{ModifierKind, rules, soul_damage, tower_def};
use bota_proto::{
    Cheat, EffectId, EntityId, EventKind, Fixed, Order, OutgoingOrder, RejectReason, ServerMsg,
    SlotId, Target, Team, Vec2, WorldView,
};

use super::local::mid_config;
use super::support::{an_empty_spot, carries, replay_view, replayed_view, seated_hero};
use crate::game::{Entity, Illusion, MatchConfig, Modifier, OrderDelay, UnitOrder, World};
use crate::local::LocalMatch;

/// How long a stand-in illusion lasts.
const STAND_IN_TICKS: u32 = 20 * bota_core::rules::TICKS_PER_SECOND;

/// A stand-in for what an illusion maker makes: a body of the hero's seat
/// and kind at `at`, with the hero's level, abilities, items, modifiers
/// (its souls among them), health and mana, facing as it does and standing
/// still, an illusion of it for [`STAND_IN_TICKS`], the other side's aims at
/// the hero called off.
pub(super) fn stand_in_illusion(world: &mut World, hero: Entity, at: Vec2) -> Entity {
    let team = *world.team.get(hero).expect("a side");
    let slot = *world.owner.get(hero).expect("a seat");
    let kind = *world.hero.get(hero).expect("a hero");
    let illusion = world.spawn_hero(team, at, slot, kind);
    let level = *world.level.get(hero).expect("a level");
    let book = world.abilities.get(hero).expect("a kit").clone();
    let bag = world.inventory.get(hero).expect("a bag").clone();
    let modifiers = world.modifiers.get(hero).cloned();
    let health = *world.health.get(hero).expect("health");
    let mana = *world.mana.get(hero).expect("mana");
    let facing = world.transform.get(hero).expect("standing").facing;
    world.level.insert(illusion, level);
    world.abilities.insert(illusion, book);
    world.inventory.insert(illusion, bag);
    if let Some(modifiers) = modifiers {
        world.modifiers.insert(illusion, modifiers);
    }
    world.health.insert(illusion, health);
    world.mana.insert(illusion, mana);
    world.transform.get_mut(illusion).expect("standing").facing = facing;
    world.set_order(illusion, UnitOrder::Stand);
    world.illusion.insert(
        illusion,
        Illusion {
            of: hero,
            controller: None,
            made: world.tick,
            dealt_bp: rules::NOMINAL_BP,
            taken_bp: rules::NOMINAL_BP,
            item_potency: bota_core::ItemPotency::ILLUSION,
            strong: false,
            full_vision: false,
        },
    );
    world.put_modifier(
        illusion,
        Modifier::new(
            ModifierKind::Illusion,
            Some(hero),
            None,
            Some(STAND_IN_TICKS),
        ),
    );
    world.call_off_aims_at(hero);
    world.settle();
    illusion
}

/// A match whose heroes stand still in sight of each other on open ground,
/// a second and a half after they were put there, long enough for whatever
/// the fountain left on them to wear off: the radiant hero and where it
/// stands.
fn face_off(cfg: &MatchConfig) -> (LocalMatch, Entity, Vec2) {
    let (mut local, _) = LocalMatch::new(cfg, &[OrderDelay::NONE]).expect("a match");
    let stop = |seq| OutgoingOrder {
        seq,
        unit: None,
        order: Order::Move {
            target: Target::None,
        },
        seen: local.tick(),
        queue: false,
    };
    local.step(&[&[stop(1)], &[stop(1)]]).expect("a step");
    let at = an_empty_spot(local.world());
    let world = local.world_mut();
    let [radiant, dire] = [0, 1].map(|seat| world.seats[seat].unit.expect("standing"));
    world.transform.get_mut(radiant).expect("standing").pos = at;
    world.transform.get_mut(dire).expect("standing").pos = at + Vec2::from_ints(0, 500);
    world.settle();
    for _ in 0..45 {
        local.step(&[&[], &[]]).expect("a step");
    }
    assert!(
        local.handle_of(1, radiant).is_some(),
        "the dire side saw it"
    );
    (local, radiant, at)
}

/// The view a step's messages hold.
fn view_in(stream: &[ServerMsg]) -> WorldView {
    stream
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::Snapshot { view } => Some(view.clone()),
            _ => None,
        })
        .expect("a snapshot")
}

/// A view with every handle renamed by where its unit stands, then by the
/// order first met: two views that differ only in which of two names went
/// to which body compare equal.
fn by_place(mut view: WorldView) -> WorldView {
    let mut places: Vec<(Vec2, EntityId)> = view.units.iter().map(|u| (u.pos, u.id)).collect();
    places.sort_unstable_by_key(|(at, _)| (at.x, at.y));
    let mut met: Vec<EntityId> = places.into_iter().map(|(_, id)| id).collect();
    view.visit_ids(&mut |id| {
        let at = met.iter().position(|seen| seen == id).unwrap_or_else(|| {
            met.push(*id);
            met.len() - 1
        });
        *id = EntityId {
            idx: at as u32,
            generation: 0,
        };
    });
    view.units.sort_unstable_by_key(|unit| unit.id);
    view.aggro.sort_unstable_by_key(|entry| entry.unit);
    view
}

#[test]
fn the_other_side_sees_the_same_whichever_body_is_the_hero() {
    let cfg = mid_config();
    let (local, hero, at) = face_off(&cfg);
    let beside = at + Vec2::from_ints(200, 0);
    // In one match the illusion stands beside the hero, in the other the
    // hero stands beside it. The hero spent mana its illusion did not.
    let play = |hero_at: Vec2, illusion_at: Vec2| {
        let mut local = local.clone();
        let world = local.world_mut();
        world.transform.get_mut(hero).expect("standing").pos = hero_at;
        let illusion = stand_in_illusion(world, hero, illusion_at);
        world.mana.get_mut(hero).expect("mana").mana = Fixed::from_int(40);
        world.settle();
        let step = local.step(&[&[], &[]]).expect("a step");
        (local, illusion, view_in(&step[0]), view_in(&step[1]))
    };
    let (local_a, illusion, own_a, other_a) = play(at, beside);
    let (_, _, own_b, other_b) = play(beside, at);
    assert_eq!(
        by_place(other_a.clone()),
        by_place(other_b),
        "the dire side"
    );
    assert_ne!(by_place(own_a.clone()), by_place(own_b), "the radiant side");

    let names = [hero, illusion].map(|unit| local_a.handle_of(1, unit).expect("told"));
    let shown = names.map(|name| other_a.unit(name).expect("in sight").clone());
    assert_eq!(shown[0].mana, shown[1].mana, "the hero's sheet on both");
    assert!(
        shown
            .iter()
            .all(|unit| unit.effects.iter().all(|e| e.id != EffectId::ILLUSION))
    );
    let seat = other_a.player(SlotId(0)).expect("the radiant seat");
    assert_eq!(seat.unit, None, "never told which unit is the hero");
    let own = local_a
        .handle_of(0, illusion)
        .expect("its own side knows it");
    let marked = own_a
        .unit(own)
        .expect("its own")
        .effects
        .iter()
        .any(|e| e.id == EffectId::ILLUSION);
    assert!(marked, "its own side is told it is an illusion");
}

/// An illusion lasts as long as what made it says, as Dota's
/// `modifier_illusion` does: its own side is told the time it has left and
/// its full length, the other side nothing of it, and when the time runs out
/// the illusion is gone.
#[test]
fn an_illusion_by_its_tower_mends_but_takes_none_of_the_bonus_armor_nor_the_souls_damage() {
    // Liquipedia, Illusions: an illusion negates all of its bonus attack
    // damage, armor and magic resistance; Buildings: Tower Protection "Only
    // affects heroes, including illusions".
    let mut world = World::new();
    world.spawn_unit(tower_def(1), Team::Radiant, Vec2::from_ints(5000, 5000));
    let hero = seated_hero(
        &mut world,
        Vec2::from_ints(5400, 5000),
        bota_proto::HeroId::SHADOW_FIEND,
    );
    world.set_souls(hero, 10);
    world.settle();
    let illusion = stand_in_illusion(&mut world, hero, Vec2::from_ints(5400, 5200));
    world.step();
    let guarded = ModifierKind::Guarded {
        armor: rules::TOWER_AURA_ARMOR[0],
        hp_per_second: rules::TOWER_AURA_REGEN[0],
    };
    assert!(carries(&world, illusion, guarded), "the tower reaches it");
    let stats = |unit| *world.stats.get(unit).expect("derived");
    let (real, copy) = (stats(hero), stats(illusion));
    assert_eq!(
        copy.armor,
        real.armor - Fixed::from_int(rules::TOWER_AURA_ARMOR[0]),
        "its armor without the protection's three"
    );
    assert_eq!(
        real.damage - copy.damage,
        soul_damage(10, 1),
        "and its damage without the souls'"
    );
    assert_eq!(copy.hp_regen, real.hp_regen, "but the protection mends it");
}

#[test]
fn an_illusion_runs_out_and_only_its_own_side_is_told_its_time() {
    let cfg = mid_config();
    let (mut local, hero, at) = face_off(&cfg);
    let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(200, 0));
    let step = local.step(&[&[], &[]]).expect("a step");
    let (own, other) = (view_in(&step[0]), view_in(&step[1]));
    let mark = own
        .unit(local.handle_of(0, illusion).expect("its own side knows it"))
        .expect("its own")
        .effects
        .iter()
        .find(|e| e.id == EffectId::ILLUSION)
        .copied()
        .expect("its own side is told it is an illusion");
    assert_eq!(mark.ticks_total, Some(STAND_IN_TICKS));
    assert!(mark.ticks_left.is_some_and(|left| left < STAND_IN_TICKS));
    assert!(
        other
            .units
            .iter()
            .all(|unit| unit.effects.iter().all(|e| e.id != EffectId::ILLUSION)),
        "the other side is told nothing of it"
    );

    for _ in 0..STAND_IN_TICKS {
        local.step(&[&[], &[]]).expect("a step");
    }
    assert!(!local.world().alive(illusion), "the illusion is gone");
    assert!(local.world().alive(hero), "the hero stands");
}

#[test]
fn the_hero_is_named_afresh_and_its_old_name_names_nothing() {
    let mut lower = [false; 2];
    for seed in 0..16 {
        let cfg = MatchConfig {
            match_id: 100 + seed,
            stream: 100 + seed,
            cheats: true,
            ..mid_config()
        };
        let (mut local, hero, at) = face_off(&cfg);
        let old = local.handle_of(1, hero).expect("named before");
        let world = local.world_mut();
        let dire = world.seats[1].unit.expect("standing");
        let last_seen = at;
        world.set_order(
            dire,
            UnitOrder::Attack {
                target: hero,
                last_seen,
            },
        );
        let illusion = stand_in_illusion(world, hero, at + Vec2::from_ints(200, 0));
        let current = world.orders.get(dire).expect("orders").current;
        assert_eq!(
            current,
            UnitOrder::Idle,
            "its attack on the hero is called off"
        );
        let level_up = OutgoingOrder {
            seq: 2,
            unit: None,
            order: Order::Cheat {
                cheat: Cheat::Levels { count: 1 },
            },
            seen: local.tick(),
            queue: false,
        };
        let hit_old = OutgoingOrder {
            seq: 3,
            order: Order::Attack {
                target: Target::Unit(old),
            },
            ..level_up
        };
        let step = local.step(&[&[level_up], &[]]).expect("a step");
        let names = [hero, illusion].map(|unit| local.handle_of(1, unit).expect("told"));
        assert!(!names.contains(&old), "the hero is named afresh");
        lower[usize::from(names[0] < names[1])] = true;
        let after = local.step(&[&[], &[hit_old]]).expect("a step");
        let refused = after[1].iter().any(|msg| {
            matches!(
                msg,
                ServerMsg::OrderRejected {
                    seq: 3,
                    reason: RejectReason::UnknownTarget
                }
            )
        });
        assert!(refused, "the old name names nothing");
        let level_ups: Vec<EntityId> = step[1]
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::Events { events, .. } => Some(events),
                _ => None,
            })
            .flatten()
            .filter_map(|event| match event {
                EventKind::LevelUp { unit, .. } => Some(*unit),
                _ => None,
            })
            .collect();
        let mut sorted = names.to_vec();
        sorted.sort_unstable();
        assert_eq!(level_ups, sorted, "a level up for each body, by name");
        let view = view_in(&step[1]);
        let levels = names.map(|name| view.unit(name).expect("in sight").level);
        assert_eq!(levels[0], levels[1], "both show the hero's level");
        assert_eq!(view.viewer, Some(Team::Dire));
    }
    assert_eq!(
        lower, [true; 2],
        "the hidden stream, not the setup, orders the names"
    );
}

#[test]
fn an_illusion_falling_out_of_sight_is_not_announced_as_a_hero_kill() {
    let mut world = World::new();
    super::support::seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let hero = super::support::seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(9000, 9000));
    world.settle();
    let illusion = stand_in_illusion(&mut world, hero, Vec2::from_ints(9200, 9000));
    let mut events = Vec::new();
    world.bury(vec![(illusion, None)], &mut events);
    let fell = |team| {
        crate::game::perspective::visible_events(&events, Some(team))
            .iter()
            .any(|kind| matches!(kind, EventKind::Died { unit, .. } if *unit == crate::game::wire_id(illusion)))
    };
    assert!(fell(Team::Dire), "its own side is told");
    assert!(!fell(Team::Radiant), "the feed announces no illusion");
}

#[test]
fn a_visible_illusion_keeps_its_own_action_phase_while_its_hero_is_hidden() {
    use bota_proto::UnitActionPhase;
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (mut local, hero, at) = face_off(&cfg);
    // Keep Dire within the illusion's 400 night vision (COMB-07) after Radiant teleports home.
    let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(150, 200));
    let home = bota_core::fountain_pos(local.world().map, Team::Radiant);
    local.world_mut().cheat(
        SlotId(0),
        Some(hero),
        Cheat::Teleport { at: home },
        &mut Vec::new(),
    );
    local.restate();
    let dire = local.world().seats[1].unit.expect("dire hero");
    let unit = local.handle_of(0, illusion).expect("own illusion handle");
    let target = local.handle_of(0, dire).expect("visible enemy handle");
    local
        .step(&[
            &[OutgoingOrder {
                seq: 2,
                unit: Some(unit),
                order: Order::Attack {
                    target: Target::Unit(target),
                },
                seen: local.tick(),
                queue: false,
            }],
            &[],
        ])
        .expect("ordinary illusion attack");
    let mut winding = false;
    for _ in 0..30 {
        if matches!(
            local
                .world()
                .action
                .get(illusion)
                .map(|action| action.state),
            Some(crate::game::ActionState::Attack {
                phase: crate::game::ActionPhase::Before { .. },
                ..
            })
        ) {
            winding = true;
            break;
        }
        local.step(&[&[], &[]]).expect("turning");
    }
    assert!(winding, "illusion starts an ordinary attack");
    let world = local.world();
    assert!(world.shows(Team::Dire, illusion));
    assert!(!world.shows(Team::Dire, hero));
    let view = world.view(Team::Dire);
    let phase = view
        .unit(crate::game::wire_id(illusion))
        .expect("visible illusion")
        .action_phase
        .expect("its own visible phase");
    assert_eq!(phase.phase, UnitActionPhase::AttackWindup);
    assert!(
        phase.elapsed
            < bota_core::beats(
                world
                    .stats
                    .get(illusion)
                    .expect("illusion stats")
                    .attack_point
            ),
        "wind-up progress is before its actual attack point"
    );
}

#[test]
fn stepped_illusion_progress_rate_matches_the_worn_hero_sheet() {
    type Row = (
        i32,
        Option<bota_proto::ActionPhaseView>,
        i32,
        Option<bota_proto::ActionPhaseView>,
    );
    use bota_proto::UnitActionPhase;
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (mut local, hero, at) = face_off(&cfg);
    let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(100, 0));
    local.world_mut().cheat(
        SlotId(0),
        Some(hero),
        Cheat::Item {
            item: bota_proto::ItemId::GLOVES,
        },
        &mut Vec::new(),
    );
    local.restate();
    let dire = local.world().seats[1].unit.expect("dire hero");
    let target = local.handle_of(0, dire).expect("enemy handle");
    let h = local.handle_of(0, hero).expect("hero handle");
    let i = local.handle_of(0, illusion).expect("illusion handle");
    let order = |seq, unit| OutgoingOrder {
        seq,
        unit: Some(unit),
        order: Order::Attack {
            target: Target::Unit(target),
        },
        seen: local.tick(),
        queue: false,
    };
    local
        .step(&[&[order(2, h), order(3, i)], &[]])
        .expect("orders");
    let mut rows = Vec::new();
    for _ in 0..60 {
        let view = local.world().view(Team::Dire);
        let a = view.unit(crate::game::wire_id(hero)).expect("hero");
        let b = view.unit(crate::game::wire_id(illusion)).expect("illusion");
        assert_eq!(
            a.attack_speed, b.attack_speed,
            "both bodies wear the same visible speed"
        );
        rows.push((
            a.attack_speed,
            a.action_phase,
            b.attack_speed,
            b.action_phase,
        ));
        local.step(&[&[], &[]]).expect("tick");
    }
    let rate = |pick: fn(&Row) -> Option<bota_proto::ActionPhaseView>| -> Vec<u32> {
        rows.windows(2)
            .filter_map(|w| {
                let (x, y) = (pick(&w[0])?, pick(&w[1])?);
                (x.phase == UnitActionPhase::AttackWindup && y.phase == x.phase)
                    .then(|| y.elapsed - x.elapsed)
            })
            .collect()
    };
    assert_eq!(
        rate(|r| r.1),
        rate(|r| r.3),
        "progress rate distinguishes illusion from hero"
    );
    for choose in [|r: &Row| r.1, |r: &Row| r.3] {
        let mut observed = 0;
        for pair in rows.windows(2) {
            if let (Some(a), Some(b)) = (choose(&pair[0]), choose(&pair[1]))
                && a.phase == UnitActionPhase::AttackBackswing
                && b.phase == a.phase
            {
                assert_eq!(
                    b.elapsed - a.elapsed,
                    bota_core::attack_gain(Fixed::from_int(pair[0].0)),
                    "backswing advances at the worn speed"
                );
                observed += 1;
            }
        }
        assert!(observed > 0, "exercise real backswing progression");
    }
}

/// A face-off whose radiant hero has an illusion standing in the dire side's
/// sight while the hero itself went home into the fog, a tick on: the world,
/// the hero and its illusion.
fn an_illusion_in_sight_of_a_hero_in_the_fog() -> (World, Entity, Entity) {
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (mut local, hero, at) = face_off(&cfg);
    let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(150, 0));
    let home = bota_core::fountain_pos(local.world().map, Team::Radiant);
    let mut world = local.world().clone();
    world.cheat(
        SlotId(0),
        Some(hero),
        Cheat::Teleport { at: home },
        &mut Vec::new(),
    );
    world.step();
    assert!(
        world.shows(Team::Dire, illusion),
        "the illusion stays in sight"
    );
    assert!(!world.shows(Team::Dire, hero), "the hero is in the fog");
    (world, hero, illusion)
}

/// What a hero does, in the fog or not: ten levels, every ability raised, the
/// Scepter's Blessing, and its mana spent.
fn grow(world: &mut World, hero: Entity) {
    let mut events = Vec::new();
    let needed = rules::XP_THRESHOLDS[9] - world.seats[0].xp;
    world.grant_xp(0, needed, &mut events);
    for cheat in [Cheat::MaxAbilities, Cheat::ToggleUpgrade { scepter: true }] {
        world.cheat(SlotId(0), Some(hero), cheat, &mut events);
    }
    world.settle();
    world.mana.get_mut(hero).expect("a mana pool").mana = Fixed::ZERO;
}

fn worn(world: &World, team: Team, unit: Entity) -> bota_proto::UnitView {
    world
        .view(team)
        .unit(crate::game::wire_id(unit))
        .cloned()
        .expect("the unit is in the view")
}

#[test]
fn a_visible_illusion_tells_the_other_side_nothing_its_hero_does_in_the_fog() {
    let (mut quiet, hero, illusion) = an_illusion_in_sight_of_a_hero_in_the_fog();
    let mut busy = quiet.clone();
    grow(&mut busy, hero);
    for world in [&mut quiet, &mut busy] {
        for _ in 0..3 {
            world.step();
        }
    }
    let grown = worn(&busy, Team::Radiant, hero);
    let still = worn(&quiet, Team::Radiant, hero);
    assert_eq!(
        (still.level, grown.level),
        (1, 10),
        "the hero did grow from its first level to the tenth"
    );
    assert!(grown.mana < still.mana, "and spent its mana");
    assert_ne!(grown.abilities, still.abilities, "and raised its abilities");
    assert!(!busy.shows(Team::Dire, hero) && busy.shows(Team::Dire, illusion));
    assert_eq!(
        worn(&busy, Team::Dire, illusion),
        worn(&quiet, Team::Dire, illusion),
        "the dire side's view of the illusion is the same either way"
    );
}

#[test]
fn an_illusion_beside_its_seen_hero_wears_the_live_sheet_and_its_side_sees_its_own() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (mut local, hero, at) = face_off(&cfg);
    let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(150, 0));
    let mut world = local.world().clone();
    grow(&mut world, hero);
    world.step();
    assert!(world.shows(Team::Dire, hero) && world.shows(Team::Dire, illusion));
    let hero_seen = worn(&world, Team::Dire, hero);
    let illusion_seen = worn(&world, Team::Dire, illusion);
    assert_eq!(illusion_seen.level, hero_seen.level, "a seen hero's level");
    assert_eq!(illusion_seen.max_mana, hero_seen.max_mana);
    assert_eq!(illusion_seen.attributes, hero_seen.attributes);
    assert_eq!(
        illusion_seen
            .abilities
            .iter()
            .map(|a| (a.id, a.level))
            .collect::<Vec<_>>(),
        hero_seen
            .abilities
            .iter()
            .map(|a| (a.id, a.level))
            .collect::<Vec<_>>(),
        "and its abilities, as it holds them on this tick"
    );
    let own = worn(&world, Team::Radiant, illusion);
    assert_eq!(
        (own.level, worn(&world, Team::Radiant, hero).level),
        (1, 10),
        "its own side sees the illusion as it was made"
    );
}

#[test]
fn illusion_does_not_leak_fogged_level_or_talents() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (local, hero, at) = face_off(&cfg);
    let mut world = local.world().clone();
    let xp_to_9 = rules::XP_THRESHOLDS[8] - world.seats[0].xp;
    world.grant_xp(0, xp_to_9, &mut Vec::new());
    world.step();
    assert_eq!(world.seats[0].level, 9);

    let illusion = stand_in_illusion(&mut world, hero, at + Vec2::from_ints(150, 0));
    let home = bota_core::fountain_pos(world.map, Team::Radiant);
    world.cheat(
        SlotId(0),
        Some(hero),
        Cheat::Teleport { at: home },
        &mut Vec::new(),
    );
    world.step();
    let last_seen_xp = world
        .view(Team::Dire)
        .player(SlotId(0))
        .expect("radiant seat")
        .xp;

    let xp_to_10 = rules::XP_THRESHOLDS[9] - world.seats[0].xp;
    world.grant_xp(0, xp_to_10, &mut Vec::new());
    assert!(world.learn_talent(hero, bota_proto::TalentSlot(0)));
    assert!(world.learn_attribute_bonus(hero));
    for _ in 0..3 {
        world.step();
    }

    assert!(!world.shows(Team::Dire, hero) && world.shows(Team::Dire, illusion));
    let dire_view = world.view(Team::Dire);
    let radiant_row = dire_view.player(SlotId(0)).expect("radiant seat");
    assert_eq!(
        radiant_row.level, 9,
        "fogged level-up must not leak through a visible illusion"
    );
    assert_eq!(
        radiant_row.xp, last_seen_xp,
        "fogged xp gain must not leak through a visible illusion"
    );
    assert_eq!(
        radiant_row.seen_at,
        Some(world.tick),
        "visible illusion keeps seen_at refreshed without leaking fogged level or xp"
    );
    let dire_talents = dire_view.talents.iter().find(|t| t.slot == SlotId(0));
    assert!(
        dire_talents
            .is_none_or(|t| !t.learned.has(bota_proto::TalentSlot(0)) && t.attribute_bonus == 0),
        "fogged talent and attribute bonus must not leak through a visible illusion: {dire_talents:?}"
    );

    let own_view = world.view(Team::Radiant);
    assert_eq!(own_view.player(SlotId(0)).expect("own seat").level, 10);
    let own_talents = own_view
        .talents
        .iter()
        .find(|t| t.slot == SlotId(0))
        .expect("own talents");
    assert!(own_talents.learned.has(bota_proto::TalentSlot(0)));
    assert_eq!(own_talents.attribute_bonus, 1);
}

#[test]
fn disguised_hero_kill_does_not_leak_physical_handle_in_died_event() {
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (mut local, hero, at) = face_off(&cfg);
    let _illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(150, 0));
    local.restate();
    let dire = local.world().seats[1].unit.expect("dire hero");
    local
        .world_mut()
        .push_hit(Some(hero), dire, 10_000, bota_proto::DamageKind::Pure, None);
    let streams = local.step(&[&[], &[]]).expect("kill tick");
    let died_in = |msgs: &[ServerMsg]| {
        msgs.iter()
            .filter_map(|msg| match msg {
                ServerMsg::Events { events, .. } => Some(events.as_slice()),
                _ => None,
            })
            .flatten()
            .find_map(|event| match event {
                EventKind::Died {
                    killer,
                    credited_hero,
                    ..
                } => Some((*killer, credited_hero.as_deref().copied())),
                _ => None,
            })
            .expect("hero death announced")
    };
    let (own_killer, own_credit) = died_in(&streams[0]);
    assert!(own_killer.is_some() && own_credit.is_some());
    let (enemy_killer, enemy_credit) = died_in(&streams[1]);
    assert_eq!(
        enemy_killer, None,
        "disguised hero's physical killer handle must not unmask illusions"
    );
    assert_eq!(
        enemy_credit, None,
        "disguised hero's credited_hero handle must not unmask illusions"
    );
}

#[test]
fn hidden_dealer_non_hero_death_clears_credited_hero() {
    use crate::game::{Event, EventVisibility};
    use bota_proto::EntityId;

    let id = |idx| EntityId { idx, generation: 1 };
    let events = [Event::Fact {
        kind: EventKind::Died {
            unit: id(10),
            killer: Some(id(1)),
            denied: false,
            gold: 0,
            bounty: Some(40),
            assists: 0b10,
            awards: None,
            credited_hero: Some(Box::new(id(2))),
            bounty_gross: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: Some(Team::Dire),
        source_told_to: EventVisibility::of(true, false),
    }];
    let dire = crate::game::perspective::visible_events(&events, Some(Team::Dire));
    let Some(EventKind::Died {
        killer,
        bounty,
        assists,
        credited_hero,
        ..
    }) = dire.first()
    else {
        panic!("expected Died event");
    };
    assert_eq!(
        (*killer, *bounty, *assists, credited_hero.as_deref()),
        (None, None, 0, None)
    );
}

#[test]
fn disguised_hero_and_illusion_kills_and_creep_last_hits_mask_symmetrically() {
    let died_in = |msgs: &[ServerMsg], victim_id: Option<bota_proto::EntityId>| {
        msgs.iter()
            .filter_map(|msg| match msg {
                ServerMsg::Events { events, .. } => Some(events.as_slice()),
                _ => None,
            })
            .flatten()
            .find_map(|event| match event {
                EventKind::Died {
                    unit,
                    killer,
                    credited_hero,
                    ..
                } if victim_id.is_none_or(|id| *unit == id) => {
                    Some((*killer, credited_hero.as_deref().copied()))
                }
                _ => None,
            })
            .expect("death event emitted")
    };
    for use_illusion in [false, true] {
        for hero_victim in [true, false] {
            let mut cfg = mid_config();
            cfg.cheats = true;
            let (mut local, hero, at) = face_off(&cfg);
            let illusion = stand_in_illusion(local.world_mut(), hero, at + Vec2::from_ints(150, 0));
            let victim = if hero_victim {
                local.world().seats[1].unit.expect("dire hero")
            } else {
                local.world_mut().spawn_unit(
                    &bota_core::MELEE_CREEP,
                    Team::Dire,
                    at + Vec2::from_ints(80, 0),
                )
            };
            local.restate();
            let attacker = if use_illusion { illusion } else { hero };
            let own_victim = local.handle_of(0, victim);
            let enemy_victim = local.handle_of(1, victim);
            local.world_mut().push_hit(
                Some(attacker),
                victim,
                10_000,
                bota_proto::DamageKind::Pure,
                None,
            );
            let streams = local.step(&[&[], &[]]).expect("kill tick");
            let (own_killer, own_credit) = died_in(&streams[0], own_victim);
            assert!(own_killer.is_some(), "own side sees killer");
            assert_eq!(own_credit.is_some(), hero_victim);
            let (enemy_killer, enemy_credit) = died_in(&streams[1], enemy_victim);
            assert_eq!(
                (enemy_killer, enemy_credit),
                (None, None),
                "use_illusion={use_illusion} hero_victim={hero_victim}: opposing viewer must see None identically"
            );
        }
    }
}

/// A face-off whose radiant hero has an illusion beside it or, with `image_in_sight` false, home
/// in the radiant fountain where the dire side cannot see it: the world, the hero and its
/// illusion, with the dire side's sight of both standing.
fn a_hero_in_sight_with_an_image_at(image_in_sight: bool) -> (World, Entity, Entity) {
    let mut cfg = mid_config();
    cfg.cheats = true;
    let (local, hero, at) = face_off(&cfg);
    let mut world = local.world().clone();
    let image_at = if image_in_sight {
        at + Vec2::from_ints(150, 0)
    } else {
        bota_core::fountain_pos(world.map, Team::Radiant)
    };
    let illusion = stand_in_illusion(&mut world, hero, image_at);
    world.step();
    assert!(world.shows(Team::Dire, hero), "the dire side sees the hero");
    assert_eq!(
        world.shows(Team::Dire, illusion),
        image_in_sight,
        "the dire side sees the image only when it stands in its sight"
    );
    (world, hero, illusion)
}

/// What the dire side is told of the radiant seat's hero, and whether its view holds the image,
/// in the live view, in a replay's stateless projection and in a replay played into a projector.
fn dire_told_of_radiant_hero(world: &World, illusion: Entity) -> [(Option<EntityId>, bool); 3] {
    [
        world.view(Team::Dire),
        replay_view(world, Team::Dire),
        replayed_view(world, Team::Dire),
    ]
    .map(|view| {
        let told = view.player(SlotId(0)).and_then(|seat| seat.unit);
        let image_held = view.units.iter().any(|unit| {
            unit.team == Team::Radiant && unit.pos == world.pos(illusion).expect("the image stands")
        });
        (told, image_held)
    })
}

#[test]
fn an_enemy_that_sees_the_hero_and_not_its_image_is_told_the_hero_in_live_and_replay() {
    let (world, _hero, illusion) = a_hero_in_sight_with_an_image_at(false);
    let told = dire_told_of_radiant_hero(&world, illusion);
    assert_eq!(
        told.map(|(unit, _)| unit.is_some()),
        [true; 3],
        "live, replay projection and replayed projector name the hero the side sees alone"
    );
    assert_eq!(
        told.map(|(_, image_held)| image_held),
        [false; 3],
        "the image in the fog is in no view"
    );
}

#[test]
fn an_enemy_that_sees_the_hero_beside_its_image_is_told_no_hero_in_live_and_replay() {
    let (world, _hero, illusion) = a_hero_in_sight_with_an_image_at(true);
    let told = dire_told_of_radiant_hero(&world, illusion);
    assert_eq!(
        told.map(|(unit, _)| unit),
        [None; 3],
        "a side that sees an image beside the hero cannot tell which is which"
    );
}
