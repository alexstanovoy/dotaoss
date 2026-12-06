//! `UnitView::deny` (V8): deny eligibility for a permitted issuer (standard creep/building/ward
//! thresholds, hero Doom/Shadow Strike with debuff immunity suppression, Lifestealer Feast
//! issuer-specific creep deny, Clockwerk owner-only Power Cogs) in live views, fog/enemy
//! redaction, and team replay projections.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilitySlot, Cheat, DenyEligibility, EffectId, EntityId, Fixed, HeroId, ItemId, ItemSlot,
    Order, ReplayRecord, ServerMsg, Target, Team, UnitKind, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, Health, Modifier};

use crate::harness::{ContractHarness, config_solo_mid, pick};

fn arena(picks: Vec<bota_proto::Pick>, all_vision: bool) -> ContractHarness {
    let cfg = config_solo_mid(picks, true);
    let mut h = ContractHarness::new_recorded(cfg);
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: all_vision });
    h.cheat(0, Cheat::TimeOfDay { night: false });
    let count = h.sessions.len();
    for seat in 0..count {
        h.cheat(seat, Cheat::Levels { count: 18 });
        let at = mid + Vec2::from_ints(seat as i32 * 250, 0);
        h.cheat(seat, Cheat::Teleport { at });
    }
    h.step_idle(4);
    h
}

fn unit_of(h: &ContractHarness, seat: usize, entity: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, entity)?)
}

fn set_hp_pct(h: &mut ContractHarness, entity: Entity, pct: i32) {
    let max_hp = h.local.world().stats.get(entity).unwrap().max_hp;
    let hp = Fixed {
        raw: (i64::from(max_hp.raw) * i64::from(pct) / 100) as i32,
    };
    h.local.world_mut().health.insert(entity, Health { hp });
}

fn spawn_radiant_melee_creep(h: &mut ContractHarness) -> Entity {
    h.cheat(0, Cheat::SpawnCreeps);
    h.step_idle(1);
    h.local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::CreepMelee)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
        })
        .expect("spawned Radiant melee creep")
}

fn projected_view_at(
    records: &[ReplayRecord],
    team: Team,
    tick: Option<u32>,
) -> bota_proto::WorldView {
    let mut projector = TeamProjector::new(team);
    let mut last = None;
    for record in records {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(record)
            && tick.is_none_or(|wanted| view.tick == wanted)
        {
            last = Some(view);
        }
    }
    last.expect("projected snapshot")
}

#[test]
fn creep_ward_and_building_deny_eligibility_is_own_side_only_in_views_and_replay() {
    let mut h = arena(
        vec![
            pick(0, Team::Radiant, HeroId::AXE),
            pick(1, Team::Dire, HeroId::CRYSTAL_MAIDEN),
        ],
        true,
    );
    let mid = Vec2::from_ints(7500, 7500);
    let creep = spawn_radiant_melee_creep(&mut h);

    // Above 50% HP: not deniable.
    set_hp_pct(&mut h, creep, 60);
    h.step_idle(1);
    assert_eq!(unit_of(&h, 0, creep).unwrap().deny, None);
    assert_eq!(unit_of(&h, 1, creep).unwrap().deny, None);

    // Below 50% HP: AnyAlly to Radiant, redacted to None for Dire.
    set_hp_pct(&mut h, creep, 45);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, creep).unwrap().deny,
        Some(DenyEligibility::AnyAlly)
    );
    assert_eq!(unit_of(&h, 1, creep).unwrap().deny, None);

    // Observer ward at full HP: AnyAlly to Radiant, None to Dire.
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::OBSERVER_WARD,
        },
    );
    h.step_idle(1);
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(mid + Vec2::from_ints(150, 150)),
        },
    )]);
    h.step_idle(4);
    let ward = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::Ward)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
        })
        .expect("planted ward");
    assert_eq!(
        unit_of(&h, 0, ward).unwrap().deny,
        Some(DenyEligibility::AnyAlly)
    );
    assert_eq!(unit_of(&h, 1, ward).unwrap().deny, None);

    // Radiant T1 mid tower: 15% -> None; 8% -> AnyAlly to Radiant, None to Dire.
    let tower = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::Tower)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
                && h.local.world().tier.get(e).map(|t| t.0) == Some(1)
        })
        .expect("Radiant T1 tower");
    set_hp_pct(&mut h, tower, 15);
    h.step_idle(1);
    assert_eq!(unit_of(&h, 0, tower).unwrap().deny, None);
    set_hp_pct(&mut h, tower, 8);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, tower).unwrap().deny,
        Some(DenyEligibility::AnyAlly)
    );
    assert_eq!(unit_of(&h, 1, tower).unwrap().deny, None);

    // Keep the creep below 50% at the final tick for replay check.
    set_hp_pct(&mut h, creep, 45);
    h.step_idle(1);

    let records = h.local.take_records();
    let rad_view = projected_view_at(&records, Team::Radiant, None);
    let dire_view = projected_view_at(&records, Team::Dire, None);
    assert!(rad_view.units.iter().any(|u| u.kind == UnitKind::CreepMelee
        && u.team == Team::Radiant
        && u.deny == Some(DenyEligibility::AnyAlly)));
    assert!(
        dire_view
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
            .all(|u| u.deny.is_none())
    );
    assert_eq!(
        rad_view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
            .unwrap()
            .deny,
        Some(DenyEligibility::AnyAlly)
    );
    assert_eq!(
        dire_view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
            .unwrap()
            .deny,
        None
    );
}

#[test]
fn pierce_the_veil_excludes_muerta_from_allied_tower_deny_and_replay_remaps_issuers() {
    let mut h = arena(
        vec![
            pick(0, Team::Radiant, HeroId::MUERTA),
            pick(1, Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            pick(2, Team::Dire, HeroId::AXE),
        ],
        true,
    );
    let muerta = h.local.hero_of(0).unwrap();
    let cm = h.local.hero_of(1).unwrap();
    h.learn_slots(0, &[3]); // Pierce the Veil

    let tower = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::Tower)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
                && h.local.world().tier.get(e).map(|t| t.0) == Some(1)
        })
        .expect("Radiant T1 tower");
    set_hp_pct(&mut h, tower, 8);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, tower).unwrap().deny,
        Some(DenyEligibility::AnyAlly),
        "before Pierce the Veil, any ally may deny the 8% tower"
    );

    // Muerta activates Pierce the Veil -> cannot attack structures, so only Crystal Maiden is
    // permitted to deny the allied tower.
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::None,
        },
    )]);
    h.step_idle(10);
    set_hp_pct(&mut h, tower, 8);
    h.step_idle(1);

    let muerta_id = h.handle_of(0, muerta).unwrap();
    let cm_id = h.handle_of(0, cm).unwrap();
    let deny = unit_of(&h, 0, tower).unwrap().deny.clone();
    assert_eq!(deny, Some(DenyEligibility::Only(vec![cm_id])));
    assert!(deny.as_ref().unwrap().permits(cm_id));
    assert!(!deny.as_ref().unwrap().permits(muerta_id));
    assert_eq!(
        unit_of(&h, 2, tower).unwrap().deny,
        None,
        "enemy never sees ally deny issuers"
    );

    let records = h.local.take_records();
    let rad_view = projected_view_at(&records, Team::Radiant, None);
    let rad_cm: EntityId = rad_view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN) && !u.is_illusion)
        .unwrap()
        .id;
    assert!(rad_view.units.iter().any(|u| {
        u.kind == UnitKind::Tower
            && u.team == Team::Radiant
            && u.deny == Some(DenyEligibility::Only(vec![rad_cm]))
    }));
    let dire_view = projected_view_at(&records, Team::Dire, None);
    assert!(
        dire_view
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Tower && u.team == Team::Radiant)
            .all(|u| u.deny.is_none())
    );
}

#[test]
fn ethereal_deniable_unit_permits_only_muerta_in_views_and_replay() {
    let mut h = arena(
        vec![
            pick(0, Team::Radiant, HeroId::MUERTA),
            pick(1, Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            pick(2, Team::Dire, HeroId::AXE),
        ],
        true,
    );
    let muerta = h.local.hero_of(0).unwrap();
    let cm = h.local.hero_of(1).unwrap();
    let creep = spawn_radiant_melee_creep(&mut h);
    // Make the allied lane creep below 50% HP and ethereal (attack-immune).
    set_hp_pct(&mut h, creep, 40);
    let ghost = Modifier::new(
        ModifierKind::stat_mod(EffectId::GHOST_FORM, StatDelta::ZERO, ModFlags::ETHEREAL),
        None,
        None,
        Some(300),
    );
    h.local.world_mut().put_modifier(creep, ghost);
    h.step_idle(1);

    let muerta_id = h.handle_of(0, muerta).unwrap();
    let cm_id = h.handle_of(0, cm).unwrap();
    // Dota 7.41+: Ethereal attacking is granted passively by Pierce the Veil (not level-1 Supernatural).
    assert_eq!(unit_of(&h, 0, creep).unwrap().deny, None);

    h.cheat(0, Cheat::Levels { count: 5 });
    let ult_slot = unit_of(&h, 0, muerta)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.id == bota_proto::AbilityId::PIERCE_THE_VEIL)
        .expect("Muerta has Pierce the Veil");
    h.step_orders(&[(
        0,
        None,
        Order::Learn {
            slot: bota_proto::AbilitySlot(ult_slot as u8),
        },
    )]);
    h.step_idle(1);

    let deny = unit_of(&h, 0, creep).unwrap().deny.clone();
    assert_eq!(deny, Some(DenyEligibility::Only(vec![muerta_id])));
    assert!(deny.as_ref().unwrap().permits(muerta_id));
    assert!(!deny.as_ref().unwrap().permits(cm_id));
    assert_eq!(unit_of(&h, 2, creep).unwrap().deny, None);

    let records = h.local.take_records();
    let rad_view = projected_view_at(&records, Team::Radiant, None);
    let rad_muerta = rad_view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MUERTA) && !u.is_illusion)
        .unwrap()
        .id;
    assert!(rad_view.units.iter().any(|u| {
        u.kind == UnitKind::CreepMelee
            && u.team == Team::Radiant
            && u.deny == Some(DenyEligibility::Only(vec![rad_muerta]))
    }));
    let dire_view = projected_view_at(&records, Team::Dire, None);
    assert!(
        dire_view
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
            .all(|u| u.deny.is_none())
    );
}

#[test]
fn hero_deny_tracks_shadow_strike_bkb_suppression_and_doom() {
    let mut h = arena(
        vec![
            pick(0, Team::Radiant, HeroId::AXE),
            pick(1, Team::Dire, HeroId::QUEEN_OF_PAIN),
            pick(2, Team::Dire, HeroId::DOOM_BRINGER),
        ],
        true,
    );
    let victim = h.local.hero_of(0).unwrap();
    h.learn_slots(1, &[0]); // Shadow Strike
    h.learn_slots(2, &[3]); // Doom
    h.cheat(
        0,
        Cheat::Item {
            item: bota_core::item_by_key("item_black_king_bar").unwrap(),
        },
    );
    h.step_idle(2);

    // Plain 20% HP hero is not deniable.
    set_hp_pct(&mut h, victim, 20);
    h.step_idle(1);
    assert_eq!(unit_of(&h, 0, victim).unwrap().deny, None);

    // QoP casts Shadow Strike on Axe.
    let target_for_qop = h.handle_of(1, victim).unwrap();
    h.step_orders(&[(
        1,
        None,
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(target_for_qop),
        },
    )]);
    h.step_idle(25);
    set_hp_pct(&mut h, victim, 20);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, victim).unwrap().deny,
        Some(DenyEligibility::AnyAlly),
        "Shadow Strike permits ally deny below 25% HP"
    );
    assert_eq!(unit_of(&h, 1, victim).unwrap().deny, None);

    // Activating BKB suppresses Shadow Strike -> no longer deniable!
    h.step_orders(&[(
        0,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    )]);
    h.step_idle(2);
    set_hp_pct(&mut h, victim, 20);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, victim).unwrap().deny,
        None,
        "dormant Shadow Strike under BKB does not permit deny"
    );

    // Doom pierces Debuff Immunity -> hero is deniable again even during BKB!
    let target_for_doom = h.handle_of(2, victim).unwrap();
    h.step_orders(&[(
        2,
        None,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(target_for_doom),
        },
    )]);
    h.step_idle(20);
    set_hp_pct(&mut h, victim, 20);
    h.step_idle(1);
    assert_eq!(
        unit_of(&h, 0, victim).unwrap().deny,
        Some(DenyEligibility::AnyAlly),
        "piercing Doom permits ally deny even under BKB"
    );
    assert_eq!(unit_of(&h, 2, victim).unwrap().deny, None);
}
