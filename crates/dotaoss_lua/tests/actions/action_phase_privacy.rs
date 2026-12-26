use crate::support;
use dotaoss_client::IssuedOrder;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, Fixed, HeroId, ItemId, ItemSlot, ModifierSpec, Order, Target,
    Team, UnitActionPhase, UnitKind, Vec2,
};

use crate::support::step_sessions as step;

/// Radiant sees Pudge channel on a hidden neutral; compare the same observed instant.
fn run(resist: i32) -> (Option<dotaoss_proto::ActionPhaseView>, Vec<Vec<u8>>) {
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::PUDGE),
    ];
    let (mut local, opening) =
        support::opening_heroes_with_cheats(&heroes, Vec::new(), dotaoss_core::DOTA_ID);
    let mut sessions = support::sessions(opening, &[HeroId::SHADOW_FIEND, HeroId::PUDGE]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::CreepSpawning { on: false },
            Cheat::StartGame,
            Cheat::AllVision { on: true },
            Cheat::SpawnNeutrals,
            Cheat::Item {
                item: ItemId::SENTRY_WARD,
            },
        ],
    );
    // Pick a neutral camp far from Radiant structures where Pudge can stand inside Dismember melee
    // range (<= 150u) and Radiant can drop a Sentry Ward <= 120u from Pudge and > 180u from the
    // target neutral.
    let camps: Vec<Vec2> = sessions[0]
        .map()
        .camps
        .iter()
        .filter(|camp| {
            !sessions[0]
                .current()
                .unwrap()
                .units
                .iter()
                .filter(|u| {
                    u.team == Team::Radiant && u.hero.is_none() && u.kind != UnitKind::Courier
                })
                .any(|b| b.pos.within(camp.pos, Fixed::from_int(2200)))
        })
        .map(|camp| camp.pos)
        .collect();
    let terrain = dotaoss_core::Terrain::of(dotaoss_core::DOTA_ID).expect("terrain");
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[Cheat::Levels { count: 5 }, Cheat::Refresh],
    );
    let mut staged = None;
    for camp_pos in camps {
        support::teleport(&mut local, &mut sessions, 1, camp_pos);
        let actual_pudge = sessions[1].own_hero().unwrap().pos;
        let near_neutrals: Vec<(dotaoss_proto::EntityId, Vec2)> = sessions[1]
            .current()
            .unwrap()
            .units
            .iter()
            .filter(|u| {
                u.neutral_creep.is_some() && u.pos.within(actual_pudge, Fixed::from_int(150))
            })
            .map(|u| (u.id, u.pos))
            .collect();
        for &(nid, npos) in &near_neutrals {
            for &(dx, dy) in &[
                (-115, 0),
                (115, 0),
                (0, -115),
                (0, 115),
                (-85, -85),
                (85, 85),
                (-85, 85),
                (85, -85),
            ] {
                let w = actual_pudge + Vec2::from_ints(dx, dy);
                if !terrain.walkable(w) || npos.within(w, Fixed::from_int(175)) {
                    continue;
                }
                let cast_spot = [
                    w,
                    w + Vec2::from_ints(dx, dy),
                    w + Vec2::from_ints(0, 200),
                    w + Vec2::from_ints(0, -200),
                    w + Vec2::from_ints(200, 0),
                    w + Vec2::from_ints(-200, 0),
                ]
                .into_iter()
                .find(|&c| terrain.walkable(c));
                if let Some(c) = cast_spot {
                    staged = Some((nid, actual_pudge, w, c));
                    break;
                }
            }
            if staged.is_some() {
                break;
            }
        }
        if staged.is_some() {
            break;
        }
    }
    let (nid, actual_pudge, ward_pos, obs_cast_pos) =
        staged.expect("offset sentry spot seeing Pudge without seeing target neutral");
    let dire_home = dotaoss_core::fountain_landing_aim(sessions[1].map(), Team::Dire);
    let rad_home = dotaoss_core::fountain_landing_aim(sessions[0].map(), Team::Radiant);
    // Park Pudge at fountain while Radiant places the Sentry Ward so they never aggro each other.
    support::teleport(&mut local, &mut sessions, 1, dire_home);
    support::teleport(&mut local, &mut sessions, 0, obs_cast_pos);
    let place = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(ward_pos),
        }),
    );
    step(&mut local, &mut sessions, &[&[place], &[]]);
    for _ in 0..20 {
        if sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .any(|u| u.kind == UnitKind::WardSentry && u.team == Team::Radiant)
        {
            break;
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    support::teleport(&mut local, &mut sessions, 0, rad_home);
    support::teleport(&mut local, &mut sessions, 1, actual_pudge);
    let slot = sessions[1]
        .own_hero()
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DISMEMBER)
        .expect("dismember slot");
    let slot = AbilitySlot::new(slot as u8).expect("slot");
    let learn = crate::support::issue(&mut sessions[1], IssuedOrder::hero(Order::Learn { slot }));
    step(&mut local, &mut sessions, &[&[], &[learn]]);
    if resist != 0 {
        let mut spec = ModifierSpec::NOMINAL;
        spec.status_resist = resist;
        support::apply_cheats(
            &mut local,
            &mut sessions,
            1,
            &[Cheat::ApplyModifier {
                target: Target::Unit(nid),
                spec: dotaoss_proto::BoundedModifierSpec::new(spec).expect("bounded spec"),
                ticks: dotaoss_proto::ModifierTicks::of::<2000>(),
            }],
        );
    } else {
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    let cast = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cast {
            slot,
            target: Target::Unit(nid),
        }),
    );
    step(&mut local, &mut sessions, &[&[], &[cast]]);
    let pudge_handle = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PUDGE))
        .expect("pudge in Radiant view")
        .id;
    for _ in 0..80 {
        let v = sessions[0].current().unwrap();
        if let Some(p) = v.unit(pudge_handle).and_then(|u| u.action_phase())
            && p.phase == UnitActionPhase::Channel
        {
            // the target is hidden for the observer once cheat vision goes away
            support::apply_cheats(
                &mut local,
                &mut sessions,
                0,
                &[Cheat::AllVision { on: false }],
            );
            let rad_view = sessions[0].current().unwrap();
            let target_pos = sessions[1]
                .current()
                .unwrap()
                .unit(nid)
                .expect("neutral alive in Dire view")
                .pos;
            assert!(
                !rad_view
                    .units
                    .iter()
                    .any(|u| u.neutral_creep.is_some() && u.pos == target_pos),
                "neutral hidden from Radiant"
            );
            assert!(
                rad_view.unit(pudge_handle).is_some(),
                "Pudge remains visible to Radiant"
            );
            let stream: Vec<Vec<u8>> = local.restate()[0]
                .iter()
                .map(|m| dotaoss_proto::encode_frame_to_vec(m).unwrap())
                .collect();
            return (
                rad_view.unit(pudge_handle).and_then(|u| u.action_phase()),
                stream,
            );
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    panic!("no channel");
}

#[test]
fn probe_dismember_phase_must_not_depend_on_hidden_target_resistance() {
    let (a, sa) = run(0);
    let (b, sb) = run(5000);
    assert_eq!(
        a, b,
        "LEAK: Dismember phase counters differ with the hidden target's status resistance"
    );
    assert_eq!(sa, sb);
}
