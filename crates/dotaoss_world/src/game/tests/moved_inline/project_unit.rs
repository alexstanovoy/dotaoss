mod unit_projection_tests {
    use crate::game::World;
    use crate::game::project::{ProjectScratch, wire_id};
    use crate::game::project::{
        test_bound_entities as bound_entities,
        test_references_are_carried as references_are_carried,
    };
    use crate::game::tests::support::match_hero;
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::WorldView;
    use dotaoss_proto::{AggroView, Fixed, Team, Ticks, UnitKind, UnitView};

    #[test]
    fn bound_entities_clears_aggro_engaged_and_prunes_deny_issuers_on_truncation() {
        let (world, hero) = match_hero();
        let mut view = world.view(Team::Radiant);
        let template = view.units[0].clone();
        let hero_id = wire_id(hero);
        let kept_ally = dotaoss_proto::EntityId::new(90_000, 1);
        let dropped_target = dotaoss_proto::EntityId::new(90_001, 1);
        let dropped_issuer = dotaoss_proto::EntityId::new(90_002, 1);

        // Build > MAX_VIEW_UNITS so `bound_entities` trims lower-priority neutral creeps.
        view.units.clear();
        let mut hero_unit = UnitView {
            id: hero_id,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            deny: Some(dotaoss_proto::DenyEligibility::Only(vec![
                kept_ally,
                dropped_issuer,
            ])),
            ..template.clone()
        };
        let kept_ally_unit = UnitView {
            id: kept_ally,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            deny: Some(dotaoss_proto::DenyEligibility::Only(vec![dropped_issuer])),
            ..template.clone()
        };
        hero_unit.set_deny(Some(dotaoss_proto::DenyEligibility::Only(vec![
            kept_ally,
            dropped_issuer,
        ])));
        view.units.push(hero_unit);
        view.units.push(kept_ally_unit);
        view.units.push(UnitView {
            id: dropped_target,
            kind: UnitKind::CreepNeutral,
            team: Team::Neutral,
            ..template.clone()
        });
        view.units.push(UnitView {
            id: dropped_issuer,
            kind: UnitKind::CreepNeutral,
            team: Team::Neutral,
            ..template.clone()
        });
        for extra in 0..(dotaoss_proto::limits::MAX_VIEW_UNITS + 4) {
            view.units.push(UnitView {
                id: dotaoss_proto::EntityId::new(100_000 + extra as u32, 1),
                kind: UnitKind::CreepMelee,
                team: Team::Radiant,
                ..template.clone()
            });
        }
        view.units.sort_by_key(|u| u.id);

        view.aggro = vec![AggroView {
            unit: hero_id,
            target: Some(dropped_target),
            swing: None,
            returning: false,
            held_for: Some(Ticks::new(15)),
            draw_wait: None,
            engaged: true,
            aggressive: false,
            chasing: false,
        }];

        bound_entities(Some(Team::Radiant), &mut view, &mut Vec::new());

        assert!(view.unit(dropped_target).is_none());
        assert!(view.unit(dropped_issuer).is_none());
        assert!(references_are_carried(&view));

        // S06-36: truncated aggro target clears `engaged` alongside `target` and `held_for`.
        let aggro = view
            .aggro
            .iter()
            .find(|a| a.unit == hero_id)
            .expect("hero aggro kept");
        assert_eq!(aggro.target, None);
        assert_eq!(aggro.held_for, None);
        assert!(!aggro.engaged);

        // S10-45: truncated deny issuers are pruned; empty `Only` collapses to `None`.
        assert_eq!(
            view.unit(hero_id).unwrap().deny(),
            Some(&dotaoss_proto::DenyEligibility::Only(vec![kept_ally]))
        );
        assert_eq!(view.unit(kept_ally).unwrap().deny(), None);
    }

    #[test]
    fn deny_eligibility_scan_covers_creeps_feast_and_pierce_the_veil() {
        let mut world = World::new(&crate::KITS);
        let spot = dotaoss_proto::Vec2::from_ints(5000, 5000);
        let ls = world.spawn_hero(
            Team::Radiant,
            spot,
            dotaoss_proto::SlotId::of::<0>(),
            dotaoss_proto::HeroId::LIFE_STEALER,
        );
        let muerta = world.spawn_hero(
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(120, 0),
            dotaoss_proto::SlotId::of::<1>(),
            dotaoss_proto::HeroId::MUERTA,
        );
        let creep = world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(200, 0),
        );
        let tower = world.spawn_building(
            dotaoss_core::tower_def(1),
            Team::Radiant,
            spot + dotaoss_proto::Vec2::from_ints(300, 0),
            crate::game::Place::Tower { lane: 1, tier: 1 },
        );
        world.settle();

        // Full-HP creep: not deniable.
        let mut view = WorldView::default();
        let mut scratch = ProjectScratch::default();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(view.unit(wire_id(creep)).unwrap().deny(), None);
        assert_eq!(view.unit(wire_id(tower)).unwrap().deny(), None);

        // Full-HP creep targeted by Enchantress Little Friends: only the ordered ally may attack.
        world
            .enchantress
            .little_friends
            .push(crate::game::LittleFriendOrder {
                owner: muerta,
                creep: ls,
                target: creep,
                until_tick: 30,
                last_seen: None,
            });
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny(),
            Some(&dotaoss_proto::DenyEligibility::Only(vec![wire_id(ls)]))
        );
        world.enchantress.little_friends.clear();

        // Creep below 50% HP: any ally may deny.
        let max_hp = world.stats.get(creep).unwrap().max_hp;
        world.health.get_mut(creep).unwrap().hp = max_hp * Fixed::from_ratio(40, 100);
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny(),
            Some(&dotaoss_proto::DenyEligibility::AnyAlly)
        );

        // Tower below 10% HP while Muerta wears Pierce the Veil: only non-restricted allies may deny.
        let tower_max = world.stats.get(tower).unwrap().max_hp;
        world.health.get_mut(tower).unwrap().hp = tower_max * Fixed::from_ratio(5, 100);
        world.put_modifier(
            muerta,
            crate::game::Modifier::from_delta(
                ModifierKind::state(
                    dotaoss_proto::EffectId::PIERCE_THE_VEIL,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(muerta),
                None,
                Some(60),
            ),
        );
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(tower)).unwrap().deny(),
            Some(&dotaoss_proto::DenyEligibility::Only(vec![wire_id(ls)]))
        );

        // Ethereal deniable creep: only Muerta (Pierce the Veil) can attack it.
        world.put_modifier(
            creep,
            crate::game::Modifier::new(
                ModifierKind::Ethereal { pct: 40 },
                Some(muerta),
                None,
                Some(60),
            ),
        );
        world.settle();
        world.project_into(Some(Team::Radiant), &mut view, &mut scratch, None);
        assert_eq!(
            view.unit(wire_id(creep)).unwrap().deny(),
            Some(&dotaoss_proto::DenyEligibility::Only(vec![wire_id(muerta)]))
        );
    }
}
