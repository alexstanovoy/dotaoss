//! Converter : ground-targeted item projectiles, non-self HP-removal damage,
//! relocation discontinuity attribution, Break/anchor/flat-slow derived stats, dynamic base cast
//! ranges, and ability-felled tree attribution (`DC-268`..`DC-277`).

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, FlightEnd, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RecordedOrder, RelocationCause, SlotId, StatusFlags, Target, Team, UnitKind,
};

fn entity_move_ops(ent_idx: u32, x: f32, y: f32) -> DeltaEnt {
    let (cx, cy, vx, vy) = s2_pos(x, y);
    DeltaEnt::Update(
        ent_idx,
        vec![
            (&[0, 0], Val::U32(cx)),
            (&[0, 1], Val::U32(cy)),
            (&[0, 2], Val::F32(vx)),
            (&[0, 3], Val::F32(vy)),
        ],
    )
}

#[test]
fn blood_grenade_and_bloodslinger_ground_projectile_preserves_inflictor_and_emits_landed() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (2000.0, 0.0);
    demo.give_rad_item(30, 0, "item_blood_grenade");

    let rad_h = Handle::new(10, 1).raw();
    let use_order = encode_order_cast_position(5, 10, 30, 450.0, 0.0);
    let launch_msg =
        encode_tracking_projectile_loc_to_pos(rad_h, (0.0, 0.0), (450.0, 0.0), 900, 91, 3002);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, use_order),
            (DOTA_UM_TE_PROJECTILE_LOC, launch_msg),
        ],
    });
    // Mid-flight at +0.2s (180u of 450u) and impact after +0.6s (540u >= 450u).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3008,
        ops: Vec::new(),
        msgs: Vec::new(),
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3022,
        ops: Vec::new(),
        msgs: Vec::new(),
    });

    let decoded = convert_and_validate(demo.build());
    let rad_eid = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: radiant hero present")
        .id;

    let saw_use_order = decoded.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Use {
                    slot,
                    target: Target::Pos(_),
                },
                ..
            } if slot == ItemSlot::of::<0>()
        )
    });
    assert!(
        saw_use_order,
        "sanity: Blood Grenade CAST_POSITION order must decode to Order::Use with Target::Pos"
    );

    let in_flight = decoded
        .snapshots
        .iter()
        .flat_map(|s| s.projectiles.iter())
        .find(|p| p.source == Some(rad_eid))
        .expect("sanity: Blood Grenade TE_ProjectileLoc must be visible in flight");

    let ended_impact = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::ProjectileEnded {
                    missile,
                    reason: FlightEnd::Impact,
                    ..
                } if *missile == in_flight.id
            )
        });
    assert!(
        ended_impact,
        "sanity: Blood Grenade TE_ProjectileLoc must end with FlightEnd::Impact at target_loc"
    );

    let landed_inflictor = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::Landed {
                inflictor, missile, ..
            } if missile == Some(in_flight.id) => Some(inflictor),
            _ => None,
        });

    assert_eq!(
        (in_flight.inflictor, landed_inflictor),
        (
            Some(Inflictor::Item(ItemId::BLOOD_GRENADE)),
            Some(Inflictor::Item(ItemId::BLOOD_GRENADE)),
        ),
        "ground-targeted Blood Grenade TE_ProjectileLoc must preserve ProjectileView::inflictor and emit EventKind::Landed on ground burst"
    );
}

#[test]
fn orb_of_venom_prophets_pendulum_and_spotlight_set_damage_removal_true() {
    let mut demo = SyntheticDemo::new(HERO_RINGMASTER, HERO_AXE);
    demo.combat_log_names = vec![
        "dota_unknown",
        "npc_dota_hero_ringmaster",
        "npc_dota_hero_axe",
        "item_orb_of_venom",
        "item_prophets_pendulum",
        "ringmaster_spotlight",
    ];
    let entries = vec![
        encode_combat_log_damage_ex(
            1,
            2,
            Some(3),
            8,
            2, // Magical
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.07,
        ),
        encode_combat_log_damage_ex(
            1,
            2,
            Some(4),
            25,
            4, // Pure
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.07,
        ),
        encode_combat_log_damage_ex(
            1,
            2,
            Some(5),
            40,
            4, // Pure
            true,
            true,
            false,
            TEAM_RADIANT as u32,
            TEAM_DIRE as u32,
            100.07,
        ),
    ];
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&entries),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let find_removal = |want_inf: Inflictor, want_kind: DamageKind| -> bool {
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::Damaged {
                    inflictor: Some(inf),
                    kind,
                    removal,
                    ..
                } if inf == want_inf && kind == want_kind => Some(removal),
                _ => None,
            })
            .unwrap_or_else(|| panic!("sanity: expected Damaged event for {want_inf:?}"))
    };

    let pendulum_item =
        dotaoss_core::item_by_key("item_prophets_pendulum").expect("item_prophets_pendulum");
    let venom = find_removal(Inflictor::Item(ItemId::ORB_OF_VENOM), DamageKind::Magical);
    let pendulum = find_removal(Inflictor::Item(pendulum_item), DamageKind::Pure);
    let spotlight = find_removal(Inflictor::Ability(AbilityId::SPOTLIGHT), DamageKind::Pure);
    assert_eq!(
        (venom, pendulum, spotlight),
        (true, true, true),
        "Orb of Venom, Prophet's Pendulum, and Ringmaster Spotlight HP-removal damage must set EventKind::Damaged::removal = true"
    );
}

#[test]
#[ignore = "pv3 RED: ActiveTeleportMod drops ability_handle from modifier_teleporting and collect_relocation_causes hardcodes TOWN_PORTAL_SCROLL, misattributing Boots of Travel PositionDiscontinuity jumps"]
fn boots_of_travel_teleport_discontinuity_preserves_travel_boots_inflictor() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (2500.0, 0.0);
    let boots_h = demo.give_rad_item(30, 0, "item_travel_boots");
    demo.give_rad_item(31, 15, "item_tpscroll");

    let rad_h = Handle::new(10, 1).raw();
    let tp_mod_id = demo.add_modifier_name("modifier_teleporting");
    let mut tp = ModSpec::new(rad_h, 1, tp_mod_id);
    tp.creation_time = 100.067;
    tp.duration = 3.0;
    tp.caster_handle = Some(rad_h);
    tp.ability_handle = Some(boots_h);
    tp.v_end = Some((2500.0, 2500.0, 128.0));
    let tp_blob = tp.encode();
    let rm_blob = encode_modifier_removed(rad_h, 1, 2);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&tp_blob))]),
        )],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![entity_move_ops(10, 2500.0, 2500.0)],
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&rm_blob))]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let rad_eid = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: radiant hero present")
        .id;

    let saw_landed_tp = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                *ev,
                EventKind::Teleported {
                    slot,
                    landed: true,
                } if slot == SlotId::of::<0>()
            )
        });
    assert!(
        saw_landed_tp,
        "sanity: completing modifier_teleporting must emit EventKind::Teleported with landed=true"
    );

    let jump = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::PositionDiscontinuity {
                entity,
                cause,
                inflictor,
                ..
            } if entity == rad_eid => Some((cause, inflictor)),
            _ => None,
        })
        .expect("sanity: landed Boots of Travel teleport must emit PositionDiscontinuity");

    assert_eq!(
        jump,
        (
            RelocationCause::Teleport,
            Some(Inflictor::Item(ItemId::TRAVEL_BOOTS)),
        ),
        "Boots of Travel teleport discontinuity must attribute inflictor=Item(TRAVEL_BOOTS), not TOWN_PORTAL_SCROLL"
    );
}

#[test]
#[ignore = "pv3 RED: collect_relocation_causes classifies TIME_LAPSE as Blink instead of Teleport and omits TIME_LAPSE_ALLY target relocation"]
fn weaver_time_lapse_emits_teleport_discontinuity_for_self_and_scepter_ally() {
    // Case 1: Self Time Lapse (Weaver moves 600u on cast tick).
    let self_jump = {
        let mut demo = SyntheticDemo::new(HERO_WEAVER, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.combat_log_names = vec!["dota_unknown", "npc_dota_hero_weaver", "weaver_time_lapse"];
        let cl = encode_combat_log_bulk(&[encode_combat_log_ability(
            1,
            2,
            TEAM_RADIANT as u32,
            1,
            100.07,
        )]);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![entity_move_ops(10, 600.0, 0.0)],
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cl)],
        });
        let decoded = convert_and_validate(demo.build());
        let weaver_eid = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: weaver present")
            .id;
        let saw_cast = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(
                    *ev,
                    EventKind::AbilityCast {
                        caster,
                        ability: AbilityId::TIME_LAPSE,
                        ..
                    } if caster == weaver_eid
                )
            });
        assert!(saw_cast, "sanity: self TIME_LAPSE AbilityCast must emit");
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::PositionDiscontinuity {
                    entity,
                    cause,
                    inflictor,
                    ..
                } if entity == weaver_eid => Some((cause, inflictor)),
                _ => None,
            })
            .expect("sanity: self Time Lapse must emit PositionDiscontinuity")
    };

    // Case 2: Scepter ally Time Lapse (target ally moves 600u on cast tick).
    let ally_jump = {
        let mut demo = SyntheticDemo::new(HERO_WEAVER, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        let ally_cls = demo.register_hero_class(HERO_SVEN);
        let mut ally = HeroSpec::new(12, ally_cls, TEAM_RADIANT, 2);
        ally.pos = (200.0, 0.0);
        demo.extra_heroes.push(ally);
        demo.extra_pr_fields.extend([
            (vec![0, 2, 0], Val::I32(TEAM_RADIANT)),
            (vec![0, 2, 1], Val::I32(2)),
            (vec![1, 2, 0], Val::I32(HERO_SVEN.valve_id)),
            (vec![1, 2, 1], Val::U32(Handle::new(12, 1).raw())),
            (vec![1, 2, 2], Val::I32(0)),
            (vec![1, 2, 3], Val::I32(1)),
            (vec![1, 2, 4], Val::I32(0)),
        ]);
        demo.combat_log_names = vec![
            "dota_unknown",
            "npc_dota_hero_weaver",
            "npc_dota_hero_sven",
            "weaver_time_lapse_ally",
        ];
        let cl = encode_combat_log_bulk(&[encode_combat_log_ability_target(
            1,
            2,
            3,
            TEAM_RADIANT as u32,
            TEAM_RADIANT as u32,
            1,
            100.07,
        )]);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![entity_move_ops(12, 800.0, 0.0)],
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cl)],
        });
        let decoded = convert_and_validate(demo.build());
        let ally_eid = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SVEN))
            .expect("sanity: radiant Sven ally present")
            .id;
        let saw_cast = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(
                    ev,
                    EventKind::AbilityCast {
                        ability: AbilityId::TIME_LAPSE_ALLY,
                        target: Some(t),
                        ..
                    } if **t == ally_eid
                )
            });
        assert!(
            saw_cast,
            "sanity: TIME_LAPSE_ALLY AbilityCast with ally target must emit"
        );
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::PositionDiscontinuity {
                    entity,
                    cause,
                    inflictor,
                    ..
                } if entity == ally_eid => Some((cause, inflictor)),
                _ => None,
            })
            .expect("sanity: ally Time Lapse must emit PositionDiscontinuity")
    };

    assert_eq!(
        (self_jump, ally_jump),
        (
            (
                RelocationCause::Teleport,
                Some(Inflictor::Ability(AbilityId::TIME_LAPSE)),
            ),
            (
                RelocationCause::Teleport,
                Some(Inflictor::Ability(AbilityId::TIME_LAPSE_ALLY)),
            ),
        ),
        "Weaver self and Scepter ally Time Lapse must emit RelocationCause::Teleport with their ability inflictor"
    );
}

#[test]
#[ignore = "pv3 RED: collect_relocation_causes omits instant-relocation spells ETHEREAL_JAUNT, BURROWSTRIKE, NETHER_STRIKE, and TRAP_TELEPORT, falling back to (Forced, None)"]
fn instant_relocation_spells_emit_typed_position_discontinuity_with_inflictor() {
    let run_case = |hero: HeroClass,
                    hero_key: &'static str,
                    ab_key: &'static str,
                    expected_ab: AbilityId|
     -> (RelocationCause, Option<Inflictor>) {
        let mut demo = SyntheticDemo::new(hero, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.combat_log_names = vec!["dota_unknown", hero_key, ab_key];
        let cl = encode_combat_log_bulk(&[encode_combat_log_ability(
            1,
            2,
            TEAM_RADIANT as u32,
            1,
            100.07,
        )]);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![entity_move_ops(10, 600.0, 0.0)],
            msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, cl)],
        });
        let decoded = convert_and_validate(demo.build());
        let caster_eid = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: radiant caster present")
            .id;
        let saw_cast = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(
                    *ev,
                    EventKind::AbilityCast {
                        caster,
                        ability,
                        ..
                    } if caster == caster_eid && ability == expected_ab
                )
            });
        assert!(
            saw_cast,
            "sanity: AbilityCast for {ab_key} must emit on tick 3002"
        );
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::PositionDiscontinuity {
                    entity,
                    cause,
                    inflictor,
                    ..
                } if entity == caster_eid => Some((cause, inflictor)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("sanity: {ab_key} jump must emit PositionDiscontinuity"))
    };

    let jaunt = run_case(
        HERO_PUCK,
        "npc_dota_hero_puck",
        "puck_ethereal_jaunt",
        AbilityId::ETHEREAL_JAUNT,
    );
    let burrow = run_case(
        HERO_SAND_KING,
        "npc_dota_hero_sand_king",
        "sandking_burrowstrike",
        AbilityId::BURROWSTRIKE,
    );
    let nether = run_case(
        HERO_SPIRIT_BREAKER,
        "npc_dota_hero_spirit_breaker",
        "spirit_breaker_nether_strike",
        AbilityId::NETHER_STRIKE,
    );
    let trap = run_case(
        HERO_TEMPLAR_ASSASSIN,
        "npc_dota_hero_templar_assassin",
        "templar_assassin_trap_teleport",
        AbilityId::PSIONIC_PROJECTION,
    );

    assert_eq!(
        (jaunt, burrow, nether, trap),
        (
            (
                RelocationCause::Teleport,
                Some(Inflictor::Ability(AbilityId::ETHEREAL_JAUNT)),
            ),
            (
                RelocationCause::Blink,
                Some(Inflictor::Ability(AbilityId::BURROWSTRIKE)),
            ),
            (
                RelocationCause::Blink,
                Some(Inflictor::Ability(AbilityId::NETHER_STRIKE)),
            ),
            (
                RelocationCause::Teleport,
                Some(Inflictor::Ability(AbilityId::PSIONIC_PROJECTION)),
            ),
        ),
        "instant-relocation spells must emit their typed RelocationCause and Ability inflictor"
    );
}

#[test]
fn slark_shadow_dance_passive_regen_suppressed_under_break() {
    let run = |broken: bool| -> (Fixed, u32) {
        let mut demo = SyntheticDemo::new(HERO_SLARK, HERO_AXE);
        demo.rad_hero.move_speed = 305;
        if broken {
            demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
        }
        let ab_h = demo.give_rad_ability(30, "slark_shadow_dance", 3);
        let rad_h = Handle::new(10, 1).raw();
        let mod_id = demo.add_modifier_name("modifier_slark_shadow_dance_passive_regen");
        let mut m = ModSpec::new(rad_h, 1, mod_id);
        m.creation_time = 99.0;
        m.duration = -1.0;
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(ab_h);
        m.ability_level = 3;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let slark = decoded
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: radiant Slark present");
        assert!(
            slark
                .effects
                .iter()
                .any(|e| e.id == EffectId::SHADOW_DANCE_PASSIVE_REGEN),
            "sanity: Slark must carry SHADOW_DANCE_PASSIVE_REGEN effect"
        );
        (slark.move_speed, slark.statuses.bits)
    };

    let (unbroken_ms, _) = run(false);
    assert!(
        unbroken_ms > Fixed::from_int(400),
        "sanity: unbroken level-3 Barracuda must boost Slark move speed above 400 (got {unbroken_ms:?})"
    );

    let (broken_ms, broken_bits) = run(true);
    assert_ne!(
        broken_bits & StatusFlags::BROKEN,
        0,
        "sanity: Broken Slark must have StatusFlags::BROKEN set"
    );
    assert_eq!(
        broken_ms,
        Fixed::from_int(305),
        "Broken Slark must lose Barracuda passive move speed bonus (305 base MS)"
    );
}

#[test]
fn tidehunter_dead_in_the_water_anchor_drag_caps_move_speed_at_100() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_TIDEHUNTER);
    demo.rad_hero.move_speed = 315;
    demo.rad_hero.pos = (400.0, 0.0);
    demo.dire_hero.pos = (800.0, 0.0);

    let anchor_uname = demo.add_unit_name("npc_dota_unit_tidehunter_anchor");
    let mut anchor = NpcSpec::new(25, CLS_SUMMON, TEAM_DIRE, (0.0, 0.0));
    anchor.hp = 4;
    anchor.max_hp = 4;
    anchor.unit_name_idx = Some(anchor_uname);
    demo.npcs.push(anchor);

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let mod_id = demo.add_modifier_name("modifier_tidehunter_dead_in_the_water");
    let mut leash = ModSpec::new(rad_h, 1, mod_id);
    leash.creation_time = 99.0;
    leash.duration = 10.0;
    leash.caster_handle = Some(dire_h);
    demo.modifiers.push(leash);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("snapshot");
    let axe = snap
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: radiant Axe present");
    assert!(
        axe.effects
            .iter()
            .any(|e| e.id == EffectId::TIDEHUNTER_DEAD_IN_THE_WATER),
        "sanity: Axe must carry TIDEHUNTER_DEAD_IN_THE_WATER"
    );
    assert!(
        snap.units
            .iter()
            .any(|u| u.team == Team::Dire && u.id.index() == 25),
        "sanity: Tidehunter anchor unit must be present at (0, 0) > 350u from Axe"
    );
    assert_eq!(
        axe.move_speed,
        Fixed::from_int(100),
        "dragging Dead in the Water anchor beyond 350u must clamp victim move_speed to 100"
    );
}

#[test]
fn tidehunter_dead_in_the_water_respects_debuff_immunity() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_TIDEHUNTER);
    demo.rad_hero.move_speed = 315;
    demo.rad_hero.pos = (400.0, 0.0);
    demo.rad_hero.state64 = S2_DEBUFF_IMMUNE;
    demo.dire_hero.pos = (800.0, 0.0);

    let anchor_uname = demo.add_unit_name("npc_dota_unit_tidehunter_anchor");
    let mut anchor = NpcSpec::new(25, CLS_SUMMON, TEAM_DIRE, (0.0, 0.0));
    anchor.hp = 4;
    anchor.max_hp = 4;
    anchor.owner_handle = Handle::new(11, 1).raw();
    anchor.unit_name_idx = Some(anchor_uname);
    demo.npcs.push(anchor);

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let mod_id = demo.add_modifier_name("modifier_tidehunter_dead_in_the_water");
    let mut leash = ModSpec::new(rad_h, 1, mod_id);
    leash.creation_time = 99.0;
    leash.duration = 10.0;
    leash.caster_handle = Some(dire_h);
    demo.modifiers.push(leash);

    let decoded = convert_and_validate(demo.build());
    let axe = decoded
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: radiant Axe present");
    assert_eq!(
        axe.move_speed,
        Fixed::from_int(315),
        "debuff-immune Axe 400u from Tidehunter's anchor must stay at 315 MS, not 100 MS"
    );
}

#[test]
fn tidehunter_dead_in_the_water_drag_boundary_and_caster_anchor_matching() {
    // 1. Boundary: 349u is uncapped (315 MS); 350u (end-of-tick clamped tether boundary) and 400u
    // are both capped at 100 MS.
    let speed_at_distance = |dist_x: f32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_TIDEHUNTER);
        demo.rad_hero.move_speed = 315;
        demo.rad_hero.pos = (dist_x, 0.0);
        demo.dire_hero.pos = (800.0, 0.0);

        let dire_h = Handle::new(11, 1).raw();
        let anchor_uname = demo.add_unit_name("npc_dota_unit_tidehunter_anchor");
        let mut anchor = NpcSpec::new(25, CLS_SUMMON, TEAM_DIRE, (0.0, 0.0));
        anchor.hp = 4;
        anchor.max_hp = 4;
        anchor.owner_handle = dire_h;
        anchor.unit_name_idx = Some(anchor_uname);
        demo.npcs.push(anchor);

        let rad_h = Handle::new(10, 1).raw();
        let mod_id = demo.add_modifier_name("modifier_tidehunter_dead_in_the_water");
        let mut leash = ModSpec::new(rad_h, 1, mod_id);
        leash.creation_time = 99.0;
        leash.duration = 10.0;
        leash.caster_handle = Some(dire_h);
        demo.modifiers.push(leash);

        convert_and_validate(demo.build())
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("radiant Axe")
            .move_speed
    };

    assert_eq!(
        speed_at_distance(349.0),
        Fixed::from_int(315),
        "349u from anchor is inside the 350u tether and must stay uncapped at 315 MS"
    );
    assert_eq!(
        speed_at_distance(350.0),
        Fixed::from_int(100),
        "350u clamped tether boundary must trigger the 100 MS drag cap"
    );
    assert_eq!(
        speed_at_distance(400.0),
        Fixed::from_int(100),
        "400u beyond tether must trigger the 100 MS drag cap"
    );

    // 2. Owner matching: Tidehunter owns a far anchor (400u) while a second Dire caster owns a
    // close anchor (50u). Each leash must read its own caster's anchor rather than the nearest.
    let speed_with_caster = |leashed_by_tide: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_TIDEHUNTER);
        demo.rad_hero.move_speed = 315;
        demo.rad_hero.pos = (400.0, 0.0);
        demo.dire_hero.pos = (800.0, 0.0);

        let rubick_cls = demo.register_hero_class(HERO_RUBICK);
        let mut rubick = HeroSpec::new(12, rubick_cls, TEAM_DIRE, 6);
        rubick.pos = (850.0, 0.0);
        demo.extra_heroes.push(rubick);

        let rad_h = Handle::new(10, 1).raw();
        let tide_h = Handle::new(11, 1).raw();
        let rubick_h = Handle::new(12, 1).raw();
        let anchor_uname = demo.add_unit_name("npc_dota_unit_tidehunter_anchor");

        let mut tide_anchor = NpcSpec::new(25, CLS_SUMMON, TEAM_DIRE, (0.0, 0.0));
        tide_anchor.hp = 4;
        tide_anchor.max_hp = 4;
        tide_anchor.owner_handle = tide_h;
        tide_anchor.unit_name_idx = Some(anchor_uname);
        demo.npcs.push(tide_anchor);

        let mut rubick_anchor = NpcSpec::new(26, CLS_SUMMON, TEAM_DIRE, (350.0, 0.0));
        rubick_anchor.hp = 4;
        rubick_anchor.max_hp = 4;
        rubick_anchor.owner_handle = rubick_h;
        rubick_anchor.unit_name_idx = Some(anchor_uname);
        demo.npcs.push(rubick_anchor);

        let mod_id = demo.add_modifier_name("modifier_tidehunter_dead_in_the_water");
        let mut leash = ModSpec::new(rad_h, 1, mod_id);
        leash.creation_time = 99.0;
        leash.duration = 10.0;
        leash.caster_handle = Some(if leashed_by_tide { tide_h } else { rubick_h });
        demo.modifiers.push(leash);

        convert_and_validate(demo.build())
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("radiant Axe")
            .move_speed
    };

    assert_eq!(
        speed_with_caster(true),
        Fixed::from_int(100),
        "Tidehunter's leash must read Tidehunter's own anchor at 400u despite Rubick's closer anchor at 50u"
    );
    assert_eq!(
        speed_with_caster(false),
        Fixed::from_int(315),
        "Rubick's leash must read Rubick's own anchor at 50u and stay uncapped at 315 MS"
    );
}

#[test]
#[ignore = "pv3 RED: kit::project_cast_ranges evaluates CastRange::Base via static ability_range_for only, ignoring Swashbuckle dash_range scaling, Scepter Enchant Totem distance, and Scepter Fire Remnant range"]
fn wave_and_scepter_base_cast_range_abilities_project_dynamic_range() {
    // 1. Pangolier Swashbuckle level 4: dash_range = [575, 650, 725, 800].
    let pango_range = {
        let mut demo = SyntheticDemo::new(HERO_PANGOLIER, HERO_AXE);
        demo.give_rad_ability(30, "pangolier_swashbuckle", 4);
        let decoded = convert_and_validate(demo.build());
        let hero = decoded
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: Pangolier present");
        let ab = hero
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::SWASHBUCKLE)
            .expect("sanity: Swashbuckle present");
        assert_eq!(ab.level, Some(4), "sanity: Swashbuckle must be level 4");
        ab.range()
    };

    // 2. Earthshaker Enchant Totem with Aghanim's Scepter: ENCHANT_TOTEM_SCEPTER_DISTANCE = 900.
    let shaker_range = {
        let mut demo = SyntheticDemo::new(HERO_EARTHSHAKER, HERO_AXE);
        demo.give_rad_ability(30, "earthshaker_enchant_totem", 4);
        demo.give_rad_item(31, 0, "item_ultimate_scepter");
        let rad_h = Handle::new(10, 1).raw();
        let scep_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
        let mut sm = ModSpec::new(rad_h, 1, scep_mod);
        sm.creation_time = 90.0;
        sm.duration = -1.0;
        sm.caster_handle = Some(rad_h);
        demo.modifiers.push(sm);
        let decoded = convert_and_validate(demo.build());
        let hero = decoded
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: Earthshaker present");
        let ab = hero
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::ENCHANT_TOTEM)
            .expect("sanity: Enchant Totem present");
        assert_eq!(ab.level, Some(4), "sanity: Enchant Totem must be level 4");
        ab.range()
    };

    // 3. Ember Spirit Fire Remnant with Aghanim's Scepter: scepter_range = 3000.
    let ember_range = {
        let mut demo = SyntheticDemo::new(HERO_EMBER_SPIRIT, HERO_AXE);
        demo.give_rad_ability(30, "ember_spirit_fire_remnant", 3);
        demo.give_rad_item(31, 0, "item_ultimate_scepter");
        let rad_h = Handle::new(10, 1).raw();
        let scep_mod = demo.add_modifier_name("modifier_item_ultimate_scepter");
        let mut sm = ModSpec::new(rad_h, 1, scep_mod);
        sm.creation_time = 90.0;
        sm.duration = -1.0;
        sm.caster_handle = Some(rad_h);
        demo.modifiers.push(sm);
        let decoded = convert_and_validate(demo.build());
        let hero = decoded
            .snapshots
            .last()
            .expect("snapshot")
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("sanity: Ember Spirit present");
        let ab = hero
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::FIRE_REMNANT)
            .expect("sanity: Fire Remnant present");
        assert_eq!(ab.level, Some(3), "sanity: Fire Remnant must be level 3");
        ab.range()
    };

    assert_eq!(
        (pango_range, shaker_range, ember_range),
        (Some(800), Some(900), Some(3000)),
        "Swashbuckle rank-4 dash_range, Scepter Enchant Totem leap distance, and Scepter Fire Remnant range must be projected"
    );
}

#[test]
#[ignore = "pv3 RED: projection::name_who_felled inspects only EventKind::ItemUsed and ignores EventKind::AbilityCast, leaving TreeFelled::by=None for Tiny Tree Grab"]
fn tree_grab_ability_cast_attributes_tree_felled_by_caster() {
    let mut full_forest = [0u64; 40];
    for word in &mut full_forest[..37] {
        *word = !0u64;
    }
    full_forest[37] = (1u64 << (2405 - 37 * 64)) - 1;

    // Learn exact DotaOSS map coordinates of tree 0.
    let tree0_pos = {
        let mut probe = SyntheticDemo::new(HERO_TINY, HERO_AXE);
        probe.world_trees = Some(full_forest);
        probe.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Update(3, vec![(&[3, 0], Val::U64(!1u64))])],
            msgs: Vec::new(),
        });
        let probe_dec = convert_and_validate(probe.build());
        probe_dec
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::TreeFelled { at, .. } => Some(at),
                _ => None,
            })
            .expect("sanity: clearing world tree bit 0 must emit TreeFelled")
    };

    let mut demo = SyntheticDemo::new(HERO_TINY, HERO_AXE);
    demo.world_trees = Some(full_forest);
    let tx = (tree0_pos.x.raw as f32) / (Fixed::ONE.raw as f32) - 9216.0;
    let ty = (tree0_pos.y.raw as f32) / (Fixed::ONE.raw as f32) - 9216.0;
    demo.rad_hero.pos = (tx - 100.0, ty);
    demo.give_rad_ability(30, "tiny_tree_grab", 4);
    demo.combat_log_names = vec!["dota_unknown", "npc_dota_hero_tiny", "tiny_tree_grab"];

    let grab_order = encode_order_cast_target_tree(5, 10, 30, 0);
    let grab_cl = encode_combat_log_bulk(&[encode_combat_log_ability(
        1,
        2,
        TEAM_RADIANT as u32,
        4,
        100.07,
    )]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(3, vec![(&[3, 0], Val::U64(!1u64))])],
        msgs: vec![
            (DOTA_UM_SPECTATOR_UNIT_ORDERS, grab_order),
            (DOTA_UM_COMBAT_LOG_BULK_DATA, grab_cl),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let tiny_eid = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Radiant Tiny present")
        .id;

    let saw_tree_grab_at_tree = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                *ev,
                EventKind::AbilityCast {
                    caster,
                    ability: AbilityId::TINY_TREE_GRAB,
                    point: Some(pt),
                    ..
                } if caster == tiny_eid && pt.within(tree0_pos, Fixed::from_int(40))
            )
        });
    assert!(
        saw_tree_grab_at_tree,
        "sanity: Tiny Tree Grab CAST_TARGET_TREE must emit AbilityCast with point at tree0_pos"
    );

    let felled_by = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match *ev {
            EventKind::TreeFelled { at, by } if at == tree0_pos => Some(by),
            _ => None,
        })
        .expect("sanity: TreeFelled event for tree0_pos must emit");

    assert_eq!(
        felled_by,
        Some(tiny_eid),
        "Tiny Tree Grab felling a tree must attribute EventKind::TreeFelled::by = Some(tiny)"
    );
}

#[test]
fn slow_resistance_scales_negative_flat_move_speed_slow() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_SLARK);
    demo.rad_hero.move_speed = 315;
    demo.give_rad_item(30, 0, "item_sange");
    let ab_h = demo.give_dire_ability(31, "slark_saltwater_shiv", 4);

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let shiv_mod = demo.add_modifier_name("modifier_slark_saltwater_shiv_effect");
    let mut debuff = ModSpec::new(rad_h, 1, shiv_mod);
    debuff.creation_time = 99.0;
    debuff.duration = 12.0;
    debuff.caster_handle = Some(dire_h);
    debuff.ability_handle = Some(ab_h);
    debuff.ability_level = 4;
    demo.modifiers.push(debuff);

    let decoded = convert_and_validate(demo.build());
    let axe = decoded
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
        .expect("sanity: Radiant Axe present");

    assert!(
        axe.items.iter().flatten().any(|i| i.id == ItemId::SANGE),
        "sanity: Axe must carry Sange (25% slow resistance)"
    );
    assert!(
        axe.effects
            .iter()
            .any(|e| e.id == EffectId::SALTWATER_SHIV_DEBUFF),
        "sanity: Axe must carry SALTWATER_SHIV_DEBUFF"
    );
    assert!(
        axe.move_speed < Fixed::from_int(315),
        "sanity: Saltwater Shiv must slow Axe below 315 base MS (got {:?})",
        axe.move_speed
    );
    // Sange grants 25% slow resistance: flat_delta(-16) = -16 * 7500 / 10000 = -12 -> 315 - 12 = 303.
    assert_eq!(
        axe.move_speed,
        Fixed::from_int(303),
        "Sange 25% slow resistance must scale level-4 Saltwater Shiv flat slow from -16 to -12 (303 MS, not 299)"
    );
}
