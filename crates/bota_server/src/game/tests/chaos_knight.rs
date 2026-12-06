//! Chaos Knight (`npc_dota_hero_chaos_knight`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target,
    Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const CHAOS_BOLT: u8 = 0;
const REALITY_RIFT: u8 = 1;
const ARMAGEDDON: u8 = 3;
const PHANTASM: u8 = 4;
const ARMAGEDDON_END: u8 = 5;

fn ck_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::CHAOS_KNIGHT, enemy_offset)
}

fn cast_ck(fx: &mut HeroTestFixture, hero: Entity, slot: u8, target: Target) -> bool {
    fx.world.begin_ability(hero, AbilitySlot(slot), target)
}

fn clear_cds(fx: &mut HeroTestFixture, hero: Entity) {
    if let Some(book) = fx.world.abilities.get_mut(hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
}

fn set_ck_skills(fx: &mut HeroTestFixture, hero: Entity, level: u8, q: u8, w: u8, e: u8, r: u8) {
    fx.world.level.insert(hero, crate::game::Level(level));
    if let Some(book) = fx.world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.level = match slot.id {
                AbilityId::CHAOS_BOLT => q,
                AbilityId::REALITY_RIFT => w,
                AbilityId::CHAOS_STRIKE => e,
                AbilityId::PHANTASM => r,
                AbilityId::ARMAGEDDON | AbilityId::ARMAGEDDON_END => 1,
                _ => slot.level,
            };
        }
    }
    fx.world.refresh_stats();
    if let Some(s) = fx.world.stats.get(hero).copied() {
        if let Some(h) = fx.world.health.get_mut(hero) {
            h.hp = s.max_hp;
        }
        if let Some(m) = fx.world.mana.get_mut(hero) {
            m.mana = s.max_mana;
        }
    }
}

fn ck_illusions(fx: &HeroTestFixture, owner: Entity) -> Vec<Entity> {
    fx.world
        .entities
        .iter()
        .filter(|&e| fx.world.illusion.get(e).is_some_and(|i| i.owner() == owner))
        .collect()
}

#[test]
fn chaos_knight_base_stats_and_armageddon_innate() {
    let mut fx = ck_fixture(300);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(24));
    assert_eq!(s1.attributes.agility, Fixed::from_int(18));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(s1.move_speed, Fixed::from_int(325));
    assert_eq!(s1.attack_time, 1700);
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // Passive Armageddon builds movement speed while moving and drains when stationary.
    let start_pos = fx.pos(fx.hero);
    let dest = Vec2 {
        x: start_pos.x + Fixed::from_int(600),
        y: start_pos.y,
    };
    fx.world
        .set_order(fx.hero, crate::game::UnitOrder::Move { pos: dest });
    fx.step(30);
    assert!(
        stats_of(&fx.world, fx.hero).move_speed > s1.move_speed,
        "Armageddon passive should build bonus movespeed while moving"
    );
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.step(30);
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_int(325),
        "Armageddon passive speed should drain back to base when stationary"
    );

    let hero = fx.hero;
    set_ck_skills(&mut fx, hero, 6, 0, 0, 0, 1);
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    fx.step(20);

    // 7.42 Armageddon has a one-second stationary preparation. Stop launches it early.
    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);
    let hero = fx.hero;
    assert!(cast_ck(&mut fx, hero, ARMAGEDDON, Target::Pos(foe_pos)));
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_WINDUP));
    let cast_at = fx.pos(hero);
    fx.step(rules::TICKS_PER_SECOND - 1);
    assert_eq!(fx.pos(hero), cast_at);
    assert_eq!(fx.hp(fx.foe), hp_before);
    fx.order(
        0,
        bota_proto::Order::Move {
            target: Target::None,
        },
    );
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
    fx.step(15);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Armageddon charge should strike enemy within hit_radius"
    );
    assert!(cast_ck(&mut fx, hero, ARMAGEDDON_END, Target::None));
    assert!(!fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
}

#[test]
fn chaos_knight_chaos_bolt_inverse_scaling_bkb_linkens_shard_and_talents() {
    let mut fx = ck_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ck_skills(&mut fx, hero, 15, 4, 0, 0, 2);

    // Cast Chaos Bolt at foe: deals Magical damage and applies Stun on impact.
    let hp0 = fx.hp(foe);
    assert!(cast_ck(
        &mut fx,
        hero,
        CHAOS_BOLT,
        Target::Unit(wire_id(foe))
    ));
    fx.step(20);
    assert!(fx.hp(foe) < hp0, "Chaos Bolt must deal Magical damage");
    assert!(
        fx.has_effect(foe, EffectId::STUNNED),
        "Chaos Bolt must stun"
    );

    // 7.42 BKB: Magical damage still lands (mitigated by BKB +60% MR), stun is blocked.
    fx.world.dispel(foe, Dispel::Debuffs, DispelPower::Strong);
    clear_cds(&mut fx, hero);
    super::support::put_from(&mut fx.world, foe, ModifierKind::SpellImmunity, foe, 60);
    fx.world.refresh_stats();
    let hp_bkb = fx.hp(foe);
    assert!(cast_ck(
        &mut fx,
        hero,
        CHAOS_BOLT,
        Target::Unit(wire_id(foe))
    ));
    fx.step(20);
    assert!(
        fx.hp(foe) < hp_bkb,
        "7.42 Chaos Bolt Magical damage must hit BKB'd target"
    );
    assert!(
        !fx.world.held(foe),
        "Chaos Bolt stun must be suppressed while BKB is active"
    );

    // Linken's Sphere blocks Chaos Bolt on impact.
    fx.world
        .remove_modifiers_where(foe, crate::game::RemovalReason::Expired, |h| {
            h.kind == ModifierKind::SpellImmunity || h.kind.effect_id() == EffectId::STUNNED
        });
    give_item(&mut fx.world, foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.world.set_order(hero, crate::game::UnitOrder::Stand);
    fx.world.set_order(foe, crate::game::UnitOrder::Stand);
    fx.world.refresh_stats();
    clear_cds(&mut fx, hero);
    let hp_linken = fx.hp(foe);
    assert!(cast_ck(
        &mut fx,
        hero,
        CHAOS_BOLT,
        Target::Unit(wire_id(foe))
    ));
    fx.step(20);
    assert!(
        fx.hp(foe) >= hp_linken,
        "Linken's must block Chaos Bolt (hp before={hp_linken}, after={})",
        fx.hp(foe)
    );
    assert!(!fx.has_effect(foe, EffectId::STUNNED));

    // Aghanim's Shard spawns a Phantasm illusion attacking the target on Chaos Bolt impact.
    grant_shard(&mut fx.world, hero);
    clear_cds(&mut fx, hero);
    assert!(cast_ck(
        &mut fx,
        hero,
        CHAOS_BOLT,
        Target::Unit(wire_id(foe))
    ));
    fx.step(20);
    assert_eq!(
        ck_illusions(&fx, hero).len(),
        1,
        "Shard Chaos Bolt must spawn 1 Phantasm illusion"
    );

    // L15 talent (slot 3): Chaos Bolt cooldown -3s (10s -> 7s = 210 ticks).
    let cd_before = fx.world.ability_cooldown(hero, AbilityId::CHAOS_BOLT, 4);
    assert!(fx.world.learn_talent(hero, TalentSlot(3)));
    let cd_after = fx.world.ability_cooldown(hero, AbilityId::CHAOS_BOLT, 4);
    assert_eq!(
        cd_before - cd_after,
        90,
        "L15 talent must cut Chaos Bolt CD by 3s"
    );
}

#[test]
fn chaos_knight_reality_rift_pull_illusions_armor_and_bkb_talent() {
    let mut fx = ck_fixture(550);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ck_skills(&mut fx, hero, 20, 4, 4, 4, 3);

    // Spawn Phantasm illusions first so Reality Rift pulls them too.
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    fx.step(20);
    assert_eq!(ck_illusions(&fx, hero).len(), 3);

    let foe_pos0 = fx.pos(foe);
    let armor0 = stats_of(&fx.world, foe).armor;
    assert!(cast_ck(
        &mut fx,
        hero,
        REALITY_RIFT,
        Target::Unit(wire_id(foe))
    ));
    let foe_pos1 = fx.pos(foe);
    assert!(
        foe_pos1.x < foe_pos0.x,
        "Reality Rift must pull enemy towards Chaos Knight"
    );
    assert!(fx.has_effect(foe, EffectId::REALITY_RIFT_DEBUFF));
    assert_eq!(
        stats_of(&fx.world, foe).armor,
        armor0 - Fixed::from_int(7),
        "L4 Reality Rift must reduce armor by 7"
    );
    for ill in ck_illusions(&fx, hero) {
        assert!(
            fx.pos(ill).within(foe_pos1, Fixed::from_int(150)),
            "Reality Rift must pull nearby illusions to target"
        );
    }

    // Without L20 talent, Reality Rift does not pierce BKB.
    fx.world.dispel(foe, Dispel::Debuffs, DispelPower::Basic);
    clear_cds(&mut fx, hero);
    super::support::put_from(&mut fx.world, foe, ModifierKind::SpellImmunity, foe, 60);
    fx.world.refresh_stats();
    assert!(!cast_ck(
        &mut fx,
        hero,
        REALITY_RIFT,
        Target::Unit(wire_id(foe))
    ));

    // With L20 talent (slot 4: special_bonus_unique_chaos_knight), Reality Rift pierces BKB!
    assert!(fx.world.learn_talent(hero, TalentSlot(4)));
    assert!(cast_ck(
        &mut fx,
        hero,
        REALITY_RIFT,
        Target::Unit(wire_id(foe))
    ));
    assert!(fx.has_effect(foe, EffectId::REALITY_RIFT_DEBUFF));
}

#[test]
fn chaos_knight_chaos_strike_crit_lifesteal_and_break() {
    let mut fx = ck_fixture(120);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ck_skills(&mut fx, hero, 15, 0, 0, 4, 0);
    fx.world.health.get_mut(hero).unwrap().hp = Fixed::from_int(200);
    fx.world.health.get_mut(foe).unwrap().hp = Fixed::from_int(5000);

    // Over 20 swings at 33.33% PRD chance, Chaos Strike must proc and heal CK via lifesteal.
    let mut crit_healed = false;
    for _ in 0..20 {
        let hp_before = fx.hp(hero);
        fx.world
            .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(hero, foe));
        fx.step(1);
        if fx.hp(hero) > hp_before {
            crit_healed = true;
            break;
        }
    }
    assert!(crit_healed, "Chaos Strike crit must heal via lifesteal");

    // Under Break, Chaos Strike does not lifesteal.
    super::support::put_from(&mut fx.world, hero, ModifierKind::Broken, foe, 60);
    fx.world.refresh_stats();
    fx.world.health.get_mut(hero).unwrap().hp = Fixed::from_int(200);
    for _ in 0..10 {
        fx.world
            .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(hero, foe));
        fx.step(1);
    }
    assert!(
        fx.hp(hero) <= Fixed::from_int(215),
        "Broken Chaos Knight must not proc Chaos Strike lifesteal"
    );
}

#[test]
fn chaos_knight_phantasm_cap_scepter_and_reset_teardown() {
    let mut fx = ck_fixture(300);
    let hero = fx.hero;
    set_ck_skills(&mut fx, hero, 25, 4, 4, 4, 3);
    grant_scepter(&mut fx.world, hero);

    // Spawn an allied hero to verify Scepter creates an illusion of the ally globally.
    let ally = fx.world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(1000, 1000),
        SlotId(2),
        HeroId::SVEN,
    );
    fx.world.refresh_stats();

    // Cast Phantasm: brief invulnerability, then spawns CK illusions + Scepter ally illusion.
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    assert!(fx.has_effect(hero, EffectId::PHANTASM_INVULN));
    fx.step(20);
    let ills = ck_illusions(&fx, hero);
    assert!(
        ills.len() >= 4,
        "Scepter Phantasm must spawn CK + ally illusions"
    );
    assert!(
        ills.iter().any(|&e| fx
            .world
            .illusion
            .get(e)
            .is_some_and(|image| image.of == ally)
            && fx.world.hero.get(e) == Some(&HeroId::SVEN)),
        "Scepter Phantasm must spawn an illusion of allied hero"
    );

    // Repeated Phantasm casts must enforce MAX_PHANTASM_ILLUSIONS hard cap.
    for _ in 0..5 {
        clear_cds(&mut fx, hero);
        fx.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(1000);
        assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
        fx.step(20);
    }
    assert!(
        ck_illusions(&fx, hero).len() <= 12,
        "Phantasm illusions must never exceed MAX_PHANTASM_ILLUSIONS"
    );

    // ResetHero cleans all illusions and pending wave5a state.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(hero), Cheat::ResetHero, &mut events);
    fx.step(1);
    assert_eq!(ck_illusions(&fx, hero).len(), 0);
    assert!(fx.world.wave5a.phantasm_splits.is_empty());
    assert!(fx.world.wave5a.armageddon_charges.is_empty());
}

#[test]
fn chaos_knight_p0_p1_order_cast_strong_illusions_and_bkb_linkens() {
    let mut fx = ck_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ck_skills(&mut fx, hero, 18, 4, 4, 4, 3);

    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    assert!(stats_of(&fx.world, hero).out_of_world);
    assert!(stats_of(&fx.world, hero).invulnerable);
    fx.step(20);

    // P0 #1: ARMAGEDDON and ARMAGEDDON_END are castable through real Order::Cast (not hidden).
    let foe_pos = fx.pos(foe);
    fx.cast(0, ARMAGEDDON, Target::Pos(foe_pos));
    fx.step(15);
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_WINDUP));
    fx.step(rules::TICKS_PER_SECOND);
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
    fx.cast(0, ARMAGEDDON_END, Target::None);
    fx.step(2);
    assert!(!fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
    assert!(!stats_of(&fx.world, hero).phased);

    // P1 #2 + P2 #3: Phantasm spawns Strong Illusions that survive destroy_illusion_on_spell.
    let ills = ck_illusions(&fx, hero);
    assert_eq!(ills.len(), 3);
    let ill0 = ills[0];
    fx.world
        .destroy_illusion_on_spell(foe, ill0, bota_proto::Inflictor::Ability(AbilityId::HEX));
    fx.step(1);
    assert!(
        fx.world.alive(ill0),
        "Phantasm Strong Illusion must survive Hex/Dagon instant-kill"
    );

    // P1 #4: Reality Rift vs BKB + Linken's (without L20 talent) rejects without popping Linken's or spending mana.
    give_item(&mut fx.world, foe, SlotId(1), ItemId::LINKENS_SPHERE);
    super::support::put_from(&mut fx.world, foe, ModifierKind::SpellImmunity, foe, 60);
    fx.world.refresh_stats();
    let mp0 = fx.world.mana.get(hero).unwrap().mana;
    assert!(!cast_ck(
        &mut fx,
        hero,
        REALITY_RIFT,
        Target::Unit(wire_id(foe))
    ));
    assert_eq!(
        fx.world.mana.get(hero).unwrap().mana,
        mp0,
        "Refused Reality Rift on BKB target must spend no mana"
    );
    let linkens_cd = fx
        .world
        .inventory
        .get(foe)
        .and_then(|b| {
            b.slots
                .iter()
                .flatten()
                .find(|s| s.id == ItemId::LINKENS_SPHERE)
        })
        .map_or(99, |s| s.cooldown);
    assert_eq!(
        linkens_cd, 0,
        "Refused Reality Rift on BKB target must not pop Linken's Sphere"
    );
}

#[test]
fn armageddon_is_refreshed_and_spent_once_per_phantasm() {
    let mut fx = ck_fixture(350);
    let hero = fx.hero;
    let target = Target::Pos(fx.pos(fx.foe));
    set_ck_skills(&mut fx, hero, 6, 0, 0, 0, 1);

    assert!(!cast_ck(&mut fx, hero, ARMAGEDDON, target));
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    fx.step(20);
    assert!(cast_ck(&mut fx, hero, ARMAGEDDON, target));
    assert!(cast_ck(&mut fx, hero, ARMAGEDDON_END, Target::None));

    fx.world.abilities.get_mut(hero).unwrap().slots[usize::from(ARMAGEDDON)].cooldown = 0;
    assert!(!cast_ck(&mut fx, hero, ARMAGEDDON, target));

    let book = fx.world.abilities.get_mut(hero).unwrap();
    book.slots[usize::from(ARMAGEDDON)].cooldown = 900;
    book.slots[usize::from(PHANTASM)].cooldown = 0;
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    assert_eq!(
        fx.world.abilities.get(hero).unwrap().slots[usize::from(ARMAGEDDON)].cooldown,
        0
    );
    fx.step(20);
    assert!(cast_ck(&mut fx, hero, ARMAGEDDON, target));
}

/// A landed Chaos Strike critical strike of `stolen` health on `on`.
fn chaos_strike_blow(fx: &HeroTestFixture, on: Entity, stolen: i32) -> crate::game::Landed {
    crate::game::Landed {
        source: Some(fx.hero),
        inflictor: None,
        target: on,
        target_hp_before: Fixed::from_int(500),
        health_lost: Fixed::from_int(stolen),
        barrier_absorbed: bota_core::Damage::ZERO,
        amount: stolen,
        kind: bota_proto::DamageKind::Physical,
        at: fx.pos(on),
        side: Team::Dire,
        fatal: false,
        attack: true,
        spell: false,
        removal: false,
        reflected: false,
        critical: true,
        damage_bonus: false,
        chaos_strike: true,
        item_potency: bota_core::ItemPotency::FULL,
        riders: crate::game::Riders::NONE,
        stolen,
        dealt: stolen,
        dealt_damage: bota_core::Damage::whole(stolen),
        stolen_damage: bota_core::Damage::whole(stolen),
        raw_amount: bota_core::Damage::whole(stolen),
        dispersed: bota_core::Damage::ZERO,
        effect: crate::game::HitEffect::None,
        vendetta: None,
        tidebringer: false,
    }
}

#[test]
fn chaos_strike_steals_as_much_from_a_creep_as_from_a_hero() {
    let healed_from = |creep: bool| {
        let mut fx = ck_fixture(300);
        let hero = fx.hero;
        set_ck_skills(&mut fx, hero, 15, 0, 0, 4, 0);
        let on = if creep {
            let at = fx.pos(fx.foe);
            super::hero_harness::spawn_creep(&mut fx.world, Team::Dire, at)
        } else {
            fx.foe
        };
        fx.world.health.get_mut(hero).unwrap().hp = Fixed::from_int(200);
        let blow = chaos_strike_blow(&fx, on, 100);
        fx.world.on_chaos_strike_landed(hero, on, &blow);
        fx.hp(hero) - Fixed::from_int(200)
    };
    let from_hero = healed_from(false);
    assert!(from_hero > Fixed::ZERO);
    // Global Dota 7.42a lifesteal creep penalty: 40% reduction (60% kept) vs creeps.
    assert_eq!(
        healed_from(true),
        from_hero.mul_ratio(60, 100),
        "Chaos Strike lifesteal applies the 40% creep penalty (60% efficacy)"
    );
}

#[test]
fn phantasm_images_keep_full_item_potency_and_shard_bolt_images_a_quarter() {
    let mut fx = ck_fixture(600);
    let hero = fx.hero;
    set_ck_skills(&mut fx, hero, 18, 4, 0, 0, 3);
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    fx.step(20);
    let phantasms = ck_illusions(&fx, hero);
    assert!(!phantasms.is_empty());
    for &image in &phantasms {
        let potency = fx.world.illusion.get(image).unwrap().item_potency;
        assert_eq!(potency, bota_core::ItemPotency::FULL);
    }

    grant_shard(&mut fx.world, hero);
    clear_cds(&mut fx, hero);
    fx.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(1000);
    let foe = Target::Unit(wire_id(fx.foe));
    assert!(cast_ck(&mut fx, hero, CHAOS_BOLT, foe));
    fx.step(30);
    let bolt_image = ck_illusions(&fx, hero)
        .into_iter()
        .find(|image| !phantasms.contains(image))
        .expect("the Shard bolt's image");
    assert_eq!(
        fx.world.illusion.get(bolt_image).unwrap().item_potency,
        bota_core::ItemPotency::from_percent(25)
    );
}

#[test]
fn armageddon_speed_builds_only_by_walking_and_an_attack_loses_it() {
    let mut fx = ck_fixture(1500);
    let hero = fx.hero;
    let base = stats_of(&fx.world, hero).move_speed;
    fx.step(1);
    assert_eq!(stats_of(&fx.world, hero).move_speed, base);
    assert!(!fx.has_effect(hero, EffectId::ARMAGEDDON_SPEED));
    let start = fx.pos(hero);
    let dest = Vec2 {
        x: start.x + Fixed::from_int(1000),
        y: start.y,
    };
    fx.world
        .set_order(hero, crate::game::UnitOrder::Move { pos: dest });
    // Effects read the last completed walking step. Start walking, then
    // let the next 30 ticks consume one second of those steps.
    fx.step(1);
    assert_ne!(fx.pos(hero), start);
    fx.step(bota_core::rules::TICKS_PER_SECOND);
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_SPEED));
    assert_eq!(
        stats_of(&fx.world, hero).move_speed,
        base + Fixed::from_int(5)
    );

    fx.world.lose_armageddon_speed(hero);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, hero).move_speed,
        base,
        "an attack loses it"
    );

    fx.world.set_order(hero, crate::game::UnitOrder::Stand);
    for _ in 0..30 {
        let at = fx.pos(hero);
        fx.world.transform.get_mut(hero).unwrap().pos = at + Vec2::from_ints(10, 0);
        fx.step(1);
    }
    assert_eq!(
        stats_of(&fx.world, hero).move_speed,
        base,
        "being moved is not walking"
    );
}

#[test]
fn chaos_knights_own_attack_loses_armageddon_speed() {
    let mut fx = ck_fixture(1500);
    let (hero, foe) = (fx.hero, fx.foe);
    let base = stats_of(&fx.world, hero).move_speed;
    let start = fx.pos(hero);
    let dest = Vec2 {
        x: start.x + Fixed::from_int(1000),
        y: start.y,
    };
    fx.world
        .set_order(hero, crate::game::UnitOrder::Move { pos: dest });
    fx.step(30);
    assert!(stats_of(&fx.world, hero).move_speed > base);
    fx.world
        .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(hero, foe));
    fx.world.refresh_stats();
    assert_eq!(stats_of(&fx.world, hero).move_speed, base);
}

#[test]
fn armageddon_end_stays_off_bar_until_armageddon_runs_and_cancels_on_cast() {
    let mut fx = ck_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);
    assert_eq!(
        fx.world.carried_level(hero, AbilityId::ARMAGEDDON_END),
        1,
        "innate sub-ability starts at level 1 as in Dota 7.42a"
    );
    let own_abilities = |fx: &HeroTestFixture| {
        fx.world
            .view(Team::Radiant)
            .unit(wire_id(hero))
            .expect("ck in view")
            .abilities
            .clone()
    };
    let idle = own_abilities(&fx);
    assert!(
        !idle.iter().any(|ab| ab.id == AbilityId::ARMAGEDDON_END),
        "idle bar must hide ARMAGEDDON_END: {idle:?}"
    );
    assert!(
        idle.iter()
            .find(|ab| ab.id == AbilityId::ARMAGEDDON)
            .is_some_and(|ab| ab.visible),
        "idle ARMAGEDDON must be visible"
    );

    set_ck_skills(&mut fx, hero, 6, 0, 0, 0, 1);
    assert!(cast_ck(&mut fx, hero, PHANTASM, Target::None));
    fx.step(20);
    let foe_pos = fx.pos(foe);
    fx.cast_projected(hero, AbilityId::ARMAGEDDON, Target::Pos(foe_pos));
    fx.step(15);
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_WINDUP));
    let windup = own_abilities(&fx);
    assert!(
        !windup.iter().any(|ab| ab.id == AbilityId::ARMAGEDDON_END),
        "windup bar must keep ARMAGEDDON_END hidden: {windup:?}"
    );
    assert!(
        windup
            .iter()
            .find(|ab| ab.id == AbilityId::ARMAGEDDON)
            .is_some_and(|ab| ab.visible),
        "ARMAGEDDON must stay visible during windup"
    );

    fx.step(rules::TICKS_PER_SECOND);
    assert!(fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
    let charge = own_abilities(&fx);
    assert!(
        charge
            .iter()
            .find(|ab| ab.id == AbilityId::ARMAGEDDON_END)
            .is_some_and(|ab| ab.visible),
        "charge bar must show ARMAGEDDON_END: {charge:?}"
    );
    assert!(
        charge
            .iter()
            .find(|ab| ab.id == AbilityId::ARMAGEDDON)
            .is_some_and(|ab| !ab.visible),
        "ARMAGEDDON must hide behind its stop during charge"
    );

    fx.cast_projected(hero, AbilityId::ARMAGEDDON_END, Target::None);
    fx.step(2);
    assert!(!fx.has_effect(hero, EffectId::ARMAGEDDON_CHARGE));
    let after = own_abilities(&fx);
    assert!(
        !after.iter().any(|ab| ab.id == AbilityId::ARMAGEDDON_END),
        "bar must hide ARMAGEDDON_END after cancel: {after:?}"
    );
    assert!(
        after
            .iter()
            .find(|ab| ab.id == AbilityId::ARMAGEDDON)
            .is_some_and(|ab| ab.visible),
        "ARMAGEDDON must be visible again after cancel"
    );
}
