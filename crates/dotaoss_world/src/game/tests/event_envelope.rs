//! Internal representations preserve the public wire kind and existing dealer policy.

use crate::game::{Event, EventVisibility};
use dotaoss_proto::{EntityId, EventKind, ItemId, Team, Vec2};

#[test]
fn item_fact_preserves_its_public_point_and_source_audience() {
    let caster = EntityId::new(7, 1);
    let at = Vec2::from_ints(1500, 1000);
    let target = EntityId::new(9, 1);
    let fact = Event::ItemUsed {
        caster: Some(caster),
        item: ItemId::HEALING_SALVE,
        at: Some(at),
        target: Some(target),
        visible_to: EventVisibility::Everyone,
        point_told_to: EventVisibility::Everyone,
        target_told_to: EventVisibility::OneTeam(Team::Radiant),
        source_told_to: EventVisibility::OneTeam(Team::Radiant),
    };
    for (viewer, source, seen_target) in [
        (None, Some(caster), Some(target)),
        (Some(Team::Radiant), Some(caster), Some(target)),
        (Some(Team::Dire), None, None),
    ] {
        assert_eq!(
            crate::game::perspective::visible_events(std::slice::from_ref(&fact), viewer),
            vec![EventKind::ItemUsed {
                caster: source,
                item: ItemId::HEALING_SALVE,
                at: Some(at),
                target: seen_target,
            }]
        );
    }
}

#[test]
fn ordinary_facts_keep_their_wire_kind_and_team_audience() {
    let kind = EventKind::LevelUp {
        unit: EntityId::new(7, 1),
        level: 2,
    };
    let fact = Event::Fact {
        kind: kind.clone(),
        visible_to: EventVisibility::OneTeam(Team::Radiant),
        gold_hidden_from: None,
        source_told_to: EventVisibility::Everyone,
    };
    for viewer in [None, Some(Team::Radiant)] {
        assert_eq!(
            crate::game::perspective::visible_events(std::slice::from_ref(&fact), viewer),
            vec![kind.clone()]
        );
    }
    assert!(crate::game::perspective::visible_events(&[fact], Some(Team::Dire)).is_empty());
}

#[test]
fn unseen_enemy_ability_cast_is_withheld_from_opposing_side() {
    let caster = EntityId::new(11, 1);
    let cast_fact = Event::Fact {
        kind: EventKind::AbilityCast {
            caster,
            ability: dotaoss_proto::AbilityId::MEAT_HOOK,
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: None,
        source_told_to: EventVisibility::OneTeam(Team::Radiant),
    };
    assert_eq!(
        crate::game::perspective::visible_events(std::slice::from_ref(&cast_fact), None).len(),
        1
    );
    assert_eq!(
        crate::game::perspective::visible_events(
            std::slice::from_ref(&cast_fact),
            Some(Team::Radiant)
        )
        .len(),
        1
    );
    assert!(
        crate::game::perspective::visible_events(&[cast_fact], Some(Team::Dire)).is_empty(),
        "AbilityCast whose caster is hidden from the viewing team must be withheld"
    );
}

#[test]
fn event_batch_clamping_keeps_higher_priority_facts_in_chronological_order() {
    let unit = EntityId::new(11, 1);
    let attack = |idx| EventKind::AttackLaunched {
        attacker: EntityId::new(idx, 1),
        target: Some(unit),
    };
    let hero_died = EventKind::Died {
        credited_hero: Some(Box::new(unit)),
        unit,
        killer: None,
        denied: false,
        assists: 0,
        pose: None,
        audience: None,
    };
    let bought = EventKind::ItemBought {
        slot: dotaoss_proto::SlotId::of::<0>(),
        item: ItemId::BLINK_DAGGER,
    };
    let building = EventKind::StructureDestroyed {
        unit,
        team: Team::Dire,
        kind: dotaoss_proto::UnitKind::Tower,
        lane: Some(1),
        tier: Some(2),
        ranged: None,
    };
    let mut batch = vec![
        attack(1),
        hero_died.clone(),
        attack(2),
        bought.clone(),
        attack(3),
        building.clone(),
        attack(4),
    ];
    crate::game::perspective::clamp_event_batch_to(&mut batch, 4);
    assert_eq!(batch, vec![attack(1), hero_died, bought, building]);
}

#[test]
fn own_unit_wearing_enemy_vision_grant_withholds_grant_from_own_view() {
    let mut world = crate::game::World::new(&crate::KITS);
    let rad = crate::game::tests::support::seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        dotaoss_proto::HeroId::PUDGE,
    );
    world.settle();
    world.stats.get_mut(rad).unwrap().vision_grant =
        Some((Team::Dire, dotaoss_proto::Fixed::from_int(400)));
    let view = world.view(Team::Radiant);
    assert_eq!(dotaoss_client_sdk::validate_snapshot(&view), Ok(()));
    assert!(
        view.units.iter().all(|u| u.vision_grant.is_none()),
        "enemy vision_grant on allied unit must be withheld from Radiant's view"
    );
}

/// Ability `EventKind::Proc` emission and consolidated stack-counter projection tests.
mod ability_procs_and_stacks {
    use dotaoss_core::projection::SideProjector;
    use dotaoss_proto::{
        AbilityId as Ab, AttackTarget, DamageKind, EffectId as Ef, EntityId, EventKind, FullRecord,
        HeroId, Inflictor, ItemId, Order, ReplayRecord, ServerMsg, SlotId, Target, Team, Vec2,
    };

    use crate::game::perspective::visible_events;
    use crate::game::tests::illusions::stand_in_illusion;
    use crate::game::tests::support::{
        HeroTestFixture, face_toward, full_mana, give_item, grant_shard, order_for, shown,
    };
    use crate::game::{Entity, Event, Hit, UnitOrder, World, wire_id};

    fn projected_ability_procs(
        events: &[Event],
        viewer: Option<Team>,
        ability: Ab,
    ) -> Vec<(Option<EntityId>, Option<EntityId>)> {
        visible_events(events, viewer)
            .into_iter()
            .filter_map(|ev| match ev {
                EventKind::Proc {
                    inflictor: Inflictor::Ability(id),
                    carrier,
                    target,
                } if id == ability => Some((carrier, target)),
                _ => None,
            })
            .collect()
    }

    fn replay_projected_ability_procs(
        world: &World,
        tick_events: &[Event],
        team: Team,
        ability: Ab,
    ) -> Vec<(Option<HeroId>, Option<HeroId>)> {
        let raw = world.view_full();
        let facts = world.side_facts(&raw, &mut crate::game::project::ProjectScratch::default());
        let full_events = visible_events(tick_events, None);
        let mut projector = SideProjector::for_replay(team);
        assert!(
            projector
                .project_record(&ReplayRecord::SideFacts(facts))
                .is_none()
        );
        let tick = raw.tick;
        match projector.project_record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            FullRecord::new(tick, raw, full_events),
        )))) {
            Some(ServerMsg::Tick(record)) => {
                let hero_of = |id: Option<EntityId>| {
                    id.and_then(|eid| record.view.unit(eid).and_then(|u| u.hero))
                };
                record
                    .events
                    .into_iter()
                    .filter_map(|ev| match ev {
                        EventKind::Proc {
                            inflictor: Inflictor::Ability(id),
                            carrier,
                            target,
                        } if id == ability => Some((hero_of(carrier), hero_of(target))),
                        _ => None,
                    })
                    .collect()
            }
            other => panic!("expected Tick record from SideProjector, got {other:?}"),
        }
    }

    fn step_and_collect_events(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
        let mut all = Vec::new();
        for _ in 0..ticks {
            all.extend(f.world.step());
        }
        all
    }

    fn max_hero_skills(f: &mut HeroTestFixture, entity: Entity) {
        let ranks: Vec<u8> = f
            .world
            .abilities
            .get(entity)
            .expect("book")
            .slots
            .iter()
            .map(|held| dotaoss_core::ability_def(held.id).map_or(0, |def| def.max_level))
            .collect();
        f.set_level_and_skills(entity, 25, ranks);
        f.world.refresh_stats();
    }

    #[test]
    fn mana_break_proc_projects_to_visible_sides_redacts_in_fog_and_matches_replay() {
        // 1. Visible fight: own team, enemy team, spectator, and SideProjector replay all emit Proc.
        let mut f = HeroTestFixture::new(HeroId::ANTIMAGE, 120);
        let am = f.hero;
        let foe = f.foe;
        max_hero_skills(&mut f, am);
        full_mana(&mut f.world, foe);
        f.world.refresh_stats();

        order_for(
            &mut f.world,
            0,
            Order::Attack {
                target: AttackTarget::Unit(wire_id(foe)),
            },
        );
        let mut saw_replay_parity = false;
        for _ in 0..30 {
            let tick_events = f.world.step();
            let rad_live =
                projected_ability_procs(&tick_events, Some(Team::Radiant), Ab::MANA_BREAK);
            let dire_live = projected_ability_procs(&tick_events, Some(Team::Dire), Ab::MANA_BREAK);
            let spec_live = projected_ability_procs(&tick_events, None, Ab::MANA_BREAK);
            if !rad_live.is_empty() {
                assert_eq!(rad_live, vec![(Some(wire_id(am)), Some(wire_id(foe)))]);
                assert_eq!(dire_live, rad_live);
                assert_eq!(spec_live, rad_live);
                let rad_replay = replay_projected_ability_procs(
                    &f.world,
                    &tick_events,
                    Team::Radiant,
                    Ab::MANA_BREAK,
                );
                let dire_replay = replay_projected_ability_procs(
                    &f.world,
                    &tick_events,
                    Team::Dire,
                    Ab::MANA_BREAK,
                );
                let expected_heroes = vec![(Some(HeroId::ANTIMAGE), Some(HeroId::PUDGE))];
                assert_eq!(rad_replay, expected_heroes, "Radiant replay parity");
                assert_eq!(dire_replay, expected_heroes, "Dire replay parity");
                saw_replay_parity = true;
                break;
            }
        }
        assert!(saw_replay_parity, "expected visible Mana Break Proc");

        // 2. Fogged fight: Anti-Mage attacks a mana-bearing neutral creep far outside Dire's sight.
        let mut fog = HeroTestFixture::new(HeroId::ANTIMAGE, 4000);
        fog.world.all_vision = false;
        let am = fog.hero;
        max_hero_skills(&mut fog, am);
        let creep = fog.world.spawn_unit(
            &dotaoss_core::RANGED_CREEP,
            Team::Neutral,
            fog.mid + Vec2::from_ints(110, 0),
        );
        fog.world.refresh_stats();
        full_mana(&mut fog.world, creep);
        fog.world.refresh_sight();
        order_for(
            &mut fog.world,
            0,
            Order::Attack {
                target: AttackTarget::Unit(wire_id(creep)),
            },
        );
        let events = step_and_collect_events(&mut fog, 30);
        assert!(
            !projected_ability_procs(&events, Some(Team::Radiant), Ab::MANA_BREAK).is_empty(),
            "Radiant must see its own fogged Mana Break Proc"
        );
        assert!(
            projected_ability_procs(&events, Some(Team::Dire), Ab::MANA_BREAK).is_empty(),
            "Dire must not receive Mana Break Proc from fog"
        );
    }

    #[test]
    fn mana_break_proc_respects_illusions_and_real_zero_mana_targets() {
        // 1. Real zero-mana hero (Huskar) and real zero-mana creep emit zero Mana Break Procs.
        {
            let mut f = HeroTestFixture::new(HeroId::ANTIMAGE, 800);
            let am = f.hero;
            let huskar = f.spawn_seated(2, Team::Dire, HeroId::HUSKAR, (120, 0));
            max_hero_skills(&mut f, am);
            f.world.set_order(huskar, UnitOrder::Hold);
            f.world.refresh_stats();
            assert_eq!(
                f.world
                    .stats
                    .get(huskar)
                    .expect("huskar stats")
                    .max_mana
                    .to_int(),
                0,
                "control: Huskar has 0 max mana naturally"
            );
            order_for(
                &mut f.world,
                0,
                Order::Attack {
                    target: AttackTarget::Unit(wire_id(huskar)),
                },
            );
            let events = step_and_collect_events(&mut f, 45);
            assert!(
                projected_ability_procs(&events, None, Ab::MANA_BREAK).is_empty(),
                "Mana Break must not emit Proc against real zero-mana hero Huskar"
            );

            let creep = f.world.spawn_unit(
                &dotaoss_core::MELEE_CREEP,
                Team::Dire,
                f.mid + Vec2::from_ints(0, 110),
            );
            f.world.refresh_stats();
            order_for(
                &mut f.world,
                0,
                Order::Attack {
                    target: AttackTarget::Unit(wire_id(creep)),
                },
            );
            let creep_events = step_and_collect_events(&mut f, 45);
            assert!(
                projected_ability_procs(&creep_events, None, Ab::MANA_BREAK).is_empty(),
                "Mana Break must not emit Proc against real zero-mana Melee Creep"
            );
        }

        // 2. Anti-Mage illusion attacks a mana-bearing hero and emits Proc with illusion carrier.
        {
            let mut f = HeroTestFixture::new(HeroId::ANTIMAGE, 260);
            let am = f.hero;
            let foe = f.foe;
            max_hero_skills(&mut f, am);
            full_mana(&mut f.world, foe);
            let foe_pos = f.pos(foe);
            let ill = stand_in_illusion(&mut f.world, am, foe_pos - Vec2::from_ints(110, 0));
            f.world.set_order(am, UnitOrder::Hold);
            f.world.set_order(foe, UnitOrder::Hold);
            f.world.set_order(
                ill,
                UnitOrder::Attack {
                    target: foe,
                    last_seen: foe_pos,
                },
            );
            f.world.refresh_stats();
            let events = step_and_collect_events(&mut f, 30);
            let procs = projected_ability_procs(&events, Some(Team::Radiant), Ab::MANA_BREAK);
            assert!(
                procs.contains(&(Some(wire_id(ill)), Some(wire_id(foe)))),
                "Anti-Mage illusion must emit Mana Break Proc with illusion carrier: {procs:?}"
            );
        }
    }

    #[test]
    fn bristleback_passive_quill_spray_proc_projects_and_skips_front_active_and_illusions() {
        let mut f = HeroTestFixture::new(HeroId::BRISTLEBACK, 200);
        let bb = f.hero;
        let foe = f.foe;
        max_hero_skills(&mut f, bb);

        // Front-facing damage does not trigger passive Quill Spray Proc.
        let foe_pos = f.pos(foe);
        face_toward(&mut f.world, bb, foe_pos);
        f.world.hits.push_back(Hit::spell_damage(
            Some(foe),
            dotaoss_core::Credit::Body,
            bb,
            400,
            DamageKind::Pure,
        ));
        let front_events = step_and_collect_events(&mut f, 5);
        assert!(projected_ability_procs(&front_events, None, Ab::QUILL_SPRAY).is_empty());

        // Active Quill Spray cast emits Cast, never Proc.
        let slot = f.projected_slot(Ab::QUILL_SPRAY);
        order_for(
            &mut f.world,
            0,
            Order::Cast {
                slot,
                target: Target::None,
            },
        );
        let cast_events = step_and_collect_events(&mut f, 5);
        assert!(projected_ability_procs(&cast_events, None, Ab::QUILL_SPRAY).is_empty());

        // Illusion taking rear damage does not emit passive Quill Spray Proc.
        let ill = stand_in_illusion(&mut f.world, bb, f.mid + Vec2::from_ints(0, 120));
        let away = f.pos(ill) - Vec2::from_ints(400, 0);
        face_toward(&mut f.world, ill, away);
        f.world.hits.push_back(Hit::spell_damage(
            Some(foe),
            dotaoss_core::Credit::Body,
            ill,
            400,
            DamageKind::Pure,
        ));
        let ill_events = step_and_collect_events(&mut f, 5);
        assert!(
            projected_ability_procs(&ill_events, None, Ab::QUILL_SPRAY).is_empty(),
            "Bristleback illusion must not emit passive Quill Spray Proc"
        );

        // Real Bristleback rear threshold damage emits Proc visible to both sides.
        let bb_away = f.pos(bb) - Vec2::from_ints(400, 0);
        face_toward(&mut f.world, bb, bb_away);
        f.world.hits.push_back(Hit::spell_damage(
            Some(foe),
            dotaoss_core::Credit::Body,
            bb,
            400,
            DamageKind::Pure,
        ));
        let rear_events = step_and_collect_events(&mut f, 5);
        let expected = vec![(Some(wire_id(bb)), None)];
        assert_eq!(
            projected_ability_procs(&rear_events, Some(Team::Radiant), Ab::QUILL_SPRAY),
            expected
        );
        assert_eq!(
            projected_ability_procs(&rear_events, Some(Team::Dire), Ab::QUILL_SPRAY),
            expected
        );
    }

    #[test]
    fn axe_counter_helix_proc_projects_and_redacts_in_fog() {
        // Visible fight: both sides see Counter Helix Proc.
        let mut f = HeroTestFixture::new(HeroId::AXE, 120);
        let axe = f.hero;
        max_hero_skills(&mut f, axe);
        order_for(
            &mut f.world,
            1,
            Order::Attack {
                target: AttackTarget::Unit(wire_id(axe)),
            },
        );
        let events = step_and_collect_events(&mut f, 240);
        assert!(
            projected_ability_procs(&events, Some(Team::Radiant), Ab::COUNTER_HELIX)
                .contains(&(Some(wire_id(axe)), None)),
            "Radiant must receive Counter Helix Proc"
        );
        assert!(
            projected_ability_procs(&events, Some(Team::Dire), Ab::COUNTER_HELIX)
                .contains(&(Some(wire_id(axe)), None)),
            "visible Dire must receive Counter Helix Proc"
        );

        // Fogged fight: neutral creep attacks Axe far outside Dire vision -> Dire gets zero Procs.
        let mut fog = HeroTestFixture::new(HeroId::AXE, 4000);
        fog.world.all_vision = false;
        let axe = fog.hero;
        max_hero_skills(&mut fog, axe);
        let neutral = fog.world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            Team::Neutral,
            fog.mid + Vec2::from_ints(100, 0),
        );
        fog.world.set_order(axe, UnitOrder::Hold);
        let axe_pos = fog.pos(axe);
        fog.world.set_order(
            neutral,
            UnitOrder::Attack {
                target: axe,
                last_seen: axe_pos,
            },
        );
        fog.world.refresh_sight();
        let fog_events = step_and_collect_events(&mut fog, 240);
        assert!(
            !projected_ability_procs(&fog_events, Some(Team::Radiant), Ab::COUNTER_HELIX)
                .is_empty(),
            "Radiant must receive own fogged Counter Helix Proc"
        );
        assert!(
            projected_ability_procs(&fog_events, Some(Team::Dire), Ab::COUNTER_HELIX).is_empty(),
            "Dire must not receive fogged Counter Helix Proc"
        );
    }

    #[test]
    fn quill_spray_consolidates_with_stable_key_across_independent_expiries() {
        let mut f = HeroTestFixture::new(HeroId::BRISTLEBACK, 200);
        let bb = f.hero;
        let foe = f.foe;
        max_hero_skills(&mut f, bb);
        give_item(&mut f.world, foe, SlotId::of::<1>(), ItemId::HEART);
        f.world.refresh_stats();
        let max_hp = f.world.stats.get(foe).expect("foe stats").max_hp;
        f.world.health.get_mut(foe).expect("foe hp").hp = max_hp;
        f.world.set_order(bb, UnitOrder::Hold);
        f.world.set_order(foe, UnitOrder::Hold);

        let quill_rows = |f: &HeroTestFixture| {
            shown(&f.world, None, foe)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::BRISTLEBACK_QUILL_SPRAY)
                .collect::<Vec<_>>()
        };

        let mut stable_key = None;
        let mut spray_ticks = Vec::new();
        for expected_stacks in 1..=3u32 {
            if let Some(book) = f.world.abilities.get_mut(bb) {
                for slot in &mut book.slots {
                    slot.cooldown = 0;
                }
            }
            full_mana(&mut f.world, bb);
            let slot = f.projected_slot(Ab::QUILL_SPRAY);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::None,
                },
            );
            f.step(6);
            spray_ticks.push(f.world.tick);
            let rows = quill_rows(&f);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].stacks, Some(expected_stacks));
            let time = rows[0].time.expect("Quill Spray clock");
            assert_eq!(time.total.count(), 420);
            assert!(time.left.count() >= 412);
            match stable_key {
                None => stable_key = Some(rows[0].key),
                Some(k) => assert_eq!(rows[0].key, k, "key stable while adding stacks"),
            }
            if expected_stacks < 3 {
                f.step(24);
            }
        }
        let stable_key = stable_key.expect("recorded key");

        let raw_count = f
            .world
            .modifiers
            .get(foe)
            .expect("mods")
            .active()
            .filter(|m| m.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY)
            .count();
        assert_eq!(raw_count, 3, "independent stacks preserved underneath");

        // Stack 1 expires -> 2 stacks, SAME key.
        let target_tick_1 = spray_ticks[0] + 425;
        f.step(target_tick_1 - f.world.tick);
        let after_first = quill_rows(&f);
        assert_eq!(after_first.len(), 1);
        assert_eq!(after_first[0].stacks, Some(2));
        assert_eq!(
            after_first[0].key, stable_key,
            "key must remain stable when oldest stack expires (3 -> 2)"
        );
        assert_eq!(after_first[0].time.expect("clock").total.count(), 420);

        // Stack 2 expires -> 1 stack, SAME key.
        f.step(30);
        let after_second = quill_rows(&f);
        assert_eq!(after_second.len(), 1);
        assert_eq!(after_second[0].stacks, Some(1));
        assert_eq!(
            after_second[0].key, stable_key,
            "key must remain stable when second stack expires (2 -> 1)"
        );
        assert_eq!(after_second[0].time.expect("clock").total.count(), 420);

        // Stack 3 expires -> gone.
        f.step(35);
        assert!(quill_rows(&f).is_empty());
    }

    #[test]
    fn shield_of_the_scion_consolidates_rows_while_preserving_independent_barriers() {
        let mut f = HeroTestFixture::new(HeroId::SKYWRATH_MAGE, 400);
        let mage = f.hero;
        let foe = f.foe;
        max_hero_skills(&mut f, mage);
        grant_shard(&mut f.world, mage);
        give_item(&mut f.world, foe, SlotId::of::<1>(), ItemId::HEART);
        f.world.refresh_stats();
        let max_hp = f.world.stats.get(foe).expect("foe stats").max_hp;
        f.world.health.get_mut(foe).expect("foe hp").hp = max_hp;
        f.world.set_order(foe, UnitOrder::Hold);
        f.step(1);

        for _ in 0..3 {
            if let Some(book) = f.world.abilities.get_mut(mage) {
                for slot in &mut book.slots {
                    slot.cooldown = 0;
                }
            }
            full_mana(&mut f.world, mage);
            let slot = f.projected_slot(Ab::ARCANE_BOLT);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::Unit(wire_id(foe)),
                },
            );
            f.step(35);
        }

        let view = shown(&f.world, Some(Team::Radiant), mage);
        let barrier_rows: Vec<_> = view
            .effects
            .iter()
            .filter(|e| e.id == Ef::SHIELD_OF_THE_SCION_BARRIER)
            .collect();
        let stack_rows: Vec<_> = view
            .effects
            .iter()
            .filter(|e| e.id == Ef::SHIELD_OF_THE_SCION_STACK)
            .collect();
        let scion_barriers = view
            .barriers
            .iter()
            .filter(|b| b.effect == Some(Ef::SHIELD_OF_THE_SCION_BARRIER))
            .count();

        assert_eq!(barrier_rows.len(), 1);
        assert_eq!(barrier_rows[0].stacks, Some(3));
        assert_eq!(
            barrier_rows[0].time.expect("barrier clock").total.count(),
            300
        );
        assert_eq!(stack_rows.len(), 1);
        assert_eq!(stack_rows[0].stacks, Some(3));
        assert_eq!(stack_rows[0].time.expect("stack clock").total.count(), 750);
        assert_eq!(
            scion_barriers, 3,
            "all 3 independent barrier pools must remain in UnitView::barriers"
        );
    }

    #[test]
    fn count_rows_folds_glaives_and_essence_shift_while_keeping_purifying_flames_separate() {
        // 1. Silencer Glaives of Wisdom: 2 hits fold into 1 row counting 10 INT on both heroes.
        {
            let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
            let sil = f.hero;
            let foe = f.foe;
            max_hero_skills(&mut f, sil);
            give_item(&mut f.world, foe, SlotId::of::<1>(), ItemId::HEART);
            f.world.refresh_stats();
            f.world.set_order(foe, UnitOrder::Hold);
            for want_hits in 1..=2usize {
                let slot = f.projected_slot(Ab::GLAIVES_OF_WISDOM);
                order_for(
                    &mut f.world,
                    0,
                    Order::Cast {
                        slot,
                        target: Target::Unit(wire_id(foe)),
                    },
                );
                for _ in 0..90 {
                    f.step(1);
                    let hits = f.world.modifiers.get(sil).map_or(0, |m| {
                        m.active()
                            .filter(|h| h.effect_id() == Ef::GLAIVES_INT_BUFF)
                            .count()
                    });
                    if hits >= want_hits {
                        break;
                    }
                }
                f.step(45);
            }
            let buff_rows: Vec<_> = shown(&f.world, Some(Team::Radiant), sil)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::GLAIVES_INT_BUFF)
                .collect();
            let debuff_rows: Vec<_> = shown(&f.world, Some(Team::Dire), foe)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::GLAIVES_INT_DEBUFF)
                .collect();
            assert_eq!(buff_rows.len(), 1, "Glaives buff folded: {buff_rows:?}");
            assert_eq!(buff_rows[0].stacks, Some(10));
            assert_eq!(buff_rows[0].time.expect("buff clock").total.count(), 1200);
            assert_eq!(
                debuff_rows.len(),
                1,
                "Glaives debuff folded: {debuff_rows:?}"
            );
            assert_eq!(debuff_rows[0].stacks, Some(10));
            assert_eq!(
                debuff_rows[0].time.expect("debuff clock").total.count(),
                1200
            );
        }

        // 2. Slark Essence Shift: 2 hits fold into 1 row counting 2 on both Slark and victim.
        {
            let mut f = HeroTestFixture::new(HeroId::SLARK, 120);
            let slark = f.hero;
            let foe = f.foe;
            max_hero_skills(&mut f, slark);
            give_item(&mut f.world, foe, SlotId::of::<1>(), ItemId::HEART);
            f.world.refresh_stats();
            f.world.set_order(foe, UnitOrder::Hold);
            order_for(
                &mut f.world,
                0,
                Order::Attack {
                    target: AttackTarget::Unit(wire_id(foe)),
                },
            );
            for _ in 0..60 {
                f.step(1);
                let hits = f.world.modifiers.get(foe).map_or(0, |m| {
                    m.active()
                        .filter(|h| h.effect_id() == Ef::ESSENCE_SHIFT_DEBUFF)
                        .count()
                });
                if hits >= 2 {
                    break;
                }
            }
            f.world.set_order(slark, UnitOrder::Hold);
            let slark_rows: Vec<_> = shown(&f.world, Some(Team::Radiant), slark)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::ESSENCE_SHIFT_BUFF)
                .collect();
            let foe_rows: Vec<_> = shown(&f.world, Some(Team::Dire), foe)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::ESSENCE_SHIFT_DEBUFF)
                .collect();
            assert_eq!(slark_rows.len(), 1, "Essence Shift buff folded");
            assert!(slark_rows[0].stacks.unwrap_or(0) >= 2);
            assert_eq!(foe_rows.len(), 1, "Essence Shift debuff folded");
            assert_eq!(foe_rows[0].stacks, slark_rows[0].stacks);
        }

        // 3. Oracle Purifying Flames keeps separate uncounted rows per cast (Count::None).
        {
            let mut f = HeroTestFixture::new(HeroId::ORACLE, 300);
            let oracle = f.hero;
            let foe = f.foe;
            max_hero_skills(&mut f, oracle);
            give_item(&mut f.world, foe, SlotId::of::<1>(), ItemId::HEART);
            f.world.refresh_stats();
            f.world.set_order(foe, UnitOrder::Hold);
            for _ in 0..3 {
                if let Some(book) = f.world.abilities.get_mut(oracle) {
                    for slot in &mut book.slots {
                        slot.cooldown = 0;
                    }
                }
                full_mana(&mut f.world, oracle);
                let slot = f.projected_slot(Ab::PURIFYING_FLAMES);
                order_for(
                    &mut f.world,
                    0,
                    Order::Cast {
                        slot,
                        target: Target::Unit(wire_id(foe)),
                    },
                );
                f.step(20);
            }
            let flames: Vec<_> = shown(&f.world, Some(Team::Dire), foe)
                .effects
                .into_iter()
                .filter(|e| e.id == Ef::ORACLE_PURIFYING_FLAMES)
                .collect();
            assert_eq!(flames.len(), 3, "Purifying Flames must stay separate rows");
            assert!(flames.iter().all(|row| row.stacks.is_none()));
        }
    }
}
