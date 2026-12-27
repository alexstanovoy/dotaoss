mod payload_tests {
    use crate::engine::Entity;
    use crate::game::components::*;
    use dotaoss_core::{Buff, DeltaModifier, ModifierKind, StatDelta};
    use dotaoss_proto::{AbilityId, Fixed, Inflictor, Team};

    #[test]
    fn recycled_modifier_slots_hash_only_their_current_payloads() {
        let input = |damage| {
            StatBuff {
                effect: dotaoss_proto::EffectId::CRYSTAL_NOVA,
                buff: Buff::flat(&[(dotaoss_core::Stat::Damage, damage)]),
                undispellable: false,
            }
            .modifier(None, None, Some(1))
        };

        let mut world = crate::game::World::new(&crate::KITS);
        let temporary = world.spawn();
        let bearer = world.spawn();
        world.modifiers.insert(bearer, Modifiers::default());
        let mut recycled = world.clone();
        recycled.modifiers.insert(temporary, Modifiers::default());
        recycled.modifiers.put_raw(temporary, input(1));
        recycled.modifiers.put_raw(bearer, input(10));
        recycled.modifiers.remove(temporary);

        world.modifiers.put_raw(bearer, input(10));
        assert_eq!(world.hash(), recycled.hash());
        let different_payload = world.hash();
        recycled.modifiers.put_raw(bearer, input(20));
        assert_ne!(different_payload, recycled.hash());
        assert_eq!(recycled.modifiers.buffs.slots.len(), 2);
        assert_eq!(recycled.modifiers.extras.slots.len(), 2);
    }

    #[test]
    fn recycled_stat_delta_slots_hash_only_their_current_payloads() {
        let input = |damage| {
            let mut delta = StatDelta::ZERO;
            delta.damage = damage;
            Modifier::from_delta(
                ModifierKind::stat_mod(
                    dotaoss_proto::EffectId::CRYSTAL_NOVA,
                    delta,
                    dotaoss_core::ModFlags::NONE,
                ),
                None,
                None,
                Some(1),
            )
        };

        let mut world = crate::game::World::new(&crate::KITS);
        let temporary = world.spawn();
        let bearer = world.spawn();
        world.modifiers.insert(bearer, Modifiers::default());
        let mut recycled = world.clone();
        recycled.modifiers.insert(temporary, Modifiers::default());
        recycled.modifiers.put_raw(temporary, input(1));
        recycled.modifiers.put_raw(bearer, input(10));
        recycled.modifiers.remove(temporary);

        world.modifiers.put_raw(bearer, input(10));
        assert_eq!(world.hash(), recycled.hash());
        let different_payload = world.hash();
        recycled.modifiers.put_raw(bearer, input(20));
        assert_ne!(different_payload, recycled.hash());
        assert_eq!(recycled.modifiers.deltas.slots.len(), 2);
    }

    #[test]
    fn depleting_a_barrier_releases_its_extra_payload_slot() {
        let mut world = crate::game::World::new(&crate::KITS);
        let hero = world.spawn_hero(
            Team::Radiant,
            dotaoss_proto::Vec2::from_ints(5000, 5000),
            dotaoss_proto::SlotId::of::<0>(),
            dotaoss_proto::HeroId::SVEN,
        );
        world.settle();
        world.put_modifier(
            hero,
            Modifier::new(
                ModifierKind::RuneShield { left: 50 },
                Some(hero),
                None,
                Some(90),
            ),
        );
        assert_eq!(world.modifiers.extras.occupied_count(), 1);
        world.push_hit(None, hero, 100, dotaoss_proto::DamageKind::Pure, None);
        let _ = world.step();
        world.modifiers.assert_payload_accounting();
        assert_eq!(
            world.modifiers.extras.occupied_count(),
            0,
            "depleted barrier must release its ModifierExtra payload slot"
        );
    }

    #[test]
    fn opt_ticks_saturates_u32_max_and_compares_via_option_order() {
        assert_eq!(OptTicks::some(u32::MAX).get(), Some(u32::MAX - 1));
        assert!(OptTicks::some(u32::MAX).is_some());
        assert!(
            !(OptTicks::some(10).get() <= OptTicks::NONE.get()),
            "Option<u32> order treats None as less than Some, never >= Some"
        );
    }

    fn delta_carrying_samples() -> [ModifierKind; 3] {
        [
            ModifierKind::stat_mod(
                dotaoss_proto::EffectId::DEMON_ZEAL,
                StatDelta::ZERO,
                dotaoss_core::ModFlags::NONE,
            )
            .kind,
            ModifierKind::stacks_mod(
                dotaoss_proto::EffectId::FURY_SWIPES,
                dotaoss_core::Dispel::No,
                1,
                10,
                StatDelta::ZERO,
            )
            .kind,
            ModifierKind::periodic(
                dotaoss_proto::EffectId::DOOM,
                dotaoss_proto::Period::SECOND,
                10,
                dotaoss_proto::DamageKind::Magical,
                false,
                true,
                0,
                dotaoss_core::PeriodicStats::ZERO,
                dotaoss_core::ModFlags::NONE,
            )
            .kind,
        ]
    }

    fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
        if let Some(msg) = payload.downcast_ref::<&str>() {
            (*msg).to_owned()
        } else if let Some(msg) = payload.downcast_ref::<String>() {
            msg.clone()
        } else {
            String::new()
        }
    }

    #[test]
    fn ability_modifier_rejects_bare_delta_carrying_kinds_and_preserves_delta_modifier() {
        for kind in delta_carrying_samples() {
            let err = std::panic::catch_unwind(|| {
                let _ = AbilityModifier::input(kind, None, AbilityId::DEMON_ZEAL, Some(15));
            })
            .expect_err("bare delta-carrying ModifierKind must panic in AbilityModifier::input");
            let msg = panic_message(err);
            assert!(
                msg.contains("bare delta-carrying ModifierKind") && msg.contains("AbilityModifier"),
                "unexpected panic message: {msg}"
            );
        }

        let non_delta =
            AbilityModifier::input(ModifierKind::Stunned, None, AbilityId::STORM_BOLT, Some(30));
        assert_eq!(non_delta.modifier.kind, ModifierKind::Stunned);
        assert_eq!(non_delta.delta, None);

        let state = AbilityModifier::input(
            ModifierKind::state(
                dotaoss_proto::EffectId::SILENCED,
                dotaoss_core::ModFlags::SILENCED,
            ),
            None,
            AbilityId::GLOBAL_SILENCE,
            Some(30),
        );
        assert_eq!(state.delta, None);

        let mut delta = StatDelta::ZERO;
        delta.move_speed = 60;
        let zeal = ModifierKind::stat_mod(
            dotaoss_proto::EffectId::DEMON_ZEAL,
            delta,
            dotaoss_core::ModFlags::NONE,
        );
        let with_delta = AbilityModifier::input(zeal, None, AbilityId::DEMON_ZEAL, Some(15));
        assert_eq!(with_delta.delta.map(|d| d.move_speed), Some(60));
    }

    #[test]
    fn modifier_new_rejects_bare_delta_carrying_kinds_and_from_delta_accepts_explicit() {
        for kind in delta_carrying_samples() {
            let err = std::panic::catch_unwind(|| {
                let _ = Modifier::new(kind, None, None, Some(15));
            })
            .expect_err("bare delta-carrying ModifierKind must panic in Modifier::new");
            let msg = panic_message(err);
            assert!(
                msg.contains("bare delta-carrying ModifierKind") && msg.contains("Modifier::new"),
                "unexpected panic message: {msg}"
            );

            let explicit =
                Modifier::from_delta(DeltaModifier::without_delta(kind), None, None, Some(15));
            assert_eq!(explicit.modifier.kind, kind);
            assert_eq!(explicit.delta, None);
        }

        let stun = Modifier::new(ModifierKind::Stunned, None, None, Some(30));
        assert_eq!(stun.kind, ModifierKind::Stunned);
    }

    #[test]
    fn from_modifier_and_with_extra_reject_held_modifier_with_live_payload_handle() {
        let mut world = crate::game::World::new(&crate::KITS);
        let bearer = world.spawn();
        world.modifiers.insert(bearer, Modifiers::default());
        let mut delta = StatDelta::ZERO;
        delta.move_speed = 60;
        world.modifiers.put_raw(
            bearer,
            Modifier::from_delta(
                ModifierKind::stat_mod(
                    dotaoss_proto::EffectId::DEMON_ZEAL,
                    delta,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(bearer),
                None,
                Some(30),
            ),
        );
        let held = *world
            .modifiers
            .get(bearer)
            .expect("bearer row")
            .active()
            .next()
            .expect("held modifier");
        assert!(held.extra.is_some());

        let from_err = std::panic::catch_unwind(|| {
            assert!(ModifierWithExtra::from(held).modifier.extra.is_none());
        })
        .expect_err("From<Modifier> must reject a held Modifier with a live payload handle");
        let from_msg = panic_message(from_err);
        assert!(
            from_msg.contains("From<Modifier>") && from_msg.contains("ModifierTable::input_from"),
            "unexpected panic message: {from_msg}"
        );

        let extra_err = std::panic::catch_unwind(|| {
            assert!(
                held.with_extra(ModifierExtra::default())
                    .modifier
                    .extra
                    .is_none()
            );
        })
        .expect_err("Modifier::with_extra must reject a held Modifier with a live payload handle");
        let extra_msg = panic_message(extra_err);
        assert!(
            extra_msg.contains("Modifier::with_extra")
                && extra_msg.contains("ModifierTable::input_from"),
            "unexpected panic message: {extra_msg}"
        );

        let copied = world.modifiers.input_from(held);
        assert!(copied.modifier.extra.is_none());
        assert_eq!(copied.delta, Some(delta));

        let fresh = Modifier::new(ModifierKind::Stunned, None, None, Some(10));
        assert!(ModifierWithExtra::from(fresh).modifier.extra.is_none());
        assert!(
            fresh
                .with_extra(ModifierExtra::default())
                .modifier
                .extra
                .is_none()
        );
    }

    #[test]
    fn demon_zeal_carries_full_delta_and_keeps_payload_slabs_balanced() {
        let mut fx = crate::game::tests::support::HeroTestFixture::new(
            dotaoss_proto::HeroId::TERRORBLADE,
            2000,
        );
        let world = &mut fx.world;
        let tb = fx.hero;
        crate::game::tests::support::grant_shard(world, tb);
        assert!(world.has_shard(tb));

        assert!(
            world
                .cast_conjure_image(crate::game::CastCx::at_level(
                    tb,
                    AbilityId::CONJURE_IMAGE,
                    3,
                    dotaoss_proto::Target::None
                ))
                .is_some()
        );
        world.settle();
        let owned_illusions = |w: &crate::game::World| -> Vec<Entity> {
            w.entities
                .iter()
                .filter(|&e| w.alive(e) && w.illusion.get(e).is_some_and(|ill| ill.owner() == tb))
                .collect()
        };
        let ill1 = owned_illusions(world)[0];
        let base_stats = crate::game::tests::support::stats_of(world, ill1);

        assert!(
            world
                .cast_demon_zeal(crate::game::CastCx::at_level(
                    tb,
                    AbilityId::DEMON_ZEAL,
                    0,
                    dotaoss_proto::Target::None
                ))
                .is_some()
        );
        let zeal_on = |w: &crate::game::World, unit: Entity| -> Option<Modifier> {
            w.modifiers
                .get(unit)?
                .active()
                .find(|h| h.kind.effect_id() == dotaoss_proto::EffectId::DEMON_ZEAL)
                .copied()
        };
        let tb_zeal = zeal_on(world, tb).expect("Terrorblade has Demon Zeal");
        let ill1_zeal = zeal_on(world, ill1).expect("Conjure Image illusion has Demon Zeal");
        let tb_delta = world.modifiers.delta(&tb_zeal);
        let ill1_delta = world.modifiers.delta(&ill1_zeal);
        assert_eq!(ill1_delta, tb_delta, "illusion must inherit full StatDelta");
        assert_eq!(tb_delta.move_speed, 60);
        assert!(tb_delta.attack_speed > 0);
        assert!(tb_delta.hp_regen_hundredths > 0);

        let zeal_stats = crate::game::tests::support::stats_of(world, ill1);
        assert_eq!(
            zeal_stats.move_speed,
            base_stats.move_speed + Fixed::from_int(i32::from(tb_delta.move_speed))
        );
        assert_eq!(
            zeal_stats.attack_speed,
            base_stats.attack_speed + Fixed::from_int(i32::from(tb_delta.attack_speed))
        );
        assert!(zeal_stats.hp_regen > base_stats.hp_regen);

        // Distinct slab handles and fresh-construction flags/extra parity.
        let tb_extra_slot = tb_zeal.extra.expect("TB Demon Zeal extra slot");
        let ill1_extra_slot = ill1_zeal.extra.expect("ill1 Demon Zeal extra slot");
        assert_ne!(tb_extra_slot, ill1_extra_slot);
        let tb_extra = *world.modifiers.extra(&tb_zeal);
        let ill1_extra = *world.modifiers.extra(&ill1_zeal);
        assert_ne!(
            tb_extra.delta.expect("TB delta slot"),
            ill1_extra.delta.expect("ill1 delta slot")
        );
        let fresh = Modifier::from_delta(
            DeltaModifier {
                kind: tb_zeal.kind,
                delta: tb_delta,
            },
            Some(tb),
            Some(Inflictor::Ability(AbilityId::DEMON_ZEAL)),
            Some(15),
        )
        .modifier;
        assert_eq!(ill1_zeal.flags, fresh.flags);
        assert_eq!(ill1_zeal.damage_fraction, 0);
        assert_eq!(
            ModifierExtra {
                delta: None,
                ..ill1_extra
            },
            ModifierExtra::default(),
            "Demon Zeal extra must carry only its StatDelta handle"
        );

        // Second illusion whose modifier row is cloned while Demon Zeal is active.
        assert!(
            world
                .cast_conjure_image(crate::game::CastCx::at_level(
                    tb,
                    AbilityId::CONJURE_IMAGE,
                    3,
                    dotaoss_proto::Target::None
                ))
                .is_some()
        );
        let ill2 = owned_illusions(world)
            .into_iter()
            .find(|&e| e != ill1)
            .expect("second Conjure Image illusion");
        let cloned_row = world.modifiers.get(ill1).expect("ill1 row").clone();
        world.modifiers.insert(ill2, cloned_row);
        world.ensure_stats(ill2);
        world.modifiers.assert_payload_accounting();

        let ill2_zeal = zeal_on(world, ill2).expect("cloned-row illusion has Demon Zeal");
        assert_eq!(world.modifiers.delta(&ill2_zeal), tb_delta);
        let ill2_extra_slot = ill2_zeal.extra.expect("ill2 extra slot");
        assert_ne!(ill2_extra_slot, tb_extra_slot);
        assert_ne!(ill2_extra_slot, ill1_extra_slot);

        // Warm one tick so Terrorblade's innate Dark Unity aura is also live on both illusions,
        // then verify 150 per-tick Demon Zeal refreshes keep slab lengths and occupancy strictly bounded.
        let _ = world.step();
        let extras_len_before = world.modifiers.extras.slots.len();
        let extras_occ_before = world.modifiers.extras.occupied_count();
        let deltas_len_before = world.modifiers.deltas.slots.len();
        let deltas_occ_before = world.modifiers.deltas.occupied_count();
        for _ in 0..150 {
            let _ = world.step();
        }
        assert!(
            world.modifiers.extras.slots.len() <= extras_len_before + 1,
            "extras slab grew unboundedly across 150 refreshes: {} vs {}",
            world.modifiers.extras.slots.len(),
            extras_len_before
        );
        assert!(
            world.modifiers.deltas.slots.len() <= deltas_len_before + 1,
            "deltas slab grew unboundedly across 150 refreshes: {} vs {}",
            world.modifiers.deltas.slots.len(),
            deltas_len_before
        );
        assert_eq!(world.modifiers.extras.occupied_count(), extras_occ_before);
        assert_eq!(world.modifiers.deltas.occupied_count(), deltas_occ_before);
        assert_eq!(
            world
                .modifiers
                .delta(&zeal_on(world, ill1).expect("ill1 zeal")),
            tb_delta
        );
        assert_eq!(
            world
                .modifiers
                .delta(&zeal_on(world, ill2).expect("ill2 zeal")),
            tb_delta
        );

        // Killing one illusion releases its slots without disturbing Terrorblade or the surviving illusion.
        world.push_hit(None, ill1, 100_000, dotaoss_proto::DamageKind::Pure, None);
        let _ = world.step();
        assert!(!world.alive(ill1));
        assert_eq!(
            world.modifiers.delta(&zeal_on(world, tb).expect("tb zeal")),
            tb_delta
        );
        assert_eq!(
            world
                .modifiers
                .delta(&zeal_on(world, ill2).expect("ill2 zeal")),
            tb_delta
        );

        // Run past Demon Zeal expiry + linger and kill the surviving illusion; all slabs return to 0 occupied.
        let remaining_to_expire = zeal_on(world, tb)
            .and_then(|m| m.ticks_left.get())
            .unwrap_or(0)
            + dotaoss_core::rules::AURA_LINGER_TICKS
            + 2;
        for _ in 0..remaining_to_expire {
            let _ = world.step();
        }
        assert!(zeal_on(world, tb).is_none());
        assert!(zeal_on(world, ill2).is_none());
        world.push_hit(None, ill2, 100_000, dotaoss_proto::DamageKind::Pure, None);
        let _ = world.step();
        assert!(!world.alive(ill2));
        world.modifiers.assert_payload_accounting();
        assert_eq!(world.modifiers.extras.occupied_count(), 0);
        assert_eq!(world.modifiers.buffs.occupied_count(), 0);
        assert_eq!(world.modifiers.deltas.occupied_count(), 0);
    }
}
