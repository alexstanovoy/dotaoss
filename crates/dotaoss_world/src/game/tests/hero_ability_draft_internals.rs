//! Internal white-box Ability Draft tests for hero kits.

/// Internal Ability Draft unit test for Dragon Knight (`KEPT_INTERNAL`).
/// All behavioral Dragon Knight tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/dragon_knight.rs`.
mod dragon_knight {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Target};

    use super::super::support::{HeroTestFixture, grant_shard};
    use crate::game::CastCx;
    use crate::game::wire_id;

    #[test]
    fn dragon_knight_abilities_work_on_non_dk_body_in_ability_draft() {
        let mut f = HeroTestFixture::new(HeroId::LION, 300);
        f.world.drafted_kits.enabled = true;
        if let Some(book) = f.world.abilities.get_mut(f.hero) {
            book.slots[0] = crate::game::AbilityState {
                id: Ab::BREATHE_FIRE,
                level: 4,
                cooldown: 0,
                auto_cast: false,
            };
            book.slots[1] = crate::game::AbilityState {
                id: Ab::DRAGON_TAIL,
                level: 4,
                cooldown: 0,
                auto_cast: false,
            };
            book.slots[2] = crate::game::AbilityState {
                id: Ab::WYRMS_WRATH,
                level: 4,
                cooldown: 0,
                auto_cast: false,
            };
            book.slots[3] = crate::game::AbilityState {
                id: Ab::ELDER_DRAGON_FORM,
                level: 3,
                cooldown: 0,
                auto_cast: false,
            };
        }
        f.world.refresh_stats();
        assert_eq!(f.world.aoe_bonus_of(f.hero), 100);

        // Granting Shard to a non-DK hero who drafted Elder Dragon Form grants Fireball.
        grant_shard(&mut f.world, f.hero);
        assert_eq!(f.world.carried_level(f.hero, Ab::FIREBALL), 1);

        // Elder Dragon Form and ranged Dragon Tail work on Lion's body.
        assert!(
            f.world
                .cast_elder_dragon_form(CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::ELDER_DRAGON_FORM,
                    2,
                    Target::None
                ))
                .is_some()
        );
        assert!(f.has_effect(f.hero, Ef::ELDER_DRAGON_FORM));
        assert_eq!(
            f.world
                .ability_cast_range(f.hero, Ab::DRAGON_TAIL, 4, false),
            500
        );
        assert_eq!(
            f.world
                .ability_cast_range(f.hero, Ab::BREATHE_FIRE, 4, false),
            1350
        );
        let hp_before = f.hp(f.foe);
        assert!(
            f.world
                .cast_dragon_tail(CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::DRAGON_TAIL,
                    3,
                    Target::Unit(wire_id(f.foe))
                ))
                .is_some()
        );
        f.step(15);
        assert!(f.hp(f.foe) < hp_before);
        assert!(f.world.held(f.foe));
    }
}

/// Internal Ability Draft bash-exclusion unit test for Faceless Void (`KEPT_INTERNAL`).
/// All behavioral Faceless Void tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/faceless_void.rs`.
mod faceless_void {
    use dotaoss_proto::{AbilityId as Ab, HeroId, SlotId};

    use super::super::support::HeroTestFixture;
    use crate::game::World;

    fn set_fv_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
        let skills: Vec<u8> = f
            .world
            .abilities
            .get(f.hero)
            .map(|book| {
                book.slots
                    .iter()
                    .map(|slot| match slot.id {
                        Ab::TIME_WALK => q,
                        Ab::TIME_DILATION => w,
                        Ab::TIME_LOCK => e,
                        Ab::CHRONOSPHERE => r_lvl,
                        _ => slot.level,
                    })
                    .collect()
            })
            .unwrap_or_default();
        f.set_level_and_skills(f.hero, hero_level, &skills);
    }

    #[test]
    fn time_lock_excludes_item_bash_in_normal_mode_and_allows_it_in_ability_draft() {
        let mut f = HeroTestFixture::new(HeroId::FACELESS_VOID, 300);
        set_fv_skills(&mut f, 15, 0, 0, 4, 0);
        super::super::support::give_item(
            &mut f.world,
            f.hero,
            SlotId::of::<0>(),
            dotaoss_proto::ItemId::SKULL_BASHER,
        );
        let attack =
            crate::game::InstantAttackSpec::with_procs(f.hero, f.foe, dotaoss_core::Credit::Attack);
        let bash_procs = |world: &mut World| {
            (0..20)
                .filter(|_| {
                    world.perform_instant_attack(attack);
                    world.hits.pop_back().unwrap().proc.is_some()
                })
                .count()
        };
        assert_eq!(bash_procs(&mut f.world), 0);
        f.world.drafted_kits.enabled = true;
        assert!(bash_procs(&mut f.world) > 0);
    }
}

/// Internal Ability Draft multishot unit test for Gyrocopter (`KEPT_INTERNAL`).
/// All behavioral Gyrocopter tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/gyrocopter.rs`.
mod gyrocopter {
    use dotaoss_proto::{AbilityId, HeroId, Order, Target, Team};

    use super::super::support::HeroTestFixture;
    use crate::game::wire_id;

    #[test]
    fn melee_hero_with_drafted_multishot_abilities_fires_secondary_targets() {
        for ability in [
            AbilityId::FLAK_CANNON,
            AbilityId::SPLIT_SHOT,
            AbilityId::LIL_SHREDDER,
        ] {
            let mut fx = HeroTestFixture::new(HeroId::SVEN, 140);
            fx.world.drafted_kits.enabled = true;
            let extra = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (360, 0));
            let slot_idx = {
                let book = fx.world.abilities.get_mut(fx.hero).expect("book");
                let idx = book.slots.len();
                book.slots.push(crate::game::AbilityState {
                    id: ability,
                    level: 4,
                    cooldown: 0,
                    auto_cast: false,
                });
                idx
            };
            assert!(fx.world.begin_ability(
                fx.hero,
                crate::game::BookSlot::new(slot_idx as u8),
                Target::None
            ));
            if ability == AbilityId::LIL_SHREDDER {
                fx.world.snapfire.shredders[0].extra_targets = 2;
            }
            fx.world.refresh_stats();
            let extra_hp = fx.hp(extra);
            fx.order(
                0,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(wire_id(fx.foe)),
                },
            );
            fx.step(35);
            assert!(
                fx.hp(extra) < extra_hp,
                "melee hero carrying {ability:?} must damage secondary enemy"
            );
        }
    }
}

/// Internal Ability Draft innate-decoupling unit test for Huskar (`KEPT_INTERNAL`).
/// All behavioral Huskar tests live in `crates/dotaoss_scenarios/tests/heroes_d_k/huskar.rs`.
mod huskar {
    use dotaoss_proto::{AbilityId, Fixed, HeroId};

    use super::super::support::{HeroTestFixture, stats_of};

    #[test]
    fn huskar_blood_magic_ad_decoupling() {
        let mut ad = HeroTestFixture::new(HeroId::DARK_SEER, 500);
        assert!(stats_of(&ad.world, ad.hero).max_mana > Fixed::ZERO);
        ad.world
            .abilities
            .get_mut(ad.hero)
            .unwrap()
            .slots
            .push(crate::game::AbilityState {
                id: AbilityId::BLOOD_MAGIC,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        ad.world.refresh_stats();
        assert_eq!(
            stats_of(&ad.world, ad.hero).max_mana,
            Fixed::ZERO,
            "Blood Magic must key on AbilityId::BLOOD_MAGIC, not HeroId::HUSKAR"
        );
    }
}

/// Internal draft-budget and rocket capacity invariant tests for Clockwerk.
/// Behavioral hero tests live in `crates/dotaoss_scenarios/tests/heroes_o_s/rattletrap.rs`.
mod rattletrap {
    use crate::kits::RattletrapKit as _;
    use dotaoss_proto::{AbilityId as Ab, DraftedKit, HeroId, Pick, SlotId, Target, Team};

    use super::super::support::{HeroTestFixture, grant_scepter};
    use crate::game::{DraftKitError, MAX_ROCKET_FLARES};

    #[test]
    fn draft_grants_cannot_reserve_more_than_eight_cast_buttons() {
        let slot = SlotId::of::<0>();
        let picks = [Pick {
            slot,
            team: Team::Radiant,
            hero: HeroId::SVEN,
        }];
        for ult in [Ab::HOOKSHOT, Ab::SKELETON_WALK] {
            let kit =
                DraftedKit::from_picks(slot, [Ab::RAZE_NEAR, Ab::FROSTBITE, Ab::DEATH_PULSE], ult);
            assert_eq!(
                crate::game::validate_drafted_kits(&picks, &[kit]),
                Err(DraftKitError::AbilitySlotBudget { slot, count: 10 })
            );
        }
    }

    #[test]
    fn rocket_flare_requires_room_for_the_whole_overclocked_volley() {
        let mut f = HeroTestFixture::new(HeroId::RATTLETRAP, 400);
        f.world.wtf = true;
        grant_scepter(&mut f.world, f.hero);
        let target = Target::Pos(f.pos(f.foe));
        for _ in 0..MAX_ROCKET_FLARES - 2 {
            assert!(
                f.world
                    .cast_rocket_flare(crate::game::CastCx::at_level(
                        f.hero,
                        dotaoss_proto::AbilityId::ROCKET_FLARE,
                        0,
                        target
                    ))
                    .is_some()
            );
        }

        assert!(
            f.world
                .cast_overclocking(crate::game::CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::OVERCLOCKING,
                    0,
                    Target::None
                ))
                .is_some()
        );
        assert!(
            f.world
                .cast_rocket_flare(crate::game::CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::ROCKET_FLARE,
                    0,
                    target
                ))
                .is_none()
        );
        assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES - 2);

        let rocket = f
            .world
            .ground_wave
            .iter()
            .find(|(_, wave)| wave.payload.ability() == Ab::ROCKET_FLARE)
            .expect("an in-flight rocket")
            .0;
        assert!(f.world.despawn(rocket));
        assert!(
            f.world
                .cast_rocket_flare(crate::game::CastCx::at_level(
                    f.hero,
                    dotaoss_proto::AbilityId::ROCKET_FLARE,
                    0,
                    target
                ))
                .is_some()
        );
        assert_eq!(f.world.rocket_count(), MAX_ROCKET_FLARES);
    }
}
