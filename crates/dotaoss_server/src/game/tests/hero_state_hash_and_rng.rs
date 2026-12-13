//! Internal white-box state-hash, RNG period, overflow, and cache-invalidation tests for heroes.

/// Internal engine-only unit tests for Shadow Fiend (`KEPT_INTERNAL`).
/// All behavioral Shadow Fiend tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/fiend.rs`.
mod fiend {
    use dotaoss_core::{MELEE_CREEP, rules};
    use dotaoss_proto::{
        AbilityId, EventKind, Fixed, HeroId, Inflictor, SlotId, Target, Team, Vec2,
    };

    use super::super::support::cast;
    use crate::game::{UnitOrder, wire_id};

    const REQUIEM_SLOT: u8 = 5;

    /// 7.41f's torn resistance stays in the rules, out of 7.42's requiem: a requiem blow that carries
    /// a tear (attached here as a test attaches retired content) tears it, 1 - (1 - own) * 1.05.
    #[test]
    fn a_requiem_blow_that_carries_a_tear_tears_magic_resistance_by_its_share() {
        let (mut world, fiend, _mark) = fiend_and_a_mark(1500);
        let foe = world.spawn_hero(
            Team::Dire,
            Vec2::from_ints(7000, 5000),
            SlotId(1),
            HeroId::SHADOW_FIEND,
        );
        world.settle();
        world.step();
        let own = world.stats.get(foe).expect("settled").magic_resist_bp;
        let fear = crate::game::Fear {
            first: 18,
            line: 18,
            most: 65,
            tear_pct: 5,
        };
        world.push_hit_with_effect(
            Some(fiend),
            foe,
            10,
            dotaoss_proto::DamageKind::Magical,
            crate::game::HitEffect::Requiem {
                level: 0,
                fear,
                heal_pct: 0,
                line: None,
            },
            Some(Inflictor::Ability(AbilityId::REQUIEM)),
        );
        world.step();
        world.step();
        let torn = rules::NOMINAL_BP - (rules::NOMINAL_BP - own) * 105 / 100;
        assert_eq!(world.stats.get(foe).expect("settled").magic_resist_bp, torn);
        assert!(world.has_effect(foe, dotaoss_proto::EffectId::REQUIEM_SLOW));
    }

    /// A Scepter requiem of twenty souls flies out and back through rings of foes and friends, a
    /// hero among them, some frightened off where they stood and some brought down. Whom each line
    /// burns, on which tick and in which order is pinned, as the order of the blows decides what
    /// the fear, the deaths and the draws after them come to.
    #[test]
    fn a_crowded_scepter_requiem_burns_the_same_units_in_the_same_order_every_tick() {
        let (mut world, fiend, mark) = fiend_and_a_mark(400);
        assert!(world.grant_upgrade_on(fiend, dotaoss_core::HeroUpgrade::Scepter));
        hand_souls(&mut world, fiend, 20);
        world.set_order(fiend, UnitOrder::Stand);
        let from = world.pos(fiend).expect("standing");
        let mut crowd = vec![mark];
        for (ring, reach) in [90, 260, 480, 730, 990, 1240].into_iter().enumerate() {
            for nth in 0..14 {
                let facing = dotaoss_proto::Angle {
                    brads: (nth * 65536 / 14 + ring as u32 * 1777) as u16,
                };
                let at = dotaoss_core::point_ahead(from, facing, Fixed::from_int(reach));
                let side = if nth % 5 == 4 {
                    Team::Radiant
                } else {
                    Team::Dire
                };
                crowd.push(world.spawn_unit(&MELEE_CREEP, side, at));
            }
        }
        let hero_at = from + Vec2::from_ints(640, 90);
        crowd.push(world.spawn_hero(Team::Dire, hero_at, SlotId(1), HeroId::PUDGE));
        world.settle();
        for (nth, &unit) in crowd.iter().enumerate() {
            let hp = Fixed::from_int(if nth % 9 == 0 { 60 } else { 3000 });
            world.stats.get_mut(unit).expect("stats").max_hp = hp;
            world.health.get_mut(unit).expect("health").hp = hp;
            world.set_order(unit, UnitOrder::Stand);
        }
        world.step();

        let mut burns = crate::engine::Fnv::new();
        let mut count = 0;
        let mut events = cast(&mut world, REQUIEM_SLOT, Target::None);
        for tick in 0..240 {
            for event in &events {
                if let EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::REQUIEM)),
                    ..
                } = event.kind()
                {
                    let who = crowd
                        .iter()
                        .position(|&unit| wire_id(unit) == target)
                        .expect("only the crowd is burnt");
                    burns.u32(tick);
                    burns.u32(who as u32);
                    burns.i32(amount);
                    count += 1;
                }
            }
            events = world.step();
        }
        assert!(
            world
                .entities
                .iter()
                .all(|e| world.requiem_line.get(e).is_none()),
            "every line has flown out and back"
        );
        assert_eq!(
            (count, burns.done()),
            (360, 8_801_421_564_408_980_140),
            "who burns, when, in which order"
        );
    }

    fn fiend_and_a_mark(
        apart: i32,
    ) -> (crate::game::World, crate::game::Entity, crate::game::Entity) {
        let mut world = crate::game::World::new();
        let fiend = super::super::support::seated_hero(
            &mut world,
            dotaoss_proto::Vec2::from_ints(5000, 5000),
            dotaoss_proto::HeroId::SHADOW_FIEND,
        );
        let mark = world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            dotaoss_proto::Team::Dire,
            dotaoss_proto::Vec2::from_ints(5000 + apart, 5000),
        );
        if let Some(book) = world.abilities.get_mut(fiend) {
            for held in book.slots.iter_mut() {
                held.level = 1;
            }
        }
        world.settle();
        world.step();
        (world, fiend, mark)
    }

    fn hand_souls(world: &mut crate::game::World, hero: crate::game::Entity, many: u32) {
        world.set_souls(hero, many);
    }
}

/// Internal sight/ground forest-rebuild consistency test for Nature's Prophet (`KEPT_INTERNAL`).
/// All behavioral Nature's Prophet tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/furion.rs`.
mod furion {
    use dotaoss_proto::{AbilityId as Ab, HeroId, Target};

    use super::super::support::HeroTestFixture;
    use crate::game::wire_id;

    fn set_furion_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
        let skills: Vec<u8> = f
            .world
            .abilities
            .get(f.hero)
            .map(|book| {
                book.slots
                    .iter()
                    .map(|slot| match slot.id {
                        Ab::SPROUT => q,
                        Ab::TELEPORTATION => w,
                        Ab::FORCE_OF_NATURE => e,
                        Ab::WRATH_OF_NATURE => r_lvl,
                        _ => slot.level,
                    })
                    .collect()
            })
            .unwrap_or_default();
        f.set_level_and_skills(f.hero, hero_level, &skills);
    }

    #[test]
    fn sprout_planting_and_expiry_lay_sight_and_ground_as_from_scratch() {
        let mut f = HeroTestFixture::new(HeroId::FURION, 400);
        set_furion_skills(&mut f, 7, 4, 0, 0, 0);
        f.cast(0, 0, Target::Unit(wire_id(f.foe)));
        f.step(15);
        assert_eq!(f.world.trees.planted().len(), 8);
        super::super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
        f.step(125);
        assert!(f.world.trees.planted().is_empty(), "the ring has gone");
        super::super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
    }
}

/// Muerta (`npc_dota_hero_muerta`) internal world-hash invariant.
///
/// Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/muerta.rs`.
mod muerta {
    use dotaoss_proto::HeroId;

    use super::super::support::HeroTestFixture;

    #[test]
    fn world_hash_includes_the_gunslinger_recursion_guard() {
        let mut f = HeroTestFixture::new(HeroId::MUERTA, 300);
        let clear = f.world.hash();
        f.world.muerta.in_gunslinger = true;
        assert_ne!(f.world.hash(), clear);
        f.world.muerta.in_gunslinger = false;
        assert_eq!(f.world.hash(), clear);
    }
}

/// Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) internal RNG-stream invariant.
///
/// Gameplay tests live in `crates/dotaoss_scenarios/tests/heroes_k_o/obsidian_destroyer.rs`.
mod obsidian_destroyer {
    use dotaoss_proto::HeroId;

    use super::super::support::HeroTestFixture;
    use crate::game::wire_id;

    /// Whether Essence Flux (30%) procs on a cast by `caster` at `tick`.
    fn essence_flux_procs(
        world: &crate::game::World,
        caster: crate::engine::Entity,
        tick: u32,
    ) -> bool {
        world
            .rng
            .for_unit_at_tick(crate::game::Purpose::EssenceFlux, wire_id(caster), tick)
            .below(100)
            < 30
    }

    #[test]
    fn essence_flux_procs_do_not_repeat_every_256_ticks() {
        let f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
        let procs: Vec<bool> = (0..2048)
            .map(|tick| essence_flux_procs(&f.world, f.hero, tick))
            .collect();
        let rate = procs.iter().filter(|&&proc| proc).count();
        assert!(
            (480..750).contains(&rate),
            "about 30% of 2048 casts proc, got {rate}"
        );
        let repeated = (0..1792).filter(|&t| procs[t] == procs[t + 256]).count();
        assert!(
            repeated < 1600,
            "casts 256 ticks apart must roll independently ({repeated} of 1792 agree)"
        );
    }
}

/// Internal fixed-point overflow saturation test for Pudge Flesh Heap.
/// Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/pudge.rs`.
mod pudge {
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::{AbilityId, Fixed};

    #[test]
    fn flesh_heap_802_stacks_saturates_without_fixed_overflow() {
        let (mut world, pudge, _) = pudge_and_a_mark(400);
        world
            .modifiers
            .get_or_insert_with(pudge, Default::default)
            .set_count(
                ModifierKind::flesh_heap,
                802,
                (pudge, AbilityId::FLESH_HEAP),
            );
        world.refresh_stats();
        let max_hp = world.stats.get(pudge).expect("Pudge stats").max_hp;
        assert!(max_hp > Fixed::from_int(32_000));
    }

    /// Pudge with his hook learned and a Dire creep `apart` east of him, one
    /// tick on.
    fn pudge_and_a_mark(
        apart: i32,
    ) -> (crate::game::World, crate::game::Entity, crate::game::Entity) {
        let mut world = crate::game::World::new();
        let pudge = super::super::support::seated_hero(
            &mut world,
            dotaoss_proto::Vec2::from_ints(5000, 5000),
            dotaoss_proto::HeroId::PUDGE,
        );
        let mark = world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            dotaoss_proto::Team::Dire,
            dotaoss_proto::Vec2::from_ints(5000 + apart, 5000),
        );
        super::super::support::set_level(&mut world, pudge, 0, 1);
        // Pudge already faces the mark, so that a hook leaves after its own cast point.
        super::super::support::face_toward(
            &mut world,
            pudge,
            dotaoss_proto::Vec2::from_ints(5000 + apart, 5000),
        );
        world.settle();
        world.step();
        (world, pudge, mark)
    }
}

/// Internal unit check for Riki's static cloak fade rank guard.
/// Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/riki.rs`.
mod riki {
    #[test]
    fn cloak_fade_accepts_an_untrained_rank() {
        assert_eq!(
            crate::game::World::cloak_fade(0),
            crate::game::World::cloak_fade(1)
        );
    }
}

/// Internal simulation tests for Templar Assassin (`npc_dota_hero_templar_assassin`).
///
/// Behavioral gameplay coverage lives in `crates/dotaoss_scenarios/tests/heroes_s_z/templar_assassin.rs`.
/// This file keeps only tests that assert internal stat-dirty/caching invariants unreachable over
/// the network protocol.
mod templar_assassin {
    use dotaoss_proto::{EffectId as Ef, HeroId};

    use super::super::support::HeroTestFixture;

    #[test]
    fn ramped_inner_peace_does_not_rederive_a_meditating_templar_each_tick() {
        let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 2000);
        f.step(80);
        assert!(f.has_effect(f.hero, Ef::INNER_PEACE));
        let ramped = f.world.stats.get(f.hero).copied().unwrap().hp_regen;
        f.step(1);
        assert!(
            !f.world.stats_were_flushed(f.hero),
            "a fully ramped Inner Peace changes no stat input"
        );
        assert_eq!(f.world.stats.get(f.hero).unwrap().hp_regen, ramped);
    }
}

/// Internal simulation tests for Terrorblade (`npc_dota_hero_terrorblade`).
///
/// Behavioral gameplay coverage lives in `crates/dotaoss_scenarios/tests/heroes_s_z/terrorblade.rs`.
/// This file keeps only tests that assert internal dirty-tracking / modifier-renewal invariants
/// unreachable over the network protocol.
mod terrorblade {
    use dotaoss_core::ModifierKind;
    use dotaoss_proto::{EffectId, HeroId, Target};

    use super::super::support::{HeroTestFixture, stats_of};

    const CONJURE_IMAGE: u8 = 1;

    fn owned_illusions(fx: &HeroTestFixture) -> Vec<crate::engine::Entity> {
        fx.world
            .entities
            .iter()
            .filter(|&e| {
                fx.world.alive(e)
                    && fx
                        .world
                        .illusion
                        .get(e)
                        .is_some_and(|ill| ill.owner() == fx.hero)
            })
            .collect()
    }

    #[test]
    fn dark_unity_renews_a_held_aura_without_rederiving_the_illusion() {
        let mut fx = HeroTestFixture::new(HeroId::TERRORBLADE, 500);
        fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 0, 0, 1]);
        fx.cast(0, CONJURE_IMAGE, Target::None);
        fx.step(8);
        let ill = owned_illusions(&fx)[0];
        let held = *fx
            .world
            .modifiers
            .get(ill)
            .expect("illusion modifiers")
            .active()
            .find(|held| held.kind.effect_id() == EffectId::DARK_UNITY)
            .expect("Dark Unity on the nearby illusion");
        let full = held.ticks_left.expect("an aura's modifier lingers");
        let damage = stats_of(&fx.world, ill).damage;
        fx.world.flush_dirty_stats();

        // Unchanged but for its timer: only the timer is renewed.
        let fresh = held;
        fx.world
            .modifiers
            .get_mut_untracked(ill)
            .expect("illusion modifiers")
            .0
            .iter_mut()
            .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
            .for_each(|on| on.ticks_left = Some(1));
        fx.world.renew_or_put_stat_modifier(ill, fresh);
        assert!(
            !fx.world.modifiers.stat_changed(ill.index()),
            "renewing an unchanged aura must not mark the illusion's stats dirty"
        );
        let renewed: Vec<_> = fx
            .world
            .modifiers
            .get(ill)
            .unwrap()
            .active()
            .copied()
            .collect();
        let renewed: Vec<_> = renewed
            .iter()
            .filter(|on| on.kind.effect_id() == EffectId::DARK_UNITY)
            .collect();
        assert_eq!(renewed.len(), 1);
        assert_eq!(renewed[0].ticks_left, Some(full));
        assert_eq!(renewed[0].ticks_total, Some(full));

        // A changed bonus is put on again and re-derived.
        let ModifierKind::StatMod {
            effect,
            stackable,
            mut delta,
            flags,
        } = held.kind
        else {
            panic!("Dark Unity is a stat modifier");
        };
        delta.outgoing_damage_pct = 0;
        let weaker = crate::game::Modifier {
            kind: ModifierKind::StatMod {
                effect,
                stackable,
                delta,
                flags,
            },
            ..held
        };
        fx.world.renew_or_put_stat_modifier(ill, weaker);
        assert_eq!(stats_of(&fx.world, ill).damage * 160 / 100, damage);
    }
}

/// Internal simulation tests for Viper (`npc_dota_hero_viper`).
///
/// Behavioral gameplay coverage lives in `crates/dotaoss_scenarios/tests/heroes_s_z/viper.rs`.
/// This file keeps only tests that assert internal `World::hash()` state-fingerprint inclusion
/// unreachable over the network protocol.
mod viper {
    use dotaoss_proto::HeroId;

    use super::super::support::HeroTestFixture;

    #[test]
    fn viper_state_contributes_to_world_hash() {
        use crate::engine::Specimen;
        let f = HeroTestFixture::new(HeroId::VIPER, 400);
        let h0 = f.world.hash();
        assert_eq!(f.world.viper, crate::game::ViperState::default());

        let mut cloned = f.world.clone();
        cloned.viper = crate::game::ViperState::high();
        assert_ne!(
            h0,
            cloned.hash(),
            "non-empty ViperState changes world state hash"
        );
    }
}
