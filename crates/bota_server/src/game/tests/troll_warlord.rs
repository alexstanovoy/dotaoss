//! Troll Warlord (`npc_dota_hero_troll_warlord`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team,
};

use crate::game::UnitOrder;

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const SWITCH_STANCE: u8 = 0;
const WHIRLING_AXES_RANGED: u8 = 1;
const TRANCE_BUTTON: u8 = 4;

fn troll_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::TROLL_WARLORD, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

fn world_digest(fx: &HeroTestFixture) -> u64 {
    fx.world.hash()
}

#[test]
fn troll_warlord_l1_stats_switch_stance_melee_bat_armor_and_ad_kit() {
    let mut fx = troll_fixture(250);
    let st_ranged = stats_of(&fx.world, fx.hero);
    // VPK 6989 + replay ground truth: 21 STR, 24 AGI, 13 INT, 290 MS, 500 range, 1.7s BAT.
    assert_eq!(st_ranged.move_speed, Fixed::from_int(290));
    assert_eq!(st_ranged.attack_range, Fixed::from_int(500));
    assert_eq!(st_ranged.attack_time, 1700);
    assert!(st_ranged.projectile_speed.is_some());

    // Switch Stance works even while silenced, switches to melee (150 range, 1.4s BAT, bonus armor).
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(
            ModifierKind::Control {
                control: bota_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(fx.foe),
            None,
            Some(60),
        ),
    );
    fx.world.refresh_stats();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SWITCH_STANCE), Target::None)
    );
    let st_melee = stats_of(&fx.world, fx.hero);
    assert!(st_melee.projectile_speed.is_none());
    assert_eq!(st_melee.attack_range, Fixed::from_int(150));
    assert_eq!(st_melee.attack_time, 1400);
    assert_eq!(
        st_melee.armor, st_ranged.armor,
        "24 bonus attack speed grants no armor"
    );

    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(
            ModifierKind::RuneInvisibility,
            Some(fx.hero),
            None,
            Some(60),
        ),
    );
    fx.cast(0, SWITCH_STANCE, Target::None);
    assert!(stats_of(&fx.world, fx.hero).projectile_speed.is_some());
    assert!(fx.world.wears(fx.hero, ModifierKind::RuneInvisibility));

    let pool = bota_core::draftable_kit(HeroId::TROLL_WARLORD).expect("troll ad pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::WHIRLING_AXES_RANGED,
            AbilityId::FERVOR,
            AbilityId::BERSERKERS_RAGE,
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::BATTLE_TRANCE);
    assert_eq!(
        bota_core::draft_bundle(AbilityId::WHIRLING_AXES_RANGED),
        &[AbilityId::WHIRLING_AXES_MELEE]
    );
}

#[test]
fn berserkers_rage_melee_ms_ensnare_ranged_maim_and_break() {
    let mut fx = troll_fixture(150);
    fx.set_level_and_skills(fx.hero, 15, [1, 0, 0, 0, 4, 0]);

    let ms_ranged = stats_of(&fx.world, fx.hero).move_speed;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SWITCH_STANCE), Target::None)
    );
    let ms_melee = stats_of(&fx.world, fx.hero).move_speed;
    assert_eq!(ms_melee, ms_ranged + Fixed::from_int(30));

    fx.world.learn_talent(fx.hero, TalentSlot(0));
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        ms_ranged + Fixed::from_int(50)
    );

    // Melee attacks proc Ensnare root (pierces BKB!).
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    for _ in 0..40 {
        fx.world.on_attack_landed_troll_warlord(fx.hero, fx.foe);
        if fx.has_effect(fx.foe, EffectId::BERSERKERS_RAGE_ENSNARE) {
            break;
        }
    }
    assert!(fx.has_effect(fx.foe, EffectId::BERSERKERS_RAGE_ENSNARE));
    assert!(
        fx.world.rooted(fx.foe),
        "Berserker's Rage Ensnare must pierce BKB"
    );

    // Switch to ranged: attacks proc Maim slow + damage.
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SWITCH_STANCE), Target::None)
    );
    let hp_before = fx.hp(fx.foe);
    for _ in 0..40 {
        fx.world.on_attack_landed_troll_warlord(fx.hero, fx.foe);
        if fx.has_effect(fx.foe, EffectId::BERSERKERS_RAGE_MAIM) {
            break;
        }
    }
    fx.step(1);
    assert!(fx.has_effect(fx.foe, EffectId::BERSERKERS_RAGE_MAIM));
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Ranged Maim must deal bonus physical damage"
    );

    // Break disables melee MS bonus.
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SWITCH_STANCE), Target::None)
    );
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(60)),
    );
    fx.world.refresh_stats();
    assert_eq!(stats_of(&fx.world, fx.hero).move_speed, ms_ranged);
}

#[test]
fn whirling_axes_ranged_and_melee_damage_slow_blind_and_scepter_dispels() {
    let mut fx = troll_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [1, 4, 4, 0, 0, 0]);
    fx.world.sync_shard_abilities();
    fx.world.refresh_stats();

    assert_eq!(
        fx.world
            .ability_mana_cost(fx.hero, AbilityId::WHIRLING_AXES_RANGED, 4),
        50
    );
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::WHIRLING_AXES_RANGED, 4),
        270
    );
    grant_scepter(&mut fx.world, fx.hero);
    assert_eq!(
        fx.world
            .ability_mana_cost(fx.hero, AbilityId::WHIRLING_AXES_RANGED, 4),
        20
    );
    assert_eq!(
        fx.world
            .ability_mana_cost(fx.hero, AbilityId::WHIRLING_AXES_MELEE, 4),
        25
    );
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, AbilityId::WHIRLING_AXES_RANGED, 4),
        120
    );

    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::BATTLE_TRANCE_ALLY,
                dispel: bota_core::Dispel::Basic,
                delta: bota_core::StatDelta {
                    attack_speed: 50,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
                stackable: false,
            },
            Some(fx.foe),
            None,
            Some(180),
        ),
    );
    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, WHIRLING_AXES_RANGED, Target::Pos(foe_pos));
    fx.step(18);
    assert!(fx.hp(fx.foe) < hp_before);
    assert!(fx.has_effect(fx.foe, EffectId::WHIRLING_AXES_SLOW));
    assert!(
        !fx.has_effect(fx.foe, EffectId::BATTLE_TRANCE_ALLY),
        "Scepter Whirling Axes (Ranged) must basic-dispel enemies"
    );

    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::PRIMAL_SPRING_SLOW,
                dispel: bota_core::Dispel::Basic,
                delta: bota_core::StatDelta {
                    move_speed_pct: -40,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
                stackable: false,
            },
            Some(fx.foe),
            None,
            Some(120),
        ),
    );
    fx.cast(0, SWITCH_STANCE, Target::None);
    fx.cast(0, WHIRLING_AXES_RANGED, Target::None);
    fx.step(22);
    assert!(
        !fx.has_effect(fx.hero, EffectId::PRIMAL_SPRING_SLOW),
        "Scepter Whirling Axes (Melee) must basic-dispel caster"
    );
    assert!(fx.has_effect(fx.foe, EffectId::WHIRLING_AXES_BLIND));
    assert!(
        stats_of(&fx.world, fx.foe).blind >= bota_core::Odds::percent(60),
        "Whirling Axes (Melee) must apply 60% blind"
    );
}

#[test]
fn axes_hit_bkb_once_and_only_talented_debuffs_apply_neither_hits_roshan() {
    for melee in [false, true] {
        for talented in [false, true] {
            let mut fx = troll_fixture(75);
            fx.set_level_and_skills(fx.hero, 25, [1, 4, 4, 0, 0, 0]);
            assert!(!talented || fx.world.learn_talent(fx.hero, TalentSlot(7)));
            let origin = fx.pos(fx.hero);
            let roshan = fx.world.spawn_unit(
                &bota_core::ROSHAN,
                Team::Neutral,
                origin + bota_proto::Vec2::from_ints(80, 0),
            );
            for unit in [fx.hero, fx.foe, roshan] {
                fx.world.set_order(unit, UnitOrder::Stand);
                fx.world.put_modifier(
                    unit,
                    crate::game::Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
                );
            }
            fx.world.settle();
            give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
            fx.use_item(1, 0, Target::None);
            assert!(fx.world.is_debuff_immune(fx.foe));
            let speed = stats_of(&fx.world, fx.foe).move_speed;
            let aim = if melee {
                fx.cast(0, SWITCH_STANCE, Target::None);
                Target::None
            } else {
                Target::Pos(fx.pos(fx.foe))
            };
            let roshan_hp = fx.hp(roshan);
            let foe_hp = fx.hp(fx.foe);
            fx.cast(0, WHIRLING_AXES_RANGED, aim);
            fx.step(24);
            assert!(fx.hp(fx.foe) < foe_hp, "melee={melee}, talented={talented}");
            assert!(fx.hp(fx.foe) > foe_hp - Fixed::from_int(300));
            assert_eq!(fx.hp(roshan), roshan_hp);
            let (effect, active) = if melee {
                (
                    EffectId::WHIRLING_AXES_BLIND,
                    stats_of(&fx.world, fx.foe).blind != bota_core::Odds::NEVER,
                )
            } else {
                (
                    EffectId::WHIRLING_AXES_SLOW,
                    stats_of(&fx.world, fx.foe).move_speed < speed,
                )
            };
            assert!(!fx.has_effect(roshan, effect));
            assert!(fx.has_effect(fx.foe, effect));
            assert_eq!(active, talented, "melee={melee}");
        }
    }
}

#[test]
fn fervor_stacking_target_switch_reset_l15_talent_and_shard_extra_attack() {
    let mut fx = troll_fixture(200);
    fx.set_level_and_skills(fx.hero, 18, [1, 0, 0, 4, 0, 0]);

    let base_as = stats_of(&fx.world, fx.hero).attack_speed;
    for _ in 0..12 {
        fx.world.on_attack_landed_troll_warlord(fx.hero, fx.foe);
    }
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        base_as + Fixed::from_int(300)
    );

    fx.world.learn_talent(fx.hero, TalentSlot(3));
    fx.world.on_attack_landed_troll_warlord(fx.hero, fx.foe);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        base_as + Fixed::from_int(340)
    );

    let other_foe = fx.spawn_seated(2, Team::Dire, HeroId::AXE, (420, 0));
    fx.world.on_attack_landed_troll_warlord(fx.hero, other_foe);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        base_as + Fixed::from_int(34)
    );

    fx.cast(0, SWITCH_STANCE, Target::None);
    grant_shard(&mut fx.world, fx.hero);
    let hp_other_before = fx.hp(other_foe);
    for _ in 0..30 {
        fx.world.on_attack_landed_troll_warlord(fx.hero, fx.foe);
    }
    assert!(fx.world.entities.iter().any(|entity| {
        fx.world
            .projectile
            .get(entity)
            .is_some_and(|shot| shot.target == other_foe)
    }));
    fx.step(18);
    assert!(
        fx.hp(other_foe) < hp_other_before,
        "Fervor Shard must proc extra attacks against nearby enemies"
    );
}

#[test]
fn battle_trance_immortal_floor_lifesteal_forced_attack_l20_ally_l25_stun_and_reset_determinism() {
    let run = || {
        let mut fx = troll_fixture(250);
        fx.set_level_and_skills(fx.hero, 25, [1, 0, 0, 0, 0, 3]);
        fx.world.learn_talent(fx.hero, TalentSlot(5));
        fx.world.learn_talent(fx.hero, TalentSlot(6));
        fx.world.refresh_stats();

        let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 100));
        let ally_as_before = stats_of(&fx.world, ally).attack_speed;

        fx.world.put_modifier(
            fx.hero,
            crate::game::Modifier::new(ModifierKind::Stunned, Some(fx.foe), None, Some(120)),
        );
        fx.world.refresh_stats();
        assert!(fx.world.held(fx.hero));

        fx.cast(0, TRANCE_BUTTON, Target::None);
        assert!(fx.has_effect(fx.hero, EffectId::BATTLE_TRANCE));
        assert!(
            !fx.world.held(fx.hero),
            "L25 Battle Trance must strong-dispel stun"
        );
        assert_eq!(
            stats_of(&fx.world, fx.hero).lifesteal_pct,
            80,
            "Battle Trance L3 grants 80% lifesteal"
        );
        assert_eq!(
            stats_of(&fx.world, ally).attack_speed,
            ally_as_before + Fixed::from_int(200),
            "L20 Battle Trance must share +200 AS with allied heroes"
        );

        fx.world.push_spell_hit(
            Some(fx.foe),
            AbilityId::BOUNDLESS_STRIKE,
            fx.hero,
            99_999,
            bota_proto::DamageKind::Pure,
            rules::NOMINAL_BP,
        );
        fx.step(1);
        assert!(fx.world.alive(fx.hero), "Battle Trance must prevent death");
        assert_eq!(
            fx.hp(fx.hero),
            Fixed::from_int(1),
            "Battle Trance HP floor must be 1"
        );

        assert!(matches!(
            fx.world.orders.get(fx.hero).map(|o| o.current),
            Some(UnitOrder::Attack { target, .. }) if target == fx.foe
        ));

        fx.world.cheats = true;
        fx.order(
            0,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        assert!(!fx.has_effect(fx.hero, EffectId::BATTLE_TRANCE));
        assert!(fx.world.troll_warlord.fervor_targets.is_empty());
        assert!(fx.world.troll_warlord.trance_units.is_empty());
        assert!(!fx.has_effect(ally, EffectId::BATTLE_TRANCE_ALLY));
        world_digest(&fx)
    };
    assert_eq!(
        run(),
        run(),
        "Troll Warlord simulation must be deterministic"
    );
}

#[test]
fn battle_trance_locks_orders_and_reveals_target_while_ignoring_slows() {
    let mut fx = troll_fixture(270);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 6, [1, 1, 1, 0, 0, 1]);
    fx.world.settle();
    fx.cast(0, TRANCE_BUTTON, Target::None);
    fx.step(2);
    let valid = |world: &crate::game::World, order| world.validate_order(SlotId(0), None, &order);
    let aim = Target::Pos(fx.mid + bota_proto::Vec2::from_ints(-400, 0));
    assert_eq!(
        valid(&fx.world, Order::Move { target: aim }),
        Err(bota_proto::RejectReason::Disabled)
    );
    assert_eq!(
        valid(
            &fx.world,
            Order::Attack {
                target: Target::None
            }
        ),
        Err(bota_proto::RejectReason::Disabled)
    );
    assert_eq!(
        valid(
            &fx.world,
            Order::Cast {
                slot: AbilitySlot(SWITCH_STANCE),
                target: Target::None
            }
        ),
        Ok(())
    );
    give_item(&mut fx.world, fx.hero, SlotId(0), bkb_id());
    assert_eq!(
        valid(
            &fx.world,
            Order::Use {
                slot: bota_proto::ItemSlot(0),
                target: Target::None
            }
        ),
        Ok(())
    );
    let before = stats_of(&fx.world, fx.hero).move_speed;
    assert_eq!(before, Fixed::from_int(377));
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(
            ModifierKind::Slowed { pct: 80 },
            Some(fx.foe),
            None,
            Some(80),
        ),
    );
    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(ModifierKind::RuneInvisibility, Some(fx.foe), None, Some(80)),
    );
    fx.world.settle();
    assert_eq!(stats_of(&fx.world, fx.hero).move_speed, before);
    assert!(fx.world.shows(Team::Radiant, fx.foe));
    assert!(fx.world.trance_reveals(Team::Radiant, fx.foe));
}

#[test]
fn allied_battle_trance_survives_enemy_dispel() {
    let mut f = troll_fixture(450);
    f.set_level_and_skills(f.hero, 20, [1, 0, 0, 0, 0, 3]);
    f.world.learn_talent(f.hero, TalentSlot(5));
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 100));
    f.cast(0, TRANCE_BUTTON, Target::None);
    assert!(f.has_effect(ally, EffectId::BATTLE_TRANCE_ALLY));
    f.world.dispel(
        ally,
        crate::game::Dispel::Buffs,
        crate::game::DispelPower::Strong,
    );
    assert!(f.has_effect(ally, EffectId::BATTLE_TRANCE_ALLY));
}

#[test]
fn fervor_stacks_on_attacks_that_land_on_a_building() {
    let mut fx = troll_fixture(1500);
    fx.set_level_and_skills(fx.hero, 18, [1, 0, 0, 4, 0, 0]);
    let tower = fx.world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        fx.mid + bota_proto::Vec2::from_ints(150, 0),
    );
    fx.world.refresh_stats();
    for _ in 0..3 {
        fx.world
            .perform_instant_attack(crate::game::InstantAttackSpec {
                can_miss: false,
                ..crate::game::InstantAttackSpec::with_procs(fx.hero, tower)
            });
        fx.step(1);
    }
    let stacks = fx
        .world
        .modifiers
        .get(fx.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                bota_core::ModifierKind::Stacks {
                    effect: EffectId::FERVOR_STACKS,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks, 3,
        "each attack landing on a tower adds a Fervor stack"
    );
}
