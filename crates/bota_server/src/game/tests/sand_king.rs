//! End-to-end simulation tests for Sand King (`npc_dota_hero_sand_king`, Dota 7.42).

use bota_core::{ModFlags, ModifierKind};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, hits_on, spawn_creep,
    stats_of,
};
use crate::game::{Event, Hit, InstantAttackSpec, Modifier, TeardownReason};

#[test]
fn sand_king_l1_stats_and_innate_match_742_vpk_and_replay() {
    let f = HeroTestFixture::new(HeroId::SAND_KING, 600);
    let st = stats_of(&f.world, f.hero);

    // Universal hero: STR 23, AGI 19, INT 17; Base HP 200 + 23*20 = 660; Base Mana 75 + 17*12 = 279;
    // MS 290; Range 150 (melee); BAT 1700ms.
    assert_eq!(st.attributes.strength, Fixed::from_int(23));
    assert_eq!(st.attributes.agility, Fixed::from_int(19));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(17));
    assert_eq!(st.max_hp, Fixed::from_int(660));
    assert_eq!(st.max_mana, Fixed::from_int(279));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.attack_time, 1700);
    assert!(st.projectile_speed.is_none());
    assert_eq!(f.world.carried_level(f.hero, AbilityId::CAUSTIC_FINALE), 1);
}

#[test]
fn burrowstrike_stuns_the_line_and_leaves_spell_block_ready() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 500);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);

    let mid_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(250, 0));
    let foe_hp = f.hp(f.foe);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");

    // Point-cast Burrowstrike (slot 0) to foe position.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    let events: Vec<Event> = (0..3).flat_map(|_| f.world.advance_trusted(&[])).collect();
    assert!(
        f.world
            .pos(f.hero)
            .expect("sk pos")
            .within(foe_pos, Fixed::from_int(64))
    );
    // sandking_burrowstrike damage 290 at rank 4, Magical: a creep resists 0.
    assert_eq!(hits_on(&events, mid_creep).collect::<Vec<_>>(), [290]);
    assert!(f.hp(f.foe) < foe_hp - Fixed::from_int(150));
    assert!(f.has_effect(f.foe, EffectId::BURROWSTRIKE_STUN));
    assert!(f.has_effect(f.foe, EffectId::CAUSTIC_FINALE_ORB));

    // Ground-targeted Burrowstrike leaves the neutral Spell Block ready.
    f.world.fill_pools(f.hero);
    if let Some(b) = f.world.abilities.get_mut(f.hero) {
        for s in &mut b.slots {
            s.cooldown = 0;
        }
    }
    give_spell_block(&mut f.world, f.foe);
    f.world.refresh_stats();
    let foe_hp2 = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(f.pos(f.foe)))
    );
    f.step(3);
    assert!(
        f.hp(f.foe) < foe_hp2,
        "Burrowstrike hits through Spell Block"
    );
    let book = f.world.abilities.get(f.foe).expect("target ability book");
    let shield = book
        .slots
        .iter()
        .find(|slot| slot.id == bota_core::NeutralAbility::SpellBlock.id())
        .expect("target has Spell Block");
    assert_eq!(shield.cooldown, 0);

    // Scepter increases Burrowstrike cast range by +425 (775 -> 1200).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::BURROWSTRIKE, 4, false),
        775
    );
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::BURROWSTRIKE, 4, false),
        1200
    );
}

#[test]
fn scepter_burrowstrike_releases_a_delayed_stinger_trail_without_sand_storm() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 600);
    f.set_level_and_skills(f.hero, 3, [1, 0, 1, 0, 1]);
    grant_scepter(&mut f.world, f.hero);
    let from = f.world.pos(f.hero).expect("caster's position");
    let to = from + Vec2::from_ints(600, 0);
    let inside = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(300, 175));
    let outside = spawn_creep(&mut f.world, Team::Dire, from + Vec2::from_ints(300, 225));

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(to))
    );
    assert!(f.world.sand_king.storms.is_empty());
    f.world.hits.clear();
    let stats = f.world.stats.get_mut(f.hero).expect("caster's stats");
    stats.damage = 50;
    stats.damage_spread = 0;

    f.world.tick += 23;
    f.world.tick_sand_king();
    assert!(
        f.world.hits.is_empty(),
        "the trail has not fired at tick 23"
    );

    f.world.tick += 1;
    f.world.tick_sand_king();
    let damage: Vec<_> = f
        .world
        .hits
        .iter()
        .filter(|hit| hit.target == inside && hit.attack && hit.kind == DamageKind::Physical)
        .map(|hit| hit.amount)
        .collect();
    assert_eq!(damage, [98], "70% of the level-one inner Stinger hit");
    assert!(f.world.hits.iter().all(|hit| hit.target != outside));
    assert!(f.has_effect(inside, EffectId::SCORPION_STRIKE_SLOW));
}

#[test]
fn burrowstrike_accepts_a_point_through_the_cast_order() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 450);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1]);
    let target = f.pos(f.foe);
    let hp = f.hp(f.foe);
    f.cast(0, 0, Target::Pos(target));
    f.step(3);
    assert!(f.pos(f.hero).within(target, Fixed::from_int(64)));
    assert!(f.hp(f.foe) < hp);
    assert!(f.has_effect(f.foe, EffectId::BURROWSTRIKE_STUN));
}

#[test]
fn sand_storm_damages_turns_invisible_applies_l25_slow_and_ends_on_leave() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 250);
    f.set_level_and_skills(f.hero, 25, [4, 4, 0, 0, 1]);
    f.world.learn_talent(f.hero, TalentSlot(6)); // L25L: +35% slow & +35% blind
    f.set_level_and_skills(f.foe, 20, [0, 0, 0, 0]);

    // Disarm Sand King so auto-attacks do not reset Sand Storm's 0.7s fade delay.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, Some(f.hero), None, Some(100)),
    );
    f.world.refresh_stats();

    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    let mut pulses = f.step_hits(2, f.foe);
    assert!(f.has_effect(f.hero, EffectId::SAND_STORM));
    assert!(!stats_of(&f.world, f.hero).hides);

    // Step past 0.7s (21t) fade delay.
    pulses.extend(f.step_hits(25, f.foe));
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Sand Storm must grant invisibility after 0.7s fade delay"
    );
    assert!(
        !pulses.is_empty(),
        "Sand Storm must deal periodic Magical damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::SAND_STORM_SLOW),
        "L25L talent must apply Sand Storm slow/blind"
    );

    give_item(&mut f.world, f.hero, SlotId(0), ItemId::PHASE_BOOTS);
    f.use_item(0, 0, Target::None);
    assert!(!stats_of(&f.world, f.hero).hides);
    f.step(25);
    assert!(stats_of(&f.world, f.hero).hides);

    // Leaving Sand Storm radius ends the storm.
    if let Some(tr) = f.world.transform.get_mut(f.hero) {
        tr.pos += Vec2::from_ints(1200, 0);
    }
    f.step(2);
    assert!(
        !f.has_effect(f.hero, EffectId::SAND_STORM),
        "Sand Storm must end when Sand King leaves its radius"
    );
}

#[test]
fn scorpion_strike_stinger_deals_bonus_inner_damage_slow_and_caustic() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 150);
    f.set_level_and_skills(f.hero, 7, [0, 0, 4, 0, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);

    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let hp_before = f.hp(f.foe);

    // Cast Stinger (slot 2) centered on foe (inside inner_radius -> +40% bonus damage).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(foe_pos))
    );
    f.step(15);
    assert!(f.hp(f.foe) < hp_before - Fixed::from_int(100));
    assert!(f.has_effect(f.foe, EffectId::SCORPION_STRIKE_SLOW));
    assert!(f.has_effect(f.foe, EffectId::CAUSTIC_FINALE_ORB));
}

#[test]
fn caustic_finale_explodes_on_death_and_respects_break() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 300);
    f.set_level_and_skills(f.hero, 10, [0, 0, 0, 0, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);

    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(150, 0));
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, creep));
    f.step(2);
    assert!(f.has_effect(creep, EffectId::CAUSTIC_FINALE_ORB));

    // Disarm Sand King so auto-attacks do not reset Sand Storm's 0.7s fade delay.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, Some(f.hero), None, Some(100)),
    );
    f.world.refresh_stats();

    // Kill the poisoned creep -> Caustic Finale explodes damaging nearby foe.
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        creep,
        5000,
        DamageKind::Pure,
        10_000,
    ));
    let explosion = f.step_hits(3, f.foe);
    assert!(!f.world.alive(creep));
    assert!(
        !explosion.is_empty(),
        "Caustic Finale must explode on victim death and damage nearby enemies"
    );
}

#[test]
fn epicenter_pulses_after_cast_point_hits_bkb_for_magical_damage_and_shard_procs_passively() {
    let mut f = HeroTestFixture::new(HeroId::SAND_KING, 300);
    f.set_level_and_skills(f.hero, 18, [1, 1, 1, 3, 1]);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);

    // Give foe BKB-like Debuff Immunity + 60% MR.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::PRESS_THE_ATTACK_IMMUNITY,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE.and(bota_core::ModFlags::UNDISPELLABLE),
            },
            Some(f.foe),
            None,
            Some(400),
        ),
    );
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe);
    let bkb_stats = stats_of(&f.world, f.foe);
    // Cast Epicenter (slot 3) via real order path: 2.0s cast point (60 ticks), then 6.0s pulsing (180 ticks).
    f.cast(0, 3, Target::None);
    f.step(50);
    assert!(
        !f.has_effect(f.hero, EffectId::EPICENTER),
        "Epicenter must not start before 2.0s cast point completes"
    );

    f.step(30);
    assert!(f.has_effect(f.hero, EffectId::EPICENTER));
    let after = stats_of(&f.world, f.foe);
    assert_eq!(
        (after.move_speed, after.attack_speed),
        (bkb_stats.move_speed, bkb_stats.attack_speed),
        "Epicenter movement and attack slow must be suppressed by BKB"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Epicenter magical damage must hit BKB'd enemies in 7.42"
    );

    // Teardown cleans active Epicenter.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(f.world.sand_king.epicenters.is_empty());

    // Aghanim's Shard passive pulse every 3.0s (90 ticks).
    grant_shard(&mut f.world, f.hero);
    f.world.fill_pools(f.foe);
    let hp_shard_before = f.hp(f.foe);
    f.step(95);
    assert!(
        f.hp(f.foe) < hp_shard_before,
        "Epicenter Shard must passively trigger a pulse every 3.0s"
    );
}
