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
            ..template.clone()
        };
        let mut kept_ally_unit = UnitView {
            id: kept_ally,
            kind: UnitKind::Hero,
            team: Team::Radiant,
            ..template.clone()
        };
        hero_unit.set_deny(Some(dotaoss_proto::DenyEligibility::Only(vec![
            kept_ally,
            dropped_issuer,
        ])));
        kept_ally_unit.set_deny(Some(dotaoss_proto::DenyEligibility::Only(vec![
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
                ModifierKind::Ethereal {
                    effect: dotaoss_proto::EffectId::GHOST_FORM,
                    pct: 40,
                },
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

/// `StatusFlags::NO_HEALTH_BAR` parity tests against live Dota 7.42a (build 7029).
mod health_bars_7029 {
    use dotaoss_core::heroes::{
        beastmaster, bex, brewmaster, broodmother, chen, clinkz, elder_titan, enigma, furion,
        grimstroke, gyrocopter, juggernaut, keeper_of_the_light, lich, lone_druid, lycan, phoenix,
        pugna, rattletrap, shadow_shaman, techies, templar_assassin, tidehunter, tinker, undying,
        venomancer, visage, warlock, weaver, wraith_king, zeus,
    };
    use dotaoss_core::{
        DEATH_WARD_UNIT, FIRE_REMNANT_UNIT, ModFlags, ModifierKind, NO_HEALTH_BAR_EFFECTS,
        NO_HEALTH_BAR_TEMPLATES, OBSERVER_WARD, REMNANT_UNIT, ROSHAN, SENTRY_WARD, effect_def,
        effect_hides_health_bar, rules, template_hides_health_bar, unit_data::UNDERLORD_PORTAL_DEF,
    };
    use dotaoss_proto::{
        AbilityId as Ab, EffectId as Ef, HeroId, MapId, Order, StatusFlags, Target, Team, UnitKind,
        Vec2,
    };

    use crate::game::tests::illusions::stand_in_illusion;
    use crate::game::tests::support::{
        HeroTestFixture, config_on, fell_at, order_for, put_on, shown, structure_at,
    };
    use crate::game::{Entity, RemovalReason, World, wire_id};

    fn has_no_health_bar(world: &World, unit: Entity) -> bool {
        let view = shown(world, None, unit);
        (view.statuses.bits & StatusFlags::NO_HEALTH_BAR) != 0
    }

    fn max_hero_skills(f: &mut HeroTestFixture) {
        let entity = f.hero;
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
    fn no_health_bar_effects_toggle_status_flag_on_live_hero() {
        assert_eq!(NO_HEALTH_BAR_EFFECTS.len(), 42);
        let mut f = HeroTestFixture::new(HeroId::AXE, 600);
        let hero = f.hero;
        assert!(
            !has_no_health_bar(&f.world, hero),
            "plain hero must display a health bar"
        );
        for id in NO_HEALTH_BAR_EFFECTS {
            let def = effect_def(id).expect("live effect def");
            assert!(
                def.no_health_bar,
                "{id:?} ({}) missing no_health_bar",
                def.key
            );
            assert!(
                def.row().no_health_bar,
                "{id:?} EffectRow missing no_health_bar"
            );
            assert!(effect_hides_health_bar(id));

            put_on(
                &mut f.world,
                hero,
                ModifierKind::state(id, ModFlags::NONE),
                60,
            );
            f.world.refresh_stats();
            assert!(
                has_no_health_bar(&f.world, hero),
                "hero wearing {id:?} ({}) must project StatusFlags::NO_HEALTH_BAR",
                def.key
            );
            f.world.remove_effect(hero, RemovalReason::Expired, id);
            f.world.refresh_stats();
            assert!(
                !has_no_health_bar(&f.world, hero),
                "hero must regain health bar after {id:?} ({}) ends",
                def.key
            );
        }

        // Effects without `no_health_bar` leave a hero's overhead health bar visible—including
        // bare invulnerability on a hero (unlike invulnerable non-heroes and illusions, which
        // hide their bar without needing a `no_health_bar` effect).
        for (id, flags) in [
            (Ef::STUNNED, ModFlags::STUNNED),
            (Ef::POWER_COG, ModFlags::NONE),
            (Ef::SONG_OF_THE_SIREN, ModFlags::INVULNERABLE),
            (Ef::BRISTLEBACK_QUILL_SPRAY, ModFlags::NONE),
        ] {
            assert!(!effect_hides_health_bar(id));
            put_on(&mut f.world, hero, ModifierKind::state(id, flags), 60);
            f.world.refresh_stats();
            assert!(
                !has_no_health_bar(&f.world, hero),
                "hero wearing {id:?} must keep its health bar"
            );
            f.world.remove_effect(hero, RemovalReason::Expired, id);
            f.world.refresh_stats();
        }
    }

    #[test]
    fn no_health_bar_permanent_templates_and_unit_defs() {
        let bar_less_templates = [
            "dota_fountain",
            "ent_dota_fountain_bad",
            "ent_dota_fountain_good",
            "ent_dota_halloffame",
            "npc_dota_aether_remnant",
            "npc_dota_beastmaster_axe",
            "npc_dota_broodmother_web",
            "npc_dota_centaur_cart",
            "npc_dota_dark_willow_creature",
            "npc_dota_elder_titan_ancestral_spirit",
            "npc_dota_ember_spirit_remnant",
            "npc_dota_invisible_vision_source",
            "npc_dota_lantern",
            "npc_dota_largo_frogling",
            "npc_dota_lotus_pool",
            "npc_dota_muerta_revenant",
            "npc_dota_ringmaster_wheel",
            "npc_dota_side_gunner",
            "npc_dota_slark_visual",
            "npc_dota_stormspirit_remnant",
            "npc_dota_troll_warlord_axe",
            "npc_dota_unit_twin_gate",
            "npc_dota_unit_underlord_portal",
            "npc_dota_watch_tower",
            "npc_dota_wisp_spirit",
            "npc_dota_witch_doctor_death_ward",
            "npc_dota_xp_fountain",
        ];
        assert_eq!(NO_HEALTH_BAR_TEMPLATES.len(), bar_less_templates.len());
        for key in bar_less_templates {
            assert!(
                template_hides_health_bar(key),
                "{key} must be classified as bar-less"
            );
        }

        let mut f = HeroTestFixture::new(HeroId::AXE, 600);
        let spot = f.mid + Vec2::from_ints(0, 200);
        for (label, def) in [
            ("broodmother_web", &broodmother::WEB_UNIT),
            ("astral_spirit", &elder_titan::ASTRAL_SPIRIT_UNIT),
            ("fire_remnant", &FIRE_REMNANT_UNIT),
            ("death_ward", &DEATH_WARD_UNIT),
            ("underlord_portal", &UNDERLORD_PORTAL_DEF),
        ] {
            assert!(def.no_health_bar, "{label} UnitDef must set no_health_bar");
            let unit = f.world.spawn_unit(def, Team::Radiant, spot);
            f.world.refresh_stats();
            assert!(
                has_no_health_bar(&f.world, unit),
                "spawned {label} must set StatusFlags::NO_HEALTH_BAR"
            );
            f.world.despawn(unit);
        }

        for (label, def) in [
            ("bex_tendril", &bex::BEX_TENDRIL_UNIT),
            ("bex_cosmic_horror", &bex::BEX_COSMIC_HORROR_UNIT),
            ("power_cog", &rattletrap::POWER_COG_UNIT),
            ("plague_ward", &venomancer::PLAGUE_WARD_UNIT),
            ("techies_land_mine", &techies::PROXIMITY_MINE_UNIT),
            ("techies_innate_mine", &techies::MAD_BARREL_UNIT),
            ("lich_ice_spire", &lich::ICE_SPIRE_UNIT),
            ("undying_tombstone_1", &undying::TOMBSTONE_UNITS[0]),
            ("undying_tombstone_4", &undying::TOMBSTONE_UNITS[3]),
            ("undying_zombie", &undying::TOMBSTONE_ZOMBIE_UNIT),
            ("phoenix_sun", &phoenix::PHOENIX_SUN_UNIT),
            ("serpent_ward", &shadow_shaman::SERPENT_WARD_UNIT),
            ("nether_ward", &pugna::NETHER_WARD_UNIT),
            ("healing_ward", &juggernaut::HEALING_WARD_UNIT),
            ("treant", &furion::TREANT_UNIT),
            ("warlock_golem", &warlock::WARLOCK_GOLEM_UNITS[0]),
            ("visage_familiar", &visage::VISAGE_FAMILIAR_UNITS[0]),
            ("lycan_wolf", &lycan::LYCAN_WOLF_UNITS[0]),
            ("eidolon", &enigma::EIDOLON_UNITS[0]),
            ("skeleton_warrior", &wraith_king::SKELETON_WARRIOR_UNIT),
            ("weaver_swarm", &weaver::SWARM_BEETLE_UNIT),
            ("zeus_nimbus", &zeus::NIMBUS_UNIT),
            ("tinker_turret", &tinker::TURRET_UNITS[0]),
            ("tidehunter_anchor", &tidehunter::DEAD_IN_THE_WATER_ANCHOR),
            ("psionic_trap", &templar_assassin::PSIONIC_TRAP_UNIT),
            ("homing_missile", &gyrocopter::HOMING_MISSILE_UNIT),
            ("will_o_wisp", &keeper_of_the_light::WILL_O_WISP_UNIT),
            ("grimstroke_phantom", &grimstroke::PHANTOM_UNIT),
            ("chen_zealot", &chen::CHEN_ZEALOT_UNIT),
            ("clinkz_skeleton", &clinkz::SKELETON_ARCHER_UNIT),
            ("beastmaster_boar", &beastmaster::RAZORBACK_UNITS[0]),
            ("beastmaster_hawk", &beastmaster::RAPTOR_UNITS[0]),
            ("beastmaster_thunderhide", &beastmaster::THUNDERHIDE_UNIT),
            ("brewmaster_earth", &brewmaster::BREWLING_UNITS[0][0]),
            ("spirit_bear", &lone_druid::SPIRIT_BEAR_UNIT),
            ("observer_ward", &OBSERVER_WARD),
            ("sentry_ward", &SENTRY_WARD),
            ("roshan", &ROSHAN),
        ] {
            assert!(
                !def.no_health_bar,
                "{label} UnitDef must not permanently set no_health_bar"
            );
            let unit = f.world.spawn_unit(def, Team::Radiant, spot);
            f.world.refresh_stats();
            assert!(
                !has_no_health_bar(&f.world, unit),
                "spawned {label} must keep its health bar"
            );
            f.world.despawn(unit);
        }
    }

    #[test]
    fn no_health_bar_power_cogs_keep_bar_and_invulnerable_non_heroes_hide_bar() {
        // Live Power Cogs stand with a health bar visible.
        let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 600);
        max_hero_skills(&mut f);
        let slot = f.projected_slot(Ab::POWER_COGS);
        order_for(
            &mut f.world,
            0,
            Order::Cast {
                slot,
                target: Target::None,
            },
        );
        f.step(10);
        let cogs: Vec<Entity> = f
            .world
            .entities
            .iter()
            .filter(|&e| {
                f.world.def.get(e).is_some_and(|d| {
                    d.0.template == dotaoss_core::Template::Unit("npc_dota_rattletrap_cog")
                })
            })
            .collect();
        assert!(!cogs.is_empty(), "Power Cogs spawned");
        for cog in cogs {
            assert!(
                !has_no_health_bar(&f.world, cog),
                "standing Power Cog must display its health bar"
            );
        }

        // Earth Spirit Stone Remnant hides its health bar via invulnerability, not permanently.
        assert!(
            !REMNANT_UNIT.no_health_bar,
            "Stone Remnant is not permanently bar-less by template"
        );
        let spot = f.mid + Vec2::from_ints(0, 200);
        let stone = f.world.spawn_unit(&REMNANT_UNIT, Team::Radiant, spot);
        f.world.refresh_stats();
        assert!(
            has_no_health_bar(&f.world, stone),
            "invulnerable Stone Remnant must hide its health bar"
        );
        f.world.despawn(stone);

        // Non-hero bodies (e.g. Plague Ward) keep a health bar while vulnerable and hide it while
        // invulnerable.
        let ward = f
            .world
            .spawn_unit(&venomancer::PLAGUE_WARD_UNIT, Team::Radiant, spot);
        f.world.refresh_stats();
        assert!(!has_no_health_bar(&f.world, ward));
        put_on(
            &mut f.world,
            ward,
            ModifierKind::state(Ef::SONG_OF_THE_SIREN, ModFlags::INVULNERABLE),
            30,
        );
        f.world.refresh_stats();
        assert!(
            has_no_health_bar(&f.world, ward),
            "invulnerable non-hero must hide its health bar"
        );
    }

    #[test]
    fn no_health_bar_invulnerable_hero_abilities_in_live_play() {
        // Juggernaut Omnislash
        {
            let mut f = HeroTestFixture::new(HeroId::JUGGERNAUT, 250);
            max_hero_skills(&mut f);
            let slot = f.projected_slot(Ab::OMNISLASH);
            let foe = f.foe;
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::Unit(wire_id(foe)),
                },
            );
            f.step(15);
            assert!(f.has_effect(f.hero, Ef::OMNISLASH));
            assert!(
                has_no_health_bar(&f.world, f.hero),
                "Juggernaut during Omnislash must hide his health bar"
            );
        }
        // Ember Spirit Sleight of Fist
        {
            let mut f = HeroTestFixture::new(HeroId::EMBER_SPIRIT, 300);
            max_hero_skills(&mut f);
            let slot = f.projected_slot(Ab::SLEIGHT_OF_FIST);
            let foe_pos = f.pos(f.foe);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::Pos(foe_pos),
                },
            );
            f.step(2);
            assert!(f.has_effect(f.hero, Ef::SLEIGHT_OF_FIST_CASTER));
            assert!(
                has_no_health_bar(&f.world, f.hero),
                "Ember Spirit during Sleight of Fist must hide his health bar"
            );
        }
        // Phantom Lancer Doppelganger
        {
            let mut f = HeroTestFixture::new(HeroId::PHANTOM_LANCER, 400);
            max_hero_skills(&mut f);
            let slot = f.projected_slot(Ab::DOPPELGANGER);
            let target_pos = f.mid + Vec2::from_ints(200, 0);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::Pos(target_pos),
                },
            );
            f.step(10);
            assert!(f.has_effect(f.hero, Ef::DOPPELGANGER_PHASE));
            assert!(
                has_no_health_bar(&f.world, f.hero),
                "Phantom Lancer during Doppelganger phase must hide his health bar"
            );
        }
        // Naga Siren Mirror Image
        {
            let mut f = HeroTestFixture::new(HeroId::NAGA_SIREN, 400);
            max_hero_skills(&mut f);
            let slot = f.projected_slot(Ab::MIRROR_IMAGE);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::None,
                },
            );
            f.step(15);
            assert!(f.has_effect(f.hero, Ef::MIRROR_IMAGE_INVULN));
            assert!(
                has_no_health_bar(&f.world, f.hero),
                "Naga Siren during Mirror Image split must hide her health bar"
            );
        }
        // Chaos Knight Phantasm
        {
            let mut f = HeroTestFixture::new(HeroId::CHAOS_KNIGHT, 400);
            max_hero_skills(&mut f);
            let slot = f.projected_slot(Ab::PHANTASM);
            order_for(
                &mut f.world,
                0,
                Order::Cast {
                    slot,
                    target: Target::None,
                },
            );
            f.step(15);
            assert!(f.has_effect(f.hero, Ef::PHANTASM_INVULN));
            assert!(
                has_no_health_bar(&f.world, f.hero),
                "Chaos Knight during Phantasm split must hide his health bar"
            );
        }
    }

    #[test]
    fn no_health_bar_map_structures_glyph_and_courier() {
        let cfg = config_on(MapId(0));
        let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
        world.step();

        let mut t1_count = 0usize;
        let mut guarded_count = 0usize;
        let mut objective_count = 0usize;
        for entity in world.entities.iter().collect::<Vec<_>>() {
            let Some(&kind) = world.kind.get(entity) else {
                continue;
            };
            let invuln = world.stats.get(entity).is_some_and(|s| s.invulnerable);
            let nohb = has_no_health_bar(&world, entity);
            match kind {
                UnitKind::Tower => {
                    if invuln {
                        guarded_count += 1;
                        assert!(nohb, "guarded Tier 2+ tower must hide its health bar");
                    } else {
                        t1_count += 1;
                        assert!(!nohb, "vulnerable Tier 1 tower must show its health bar");
                    }
                }
                UnitKind::Barracks | UnitKind::Ancient | UnitKind::Filler => {
                    assert!(invuln, "{kind:?} starts guarded");
                    guarded_count += 1;
                    assert!(nohb, "guarded {kind:?} must hide its health bar");
                }
                UnitKind::Fountain
                | UnitKind::Outpost
                | UnitKind::Watcher
                | UnitKind::Shrine
                | UnitKind::LotusPool
                | UnitKind::TwinGate => {
                    objective_count += 1;
                    assert!(
                        nohb,
                        "map structure/objective {kind:?} must hide its health bar"
                    );
                }
                UnitKind::Courier => {
                    assert!(invuln, "courier in fountain is invulnerable");
                    assert!(
                        !nohb,
                        "courier in fountain must keep its health bar despite fountain invulnerability"
                    );
                    put_on(
                        &mut world,
                        entity,
                        ModifierKind::state(Ef::SHIELDED, ModFlags::NONE),
                        60,
                    );
                    world.refresh_stats();
                    assert!(
                        has_no_health_bar(&world, entity),
                        "courier with Courier Shield active must hide its health bar"
                    );
                    world.remove_effect(entity, RemovalReason::Expired, Ef::SHIELDED);
                    world.refresh_stats();
                    assert!(!has_no_health_bar(&world, entity));
                }
                _ => {}
            }
        }
        assert!(t1_count > 0 && guarded_count > 0 && objective_count > 0);

        let radiant_lane_t1 = rules::RADIANT_TOWERS[0].2;
        let radiant_lane_t2 = rules::RADIANT_TOWERS[1].2;
        let t1 = structure_at(&world, radiant_lane_t1);
        let t2 = structure_at(&world, radiant_lane_t2);

        put_on(&mut world, t1, ModifierKind::Fortified, 60);
        world.refresh_stats();
        assert!(
            !has_no_health_bar(&world, t1),
            "Glyphed Tier 1 tower must keep its health bar"
        );
        assert!(has_no_health_bar(&world, t2));

        fell_at(&mut world, radiant_lane_t1);
        assert!(
            !has_no_health_bar(&world, t2),
            "Tier 2 tower must show its health bar once Tier 1 falls"
        );
    }

    #[test]
    fn no_health_bar_illusions_and_reflections() {
        let mut f = HeroTestFixture::new(HeroId::TERRORBLADE, 600);
        let hero = f.hero;
        let spot = f.mid + Vec2::from_ints(120, 0);
        let illusion = stand_in_illusion(&mut f.world, hero, spot);
        f.world.refresh_stats();
        assert!(
            !has_no_health_bar(&f.world, illusion),
            "normal active illusion must display its health bar"
        );
        put_on(
            &mut f.world,
            illusion,
            ModifierKind::state(Ef::SONG_OF_THE_SIREN, ModFlags::INVULNERABLE),
            30,
        );
        f.world.refresh_stats();
        assert!(
            has_no_health_bar(&f.world, illusion),
            "invulnerable illusion must hide its health bar"
        );
    }
}
