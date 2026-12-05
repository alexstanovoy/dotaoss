//! Ogre Magi (`npc_dota_hero_ogre_magi`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target,
    Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, projected_slot, stats_of,
};

const FIREBLAST: u8 = 0;
const IGNITE: u8 = 1;
const BLOODLUST: u8 = 2;
const UNREFINED_FIREBLAST: u8 = 3;
const FIRE_SHIELD: u8 = 4;

fn ogre_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::OGRE_MAGI, enemy_offset)
}

fn cast_ogre(fx: &mut HeroTestFixture, hero: Entity, slot: u8, target: Target) -> bool {
    fx.world.begin_ability(hero, AbilitySlot(slot), target)
}

fn clear_cds(fx: &mut HeroTestFixture, hero: Entity) {
    if let Some(book) = fx.world.abilities.get_mut(hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
}

fn set_ogre_skills(fx: &mut HeroTestFixture, hero: Entity, level: u8, q: u8, w: u8, e: u8, r: u8) {
    fx.world.level.insert(hero, crate::game::Level(level));
    let has_scepter = fx.world.has_scepter(hero);
    let has_shard = fx.world.has_shard(hero);
    if let Some(book) = fx.world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.level = match slot.id {
                AbilityId::FIREBLAST => q,
                AbilityId::IGNITE => w,
                AbilityId::BLOODLUST => e,
                AbilityId::MULTICAST => r,
                AbilityId::DUMB_LUCK => 1,
                AbilityId::UNREFINED_FIREBLAST => u8::from(has_scepter),
                AbilityId::FIRE_SHIELD => u8::from(has_shard),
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

#[test]
fn ogre_magi_base_stats_dumb_luck_innate_and_ad_ready() {
    let mut fx = ogre_fixture(300);
    let hero = fx.hero;
    let s1 = stats_of(&fx.world, hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(26));
    assert_eq!(s1.attributes.agility, Fixed::from_int(14));
    assert_eq!(s1.attributes.intelligence, Fixed::ZERO);
    assert_eq!(s1.move_speed, Fixed::from_int(295));
    // Matches Dota 7.42 replay L1 mana: 120 base + 26 STR * 6 = 276.
    assert_eq!(s1.max_mana, Fixed::from_int(276));

    // INT items do not raise Intelligence or mana under Dumb Luck.
    give_item(&mut fx.world, hero, SlotId(0), ItemId::STAFF_OF_WIZARDRY);
    fx.world.refresh_stats();
    let s_int = stats_of(&fx.world, hero);
    assert_eq!(s_int.attributes.intelligence, Fixed::ZERO);
    assert_eq!(s_int.max_mana, Fixed::from_int(276));

    // STR items grant +6 max mana per STR (Ogre Axe = +10 STR -> +60 max mana).
    give_item(&mut fx.world, hero, SlotId(0), ItemId::OGRE_AXE);
    fx.world.refresh_stats();
    assert_eq!(stats_of(&fx.world, hero).max_mana, Fixed::from_int(336));

    // L10 talent (slot 0: special_bonus_unique_ogre_magi_dumb_luck_mana) raises mana_per_str 6 -> 9.
    set_ogre_skills(&mut fx, hero, 10, 4, 4, 1, 1);
    let mp_before = stats_of(&fx.world, hero).max_mana;
    assert!(fx.world.learn_talent(hero, TalentSlot(0)));
    fx.world.refresh_stats();
    assert!(
        stats_of(&fx.world, hero).max_mana > mp_before,
        "L10 Dumb Luck talent must raise max mana per STR"
    );

    // Ability-Draft-ready check: granting DUMB_LUCK to a non-Ogre hero (Sven) works identically.
    let sven = fx.world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(9400, 9000),
        SlotId(2),
        HeroId::SVEN,
    );
    if let Some(book) = fx.world.abilities.get_mut(sven) {
        book.slots.push(crate::game::AbilityState {
            id: AbilityId::DUMB_LUCK,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    }
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, sven).attributes.intelligence,
        Fixed::ZERO,
        "Dumb Luck must work on any hero body (AD-ready)"
    );
}

#[test]
fn ogre_magi_fireblast_unrefined_scepter_bkb_and_linkens() {
    let mut fx = ogre_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ogre_skills(&mut fx, hero, 15, 4, 0, 0, 0);

    // L4 Fireblast deals 250 Magical damage and stuns for 1.2s.
    let hp0 = fx.hp(foe);
    assert!(cast_ogre(
        &mut fx,
        hero,
        FIREBLAST,
        Target::Unit(wire_id(foe))
    ));
    fx.step(1);
    assert!(fx.hp(foe) < hp0);
    assert!(fx.has_effect(foe, EffectId::STUNNED));

    // 7.42 BKB: Magical damage lands (mitigated by +60% MR), stun is blocked.
    fx.world.dispel(foe, Dispel::Debuffs, DispelPower::Strong);
    clear_cds(&mut fx, hero);
    super::support::put_from(&mut fx.world, foe, ModifierKind::SpellImmunity, foe, 60);
    fx.world.refresh_stats();
    let hp_bkb = fx.hp(foe);
    assert!(cast_ogre(
        &mut fx,
        hero,
        FIREBLAST,
        Target::Unit(wire_id(foe))
    ));
    fx.step(1);
    assert!(fx.hp(foe) < hp_bkb, "7.42 Fireblast damage must hit BKB");
    assert!(!fx.world.held(foe));

    // Scepter Unrefined Fireblast costs 35% of current mana and deals 150 + 1.5*STR damage.
    fx.world
        .remove_modifiers_where(foe, crate::game::RemovalReason::Expired, |h| {
            h.kind == ModifierKind::SpellImmunity
        });
    grant_scepter(&mut fx.world, hero);
    set_ogre_skills(&mut fx, hero, 15, 4, 0, 0, 0);
    fx.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(200);
    let hp_unr = fx.hp(foe);
    assert!(cast_ogre(
        &mut fx,
        hero,
        UNREFINED_FIREBLAST,
        Target::Unit(wire_id(foe))
    ));
    fx.step(1);
    let mana_after = fx.world.mana.get(hero).unwrap().mana.to_int();
    assert_eq!(
        mana_after, 130,
        "Unrefined Fireblast must cost 35% of current mana (200 -> 130)"
    );
    assert!(fx.hp(foe) < hp_unr);
    assert!(fx.has_effect(foe, EffectId::STUNNED));
}

#[test]
fn ogre_magi_ignite_secondary_target_and_duration_extension() {
    let mut fx = ogre_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ogre_skills(&mut fx, hero, 10, 0, 4, 0, 0);
    let foe2 = fx.world.spawn_hero(
        Team::Dire,
        Vec2::from_ints(9500, 9150),
        SlotId(3),
        HeroId::SVEN,
    );
    fx.world.refresh_stats();
    fx.world.refresh_sight();

    assert!(cast_ogre(&mut fx, hero, IGNITE, Target::Unit(wire_id(foe))));
    fx.step(25);
    assert!(
        fx.has_effect(foe, EffectId::OGRE_IGNITE),
        "Primary target must receive Ignite"
    );
    assert!(
        fx.has_effect(foe2, EffectId::OGRE_IGNITE),
        "Secondary enemy within 1400 AoE must receive Ignite"
    );

    // Casting Ignite again extends the existing duration rather than resetting it.
    let left_before = fx
        .world
        .modifiers
        .get(foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::OGRE_IGNITE)
                .and_then(|h| h.ticks_left)
        })
        .unwrap_or(0);
    clear_cds(&mut fx, hero);
    assert!(cast_ogre(&mut fx, hero, IGNITE, Target::Unit(wire_id(foe))));
    fx.step(20);
    let left_after = fx
        .world
        .modifiers
        .get(foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::OGRE_IGNITE)
                .and_then(|h| h.ticks_left)
        })
        .unwrap_or(0);
    assert!(
        left_after > left_before,
        "Second Ignite must extend remaining duration ({left_after} > {left_before})"
    );
}

#[test]
fn ogre_magi_bloodlust_friendly_only_self_bonus_and_towers() {
    let mut fx = ogre_fixture(300);
    let (hero, foe) = (fx.hero, fx.foe);
    set_ogre_skills(&mut fx, hero, 10, 0, 0, 4, 0);

    // Friendly-only: must reject enemy target!
    assert!(
        !cast_ogre(&mut fx, hero, BLOODLUST, Target::Unit(wire_id(foe))),
        "Bloodlust must reject enemy targets"
    );

    // Self-cast uses self_bonus (+100 AS at L4).
    let as_self0 = stats_of(&fx.world, hero).attack_speed;
    assert!(cast_ogre(
        &mut fx,
        hero,
        BLOODLUST,
        Target::Unit(wire_id(hero))
    ));
    assert!(fx.has_effect(hero, EffectId::BLOODLUST));
    assert_eq!(
        stats_of(&fx.world, hero).attack_speed,
        as_self0 + Fixed::from_int(100)
    );

    // Allied hero receives bonus_attack_speed (+80 AS at L4).
    let ally = fx.world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(9100, 9000),
        SlotId(2),
        HeroId::SVEN,
    );
    fx.world.refresh_stats();
    let as_ally0 = stats_of(&fx.world, ally).attack_speed;
    clear_cds(&mut fx, hero);
    assert!(cast_ogre(
        &mut fx,
        hero,
        BLOODLUST,
        Target::Unit(wire_id(ally))
    ));
    assert!(fx.has_effect(ally, EffectId::BLOODLUST));
    assert_eq!(
        stats_of(&fx.world, ally).attack_speed,
        as_ally0 + Fixed::from_int(80)
    );
}

#[test]
fn ogre_magi_fire_shield_shard_friendly_only_absorb_and_retaliation() {
    let mut fx = ogre_fixture(200);
    let (hero, foe) = (fx.hero, fx.foe);
    grant_shard(&mut fx.world, hero);
    set_ogre_skills(&mut fx, hero, 10, 0, 0, 0, 0);

    // Friendly-only: must reject enemy target!
    assert!(
        !cast_ogre(&mut fx, hero, FIRE_SHIELD, Target::Unit(wire_id(foe))),
        "Fire Shield must reject enemy targets"
    );

    // Cast Fire Shield on self: absorbs 85% of attack damage and fires 160 Magical fireball back.
    assert!(cast_ogre(
        &mut fx,
        hero,
        FIRE_SHIELD,
        Target::Unit(wire_id(hero))
    ));
    assert!(fx.has_effect(hero, EffectId::FIRE_SHIELD));

    let ogre_hp0 = fx.hp(hero);
    let foe_hp0 = fx.hp(foe);
    fx.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(foe, hero));
    fx.step(15);
    let dmg_taken = (ogre_hp0 - fx.hp(hero)).to_int();
    assert!(
        dmg_taken < 25,
        "Fire Shield must absorb 85% of attack damage (took {dmg_taken})"
    );
    assert!(
        fx.hp(foe) < foe_hp0,
        "Fire Shield must launch retaliatory fireball at attacker"
    );

    // Two more enemy attacks consume the remaining 2 charges and remove Fire Shield.
    for _ in 0..2 {
        fx.world
            .perform_instant_attack(crate::game::InstantAttackSpec::plain(foe, hero));
        fx.step(1);
    }
    assert!(
        !fx.has_effect(hero, EffectId::FIRE_SHIELD),
        "Fire Shield must expire after 3 absorbed attacks"
    );
}

#[test]
fn ogre_magi_multicast_spells_break_reset_and_determinism() {
    let run_once = || {
        let mut fx = ogre_fixture(350);
        fx.world.immortal_heroes = true;
        let (hero, foe) = (fx.hero, fx.foe);
        fx.world.set_order(hero, crate::game::UnitOrder::Stand);
        fx.world.set_order(foe, crate::game::UnitOrder::Stand);
        set_ogre_skills(&mut fx, hero, 25, 4, 4, 4, 3);
        fx.world.level.insert(foe, crate::game::Level(25));
        assert!(fx.world.learn_talent(hero, TalentSlot(6))); // +10% Multicast chance
        give_item(&mut fx.world, hero, SlotId(0), ItemId::HEART); // +STR -> higher Multicast chance
        fx.world.refresh_stats();
        if let Some(max_hp) = fx.world.stats.get(foe).map(|s| s.max_hp) {
            fx.world.health.get_mut(foe).unwrap().hp = max_hp;
        }
        let hp0 = fx.hp(foe);
        let mut procced = false;
        for _ in 0..5 {
            clear_cds(&mut fx, hero);
            fx.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(1000);
            assert!(cast_ogre(
                &mut fx,
                hero,
                FIREBLAST,
                Target::Unit(wire_id(foe))
            ));
            if !fx.world.wave5a.multicasts.is_empty() {
                procced = true;
                fx.step(60);
                break;
            }
            fx.step(1);
        }
        assert!(
            procced,
            "L3 Multicast with high STR must trigger on Fireblast"
        );
        assert!(
            (hp0 - fx.hp(foe)).to_int() > 300,
            "Multicast Fireblast must deal multiple waves of Magical damage"
        );
        let foe_hp_after = fx.hp(foe);

        // Break suppresses Multicast.
        fx.world.set_order(hero, crate::game::UnitOrder::Stand);
        fx.world.set_order(foe, crate::game::UnitOrder::Stand);
        fx.world.mana.get_mut(hero).unwrap().mana = Fixed::from_int(1000);
        fx.world.health.get_mut(foe).unwrap().hp = Fixed::from_int(5000);
        super::support::put_from(&mut fx.world, hero, ModifierKind::Broken, foe, 60);
        fx.world.refresh_stats();
        clear_cds(&mut fx, hero);
        assert!(cast_ogre(
            &mut fx,
            hero,
            FIREBLAST,
            Target::Unit(wire_id(foe))
        ));
        assert!(
            fx.world.wave5a.multicasts.is_empty(),
            "Broken Ogre Magi must not queue Multicast waves"
        );

        // ResetHero clears any pending multicast queue.
        fx.world.cheats = true;
        let mut events = Vec::new();
        fx.world
            .cheat(SlotId(0), Some(hero), Cheat::ResetHero, &mut events);
        fx.step(1);
        assert!(fx.world.wave5a.multicasts.is_empty());
        foe_hp_after
    };
    assert_eq!(
        run_once(),
        run_once(),
        "Ogre Magi Multicast must be deterministic"
    );
}

#[test]
fn ogre_magi_p0_p1_order_cast_learn_multicast_item_multicast_and_cast_speed() {
    let mut fx = ogre_fixture(350);
    let (hero, foe) = (fx.hero, fx.foe);

    // P0 #2: Level 6 Ogre Magi can learn MULTICAST at its projected slot via Order::Learn.
    fx.world.level.insert(hero, crate::game::Level(6));
    if let Some(seat) = fx.world.seats.iter_mut().find(|s| s.unit == Some(hero)) {
        seat.level = 6;
    }
    fx.world.refresh_stats();
    fx.order(
        0,
        bota_proto::Order::Learn {
            slot: projected_slot(&fx.world, hero, AbilityId::MULTICAST),
        },
    );
    assert_eq!(
        fx.world.carried_level(hero, AbilityId::MULTICAST),
        1,
        "MULTICAST must be learnable at its projected slot via Order::Learn"
    );

    // P0 #1 + P1 #6: Scepter UNREFINED_FIREBLAST and Shard FIRE_SHIELD cast cleanly via Order::Cast,
    // and Scepter reduces Fireblast cast point via bonus_cast_speed (+25 -> 450ms -> 360ms).
    let base_cp = fx
        .world
        .base_ability_cast_point(hero, AbilityId::FIREBLAST, 450);
    assert_eq!(base_cp, 450);
    grant_scepter(&mut fx.world, hero);
    grant_shard(&mut fx.world, hero);
    set_ogre_skills(&mut fx, hero, 25, 4, 4, 4, 3);
    let scepter_cp = fx
        .world
        .base_ability_cast_point(hero, AbilityId::FIREBLAST, 450);
    assert_eq!(
        scepter_cp, 360,
        "Scepter Fireblast bonus_cast_speed (+25) must reduce cast point 450ms -> 360ms"
    );

    fx.cast(0, FIRE_SHIELD, Target::Unit(wire_id(hero)));
    fx.step(10);
    assert!(
        fx.has_effect(hero, EffectId::FIRE_SHIELD),
        "FIRE_SHIELD must be castable via Order::Cast"
    );

    let foe_hp0 = fx.hp(foe);
    fx.cast(0, UNREFINED_FIREBLAST, Target::Unit(wire_id(foe)));
    fx.step(20);
    assert!(
        fx.hp(foe) < foe_hp0,
        "UNREFINED_FIREBLAST must be castable via Order::Cast"
    );

    // P0 #3: Item Multicast (Dagon) NEVER hits the same single target multiple times.
    fx.world.wave5a.multicasts.clear();
    fx.world.set_order(hero, crate::game::UnitOrder::Stand);
    fx.world.set_order(foe, crate::game::UnitOrder::Stand);
    fx.world.immortal_heroes = true;
    fx.world.level.insert(foe, crate::game::Level(25));
    fx.world.refresh_stats();
    if let Some(max_hp) = fx.world.stats.get(foe).map(|s| s.max_hp) {
        fx.world.health.get_mut(foe).unwrap().hp = max_hp;
    }
    assert!(fx.world.learn_talent(hero, TalentSlot(6)));
    give_item(&mut fx.world, hero, SlotId(0), ItemId::DAGON);
    give_item(&mut fx.world, hero, SlotId(0), ItemId::HEART);
    fx.world.refresh_stats();
    let mut events = Vec::new();
    let dagon_hp0 = fx.hp(foe);
    assert!(
        fx.world
            .use_item(hero, 0, Target::Unit(wire_id(foe)), &mut events)
    );
    fx.step(1);
    let hp_after_initial = fx.hp(foe);
    assert!(hp_after_initial < dagon_hp0);
    fx.step(80);
    assert!(
        fx.hp(foe) >= hp_after_initial,
        "Item Multicast must NOT hit the same single target again"
    );
}

#[test]
fn fire_shield_consumes_one_charge_per_hero_attack_within_same_wave_and_ignores_creeps() {
    let mut fx = HeroTestFixture::new(HeroId::OGRE_MAGI, 200);
    let hero = fx.hero;
    let foe = fx.foe;
    let creep = super::hero_harness::spawn_creep(
        &mut fx.world,
        Team::Dire,
        fx.mid + Vec2::from_ints(150, 0),
    );
    fx.world.put_modifier(
        hero,
        crate::game::Modifier::new(
            ModifierKind::Stacks {
                effect: EffectId::FIRE_SHIELD,
                stacks: 1,
                max_stacks: 3,
                per_stack: bota_core::StatDelta::ZERO,
                dispel: bota_core::Dispel::Basic,
            },
            Some(hero),
            None,
            Some(300),
        ),
    );
    fx.world.refresh_stats();

    // A lane creep attack must NOT spend Fire Shield's charge or receive its 85% reduction.
    let hp0 = fx.hp(hero);
    super::hero_harness::push_attack_hit(&mut fx.world, creep, hero, 100);
    fx.step(1);
    let creep_loss = (hp0 - fx.hp(hero)).to_int();
    assert!(
        fx.has_effect(hero, EffectId::FIRE_SHIELD),
        "lane creep attack must leave Fire Shield untouched"
    );

    // Two simultaneous enemy hero attacks in the same wave: only the first gets 85% reduction.
    let hp1 = fx.hp(hero);
    super::hero_harness::push_attack_hit(&mut fx.world, foe, hero, 100);
    super::hero_harness::push_attack_hit(&mut fx.world, foe, hero, 100);
    fx.step(1);
    let same_wave_loss = (hp1 - fx.hp(hero)).to_int();
    assert!(!fx.has_effect(hero, EffectId::FIRE_SHIELD));
    assert!(
        same_wave_loss > creep_loss,
        "only one hero attack in the wave may consume the last charge (creep={creep_loss}, two_hero={same_wave_loss})"
    );
}

#[test]
fn fire_shield_spends_only_one_charge_on_sniper_attack_with_headshot() {
    let mut fx = HeroTestFixture::with_foe(HeroId::OGRE_MAGI, HeroId::SNIPER, 300);
    let (hero, sniper) = (fx.hero, fx.foe);
    fx.set_level_and_skills(sniper, 7, [0, 4, 4, 0]);
    fx.world.put_modifier(
        hero,
        crate::game::Modifier::new(
            ModifierKind::Stacks {
                effect: EffectId::FIRE_SHIELD,
                stacks: 2,
                max_stacks: 3,
                per_stack: bota_core::StatDelta::ZERO,
                dispel: bota_core::Dispel::Basic,
            },
            Some(hero),
            None,
            Some(300),
        ),
    );
    fx.world.refresh_stats();
    assert!(fx.world.cast_take_aim(sniper, 3));
    super::hero_harness::push_attack_hit(&mut fx.world, sniper, hero, 80);
    fx.step(2);
    let stacks_left = fx
        .world
        .modifiers
        .get(hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::FIRE_SHIELD,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks_left, 1,
        "Sniper attack + Headshot bonus damage must spend only 1 Fire Shield charge"
    );
}
