//! Tinker (`npc_dota_hero_tinker`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{Entity, MAX_MARCH_BOTS_PER_OWNER, World, wire_id};

use super::hero_harness::{
    HeroTestFixture, full_mana, give_item_slot, grant_scepter, grant_shard, push_attack_hit,
    spawn_creep, stats_of,
};

const LASER: u8 = 0;
const MARCH: u8 = 1;
const DEPLOY_TURRETS: u8 = 2;
const WARP_GRENADE: u8 = 3;
const REARM: u8 = 5;

fn tinker_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::TINKER, enemy_offset)
}

fn learn_talent_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn item_by_key(key: &str) -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == key)
        .unwrap_or_else(|| panic!("missing item {key}"))
        .id
}

#[test]
fn tinker_l1_stats_eureka_item_cdr_break_and_l10_mana_reduction() {
    let mut fx = tinker_fixture(250);
    let st = stats_of(&fx.world, fx.hero);
    // Replay ground truth: 600 HP, 435 MP, 305 MS, 500 range.
    assert_eq!(st.max_hp, Fixed::from_int(600));
    assert_eq!(st.max_mana, Fixed::from_int(435));
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(500));

    // Eureka! at 30 Int -> 10% item CDR (does NOT affect abilities).
    assert_eq!(fx.world.eureka_item_cdr_pct(fx.hero), 10);
    let blink = item_by_key("item_blink");
    let cd_normal = fx.world.item_cooldown(fx.hero, blink);
    let base_cd = bota_core::item_def(blink).unwrap().cooldown;
    assert_eq!(cd_normal, base_cd * 90 / 100);

    // Break disables Eureka! item CDR.
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    fx.world.refresh_stats();
    assert_eq!(fx.world.eureka_item_cdr_pct(fx.hero), 0);
    assert_eq!(fx.world.item_cooldown(fx.hero, blink), base_cd);

    // L10L special_bonus_mana_reduction_10 reduces mana cost rate by 10%.
    fx.set_level_and_skills(fx.hero, 10, [1, 0, 0, 0, 0, 0, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 0);
    let cost_laser = fx.world.ability_mana_cost(fx.hero, AbilityId::LASER, 1);
    assert_eq!(cost_laser, bota_core::cost_after(95, 9000));

    let anti_mage = fx.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (150, 0));
    fx.set_level_and_skills(anti_mage, 10, [4, 4, 0, 0]);
    let stats = stats_of(&fx.world, fx.hero);
    let expected = Fixed::from_int(40)
        + Fixed {
            raw: (i64::from(stats.max_mana.raw) * 45 / 1000) as i32,
        };
    let before = fx.world.mana.get(fx.hero).unwrap().mana;
    push_attack_hit(&mut fx.world, anti_mage, fx.hero, 10);
    let after = fx.world.mana.get(fx.hero).unwrap().mana;
    assert_eq!(
        (before - after).raw,
        (i64::from(expected.raw) * 90 / 100) as i32
    );

    let cooldown = fx.world.item_cooldown(fx.hero, ItemId::LINKENS_SPHERE);
    let sphere = give_item_slot(&mut fx.world, fx.hero, ItemId::LINKENS_SPHERE);
    assert!(fx.world.absorb_linkens(fx.hero, Team::Dire));
    assert_eq!(
        fx.world.inventory.get(fx.hero).unwrap().slots[sphere]
            .as_ref()
            .unwrap()
            .cooldown,
        cooldown
    );
}

#[test]
fn tinker_laser_pure_damage_blind_scepter_shrink_ray_l25_aoe_and_linkens() {
    let mut fx = tinker_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 0, 1]);
    fx.set_level_and_skills(fx.foe, 18, [0, 0, 0, 0]);
    learn_talent_slot(&mut fx.world, fx.hero, 2); // L15L: +50 Laser Damage
    learn_talent_slot(&mut fx.world, fx.hero, 7); // L25R: 300 AoE Laser
    grant_scepter(&mut fx.world, fx.hero);

    let max_hp_before = stats_of(&fx.world, fx.foe).max_hp;
    let hp_before = fx.hp(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(LASER), Target::Unit(wire_id(fx.foe)),)
    );
    let events = fx.world.advance_trusted(&[]);
    let first_loss = hp_before - fx.hp(fx.foe);
    // `laser_damage` 300 + 50 (special_bonus_unique_tinker) Pure, and Scepter's
    // `scepter_reduction_pct` 9 of the health off the maximum.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            fx.hero,
            fx.foe,
            Some(Inflictor::Ability(AbilityId::LASER))
        ),
        Some(350)
    );
    // 154.8 has no exact Q16.16 form: one raw unit of rounding either way.
    let expected = Fixed::from_int(350) + hp_before.mul_ratio(9, 100);
    assert!(
        (first_loss - expected).raw.abs() <= 1,
        "{first_loss} of {expected}"
    );
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_LASER_BLIND));
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_SHRINK_RAY));
    assert!(
        stats_of(&fx.world, fx.foe).max_hp < max_hp_before,
        "Scepter Shrink Ray must reduce target max HP"
    );

    assert_eq!(
        stats_of(&fx.world, fx.foe).max_hp.to_int(),
        max_hp_before.to_int() * 91 / 100
    );
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(LASER)].cooldown = 0;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(LASER), Target::Unit(wire_id(fx.foe)))
    );
    fx.step(1);
    assert_eq!(
        stats_of(&fx.world, fx.foe).max_hp.to_int(),
        max_hp_before.to_int() * 82 / 100
    );
    fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!fx.has_effect(fx.foe, EffectId::TINKER_SHRINK_RAY));
    fx.world.refresh_stats();
    assert_eq!(stats_of(&fx.world, fx.foe).max_hp, max_hp_before);

    // Linken's Sphere blocks Laser cleanly.
    let _linkens = give_item_slot(&mut fx.world, fx.foe, item_by_key("item_sphere"));
    fx.world.refresh_stats();
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(LASER)].cooldown = 0;
    let hp_before_linkens = fx.hp(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(LASER), Target::Unit(wire_id(fx.foe)),)
    );
    fx.step(1);
    assert!(
        fx.hp(fx.foe) >= hp_before_linkens,
        "Linken's must block Laser"
    );
}

#[test]
fn tinker_march_of_the_machines_bots_cap_damage_and_scepter_heal() {
    let mut fx = tinker_fixture(200);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 0, 0, 0, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 1); // L10R: +1s March duration
    grant_scepter(&mut fx.world, fx.hero);

    // Hurt Tinker slightly to verify Scepter Repair Bots HoT on allied heroes.
    fx.world.health.get_mut(fx.hero).unwrap().hp -= Fixed::from_int(200);
    let enemy_hp_before = fx.hp(fx.foe);
    let aim = fx.pos(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MARCH), Target::Pos(aim),)
    );
    // L10R increases duration from 6s (180t) to 7s (210t).
    assert_eq!(
        fx.world.tinker.march_zones[0].ticks_left,
        (7 * rules::TICKS_PER_SECOND) as u16
    );
    let mut heals = Vec::new();
    let mut peak_bots = 0;
    for _ in 0..190 {
        let events = fx.world.advance_trusted(&[]);
        heals.extend(events.into_iter().filter_map(|event| match event.kind() {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::MARCH_OF_THE_MACHINES)),
                ..
            } if target == wire_id(fx.hero) => Some(amount),
            _ => None,
        }));
        peak_bots = peak_bots.max(fx.world.tinker.march_bots.len());
    }
    assert!(
        heals.contains(&45),
        "Repair Bots should heal on its first periodic beat"
    );
    assert!((49..=MAX_MARCH_BOTS_PER_OWNER).contains(&peak_bots));
    assert!(
        fx.hp(fx.foe) < enemy_hp_before,
        "March of the Machines bots must damage enemy"
    );
    assert!(fx.world.tinker.march_bots.len() <= MAX_MARCH_BOTS_PER_OWNER);
}

#[test]
fn tinker_deploy_turrets_impact_knockback_self_push_missiles_and_talents() {
    let mut fx = tinker_fixture(150);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 0, 0, 0, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 3); // L15R: +100 Tinker Knockback
    learn_talent_slot(&mut fx.world, fx.hero, 5); // L20R: +45 Turret Missile Damage

    let hero_pos_before = fx.pos(fx.hero);
    let enemy_hp_before = fx.hp(fx.foe);
    // Drop right next to Tinker & enemy (within 250u drop_aoe_radius).
    let drop_pos = Vec2::from_ints(hero_pos_before.x.to_int() + 50, hero_pos_before.y.to_int());
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(DEPLOY_TURRETS), Target::Pos(drop_pos),)
    );
    // Wait through 0.5s (15 ticks) drop delay -> 3 turrets spawn, Tinker pushed back, enemy damaged.
    fx.step(15);
    assert_eq!(fx.world.tinker.turrets.len(), 3);
    assert_eq!(fx.pos(fx.hero), hero_pos_before);
    let duration = |unit| match fx.world.push.get(unit).unwrap().phase {
        crate::game::PushPhase::Arc { duration, .. } => duration,
        phase => panic!("unexpected push phase {phase:?}"),
    };
    assert_eq!(duration(fx.hero), 9);
    assert_eq!(duration(fx.foe), 3);
    fx.step(1);
    assert_ne!(fx.pos(fx.hero), hero_pos_before);
    assert!(
        fx.hp(fx.foe) < enemy_hp_before,
        "Deploy Turrets impact must deal Magical damage to enemy"
    );

    // Step further so turrets fire missiles at the enemy hero.
    let hp_after_impact = fx.hp(fx.foe);
    fx.step(55);
    assert!(
        fx.hp(fx.foe) < hp_after_impact,
        "Deployed turrets must fire damaging missiles at enemy hero"
    );
}

#[test]
fn tinker_shard_warp_flare_damage_teleport_range_reduction_and_bkb() {
    let mut fx = tinker_fixture(250);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);

    let enemy_pos_before = fx.pos(fx.foe);
    let enemy_hp_before = fx.hp(fx.foe);
    let atk_range_before = stats_of(&fx.world, fx.foe).attack_range;
    let cast_reach_before = fx.world.reach_of(fx.foe, 600);

    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(WARP_GRENADE),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(1);
    assert_eq!(fx.hp(fx.foe), enemy_hp_before);
    assert!(!fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
    fx.step(6);
    assert!(fx.hp(fx.foe) < enemy_hp_before);
    assert!(
        fx.pos(fx.foe).distance_squared(fx.pos(fx.hero))
            > enemy_pos_before.distance_squared(fx.pos(fx.hero)),
        "Warp Flare must teleport enemy away from Tinker"
    );
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
    assert!(
        stats_of(&fx.world, fx.foe).attack_range < atk_range_before,
        "Warp Flare must reduce attack range by 40%"
    );
    assert_eq!(
        fx.world.reach_of(fx.foe, 600),
        cast_reach_before * 60 / 100,
        "Warp Flare must reduce cast range by 40%"
    );
}

#[test]
fn tinker_rearm_refreshes_abilities_not_items_keen_teleport_and_reset() {
    let mut fx = tinker_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [4, 1, 1, 0, 3, 3, 1]);
    learn_talent_slot(&mut fx.world, fx.hero, 4); // L20L: -0.5s Keen Conveyance channel time
    learn_talent_slot(&mut fx.world, fx.hero, 6); // L25L: -0.25s Rearm channel time
    fx.world.refresh_stats();

    // Keen Conveyance synced to Rearm level 3!
    assert_eq!(fx.world.carried_level(fx.hero, AbilityId::KEEN_TELEPORT), 3);
    // L25L reduces Rearm L3 channel time from 1.25s (38t) to 1.0s (30t).
    assert_eq!(
        fx.world.ability_duration(fx.hero, AbilityId::REARM, 3),
        rules::TICKS_PER_SECOND
    );
    // L20L reduces Keen Conveyance channel time from 3.0s (90t) to 2.5s (75t).
    assert_eq!(
        fx.world
            .ability_duration(fx.hero, AbilityId::KEEN_TELEPORT, 3),
        75
    );

    // Put Laser AND Blink Dagger on cooldown.
    let blink_slot = give_item_slot(&mut fx.world, fx.hero, item_by_key("item_blink"));
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(LASER)].cooldown = 300;
    fx.world.inventory.get_mut(fx.hero).unwrap().slots[blink_slot]
        .as_mut()
        .unwrap()
        .cooldown = 300;

    let innate = AbilityId::CEASELESS_DIRGE;
    fx.world
        .abilities
        .get_mut(fx.hero)
        .unwrap()
        .slots
        .push(crate::game::AbilityState {
            id: innate,
            level: 1,
            cooldown: 300,
            auto_cast: false,
        });
    fx.cast_projected(fx.hero, AbilityId::REARM, Target::None);
    fx.step(10);
    assert!(fx.world.is_channelling(fx.hero));
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(!fx.world.is_channelling(fx.hero));
    let cd = |fx: &HeroTestFixture, id| {
        fx.world
            .abilities
            .get(fx.hero)
            .unwrap()
            .slots
            .iter()
            .find(|slot| slot.id == id)
            .unwrap()
            .cooldown
    };
    assert!(cd(&fx, AbilityId::LASER) > 0);

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(REARM)].cooldown = 0;
    fx.world.fill_pools(fx.hero);
    fx.cast_projected(fx.hero, AbilityId::REARM, Target::None);
    fx.step(10);
    assert!(fx.world.is_channelling(fx.hero));
    fx.step(30);
    assert!(!fx.world.is_channelling(fx.hero));
    assert_eq!(cd(&fx, AbilityId::LASER), 0);
    assert!(cd(&fx, AbilityId::REARM) > 0);
    assert!(cd(&fx, innate) > 0);
    assert!(
        fx.world.inventory.get(fx.hero).unwrap().slots[blink_slot]
            .as_ref()
            .unwrap()
            .cooldown
            > 0
    );

    let aim = fx.pos(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MARCH), Target::Pos(aim))
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(DEPLOY_TURRETS), Target::Pos(aim))
    );
    fx.step(16);
    assert!(!fx.world.tinker.march_zones.is_empty());
    assert!(!fx.world.tinker.turrets.is_empty());
    // ResetHero cleans up all Tinker state & view_full obeys MAX_ABILITY_SLOTS.
    let view = fx.world.view_full();
    for u in &view.units {
        assert!(u.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    }
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(fx.world.tinker.march_zones.is_empty());
    assert!(fx.world.tinker.turrets.is_empty());
}

#[test]
fn tinker_warped_keen_conveyance_accepts_a_global_cast_order() {
    let mut fx = tinker_fixture(250);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 3, 3, 1]);
    let ally = fx.spawn_seated(2, bota_proto::Team::Radiant, HeroId::AXE, (2400, 0));
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::StatMod {
            effect: EffectId::TINKER_WARP_GRENADE,
            delta: bota_core::StatDelta::ZERO,
            flags: bota_core::ModFlags::NONE,
            stackable: false,
        },
        Some(fx.foe),
        AbilityId::WARP_GRENADE,
        Some(180),
    );
    fx.world.refresh_stats();
    let target = Target::Unit(wire_id(ally));
    let slot = AbilitySlot(4);
    assert_eq!(
        fx.world
            .cast_reach(fx.hero, crate::game::PendingCast::Ability { slot, target }),
        0
    );
    fx.cast_projected(fx.hero, AbilityId::KEEN_TELEPORT, target);
    fx.step(6);
    assert!(fx.world.is_channelling(fx.hero));
    fx.step(90);
    assert!(fx.pos(fx.hero).within(fx.pos(ally), rules::units(110)));
}

#[test]
fn tinker_keen_conveyance_uses_starting_cooldown_outpost_timing_and_ground_destination() {
    let mut fx = tinker_fixture(250);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 0, 0, 0, 0, 1]);
    assert!(fx.world.learn(fx.hero, usize::from(REARM)));
    let keen = &fx.world.abilities.get(fx.hero).unwrap().slots[4];
    assert_eq!(keen.cooldown, 600);
    assert_eq!(keen.level, 1);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[4].cooldown = 0;
    let anchor_pos = fx.mid + Vec2::from_ints(2300, 0);
    let anchor = fx
        .world
        .spawn_unit(&bota_core::OUTPOST, Team::Radiant, anchor_pos);
    let clicked = anchor_pos + Vec2::from_ints(500, 0);
    learn_talent_slot(&mut fx.world, fx.hero, 4);
    fx.world.refresh_sight();

    fx.cast_projected(fx.hero, AbilityId::KEEN_TELEPORT, Target::Pos(clicked));
    fx.step(6);
    let teleport = fx.world.seats[0].teleport.unwrap();
    assert_eq!(teleport.building, anchor);
    assert_eq!(teleport.lands - teleport.started, 105);
    assert_eq!(teleport.sight_radius, 200);
    assert_eq!(teleport.landing, clicked);
    fx.step(105);
    assert_eq!(fx.pos(fx.hero), clicked);
}

#[test]
fn tinker_reflected_unit_spells_are_absorbed_without_reflecting_again() {
    for (id, slot) in [
        (AbilityId::LASER, LASER),
        (AbilityId::WARP_GRENADE, WARP_GRENADE),
    ] {
        let mut fx = tinker_fixture(250);
        fx.set_level_and_skills(fx.hero, 10, [1, 0, 0, 0, 0, 0, 1]);
        grant_shard(&mut fx.world, fx.hero);
        for (bearer, source) in [(fx.hero, fx.hero), (fx.foe, fx.foe)] {
            fx.world.put_modifier(
                bearer,
                crate::game::Modifier::new(
                    ModifierKind::EchoShell,
                    Some(source),
                    Some(Inflictor::Item(ItemId::LOTUS_ORB)),
                    Some(120),
                ),
            );
        }
        let sphere = give_item_slot(&mut fx.world, fx.hero, ItemId::LINKENS_SPHERE);
        let caster_hp = fx.hp(fx.hero);
        let target_hp = fx.hp(fx.foe);
        assert!(
            fx.world
                .begin_ability(fx.hero, AbilitySlot(slot), Target::Unit(wire_id(fx.foe)))
        );
        fx.step(35);
        assert_eq!(
            fx.hp(fx.hero),
            caster_hp,
            "{id:?} return should be absorbed"
        );
        assert!(
            fx.hp(fx.foe) < target_hp,
            "{id:?} should hit its initial target"
        );
        assert!(
            fx.world.inventory.get(fx.hero).unwrap().slots[sphere]
                .as_ref()
                .unwrap()
                .cooldown
                > 0
        );
        let main_effect = if id == AbilityId::LASER {
            EffectId::TINKER_LASER_BLIND
        } else {
            EffectId::TINKER_WARP_GRENADE
        };
        assert!(!fx.has_effect(fx.hero, main_effect));
    }
}

#[test]
fn tinker_warp_flare_at_max_range_keeps_position() {
    let mut fx = tinker_fixture(700);
    grant_shard(&mut fx.world, fx.hero);
    for unit in [fx.hero, fx.foe] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    let before = fx.pos(fx.foe);
    let range = fx.world.reach_of(fx.hero, 700);
    assert_eq!(before, fx.pos(fx.hero) + Vec2::from_ints(range, 0));
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(WARP_GRENADE),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(26);
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
    assert_eq!(fx.pos(fx.foe), before);
}

#[test]
fn tinker_warp_flare_debuff_activates_after_bkb_and_can_be_dispelled() {
    let mut fx = tinker_fixture(250);
    grant_shard(&mut fx.world, fx.hero);
    let range = fx.world.reach_of(fx.foe, 600);
    let bkb = give_item_slot(&mut fx.world, fx.foe, item_by_key("item_black_king_bar"));
    fx.use_item(1, bkb as u8, Target::None);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    fx.step(2);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let before = fx.pos(fx.foe);
    fx.cast_projected(
        fx.hero,
        AbilityId::WARP_GRENADE,
        Target::Unit(wire_id(fx.foe)),
    );
    fx.step(26);
    assert_eq!(fx.pos(fx.foe), before);
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
    assert_eq!(fx.world.reach_of(fx.foe, 600), range);
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |held| {
            held.kind == ModifierKind::SpellImmunity
                || held.inflictor == Some(Inflictor::Item(item_by_key("item_black_king_bar")))
        });
    fx.world.refresh_stats();
    assert_eq!(fx.world.reach_of(fx.foe, 600), range * 60 / 100);
    fx.world.dispel(
        fx.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert_eq!(fx.world.reach_of(fx.foe, 600), range);
}

#[test]
fn tinker_turret_drop_damages_roshan_without_knocking_him_back() {
    let mut fx = tinker_fixture(500);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 1, 0, 0, 0, 1]);
    let at = fx.pos(fx.hero) + Vec2::from_ints(240, 0);
    let roshan = fx.world.spawn_unit(&bota_core::ROSHAN, Team::Neutral, at);
    fx.world.refresh_stats();
    let hp = fx.hp(roshan);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(DEPLOY_TURRETS), Target::Pos(at))
    );
    fx.step(15);
    assert!(fx.hp(roshan) < hp);
    assert!(fx.world.push.get(roshan).is_none());
}

#[test]
fn tinker_turrets_require_team_sight_to_acquire_a_target() {
    let mut fx = tinker_fixture(500);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0, 0, 0, 1]);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(DEPLOY_TURRETS), Target::Pos(fx.mid))
    );
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::StatMod {
            effect: EffectId::RUNE_INVISIBILITY,
            delta: bota_core::StatDelta::ZERO,
            flags: bota_core::ModFlags::INVISIBLE,
            stackable: false,
        },
        Some(fx.foe),
        AbilityId::REARM,
        None,
    );
    fx.step(36);
    assert!(!fx.world.shows(Team::Radiant, fx.foe));
    assert!(fx.world.tinker.turret_missiles.is_empty());
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::RUNE_INVISIBILITY
        });
    fx.step(4);
    assert!(fx.world.shows(Team::Radiant, fx.foe));
    assert!(!fx.world.tinker.turret_missiles.is_empty());
}

#[test]
fn tinker_rearm_completes_with_full_drafted_ability_charges() {
    let mut fx = tinker_fixture(250);
    fx.world.drafted_kits.enabled = true;
    let kit = bota_proto::DraftedKit::from_picks(
        SlotId(0),
        [
            AbilityId::LASER,
            AbilityId::SPIRIT_SIPHON,
            AbilityId::DEPLOY_TURRETS,
        ],
        AbilityId::REARM,
    );
    fx.world
        .abilities
        .insert(fx.hero, crate::game::drafted_hero_kit(HeroId::TINKER, &kit));
    fx.set_level_and_skills(fx.hero, 12, [1, 2, 0, 2, 2, 1]);
    fx.cast_projected(
        fx.hero,
        AbilityId::SPIRIT_SIPHON,
        Target::Unit(wire_id(fx.foe)),
    );
    fx.step(15);
    let caster = fx.hero;
    let charges = |world: &World| world.remaining_charges(caster, AbilityId::SPIRIT_SIPHON);
    assert_eq!(charges(&fx.world), Some(1));

    fx.cast_projected(fx.hero, AbilityId::REARM, Target::None);
    fx.step(90);
    assert_eq!(charges(&fx.world), Some(2));
}

#[test]
fn tinker_keen_conveyance_keeps_the_ground_click_when_its_anchor_moves() {
    let mut fx = tinker_fixture(250);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Stand);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 3, 3, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::AXE, (2400, 0));
    let clicked = fx.pos(ally) + Vec2::from_ints(500, 0);
    fx.cast_projected(fx.hero, AbilityId::KEEN_TELEPORT, Target::Pos(clicked));
    fx.step(8);
    assert_eq!(fx.world.seats[0].teleport.unwrap().building, ally);
    fx.world.transform.get_mut(ally).unwrap().pos += Vec2::from_ints(0, 300);
    fx.step(90);
    assert_eq!(fx.pos(fx.hero), clicked);
}

#[test]
fn oracle_w23b_warp_flare_projectile_travels_at_1900_speed() {
    let mut fx = tinker_fixture(650);
    grant_shard(&mut fx.world, fx.hero);
    for unit in [fx.hero, fx.foe] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(WARP_GRENADE),
        Target::Unit(wire_id(fx.foe)),
    ));
    let speed = fx
        .world
        .entities
        .iter()
        .find_map(|e| fx.world.tracking.get(e).map(|p| p.speed))
        .expect("Warp Flare tracking projectile");
    assert_eq!(speed, 1900);

    // At 650u center-to-center (626u to collision edge), 1900 u/s (~63.33 u/tick) is still in
    // flight after 9 ticks (570u) and lands by tick 11 (whereas 1500 u/s would only be at 550u).
    fx.step(9);
    assert!(!fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
    fx.step(2);
    assert!(fx.has_effect(fx.foe, EffectId::TINKER_WARP_GRENADE));
}

/// A level 6 Tinker carrying a Chasm Stone and a Scepter. What one bot does is tested on a copy
/// of a real one laid by hand, with the wave that let it go cleared away.
struct MarchBench {
    fx: HeroTestFixture,
    /// The AoE bonus the stone gives.
    bonus: i32,
}

impl MarchBench {
    fn new() -> Self {
        let mut fx = tinker_fixture(3000);
        fx.set_level_and_skills(fx.hero, 6, [0, 1, 0, 0, 0, 0, 0]);
        grant_scepter(&mut fx.world, fx.hero);
        give_item_slot(&mut fx.world, fx.hero, ItemId::CHASM_STONE);
        for unit in [fx.hero, fx.foe] {
            fx.world.set_order(unit, crate::game::UnitOrder::Stand);
        }
        let bonus = stats_of(&fx.world, fx.hero).aoe_bonus;
        assert!(
            bonus > 2,
            "the stone widens what its script lets it: {bonus}"
        );
        Self { fx, bonus }
    }

    /// One bot of the bench's Tinker standing at `at`, walking its last unit north: it stays
    /// exactly as far across from anything level with it.
    fn lay_bot(&mut self, at: Vec2) {
        let (hero, aim) = (self.fx.hero, self.fx.mid + Vec2::from_ints(0, 100));
        let world = &mut self.fx.world;
        world.abilities.get_mut(hero).expect("book").slots[usize::from(MARCH)].cooldown = 0;
        full_mana(world, hero);
        assert!(world.begin_ability(hero, AbilitySlot(MARCH), Target::Pos(aim)));
        while world.tinker.march_bots.is_empty() {
            world.advance_trusted(&[]);
        }
        world.tinker.march_zones.clear();
        let mut bot = world.tinker.march_bots[0];
        world.tinker.march_bots.clear();
        assert_eq!(
            (bot.collision_r, bot.splash_r),
            (50, 150),
            "Build 6997 radii"
        );
        bot.pos = at;
        bot.dir_x_milli = 0;
        bot.dir_y_milli = 1000;
        bot.dist_left = Fixed::ONE;
        world.tinker.march_bots.push(bot);
    }

    /// An enemy creep `gap` world units edge to centre east (west, when negative) of a spot
    /// well away from both heroes.
    fn creep_at(&mut self, gap: i32) -> Entity {
        let spot = self.spot();
        let creep = spawn_creep(&mut self.fx.world, Team::Dire, spot);
        let bound = self.fx.world.hull.get(creep).expect("hull").bound.to_int();
        let across = gap.signum() * (gap.abs() + bound);
        self.fx
            .world
            .transform
            .get_mut(creep)
            .expect("standing")
            .pos = spot + Vec2::from_ints(across, 0);
        self.fx
            .world
            .set_order(creep, crate::game::UnitOrder::Stand);
        creep
    }

    fn spot(&self) -> Vec2 {
        self.fx.mid + Vec2::from_ints(0, 1500)
    }
}

/// Build 6997 marks only March's 900 `radius` `affected_by_aoe_increase`: the 50 a bot touches
/// with stays 50, so an enemy just past it is never touched, whatever AoE bonus Tinker carries.
#[test]
fn a_march_bot_touches_nothing_past_its_unwidened_collision_radius() {
    let mut bench = MarchBench::new();
    let spot = bench.spot();
    let past = bench.creep_at(50 + bench.bonus / 2);
    let full = bench.fx.hp(past);
    bench.lay_bot(spot);
    bench.fx.step(2);
    assert_eq!(bench.fx.hp(past), full, "neither touched nor burst on");
    assert!(
        bench.fx.world.tinker.march_bots.is_empty(),
        "and it ran out"
    );

    let inside = bench.creep_at(-49);
    let full = bench.fx.hp(inside);
    bench.lay_bot(spot);
    bench.fx.step(2);
    assert!(bench.fx.hp(inside) < full, "one just inside is touched");
}

/// The 150 a touching bot bursts over is not `affected_by_aoe_increase` either.
#[test]
fn a_march_bot_bursts_over_its_unwidened_splash_radius_only() {
    let mut bench = MarchBench::new();
    let spot = bench.spot();
    let creeps = [
        bench.creep_at(1),
        bench.creep_at(150 + bench.bonus / 2),
        bench.creep_at(-149),
    ];
    let full = creeps.map(|creep| bench.fx.hp(creep));
    bench.lay_bot(spot);
    bench.fx.step(2);
    let burnt: Vec<bool> = creeps
        .iter()
        .zip(full)
        .map(|(&creep, full)| bench.fx.hp(creep) < full)
        .collect();
    assert_eq!(
        burnt,
        [true, false, true],
        "touched, past the burst, inside it"
    );
}

/// Repair Bots mend the allied heroes a bot touches: within the same unwidened 50.
#[test]
fn a_scepter_march_bot_mends_only_heroes_within_its_unwidened_collision_radius() {
    let mut bench = MarchBench::new();
    let hero = bench.fx.hero;
    let at = bench.fx.pos(hero);
    let bound = bench.fx.world.hull.get(hero).expect("hull").bound.to_int();
    bench.lay_bot(at + Vec2::from_ints(50 + bound + bench.bonus / 2, 0));
    bench.fx.step(1);
    assert!(!bench.fx.has_effect(hero, EffectId::TINKER_REPAIR_BOTS));

    bench.lay_bot(at + Vec2::from_ints(49 + bound, 0));
    bench.fx.step(1);
    assert!(bench.fx.has_effect(hero, EffectId::TINKER_REPAIR_BOTS));
}

/// However many of one Tinker's bots pass over an ally, it wears one Repair Bots of his, which
/// they keep refreshing: it mends 45 a second, not 45 a bot.
#[test]
fn many_scepter_march_bots_of_one_tinker_mend_an_ally_once_a_beat() {
    let mut bench = MarchBench::new();
    let hero = bench.fx.hero;
    bench.fx.world.health.get_mut(hero).expect("health").hp -= Fixed::from_int(300);
    let at = bench.fx.pos(hero);
    bench.lay_bot(at);
    let bot = bench.fx.world.tinker.march_bots[0];
    let mut beats = Vec::new();
    for _ in 0..2 * rules::TICKS_PER_SECOND + 1 {
        bench.fx.world.tinker.march_bots = vec![bot; 8];
        let events = bench.fx.world.advance_trusted(&[]);
        beats.extend(events.into_iter().filter_map(|event| match event.kind() {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::MARCH_OF_THE_MACHINES)),
                ..
            } if target == wire_id(hero) => Some(amount),
            _ => None,
        }));
    }
    let worn = bench.fx.world.modifiers.get(hero).map_or(0, |held| {
        held.active()
            .filter(|held| held.kind.effect_id() == EffectId::TINKER_REPAIR_BOTS)
            .count()
    });
    assert_eq!(worn, 1, "one Repair Bots for one Tinker");
    assert_eq!(beats, [45, 45], "45 a second, however many bots");
}
