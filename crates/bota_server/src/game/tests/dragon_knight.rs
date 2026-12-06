//! End-to-end tests for Dragon Knight (`npc_dota_hero_dragon_knight`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};

fn set_dk_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::BREATHE_FIRE => q,
                    Ab::DRAGON_TAIL => w,
                    Ab::WYRMS_WRATH => e,
                    Ab::ELDER_DRAGON_FORM => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn dragon_knight_spawn_stats_and_dragon_blood_innate() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(14));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(18));
    // Base armor (0) + AGI armor (14/6 = 2.333) + L1 Dragon Blood (2.0 + 0.5 = 2.5) = 4.833
    let close = |armor: Fixed, expected: f32| (armor.to_f32() - expected).abs() < 1e-3;
    assert!(close(s1.armor, 14.0 / 6.0 + 2.5), "{}", s1.armor);
    assert_eq!(f.world.carried_level(f.hero, Ab::DRAGON_BLOOD), 1);

    // Level 10 increases Dragon Blood to 2.0 + 0.5 * 10 = 7.0 armor and 7.0 HP regen.
    set_dk_skills(&mut f, 10, 0, 0, 0, 0);
    let s10 = f.world.stats.get(f.hero).copied().unwrap();
    let agility = s10.attributes.agility.to_f32();
    assert!(close(s10.armor, agility / 6.0 + 7.0), "{}", s10.armor);

    // Break disables Dragon Blood armor and HP regen.
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::BREATHE_FIRE, Some(90));
    f.world.ensure_stats(f.hero);
    let s_broken = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s10.armor - s_broken.armor, Fixed::from_int(7));
}

#[test]
fn breathe_fire_cone_damage_attack_damage_reduction_and_talent() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 300);
    set_dk_skills(&mut f, 7, 4, 0, 0, 0);
    let foe_pos = f.pos(f.foe);
    let foe_dmg_before = f.world.stats.get(f.foe).unwrap().damage;
    let hp_before = f.hp(f.foe);

    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(25);

    assert!(f.hp(f.foe) < hp_before);
    assert!(f.has_effect(f.foe, Ef::BREATHE_FIRE_REDUCTION));
    let foe_dmg_after = f.world.stats.get(f.foe).unwrap().damage;
    // 32% total attack damage reduction at L4.
    assert!(foe_dmg_after < foe_dmg_before);

    // L20 Left Talent (+180 Breathe Fire Damage) and 7.42 BKB AoE Magical damage rules.
    set_dk_skills(&mut f, 20, 4, 0, 0, 0);
    learn_slot(&mut f.world, f.hero, 4);
    let bkb_foe = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (200, 0));
    f.world.apply_ability_mod(
        bkb_foe,
        Mk::SpellImmunity,
        Some(bkb_foe),
        Ab::BREATHE_FIRE,
        Some(300),
    );
    f.world.ensure_stats(bkb_foe);
    let bkb_hp_before = f.hp(bkb_foe);
    let bkb_dmg_before = f.world.stats.get(bkb_foe).unwrap().damage;
    let bkb_pos = f.pos(bkb_foe);
    assert!(f.world.cast_breathe_fire(f.hero, 3, Target::Pos(bkb_pos)));
    f.step(20);
    assert!(f.hp(bkb_foe) < bkb_hp_before);
    assert_eq!(f.world.stats.get(bkb_foe).unwrap().damage, bkb_dmg_before);
}

#[test]
fn dragon_tail_melee_and_elder_dragon_form_projectile_bkb_and_linkens() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 140);
    set_dk_skills(&mut f, 7, 0, 4, 4, 1);
    let hp_before = f.hp(f.foe);

    // Melee form: instant stun and Magical damage at 150 cast range.
    // Also spawn a secondary BKB'd enemy within the Wyrm's Wrath-widened AoE (50 + 100 = 150u)
    // to verify P1 #1: melee AoE Dragon Tail deals Magical damage through BKB while stun is suppressed.
    let bkb_side = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (140, 80));
    f.world.apply_ability_mod(
        bkb_side,
        Mk::SpellImmunity,
        Some(bkb_side),
        Ab::DRAGON_TAIL,
        Some(300),
    );
    f.world.ensure_stats(bkb_side);
    let bkb_side_hp_before = f.hp(bkb_side);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(2);
    assert!(f.hp(f.foe) < hp_before);
    assert!(f.world.held(f.foe));
    assert!(f.hp(bkb_side) < bkb_side_hp_before);
    assert!(!f.world.held(bkb_side));

    // Linken's Sphere blocks melee Dragon Tail.
    f.step(90);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.step(1);
    let hp_linkens = f.hp(f.foe);
    assert!(
        f.world
            .cast_dragon_tail(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    assert!(f.hp(f.foe) >= hp_linkens);
    assert!(!f.world.held(f.foe));

    // In Elder Dragon Form: cast range increases from 150 to 500 and launches a projectile.
    let far_foe = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (450, 0));
    f.cast(0, 5, Target::None);
    f.step(1);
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
    let far_hp_before = f.hp(far_foe);
    assert!(
        f.world
            .cast_dragon_tail(f.hero, 3, Target::Unit(wire_id(far_foe)))
    );
    assert_eq!(f.hp(far_foe), far_hp_before);
    f.step(15);
    assert!(f.hp(far_foe) < far_hp_before);
    assert!(f.world.held(far_foe));

    // P0 #3 regression: Elder Dragon Form ranged Dragon Tail projectile deals Magical damage
    // to a BKB'd enemy while keeping the stun dormantly suppressed by Debuff Immunity.
    let bkb_ranged = f.spawn_seated(4, Team::Dire, HeroId::LION, (400, -150));
    f.world.apply_ability_mod(
        bkb_ranged,
        Mk::SpellImmunity,
        Some(bkb_ranged),
        Ab::DRAGON_TAIL,
        Some(300),
    );
    f.world.ensure_stats(bkb_ranged);
    f.world.refresh_sight();
    let bkb_ranged_hp = f.hp(bkb_ranged);
    assert!(
        f.world
            .cast_dragon_tail(f.hero, 3, Target::Unit(wire_id(bkb_ranged)))
    );
    f.step(15);
    assert!(f.hp(bkb_ranged) < bkb_ranged_hp);
    assert!(!f.world.held(bkb_ranged));
}

#[test]
fn wyrms_wrath_bonus_aoe_and_magical_attack_damage_and_l25_talent() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 140);
    assert_eq!(f.world.aoe_bonus_of(f.hero), 0);

    set_dk_skills(&mut f, 7, 0, 0, 4, 0);
    assert_eq!(f.world.aoe_bonus_of(f.hero), 100);

    // L25 Left Talent (+50% Wyrm's Wrath Values, slot 6) increases bonus_aoe to 150.
    set_dk_skills(&mut f, 25, 0, 0, 4, 0);
    learn_slot(&mut f.world, f.hero, 6);
    assert_eq!(f.world.aoe_bonus_of(f.hero), 150);

    // Attacking an enemy deals Wyrm's Wrath bonus Magical damage.
    let hp_before = f.hp(f.foe);
    f.world.set_target(f.hero, f.foe);
    f.step(25);
    assert!(f.hp(f.foe) < hp_before - Fixed::from_int(100));
}

#[test]
fn fireball_shard_unlock_order_cast_ground_zone_lingering_burn_and_zone_cap() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 350);
    let foe_pos = f.pos(f.foe);

    // Fireball is the Shard's ability: Dota's bar shows it only once the Shard is bought, and
    // no button of the bar casts it before.
    let fireball_def = bota_core::ability_def(Ab::FIREBALL).unwrap();
    assert!(fireball_def.granted_by_shard);
    assert!(!fireball_def.hidden);
    assert!(!super::hero_harness::bar_of(&f.world, f.hero).contains(&Ab::FIREBALL));
    assert_eq!(f.world.carried_level(f.hero, Ab::FIREBALL), 0);

    super::hero_harness::purchase_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, Ab::FIREBALL), 1);
    assert!(super::hero_harness::bar_of(&f.world, f.hero).contains(&Ab::FIREBALL));

    // Cast Fireball via real Order::Cast on slot 3.
    let hp_before = f.hp(f.foe);
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(25);
    assert!(f.hp(f.foe) < hp_before);
    assert!(f.has_effect(f.foe, Ef::FIREBALL_BURN));

    // Move enemy outside the 275-radius Fireball zone; burn lingers for 2.0s.
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(1200, 0);
    let hp_outside = f.hp(f.foe);
    f.step(35);
    assert!(f.hp(f.foe) < hp_outside);
    f.step(40);
    assert!(!f.has_effect(f.foe, Ef::FIREBALL_BURN));

    // Per-owner cap of 4 active Fireball ground zones.
    let dk_pos = f.pos(f.hero);
    for x in [100, 150, 200, 250, 300] {
        let spot = dk_pos + Vec2::from_ints(x, 0);
        assert!(f.world.cast_fireball(f.hero, 0, Target::Pos(spot)));
    }
    let count = f
        .world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|z| z.owner == f.hero && z.ability == Ab::FIREBALL)
        .count();
    assert_eq!(count, 4);
}

#[test]
fn elder_dragon_form_levels_corrosive_on_buildings_splash_frost_and_scepter_black_dragon() {
    let mut f = HeroTestFixture::new(HeroId::DRAGON_KNIGHT, 450);
    set_dk_skills(&mut f, 18, 0, 0, 0, 3);
    let armor_melee = f.world.stats.get(f.hero).unwrap().armor;
    let ms_melee = f.world.stats.get(f.hero).unwrap().move_speed;
    let range_melee = f.world.stats.get(f.hero).unwrap().attack_range;
    assert!(
        f.world
            .stats
            .get(f.hero)
            .unwrap()
            .projectile_speed
            .is_none()
    );

    // Grant Aghanim's Scepter for L4 Black Dragon (+40 MS, +350 range, +20% MR, free pathing,
    // 100% splash in 350 radius, Corrosive Breath, Frost Breath, 1.5x Dragon Blood).
    grant_scepter(&mut f.world, f.hero);
    f.cast(0, 5, Target::None);
    f.step(1);
    assert!(f.has_effect(f.hero, Ef::ELDER_DRAGON_FORM));

    let s_dragon = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s_dragon.projectile_speed, Some(Fixed::from_int(900)));
    assert_eq!(s_dragon.attack_range, range_melee + Fixed::from_int(350));
    assert_eq!(s_dragon.move_speed, ms_melee + Fixed::from_int(40));
    assert!(s_dragon.armor > armor_melee);
    assert!(s_dragon.unobstructed_movement);

    // Spawn a secondary enemy within 350 splash radius of primary target.
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 200));
    let hp2_before = f.hp(foe2);
    f.world.set_target(f.hero, f.foe);
    f.step(40);

    // Both primary and splashed target receive physical damage, Corrosive Breath DoT, and Frost Breath slow.
    assert!(f.hp(foe2) < hp2_before);
    assert!(f.has_effect(f.foe, Ef::CORROSIVE_BREATH_DOT));
    assert!(f.has_effect(f.foe, Ef::FROST_BREATH_SLOW));
    assert!(f.has_effect(foe2, Ef::CORROSIVE_BREATH_DOT));
    assert!(f.has_effect(foe2, Ef::FROST_BREATH_SLOW));

    // Corrosive Breath ticks every 1.0s (30 ticks).
    f.world.set_order(f.hero, crate::game::UnitOrder::Hold);
    let hp_dot_before = f.hp(f.foe);
    f.step(r::TICKS_PER_SECOND);
    assert!(f.hp(f.foe) < hp_dot_before);

    // P2 #5 regression: attacking an enemy structure in Elder Dragon Form applies Corrosive Breath
    // DoT to the structure while skipping Frost Breath slow.
    let tower_pos = f.mid + Vec2::from_ints(350, 0);
    let tower = f
        .world
        .spawn_unit(bota_core::tower_def(1), Team::Dire, tower_pos);
    f.world.refresh_stats();
    f.world.refresh_sight();
    super::hero_harness::push_attack_hit(&mut f.world, f.hero, tower, 100);
    assert!(f.has_effect(tower, Ef::CORROSIVE_BREATH_DOT));
    assert!(!f.has_effect(tower, Ef::FROST_BREATH_SLOW));
}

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
    assert!(f.world.cast_elder_dragon_form(f.hero, 2));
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
            .cast_dragon_tail(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(15);
    assert!(f.hp(f.foe) < hp_before);
    assert!(f.world.held(f.foe));
}
