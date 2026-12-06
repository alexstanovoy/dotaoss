use bota_core::{map_of, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, ItemSlot, Order, RuneKind, SlotId, Target, Team,
    Vec2,
};

use crate::harness::{ContractHarness, MAP0, config_for, config_solo_mid, pick};

fn ability_slot(h: &ContractHarness, seat: usize, ability: AbilityId) -> AbilitySlot {
    let view = h.seat_view(seat);
    let uid = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    let unit = view.unit(uid).unwrap();
    let idx = unit
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .unwrap_or_else(|| panic!("seat {seat} missing {ability:?}"));
    AbilitySlot(idx as u8)
}

/// item_manta `images_count`.
const MANTA_IMAGES: usize = 2;
/// Naga Siren's Mirror Image `images_count` at its first rank.
const MIRROR_IMAGE_IMAGES: usize = 3;
/// The Illusion Rune's illusions.
const RUNE_ILLUSIONS: usize = 2;

fn seat0_hero_count(h: &ContractHarness) -> usize {
    h.local
        .world()
        .view_full()
        .units
        .iter()
        .filter(|u| u.owner == Some(SlotId(0)) && u.kind == bota_proto::UnitKind::Hero)
        .count()
}

fn fog_scenario_bytes(
    hero: HeroId,
    frames_count: usize,
    illusions: usize,
    action: impl FnOnce(&mut ContractHarness),
) -> Vec<Vec<u8>> {
    let picks = vec![
        pick(0, Team::Radiant, hero),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let mut h = ContractHarness::new(config_solo_mid(picks, true));
    let mid = Vec2::from_ints(7500, 7500);
    let radiant_home = map_of(MAP0).fountains[0];
    let dire_home = map_of(MAP0).fountains[1];
    h.cheat(0, Cheat::Levels { count: 12 });
    h.learn_slots(0, &[0, 1, 2, 3, 4, 5]);
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(500, 0),
        },
    );
    h.step_idle(2);
    h.cheat(0, Cheat::Teleport { at: radiant_home });
    h.cheat(1, Cheat::Teleport { at: dire_home });
    h.step_idle(2);
    assert!(
        h.seat_view(1).player(SlotId(0)).unwrap().unit.is_none(),
        "fogged enemy PlayerView.unit must be None"
    );

    action(&mut h);

    let mut frames = Vec::with_capacity(frames_count);
    for _ in 0..frames_count {
        h.step_idle(1);
        frames.push(h.seat_snapshot_bytes(1));
    }
    let heroes = seat0_hero_count(&h);
    assert_eq!(
        heroes,
        1 + illusions,
        "{hero:?} fog scenario must hold its hero and exactly {illusions} illusions"
    );
    frames
}

fn has_mischief(h: &ContractHarness) -> bool {
    let full = h.local.world().view_full();
    let uid = full.player(SlotId(0)).unwrap().unit.unwrap();
    full.unit(uid)
        .unwrap()
        .effects
        .iter()
        .any(|e| e.id == bota_proto::EffectId::MISCHIEF_TRANSFORM)
}

fn mischief_fog_and_reentry_views(
    cast_mischief: bool,
) -> (bota_proto::WorldView, bota_proto::WorldView, Vec<Vec<u8>>) {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::MONKEY_KING),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let mut h = ContractHarness::new(config_solo_mid(picks, true));
    let mid = Vec2::from_ints(7500, 7500);
    let radiant_home = map_of(MAP0).fountains[0];
    let dire_home = map_of(MAP0).fountains[1];
    h.cheat(0, Cheat::Levels { count: 10 });
    h.learn_slots(0, &[0, 1, 2, 3, 4, 5]);
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(500, 0),
        },
    );
    h.step_idle(2);
    h.cheat(0, Cheat::Teleport { at: radiant_home });
    h.cheat(1, Cheat::Teleport { at: dire_home });
    h.step_idle(2);
    assert!(
        h.seat_view(1).player(SlotId(0)).unwrap().unit.is_none(),
        "fogged Monkey King PlayerView.unit must be None"
    );
    let slot = ability_slot(&h, 0, AbilityId::MISCHIEF);
    if cast_mischief {
        h.step_orders(&[(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::None,
            },
        )]);
        h.step_idle(5);
        assert!(
            has_mischief(&h),
            "Mischief must apply MISCHIEF_TRANSFORM in fog"
        );
        h.step_idle(5);
        h.step_orders(&[(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::None,
            },
        )]);
        assert!(!has_mischief(&h), "Mischief must clear before re-entry");
    } else {
        h.step_idle(12);
    }
    let fog_view = h.seat_view(1).clone();
    let mut frames = vec![h.seat_snapshot_bytes(1)];
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(500, 0),
        },
    );
    h.step_idle(2);
    let reentry_view = h.seat_view(1).clone();
    frames.push(h.seat_snapshot_bytes(1));
    (fog_view, reentry_view, frames)
}

fn illusion_rune_fog_bytes(pick_up: bool) -> Vec<Vec<u8>> {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::SHADOW_FIEND),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    let spot = map_of(MAP0)
        .rune_spots
        .iter()
        .find(|s| matches!(s.kind, bota_core::RuneSpotKind::River))
        .expect("power rune spot")
        .at;
    let dire_home = Vec2::from_ints(16_500, 16_500);
    h.cheat(0, Cheat::Teleport { at: spot });
    h.cheat(1, Cheat::Teleport { at: dire_home });
    h.cheat(
        0,
        Cheat::SpawnRune {
            kind: RuneKind::Illusion,
            at: spot,
        },
    );
    h.step_idle(2);
    if pick_up {
        let rune = h.seat_view(0).runes[0].id;
        h.step_orders(&[(
            0,
            None,
            Order::Take {
                target: Target::Unit(rune),
            },
        )]);
    } else {
        h.step_idle(1);
    }
    let mut frames = Vec::new();
    for _ in 0..8 {
        h.step_idle(1);
        frames.push(h.seat_snapshot_bytes(1));
    }
    let heroes = seat0_hero_count(&h);
    let illusions = if pick_up { RUNE_ILLUSIONS } else { 0 };
    assert_eq!(
        heroes,
        1 + illusions,
        "Illusion Rune must spawn exactly {illusions} illusions"
    );
    frames
}

#[test]
fn fogged_illusions_leave_enemy_world_view_byte_identical() {
    let quiet_manta = fog_scenario_bytes(HeroId::ANTIMAGE, 10, 0, |h| {
        h.cheat(
            0,
            Cheat::Item {
                item: ItemId::MANTA,
            },
        );
        h.step_idle(2);
    });
    let active_manta = fog_scenario_bytes(HeroId::ANTIMAGE, 10, MANTA_IMAGES, |h| {
        h.cheat(
            0,
            Cheat::Item {
                item: ItemId::MANTA,
            },
        );
        h.step_orders(&[(
            0,
            None,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::None,
            },
        )]);
        h.step_idle(1);
    });
    assert_eq!(quiet_manta, active_manta, "fogged Manta must not leak");

    assert_eq!(
        illusion_rune_fog_bytes(false),
        illusion_rune_fog_bytes(true),
        "fogged Illusion Rune must not leak"
    );

    // Mirror Image has 0.4s cast point (12t) + 0.5s invuln split (15t) = 27t.
    let quiet_naga = fog_scenario_bytes(HeroId::NAGA_SIREN, 35, 0, |h| h.step_idle(2));
    let active_naga = fog_scenario_bytes(HeroId::NAGA_SIREN, 35, MIRROR_IMAGE_IMAGES, |h| {
        let slot = ability_slot(h, 0, AbilityId::MIRROR_IMAGE);
        h.step_orders(&[(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::None,
            },
        )]);
        h.step_idle(1);
    });
    assert_eq!(quiet_naga, active_naga, "fogged Mirror Image must not leak");
}

#[test]
fn fogged_mischief_leaves_enemy_world_view_byte_identical_even_on_reentry() {
    let (fog_a, re_a, bytes_a) = mischief_fog_and_reentry_views(false);
    let (fog_b, re_b, bytes_b) = mischief_fog_and_reentry_views(true);
    assert_eq!(fog_a, fog_b, "fogged Mischief leaked in fog");
    assert_eq!(re_a, re_b, "fogged Mischief leaked on re-entry");
    assert_eq!(bytes_a, bytes_b, "fogged Mischief wire bytes diverged");
}

#[test]
fn diagonal_move_direction_across_full_map_succeeds_without_overflow() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::AXE),
        pick(1, Team::Dire, HeroId::SVEN),
    ];
    let mut h = ContractHarness::new(config_for(MAP0, picks, true));
    h.cheat(
        0,
        Cheat::Teleport {
            at: Vec2::from_ints(1000, 1000),
        },
    );
    h.step_orders(&[(
        0,
        None,
        Order::MoveDirection {
            toward: Vec2::from_ints(rules::MAP_SIZE, rules::MAP_SIZE),
        },
    )]);
    h.cheat(
        0,
        Cheat::Teleport {
            at: Vec2::from_ints(16_000, 16_000),
        },
    );
    let uid = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
    let before = h.seat_view(0).unit(uid).unwrap().pos;
    h.step_idle(15);
    let after = h.seat_view(0).unit(uid).unwrap().pos;
    // Axe walks 315 / 30 = 10.5 units a tick straight toward the corner of the map.
    let (to_x, to_y) = (
        (rules::MAP_SIZE as f32) - before.x.to_f32(),
        (rules::MAP_SIZE as f32) - before.y.to_f32(),
    );
    let length = to_x.hypot(to_y);
    let step = 15.0 * 315.0 / 30.0;
    assert!(
        ((after.x - before.x).to_f32() - step * to_x / length).abs() < 1e-2,
        "diagonal MoveDirection advances east exactly: {before:?} -> {after:?}"
    );
    assert!(
        ((after.y - before.y).to_f32() - step * to_y / length).abs() < 1e-2,
        "diagonal MoveDirection advances north exactly: {before:?} -> {after:?}"
    );
}

#[test]
fn infest_hides_the_body_and_keeps_the_rider_available_for_consume() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::LIFE_STEALER),
        pick(1, Team::Radiant, HeroId::SVEN),
        pick(2, Team::Dire, HeroId::AXE),
    ];
    let mut game = ContractHarness::new(config_for(MAP0, picks, true));
    game.cheat(0, Cheat::CreepSpawning { on: false });
    for (seat, offset) in [0, 100, 400].into_iter().enumerate() {
        game.cheat(
            seat,
            Cheat::Teleport {
                at: Vec2::from_ints(8_000 + offset, 5_000),
            },
        );
    }

    for seat in 0..3 {
        game.step_orders(&[(
            seat,
            None,
            Order::Move {
                target: Target::None,
            },
        )]);
    }

    let rider = game.local.hero_of(0).expect("Lifestealer");
    let host = game.local.hero_of(1).expect("Sven");
    let rider_id = game.handle_of(0, rider).expect("own hero handle");
    let host_id = game.handle_of(0, host).expect("ally hero handle");
    assert!(
        game.seat_view(2).player(SlotId(0)).unwrap().unit.is_some(),
        "Dire sees Lifestealer before Infest"
    );

    let infest = ability_slot(&game, 0, AbilityId::INFEST);
    game.cheat(0, Cheat::LearnAbility { slot: infest.0 });
    game.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: infest,
            target: Target::Unit(host_id),
        },
    )]);
    // Build 6997 Infest cast point is 0.2 s, and the cast begins a tick after the order: the
    // host is 19 degrees off the way Lifestealer faces, more than a cast begins at once for
    // (`game::tests::cast_start`).
    game.step_idle(rules::TICKS_PER_SECOND / 5 + 1);

    let own = game.seat_view(0);
    let sheet = own.unit(rider_id).expect("own HUD retains Lifestealer");
    assert!(!sheet.has_world_body());
    assert_eq!(sheet.control_host, None);
    let host_sheet = own.unit(host_id).expect("the host remains in the world");
    assert!(host_sheet.has_world_body());
    assert_eq!(sheet.pos, host_sheet.pos);
    let mark = host_sheet
        .effects
        .iter()
        .find(|effect| effect.id == bota_proto::EffectId::INFEST_EFFECT)
        .expect("the host carries the modifier for the overhead marker");
    assert_eq!(
        (mark.caster, mark.inflictor),
        (
            Some(rider_id),
            Some(bota_proto::Inflictor::Ability(AbilityId::INFEST))
        )
    );
    assert!(
        bota_client_core::ui::bodies(own, None, 1.0)
            .iter()
            .all(|body| body.unit.id != rider_id)
    );
    assert!(game.seat_view(2).player(SlotId(0)).unwrap().unit.is_none());

    let enemy_view = game.seat_view(2);
    let visible_host = enemy_view.player(SlotId(1)).unwrap().unit.unwrap();
    assert!(
        enemy_view
            .unit(visible_host)
            .unwrap()
            .effects
            .iter()
            .all(|effect| { effect.id != bota_proto::EffectId::INFEST_EFFECT })
    );

    let full = game.local.world().view_full();
    let replay = bota_replay::project::project_view_for_team(&full, Team::Radiant, None);
    let rider_in_replay = replay.player(SlotId(0)).unwrap().unit.unwrap();
    assert!(!replay.unit(rider_in_replay).unwrap().has_world_body());
    let host_in_replay = replay.player(SlotId(1)).unwrap().unit.unwrap();
    assert!(
        replay
            .unit(host_in_replay)
            .unwrap()
            .effects
            .iter()
            .any(|effect| {
                effect.id == bota_proto::EffectId::INFEST_EFFECT
                    && effect.caster == Some(rider_in_replay)
            })
    );
    let replay = bota_replay::project::project_view_for_team(&full, Team::Dire, None);
    assert!(replay.player(SlotId(0)).unwrap().unit.is_none());
    let host_in_replay = replay.player(SlotId(1)).unwrap().unit.unwrap();
    assert!(
        replay
            .unit(host_in_replay)
            .unwrap()
            .effects
            .iter()
            .all(|effect| { effect.id != bota_proto::EffectId::INFEST_EFFECT })
    );

    let consume = ability_slot(&game, 0, AbilityId::CONSUME);
    game.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: consume,
            target: Target::None,
        },
    )]);
    game.step_idle(1);
    let own = game.seat_view(0);
    assert!(own.unit(rider_id).unwrap().has_world_body());
    assert!(
        own.unit(host_id)
            .unwrap()
            .effects
            .iter()
            .all(|effect| effect.id != bota_proto::EffectId::INFEST_EFFECT)
    );
}

#[test]
fn infest_creep_keeps_its_spawn_model_without_revealing_the_rider_to_dire() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::LIFE_STEALER),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let mut game = ContractHarness::new(config_for(MAP0, picks, true));
    game.cheat(0, Cheat::CreepSpawning { on: false });
    let at = Vec2::from_ints(8_000, 5_000);
    game.cheat(0, Cheat::Teleport { at });
    game.cheat(
        1,
        Cheat::Teleport {
            at: at + Vec2::from_ints(400, 0),
        },
    );
    let melee = bota_core::lane_creep_def(bota_proto::UnitKind::CreepMelee).unwrap();
    let host =
        game.local
            .world_mut()
            .spawn_creep(melee, Team::Dire, at + Vec2::from_ints(100, 0), 1, 0);
    let infest = ability_slot(&game, 0, AbilityId::INFEST);
    game.cheat(0, Cheat::LearnAbility { slot: infest.0 });
    let own_host = game
        .handle_of(0, host)
        .expect("Radiant sees the target creep");
    let dire_host = game
        .handle_of(1, host)
        .expect("Dire sees its own lane creep");
    game.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: infest,
            target: Target::Unit(own_host),
        },
    )]);
    game.step_idle(rules::TICKS_PER_SECOND / 5);

    let own = game
        .seat_view(0)
        .unit(own_host)
        .expect("Radiant keeps the host");
    assert_eq!((own.team, own.model_team()), (Team::Radiant, Team::Dire));
    assert_eq!(own.owner, Some(SlotId(0)));
    assert_eq!(
        game.sessions[0].own_hero().unwrap().control_host,
        Some(own_host)
    );
    // Rank one gains 400 max HP on top of the melee creep's 550.
    assert_eq!(own.max_hp, 950);
    assert_eq!(own.abilities[1].id, AbilityId::CONSUME);
    let dire_view = game.seat_view(1);
    let dire = dire_view
        .unit(dire_host)
        .expect("Dire keeps sight of the host");
    assert_eq!((dire.team, dire.model_team()), (Team::Radiant, Team::Dire));
    assert_eq!(dire.owner, None);
    assert!(
        dire.abilities.is_empty(),
        "Dire does not receive the Consume grant"
    );
    assert!(dire_view.player(SlotId(0)).unwrap().unit.is_none());
    assert!(
        dire.effects
            .iter()
            .all(|e| e.id != bota_proto::EffectId::INFEST_EFFECT)
    );
    let full = game.local.world().view_full();
    let friendly_replay = bota_replay::project::project_view_for_team(&full, Team::Radiant, None);
    let replay_rider = friendly_replay.player(SlotId(0)).unwrap().unit.unwrap();
    assert_eq!(
        friendly_replay.unit(replay_rider).unwrap().control_host,
        Some(bota_server::game::wire_id(host)),
    );
    let replay = bota_replay::project::project_view_for_team(&full, Team::Dire, None);
    assert!(replay.units.iter().all(|unit| unit.control_host.is_none()));
    let replay_host = replay
        .units
        .iter()
        .find(|u| u.kind == bota_proto::UnitKind::CreepMelee && u.team == Team::Radiant)
        .expect("Dire replay shows the converted creep");
    assert_eq!(replay_host.model_team(), Team::Dire);
    assert_eq!(replay_host.owner, None);
    assert!(replay_host.abilities.is_empty());
    assert!(
        replay_host
            .effects
            .iter()
            .all(|e| e.id != bota_proto::EffectId::INFEST_EFFECT)
    );
}
