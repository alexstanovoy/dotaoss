//! Fact 7 E2E tests for `EventKind::ItemProc` (V1): offensive and reactive item procs,
//! fog redaction (both hidden, carrier hidden with target visible, both visible), and
//! exact `TeamProjector` replay parity.

use std::collections::BTreeMap;

use bota_core::{DOTA_ID, item_by_key};
use bota_proto::{
    AbilitySlot, Cheat, EntityId, EventKind, Fixed, HeroId, ItemId, ItemSlot, LaneSet, Order,
    ReplayRecord, ServerMsg, Target, Team, UnitKind, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::wire_id;

use crate::harness::{ContractHarness, config_for, pick};

fn item_id(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"))
}

fn arena(heroes: [HeroId; 2]) -> ContractHarness {
    let picks = vec![
        pick(0, Team::Radiant, heroes[0]),
        pick(1, Team::Dire, heroes[1]),
    ];
    let mut cfg = config_for(DOTA_ID, picks, true);
    cfg.rules.wave_lanes = LaneSet { bits: 0 };
    ContractHarness::new_recorded(cfg)
}

fn live_item_procs(h: &ContractHarness, seat: usize, item: ItemId) -> Vec<(u32, EventKind)> {
    h.told[seat]
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::ItemProc { item: i, .. } if *i == item))
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActorTag {
    Hero(Team, HeroId),
    Other(Team, UnitKind),
}

fn live_actor_tag(h: &ContractHarness, seat: usize, id: EntityId) -> ActorTag {
    let e = h
        .local
        .entity_named(seat, id)
        .unwrap_or_else(|| panic!("unknown live handle {id:?} for seat {seat}"));
    let world = h.local.world();
    let team = world.team.get(e).copied().unwrap_or(Team::Neutral);
    if let Some(&hero) = world.hero.get(e) {
        ActorTag::Hero(team, hero)
    } else {
        ActorTag::Other(
            team,
            world.kind.get(e).copied().unwrap_or(UnitKind::CreepMelee),
        )
    }
}

fn live_proc_tags(
    h: &ContractHarness,
    seat: usize,
    item: ItemId,
) -> Vec<(u32, ItemId, Option<ActorTag>, Option<ActorTag>)> {
    live_item_procs(h, seat, item)
        .iter()
        .map(|(tick, ev)| match *ev {
            EventKind::ItemProc {
                item,
                carrier,
                target,
            } => (
                *tick,
                item,
                carrier.map(|id| live_actor_tag(h, seat, id)),
                target.map(|id| live_actor_tag(h, seat, id)),
            ),
            ref other => panic!("expected ItemProc, got {other:?}"),
        })
        .collect()
}

fn replay_proc_tags(
    records: &[ReplayRecord],
    team: Team,
    item: ItemId,
) -> Vec<(u32, ItemId, Option<ActorTag>, Option<ActorTag>)> {
    let mut projector = TeamProjector::new(team);
    let mut known: BTreeMap<EntityId, ActorTag> = BTreeMap::new();
    let mut out = Vec::new();
    for record in records {
        match projector.project_record(record) {
            Some(ServerMsg::Snapshot { view }) => {
                for u in view.units {
                    let tag = match u.hero {
                        Some(hero) => ActorTag::Hero(u.team, hero),
                        None => ActorTag::Other(u.team, u.kind),
                    };
                    known.insert(u.id, tag);
                }
            }
            Some(ServerMsg::Events { tick, events }) => {
                for ev in events {
                    if let EventKind::ItemProc {
                        item: i,
                        carrier,
                        target,
                    } = ev
                        && i == item
                    {
                        out.push((
                            tick,
                            i,
                            carrier.map(|id| {
                                *known
                                    .get(&id)
                                    .unwrap_or_else(|| panic!("unknown replay carrier {id:?}"))
                            }),
                            target.map(|id| {
                                *known
                                    .get(&id)
                                    .unwrap_or_else(|| panic!("unknown replay target {id:?}"))
                            }),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn replay_item_procs(records: &[ReplayRecord], team: Team, item: ItemId) -> Vec<(u32, EventKind)> {
    let mut projector = TeamProjector::new(team);
    let mut out = Vec::new();
    for record in records {
        if let Some(ServerMsg::Events { tick, events }) = projector.project_record(record) {
            for ev in events {
                if matches!(ev, EventKind::ItemProc { item: i, .. } if i == item) {
                    out.push((tick, ev));
                }
            }
        }
    }
    out
}

#[test]
fn offensive_attack_item_procs_emit_and_match_replay() {
    let mut h = arena([HeroId::AXE, HeroId::PUDGE]);
    let hero0 = h.local.hero_of(0).unwrap();
    let hero1 = h.local.hero_of(1).unwrap();
    let mid = Vec2::from_ints(8000, 8000);

    // Give both heroes lots of HP and mana so attacks never kill prematurely.
    h.cheat(0, Cheat::Levels { count: 24 });
    h.cheat(1, Cheat::Levels { count: 24 });
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(120, 0),
        },
    );

    let diffusal = item_id("item_diffusal_blade");
    let daedalus = item_id("item_greater_crit");
    let maelstrom = item_id("item_maelstrom");
    let basher = item_id("item_basher");
    let mkb = item_id("item_monkey_king_bar");
    let echo = item_id("item_echo_sabre");
    for item in [diffusal, daedalus, maelstrom, basher, mkb, echo] {
        h.cheat(0, Cheat::Item { item });
    }
    h.cheat(
        1,
        Cheat::Item {
            item: item_id("item_heart"),
        },
    );
    h.cheat(
        1,
        Cheat::Item {
            item: item_id("item_heart"),
        },
    );
    h.step_idle(2);

    let target_handle = h.handle_of(0, hero1).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(target_handle),
        },
    )]);
    // Keep hero1 alive while hero0 lands ~15 attacks so every PRD proc triggers.
    for _ in 0..10 {
        h.step_idle(30);
        if let Some(hp) = h.local.world_mut().health.get_mut(hero1) {
            hp.hp = Fixed::from_int(3000);
        }
        if let Some(mp) = h.local.world_mut().mana.get_mut(hero1) {
            mp.mana = Fixed::from_int(500);
        }
    }

    let rad_tag = ActorTag::Hero(Team::Radiant, HeroId::AXE);
    let dire_tag = ActorTag::Hero(Team::Dire, HeroId::PUDGE);
    let records = h.local.take_records();

    for item in [diffusal, daedalus, maelstrom, basher, mkb, echo] {
        let rad_live = live_proc_tags(&h, 0, item);
        let dire_live = live_proc_tags(&h, 1, item);
        assert!(
            !rad_live.is_empty(),
            "expected at least one ItemProc for {item:?}"
        );
        assert!(
            rad_live
                .iter()
                .all(|&(_, i, c, t)| i == item && c == Some(rad_tag) && t == Some(dire_tag)),
            "unexpected proc payload for {item:?}: {rad_live:?}"
        );
        assert_eq!(
            dire_live, rad_live,
            "mutually visible sides must see identical {item:?} procs"
        );
        assert_eq!(
            replay_proc_tags(&records, Team::Radiant, item),
            rad_live,
            "Radiant replay parity for {item:?}"
        );
        assert_eq!(
            replay_proc_tags(&records, Team::Dire, item),
            dire_live,
            "Dire replay parity for {item:?}"
        );
    }
    let _ = (wire_id(hero0), wire_id(hero1));
}

#[test]
fn battle_fury_cleave_emits_item_proc_only_when_cleaving_another_target() {
    let mut h = arena([HeroId::AXE, HeroId::PUDGE]);
    let hero0 = h.local.hero_of(0).unwrap();
    let hero1 = h.local.hero_of(1).unwrap();
    let mid = Vec2::from_ints(8000, 8000);
    h.cheat(0, Cheat::Levels { count: 10 });
    h.cheat(1, Cheat::Levels { count: 10 });
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(120, 0),
        },
    );
    let bfury = item_id("item_bfury");
    h.cheat(0, Cheat::Item { item: bfury });
    h.step_idle(2);

    // 1. Attack isolated hero1 with no secondary enemy in the cleave cone -> 0 Battle Fury procs.
    let target_handle = h.handle_of(0, hero1).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(target_handle),
        },
    )]);
    h.step_idle(35);
    assert!(
        live_item_procs(&h, 0, bfury).is_empty(),
        "isolated attack must not emit Battle Fury cleave proc"
    );

    // 2. Spawn a Dire creep directly behind hero1 in the cleave cone and attack again.
    h.local.world_mut().spawn_creep(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        mid + Vec2::from_ints(240, 0),
        1,
        0,
    );
    h.step_idle(45);

    let rad_live = live_proc_tags(&h, 0, bfury);
    let dire_live = live_proc_tags(&h, 1, bfury);
    assert!(
        !rad_live.is_empty(),
        "cleaving a secondary target must emit Battle Fury ItemProc"
    );
    assert_eq!(
        rad_live[0].2,
        Some(ActorTag::Hero(Team::Radiant, HeroId::AXE))
    );
    assert_eq!(
        rad_live[0].3,
        Some(ActorTag::Hero(Team::Dire, HeroId::PUDGE))
    );
    assert_eq!(dire_live, rad_live);

    let records = h.local.take_records();
    assert_eq!(replay_proc_tags(&records, Team::Radiant, bfury), rad_live);
    assert_eq!(replay_proc_tags(&records, Team::Dire, bfury), dire_live);
    let _ = wire_id(hero0);
}

#[test]
fn reactive_item_procs_linkens_lotus_aeon_and_raindrops_match_replay() {
    let mut h = arena([HeroId::LION, HeroId::AXE]);
    let hero0 = h.local.hero_of(0).unwrap();
    let hero1 = h.local.hero_of(1).unwrap();
    let mid = Vec2::from_ints(8000, 8000);

    h.cheat(0, Cheat::Levels { count: 18 });
    h.cheat(1, Cheat::Levels { count: 18 });
    // Find Lion's Hex and Finger of Death slots dynamically so innate ordering never breaks it.
    let lion_abilities = h
        .seat_view(0)
        .unit(h.handle_of(0, hero0).unwrap())
        .unwrap()
        .abilities
        .clone();
    let hex_slot = lion_abilities
        .iter()
        .position(|a| a.id == bota_proto::AbilityId::HEX)
        .expect("Lion Hex slot") as u8;
    let finger_slot = lion_abilities
        .iter()
        .position(|a| a.id == bota_proto::AbilityId::FINGER_OF_DEATH)
        .expect("Lion Finger of Death slot") as u8;
    h.learn_slots(0, &[hex_slot, finger_slot]);
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(350, 0),
        },
    );

    let linkens = item_id("item_sphere");
    let lotus = item_id("item_lotus_orb");
    let aeon = item_id("item_aeon_disk");
    let raindrops = item_id("item_infused_raindrop");

    // 1. Linken's Sphere blocks Lion Hex, and Lotus Orb reflects it back at Lion.
    h.cheat(1, Cheat::Item { item: linkens });
    h.cheat(1, Cheat::Item { item: lotus });
    h.cheat(0, Cheat::Refresh);
    h.cheat(1, Cheat::Refresh);
    h.step_idle(2);

    // Axe activates Lotus Orb on self (slot 1).
    let axe_self = h.handle_of(1, hero1).unwrap();
    h.step_orders(&[(
        1,
        None,
        Order::Use {
            slot: ItemSlot(1),
            target: Target::Unit(axe_self),
        },
    )]);
    // Lion casts Hex on Axe.
    let axe_from_rad = h.handle_of(0, hero1).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(hex_slot),
            target: Target::Unit(axe_from_rad),
        },
    )]);
    h.step_idle(5);

    // Move Axe away while reflected Hex on Lion and Axe's Lotus Orb expire (avoiding auto-attacks).
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(1800, 0),
        },
    );
    h.step_idle(200);
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(350, 0),
        },
    );

    // 2. Remove Linken's so Finger of Death lands; give Axe Infused Raindrops and Aeon Disk
    //    (dropping HP to 75% so Finger triggers both Infused Raindrops AND Aeon Disk Combo Breaker).
    h.local.world_mut().inventory.get_mut(hero1).unwrap().slots[0] = None;
    h.cheat(1, Cheat::Item { item: raindrops });
    h.cheat(1, Cheat::Item { item: aeon });
    h.cheat(0, Cheat::Refresh);
    h.step_idle(2);
    let max_hp = h.local.world().stats.get(hero1).unwrap().max_hp;
    h.local.world_mut().health.get_mut(hero1).unwrap().hp =
        Fixed::from_int(max_hp.to_int() * 75 / 100);
    let axe_from_rad = h.handle_of(0, hero1).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(finger_slot),
            target: Target::Unit(axe_from_rad),
        },
    )]);
    h.step_idle(30);

    let lion_tag = ActorTag::Hero(Team::Radiant, HeroId::LION);
    let axe_tag = ActorTag::Hero(Team::Dire, HeroId::AXE);
    let records = h.local.take_records();

    let check = |item: ItemId, expected_target: Option<ActorTag>| {
        let rad = live_proc_tags(&h, 0, item);
        let dire = live_proc_tags(&h, 1, item);
        assert!(
            !rad.is_empty(),
            "expected ItemProc for {item:?}; all procs: {:?}",
            h.told[0]
                .iter()
                .filter(|(_, ev)| matches!(ev, EventKind::ItemProc { .. }))
                .collect::<Vec<_>>()
        );
        assert_eq!(rad[0].2, Some(axe_tag), "{item:?} carrier");
        assert_eq!(rad[0].3, expected_target, "{item:?} target");
        assert_eq!(dire, rad, "{item:?} live parity");
        assert_eq!(
            replay_proc_tags(&records, Team::Radiant, item),
            rad,
            "{item:?} Radiant replay parity"
        );
        assert_eq!(
            replay_proc_tags(&records, Team::Dire, item),
            dire,
            "{item:?} Dire replay parity"
        );
    };

    check(linkens, None);
    check(lotus, Some(lion_tag));
    check(raindrops, Some(lion_tag));
    check(aeon, None);
    let _ = wire_id(hero0);
}

#[test]
fn item_proc_redacts_fogged_carrier_and_hides_completely_fogged_procs() {
    // 1. Carrier in fog hitting visible target: Sniper casts Assassinate (range 3000) with
    //    Phylactery from 2200 units away while Radiant has an Observer Ward on Dire hero.
    let mut h = arena([HeroId::SNIPER, HeroId::AXE]);
    let sniper = h.local.hero_of(0).unwrap();
    let axe = h.local.hero_of(1).unwrap();
    let axe_pos = Vec2::from_ints(8000, 8000);
    let sniper_pos = Vec2::from_ints(5800, 8000);

    h.cheat(0, Cheat::Levels { count: 18 });
    h.cheat(1, Cheat::Levels { count: 18 });
    // Sniper learns Assassinate (slot 3).
    h.learn_slots(0, &[3]);
    h.cheat(
        0,
        Cheat::Teleport {
            at: axe_pos + Vec2::from_ints(150, 0),
        },
    );
    h.cheat(1, Cheat::Teleport { at: axe_pos });
    // Place a Radiant Observer Ward on Axe so Radiant sees Axe even after Sniper teleports far away.
    let obs = item_id("item_ward_observer");
    let phylactery = item_id("item_phylactery");
    let diffusal = item_id("item_diffusal_blade");
    h.cheat(0, Cheat::Item { item: obs });
    h.cheat(0, Cheat::Item { item: phylactery });
    h.step_idle(2);
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(axe_pos + Vec2::from_ints(100, 0)),
        },
    )]);
    h.step_idle(2);

    // Move Sniper 2200 units away into fog (outside Axe's vision) and cast Assassinate on Axe.
    h.cheat(0, Cheat::Teleport { at: sniper_pos });
    h.step_idle(5);
    assert!(
        h.handle_of(1, sniper).is_none()
            || h.seat_view(1)
                .unit(h.handle_of(1, sniper).unwrap())
                .is_none(),
        "Dire must not see Sniper in fog"
    );
    let axe_handle = h.handle_of(0, axe).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(axe_handle),
        },
    )]);
    h.step_idle(90);

    // 2. Completely fogged proc: give Sniper Diffusal Blade and spawn a Neutral creep with mana
    //    next to Sniper in Radiant fog -> Radiant sees the proc, Dire sees NOTHING!
    h.cheat(0, Cheat::Item { item: diffusal });
    let creep = h.local.world_mut().spawn_neutral(
        bota_core::NeutralKind::SatyrSoulstealer,
        sniper_pos + Vec2::from_ints(200, 0),
        0,
        0,
    );
    h.step_idle(2);
    let creep_handle = h.handle_of(0, creep).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(creep_handle),
        },
    )]);
    h.step_idle(45);

    let records = h.local.take_records();

    // Check Phylactery (carrier in fog, target visible to Dire):
    let rad_phyl = live_proc_tags(&h, 0, phylactery);
    let dire_phyl = live_proc_tags(&h, 1, phylactery);
    assert!(!rad_phyl.is_empty(), "Radiant must see Phylactery proc");
    assert_eq!(
        rad_phyl[0].2,
        Some(ActorTag::Hero(Team::Radiant, HeroId::SNIPER))
    );
    assert_eq!(rad_phyl[0].3, Some(ActorTag::Hero(Team::Dire, HeroId::AXE)));
    assert_eq!(
        dire_phyl.len(),
        rad_phyl.len(),
        "Dire must still receive Phylactery proc on visible target"
    );
    assert_eq!(
        dire_phyl[0].2, None,
        "fogged carrier must be redacted to None for Dire"
    );
    assert_eq!(
        dire_phyl[0].3,
        Some(ActorTag::Hero(Team::Dire, HeroId::AXE))
    );

    // Replay parity for Phylactery!
    assert_eq!(
        replay_proc_tags(&records, Team::Radiant, phylactery),
        rad_phyl,
        "Radiant Phylactery replay parity"
    );
    assert_eq!(
        replay_proc_tags(&records, Team::Dire, phylactery),
        dire_phyl,
        "Dire Phylactery fog-redacted replay parity"
    );

    // Check completely fogged Diffusal proc on neutral creep:
    let rad_diff = live_proc_tags(&h, 0, diffusal);
    let dire_diff = live_proc_tags(&h, 1, diffusal);
    assert!(!rad_diff.is_empty(), "Radiant must see own Diffusal proc");
    assert!(
        dire_diff.is_empty(),
        "Dire must NOT see completely fogged Diffusal proc: {dire_diff:?}"
    );
    assert_eq!(
        replay_proc_tags(&records, Team::Radiant, diffusal),
        rad_diff
    );
    assert!(
        replay_item_procs(&records, Team::Dire, diffusal).is_empty(),
        "Dire replay must NOT leak completely fogged Diffusal proc"
    );
}
