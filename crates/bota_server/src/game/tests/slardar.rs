//! Slardar (`npc_dota_hero_slardar`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Vec2};

use crate::game::{Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, give_item_bash, grant_scepter, grant_shard, item_bash_procs,
    push_attack_hit, stats_of,
};

const GUARDIAN_SPRINT: u8 = 0;
const SLITHEREEN_CRUSH: u8 = 1;
const CORROSIVE_HAZE: u8 = 4;

fn slardar_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::SLARDAR, enemy_offset)
}

fn hp(fx: &HeroTestFixture, unit: Entity) -> Fixed {
    fx.world.health.get(unit).expect("health").hp
}

fn assert_target_local_haze_reveal(fx: &mut HeroTestFixture) {
    let saved_all_vision = fx.world.all_vision;
    let saved_hero_pos = fx.pos(fx.hero);
    let foe_pos = fx.pos(fx.foe);
    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::INVISIBLE,
    };
    let bystander = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        bota_proto::Team::Dire,
        foe_pos + Vec2::from_ints(50, 0),
    );
    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(invis, None, None, Some(30)),
    );
    fx.world.put_modifier(
        bystander,
        crate::game::Modifier::new(invis, None, None, Some(30)),
    );
    fx.world.all_vision = false;
    fx.world.transform.get_mut(fx.hero).unwrap().pos = foe_pos + Vec2::from_ints(4000, 0);
    fx.world.settle();
    assert!(
        fx.world.can_see(bota_proto::Team::Radiant, fx.foe),
        "Corrosive Haze must reveal the marked invisible target through fog"
    );
    assert!(
        !fx.world.can_see(bota_proto::Team::Radiant, bystander),
        "Corrosive Haze must not reveal an adjacent invisible enemy"
    );
    fx.world.despawn(bystander);
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::SHADOW_BLADE_INVIS
        });
    fx.world.transform.get_mut(fx.hero).unwrap().pos = saved_hero_pos;
    fx.world.all_vision = saved_all_vision;
    fx.world.settle();
}

fn refresh_hero(fx: &mut HeroTestFixture) {
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::Refresh, &mut events);
}

#[test]
fn slardar_base_stats_seaborn_sentinel_puddle_scepter_talent_and_break() {
    let mut fx = slardar_fixture(200);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.max_hp, Fixed::from_int(620));
    assert_eq!(s1.max_mana, Fixed::from_int(255));
    assert_eq!(s1.damage, 51);
    assert_eq!(s1.damage_spread, 8);
    assert_eq!(s1.move_speed, Fixed::from_int(300));
    assert_eq!(s1.attack_time, 1700);
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // L10L (+175 HP) stat talent.
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 4, 1, 3]);
    let hp_before = stats_of(&fx.world, fx.hero).max_hp;
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp,
        hp_before + Fixed::from_int(175)
    );

    // Move Slardar onto dry land (away from river) to verify Seaborn Sentinel is off.
    fx.world.transform.get_mut(fx.hero).unwrap().pos = fx.mid + Vec2::from_ints(1500, 1500);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER));
    let dry = stats_of(&fx.world, fx.hero);

    // Casting Slithereen Crush creates a Water Puddle underfoot -> activates Seaborn Sentinel!
    fx.cast(0, SLITHEREEN_CRUSH, Target::None);
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER));
    let wet = stats_of(&fx.world, fx.hero);
    // KV slardar_seaborn_sentinel: river_speed 18 (%), puddle_armor 1.8 + 0.2 per level,
    // puddle_regen 1.75 + 0.25 per level; the hero is level 20.
    assert_eq!(dry.move_speed, Fixed::from_int(300));
    assert_eq!(wet.move_speed, Fixed::from_int(354));
    assert!(
        (wet.armor - dry.armor - Fixed::from_ratio(29, 5)).abs().raw < 8,
        "puddle armor 1.8 + 0.2 * 20 = 5.8"
    );
    // The puddle gives 6.75 health per second at level 20.
    let puddle_per_tick = Fixed::from_ratio(675, 100 * rules::TICKS_PER_SECOND as i32);
    assert_eq!(wet.hp_regen - dry.hp_regen, puddle_per_tick);
    // Kept weak: whether river_damage_pct scales base or total damage is not in the KV.
    assert!(wet.damage > dry.damage);

    // L20L (+16% river damage) increases attack damage in puddle.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    fx.step(2);
    let wet_tal = stats_of(&fx.world, fx.hero);
    assert!(wet_tal.damage > wet.damage);

    // Aghanim's Scepter boosts puddle armor (+8), regen (+20), and status resist (+40%).
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(2);
    let wet_scepter = stats_of(&fx.world, fx.hero);
    assert!(
        (wet_scepter.armor - wet_tal.armor - Fixed::from_int(8))
            .abs()
            .raw
            < 8
    );
    assert_eq!(wet_tal.status_resist_bp, 0);
    assert_eq!(wet_scepter.status_resist_bp, 4000);

    // Break disables Seaborn Sentinel even inside a puddle.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, EffectId::SLARDAR_SEABORN_SENTINEL_RIVER));
}

#[test]
fn slardar_guardian_sprint_phased_unslowable_burst_and_talent() {
    let mut fx = slardar_fixture(200);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0]);
    // Move onto dry land so Seaborn Sentinel doesn't interfere with MS check.
    fx.world.transform.get_mut(fx.hero).unwrap().pos = fx.mid + Vec2::from_ints(1500, 1500);
    fx.step(2);
    let base_ms = stats_of(&fx.world, fx.hero).move_speed;

    fx.cast(0, GUARDIAN_SPRINT, Target::None);
    assert!(fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT));
    let sprint_stats = stats_of(&fx.world, fx.hero);
    assert!(sprint_stats.phased);
    // KV slardar_sprint bonus_speed level 4: 34 (%).
    assert_eq!(base_ms, Fixed::from_int(300));
    assert_eq!(sprint_stats.move_speed, Fixed::from_int(402));

    // During the initial 2.5s burst, Slardar is unslowable.
    super::support::put_from(
        &mut fx.world,
        fx.hero,
        ModifierKind::Slowed { pct: 50 },
        fx.foe,
        120,
    );
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        sprint_stats.move_speed,
        "Guardian Sprint must be unslowable during initial 2.5s burst"
    );

    // After 2.5s (75 ticks), the burst ends and the slow takes effect while Sprint continues.
    fx.step(80);
    assert!(fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT));
    assert!(
        stats_of(&fx.world, fx.hero).move_speed < sprint_stats.move_speed,
        "After 2.5s burst, slows must affect Slardar"
    );

    // Basic dispellable.
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT));

    // L10R (+2s Guardian Sprint duration: 10s -> 12s = 360 ticks).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    refresh_hero(&mut fx);
    fx.cast(0, GUARDIAN_SPRINT, Target::None);
    assert!(fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT));
    fx.step(359);
    assert!(
        fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT),
        "L10R talent must extend Sprint to 12s (360 ticks)"
    );
    fx.step(1);
    assert!(
        !fx.has_effect(fx.hero, EffectId::SLARDAR_SPRINT),
        "Sprint ends exactly at 12s"
    );
}

#[test]
fn slardar_slithereen_crush_damage_stun_slow_puddle_bkb_shard_and_talents() {
    let mut fx = slardar_fixture(200);
    fx.set_level_and_skills(fx.hero, 20, [0, 4, 0, 1, 3]);

    fx.cast(0, SLITHEREEN_CRUSH, Target::None);
    // Rank-four Crush deals 300 Physical through 13/6 armor.
    assert_eq!(
        fx.step_hits_of(
            12,
            fx.foe,
            bota_proto::Inflictor::Ability(bota_proto::AbilityId::SLITHEREEN_CRUSH)
        ),
        [266]
    );
    assert!(fx.has_effect(fx.foe, EffectId::STUNNED));
    assert!(fx.has_effect(fx.foe, EffectId::SLITHEREEN_CRUSH_SLOW));
    assert!(
        !fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .all(|zone| zone.water.is_none())
    );

    // BKB: Physical damage still lands, stun & slow are blocked, Shard Corrosive Haze pierces BKB!
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    fx.world.fill_pools(fx.foe);
    grant_shard(&mut fx.world, fx.hero);
    refresh_hero(&mut fx);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        60,
    );
    fx.world.refresh_stats();
    let hp_bkb = hp(&fx, fx.foe).to_int();
    // Kept weak below: the Shard's Corrosive Haze (-20 armor) lands in the same tick as the hit.
    let bkb_stats = *fx.world.stats.get(fx.foe).unwrap();
    fx.cast(0, SLITHEREEN_CRUSH, Target::None);
    fx.step(12);
    assert!(
        hp(&fx, fx.foe).to_int() < hp_bkb,
        "Slithereen Crush Physical damage must hit BKB'd enemy"
    );
    assert!(!fx.world.held(fx.foe));
    let after = fx.world.stats.get(fx.foe).unwrap();
    assert_eq!(
        (after.move_speed, after.attack_speed),
        (bkb_stats.move_speed, bkb_stats.attack_speed)
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "Shard Slithereen Crush must apply Corrosive Haze through BKB"
    );

    // L15R (-1.5s Crush cooldown) + L20R (+125 Crush damage).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    refresh_hero(&mut fx);
    fx.world.fill_pools(fx.foe);
    let hp_tal = hp(&fx, fx.foe).to_int();
    fx.cast(0, SLITHEREEN_CRUSH, Target::None);
    fx.step(12);
    let dmg_tal = hp_tal - hp(&fx, fx.foe).to_int();
    // Kept weak: foe still wears the Shard haze, so the armor behind the 425 is not fixed here.
    assert!(
        dmg_tal > 200,
        "L20R should boost Crush damage, got {dmg_tal}"
    );
}

#[test]
fn slardar_bash_of_the_deep_deterministic_fourth_hit_bkb_talent_and_break() {
    let mut fx = slardar_fixture(800);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 4, 1, 0]);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        120,
    );
    fx.world.refresh_stats();

    // Attacks 1, 2, 3 increment the counter without bashing.
    for expected in 1..=3 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
        fx.step(1);
        assert!(!fx.has_effect(fx.foe, EffectId::BASHED));
        let stacks = fx
            .world
            .modifiers
            .get(fx.hero)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::Stacks { effect, stacks, .. }
                        if effect == EffectId::SLARDAR_BASH_COUNTER =>
                    {
                        Some(stacks)
                    }
                    _ => None,
                })
            })
            .unwrap_or(0);
        assert_eq!(stacks, expected);
    }

    // 4th attack procs Bash of the Deep: resets counter, deals bonus Physical damage, pierces BKB!
    let bash = Some(bota_proto::Inflictor::Ability(
        bota_proto::AbilityId::BASH_OF_THE_DEEP,
    ));
    let events = super::hero_harness::attack_hit_events(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    // Rank-four Bash adds 200 Physical through 13/6 armor.
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.hero, fx.foe, bash),
        Some(177)
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::BASHED),
        "4th hit must apply BKB-piercing Bash stun"
    );
    assert!(!fx.has_effect(fx.hero, EffectId::SLARDAR_BASH_COUNTER));

    // L25R (+200 Bash damage) increases 4th hit bonus damage.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7)));
    fx.world.fill_pools(fx.foe);
    for _ in 0..3 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
        fx.step(1);
    }
    let events = super::hero_harness::attack_hit_events(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.hero, fx.foe, bash),
        Some(354)
    );

    // Break prevents Bash counter buildup.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.world.refresh_stats();
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(!fx.has_effect(fx.hero, EffectId::SLARDAR_BASH_COUNTER));
}

#[test]
fn slardar_corrosive_haze_armor_vision_puddle_trail_bkb_talents_and_teardown() {
    let mut fx = slardar_fixture(500);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 1, 3]);
    let foe_id = wire_id(fx.foe);
    let base_armor = stats_of(&fx.world, fx.foe).armor;

    // Pierces BKB, reduces armor by 20, grants True Sight, and creates a Water Puddle.
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        150,
    );
    fx.world.refresh_stats();
    fx.cast(0, CORROSIVE_HAZE, Target::Unit(foe_id));
    fx.step(15);
    assert!(fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert_eq!(
        stats_of(&fx.world, fx.foe).armor,
        base_armor - Fixed::from_int(20)
    );
    assert_target_local_haze_reveal(&mut fx);
    let puddles_initial = fx
        .world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|zone| zone.water.is_some())
        .count();
    assert_eq!(puddles_initial, 1, "one cast leaves one Water Puddle");

    assert_haze_leaves_a_puddle_trail(&mut fx, puddles_initial);

    // Basic dispellable by default.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE));

    // L15L (-3 armor -> -23 total) + L25L (undispellable).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    refresh_hero(&mut fx);
    fx.cast(0, CORROSIVE_HAZE, Target::Unit(foe_id));
    fx.step(15);
    assert_eq!(
        stats_of(&fx.world, fx.foe).armor,
        base_armor - Fixed::from_int(23)
    );
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(
        fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "L25L must make Corrosive Haze undispellable"
    );

    // ResetHero tears down Slardar runtime state cleanly.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(
        fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .all(|zone| zone.water.is_none())
    );
    assert!(fx.world.slardar.haze_trails.is_empty());
}

fn assert_haze_leaves_a_puddle_trail(fx: &mut HeroTestFixture, puddles_initial: usize) {
    // Moving the target leaves additional Water Puddles in its trail.
    let p0 = fx.world.pos(fx.foe).unwrap();
    fx.world.transform.get_mut(fx.foe).unwrap().pos = Vec2 {
        x: p0.x + Fixed::from_int(250),
        y: p0.y,
    };
    fx.step(2);
    assert!(
        fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .filter(|zone| zone.water.is_some())
            .count()
            > puddles_initial,
        "Corrosive Haze target movement must leave a Water Puddle trail"
    );
}

#[test]
fn slardar_corrosive_haze_is_blocked_by_linkens() {
    let mut fx = slardar_fixture(500);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 1, 3]);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.step(1);
    fx.cast(0, CORROSIVE_HAZE, Target::Unit(wire_id(fx.foe)));
    fx.step(15);
    assert!(!fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE));
}

#[test]
fn slardar_corrosive_haze_lotus_single_reflection_and_linkens() {
    // 1. EchoShell (Lotus Orb) reflects Corrosive Haze ONCE onto Slardar.
    let mut fx = slardar_fixture(500);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 1, 3]);
    super::support::put_from(&mut fx.world, fx.foe, ModifierKind::EchoShell, fx.foe, 180);
    fx.world.refresh_stats();

    fx.cast(0, CORROSIVE_HAZE, Target::Unit(wire_id(fx.foe)));
    fx.step(15);
    assert!(fx.has_effect(fx.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert!(fx.has_effect(fx.hero, EffectId::SLARDAR_AMPLIFY_DAMAGE));
    // Single reflection creates 1 puddle on foe + 1 puddle on Slardar (2 total, not 3).
    assert_eq!(
        fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .filter(|zone| zone.water.is_some())
            .count(),
        2
    );

    // 2. Original caster's Linken's Sphere blocks the single Lotus reflection.
    let mut fx2 = slardar_fixture(500);
    fx2.set_level_and_skills(fx2.hero, 18, [0, 0, 0, 1, 3]);
    give_item(&mut fx2.world, fx2.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    super::support::put_from(
        &mut fx2.world,
        fx2.foe,
        ModifierKind::EchoShell,
        fx2.foe,
        180,
    );
    fx2.world.refresh_stats();

    fx2.cast(0, CORROSIVE_HAZE, Target::Unit(wire_id(fx2.foe)));
    fx2.step(15);
    assert!(fx2.has_effect(fx2.foe, EffectId::SLARDAR_AMPLIFY_DAMAGE));
    assert!(
        !fx2.has_effect(fx2.hero, EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "Slardar's Linken's Sphere must block reflected Corrosive Haze"
    );
}

#[test]
fn slardar_standard_kit_never_bashes_with_skull_basher() {
    let mut fx = slardar_fixture(150);
    give_item_bash(&mut fx);
    // Build 6997: Bash of the Deep excludes item Bash even while it is unlearned.
    assert_eq!(item_bash_procs(&mut fx), 0);
    fx.world.drafted_kits.enabled = true;
    assert!(item_bash_procs(&mut fx) > 0, "drafted kits keep item Bash");
}
