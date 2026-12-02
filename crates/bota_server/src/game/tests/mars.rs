//! Mars (`npc_dota_hero_mars`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Modifier, World};

fn mars_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MARS, enemy_offset)
}

fn set_mars_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::MARS_SPEAR => q,
                    AbilityId::GODS_REBUKE => w,
                    AbilityId::BULWARK => e,
                    AbilityId::ARENA_OF_BLOOD => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn spear_of_mars_skewers_impales_on_arena_wall_bkb_and_talents() {
    let mut f = mars_arena(250);
    set_mars_skills(&mut f, 18, 4, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Cast Arena of Blood centered on Mars so the wall is 550 units ahead of Mars,
    // then cast Spear of Mars to skewer the enemy hero into the Arena wall!
    let r_slot = slot_of(&f.world, f.hero, AbilityId::ARENA_OF_BLOOD);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::MARS_SPEAR);
    let mars_pos = f.pos(f.hero);
    f.cast(0, r_slot, Target::Pos(mars_pos));
    f.step(15);

    let hp_before = f.hp(f.foe);
    let foe_pos = f.pos(f.foe);
    f.cast(
        0,
        q_slot,
        Target::Pos(Vec2 {
            x: foe_pos.x + Fixed::from_int(500),
            y: foe_pos.y,
        }),
    );
    f.step(20);

    assert!(
        f.hp(f.foe) < hp_before,
        "Spear of Mars must damage enemy hero"
    );
    assert!(
        f.has_effect(f.foe, EffectId::MARS_SPEAR_STUN),
        "Skewered hero hitting Arena of Blood wall must be impaled & stunned"
    );
    assert!(f.world.held(f.foe), "Impaled hero must be stunned");

    // 7.42 BKB: magical damage hits BKB'd enemy, but does NOT skewer/stun.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                dispel: bota_core::Dispel::No,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let hp_bkb = f.hp(f.foe);
    let pos_bkb = f.pos(f.foe);
    f.cast(
        0,
        q_slot,
        Target::Pos(Vec2 {
            x: pos_bkb.x + Fixed::from_int(400),
            y: pos_bkb.y,
        }),
    );
    f.step(20);
    assert!(
        f.hp(f.foe) < hp_bkb,
        "7.42 Spear of Mars magical damage must hit BKB'd target"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::MARS_SPEAR_IMPALE)
            && !f.has_effect(f.foe, EffectId::MARS_SPEAR_STUN),
        "Spear of Mars must not skewer or stun BKB'd enemy"
    );
}

#[test]
fn spear_of_mars_shard_double_skewer_and_burning_trail() {
    let mut f = mars_arena(220);
    set_mars_skills(&mut f, 15, 4, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let mars_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    let creep_in_trail = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mars_pos.x + Fixed::from_int(250),
            y: mars_pos.y + Fixed::from_int(140),
        },
    );
    let creep_hp_before = f.hp(creep_in_trail);

    let q_slot = slot_of(&f.world, f.hero, AbilityId::MARS_SPEAR);
    f.cast(
        0,
        q_slot,
        Target::Pos(Vec2 {
            x: foe_pos.x + Fixed::from_int(500),
            y: foe_pos.y,
        }),
    );
    f.step(35);

    assert!(
        !f.world.owned_effects.records.ground_zones.is_empty(),
        "Shard Spear of Mars must spawn burning trail GroundZones"
    );
    assert!(
        f.hp(creep_in_trail) < creep_hp_before,
        "Shard burning trail must damage enemies standing in it"
    );
    assert!(
        f.has_effect(creep_in_trail, EffectId::MARS_SPEAR_BURN),
        "Shard burning trail must apply slow debuff"
    );

    assert_mars_trail_damages_debuff_immune_enemy(&mut f, mars_pos);
}

fn assert_mars_trail_damages_debuff_immune_enemy(f: &mut HeroTestFixture, mars_pos: Vec2) {
    // P0 regression: Shard burning trail Magical damage MUST hit Debuff-Immune (BKB) enemies
    // (mitigated by BKB +60% MR), while the non-piercing slow debuff is suppressed.
    let bkb_foe = f.world.spawn_hero(
        Team::Dire,
        Vec2 {
            x: mars_pos.x + Fixed::from_int(250),
            y: mars_pos.y + Fixed::from_int(140),
        },
        bota_proto::SlotId(2),
        HeroId::LION,
    );
    f.world.put_modifier(
        bkb_foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                dispel: bota_core::Dispel::No,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let bkb_hp_before = f.hp(bkb_foe);
    let bkb_ms_before = stats_of(&f.world, bkb_foe).move_speed;
    f.step(20);
    assert!(
        f.hp(bkb_foe) < bkb_hp_before,
        "7.42 Spear Shard burning trail Magical damage must hit BKB'd enemy"
    );
    assert_eq!(
        stats_of(&f.world, bkb_foe).move_speed,
        bkb_ms_before,
        "Non-piercing Shard burning trail slow must remain suppressed during BKB"
    );
}

#[test]
fn gods_rebuke_cone_crit_true_strike_knockback_slow_and_talents() {
    let mut f = mars_arena(300);
    set_mars_skills(&mut f, 15, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give target 100% evasion to prove True Strike.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                dispel: bota_core::Dispel::No,
                stackable: false,
                delta: bota_core::StatDelta {
                    evasion_pct: 100,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();

    let mars_pos = f.pos(f.hero);
    let foe_pos_before = f.pos(f.foe);
    let behind = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mars_pos.x - Fixed::from_int(200),
            y: mars_pos.y,
        },
    );
    let hp_foe_before = f.hp(f.foe);
    let hp_behind_before = f.hp(behind);

    let w_slot = slot_of(&f.world, f.hero, AbilityId::GODS_REBUKE);
    f.cast(0, w_slot, Target::Pos(foe_pos_before));
    f.step(15);

    let dealt = (hp_foe_before - f.hp(f.foe)).to_int();
    assert!(
        dealt > 150,
        "L4 God's Rebuke (280% crit + True Strike) must land heavy damage through 100% evasion, got {dealt}"
    );
    assert_eq!(
        f.hp(behind),
        hp_behind_before,
        "God's Rebuke must not hit enemies behind Mars"
    );
    assert!(
        f.has_effect(f.foe, EffectId::MARS_GODS_REBUKE_SLOW),
        "God's Rebuke must apply 40% slow debuff"
    );
    assert!(
        f.pos(f.foe).x > foe_pos_before.x,
        "God's Rebuke must knock enemy back away from Mars"
    );

    // L15 Right talent (-1.5s God's Rebuke cooldown).
    let base_cd = f.world.ability_cooldown(f.hero, AbilityId::GODS_REBUKE, 4);
    grant_talent(&mut f.world, f.hero, 3);
    let tal_cd = f.world.ability_cooldown(f.hero, AbilityId::GODS_REBUKE, 4);
    assert_eq!(
        base_cd - tal_cd,
        45,
        "L15 -1.5s God's Rebuke cooldown talent must reduce cooldown by 45 ticks"
    );
}

#[test]
fn bulwark_directional_reduction_break_facing_lock_and_projectile_redirect() {
    let mut f = mars_arena(200);
    set_mars_skills(&mut f, 10, 0, 0, 4, 0);
    // Face Mars directly toward f.foe (East, brads = 0).
    let mars_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    f.world.transform.get_mut(f.hero).expect("t").facing =
        bota_core::facing_towards(mars_pos, foe_pos);
    f.world.refresh_stats();

    // Front physical attack: 70% reduction at L4 Bulwark.
    let hp_front_before = f.hp(f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(200),
            true_strike: true,
            can_miss: false,
            ..crate::game::InstantAttackSpec::plain(f.foe, f.hero)
        });
    f.step(1);
    let dmg_front = (hp_front_before - f.hp(f.hero)).to_int();

    // Turn Mars away (rear attack = 0% reduction).
    f.world.transform.get_mut(f.hero).expect("t").facing = Angle {
        brads: bota_core::facing_towards(mars_pos, foe_pos)
            .brads
            .wrapping_add(32_768),
    };
    let hp_rear_before = f.hp(f.hero);
    let own_rear = super::support::next_innate_block(&f.world, f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(200),
            true_strike: true,
            can_miss: false,
            ..crate::game::InstantAttackSpec::plain(f.foe, f.hero)
        });
    f.step(1);
    let dmg_rear = (hp_rear_before - f.hp(f.hero)).to_int();

    assert!(
        dmg_front * 2 < dmg_rear,
        "L4 Bulwark front reduction (70%) must cut front attack damage dramatically (front={dmg_front}, rear={dmg_rear})"
    );

    // Break disables Bulwark passive reduction.
    f.world.transform.get_mut(f.hero).expect("t").facing =
        bota_core::facing_towards(mars_pos, foe_pos);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(100)),
    );
    f.world.refresh_stats();
    let hp_broken_before = f.hp(f.hero);
    let own_broken = super::support::next_innate_block(&f.world, f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(200),
            true_strike: true,
            can_miss: false,
            ..crate::game::InstantAttackSpec::plain(f.foe, f.hero)
        });
    f.step(1);
    let dmg_broken = (hp_broken_before - f.hp(f.hero)).to_int();
    // Mars's own block takes 16 off either attack, or nothing, before his armor: the broken
    // front attack is taken as the rear one, but for what his block took off each.
    let armor = f.world.stats.get(f.hero).expect("derived").armor;
    let whole =
        |own: i32| bota_core::mitigate(200 - own, bota_proto::DamageKind::Physical, armor, 0);
    let unblocked_gap = whole(own_broken) - whole(own_rear);
    assert!(
        (dmg_broken - dmg_rear - unblocked_gap).abs() <= i32::from(own_broken != own_rear),
        "Broken Bulwark must take full front physical attack damage: {dmg_broken} against {dmg_rear}"
    );

    // Active Bulwark toggle: disarms, slows by 18%, locks facing while moving.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |h| {
            matches!(h.kind, ModifierKind::Broken)
        });
    f.world.refresh_stats();
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();
    let facing_before = f.world.transform.get(f.hero).expect("t").facing;
    let e_slot = slot_of(&f.world, f.hero, AbilityId::BULWARK);
    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(
        f.world.is_bulwark_active(f.hero),
        "Bulwark toggle must activate"
    );
    assert!(f.world.disarmed(f.hero), "Active Bulwark must disarm Mars");
    assert!(
        stats_of(&f.world, f.hero).move_speed.to_int() < ms_before,
        "Active Bulwark must slow Mars by 18%"
    );
    // Order Mars to walk backward; facing must stay locked!
    f.order(
        0,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: mars_pos.x - Fixed::from_int(300),
                y: mars_pos.y,
            }),
        },
    );
    f.step(10);
    assert_eq!(
        f.world.transform.get(f.hero).expect("t").facing,
        facing_before,
        "Active Bulwark must lock Mars's facing direction while walking"
    );
}

#[test]
fn arena_of_blood_traps_spears_wall_blocks_projectiles_scepter_and_reset() {
    let mut f = mars_arena(150);
    set_mars_skills(&mut f, 25, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    // L25 Left talent (+180 Arena HP regen).
    grant_talent(&mut f.world, f.hero, 6);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let center = f.pos(f.foe);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::ARENA_OF_BLOOD);
    f.cast(0, r_slot, Target::Pos(center));
    f.step(10);
    assert_eq!(
        f.world.mars.arenas.len(),
        1,
        "Arena of Blood must be active"
    );
    assert!(
        f.has_effect(f.hero, EffectId::MARS_ARENA_REGEN),
        "L25 talent must grant Arena HP regen inside Arena"
    );

    // Order trapped enemy to walk far outside the Arena; enemy must stay trapped inside and get speared!
    let hp_before = f.hp(f.foe);
    f.order(
        1,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: center.x + Fixed::from_int(1200),
                y: center.y,
            }),
        },
    );
    f.step(45);
    assert!(
        f.pos(f.foe).within(center, Fixed::from_int(550)),
        "Non-BKB enemy must remain trapped inside Arena of Blood"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Arena of Blood wall spears must damage trapped enemy approaching wall"
    );

    // P1 #6: Enemy ranged attack projectile crossing Arena wall is blocked before landing.
    let ranged_foe = f.world.spawn_hero(
        Team::Dire,
        Vec2 {
            x: center.x + Fixed::from_int(750),
            y: center.y,
        },
        bota_proto::SlotId(2),
        HeroId::SNIPER,
    );
    f.world.refresh_stats();
    let mars_hp_before_proj = f.hp(f.hero);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(150),
            projectile_speed: Some(Fixed::from_int(900)),
            true_strike: true,
            can_miss: false,
            ..crate::game::InstantAttackSpec::plain(ranged_foe, f.hero)
        });
    f.step(30);
    assert_eq!(
        f.hp(f.hero),
        mars_hp_before_proj,
        "Enemy ranged attack projectile crossing Arena of Blood wall must be blocked"
    );

    // P1 #5: Scepter kill inside Arena restores 35% max HP & Mana and grants stacking +45% dmg buff.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    f.world.mana.get_mut(f.hero).expect("mp").mana = Fixed::from_int(50);
    let mars_hp_pre_kill = f.hp(f.hero);
    let mars_mp_pre_kill = f.world.mana.get(f.hero).expect("mp").mana;
    f.world.health.get_mut(f.foe).expect("hp").hp = Fixed::from_int(10);
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::ARENA_OF_BLOOD,
        f.foe,
        200,
        DamageKind::Magical,
        10_000,
    );
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::MARS_ARENA_KILL_BUFF),
        "Scepter enemy hero kill inside Arena must grant Mars kill buff"
    );
    assert!(
        f.hp(f.hero) > mars_hp_pre_kill + Fixed::from_int(100),
        "Scepter kill inside Arena must restore 35% max HP"
    );
    assert!(
        f.world.mana.get(f.hero).expect("mp").mana > mars_mp_pre_kill + Fixed::from_int(50),
        "Scepter kill inside Arena must restore 35% max Mana"
    );

    // Reset teardown cleans up all Arenas.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(
        f.world.mars.arenas.is_empty(),
        "Reset teardown must clean up active Arenas"
    );
}

#[test]
fn dauntless_innate_regen_when_outnumbered_and_respects_break() {
    let mut f = mars_arena(300);
    f.world.refresh_stats();
    let regen_1v1 = stats_of(&f.world, f.hero).hp_regen;

    // Spawn a second enemy hero within 900 radius so Mars is outnumbered 1v2.
    let extra_foe = f.world.spawn_hero(
        Team::Dire,
        Vec2 {
            x: f.pos(f.hero).x + Fixed::from_int(250),
            y: f.pos(f.hero).y + Fixed::from_int(100),
        },
        bota_proto::SlotId(2),
        HeroId::LION,
    );
    let _ = extra_foe;
    f.step(2);
    let regen_1v2 = stats_of(&f.world, f.hero).hp_regen;
    assert!(
        f.has_effect(f.hero, EffectId::MARS_DAUNTLESS),
        "Dauntless must activate when outnumbered by enemy heroes"
    );
    assert!(
        regen_1v2 > regen_1v1,
        "Dauntless must increase HP regen when outnumbered ({regen_1v2:?} > {regen_1v1:?})"
    );

    // Break suspends Dauntless.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(100)),
    );
    f.step(2);
    assert!(
        !f.has_effect(f.hero, EffectId::MARS_DAUNTLESS),
        "Break must suspend Dauntless"
    );
}

#[test]
fn mars_ability_draft_on_non_mars_body() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 250);
    {
        let book = f.world.abilities.get_mut(f.hero).expect("book");
        book.slots[0].id = AbilityId::GODS_REBUKE;
        book.slots[0].level = 4;
        book.slots[1].id = AbilityId::BULWARK;
        book.slots[1].level = 4;
    }
    f.world.fill_pools(f.hero);
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe);
    let aim = f.pos(f.foe);
    f.cast(0, 0, Target::Pos(aim));
    f.step(15);
    assert!(
        f.hp(f.foe) < hp_before && f.has_effect(f.foe, EffectId::MARS_GODS_REBUKE_SLOW),
        "Drafted God's Rebuke must work on a non-Mars hero body"
    );
}

#[test]
fn gods_rebuke_pushes_without_stunning() {
    let mut f = HeroTestFixture::new(HeroId::MARS, 300);
    let at = f.pos(f.foe);
    assert!(f.world.cast_gods_rebuke(f.hero, 0, Target::Pos(at)));
    assert!(f.world.push.contains(f.foe));
    f.step(2);
    assert_ne!(f.pos(f.foe), at);
    assert!(!f.world.held(f.foe));
}

#[test]
fn spear_of_mars_pins_a_hero_short_of_the_trees_it_impales_on() {
    let mut f = mars_arena(250);
    set_mars_skills(&mut f, 18, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    let foe_pos = f.pos(f.foe);
    let tree = Vec2 {
        x: foe_pos.x + Fixed::from_int(300),
        y: foe_pos.y,
    };
    for dy in [-100, 0, 100] {
        f.world.trees.plant(tree + Vec2::from_ints(0, dy), 6000);
    }
    f.world.lay_passability();
    let q_slot = slot_of(&f.world, f.hero, AbilityId::MARS_SPEAR);
    f.cast(0, q_slot, Target::Pos(tree));
    f.step(30);
    assert!(
        f.has_effect(f.foe, EffectId::MARS_SPEAR_STUN),
        "the hero is impaled on the trees"
    );
    let pinned = f.pos(f.foe);
    assert_eq!(
        f.world.resolve_landing_for(f.foe, pinned).at,
        pinned,
        "the impaled hero stands on clear ground, not inside the tree line"
    );
    assert!(pinned.x < tree.x, "the hero is pinned short of the trees");
}

/// An Arena of Blood formed around the foe, who stands still at its centre with Mars disarmed:
/// the arena's centre and radius.
fn arena_around_still_foe(f: &mut HeroTestFixture) -> (Vec2, Fixed) {
    set_mars_skills(f, 18, 0, 0, 0, 3);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
        );
    }
    f.world.refresh_stats();
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let center = f.pos(f.foe);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::ARENA_OF_BLOOD);
    f.cast(0, r_slot, Target::Pos(center));
    f.step(10);
    let arena = &f.world.mars.arenas[0];
    assert_eq!(arena.formation_left, 0);
    assert!(arena.trapped.contains(&f.foe));
    (arena.center, arena.radius)
}

#[test]
fn arena_of_blood_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let mut f = mars_arena(200);
    let disruptor = f.spawn_seated(2, Team::Radiant, HeroId::DISRUPTOR, (0, 300));
    let glimpse = slot_of(&f.world, disruptor, AbilityId::GLIMPSE);
    let skills: Vec<u8> = (0..f.world.abilities.get(disruptor).unwrap().slots.len())
        .map(|slot| u8::from(slot == usize::from(glimpse)) * 4)
        .collect();
    f.set_level_and_skills(disruptor, 18, skills);
    let outside = f.mid + Vec2::from_ints(1400, 0);
    let inside = f.pos(f.foe);
    f.world.transform.get_mut(f.foe).unwrap().pos = outside;
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.step(150);
    f.world.transform.get_mut(f.foe).unwrap().pos = inside;
    let (center, radius) = arena_around_still_foe(&mut f);

    f.cast(2, glimpse, Target::Unit(crate::game::wire_id(f.foe)));
    f.step(5);
    for _ in 0..60 {
        if f.world.disruptor.glimpses.is_empty() {
            break;
        }
        f.step(1);
    }
    assert!(f.world.disruptor.glimpses.is_empty(), "the Glimpse arrives");
    assert!(
        f.pos(f.foe).within(outside, Fixed::from_int(20)),
        "Glimpse returns the foe to where it stood four seconds ago"
    );
    f.step(30);
    assert!(!f.world.mars.arenas.is_empty(), "the arena still stands");
    assert!(
        !f.pos(f.foe).within(center, radius),
        "a teleport out of the arena is not pulled back by it"
    );
}

#[test]
fn arena_of_blood_lets_a_blink_out_and_holds_a_blink_in() {
    use bota_proto::ItemId;

    let mut f = mars_arena(200);
    let (center, radius) = arena_around_still_foe(&mut f);
    let blink = super::hero_harness::give_item_slot(&mut f.world, f.foe, ItemId::BLINK_DAGGER);
    let out = center + Vec2::from_ints(1000, 0);
    f.use_item(1, blink as u8, Target::Pos(out));
    f.step(3);
    assert!(f.pos(f.foe).within(out, Fixed::from_int(20)));
    f.step(20);
    assert!(
        !f.pos(f.foe).within(center, radius),
        "a blink out of the arena is not pulled back by it"
    );

    let bag = f.world.inventory.get_mut(f.foe).unwrap();
    bag.slots[blink].as_mut().unwrap().cooldown = 0;
    f.world.seats[1].item_clocks.clear();
    f.use_item(1, blink as u8, Target::Pos(center));
    f.step(3);
    assert!(f.pos(f.foe).within(center, radius));
    f.order(
        1,
        Order::Move {
            target: Target::Pos(out),
        },
    );
    f.step(30);
    assert!(
        f.pos(f.foe).within(center, radius),
        "a blink into the arena is held by it like anyone standing inside"
    );
}

#[test]
fn bulwark_point_target_faces_aim_and_grants_phased_movement() {
    let mut f = mars_arena(400);
    set_mars_skills(&mut f, 7, 0, 0, 4, 0);
    let e_slot = slot_of(&f.world, f.hero, AbilityId::BULWARK);
    let mars_pos = f.pos(f.hero);
    let aim_north = Vec2 {
        x: mars_pos.x,
        y: mars_pos.y + Fixed::from_int(300),
    };
    let expected_facing = bota_core::facing_towards(mars_pos, aim_north);

    // H2-121 & H2-122: point-targeted Bulwark faces the target point and grants phased movement.
    assert!(f.world.begin_ability(
        f.hero,
        bota_proto::AbilitySlot(e_slot),
        Target::Pos(aim_north)
    ));
    f.world.refresh_stats();
    assert!(f.world.is_bulwark_active(f.hero));
    assert_eq!(
        f.world.transform.get(f.hero).expect("t").facing,
        expected_facing,
        "Point-targeted Bulwark must face the aimed point (H2-121)"
    );
    assert!(
        stats_of(&f.world, f.hero).phased,
        "Active Bulwark must grant phased movement (H2-122)"
    );
}
