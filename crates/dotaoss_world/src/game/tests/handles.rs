//! What a side does out of the other's sight changes nothing in the names the
//! other side is told.

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilitySlot, NavTarget, Order, OutgoingOrder, ServerMsg, Target, Team, encode_frame_to_vec,
};

use super::local::mid_config;
use super::support::{config, fiend_against_fiend};
use crate::Side;
use crate::game::{Fnv, Handles, OrderDelay, World, wire_id};
use crate::local::LocalMatch;

/// Ticks played: past the first creeps' clash, whose missiles and deaths
/// come and go in the radiant seat's sight.
const TICKS: u32 = rules::Schedule::of(rules::DOTA_PREGAME_TICKS).first_wave() + 1500;

/// Ticks between the dire hero's casts.
const CAST_EVERY: u32 = 20;

/// Per tick, the digests of what the radiant seat was sent and of the
/// radiant side's view in the simulation's own handles.
struct Seen {
    told: Vec<u64>,
    raw: Vec<u64>,
}

/// A two-fiend match where the radiant hero idles at home and the dire hero
/// learns its near raze; `busy`, it also casts it at the ground of its own
/// base, out of the radiant side's sight, whenever it can before the first
/// wave. Each raze's mark takes a slot and gives it back with its generation
/// bumped. Later, with units dying around it, a mark would also reorder which
/// freed slots the next units take, and the simulation walks its units in slot
/// order: what the other side sees would then change, not only what it is
/// called.
fn play(busy: bool) -> Seen {
    let (mut local, mut streams) =
        LocalMatch::new_with(&crate::KITS, &mid_config(), &[OrderDelay::NONE]).expect("a match");
    let mut seen = Seen {
        told: Vec::new(),
        raw: Vec::new(),
    };
    let near = AbilitySlot::of::<0>();
    let first_wave = local.world().schedule().first_wave();
    while local.tick() < TICKS {
        let mut told = Fnv::new();
        for msg in &streams[0] {
            encode_frame_to_vec(msg)
                .expect("a message fits a frame")
                .into_iter()
                .for_each(|byte| told.u8(byte));
        }
        seen.told.push(told.done());
        let raw_view = local.world().view(Team::Radiant);
        let raw = ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
            raw_view.tick,
            Team::Radiant,
            raw_view,
            Vec::new(),
            Vec::new(),
        )));
        let mut digest = Fnv::new();
        encode_frame_to_vec(&raw)
            .expect("a view fits a frame")
            .into_iter()
            .for_each(|byte| digest.u8(byte));
        seen.raw.push(digest.done());
        let tick = local.tick();
        let order = match tick {
            1 => Some(Order::Learn { slot: near }),
            _ if busy && tick < first_wave && tick.is_multiple_of(CAST_EVERY) => {
                Some(Order::Cast {
                    slot: near,
                    target: Target::None,
                })
            }
            _ => None,
        };
        let dire = order.map(|order| {
            OutgoingOrder::unit(
                tick,
                None,
                order,
                dotaoss_proto::Tick::new(tick),
                dotaoss_proto::QueueMode::Now,
            )
        });
        streams = local.step(&[&[], dire.as_slice()]).expect("a step");
    }
    seen
}

#[test]
fn what_a_side_does_out_of_sight_changes_no_name_it_tells_the_other() {
    let quiet = play(false);
    let busy = play(true);
    assert_ne!(
        quiet.raw, busy.raw,
        "the hidden razes shift the simulation's own handles in the radiant view"
    );
    let differs = quiet.told.iter().zip(&busy.told).position(|(a, b)| a != b);
    assert_eq!(
        differs, None,
        "the radiant seat was told otherwise from this tick"
    );
}

#[test]
fn handles_tell_view_canonicalizes_tethers_by_translated_id() {
    use crate::game::{Handles, World};
    use dotaoss_proto::{AbilityId, EntityId, Inflictor, TetherView, WorldView};

    let cfg = mid_config();
    let world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut handles = Handles::new(&cfg, &world);
    let mut view = WorldView {
        tick: dotaoss_proto::Tick::new(10),
        viewer: Some(Team::Radiant),
        tethers: (1000..1012u32)
            .map(|idx| TetherView {
                id: EntityId::new(idx, 2),
                inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                viewer: Team::Radiant,
                source: None,
                head: None,
                spans: Vec::new(),
            })
            .collect(),
        ..WorldView::default()
    };
    handles.tell_view(&world, &mut view);
    let ids: Vec<_> = view.tethers.iter().map(|t| t.id).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(
        ids, sorted,
        "WorldView::tethers must be sorted by translated wire EntityId after Handles::tell_view"
    );
}

#[test]
fn a_name_the_simulation_gives_a_unit_means_nothing_from_a_seat() {
    let mut cfg = config();
    cfg.picks = fiend_against_fiend();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.step();
    let mut handles = Handles::new(&cfg, &world);
    let mut view = world.view(Team::Radiant);
    handles.tell_view(&world, &mut view);
    let [own, foe] = [0, 1].map(|seat| wire_id(world.seats[seat].unit.expect("a hero")));
    let named = |side: Side, id| {
        let target = NavTarget::Unit(id);
        let heard = handles.heard(side, Some(id), Order::Move { target });
        let Order::Move {
            target: NavTarget::Unit(aim),
        } = heard.order()
        else {
            panic!("another order: {heard:?}");
        };
        assert_eq!(
            heard.unit(),
            Some(aim),
            "it is the same unit in both places"
        );
        world.of_wire(aim).map(wire_id)
    };
    let known = handles.name_of(Team::Radiant, own).expect("it was told");
    assert_eq!(named(Side::Radiant, known), Some(own));
    assert_eq!(
        named(Side::Dire, known),
        None,
        "the other side has names of its own"
    );
    assert_eq!(
        handles.name_of(Team::Radiant, foe),
        None,
        "it was not told of the foe"
    );
    assert_ne!(named(Side::Radiant, foe), Some(foe));
    for id in [own, foe] {
        assert_eq!(named(Side::Dire, id), None);
    }
}
