//! `EventKind::PositionDiscontinuity`: every instant in which a unit is put somewhere rather than
//! walked or carried there, told with its cause to the sides that saw it, in the live views, in
//! the replay's projection and under fog.

use bota_proto::{
    AbilityId, Cheat, EntityId, EventKind, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RelocationCause, ReplayRecord, ServerMsg, Target, Team, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::Entity;

use crate::harness::{ContractHarness, config_solo_mid, pick};
use crate::legality_parity::ability_slot;

const MID: Vec2 = Vec2::from_ints(7500, 7500);

/// One jump as a side is told it, minus the unit's handle.
type Told = (
    Option<Vec2>,
    Option<Vec2>,
    RelocationCause,
    Option<Inflictor>,
);

/// Two heroes `apart` from one another along the middle lane's diagonal by day, the second to
/// the north-east, both standing still unless their rules move them.
fn duel(
    heroes: [HeroId; 2],
    apart: i32,
    all_vision: bool,
    recorded: bool,
) -> (ContractHarness, Entity, Entity) {
    let picks = vec![
        pick(0, Team::Radiant, heroes[0]),
        pick(1, Team::Dire, heroes[1]),
    ];
    let cfg = config_solo_mid(picks, true);
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    if all_vision {
        h.cheat(0, Cheat::AllVision { on: true });
    }
    for seat in [0, 1] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        h.learn_slots(seat, &[0, 1, 2, 3, 4, 5]);
    }
    h.cheat(0, Cheat::TimeOfDay { night: false });
    h.cheat(0, Cheat::Teleport { at: MID });
    h.cheat(
        1,
        Cheat::Teleport {
            at: MID + Vec2::from_ints(apart * 7 / 10, apart * 7 / 10),
        },
    );
    // An order takes a few ticks to take effect.
    h.step_idle(8);
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    forget_told(&mut h);
    (h, own, foe)
}

fn unit_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, bearer)?)
}

/// Where the whole-map view has the unit now.
fn pos_of(h: &ContractHarness, bearer: Entity) -> Vec2 {
    h.local
        .world()
        .view_full()
        .unit(bota_server::game::wire_id(bearer))
        .expect("the unit stands somewhere")
        .pos
}

fn item_slot(h: &ContractHarness, seat: usize, bearer: Entity, item: ItemId) -> ItemSlot {
    let at = unit_of(h, seat, bearer)
        .unwrap()
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == item))
        .unwrap_or_else(|| panic!("seat {seat} holds no {item:?}"));
    ItemSlot(at as u8)
}

/// The jumps in the events a seat was told, with the unit each names.
fn told_to(h: &ContractHarness, seat: usize) -> Vec<(EntityId, Told)> {
    h.told[seat]
        .iter()
        .filter_map(|(_, event)| match event {
            EventKind::PositionDiscontinuity {
                entity,
                from,
                to,
                cause,
                inflictor,
            } => Some((*entity, (*from, *to, *cause, *inflictor))),
            _ => None,
        })
        .collect()
}

fn tell_of(h: &ContractHarness, seat: usize) -> Vec<Told> {
    told_to(h, seat).into_iter().map(|(_, told)| told).collect()
}

fn forget_told(h: &mut ContractHarness) {
    h.told.iter_mut().for_each(Vec::clear);
}

/// Plays ticks until `seat` has been told a jump, and no further: the units stand where the
/// jump put them when this returns.
fn until_told(h: &mut ContractHarness, seat: usize) {
    for _ in 0..120 {
        if !told_to(h, seat).is_empty() {
            return;
        }
        h.step_idle(1);
    }
    panic!("seat {seat} was told of no jump in four seconds");
}

fn cast(h: &mut ContractHarness, ability: AbilityId, target: Target) {
    let slot = ability_slot(h, 0, ability);
    h.step_orders(&[(0, None, Order::Cast { slot, target })]);
}

fn blink_dagger(h: &mut ContractHarness, own: Entity, to: Vec2) {
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::BLINK_DAGGER,
        },
    );
    let slot = item_slot(h, 0, own, ItemId::BLINK_DAGGER);
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot,
            target: Target::Pos(to),
        },
    )]);
}

const DAGGER: Option<Inflictor> = Some(Inflictor::Item(ItemId::BLINK_DAGGER));

#[test]
fn a_blink_dagger_tells_where_the_hero_stood_and_where_it_landed_to_its_own_side() {
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let from = pos_of(&h, own);
    blink_dagger(&mut h, own, from + Vec2::from_ints(0, 900));
    until_told(&mut h, 0);
    let landed = pos_of(&h, own);
    assert_ne!(landed, from);
    let mine = told_to(&h, 0);
    let [(entity, told)] = mine.as_slice() else {
        panic!("one jump is told, not {mine:?}");
    };
    assert_eq!(Some(*entity), h.handle_of(0, own));
    assert_eq!(
        *told,
        (Some(from), Some(landed), RelocationCause::Blink, DAGGER)
    );
    assert!(
        h.told[0].iter().any(
            |(_, event)| matches!(event, EventKind::ItemUsed { item, .. } if *item == ItemId::BLINK_DAGGER)
        ),
        "the use is told as it always was; the jump adds where it started"
    );
}

#[test]
fn an_ability_that_blinks_names_itself_as_the_cause() {
    let (mut h, own, _) = duel([HeroId::ANTIMAGE, HeroId::AXE], 4000, true, false);
    let from = pos_of(&h, own);
    cast(
        &mut h,
        AbilityId::ANTIMAGE_BLINK,
        Target::Pos(from + Vec2::from_ints(0, 700)),
    );
    until_told(&mut h, 0);
    let landed = pos_of(&h, own);
    assert_ne!(landed, from);
    assert_eq!(
        tell_of(&h, 0),
        [(
            Some(from),
            Some(landed),
            RelocationCause::Blink,
            Some(Inflictor::Ability(AbilityId::ANTIMAGE_BLINK))
        )]
    );
}

#[test]
fn walking_and_a_forced_motion_that_carries_a_unit_step_by_step_are_no_jump() {
    let (mut h, own, foe) = duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let start = pos_of(&h, own);
    h.step_orders(&[(
        0,
        None,
        Order::Move {
            target: Target::Pos(start + Vec2::from_ints(0, -1500)),
        },
    )]);
    h.step_idle(120);
    let walked = start.distance_squared(pos_of(&h, own));
    assert!(walked > Vec2::from_ints(800, 0).distance_squared(Vec2::ZERO));
    h.cheat(
        1,
        Cheat::Item {
            item: ItemId::FORCE_STAFF,
        },
    );
    let slot = item_slot(&h, 1, foe, ItemId::FORCE_STAFF);
    let before = pos_of(&h, foe);
    let me = h.handle_of(1, foe).unwrap();
    h.step_orders(&[(
        1,
        None,
        Order::Use {
            slot,
            target: Target::Unit(me),
        },
    )]);
    h.step_idle(40);
    assert!(
        pos_of(&h, foe).distance_squared(before)
            > Vec2::from_ints(400, 0).distance_squared(Vec2::ZERO),
        "the staff carried the hero far"
    );
    for seat in [0, 1] {
        assert_eq!(tell_of(&h, seat), [], "seat {seat}");
    }
}

#[test]
fn a_town_portal_scroll_tells_its_arrival_where_the_channel_said_it_would_land() {
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let from = pos_of(&h, own);
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        },
    );
    h.cheat(0, Cheat::Refresh);
    forget_told(&mut h);
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        },
    )]);
    for _ in 0..30 {
        if !h.seat_view(0).teleports.is_empty() {
            break;
        }
        h.step_idle(1);
    }
    let destination = h
        .seat_view(0)
        .teleports
        .first()
        .expect("the channel is told")
        .destination;
    assert_eq!(tell_of(&h, 0), [], "nothing has jumped while it channels");
    until_told(&mut h, 0);
    let landed = pos_of(&h, own);
    let [told] = tell_of(&h, 0)[..] else {
        panic!("one jump is told");
    };
    assert_eq!(told.0, Some(from));
    assert_eq!(told.1, Some(landed));
    assert_eq!(told.2, RelocationCause::Teleport);
    assert_eq!(told.3, Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)));
    assert_eq!(landed, destination, "it lands where the channel said");
}

#[test]
fn nether_swap_tells_each_unit_that_changed_places() {
    let (mut h, own, foe) = duel([HeroId::VENGEFUL_SPIRIT, HeroId::AXE], 700, true, false);
    let target = h.handle_of(0, foe).unwrap();
    cast(&mut h, AbilityId::NETHER_SWAP, Target::Unit(target));
    until_told(&mut h, 0);
    let swap = Some(Inflictor::Ability(AbilityId::NETHER_SWAP));
    let told = told_to(&h, 0);
    let [
        (first, (Some(first_from), Some(first_to), ..)),
        (second, (Some(second_from), Some(second_to), ..)),
    ] = told[..]
    else {
        panic!("both units are told with both ends: {told:?}");
    };
    let handles = [h.handle_of(0, own).unwrap(), h.handle_of(0, foe).unwrap()];
    assert!(
        [first, second].iter().all(|unit| handles.contains(unit)) && first != second,
        "one jump for each hero: {told:?}"
    );
    assert_eq!(
        (first_to, second_to),
        (second_from, first_from),
        "each took the other's place"
    );
    for (_, told) in &told {
        assert_eq!((told.2, told.3), (RelocationCause::Swap, swap));
    }
    let landed = |unit| {
        let id = h.handle_of(0, unit).unwrap();
        let (_, told) = told.iter().find(|(entity, _)| *entity == id).unwrap();
        (told.1, pos_of(&h, unit))
    };
    for unit in [own, foe] {
        let (told_to, now) = landed(unit);
        assert_eq!(
            told_to,
            Some(now),
            "{unit:?} stands where it was told to land"
        );
    }
}

#[test]
fn a_pull_to_a_spot_tells_a_forced_jump_to_both_sides() {
    let (mut h, _, foe) = duel([HeroId::DISRUPTOR, HeroId::AXE], 600, true, false);
    h.step_orders(&[(
        1,
        None,
        Order::Move {
            target: Target::Pos(MID + Vec2::from_ints(1500, 0)),
        },
    )]);
    h.step_idle(100);
    let target = h.handle_of(0, foe).unwrap();
    forget_told(&mut h);
    cast(&mut h, AbilityId::GLIMPSE, Target::Unit(target));
    until_told(&mut h, 0);
    let [(_, (Some(before), Some(landed), ..))] = told_to(&h, 0)[..] else {
        panic!("the pull is told with both ends: {:?}", told_to(&h, 0));
    };
    let within_a_step = |a: Vec2, b: Vec2| {
        a.distance_squared(b) < Vec2::from_ints(15, 0).distance_squared(Vec2::ZERO)
    };
    assert!(
        !within_a_step(before, landed),
        "Glimpse took the hero back: {before:?} to {landed:?}"
    );
    assert!(
        within_a_step(pos_of(&h, foe), landed),
        "it stands where it landed, give or take the tick's own step"
    );
    for seat in [0, 1] {
        assert_eq!(
            tell_of(&h, seat),
            [(
                Some(before),
                Some(landed),
                RelocationCause::Forced,
                Some(Inflictor::Ability(AbilityId::GLIMPSE))
            )],
            "seat {seat}"
        );
    }
}

#[test]
fn a_cheat_that_places_a_unit_tells_it_as_placed() {
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let from = pos_of(&h, own);
    let aim = MID + Vec2::from_ints(0, 1200);
    h.cheat(0, Cheat::Teleport { at: aim });
    until_told(&mut h, 0);
    let [(Some(told_from), Some(told_to), cause, None)] = tell_of(&h, 0)[..] else {
        panic!("one jump without a cause is told: {:?}", tell_of(&h, 0));
    };
    assert_eq!(told_from, from);
    assert_eq!(cause, RelocationCause::Placed);
    assert!(
        told_to.distance_squared(aim) < Vec2::from_ints(100, 0).distance_squared(Vec2::ZERO),
        "it lands on the clear ground next to the spot: {told_to:?}"
    );
}

#[test]
fn an_ability_that_puts_the_hero_down_at_once_is_told_once_as_a_blink_by_name() {
    let (mut h, own, foe) = duel([HeroId::PHANTOM_ASSASSIN, HeroId::AXE], 900, true, false);
    let target = h.handle_of(0, foe).unwrap();
    cast(&mut h, AbilityId::PHANTOM_STRIKE, Target::Unit(target));
    until_told(&mut h, 0);
    let landed = pos_of(&h, own);
    let told = told_to(&h, 0);
    let mine: Vec<_> = told
        .iter()
        .filter(|(unit, _)| Some(*unit) == h.handle_of(0, own))
        .collect();
    let [(_, (_, told_to, cause, inflictor))] = mine.as_slice() else {
        panic!("the strike is told once, not {told:?}");
    };
    assert_eq!(*cause, RelocationCause::Blink);
    assert_eq!(
        *told_to,
        Some(landed),
        "it stands where it was told to land"
    );
    assert_eq!(
        *inflictor,
        Some(Inflictor::Ability(AbilityId::PHANTOM_STRIKE))
    );
}

/// An instant move is a jump however short it is: the cause tells it, no distance does.
#[test]
fn short_and_long_instant_moves_are_told_by_cause_whatever_their_length() {
    // A short Blink Dagger hop (40 units, far below any distance threshold) is still a jump.
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let from = pos_of(&h, own);
    blink_dagger(&mut h, own, from + Vec2::from_ints(40, 0));
    until_told(&mut h, 0);
    let landed = pos_of(&h, own);
    assert_ne!(landed, from);
    assert!(
        landed.distance_squared(from) < Vec2::from_ints(100, 0).distance_squared(Vec2::ZERO),
        "short blink stayed short: from={from:?} landed={landed:?}"
    );
    assert_eq!(
        tell_of(&h, 0),
        [(Some(from), Some(landed), RelocationCause::Blink, DAGGER)]
    );

    // Both short instant ability blinks (Waning Rift) and long instant moves (Burrowstrike)
    // are told by cause with their own ability inflictor.
    let table = [
        (HeroId::PUCK, AbilityId::WANING_RIFT, 80),
        (HeroId::SAND_KING, AbilityId::BURROWSTRIKE, 350),
    ];
    for (hero, ability, ahead) in table {
        let (mut h, own, _) = duel([hero, HeroId::AXE], 4000, true, false);
        let from = pos_of(&h, own);
        cast(
            &mut h,
            ability,
            Target::Pos(from + Vec2::from_ints(ahead * 7 / 10, ahead * 7 / 10)),
        );
        until_told(&mut h, 0);
        let landed = pos_of(&h, own);
        assert_ne!(landed, from, "{hero:?} {ability:?}");
        let [(told_from, told_to, cause, inflictor)] =
            tell_of(&h, 0).try_into().unwrap_or_else(|told: Vec<_>| {
                panic!("{hero:?} {ability:?} is told once, not {told:?}")
            });
        assert_eq!(told_from, Some(from), "{hero:?} {ability:?}");
        assert_eq!(told_to, Some(landed), "{hero:?} {ability:?}");
        assert_eq!(cause, RelocationCause::Blink, "{hero:?} {ability:?}");
        assert_eq!(inflictor, Some(Inflictor::Ability(ability)));
    }
}

/// Every blink the replay tells `team`, with the whole run of ticks projected; the setup's own
/// placements are not among them.
fn blinks_in_replay(records: &[ReplayRecord], team: Team) -> Vec<Told> {
    let mut replay = TeamProjector::new(team);
    records
        .iter()
        .filter_map(|record| match replay.project_record(record)? {
            ServerMsg::Events { events, .. } => Some(events),
            _ => None,
        })
        .flatten()
        .filter_map(|event| match event {
            EventKind::PositionDiscontinuity {
                from,
                to,
                cause,
                inflictor,
                ..
            } if cause == RelocationCause::Blink => Some((from, to, cause, inflictor)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_blink_out_of_sight_is_told_as_its_start_alone_and_one_into_sight_as_its_end_alone() {
    // The foe stands 1400 up the lane from the hero: in sight by day, which reaches 1800.
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 1400, false, true);
    let start = pos_of(&h, own);
    assert!(
        unit_of(&h, 1, own).is_some(),
        "the foe sees the hero before it blinks"
    );
    let west = start - Vec2::from_ints(850, 850);
    blink_dagger(&mut h, own, west);
    until_told(&mut h, 0);
    let [(Some(told_from), Some(west), ..)] = tell_of(&h, 0)[..] else {
        panic!("its own side is told both ends: {:?}", tell_of(&h, 0));
    };
    assert_eq!(told_from, start);
    assert_eq!(pos_of(&h, own), west, "it stands where it was told to land");
    assert!(unit_of(&h, 1, own).is_none(), "and the foe loses it after");
    assert_eq!(
        tell_of(&h, 1),
        [(Some(start), None, RelocationCause::Blink, DAGGER)],
        "the foe saw it leave and does not learn where it went"
    );
    forget_told(&mut h);
    h.cheat(0, Cheat::Refresh);
    let slot = item_slot(&h, 0, own, ItemId::BLINK_DAGGER);
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot,
            target: Target::Pos(start),
        },
    )]);
    until_told(&mut h, 1);
    let [(None, Some(arrived), RelocationCause::Blink, DAGGER)] = tell_of(&h, 1)[..] else {
        panic!(
            "the foe sees it arrive from fog, and not where it stood: {:?}",
            tell_of(&h, 1)
        );
    };
    assert_eq!(arrived, pos_of(&h, own));
    let live = tell_of(&h, 1);
    let records = h.local.take_records();
    let projected = blinks_in_replay(&records, Team::Dire);
    assert_eq!(
        projected.len(),
        2,
        "the replay tells the Dire team both jumps: {projected:?}"
    );
    assert_eq!(
        projected[0],
        (Some(start), None, RelocationCause::Blink, DAGGER)
    );
    assert_eq!(
        &projected[1..],
        &live[..],
        "the second as the live view told it"
    );
}

#[test]
fn a_blink_in_fog_is_told_to_its_own_side_alone_in_view_and_replay() {
    let (mut h, own, _) = duel([HeroId::PUDGE, HeroId::AXE], 6000, false, true);
    let start = pos_of(&h, own);
    assert!(unit_of(&h, 1, own).is_none());
    blink_dagger(&mut h, own, start + Vec2::from_ints(0, 1000));
    until_told(&mut h, 0);
    assert_eq!(tell_of(&h, 0).len(), 1);
    assert_eq!(tell_of(&h, 1), []);
    let records = h.local.take_records();
    assert_eq!(blinks_in_replay(&records, Team::Dire), []);
    assert_eq!(blinks_in_replay(&records, Team::Radiant).len(), 1);
}

/// How a dash is aimed in the table below.
#[derive(Clone, Copy)]
enum Aim {
    Foe,
    Nowhere,
    Ahead(i32),
}

/// Casts that carry the hero a long way, each tick a step: no jump is told for one, however long
/// its step (a dash is movement, not a placement).
#[test]
fn dashes_charges_and_leaps_that_carry_the_hero_step_by_step_are_no_jump() {
    let table = [
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::CHARGE_OF_DARKNESS,
            Aim::Foe,
        ),
        (
            HeroId::STORM_SPIRIT,
            AbilityId::BALL_LIGHTNING,
            Aim::Ahead(1500),
        ),
        (HeroId::PRIMAL_BEAST, AbilityId::ONSLAUGHT, Aim::Ahead(1000)),
        (HeroId::MORPHLING, AbilityId::WAVEFORM, Aim::Ahead(900)),
        (HeroId::FACELESS_VOID, AbilityId::TIME_WALK, Aim::Ahead(600)),
        (HeroId::SLARK, AbilityId::POUNCE, Aim::Nowhere),
        (HeroId::MIRANA, AbilityId::LEAP, Aim::Nowhere),
        (HeroId::MAGNATAUR, AbilityId::SKEWER, Aim::Ahead(900)),
        (
            HeroId::EARTH_SPIRIT,
            AbilityId::ROLLING_BOULDER,
            Aim::Ahead(900),
        ),
        (HeroId::TUSK, AbilityId::SNOWBALL, Aim::Foe),
    ];
    for (hero, ability, aim) in table {
        let (mut h, own, foe) = duel([hero, HeroId::AXE], 1300, true, false);
        let start = pos_of(&h, own);
        let target = match aim {
            Aim::Foe => Target::Unit(h.handle_of(0, foe).unwrap()),
            Aim::Nowhere => Target::None,
            Aim::Ahead(distance) => {
                Target::Pos(start + Vec2::from_ints(distance * 7 / 10, distance * 7 / 10))
            }
        };
        cast(&mut h, ability, target);
        let mut far = 0;
        for _ in 0..120 {
            h.step_idle(1);
            let now = pos_of(&h, own);
            far = far.max(i64::from(start.x.to_int() - now.x.to_int()).abs());
        }
        assert!(
            far > 200,
            "{hero:?} {ability:?} carried the hero {far} units"
        );
        assert_eq!(tell_of(&h, 0), [], "{hero:?} {ability:?}");
    }
}
