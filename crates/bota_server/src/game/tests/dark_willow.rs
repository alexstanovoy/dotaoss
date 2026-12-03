//! End-to-end simulation tests for Dark Willow (`npc_dota_hero_dark_willow`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, EffectId, Fixed, HeroId, TalentSlot, Target, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Dispel, DispelPower, HitEffect, Modifier, wire_id};

#[test]
fn dark_willow_l1_stats_pixie_dust_and_linked_terrorize_bedlam() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 500);
    let st = stats_of(&f.world, f.hero);

    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(18));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(475));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(1200)));
    assert_eq!(st.attack_time, 1500);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::PIXIE_DUST), 1);

    assert!(!f.world.abilities.get(f.hero).unwrap().can_raise(3, 6));

    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 0, 1, 0]);
    assert!(!f.world.learn(f.hero, 3));
    assert!(f.world.learn(f.hero, 5));
    f.world.abilities.get_mut(f.hero).unwrap().slots[3].level = 0;
    f.step(1);
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::BEDLAM),
        1,
        "Bedlam must level in lockstep with Terrorize"
    );

    assert_eq!(f.world.abilities.get(f.hero).unwrap().points_spent(), 4);

    let (normal_hp, normal_mana) = (
        stats_of(&f.world, f.hero).hp_regen,
        stats_of(&f.world, f.hero).mana_regen,
    );
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    let realm = stats_of(&f.world, f.hero);
    let (realm_hp, realm_mana) = (realm.hp_regen, realm.mana_regen);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    let broken = stats_of(&f.world, f.hero);
    for (normal, realm, broken) in [
        (normal_hp, realm_hp, broken.hp_regen),
        (normal_mana, realm_mana, broken.mana_regen),
    ] {
        assert!((normal.raw - broken.raw * 120 / 100).abs() <= 1);
        assert!((realm.raw - broken.raw * 2).abs() <= 1);
    }
}

#[test]
fn bramble_maze_spawns_8_bushes_roots_and_dots_non_bkb_enemies() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 500);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    // Place enemy directly on the inner cardinal bush (+200 X from center).
    let center = f.mid + Vec2::from_ints(300, 0);
    f.world.transform.get_mut(f.foe).expect("tf").pos = center + Vec2::from_ints(200, 0);
    let hp_before = f.hp(f.foe);

    // Cast L4 Bramble Maze at center.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(center))
    );
    assert_eq!(
        f.world.dark_willow.brambles.len(),
        8,
        "Bramble Maze must spawn 8 bramble bushes"
    );

    // Step past 0.3s arm delay -> enemy is latched, rooted, and takes Magical DoT.
    f.step(25);
    assert!(
        f.has_effect(f.foe, EffectId::BRAMBLE_MAZE_ROOT),
        "Enemy standing on an armed bramble must be latched"
    );
    assert!(
        f.world.rooted(f.foe),
        "Bramble Maze must root latched enemy"
    );
    assert_eq!(
        f.world.dark_willow.brambles.len(),
        7,
        "Latching must consume the triggered bramble bush"
    );

    f.step(40);
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(50),
        "Bramble Maze must deal periodic Magical damage while latched"
    );

    // L20L talent reduces Bramble Maze cooldown from 22s (660 ticks) to 15s (450 ticks).
    f.set_level_and_skills(f.hero, 20, [4, 4, 4, 3, 1, 3]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(4))); // L20L -7s CD
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(center))
    );
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[0].cooldown,
        450,
        "L20L talent must reduce Bramble Maze CD to 15s"
    );
}

#[test]
fn shadow_realm_untargetable_ramping_damage_and_scepter_persistence() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 700);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1, 1]);
    let base_range = stats_of(&f.world, f.hero).attack_range;

    // Cast L4 Shadow Realm (+600 attack range, phased, untargetable, up to 360 Magical bonus dmg).
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    assert!(f.world.is_untargetable(f.hero));
    assert!(stats_of(&f.world, f.hero).phased);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        base_range + Fixed::from_int(600),
        "Shadow Realm must grant +600 attack range"
    );

    // Enemy cannot attack-order Dark Willow while in Shadow Realm.
    assert!(
        !f.world.may_attack_on_order(f.foe, f.hero),
        "Enemies must not be able to target Dark Willow during Shadow Realm"
    );

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    assert_eq!(
        f.world
            .block_cast_target(
                f.foe,
                bota_core::ability_def(AbilityId::CURSED_CROWN).unwrap(),
                Target::Unit(wire_id(f.hero))
            )
            .map(|shield| shield.blocked),
        None
    );
    assert!(f.wears(f.hero, ModifierKind::SpellBlock));

    // Wait 3.0s (90 ticks) for full damage ramp without auto-attacking prematurely, then
    // trigger attack launch + land.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(100)),
    );
    f.step(90);
    let foe_hp_before = f.hp(f.foe);
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    assert!(
        !f.world.is_untargetable(f.hero),
        "Without Scepter, attacking must end Shadow Realm"
    );
    f.step(24);
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(200),
        "Full-charge Shadow Realm attack must deal ~360 Magical damage (pre-MR)"
    );

    // With Aghanim's Scepter, attacking does NOT end Shadow Realm!
    grant_scepter(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    f.step(45);
    let hp_before_scepter = f.hp(f.foe);
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    assert!(
        f.world.is_untargetable(f.hero),
        "With Scepter, attacking must NOT end Shadow Realm"
    );
    f.step(24);
    assert!(f.hp(f.foe) < hp_before_scepter - Fixed::from_int(80));
}

#[test]
fn disjointed_shadow_realm_attack_leaves_no_damage_on_the_next_attack() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1, 1]);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    f.step(90);
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    f.world.disjoint(f.foe);
    let hp_before = f.hp(f.foe);
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    f.step(25);
    let damage = hp_before - f.hp(f.foe);
    assert!(damage > Fixed::ZERO && damage < Fixed::from_int(100));
}

#[test]
fn bramble_maze_damages_a_debuff_immune_target_then_roots_it() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 500);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1, 1]);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    let center = f.mid + Vec2::from_ints(300, 0);
    f.world.transform.get_mut(f.foe).unwrap().pos = center + Vec2::from_ints(200, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(40)),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(center))
    );
    f.step(30);
    assert!(f.has_effect(f.foe, EffectId::BRAMBLE_MAZE_ROOT));
    assert!(!f.world.rooted(f.foe));
    let damage = hp_before - f.hp(f.foe);
    assert!(damage > Fixed::ZERO && damage < Fixed::from_int(40));
    f.step(11);
    assert!(f.world.rooted(f.foe));
}

#[test]
fn cursed_crown_detonates_on_its_resisted_expiry() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1, 1]);
    f.world.stats.get_mut(f.foe).unwrap().status_resist_bp = 2500;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.step(89);
    assert!(!f.world.held(f.foe));
    f.step(1);
    assert!(f.world.held(f.foe));
}

#[test]
fn cursed_crown_delayed_aoe_stun_linkens_and_shard_brambles() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 400);
    f.set_level_and_skills(f.hero, 7, [2, 1, 4, 1, 1, 1]);

    // 1. Cast L4 Cursed Crown (4s = 120 ticks delay, 2.4s stun).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::CURSED_CROWN));
    f.step(60);
    assert!(!f.world.held(f.foe), "Cursed Crown must not stun early");
    f.step(65);
    assert!(
        f.world.held(f.foe),
        "Cursed Crown must stun target after 4.0s delay"
    );

    // 2. Linken's Sphere blocks Cursed Crown.
    f.step(90); // stun expires
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    assert!(
        !f.has_effect(f.foe, EffectId::CURSED_CROWN),
        "Linken's Sphere must block Cursed Crown"
    );

    // 3. Shard: -1.5s CD and spawns 4 brambles even when dispelled early!
    grant_shard(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    let cd = f.world.abilities.get(f.hero).expect("book").slots[2].cooldown;
    assert_eq!(
        cd, 285,
        "Shard must reduce L4 Cursed Crown CD from 11s to 9.5s"
    );

    f.world.dark_willow.brambles.clear();
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.step(2);
    assert_eq!(
        f.world.dark_willow.brambles.len(),
        4,
        "Shard Cursed Crown must spawn 4 brambles when dispelled early"
    );
}

#[test]
fn bedlam_and_terrorize_mutually_exclusive_fountain_fear_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 200);
    f.set_level_and_skills(f.hero, 18, [1, 1, 1, 3, 1, 3]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    // 1. Cast L3 Bedlam (150 Magical dmg per 0.25s zap).
    let foe_hp_before = f.hp(f.foe);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    assert!(f.has_effect(f.hero, EffectId::DARK_WILLOW_BEDLAM));

    // Mutually exclusive: cannot cast Terrorize while Bedlam is active!
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Pos(foe_pos)),
        "Terrorize must be refused while Bedlam is active"
    );

    f.step(40);
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(200),
        "Bedlam must rapidly zap nearby enemies for Magical damage"
    );

    // 2. End Bedlam, learn L25L (+500 Terrorize impact damage) and cast Terrorize.
    f.world.dark_willow.bedlams.clear();
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3, 1, 3]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(6))); // L25L +500 impact dmg
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    let hp_before_terror = f.hp(f.foe);
    let dire_fountain = f.world.map.fountains[1];
    let dist_before = f
        .world
        .pos(f.foe)
        .expect("foe pos")
        .distance_squared(dire_fountain);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Pos(foe_pos))
    );
    // Mutually exclusive: cannot cast Bedlam while Terrorize wisp is out!
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[3].cooldown = 0;
    }
    assert!(
        !f.world.begin_ability(f.hero, AbilitySlot(3), Target::None),
        "Bedlam must be refused while Terrorize wisp is out"
    );

    // Wait for wisp to arrive and fear enemy toward Dire fountain.
    f.step(30);
    assert!(
        f.has_effect(f.foe, EffectId::DARK_WILLOW_FEAR),
        "Terrorize must apply fear debuff"
    );
    assert!(
        f.hp(f.foe) < hp_before_terror - Fixed::from_int(250),
        "L25L Terrorize must deal 500 Magical impact damage"
    );
    let dist_after = f
        .world
        .pos(f.foe)
        .expect("foe pos")
        .distance_squared(dire_fountain);
    assert!(
        dist_after < dist_before,
        "Terrorize fear must force enemy to flee toward their own fountain"
    );
}

#[test]
fn dark_willow_teardown_and_reset_cleans_all_state() {
    let mut f = HeroTestFixture::new(HeroId::DARK_WILLOW, 300);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1, 3]);
    let center = f.world.pos(f.foe).expect("foe pos");

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(center))
    );
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    assert!(!f.world.dark_willow.brambles.is_empty());
    assert!(!f.world.dark_willow.shadow_realms.is_empty());
    assert!(!f.world.dark_willow.bedlams.is_empty());

    f.world.teardown_dark_willow(f.hero, true);
    assert!(f.world.dark_willow.brambles.is_empty());
    assert!(f.world.dark_willow.shadow_realms.is_empty());
    assert!(f.world.dark_willow.cursed_crowns.is_empty());
    assert!(f.world.dark_willow.bedlams.is_empty());
    assert!(f.world.owned_effects.records.terrorizes.is_empty());
}
