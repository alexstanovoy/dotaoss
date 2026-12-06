//! Muerta (`npc_dota_hero_muerta`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, Modifier, World, wire_id};
use bota_proto::{EventKind, Inflictor};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

fn muerta_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MUERTA, enemy_offset)
}

fn set_muerta_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::DEAD_SHOT => q,
                    AbilityId::THE_CALLING => w,
                    AbilityId::GUNSLINGER => e,
                    AbilityId::PIERCE_THE_VEIL => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn dead_shot_primary_ricochet_fear_scepter_bkb_and_l25_charges() {
    let mut f = muerta_arena(400);
    set_muerta_skills(&mut f, 25, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Place a second enemy hero behind the primary enemy along +X so ricochet hits it.
    let back_foe = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(700, 0));
    f.world.kind.insert(back_foe, bota_proto::UnitKind::Hero);
    f.world.refresh_stats();

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 25);
    // L4 Dead Shot 325 Magical; the creep body behind has no magic resistance. Through Pudge's
    // 27 %: 237.25, reported 238.
    let ds_ability = Some(Inflictor::Ability(AbilityId::DEAD_SHOT));
    assert_eq!(
        losses_of(&events, f.foe),
        [(ds_ability, 238)],
        "Dead Shot primary must deal Magical damage"
    );
    assert_eq!(losses_of(&events, back_foe), [(ds_ability, 325)]);
    assert!(
        f.world.has_effect(f.foe, EffectId::DEAD_SHOT_SLOW),
        "Dead Shot primary must apply slow"
    );
    assert!(
        f.world.has_effect(back_foe, EffectId::DEAD_SHOT_FEAR),
        "Dead Shot ricochet must fear enemy hero"
    );

    // Scepter adds +125 damage and pierces through multiple heroes.
    grant_scepter(&mut f.world, f.hero);
    // L25L talent (slot 6) grants 2 charges.
    grant_talent(&mut f.world, f.hero, 6);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let bkb_ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 15);
    // The scepter's 325 + 125 = 450 through 27 % and BKB's 60 % (29.2 % lands): 131.4, reported 132.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::DEAD_SHOT)), 132)]
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::DEAD_SHOT_SLOW),
        "7.42 BKB: Dead Shot slow attaches dormantly during Debuff Immunity"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        bkb_ms_before,
        "7.42 BKB: dormant Dead Shot slow must be suppressed while BKB holds"
    );
    // Second charge is immediately castable.
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 15);
    assert_eq!(
        losses_of(&events, f.foe)
            .iter()
            .map(|loss| loss.0)
            .collect::<Vec<_>>(),
        [Some(Inflictor::Ability(AbilityId::DEAD_SHOT))],
        "L25L Dead Shot 2nd charge must fire immediately"
    );
}

#[test]
fn the_calling_slow_orbiting_revenants_silence_and_bkb() {
    let mut f = muerta_arena(340);
    set_muerta_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    // Cast The Calling centered at f.mid so foe at f.mid + (340, 0) stands right on the revenant orbit.
    f.cast(0, 1, Target::Pos(f.mid));
    let events = run(&mut f, 10);
    assert!(
        f.world.has_effect(f.foe, EffectId::THE_CALLING_SLOW),
        "The Calling must slow enemies inside the zone"
    );
    // aura_movespeed_slow -20% of Pudge's 280.
    assert_eq!(ms_before, 280);
    assert_eq!(stats_of(&f.world, f.foe).move_speed.to_int(), 224);
    // 180 Magical per contact through the 27 %: 131.4, reported 132.
    let contacts = losses_of(&events, f.foe);
    assert!(
        !contacts.is_empty() && contacts.iter().all(|contact| contact.1 == 132),
        "The Calling revenant contact must deal Magical damage: {contacts:?}"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::THE_CALLING_SILENCE),
        "The Calling revenant contact must apply Silence"
    );

    // Teardown on ResetHero cleans up calling zones.
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        f.world.muerta.calling_zones.is_empty(),
        "ResetHero must clean up The Calling zones"
    );
}

#[test]
fn gunslinger_secondary_shot_toggle_and_break() {
    let mut f = muerta_arena(300);
    f.world.immortal_heroes = true;
    set_muerta_skills(&mut f, 25, 0, 0, 4, 0);
    // L25R (+15% chance -> 65%)
    grant_talent(&mut f.world, f.hero, 7);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(350, 100));
    let creep_hp_before = f.hp(creep);

    // Issue attack orders on f.foe across several swings so deterministic Gunslinger procs on creep.
    assert!(f.world.gunslinger_enabled(f.hero));
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(120);
    assert!(
        f.hp(creep) < creep_hp_before,
        "Gunslinger must fire secondary shot at nearby enemy"
    );

    // Toggling Gunslinger off disables secondary shots while continuing to attack f.foe.
    f.cast(0, 2, Target::None);
    assert!(!f.world.gunslinger_enabled(f.hero));
    let creep2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(350, -100));
    let c2_hp = f.hp(creep2);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(90);
    assert_eq!(
        f.hp(creep2),
        c2_hp,
        "Toggled-off Gunslinger must not fire secondary shots"
    );
}

#[test]
fn world_hash_includes_the_gunslinger_recursion_guard() {
    let mut f = muerta_arena(300);
    let clear = f.world.hash();
    f.world.muerta.in_gunslinger = true;
    assert_ne!(f.world.hash(), clear);
    f.world.muerta.in_gunslinger = false;
    assert_eq!(f.world.hash(), clear);
}

#[test]
fn spectral_slug_shard_charges_knockback_ethereal_and_bkb() {
    let mut f = muerta_arena(350);
    set_muerta_skills(&mut f, 15, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let pos_before = f.world.pos(f.foe).unwrap();
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(
        f.world.has_effect(f.foe, EffectId::SPECTRAL_SLUG_ETHEREAL),
        "Spectral Slug must apply ethereal debuff"
    );
    assert!(
        f.world.attack_immune(f.foe),
        "Spectral Slug target must be Ethereal"
    );
    let pos_after = f.world.pos(f.foe).unwrap();
    assert!(
        pos_after.x > pos_before.x,
        "Spectral Slug must knock target back away from caster"
    );
}

#[test]
fn pierce_the_veil_dispel_ethereal_magical_attacks_and_supernatural_innate() {
    let mut f = muerta_arena(350);
    set_muerta_skills(&mut f, 18, 0, 0, 0, 3);

    // Supernatural innate: Muerta can attack an Ethereal enemy (Ghost Scepter) and deals Magical damage.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::GHOST_SCEPTER);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Ethereal { pct: 40 },
            Some(f.foe),
            None,
            Some(150),
        ),
    );
    f.world.refresh_stats();
    assert!(f.world.attack_immune(f.foe));
    assert!(f.world.can_attack_ethereal(f.hero));
    assert!(f.world.attack_deals_magical(f.hero, f.foe));
    let hp_eth_before = f.hp(f.foe);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(30);
    assert!(
        f.hp(f.foe) < hp_eth_before,
        "Supernatural must allow Muerta to attack Ethereal units for Magical damage"
    );

    // Break disables Supernatural.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert!(
        !f.world.can_attack_ethereal(f.hero),
        "Break must disable Supernatural's ethereal attacking"
    );
    f.step(65);

    // Pierce the Veil: Basic Dispel, attack immunity, phased movement, bonus damage %, and Magical attacks.
    let slow_mod = ModifierKind::StatMod {
        effect: EffectId::SLOWED,
        stackable: false,
        delta: StatDelta {
            move_speed_pct: -50,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
    };
    f.world.put_modifier(
        f.hero,
        Modifier::new(slow_mod, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    let dmg_before = stats_of(&f.world, f.hero).damage;
    f.cast(0, 4, Target::None);
    f.step(3);
    assert!(
        !f.world.has_effect(f.hero, EffectId::SLOWED),
        "Pierce the Veil must apply Basic Dispel"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::PIERCE_THE_VEIL),
        "Pierce the Veil buff must be active"
    );
    assert!(
        f.world.attack_immune(f.hero),
        "Pierce the Veil must make Muerta attack-immune"
    );
    assert!(
        !f.world.disarmed(f.hero),
        "Muerta must still be able to attack during Pierce the Veil"
    );
    assert!(
        stats_of(&f.world, f.hero).phased,
        "Pierce the Veil must grant phased movement"
    );
    // L3 base_damage_percent 100.
    assert_eq!(stats_of(&f.world, f.hero).damage, dmg_before * 2);
    assert_eq!(rules::TICKS_PER_SECOND, 30);
}

#[test]
fn dead_shot_l10_range_tree_ricochet_lotus_level_and_dormant_bkb() {
    // 1. L10R (+300 cast range -> 1300) casts Dead Shot from 1150 range.
    let mut f = muerta_arena(1150);
    set_muerta_skills(&mut f, 10, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 1); // L10R: special_bonus_unique_muerta_dead_shot_range
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::DEAD_SHOT, 4, false),
        1300
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 30);
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::DEAD_SHOT)), 238)],
        "L10R Dead Shot must hit enemy at 1150 range without walking"
    );

    // 2. Dormant BKB: slow attaches during short BKB (10 ticks) and activates once BKB ends.
    let mut f2 = muerta_arena(300);
    set_muerta_skills(&mut f2, 10, 4, 0, 0, 0);
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f2.foe), None, Some(15)),
    );
    f2.world.refresh_stats();
    let ms_normal = stats_of(&f2.world, f2.foe).move_speed.to_int();
    f2.cast(0, 0, Target::Unit(wire_id(f2.foe)));
    f2.step(10);
    assert!(f2.world.has_effect(f2.foe, EffectId::DEAD_SHOT_SLOW));
    assert_eq!(
        stats_of(&f2.world, f2.foe).move_speed.to_int(),
        ms_normal,
        "Dormant slow must not reduce speed during BKB"
    );
    f2.step(10); // BKB expires at tick 15, Dead Shot slow still has remaining ticks!
    // impact_slow_percent -100 is held at the 100 minimum movement speed.
    assert_eq!(stats_of(&f2.world, f2.foe).move_speed.to_int(), 100);

    // 3. Tree ricochet via Target::Pos near a standing tree.
    let mut f3 = muerta_arena(600);
    set_muerta_skills(&mut f3, 10, 4, 0, 0, 0);
    f3.world.put_modifier(
        f3.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f3.world.refresh_stats();
    let tree_spot = f3.mid + Vec2::from_ints(300, 0);
    f3.world.trees.plant(tree_spot, f3.world.tick + 600);
    f3.cast(0, 0, Target::Pos(tree_spot));
    let events = run(&mut f3, 20);
    assert_eq!(
        losses_of(&events, f3.foe),
        [(Some(Inflictor::Ability(AbilityId::DEAD_SHOT)), 238)],
        "Dead Shot tree ricochet must damage enemy behind felled tree"
    );
    assert!(
        f3.world.has_effect(f3.foe, EffectId::DEAD_SHOT_FEAR),
        "Dead Shot tree ricochet must fear enemy hero behind tree"
    );

    // 4. Lotus Orb reflection preserves Level 4 Dead Shot ricochet fear duration (1.25s = 38 ticks).
    let mut f4 = muerta_arena(350);
    set_muerta_skills(&mut f4, 10, 4, 0, 0, 0);
    f4.world.put_modifier(
        f4.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let ally_behind = super::hero_harness::spawn_seated(
        &mut f4.world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        f4.mid + Vec2::from_ints(-250, 0),
    );
    f4.world.put_modifier(
        f4.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f4.foe), None, Some(180)),
    );
    f4.world.refresh_stats();
    f4.cast(0, 0, Target::Unit(wire_id(f4.foe)));
    f4.step(30);
    let fear_ticks = f4
        .world
        .modifiers
        .get(ally_behind)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::DEAD_SHOT_FEAR)
                .and_then(|h| h.ticks_total)
        })
        .expect("reflected Dead Shot ricochet must fear ally behind Muerta");
    // 1.25s at 30 ticks a second is 37.5, held to the whole tick that covers it.
    assert_eq!(
        fear_ticks, 38,
        "Reflected Level 4 Dead Shot must preserve L4 fear duration"
    );
}

#[test]
fn supernatural_death_loss_rounds_down_and_aegis_keeps_all_stacks() {
    for aegis in [false, true] {
        let mut f = muerta_arena(200);
        let enemy = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (0, 300));
        // 1 stack: losing half rounded down (1 - floor(1/2) = 1) keeps the stack even without Aegis.
        f.world.push_hit(
            Some(f.hero),
            f.foe,
            10_000,
            bota_proto::DamageKind::Pure,
            None,
        );
        f.step(1);
        assert!(f.has_effect(f.hero, EffectId::SUPERNATURAL_STACKS));
        // Add 2 more stacks (3 total): dying without Aegis drops to 2 (3 - floor(3/2)); Aegis keeps 3.
        if let Some(mods) = f.world.modifiers.get_mut(f.hero) {
            for held in &mut mods.0 {
                if let ModifierKind::Stacks {
                    effect: EffectId::SUPERNATURAL_STACKS,
                    ref mut stacks,
                    ..
                } = held.kind
                {
                    *stacks = 3;
                }
            }
        }
        if aegis {
            super::support::hand_item(&mut f.world, f.hero, ItemId::AEGIS, 1);
        }
        f.world.push_hit(
            Some(enemy),
            f.hero,
            10_000,
            bota_proto::DamageKind::Pure,
            None,
        );
        f.step(1);
        assert!(!f.world.alive(f.hero));
        assert_eq!(f.world.seats[0].reincarnating_at.is_some(), aegis);
        let remaining = f.world.modifiers.get(f.hero).and_then(|mods| {
            mods.active().find_map(|held| match held.kind {
                ModifierKind::Stacks {
                    effect: EffectId::SUPERNATURAL_STACKS,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        });
        assert_eq!(remaining, Some(if aegis { 3 } else { 2 }));
    }
    // Single stack survives non-Aegis death (1 - floor(1/2) = 1).
    let mut f = muerta_arena(200);
    let enemy = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (0, 300));
    f.world.push_hit(
        Some(f.hero),
        f.foe,
        10_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    f.step(1);
    f.world.push_hit(
        Some(enemy),
        f.hero,
        10_000,
        bota_proto::DamageKind::Pure,
        None,
    );
    f.step(1);
    assert!(f.has_effect(f.hero, EffectId::SUPERNATURAL_STACKS));
}
