//! Earth Spirit (`npc_dota_hero_earth_spirit`) Dota 7.42 end-to-end tests.

use bota_core::rules;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target,
    Team, Vec2,
};

use crate::game::{MAX_STONE_REMNANTS_PER_OWNER, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const BOULDER_SMASH: u8 = 0;
const ROLLING_BOULDER: u8 = 1;
const GEOMAGNETIC_GRIP: u8 = 2;
const STONE_CALLER: u8 = 3;
const PETRIFY: u8 = 4;
const MAGNETIZE: u8 = 5;

fn es_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::EARTH_SPIRIT, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

#[test]
fn earth_spirit_l1_stats_stone_caller_charges_cap_and_innate_buff() {
    let mut fx = es_fixture(1600);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(s1.attack_range, Fixed::from_int(150));
    let full_damage = s1.damage;

    let pos = fx.pos(fx.hero);
    // Stone Caller is innate (level 1 at L1), starts with 7 charges.
    for i in 0..7 {
        let aim = Vec2 {
            x: pos.x + rules::units(100 + i * 30),
            y: pos.y,
        };
        assert!(
            fx.world
                .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(aim),)
        );
        fx.step(1);
    }
    assert_eq!(fx.world.earth_spirit.stones.len(), 7);
    assert!(
        stats_of(&fx.world, fx.hero).damage < full_damage,
        "spending Stone Caller charges must reduce the passive damage bonus"
    );

    // 8th cast fails when out of charges.
    assert!(
        !fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(pos),)
    );

    // After 18s (540 ticks), 1 charge restores.
    fx.step(540);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(pos),)
    );
    fx.step(1);

    // Hard per-owner cap of 10 stones (test via WTF mode).
    fx.world.wtf = true;
    for i in 0..15 {
        let aim = Vec2 {
            x: pos.x + rules::units(50 + i * 20),
            y: pos.y,
        };
        assert!(
            fx.world
                .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(aim),)
        );
        fx.step(1);
    }
    assert_eq!(
        fx.world
            .earth_spirit
            .stones
            .iter()
            .filter(|s| s.owner == fx.hero)
            .count(),
        MAX_STONE_REMNANTS_PER_OWNER
    );
}

#[test]
fn boulder_smash_kicks_stone_and_unit_with_bkb_and_linkens_lotus() {
    let mut fx = es_fixture(400);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 0, 1, 0, 0]);
    let pos = fx.pos(fx.hero);
    let foe_pos = fx.pos(fx.foe);

    // Place a Stone Remnant right next to Earth Spirit and kick it toward foe.
    let stone_pos = Vec2 {
        x: pos.x + rules::units(80),
        y: pos.y,
    };
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(stone_pos),)
    );
    fx.step(1);

    let hp0 = fx.hp(fx.foe).to_int();
    let ms0 = stats_of(&fx.world, fx.foe).move_speed;
    let damage_before = stats_of(&fx.world, fx.hero).damage;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(BOULDER_SMASH), Target::Pos(foe_pos),)
    );
    assert!(stats_of(&fx.world, fx.hero).damage > damage_before);
    fx.step(20);
    assert!(fx.hp(fx.foe).to_int() < hp0, "kicked stone must damage foe");
    assert!(fx.has_effect(fx.foe, EffectId::BOULDER_SMASH_SLOW));
    // Boulder Smash `move_slow` 40.
    assert_eq!(
        stats_of(&fx.world, fx.foe).move_speed,
        ms0.mul_ratio(60, 100)
    );

    // L15L talent (+80 Boulder Smash damage) increases damage.
    fx.world.learn_talent(fx.hero, TalentSlot(2));
    for stone in std::mem::take(&mut fx.world.earth_spirit.stones) {
        fx.world.despawn(stone.id);
    }
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[BOULDER_SMASH as usize].cooldown = 0;

    // 7.42 BKB: Magical damage still hits BKB'd foe, slow stays dormant under BKB,
    // and unit-target kick does not knock back debuff-immune enemy.
    fx.world.transform.get_mut(fx.foe).unwrap().pos = Vec2 {
        x: pos.x + rules::units(100),
        y: pos.y,
    };
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.refresh_stats();
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    let bkb_hp0 = fx.hp(fx.foe).to_int();
    let mut control = fx.world.clone();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(BOULDER_SMASH),
        Target::Unit(wire_id(fx.foe)),
    ));
    fx.step(5);
    for _ in 0..5 {
        control.step();
    }
    assert!(
        fx.hp(fx.foe).to_int() < bkb_hp0,
        "7.42 BKB: Magical Boulder Smash damage must hit BKB'd enemy"
    );
    assert_eq!(
        Some(fx.pos(fx.foe)),
        control.pos(fx.foe),
        "BKB blocks the kick's movement while the target can still pursue"
    );

    // Linken's Sphere blocks unit-target Boulder Smash.
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Teardown, |_| true);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[BOULDER_SMASH as usize].cooldown = 0;
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    fx.world.refresh_stats();
    fx.use_item_on(1, 2, fx.foe);
    assert!(fx.world.has_echo_shell(fx.foe));
    let l_hp0 = fx.hp(fx.foe).to_int();
    let hero_hp = fx.hp(fx.hero);
    fx.cast(0, BOULDER_SMASH, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(
        fx.hp(fx.hero) < hero_hp,
        "Lotus must reflect the blocked Smash"
    );
    assert!(
        fx.hp(fx.foe).to_int() >= l_hp0,
        "Linken's must block unit-target Boulder Smash"
    );
}

#[test]
fn rolling_boulder_windup_invulnerable_roll_stone_boost_and_talents() {
    let mut fx = es_fixture(900);
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 1, 0, 0]);
    fx.world.learn_talent(fx.hero, TalentSlot(3)); // L15R +0.4s stun
    fx.world.learn_talent(fx.hero, TalentSlot(6)); // L25L +250% STR damage
    fx.world.refresh_stats();

    let pos = fx.pos(fx.hero);
    let foe_pos = fx.pos(fx.foe);

    // Place Stone Remnant in roll path to double distance (800 -> 1600) so it reaches foe at 900u.
    let stone_pos = Vec2 {
        x: pos.x + rules::units(100),
        y: pos.y,
    };
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(stone_pos),)
    );
    fx.step(1);

    let hp0 = fx.hp(fx.foe).to_int();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(ROLLING_BOULDER), Target::Pos(foe_pos),)
    );
    // During 0.6s windup (18 ticks), not yet invulnerable.
    fx.step(5);
    assert!(!fx.has_effect(fx.hero, EffectId::ROLLING_BOULDER_CASTER));

    // After windup, Earth Spirit becomes invulnerable and rolls over the stone into foe.
    fx.step(14);
    assert!(fx.has_effect(fx.hero, EffectId::ROLLING_BOULDER_CASTER));
    assert!(stats_of(&fx.world, fx.hero).invulnerable);

    fx.step(30);
    assert!(
        fx.world.earth_spirit.stones.is_empty(),
        "Rolling Boulder must consume the Stone Remnant"
    );
    assert!(
        !fx.has_effect(fx.hero, EffectId::ROLLING_BOULDER_CASTER),
        "Rolling Boulder must end on hitting enemy hero"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::STUNNED),
        "Rolling Boulder must stun enemy hero"
    );
    let dealt = hp0 - fx.hp(fx.foe).to_int();
    assert!(
        dealt > 200,
        "L25L +250% STR damage must deal heavy Magical damage, got {dealt}"
    );
}

#[test]
fn geomagnetic_grip_pulls_stone_silences_and_shard_reduces_cooldown() {
    let mut fx = es_fixture(400);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 1, 0, 0]);
    fx.world.learn_talent(fx.hero, TalentSlot(4)); // L20L +225 Grip damage
    let pos = fx.pos(fx.hero);
    let stone_pos = Vec2 {
        x: pos.x + rules::units(700),
        y: pos.y,
    };
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(stone_pos),)
    );
    fx.step(1);

    let hp0 = fx.hp(fx.foe).to_int();
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Pos(stone_pos),
    ));
    fx.step(30);
    assert!(fx.hp(fx.foe).to_int() < hp0, "pulled stone must damage foe");
    assert!(fx.has_effect(fx.foe, EffectId::GEOMAGNETIC_GRIP_SILENCE));
    let cd_no_shard = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::GEOMAGNETIC_GRIP, 4);
    assert_eq!(cd_no_shard, 13 * rules::TICKS_PER_SECOND);

    // Shard reduces Geomagnetic Grip cooldown by 3s (13s -> 10s).
    grant_shard(&mut fx.world, fx.hero);
    let cd_shard = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::GEOMAGNETIC_GRIP, 4);
    assert_eq!(cd_shard, 10 * rules::TICKS_PER_SECOND);
}

#[test]
fn magnetize_dot_stone_refresh_spread_and_slow_silence_propagation() {
    let mut fx = es_fixture(250);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 4, 1, 0, 3]);
    fx.world.learn_talent(fx.hero, TalentSlot(5)); // L20R +35 Magnetize DPS
    fx.world.learn_talent(fx.hero, TalentSlot(7)); // L25R magnetize_self
    let pos = fx.pos(fx.hero);
    let foe2 = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2 {
            x: pos.x + rules::units(500),
            y: pos.y,
        },
    );
    fx.world.refresh_stats();

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MAGNETIZE), Target::None,)
    );
    fx.step(10);
    assert!(fx.has_effect(fx.foe, EffectId::EARTH_SPIRIT_MAGNETIZE));
    assert!(fx.has_effect(fx.hero, EffectId::EARTH_SPIRIT_MAGNETIZE_SELF));
    assert!(!fx.has_effect(foe2, EffectId::EARTH_SPIRIT_MAGNETIZE));

    // Place a Stone Remnant near magnetized foe -> spreads Magnetize to foe2 within 600u!
    let stone_pos = Vec2 {
        x: pos.x + rules::units(300),
        y: pos.y,
    };
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(stone_pos),)
    );
    fx.step(5);
    assert!(
        fx.has_effect(foe2, EffectId::EARTH_SPIRIT_MAGNETIZE),
        "Stone Remnant must spread Magnetize to nearby enemies"
    );

    // Silence one magnetized unit via Geomagnetic Grip -> propagates to all magnetized enemies!
    let pull_stone = Vec2 {
        x: pos.x + rules::units(280),
        y: pos.y,
    };
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(pull_stone),)
    );
    fx.step(1);
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Pos(pull_stone),
    ));
    fx.step(15);
    assert!(fx.has_effect(fx.foe, EffectId::GEOMAGNETIC_GRIP_SILENCE));
    assert!(
        fx.has_effect(foe2, EffectId::GEOMAGNETIC_GRIP_SILENCE),
        "Magnetize must propagate Geomagnetic Grip silence across magnetized enemies"
    );

    // Magnetize deals periodic Magical DoT.
    let hp0 = fx.hp(fx.foe).to_int();
    fx.step(35);
    assert!(
        fx.hp(fx.foe).to_int() < hp0,
        "Magnetize must deal periodic DoT"
    );
}

#[test]
fn enchant_remnant_scepter_petrify_and_shatter_damage() {
    let mut fx = es_fixture(140);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 0, 1, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);

    // Petrify is visible (not hidden) and unlocked by Scepter.
    let def = bota_core::ability_def(AbilityId::PETRIFY).unwrap();
    assert!(!def.hidden);
    assert!(def.granted_by_scepter);

    let hp0 = fx.hp(fx.foe).to_int();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PETRIFY), Target::Unit(wire_id(fx.foe)),)
    );
    fx.step(10);
    assert!(fx.has_effect(fx.foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY));
    assert!(stats_of(&fx.world, fx.foe).invulnerable);

    // After 2.4s (72 ticks), Enchant Remnant shatters for 450 AoE Magical damage.
    fx.step(75);
    assert!(!fx.has_effect(fx.foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY));
    assert!(
        fx.hp(fx.foe).to_int() < hp0 - 200,
        "Enchant Remnant shatter must deal 450 Magical damage"
    );
}

#[test]
fn enchant_remnant_spends_with_active_bkb_without_petrifying_or_shattering() {
    let mut fx = es_fixture(140);
    grant_scepter(&mut fx.world, fx.hero);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.world.settle();
    fx.use_item(1, 0, Target::None);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let hp = fx.hp(fx.foe);
    fx.cast(0, PETRIFY, Target::Unit(wire_id(fx.foe)));
    fx.step(80);
    assert!(!fx.has_effect(fx.foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY));
    assert!(!stats_of(&fx.world, fx.foe).invulnerable);
    assert!(fx.world.earth_spirit.petrifies.is_empty());
    assert_eq!(fx.hp(fx.foe), hp);
    assert!(fx.world.abilities.get(fx.hero).unwrap().slots[PETRIFY as usize].cooldown > 0);
}

#[test]
fn enchant_remnant_on_stone_applies_cooldown_reduction_once() {
    let mut fx = es_fixture(300);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);
    let at = fx.pos(fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STONE_CALLER), Target::Pos(at))
    );
    fx.world.stats.get_mut(fx.hero).unwrap().cooldown_rate_bp = 8_000;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PETRIFY), Target::Pos(at))
    );
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[PETRIFY as usize].cooldown,
        120
    );
    assert!(fx.world.earth_spirit.stones.is_empty());
}

#[test]
fn boulder_smash_point_fallback_damages_without_slowing() {
    let mut fx = es_fixture(120);
    fx.set_level_and_skills(fx.hero, 1, [1, 0, 0, 1, 0, 0]);
    let at = fx.pos(fx.foe);
    let before = fx.hp(fx.foe);
    fx.cast(0, BOULDER_SMASH, Target::Pos(at));
    fx.step(8);
    assert!(fx.hp(fx.foe) < before);
    assert!(fx.pos(fx.foe).distance_squared(at) > 0);
    assert!(!fx.has_effect(fx.foe, EffectId::BOULDER_SMASH_SLOW));
}

#[test]
fn counterspell_absorbs_and_reflects_unit_boulder_smash() {
    let mut fx = es_fixture(300);
    let enemy = fx.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (120, 0));
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 1, 0, 0]);
    fx.set_level_and_skills(enemy, 10, [0, 0, 4, 0]);
    let index = fx
        .world
        .abilities
        .get(enemy)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == AbilityId::COUNTERSPELL)
        .unwrap();
    fx.world.abilities.get_mut(enemy).unwrap().slots[index].level = 4;
    fx.cast(2, index as u8, Target::None);
    assert!(fx.has_effect(enemy, EffectId::COUNTERSPELL));
    let hp = fx.hp(fx.hero);
    let enemy_hp = fx.hp(enemy);
    fx.cast(0, BOULDER_SMASH, Target::Unit(wire_id(enemy)));
    fx.step(7);
    assert_eq!(fx.hp(enemy), enemy_hp);
    assert!(fx.hp(fx.hero) < hp);
}

#[test]
fn earth_spirit_reset_clears_active_motion_petrify_and_magnetize() {
    let mut fx = es_fixture(140);
    fx.set_level_and_skills(fx.hero, 15, [4, 1, 1, 1, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);
    let pos = fx.pos(fx.hero);
    let foe = fx.foe;
    for (slot, target) in [
        (MAGNETIZE, Target::None),
        (PETRIFY, Target::Unit(wire_id(foe))),
        (STONE_CALLER, Target::Pos(pos + Vec2::from_ints(50, 0))),
        (BOULDER_SMASH, Target::Pos(pos + Vec2::from_ints(400, 0))),
        (STONE_CALLER, Target::Pos(pos + Vec2::from_ints(400, 0))),
        (GEOMAGNETIC_GRIP, Target::Pos(pos + Vec2::from_ints(400, 0))),
        (ROLLING_BOULDER, Target::Pos(pos + Vec2::from_ints(400, 0))),
    ] {
        assert!(fx.world.begin_ability(fx.hero, AbilitySlot(slot), target));
    }
    assert!(!fx.world.earth_spirit.stones.is_empty());
    assert!(!fx.world.earth_spirit.rolls.is_empty());
    assert!(!fx.world.earth_spirit.kicks.is_empty());
    assert!(!fx.world.earth_spirit.pulls.is_empty());
    assert!(!fx.world.earth_spirit.petrifies.is_empty());
    assert!(!fx.world.earth_spirit.magnetize.is_empty());

    let mut first = fx.world.clone();
    let mut second = fx.world.clone();
    for _ in 0..30 {
        first.step();
        second.step();
        assert_eq!(first.hash(), second.hash());
    }
    fx.world.cheats = true;
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(fx.world.earth_spirit.stones.is_empty());
    assert!(fx.world.earth_spirit.rolls.is_empty());
    assert!(fx.world.earth_spirit.kicks.is_empty());
    assert!(fx.world.earth_spirit.pulls.is_empty());
    assert!(fx.world.earth_spirit.petrifies.is_empty());
    assert!(fx.world.earth_spirit.magnetize.is_empty());
    assert!(!fx.has_effect(foe, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY));
    assert!(!fx.has_effect(foe, EffectId::EARTH_SPIRIT_MAGNETIZE));
}

#[test]
fn geomagnetic_grip_refuses_and_cannot_extract_duelist() {
    use bota_proto::{Order, RejectReason};

    let mut fx = es_fixture(2000);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 4, 1, 1, 3]);
    grant_scepter(&mut fx.world, fx.hero);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (700, 0));
    let enemy_lc = fx.spawn_seated(3, Team::Dire, HeroId::LEGION_COMMANDER, (2000, 500));
    fx.set_level_and_skills(enemy_lc, 6, [0, 0, 0, 1, 1]);
    fx.step(1);

    // 1. Mid-pull Duel interruption: start pulling ally, then Duel starts -> pull stops immediately.
    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Unit(wire_id(ally))
    ));
    fx.step(2);
    assert!(!fx.world.earth_spirit.pulls.is_empty());
    let lc_pos = fx.pos(ally) + Vec2::from_ints(100, 0);
    fx.world.transform.get_mut(enemy_lc).unwrap().pos = lc_pos;
    assert!(
        fx.world
            .begin_ability(enemy_lc, AbilitySlot(4), Target::Unit(wire_id(ally)))
    );
    let duel_pos = fx.pos(ally);
    fx.step(3);
    assert!(fx.world.in_duel(ally));
    assert!(
        fx.world.earth_spirit.pulls.is_empty(),
        "active Geomagnetic Grip pull must terminate if Duel begins"
    );
    assert_eq!(fx.pos(ally), duel_pos);

    // 2. Direct unit-targeted Geomagnetic Grip on an allied duelist is refused.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[GEOMAGNETIC_GRIP as usize].cooldown = 0;
    let grip_ally = Order::Cast {
        slot: AbilitySlot(GEOMAGNETIC_GRIP),
        target: Target::Unit(wire_id(ally)),
    };
    assert_eq!(
        fx.world.validate_order(SlotId(0), None, &grip_ally),
        Err(RejectReason::WrongTargetKind),
        "Geomagnetic Grip must refuse Duel-locked ally"
    );
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Unit(wire_id(ally))
    ));
    assert_eq!(fx.pos(ally), duel_pos);

    // 3. Petrified duelist also cannot be gripped (unit or ground target).
    let es_near = duel_pos - Vec2::from_ints(120, 0);
    fx.world.transform.get_mut(fx.hero).unwrap().pos = es_near;
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PETRIFY), Target::Unit(wire_id(ally)))
    );
    assert!(fx.has_effect(ally, EffectId::EARTH_SPIRIT_PETRIFIED));
    assert_eq!(
        fx.world.validate_order(SlotId(0), None, &grip_ally),
        Err(RejectReason::WrongTargetKind),
        "Geomagnetic Grip must refuse petrified duelist"
    );
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Pos(duel_pos)
    ));
    fx.step(3);
    assert_eq!(fx.pos(ally), duel_pos);
}

/// Teaches `unit` only `ability`, at level six: the slot it sits in.
fn learn_only(fx: &mut HeroTestFixture, unit: crate::game::Entity, ability: AbilityId) -> u8 {
    let slots = &fx.world.abilities.get(unit).expect("ability book").slots;
    let at = slots
        .iter()
        .position(|slot| slot.id == ability)
        .expect("ability slot");
    let skills: Vec<u8> = (0..slots.len()).map(|slot| u8::from(slot == at)).collect();
    fx.set_level_and_skills(unit, 6, skills);
    at as u8
}

fn grip_on(ally: crate::game::Entity) -> bota_proto::Order {
    bota_proto::Order::Cast {
        slot: AbilitySlot(GEOMAGNETIC_GRIP),
        target: Target::Unit(wire_id(ally)),
    }
}

#[test]
fn geomagnetic_grip_refuses_and_cannot_extract_an_ally_frozen_in_chronosphere() {
    use bota_proto::RejectReason;

    let mut fx = es_fixture(2000);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 4, 1, 1, 3]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (700, 0));
    let void = fx.spawn_seated(3, Team::Dire, HeroId::FACELESS_VOID, (2000, 500));
    let chronosphere = learn_only(&mut fx, void, AbilityId::CHRONOSPHERE);
    fx.step(1);

    assert!(fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Unit(wire_id(ally))
    ));
    fx.step(2);
    assert!(!fx.world.earth_spirit.pulls.is_empty());
    let dome = fx.pos(ally) + Vec2::from_ints(250, 0);
    fx.world.transform.get_mut(void).unwrap().pos = dome + Vec2::from_ints(100, 0);
    assert!(
        fx.world
            .begin_ability(void, AbilitySlot(chronosphere), Target::Pos(dome))
    );
    fx.step(1);
    assert!(fx.has_effect(ally, EffectId::CHRONOSPHERE_FREEZE));
    assert!(!fx.has_effect(fx.hero, EffectId::CHRONOSPHERE_FREEZE));
    let frozen_at = fx.pos(ally);
    fx.step(3);
    assert!(
        fx.world.earth_spirit.pulls.is_empty(),
        "a pull ends once its ally is frozen in Chronosphere"
    );
    assert_eq!(fx.pos(ally), frozen_at);

    fx.world.abilities.get_mut(fx.hero).unwrap().slots[GEOMAGNETIC_GRIP as usize].cooldown = 0;
    assert_eq!(
        fx.world.validate_order(SlotId(0), None, &grip_on(ally)),
        Err(RejectReason::WrongTargetKind),
        "Geomagnetic Grip refuses an ally frozen in Chronosphere"
    );
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Unit(wire_id(ally))
    ));
    fx.step(3);
    assert_eq!(fx.pos(ally), frozen_at);
}

#[test]
fn geomagnetic_grip_refuses_an_ally_held_in_black_hole() {
    use bota_proto::RejectReason;

    let mut fx = es_fixture(2000);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 4, 1, 1, 3]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (700, 0));
    let enigma = fx.spawn_seated(3, Team::Dire, HeroId::ENIGMA, (1000, 0));
    let black_hole = learn_only(&mut fx, enigma, AbilityId::BLACK_HOLE);
    fx.step(1);

    fx.cast(3, black_hole, Target::Pos(fx.pos(ally)));
    fx.step(15);
    assert!(fx.has_effect(ally, EffectId::ENIGMA_BLACK_HOLE));
    assert_eq!(
        fx.world.validate_order(SlotId(0), None, &grip_on(ally)),
        Err(RejectReason::WrongTargetKind),
        "Geomagnetic Grip refuses an ally held in Black Hole"
    );
    assert!(!fx.world.begin_ability(
        fx.hero,
        AbilitySlot(GEOMAGNETIC_GRIP),
        Target::Unit(wire_id(ally))
    ));
    assert!(fx.world.earth_spirit.pulls.is_empty());
}
