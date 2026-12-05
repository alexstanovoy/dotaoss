use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EffectView, HeroId, Inflictor, ItemId, ItemSlot,
    Order, ServerMsg, SlotId, Target, Team, UnitKind, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;

use crate::harness::{ContractHarness, MAP0, config_for, pick};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn arena(hero: HeroId, recorded: bool) -> ContractHarness {
    let mut cfg = config_for(
        MAP0,
        vec![
            pick(0, Team::Radiant, hero),
            pick(1, Team::Dire, HeroId::AXE),
        ],
        true,
    );
    cfg.immortal_heroes = true;
    cfg.immortal_structures = true;
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    h.cheat(0, Cheat::AllVision { on: true });
    h.cheat(0, Cheat::Levels { count: 29 });
    h.cheat(0, Cheat::MaxAbilities);
    h.cheat(0, Cheat::Teleport { at: ARENA });
    h.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(450, 0),
        },
    );
    let foe = h.seat_view(0).player(SlotId(1)).unwrap().unit.unwrap();
    h.cheat(
        0,
        Cheat::Stun {
            target: Target::Unit(foe),
            ticks: 1800,
        },
    );
    h.cheat(0, Cheat::Refresh);
    h
}

fn main_body(h: &ContractHarness) -> &UnitView {
    let view = h.seat_view(0);
    let id = view.player(SlotId(0)).unwrap().unit.unwrap();
    view.unit(id).unwrap()
}

fn cast(h: &mut ContractHarness, ability: AbilityId, target: Target) {
    let slot = main_body(h)
        .abilities
        .iter()
        .position(|row| row.id == ability)
        .unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target,
        },
    )]);
}

fn clocks(h: &ContractHarness, seat: usize, ability: AbilityId) -> Vec<(u32, u32)> {
    h.seat_view(seat)
        .units
        .iter()
        .flat_map(|body| {
            body.effects.iter().filter(|effect| {
                effect.id == EffectId::TIMED_LIFE
                    && effect.inflictor == Some(Inflictor::Ability(ability))
            })
        })
        .map(|effect| (effect.ticks_left.unwrap(), effect.ticks_total.unwrap()))
        .collect()
}

fn assert_expiry(
    mut h: ContractHarness,
    ability: AbilityId,
    (left, total): (u32, u32),
    count: usize,
) -> ContractHarness {
    for _ in 0..120 {
        if !clocks(&h, 0, ability).is_empty() {
            break;
        }
        h.step_idle(1);
    }
    assert_eq!(clocks(&h, 0, ability), vec![(left, total); count]);
    let opposing_visible = h
        .spectator
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|body| {
            body.seen_by.is_some_and(|seen| seen.by(Team::Dire))
                && body.effects.iter().any(|effect| {
                    effect.id == EffectId::TIMED_LIFE
                        && effect.inflictor == Some(Inflictor::Ability(ability))
                })
        })
        .count();
    assert!(opposing_visible > 0, "the other side witnesses the summon");
    assert_eq!(
        clocks(&h, 1, ability),
        vec![(left, total); opposing_visible]
    );
    let ids: Vec<_> = h
        .seat_view(0)
        .units
        .iter()
        .filter(|body| {
            body.effects.iter().any(|effect| {
                effect.id == EffectId::TIMED_LIFE
                    && effect.inflictor == Some(Inflictor::Ability(ability))
            })
        })
        .map(|body| {
            assert!(!body.is_illusion);
            body.id
        })
        .collect();
    let born = h.seat_view(0).tick;
    h.step_idle(1);
    assert_eq!(clocks(&h, 0, ability), vec![(left - 1, total); count]);
    h.step_idle(left - 2);
    assert_eq!(h.seat_view(0).tick, born + left - 1);
    assert_eq!(clocks(&h, 0, ability), vec![(1, total); count]);
    h.step_idle(1);
    let at_expiry = h.seat_view(0);
    assert_eq!(at_expiry.tick, born + left);
    assert!(ids.iter().all(|&id| at_expiry.unit(id).is_none()));
    h
}

#[test]
fn tempest_double_uses_its_twenty_four_second_kill_timer() {
    let mut h = arena(HeroId::ARC_WARDEN, false);
    let at = main_body(&h).pos + Vec2::from_ints(200, 0);
    cast(&mut h, AbilityId::TEMPEST_DOUBLE, Target::Pos(at));
    // Build 6997 Tempest Double, rank 3: 24 seconds at 30 Hz.
    assert_expiry(h, AbilityId::TEMPEST_DOUBLE, (720, 720), 1);
}

#[test]
fn primal_split_spirits_share_one_expiry_and_return_the_hero() {
    let mut h = arena(HeroId::BREWMASTER, false);
    let original = main_body(&h).id;
    cast(&mut h, AbilityId::PRIMAL_SPLIT, Target::None);
    // Build 6997 Primal Split, rank 3: 24 seconds from the split at 30 Hz.
    let h = assert_expiry(h, AbilityId::PRIMAL_SPLIT, (720, 720), 3);
    assert_eq!(main_body(&h).id, original);
}

#[test]
fn serpent_wards_show_forty_five_seconds_and_expire_on_the_last_tick() {
    let mut h = arena(HeroId::SHADOW_SHAMAN, false);
    let at = main_body(&h).pos + Vec2::from_ints(200, 0);
    cast(&mut h, AbilityId::MASS_SERPENT_WARD, Target::Pos(at));
    // Build 6997 Mass Serpent Ward: 45 seconds and ten wards.
    assert_expiry(h, AbilityId::MASS_SERPENT_WARD, (1350, 1350), 10);
}

#[test]
fn leviathans_catch_fish_expires_thirty_seconds_after_it_spawns() {
    let mut h = arena(HeroId::TIDEHUNTER, false);
    let victim = h.seat_view(0).player(SlotId(1)).unwrap().unit.unwrap();
    // Both orders apply before the tick starts. Move Tidehunter outside the item's
    // PickupRadius after the kill produces the fish, so the timer can run.
    h.step_orders(&[
        (
            0,
            None,
            Order::Cheat {
                cheat: Cheat::Destroy {
                    target: Target::Unit(victim),
                },
            },
        ),
        (
            0,
            None,
            Order::Cheat {
                cheat: Cheat::Teleport {
                    at: ARENA - Vec2::from_ints(600, 0),
                },
            },
        ),
    ]);
    // Build 6997 Leviathan's Catch: 30 seconds, with the first tick already spent
    // between the kill order and the snapshot.
    assert_expiry(h, AbilityId::LEVIATHANS_CATCH, (899, 900), 1);
}

#[test]
fn bear_familiars_and_meepo_clones_have_no_kill_timer_or_illusion_marker() {
    for (hero, ability, kind, children) in [
        (
            HeroId::LONE_DRUID,
            Some(AbilityId::SPIRIT_BEAR),
            UnitKind::CreepHero,
            1,
        ),
        (
            HeroId::VISAGE,
            Some(AbilityId::SUMMON_FAMILIARS),
            UnitKind::CreepHero,
            2,
        ),
        (HeroId::MEEPO, None, UnitKind::Hero, 4),
    ] {
        let mut h = arena(hero, false);
        let original = main_body(&h).id;
        if let Some(ability) = ability {
            cast(&mut h, ability, Target::None);
        }
        h.step_idle(60);
        let bodies: Vec<_> = h
            .seat_view(0)
            .units
            .iter()
            .filter(|body| {
                body.team == Team::Radiant
                    && body.kind == kind
                    && body.id != original
                    && body.owner == Some(SlotId(0))
            })
            .collect();
        assert_eq!(bodies.len(), children, "{hero:?}");
        for body in bodies {
            assert!(!body.is_illusion);
            assert!(
                !body
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::TIMED_LIFE)
            );
        }
    }
}

type EffectClock = (Option<u32>, Option<u32>);

fn image_sheet(view: &bota_proto::WorldView) -> Vec<(bool, Vec<EffectClock>)> {
    let mut rows: Vec<_> = view
        .units
        .iter()
        .filter(|body| body.team == Team::Radiant && body.hero == Some(HeroId::TERRORBLADE))
        .map(|body| {
            let clocks: Vec<_> = body
                .effects
                .iter()
                .filter_map(|effect| match effect {
                    EffectView {
                        id: EffectId::ILLUSION | EffectId::TIMED_LIFE,
                        ticks_left,
                        ticks_total,
                        ..
                    } => Some((*ticks_left, *ticks_total)),
                    _ => None,
                })
                .collect();
            (body.is_illusion, clocks)
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn replays_show_conjure_image_to_both_sides_and_hide_opposing_manta_images() {
    let mut h = arena(HeroId::TERRORBLADE, true);
    cast(&mut h, AbilityId::CONJURE_IMAGE, Target::None);
    for _ in 0..30 {
        if image_sheet(h.seat_view(0)).len() == 2 {
            break;
        }
        h.step_idle(1);
    }
    // Build 6997 Conjure Image, without its duration talent: 34 seconds at 30 Hz.
    assert_eq!(
        image_sheet(h.seat_view(0)),
        [(false, vec![]), (true, vec![(Some(1020), Some(1020))])]
    );
    assert_eq!(
        image_sheet(h.seat_view(1)),
        [(false, vec![]), (true, vec![(None, None)])]
    );
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::MANTA,
        },
    );
    let slot = main_body(&h)
        .items
        .iter()
        .position(|slot| slot.is_some_and(|item| item.id == ItemId::MANTA))
        .unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(slot as u8),
            target: Target::None,
        },
    )]);
    for _ in 0..30 {
        if image_sheet(h.seat_view(0)).len() == 4 {
            break;
        }
        h.step_idle(1);
    }
    let allied = image_sheet(h.seat_view(0));
    assert_eq!(allied.len(), 4);
    assert_eq!(allied.iter().filter(|(shown, _)| *shown).count(), 3);
    let enemy = image_sheet(h.seat_view(1));
    assert_eq!(
        enemy,
        [
            (false, vec![]),
            (false, vec![]),
            (false, vec![]),
            (true, vec![(None, None)])
        ]
    );

    for (seat, expected) in [(0, &allied), (1, &enemy)] {
        let mut reader = bota_proto::FrameReader::new();
        reader.push(&h.seat_snapshot_bytes(seat));
        let Some(ServerMsg::Snapshot { view }) = reader.next_message().unwrap() else {
            panic!("the frame contains a snapshot");
        };
        assert_eq!(&image_sheet(&view), expected);
    }

    let records = h.local.take_records();
    for (team, live) in [(Team::Radiant, allied), (Team::Dire, enemy)] {
        let mut replay = TeamProjector::new(team);
        let shown = records
            .iter()
            .filter_map(|record| match replay.project_record(record)? {
                ServerMsg::Snapshot { view } => Some(image_sheet(&view)),
                _ => None,
            })
            .last()
            .expect("the replay has a projected snapshot");
        assert_eq!(shown, live);
    }
}
