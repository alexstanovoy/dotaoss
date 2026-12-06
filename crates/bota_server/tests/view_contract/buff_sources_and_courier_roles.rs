//! Fact 7 E2E tests: map-rule buff sources (`Inflictor::MapRule`), `Inflictor::Item` on item
//! actives and forced motion (`ForcedView::inflictor`), and courier ability roles
//! (`AbilityView::courier_role`) in live views and `TeamProjector` replays.

use bota_client_core::courier::CourierCommand;
use bota_core::{DOTA_ID, item_by_key, map_of, rules};
use bota_proto::{
    Cheat, CourierAbilityRole, EffectId, EntityId, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    LaneSet, MapRuleSource, ObjectiveKind, ObjectiveSet, Order, ReplayRecord, ServerMsg, Target,
    Team, UnitKind, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, wire_id};

use crate::harness::{ContractHarness, config_for, pick};

fn item_id(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"))
}

fn unit_of(h: &ContractHarness, seat: usize, entity: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, entity)?)
}

fn find_structure_at(h: &ContractHarness, near: Vec2) -> Entity {
    h.local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local
                .world()
                .transform
                .get(e)
                .is_some_and(|at| at.pos.within(near, Fixed::from_int(64)))
        })
        .expect("structure at map position")
}

fn projected_unit_at_tick(
    records: &[ReplayRecord],
    team: Team,
    wanted_tick: u32,
    predicate: impl Fn(&UnitView) -> bool,
) -> Option<UnitView> {
    let mut projector = TeamProjector::new(team);
    for record in records {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(record)
            && view.tick == wanted_tick
        {
            return view.units.into_iter().find(|u| predicate(u));
        }
    }
    None
}

fn effect_inflictor(unit: &UnitView, id: EffectId) -> Option<Inflictor> {
    unit.effects.iter().find(|e| e.id == id)?.inflictor
}

#[test]
fn map_rule_buffs_report_map_rule_inflictor_in_views_and_replay() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::AXE),
        pick(1, Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ];
    let mut cfg = config_for(DOTA_ID, picks, true);
    cfg.rules.wave_lanes = LaneSet { bits: 0 };
    cfg.rules.objectives = ObjectiveSet::of(ObjectiveKind::Outposts);
    let mut h = ContractHarness::new_recorded(cfg);

    let hero0 = h.local.hero_of(0).unwrap();
    let t1_pos = rules::RADIANT_TOWERS[0].2;
    let t2_pos = rules::RADIANT_TOWERS[1].2;
    let t1 = find_structure_at(&h, t1_pos);
    let t2 = find_structure_at(&h, t2_pos);
    let outpost_pos = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .expect("radiant outpost")
        .at;
    let outpost = find_structure_at(&h, outpost_pos);

    h.step_idle(2);
    let fountain_tick = h.local.tick();

    // Hero starts in Radiant fountain -> FountainAura.
    assert_eq!(
        effect_inflictor(unit_of(&h, 0, hero0).unwrap(), EffectId::FOUNTAIN),
        Some(Inflictor::MapRule(MapRuleSource::FountainAura))
    );
    // Tier 2 tower starts with BackdoorProtection; Outpost starts with OutpostGuard.
    assert_eq!(
        effect_inflictor(unit_of(&h, 0, t2).unwrap(), EffectId::BACKDOOR_PROTECTION),
        Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
    );
    assert_eq!(
        effect_inflictor(unit_of(&h, 1, t2).unwrap(), EffectId::BACKDOOR_PROTECTION),
        Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
    );
    assert_eq!(
        effect_inflictor(unit_of(&h, 0, outpost).unwrap(), EffectId::CAPTURE_GUARD),
        Some(Inflictor::MapRule(MapRuleSource::OutpostGuard))
    );

    // Teleport Radiant hero beside Radiant T1 tower -> TowerGuard.
    // Also bring Dire hero nearby to witness T1 + Glyph.
    h.cheat(
        0,
        Cheat::Teleport {
            at: t1_pos + Vec2::from_ints(120, 0),
        },
    );
    h.cheat(
        1,
        Cheat::Teleport {
            at: t1_pos + Vec2::from_ints(500, 0),
        },
    );
    h.step_idle(5);
    let guard_tick = h.local.tick();
    assert_eq!(
        effect_inflictor(unit_of(&h, 0, hero0).unwrap(), EffectId::GUARDED),
        Some(Inflictor::MapRule(MapRuleSource::TowerGuard))
    );
    assert_eq!(
        effect_inflictor(unit_of(&h, 1, hero0).unwrap(), EffectId::GUARDED),
        Some(Inflictor::MapRule(MapRuleSource::TowerGuard))
    );

    // Make Radiant Glyph ready and activate it -> Fortified on Radiant T1.
    h.local.world_mut().glyphs[0].charges = 1;
    h.local.world_mut().glyphs[0].usable_at = 0;
    h.step_orders(&[(0, None, Order::Glyph)]);
    let glyph_tick = h.local.tick();
    assert_eq!(
        effect_inflictor(unit_of(&h, 0, t1).unwrap(), EffectId::FORTIFIED),
        Some(Inflictor::MapRule(MapRuleSource::Fortified))
    );
    assert_eq!(
        effect_inflictor(unit_of(&h, 1, t1).unwrap(), EffectId::FORTIFIED),
        Some(Inflictor::MapRule(MapRuleSource::Fortified))
    );

    // Verify replay parity via TeamProjector for every map-rule source.
    let records = h.local.take_records();
    let rad_hero_fountain = projected_unit_at_tick(&records, Team::Radiant, fountain_tick, |u| {
        u.hero == Some(HeroId::AXE)
    })
    .unwrap();
    assert_eq!(
        effect_inflictor(&rad_hero_fountain, EffectId::FOUNTAIN),
        Some(Inflictor::MapRule(MapRuleSource::FountainAura))
    );
    for team in [Team::Radiant, Team::Dire] {
        let proj_t2 = projected_unit_at_tick(&records, team, fountain_tick, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t2_pos, Fixed::from_int(64))
        })
        .unwrap();
        assert_eq!(
            effect_inflictor(&proj_t2, EffectId::BACKDOOR_PROTECTION),
            Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
        );
        let proj_guard =
            projected_unit_at_tick(&records, team, guard_tick, |u| u.hero == Some(HeroId::AXE))
                .unwrap();
        assert_eq!(
            effect_inflictor(&proj_guard, EffectId::GUARDED),
            Some(Inflictor::MapRule(MapRuleSource::TowerGuard))
        );
        let proj_t1 = projected_unit_at_tick(&records, team, glyph_tick, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t1_pos, Fixed::from_int(64))
        })
        .unwrap();
        assert_eq!(
            effect_inflictor(&proj_t1, EffectId::FORTIFIED),
            Some(Inflictor::MapRule(MapRuleSource::Fortified))
        );
    }
    let proj_outpost = projected_unit_at_tick(&records, Team::Radiant, fountain_tick, |u| {
        u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64))
    })
    .unwrap();
    assert_eq!(
        effect_inflictor(&proj_outpost, EffectId::CAPTURE_GUARD),
        Some(Inflictor::MapRule(MapRuleSource::OutpostGuard))
    );
}

#[test]
fn item_actives_and_item_forced_motion_report_item_inflictor_in_views_and_replay() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::AXE),
        pick(1, Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ];
    let mut cfg = config_for(DOTA_ID, picks, true);
    cfg.rules.wave_lanes = LaneSet { bits: 0 };
    let mut h = ContractHarness::new_recorded(cfg);

    let hero0 = h.local.hero_of(0).unwrap();
    let mid = Vec2::from_ints(8000, 8000);
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(300, 0),
        },
    );
    let bkb = item_id("item_black_king_bar");
    let force = item_id("item_force_staff");
    let euls = item_id("item_cyclone");
    h.cheat(0, Cheat::Item { item: bkb });
    h.cheat(0, Cheat::Item { item: force });
    h.cheat(0, Cheat::Item { item: euls });
    h.cheat(0, Cheat::Refresh);
    h.step_idle(2);

    // 1. Activate BKB (slot 0) -> EffectId::BKB carries Inflictor::Item(bkb).
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    )]);
    let bkb_tick = h.local.tick();
    for seat in [0, 1] {
        assert_eq!(
            effect_inflictor(
                unit_of(&h, seat, hero0).unwrap(),
                bota_core::ITEM_DEBUFF_IMMUNITY_EFFECT,
            ),
            Some(Inflictor::Item(bkb)),
            "seat {seat} BKB inflictor"
        );
    }

    // 2. Activate Force Staff on self (slot 1) -> ForcedView::inflictor == Some(Inflictor::Item(force)).
    let self_handle = h.handle_of(0, hero0).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(1),
            target: Target::Unit(self_handle),
        },
    )]);
    let force_tick = h.local.tick();
    for seat in [0, 1] {
        let forced = unit_of(&h, seat, hero0)
            .unwrap()
            .forced
            .expect("force staff push");
        assert_eq!(
            forced.inflictor,
            Some(Inflictor::Item(force)),
            "seat {seat} Force Staff forced.inflictor"
        );
    }

    // Wait for Force Staff push to end, then cast Eul's Scepter on self (slot 2).
    h.step_idle(25);
    let self_handle = h.handle_of(0, hero0).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(2),
            target: Target::Unit(self_handle),
        },
    )]);
    let euls_tick = h.local.tick();
    for seat in [0, 1] {
        let unit = unit_of(&h, seat, hero0).unwrap();
        assert_eq!(
            effect_inflictor(unit, EffectId::CYCLONE),
            Some(Inflictor::Item(euls)),
            "seat {seat} Eul's effect inflictor"
        );
        assert_eq!(
            unit.forced.expect("euls cyclone").inflictor,
            Some(Inflictor::Item(euls)),
            "seat {seat} Eul's forced.inflictor"
        );
    }

    // Verify TeamProjector replay parity for both sides.
    let records = h.local.take_records();
    for team in [Team::Radiant, Team::Dire] {
        let u_bkb =
            projected_unit_at_tick(&records, team, bkb_tick, |u| u.hero == Some(HeroId::AXE))
                .unwrap();
        assert_eq!(
            effect_inflictor(&u_bkb, bota_core::ITEM_DEBUFF_IMMUNITY_EFFECT),
            Some(Inflictor::Item(bkb))
        );
        let u_force =
            projected_unit_at_tick(&records, team, force_tick, |u| u.hero == Some(HeroId::AXE))
                .unwrap();
        assert_eq!(
            u_force.forced.expect("replay force").inflictor,
            Some(Inflictor::Item(force))
        );
        let u_euls =
            projected_unit_at_tick(&records, team, euls_tick, |u| u.hero == Some(HeroId::AXE))
                .unwrap();
        assert_eq!(
            effect_inflictor(&u_euls, EffectId::CYCLONE),
            Some(Inflictor::Item(euls))
        );
        assert_eq!(
            u_euls.forced.expect("replay euls").inflictor,
            Some(Inflictor::Item(euls))
        );
    }
}

#[test]
fn courier_ability_roles_are_projected_in_views_and_replay_and_drive_client_orders() {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::AXE),
        pick(1, Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ];
    let mut cfg = config_for(DOTA_ID, picks, true);
    cfg.rules.wave_lanes = LaneSet { bits: 0 };
    let mut h = ContractHarness::new_recorded(cfg);
    h.step_idle(2);

    let hero0 = h.local.hero_of(0).unwrap();
    // Hero abilities never carry a courier_role.
    assert!(
        unit_of(&h, 0, hero0)
            .unwrap()
            .abilities
            .iter()
            .all(|a| a.courier_role.is_none()),
        "hero abilities must have courier_role = None"
    );

    let courier = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::Courier)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
        })
        .expect("radiant courier");

    // Move courier and Dire hero to mid so both sides see the courier.
    let mid = Vec2::from_ints(8000, 8000);
    h.cheat(1, Cheat::Teleport { at: mid });
    let courier_handle = h.handle_of(0, courier).unwrap();
    h.step_orders(&[(
        0,
        Some(courier_handle),
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: mid + Vec2::from_ints(200, 0),
            },
        },
    )]);
    h.step_idle(2);
    let spotted_tick = h.local.tick();

    let expected_roles = |u: &UnitView| -> Vec<CourierAbilityRole> {
        u.abilities.iter().filter_map(|a| a.courier_role).collect()
    };
    let rad_roles = expected_roles(unit_of(&h, 0, courier).unwrap());
    assert!(rad_roles.contains(&CourierAbilityRole::ReturnToBase));
    assert!(rad_roles.contains(&CourierAbilityRole::TakeStash));
    assert!(rad_roles.contains(&CourierAbilityRole::Deliver));
    assert!(rad_roles.contains(&CourierAbilityRole::SpeedBurst));
    assert!(rad_roles.contains(&CourierAbilityRole::Shield));
    assert_eq!(
        expected_roles(unit_of(&h, 1, courier).unwrap()),
        rad_roles,
        "enemy view preserves public courier ability roles"
    );
    assert_eq!(
        expected_roles(
            h.spectator
                .current()
                .unwrap()
                .unit(wire_id(courier))
                .unwrap()
        ),
        rad_roles,
        "spectator view preserves courier ability roles"
    );

    // Client CourierCommand::order resolves via courier_role directly on the live session.
    let deliver_order = CourierCommand::Deliver
        .order(&h.sessions[0])
        .expect("deliver order");
    let expected_slot = unit_of(&h, 0, courier)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.courier_role == Some(CourierAbilityRole::Deliver))
        .unwrap() as u8;
    assert_eq!(deliver_order.unit, h.handle_of(0, courier));
    assert_eq!(
        deliver_order.order,
        Order::Cast {
            slot: bota_proto::AbilitySlot(expected_slot),
            target: Target::None,
        }
    );

    // Replay parity for both Radiant and Dire.
    let records = h.local.take_records();
    for team in [Team::Radiant, Team::Dire] {
        let proj = projected_unit_at_tick(&records, team, spotted_tick, |u| {
            u.kind == UnitKind::Courier && u.team == Team::Radiant
        })
        .unwrap();
        assert_eq!(
            expected_roles(&proj),
            rad_roles,
            "{team:?} replay courier roles"
        );
        let _: EntityId = proj.id;
    }
}
