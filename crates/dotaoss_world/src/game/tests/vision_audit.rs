//! The trusted vision audit: who sees each seat's hero, what the other side would still
//! see with its Observer Wards and lit Watchers left out, and whom each is credited to.
//! Every audit agrees with [`World::shows`], and none of it moves the fingerprint.

use dotaoss_core::{
    CellGrid, LAMP_CHANNEL_TICKS, MAPS, MELEE_CREEP, ModFlags, ModifierKind,
    OBJECTIVES_OPEN_AFTER_HORN, OBSERVER_WARD, SENTRY_WARD, map_of, rules,
};
use dotaoss_proto::{
    EffectId, EntityId, HeroId, Inflictor, ItemId, MapId, Order, Pick, SlotId, Target, Team,
    UnitKind, Vec2,
};

use crate::game::{
    Command, Entity, HeroVisionAudit, Modifier, TrustedCommand, VisionSourceKind, World, wire_id,
};

use super::support::*;

/// The audit row of a seat, checked against what the views show.
fn audit_of(world: &World, slot: u8) -> HeroVisionAudit {
    let mut rows = Vec::new();
    world.audit_hero_vision(&mut rows);
    for row in &rows {
        let enemy = if row.team == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        let hero = world.of_wire(row.hero_id()).expect("audited hero");
        assert_eq!(row.seen_by_enemy, world.shows(enemy, hero), "{row:?}");
        if row.seen_without_wards_or_watchers {
            assert!(
                row.seen_by_enemy,
                "leaving sources out shows no more: {row:?}"
            );
        }
        if !row.seen_by_enemy {
            assert!(row.marginal_sources.is_empty(), "{row:?}");
        }
    }
    rows.into_iter()
        .find(|row| row.seat == SlotId::new(slot).expect("slot fits"))
        .expect("an audit row for the seat")
}

fn observer(world: &mut World, planter: Option<Entity>, team: Team, at: Vec2) -> Entity {
    let by = (planter, Some(Inflictor::Item(ItemId::OBSERVER_WARD)));
    world.spawn_ward(&OBSERVER_WARD, (team, at), 6000, by)
}

fn sentry(world: &mut World, planter: Option<Entity>, team: Team, at: Vec2) -> Entity {
    let by = (planter, Some(Inflictor::Item(ItemId::SENTRY_WARD)));
    world.spawn_ward(&SENTRY_WARD, (team, at), 6000, by)
}

type CreditRow = (VisionSourceKind, EntityId, Option<SlotId>);

fn credit_rows(audit: &HeroVisionAudit) -> Vec<CreditRow> {
    audit
        .marginal_sources
        .iter()
        .map(|src| (src.kind, src.entity_id(), src.owner_seat))
        .collect()
}

fn ward_source(ward: Entity, owner_seat: Option<SlotId>) -> CreditRow {
    (VisionSourceKind::ObserverWard, wire_id(ward), owner_seat)
}

fn watcher_source(watcher: Entity, owner_seat: Option<SlotId>) -> CreditRow {
    (VisionSourceKind::Watcher, wire_id(watcher), owner_seat)
}

fn hidden_by(world: &mut World, hero: Entity, flags: ModFlags) {
    let cloak = ModifierKind::state(EffectId::SHADOW_DANCE, flags);
    world.put_modifier(hero, Modifier::from_delta(cloak, None, None, Some(3000)));
}

/// Where the fixtures stand east and west of the spot they are about.
const FIELD: [i32; 6] = [-600, 100, 400, 500, 600, 900];

/// A spot on level, open ground where every [`FIELD`] spot east or west of it stands clear
/// and sees it over an open line.
fn open_field(world: &World) -> Vec2 {
    let tier = |at: Vec2| world.ground.tier(at);
    (0..40)
        .flat_map(|row| {
            (0..40).map(move |column| Vec2::from_ints(2000 + 300 * column, 2000 + 300 * row))
        })
        .find(|&at| {
            FIELD.iter().all(|&dx| {
                let spot = at + Vec2::from_ints(dx, 0);
                world.clearance.stands_clear(spot)
                    && tier(spot) == tier(at)
                    && world.sight_block.clear(spot, tier(spot), at)
            })
        })
        .expect("open level ground somewhere on the map")
}

/// A Radiant hero in seat 0 and a Dire one in seat 1 on open ground, `apart` east.
fn two_seats(apart: i32) -> (World, Entity, Entity, Vec2) {
    let mut world = World::new(&crate::KITS);
    let at = open_field(&world);
    let radiant = seat_hero(&mut world, 0, Team::Radiant, at);
    let dire = seat_hero(&mut world, 1, Team::Dire, at + Vec2::from_ints(apart, 0));
    world.settle();
    (world, radiant, dire, at)
}

#[test]
fn plain_hero_sight_is_seen_without_wards_and_credits_nobody() {
    let (world, _, _, _) = two_seats(600);
    for slot in [0, 1] {
        let audit = audit_of(&world, slot);
        assert!(audit.seen_by_enemy);
        assert!(audit.seen_without_wards_or_watchers);
        assert!(audit.marginal_sources.is_empty());
    }
    let (far, _, _, _) = two_seats(6000);
    let audit = audit_of(&far, 0);
    assert!(!audit.seen_by_enemy);
    assert!(!audit.seen_without_wards_or_watchers);
}

#[test]
fn an_observer_on_the_cliff_alone_sees_the_hero_a_low_viewer_misses_uphill() {
    let (mut world, fiend, high, _) = fiend_across_a_cliff(true);
    assert_eq!(world.team.get(fiend), Some(&Team::Dire));
    let radiant = seat_hero(&mut world, 1, Team::Radiant, high);
    world.settle();
    let audit = audit_of(&world, 1);
    assert_eq!(audit.hero_id(), wire_id(radiant));
    assert!(!audit.seen_by_enemy, "no sight uphill");
    let ward = observer(&mut world, Some(fiend), Team::Dire, high);
    world.settle();
    let audit = audit_of(&world, 1);
    assert!(audit.seen_by_enemy, "the ward on the cliff sees it");
    assert!(!audit.seen_without_wards_or_watchers);
    assert_eq!(
        credit_rows(&audit),
        vec![ward_source(ward, Some(SlotId::of::<0>()))]
    );
}

#[test]
fn an_observer_outside_the_roshan_pit_does_not_see_into_it() {
    let map = map_of(MapId(0));
    let zone = map.boss_zones.first().expect("a pit");
    let mut world = World::on_map(&crate::KITS, map);
    for unit in world.entities.iter().collect::<Vec<_>>() {
        world.despawn(unit);
    }
    let (outside, inside, _) = pit_boundary_pair(&world, zone, true);
    let radiant = seat_hero(&mut world, 0, Team::Radiant, inside);
    let outer = observer(&mut world, None, Team::Dire, outside);
    world.settle();
    let audit = audit_of(&world, 0);
    assert_eq!(audit.hero_id(), wire_id(radiant));
    assert!(!audit.seen_by_enemy, "the pit's rim hides it");
    world.despawn(outer);
    let inner = observer(&mut world, None, Team::Dire, inside);
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy);
    assert!(!audit.seen_without_wards_or_watchers);
    assert_eq!(credit_rows(&audit), vec![ward_source(inner, None)]);
}

#[test]
fn an_invisible_hero_needs_both_an_observer_and_a_sentry_and_an_ally_frees_the_ward() {
    let (mut world, radiant, dire, at) = two_seats(6000);
    hidden_by(&mut world, radiant, ModFlags::INVISIBLE);
    let ward = observer(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(900, 0),
    );
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(!audit.seen_by_enemy, "no True Sight");
    assert!(!audit.seen_without_wards_or_watchers);
    sentry(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(-600, 0),
    );
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy, "the Observer sees, the Sentry detects");
    assert!(
        !audit.seen_without_wards_or_watchers,
        "a Sentry gives no ordinary sight"
    );
    assert_eq!(
        credit_rows(&audit),
        vec![ward_source(ward, Some(SlotId::of::<1>()))]
    );
    world.transform.get_mut(dire).expect("standing").pos = at + Vec2::from_ints(500, 0);
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy);
    assert!(
        audit.seen_without_wards_or_watchers,
        "the Dire hero sees it too"
    );
    assert_eq!(
        credit_rows(&audit),
        vec![ward_source(ward, Some(SlotId::of::<1>()))]
    );
}

#[test]
fn a_planted_sentrys_placement_sight_lasts_twelve_seconds_and_is_never_credited() {
    let (mut world, radiant, dire, at) = two_seats(6000);
    hidden_by(&mut world, radiant, ModFlags::INVISIBLE);
    let ward = observer(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(900, 0),
    );
    world.transform.get_mut(dire).expect("standing").pos = at + Vec2::from_ints(400, 0);
    hand_item(&mut world, dire, ItemId::SENTRY_WARD, 1);
    world.settle();
    let mut events = Vec::new();
    let spot = at + Vec2::from_ints(100, 0);
    assert!(
        world.use_item(dire, 0, Target::Pos(spot), &mut events),
        "planted"
    );
    world.transform.get_mut(dire).expect("standing").pos = at + Vec2::from_ints(6000, 0);
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy);
    assert!(audit.seen_without_wards_or_watchers, "150 placement sight");
    assert_eq!(
        credit_rows(&audit),
        vec![ward_source(ward, Some(SlotId::of::<1>()))]
    );
    run(&mut world, rules::SENTRY_PLACEMENT_VISION_TICKS + 1);
    world.transform.get_mut(radiant).expect("standing").pos = at;
    world.settle();
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy, "still detected under the Observer");
    assert!(
        !audit.seen_without_wards_or_watchers,
        "placement sight is gone"
    );
}

#[test]
fn a_smoked_hero_under_an_observer_and_a_sentry_is_seen_by_nobody() {
    let (mut world, radiant, dire, at) = two_seats(6000);
    hand_item(&mut world, radiant, ItemId::SMOKE_OF_DECEIT, 1);
    world.settle();
    let mut events = Vec::new();
    assert!(
        world.use_item(radiant, 0, Target::None, &mut events),
        "smoked"
    );
    observer(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(900, 0),
    );
    sentry(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(-600, 0),
    );
    world.settle();
    assert!(world.stats.get(radiant).expect("stats").true_sight_immune);
    let audit = audit_of(&world, 0);
    assert!(!audit.seen_by_enemy);
    assert!(!audit.seen_without_wards_or_watchers);
    assert!(audit.marginal_sources.is_empty());
}

/// The Dota map with its objectives, Radiant in seat 0 and Dire in seat 1, past the horn,
/// and the Watcher of the Radiant jungle above the bounty rune.
fn a_watcher_match() -> (World, Entity, Vec2) {
    let mut cfg = config_on(MapId(0));
    cfg.picks = [Team::Radiant, Team::Dire]
        .into_iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId::new(slot as u8).expect("slot fits"),
            team,
            hero: dotaoss_proto::HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.clock_shift.game =
        dotaoss_proto::Ticks::new(world.schedule().horn + OBJECTIVES_OPEN_AFTER_HORN);
    let at = map_of(MapId(0)).watchers[4];
    let watcher = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Watcher)
                && world.transform.get(e).is_some_and(|t| t.pos == at)
        })
        .expect("the Watcher");
    world.step();
    (world, watcher, at)
}

/// A spot by the Watcher that Dire's sight takes in with its hero gone home: the Watcher's.
fn lit_spot(world: &World, at: Vec2) -> Vec2 {
    let ring = [
        (350, 0),
        (250, 250),
        (0, 350),
        (-250, 250),
        (-350, 0),
        (-250, -250),
        (0, -350),
        (250, -250),
    ];
    ring.into_iter()
        .map(|(dx, dy)| at + Vec2::from_ints(dx, dy))
        .find(|spot| world.clearance.stands_clear(*spot) && world.can_see_point(Team::Dire, *spot))
        .expect("the lit Watcher sees round it")
}

fn place_seat(world: &mut World, slot: usize, at: Vec2) {
    let hero = world.seats[slot].unit.expect("standing");
    world.transform.get_mut(hero).expect("standing").pos = at;
    world.set_order(hero, crate::game::UnitOrder::Stand);
    world.settle();
}

/// Seat `slot` channels at the Watcher from beside it until the channel runs out.
fn light(world: &mut World, slot: usize, watcher: Entity, at: Vec2) {
    place_seat(world, slot, at + Vec2::from_ints(100, 0));
    let order = Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(wire_id(watcher)),
    };
    let seat = world.seats[slot].slot;
    assert_eq!(world.validate_order(seat, None, &order), Ok(()));
    let command = Command::unit(seat, None, order, dotaoss_proto::QueueMode::Now, 0);
    world.advance_trusted(&[command.into()]);
    run(world, LAMP_CHANNEL_TICKS + rules::TICKS_PER_SECOND);
}

#[test]
fn a_lit_watcher_credits_its_lighter_past_death_until_it_is_put_out() {
    let (mut world, watcher, at) = a_watcher_match();
    light(&mut world, 1, watcher, at);
    assert_eq!(world.lit_for(watcher), Some(Team::Dire));
    assert_eq!(world.watcher_lighter(watcher), Some(SlotId::of::<1>()));
    place_seat(&mut world, 1, map_of(MapId(0)).fountains[1]);
    place_seat(&mut world, 0, map_of(MapId(0)).fountains[0]);
    let spot = lit_spot(&world, at);
    place_seat(&mut world, 0, spot);
    let source = watcher_source(watcher, Some(SlotId::of::<1>()));
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy, "the lit Watcher sees it for Dire");
    assert!(!audit.seen_without_wards_or_watchers);
    assert_eq!(credit_rows(&audit), vec![source]);
    let lighter = world.seats[1].unit.expect("standing");
    world.kill_by_hp_removal_from(None, lighter, None);
    world.settle();
    assert!(!world.alive(lighter));
    assert_eq!(
        world.watcher_lighter(watcher),
        Some(SlotId::of::<1>()),
        "kept past death"
    );
    assert_eq!(credit_rows(&audit_of(&world, 0)), vec![source]);
    light(&mut world, 0, watcher, at);
    assert_eq!(world.lit_for(watcher), None, "put out");
    assert_eq!(world.watcher_lighter(watcher), None);
    assert_eq!(world.watcher_lighters().count(), 0);
}

#[test]
fn a_watcher_lit_by_no_channel_is_credited_to_no_seat() {
    let (mut world, watcher, at) = a_watcher_match();
    let grant = ModifierKind::VisionGrant {
        side: Team::Dire,
        day: dotaoss_core::WATCHER_DAY_VISION,
        night: dotaoss_core::WATCHER_NIGHT_VISION,
    };
    world.put_modifier(watcher, Modifier::new(grant, None, None, Some(600)));
    place_seat(&mut world, 1, map_of(MapId(0)).fountains[1]);
    place_seat(&mut world, 0, map_of(MapId(0)).fountains[0]);
    let spot = lit_spot(&world, at);
    place_seat(&mut world, 0, spot);
    assert_eq!(world.watcher_lighter(watcher), None);
    let audit = audit_of(&world, 0);
    assert!(audit.seen_by_enemy);
    assert_eq!(credit_rows(&audit), vec![watcher_source(watcher, None)]);
}

#[test]
fn watcher_provenance_and_audits_move_no_fingerprint_and_no_simulation() {
    let (mut world, watcher, at) = a_watcher_match();
    light(&mut world, 1, watcher, at);
    assert!(world.watcher_lighter(watcher).is_some());
    let mut forgotten = world.clone();
    forgotten.watcher_lightings = crate::engine::SparseTable::new();
    assert_eq!(
        world.hash(),
        forgotten.hash(),
        "provenance is no part of the state"
    );
    let mut rows = Vec::new();
    for _ in 0..60 {
        world.audit_hero_vision(&mut rows);
        world.step();
        forgotten.step();
        assert_eq!(world.hash(), forgotten.hash());
    }
}

#[test]
fn audit_rows_are_reused_without_reallocating_their_sources() {
    let (mut world, radiant, dire, at) = two_seats(6000);
    hidden_by(&mut world, radiant, ModFlags::INVISIBLE);
    observer(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(900, 0),
    );
    sentry(
        &mut world,
        Some(dire),
        Team::Dire,
        at + Vec2::from_ints(-600, 0),
    );
    world.settle();
    let mut rows = Vec::new();
    world.audit_hero_vision(&mut rows);
    assert_eq!(rows.len(), 2);
    let (outer, inner) = (rows.as_ptr(), rows[0].marginal_sources.as_ptr());
    assert_eq!(rows[0].marginal_sources.len(), 1);
    world.audit_hero_vision(&mut rows);
    assert_eq!(rows.as_ptr(), outer);
    assert_eq!(rows[0].marginal_sources.as_ptr(), inner);
}

#[test]
fn audits_agree_with_the_views_while_ten_heroes_walk_to_the_middle() {
    let mut cfg = config_on(MapId(0));
    cfg.picks = (0..10)
        .map(|slot| Pick {
            slot: SlotId::new(slot).expect("slot fits"),
            team: if slot < 5 { Team::Radiant } else { Team::Dire },
            hero: dotaoss_proto::HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.clock_shift.game = dotaoss_proto::Ticks::new(world.schedule().horn);
    let middle = Vec2::from_ints(9200, 9200);
    let commands: Vec<TrustedCommand> = world
        .seats
        .iter()
        .map(|seat| {
            Command::unit(
                seat.slot,
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(middle),
                },
                dotaoss_proto::QueueMode::Now,
                0,
            )
            .into()
        })
        .collect();
    world.advance_trusted(&commands);
    let mut rows = Vec::new();
    let mut seen = 0;
    for _ in 0..40 * rules::TICKS_PER_SECOND {
        world.step();
        let _ = audit_of(&world, 0);
        world.audit_hero_vision(&mut rows);
        assert_eq!(rows.len(), 10);
        seen += rows.iter().filter(|row| row.seen_by_enemy).count();
    }
    assert!(seen > 0, "the sides meet in the middle");
}

/// A seat's order, validated as a client's is, and one tick on.
fn ordered(world: &mut World, slot: u8, order: Order) {
    let slot = SlotId::new(slot).expect("slot fits");
    assert_eq!(
        world.validate_order(slot, None, &order),
        Ok(()),
        "{order:?}"
    );
    world.advance_trusted(&[
        Command::unit(slot, None, order, dotaoss_proto::QueueMode::Now, 0).into(),
    ]);
}

/// Steps until `done`, at most `limit` ticks; the audit of `slot` on the tick it came.
fn audit_when(
    world: &mut World,
    slot: u8,
    limit: u32,
    done: impl Fn(&World) -> bool,
) -> HeroVisionAudit {
    for _ in 0..limit {
        if done(world) {
            return audit_of(world, slot);
        }
        world.step();
    }
    panic!("the awaited tick never came");
}

#[test]
fn a_tree_felled_by_a_quelling_blade_after_the_pass_is_audited_as_the_pass_saw_it() {
    let (mut world, _, middle) = a_hero_below_the_row();
    let behind = seat_hero(&mut world, 1, Team::Dire, middle + Vec2::from_ints(0, 320));
    put_on(&mut world, behind, ModifierKind::Stunned, 3000);
    world.settle();
    assert!(
        !audit_of(&world, 1).seen_by_enemy,
        "the tree stands between"
    );
    let blade = Order::Use {
        slot: dotaoss_proto::ItemSlot::of::<0>(),
        target: Target::Pos(middle),
    };
    world.sight_scratch.verify_fresh_trace();
    ordered(&mut world, 0, blade);
    let felled = audit_when(&mut world, 1, rules::TICKS_PER_SECOND, |world| {
        world.trees.felled().count() == 1
    });
    // PATH-16 (Dota 7.42a): felling a tree refreshes Fog of War on the same tick.
    assert!(
        felled.seen_by_enemy,
        "the felling tick sees through the gap"
    );
    assert!(felled.seen_without_wards_or_watchers);
    world.step();
    let next = audit_of(&world, 1);
    assert!(next.seen_by_enemy, "the next pass sees through the gap");
    assert!(next.seen_without_wards_or_watchers);
}

/// A melee Radiant hero sat in seat `slot` at a spot.
fn sven(world: &mut World, slot: u8, at: Vec2) -> Entity {
    let slot = SlotId::new(slot).expect("slot fits");
    let hero = world.spawn_hero(Team::Radiant, at, slot, dotaoss_proto::HeroId::SVEN);
    let mut seat = crate::game::Seat::new(
        slot,
        Team::Radiant,
        dotaoss_proto::HeroId::SVEN,
        0,
        rules::STASH_SLOTS,
    );
    seat.unit = Some(hero);
    world.seats.push(seat);
    hero
}

#[test]
fn an_observer_killed_on_the_tick_keeps_its_credit_for_that_ticks_pass() {
    let (mut world, _, dire, at) = two_seats(6000);
    let ward_at = at + Vec2::from_ints(900, 0);
    let ward = observer(&mut world, Some(dire), Team::Dire, ward_at);
    let striker = sven(&mut world, 2, ward_at + Vec2::from_ints(100, 0));
    sentry(
        &mut world,
        Some(striker),
        Team::Radiant,
        ward_at + Vec2::from_ints(200, 0),
    );
    world.settle();
    let credit = vec![ward_source(ward, Some(SlotId::of::<1>()))];
    assert_eq!(credit_rows(&audit_of(&world, 0)), credit);
    ordered(
        &mut world,
        2,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(wire_id(ward)),
        },
    );
    let killed = audit_when(&mut world, 0, 30 * rules::TICKS_PER_SECOND, |world| {
        !world.alive(ward)
    });
    assert!(killed.seen_by_enemy, "the pass ran while the ward stood");
    assert!(!killed.seen_without_wards_or_watchers);
    assert_eq!(
        credit_rows(&killed),
        credit,
        "still the ward's, and its planter's"
    );
    world.step();
    assert!(
        !audit_of(&world, 0).seen_by_enemy,
        "gone with the next pass"
    );
}

#[test]
fn a_watcher_put_out_on_the_tick_keeps_its_lighters_credit_for_that_ticks_pass() {
    let (mut world, watcher, at) = a_watcher_match();
    light(&mut world, 1, watcher, at);
    place_seat(&mut world, 1, map_of(MapId(0)).fountains[1]);
    place_seat(&mut world, 0, at + Vec2::from_ints(100, 0));
    let credit = vec![watcher_source(watcher, Some(SlotId::of::<1>()))];
    assert_eq!(credit_rows(&audit_of(&world, 0)), credit);
    ordered(
        &mut world,
        0,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(wire_id(watcher)),
        },
    );
    let out = audit_when(&mut world, 0, 3 * rules::TICKS_PER_SECOND, |world| {
        world.lit_for(watcher).is_none()
    });
    assert_eq!(world.watcher_lighter(watcher), None, "the lighting is over");
    assert!(out.seen_by_enemy, "the pass ran while it was lit");
    assert!(!out.seen_without_wards_or_watchers);
    assert_eq!(
        credit_rows(&out),
        credit,
        "credited to the seat that lit it"
    );
}

#[test]
fn an_observer_planted_by_a_tempest_double_keeps_its_seat_after_the_double_expires() {
    use super::support::HeroTestFixture;
    let mut fx = HeroTestFixture::new(dotaoss_proto::HeroId::ARC_WARDEN, 1500);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 25, [1, 1, 1, 1, 1]);
    let target = Target::Pos(fx.mid + Vec2::from_ints(300, 0));
    assert!(
        fx.world
            .begin_ability(fx.hero, crate::game::BookSlot::new(4), target)
    );
    let double = audit_when(&mut fx.world, 0, 3 * rules::TICKS_PER_SECOND, |world| {
        !world.arc_warden.doubles.is_empty()
    });
    assert_eq!(double.seat, SlotId::of::<0>());
    let double = fx.world.arc_warden.doubles[0].body;
    let pudge = fx.foe;
    put_on(&mut fx.world, pudge, ModifierKind::Stunned, 6000);
    let spot = fx.mid + Vec2::from_ints(1200, 0);
    let observer = (ItemId::OBSERVER_WARD, &OBSERVER_WARD);
    assert!(
        fx.world
            .stand_ward(double, Target::Pos(spot), observer, 6000, 2000),
        "planted"
    );
    let ward = the_ward(&fx.world);
    let main = fx.hero;
    fx.world.transform.get_mut(main).expect("standing").pos = fx.mid - Vec2::from_ints(4000, 0);
    fx.world.set_order(main, crate::game::UnitOrder::Stand);
    let after = audit_when(&mut fx.world, 1, 120 * rules::TICKS_PER_SECOND, |world| {
        world.arc_warden.doubles.is_empty() && !world.entities.contains(double)
    });
    assert!(after.seen_by_enemy, "the double's ward still sees Pudge");
    assert!(!after.seen_without_wards_or_watchers);
    assert_eq!(
        credit_rows(&after),
        vec![ward_source(ward, Some(SlotId::of::<0>()))]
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
fn a_hero_below_the_row() -> (World, Entity, Vec2) {
    let mut world = World::on_terrain(&crate::KITS, &MAPS[1], row_terrain());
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

/// A walkable cell crossed by a sloping installed pit edge: its center is on the
/// requested side and a nearby viewer is on the other, without a terrain-height change.
fn pit_boundary_pair(
    world: &World,
    zone: &dotaoss_core::PitZone,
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

/// A Dire post that never walks.
const POST: dotaoss_core::UnitDef = dotaoss_core::UnitDef {
    move_speed: 0,
    ..MELEE_CREEP
};

#[test]
fn warm_vision_matches_fresh_sight_when_a_viewer_moves_uphill_or_gains_flying_vision() {
    let mut world = World::new(&crate::KITS);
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
fn the_client_pictures_the_servers_sight_cell_for_cell() {
    use dotaoss_client_sdk::{AckPolicy, ClientSession, MatchStatic, SessionOptions, SightGround};
    let map = map_of(MapId(0));
    let mut world = World::on_map(&crate::KITS, map);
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
    let dire_view = world.view(Team::Dire);
    session
        .ingest_tick(
            dotaoss_proto::SideRecord::new(
                dire_view.tick,
                Team::Dire,
                dire_view,
                Vec::new(),
                Vec::new(),
            ),
            &mut (),
        )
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
    use dotaoss_client_sdk::{MatchStatic, SightGround};
    use dotaoss_core::{WATCHER, WATCHER_DAY_VISION, WATCHER_NIGHT_VISION};

    let mut world = World::on_map(&crate::KITS, map_of(MapId(0)));
    let buildings: Vec<_> = world.entities.iter().collect();
    for building in buildings {
        world.despawn(building);
    }
    let at = dotaoss_core::DOTA_WATCHERS[4];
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

#[test]
fn every_kind_of_unit_sees_within_the_farthest_sight_there_is() {
    use dotaoss_core::{FIXED_UNIT_DEFS, HEROES, ITEMS, MAX_VISION, NEUTRALS, UnitDef, UseSpec};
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
    let first = world.time_of_day().night;
    let turned = (0..rules::TICKS_PER_SECOND * 60 * 20).find(|_| {
        world.step();
        world.time_of_day().night != first
    });
    assert!(turned.is_some(), "the day turns");
    world.settle();
}

#[test]
fn pit_client_fog_matches_server_point_and_grid_sight_across_each_boundary_in_both_directions() {
    use dotaoss_client_sdk::{AckPolicy, ClientSession, MatchStatic, SessionOptions, SightGround};
    let map = map_of(MapId(0));
    let cfg = super::support::config_on(MapId(0));
    let statics = MatchStatic::new(&cfg.info()).expect("real full-map metadata");
    for zone in map.boss_zones {
        for target_inside in [false, true] {
            let mut world = World::on_map(&crate::KITS, map);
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
            let view1 = world.view(Team::Radiant);
            session
                .ingest_tick(
                    dotaoss_proto::SideRecord::new(
                        view1.tick,
                        Team::Radiant,
                        view1,
                        Vec::new(),
                        Vec::new(),
                    ),
                    &mut (),
                )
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
            let view2 = world.view(Team::Radiant);
            session
                .ingest_tick(
                    dotaoss_proto::SideRecord::new(
                        view2.tick,
                        Team::Radiant,
                        view2,
                        Vec::new(),
                        Vec::new(),
                    ),
                    &mut (),
                )
                .expect("next snapshot");
            let view = session.current().expect("snapshot");
            assert!(ground.sees(view, Team::Radiant, at));
            ground.lit(view, Team::Radiant, &mut lit);
            assert!(lit[cell.1 * rules::GRID_CELLS + cell.0]);
        }
    }
}

/// Shadow Fiend in Dire's seat 0 with his kit learned and his mana full, on
/// one side of a cliff (below it when `uphill`), facing a spot on the other
/// side; with the slot of the raze that lands on that spot.
fn fiend_across_a_cliff(
    uphill: bool,
) -> (
    crate::game::World,
    crate::game::Entity,
    dotaoss_proto::Vec2,
    u8,
) {
    let mut world = World::new(&crate::KITS);
    let (low, _, high) = nearby_elevations(&world.ground);
    let (stand, spot) = if uphill { (low, high) } else { (high, low) };
    let fiend = super::support::seat_hero(&mut world, 0, Team::Dire, stand);
    if let Some(book) = world.abilities.get_mut(fiend) {
        for held in book.slots.iter_mut() {
            held.level = 1;
        }
    }
    let facing = dotaoss_core::facing_towards(stand, spot);
    if let Some(at) = world.transform.get_mut(fiend) {
        at.facing = facing;
    }
    world.settle();
    world.fill_pools(fiend);
    let gap = dotaoss_core::isqrt64(stand.distance_squared(spot))
        / i64::from(dotaoss_proto::Fixed::ONE.raw);
    let reach = if gap <= 325 { 0 } else { 1 };
    assert!(
        dotaoss_core::raze_landing(stand, facing, reach)
            .within(spot, rules::units(rules::RAZE_RADIUS)),
        "the raze lands on the spot"
    );
    (world, fiend, spot, reach as u8)
}

fn nearby_elevations(
    ground: &crate::game::Ground,
) -> (
    dotaoss_proto::Vec2,
    dotaoss_proto::Vec2,
    dotaoss_proto::Vec2,
) {
    const RADIUS: usize = 6;
    for sy in RADIUS..crate::game::TERRAIN_CELLS - RADIUS {
        for sx in RADIUS..crate::game::TERRAIN_CELLS - RADIUS {
            if !ground.cell_walkable(sx, sy) {
                continue;
            }
            let source = Vec2::from_ints(
                sx as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                sy as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
            );
            let source_tier = ground.tier(source);
            let mut level = None;
            let mut uphill = None;
            for ty in sy - RADIUS..=sy + RADIUS {
                for tx in sx - RADIUS..=sx + RADIUS {
                    if (tx == sx && ty == sy) || !ground.cell_walkable(tx, ty) {
                        continue;
                    }
                    let target = Vec2::from_ints(
                        tx as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                        ty as i32 * rules::GRID_CELL_SIZE + rules::GRID_CELL_SIZE / 2,
                    );
                    match ground.tier(target).cmp(&source_tier) {
                        std::cmp::Ordering::Equal => level = Some(target),
                        std::cmp::Ordering::Greater
                            if !dotaoss_core::in_near_field(source, target) =>
                        {
                            uphill = Some(target);
                        }
                        std::cmp::Ordering::Greater => {}
                        std::cmp::Ordering::Less => {}
                    }
                    if let (Some(level), Some(uphill)) = (level, uphill) {
                        return (source, level, uphill);
                    }
                }
            }
        }
    }
    panic!("the Dota terrain needs a walkable elevation boundary");
}

/// The one ward standing on the map.
fn the_ward(world: &crate::game::World) -> crate::game::Entity {
    world
        .entities
        .iter()
        .find(|entity| world.kind.get(*entity) == Some(&UnitKind::Ward))
        .expect("a ward stands")
}
