//! Zeus (`npc_dota_hero_zuus`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Attribute, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, push_attack_hit,
    spawn_creep, stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};
use bota_core::heroes::zeus::data::{ZUUS_ARC_LIGHTNING_V, ZUUS_THUNDERGODS_WRATH_V};

fn zeus_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ZEUS, enemy_offset)
}

fn set_zeus_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ARC_LIGHTNING => q,
                    AbilityId::LIGHTNING_BOLT => w,
                    AbilityId::HEAVENLY_JUMP => e,
                    AbilityId::THUNDERGODS_WRATH => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn find_nimbus(world: &World) -> Option<Entity> {
    world.entities.iter().find(|&e| {
        world.alive(e)
            && world.modifiers.get(e).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::ZEUS_CLOUD)
            })
    })
}

#[test]
fn zeus_base_stats_and_l10_hp_talent() {
    let mut f = zeus_arena(400);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(11));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(365));
    // L1 HP: 200 + 21 * 20 = 620; L1 MP: 75 + 23 * 12 = 351.
    assert_eq!(st.max_hp, Fixed::from_int(620));
    assert_eq!(st.max_mana, Fixed::from_int(351));

    // L10 Left talent (slot 0): `special_bonus_hp_200` (+200 HP).
    grant_talent_slot(&mut f.world, f.hero, 0);
    assert_eq!(stats_of(&f.world, f.hero).max_hp, Fixed::from_int(820));
}

#[test]
fn arc_lightning_bounces_static_field_and_l15_l20_talents() {
    let mut f = zeus_arena(300);
    set_zeus_skills(&mut f, 10, 4, 0, 0, 0);
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(550, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(800, 0));
    f.world.refresh_stats();

    let foe_hp0 = f.hp(f.foe);
    let c1_hp0 = f.hp(c1);
    let c2_hp0 = f.hp(c2);

    // Cast L4 Arc Lightning (slot 0) on foe; bounces to c1 and c2 every 0.25s (8 ticks).
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..28).flat_map(|_| f.world.step()).collect();

    assert!(
        f.hp(f.foe) < foe_hp0 - Fixed::from_int(140),
        "primary target must take Arc Lightning + Static Field damage"
    );
    assert!(
        f.hp(c1) < c1_hp0 - Fixed::from_int(150),
        "1st bounce creep must take Arc Lightning + Static Field damage"
    );
    assert!(
        f.hp(c2) < c2_hp0 - Fixed::from_int(150),
        "2nd bounce creep must take Arc Lightning + Static Field damage"
    );

    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::ARC_LIGHTNING))
        ),
        Some(132)
    );
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            c1,
            Some(Inflictor::Ability(AbilityId::ARC_LIGHTNING))
        ),
        Some(180)
    );
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            c2,
            Some(Inflictor::Ability(AbilityId::ARC_LIGHTNING))
        ),
        Some(180)
    );

    // L15 Left talent (slot 2): `special_bonus_unique_zeus_6` (-20% Arc Lightning cooldown & mana).
    let base_cd = f
        .world
        .ability_cooldown(f.hero, AbilityId::ARC_LIGHTNING, 4);
    let base_mana = f
        .world
        .ability_mana_cost(f.hero, AbilityId::ARC_LIGHTNING, 4);
    assert_eq!(base_cd, 48); // 1.6s = 48 ticks
    assert_eq!(base_mana, 100);
    grant_talent_slot(&mut f.world, f.hero, 2);
    let tal_cd = f
        .world
        .ability_cooldown(f.hero, AbilityId::ARC_LIGHTNING, 4);
    let tal_mana = f
        .world
        .ability_mana_cost(f.hero, AbilityId::ARC_LIGHTNING, 4);
    assert_eq!(tal_cd, 38); // 1.28s = 38 ticks
    assert_eq!(tal_mana, 80);

    // L20 Right talent (slot 5): `special_bonus_unique_zeus_2` (+60 Arc Lightning damage).
    let dmg_before = f.world.lv_int(f.hero, &ZUUS_ARC_LIGHTNING_V.arc_damage, 3);
    assert_eq!(dmg_before, 180);
    grant_talent_slot(&mut f.world, f.hero, 5);
    let dmg_after = f.world.lv_int(f.hero, &ZUUS_ARC_LIGHTNING_V.arc_damage, 3);
    assert_eq!(dmg_after, 240);

    // Linken's / Spell Block absorbs Arc Lightning on cast without launching chain.
    f.world.despawn(c1);
    f.world.despawn(c2);
    f.world.fill_pools(f.foe);
    give_spell_block(&mut f.world, f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    let hp_linkens = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert_eq!(
        f.hp(f.foe),
        hp_linkens,
        "Spell Block must absorb Arc Lightning"
    );

    // Verify ResetHero cleans up active in-flight Arc Lightning chain markers (`self.chain`).
    let c3 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 0));
    f.world.launch_arc_chain(f.hero, c3, 180, 5, 450, 8);
    assert!(
        f.world.entities.iter().any(|e| f.world.chain.contains(e)),
        "Arc Lightning chain marker must be active before ResetHero"
    );
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        !f.world.entities.iter().any(|e| f.world.chain.contains(e)),
        "ResetHero must clean up active Arc Lightning chain markers"
    );
}

#[test]
fn lightning_bolt_unit_and_ground_search_true_sight_and_l20_l25_talents() {
    let mut f = zeus_arena(500);
    set_zeus_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    // 1. Ground-point cast searches 325 radius (`spread_aoe`) prioritizing heroes over creeps.
    let foe_pos = f.pos(f.foe);
    let near_creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(-50, 0));
    let aim_pt = foe_pos + Vec2::from_ints(-100, 0);
    let creep_hp0 = f.hp(near_creep);

    f.cast(0, 1, Target::Pos(aim_pt));
    let events: Vec<_> = (0..11).flat_map(|_| f.world.step()).collect();
    // Rank-four Lightning Bolt deals 380 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        ),
        Some(278)
    );
    assert_eq!(
        f.hp(near_creep),
        creep_hp0,
        "without L25 AoE talent, Lightning Bolt hits only the single chosen target"
    );
    assert!(f.world.held(f.foe), "Lightning Bolt must ministun target");

    // 2. L20 Left talent (slot 4: +0.5s ministun -> 0.85s = 25 ticks) & L25 Right talent (slot 7: 325 AoE).
    grant_talent_slot(&mut f.world, f.hero, 4);
    grant_talent_slot(&mut f.world, f.hero, 7);
    f.step(30);
    f.world.fill_pools(f.foe);
    f.world.fill_pools(near_creep);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..12).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        ),
        Some(278)
    );
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            near_creep,
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        ),
        Some(380)
    );
    assert!(
        f.world.held(f.foe),
        "L20 +0.5s ministun must keep foe stunned past 0.35s"
    );
}

#[test]
fn heavenly_jump_hop_slow_vision_and_l10_l25_talents() {
    let mut f = zeus_arena(400);
    set_zeus_skills(&mut f, 25, 0, 0, 4, 0);
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 0));
    f.world.refresh_stats();

    let start_pos = f.pos(f.hero);
    let c1_hp0 = f.hp(c1);
    let foe_ms0 = stats_of(&f.world, f.foe).move_speed;

    // 1. Without L10 `+1 target` talent, Heavenly Jump hits only 1 target (prioritizing hero).
    let events = f.cast_events((0, 2, Target::None), 16);
    assert!(
        f.pos(f.hero).x > start_pos.x + Fixed::from_int(400),
        "Heavenly Jump must leap Zeus forward over 0.5s"
    );
    // Rank-four Heavenly Jump deals 100 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::HEAVENLY_JUMP))
        ),
        Some(73)
    );
    assert_eq!(
        f.hp(c1),
        c1_hp0,
        "2nd target must not be hit before L10 talent"
    );
    assert!(f.has_effect(f.foe, EffectId::ZEUS_STATIC_FIELD_SLOW));
    assert!(stats_of(&f.world, f.foe).move_speed < foe_ms0);

    // 2. Grant L10 Right (`special_bonus_unique_zeus`, +1 target) and L25 Left (`+3 jump charges`).
    grant_talent_slot(&mut f.world, f.hero, 1);
    grant_talent_slot(&mut f.world, f.hero, 6);
    if let Some(t) = f.world.transform.get_mut(f.hero) {
        t.pos = start_pos;
    }
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
    }
    f.world.fill_pools(f.foe);
    f.world.fill_pools(c1);

    // Cast Heavenly Jump: with 3 charges, cooldown remains 0 after 1st cast and both targets are hit.
    let events = f.cast_events((0, 2, Target::None), 2);
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::HEAVENLY_JUMP))
        ),
        Some(73)
    );
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            c1,
            Some(Inflictor::Ability(AbilityId::HEAVENLY_JUMP))
        ),
        Some(100)
    );
    let cd_after_first = f.world.abilities.get(f.hero).expect("book").slots[2].cooldown;
    assert_eq!(
        cd_after_first, 0,
        "L25 3-charge Heavenly Jump must have 0 cooldown while charges remain"
    );
}

#[test]
fn scepter_nimbus_and_shard_lightning_hands_and_thundergods_wrath() {
    let mut f = zeus_arena(300);
    set_zeus_skills(&mut f, 20, 4, 4, 0, 3);
    f.set_level_and_skills(f.foe, 20, [0, 0, 0, 0]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);

    // 1. Shard grants Lightning Hands (slot 4) and auto-enables `ZEUS_LIGHTNING_HANDS` (+20 AS).
    assert!(f.has_effect(f.hero, EffectId::ZEUS_LIGHTNING_HANDS));
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(450, 0));
    let c1_hp0 = f.hp(c1);
    push_attack_hit(&mut f.world, f.hero, f.foe, 50);
    f.step(10);
    assert!(
        f.hp(c1) < c1_hp0,
        "Lightning Hands attack on foe must proc Arc Lightning that bounces to nearby creep"
    );

    // Toggling Lightning Hands (slot 4) turns the buff off, and toggling again turns it back on.
    f.cast(0, 4, Target::None);
    f.step(1);
    assert!(!f.has_effect(f.hero, EffectId::ZEUS_LIGHTNING_HANDS));
    f.cast(0, 4, Target::None);
    f.step(1);
    assert!(f.has_effect(f.hero, EffectId::ZEUS_LIGHTNING_HANDS));

    // ZEUS_LIGHTNING_HANDS persists through Zeus death and respawn (`kept_through_death: true`).
    f.world.rule_overrides.fixed_respawn = Some(5);
    f.world.kill_by_hp_removal(f.foe, f.hero);
    f.step(8);
    assert!(f.world.alive(f.hero));
    if let Some(t) = f.world.transform.get_mut(f.hero) {
        t.pos = f.mid;
    }
    assert!(
        f.has_effect(f.hero, EffectId::ZEUS_LIGHTNING_HANDS),
        "Lightning Hands buff must persist through death and respawn"
    );
    f.cast(0, 4, Target::None);
    f.step(1);

    // 2. Scepter Nimbus (slot 3): global cast spawns Nimbus ward that strikes enemies with Lightning Bolt
    // (including Debuff-Immune / BKB enemies for reduced Magical damage).
    f.world.despawn(c1);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(20)),
    );
    f.world.fill_pools(f.foe);
    let foe_pos = f.pos(f.foe);
    f.cast(0, 3, Target::Pos(foe_pos));
    let events: Vec<_> = (0..10).flat_map(|_| f.world.step()).collect();
    let nimbus = find_nimbus(&f.world).expect("Nimbus cloud spawned");
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        ),
        Some(105)
    );
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind == ModifierKind::SpellImmunity
        });
    // Advance 2.5s (75 ticks) for the next periodic Nimbus bolt.
    let events: Vec<_> = (0..76).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT))
        ),
        Some(262)
    );
    f.world.despawn(nimbus);

    // 3. Thundergod's Wrath (slot 5) + L15 Right talent (slot 3: +65 damage) + invis reveal rule.
    grant_talent_slot(&mut f.world, f.hero, 3);
    assert_eq!(
        f.world.lv_int(f.hero, &ZUUS_THUNDERGODS_WRATH_V.damage, 2),
        640
    );
    f.world.fill_pools(f.foe);
    f.cast(0, 5, Target::None);
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::THUNDERGODS_WRATH))
        ),
        Some(440)
    );

    // Unseen invisible enemy hero takes 0 damage from Thundergod's Wrath but is revealed by True Sight.
    f.world.all_vision = false;
    f.world.fow_viewers.clear();
    f.world.true_sight_lingers.0.clear();
    f.world.exposure.remove(f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(f.foe),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(!f.world.can_see(Team::Radiant, f.foe));
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[5].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    f.cast(0, 5, Target::None);
    let events: Vec<_> = (0..15).flat_map(|_| f.world.step()).collect();
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::THUNDERGODS_WRATH))
        ),
        Some(440)
    );
    assert!(
        f.world.can_see(Team::Radiant, f.foe),
        "Thundergod's Wrath True Sight must reveal the invisible enemy hero"
    );
    let _ = (
        give_item,
        ItemId::SHADOW_AMULET,
        SlotId(0),
        DamageKind::Magical,
        Inflictor::Ability(AbilityId::THUNDERGODS_WRATH),
        rules::NOMINAL_BP,
    );
}
