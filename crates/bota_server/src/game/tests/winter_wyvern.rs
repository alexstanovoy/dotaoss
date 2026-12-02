//! End-to-end simulation tests for Winter Wyvern (`npc_dota_hero_winter_wyvern`, Dota 7.42).

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, EffectId, Fixed, HeroId, ItemId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Hit, Modifier, RemovalReason, TeardownReason, wire_id};

#[test]
fn winter_wyvern_l1_stats_match_742_vpk_and_replay() {
    let f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 400);
    let st = stats_of(&f.world, f.hero);

    // INT primary, STR 22, AGI 16, INT 26; HP 200 + 22*20 = 640; MP 75 + 26*12 = 387;
    // MS 285, Range 450, Projectile speed 700, BAT 1700ms.
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(22));
    assert_eq!(st.attributes.agility, Fixed::from_int(16));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(26));
    assert_eq!(st.max_hp, Fixed::from_int(640));
    assert_eq!(st.max_mana, Fixed::from_int(387));
    assert_eq!(st.move_speed, Fixed::from_int(285));
    assert_eq!(st.attack_range, Fixed::from_int(450));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(700)));
    assert_eq!(st.attack_time, 1700);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::ELDWURMS_EDDA), 1);
}

#[test]
fn arctic_burn_grants_flying_range_current_hp_dot_and_scepter_toggle() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    let base_range = stats_of(&f.world, f.hero).attack_range.to_int();

    // Cast L4 Arctic Burn (slot 0): +325 attack range, flying + unobstructed movement.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert!(f.has_effect(f.hero, EffectId::ARCTIC_BURN_FLIGHT));
    let st = stats_of(&f.world, f.hero);
    assert!(st.flies && st.unobstructed_movement);
    assert_eq!(st.attack_point, 100);
    assert_eq!(st.attack_range.to_int(), base_range + 325);

    // Landing an attack applies ARCTIC_BURN_SLOW + periodic current-HP% Magical damage,
    // and repeat non-Scepter attacks refresh its duration (Dota 7.42a).
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    let foe_hp_before = f.hp(f.foe);
    f.world.on_attack_landed_winter_wyvern(f.hero, f.foe);
    assert!(f.has_effect(f.foe, EffectId::ARCTIC_BURN_SLOW));
    f.step(20);
    let left_before_refresh = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCTIC_BURN_SLOW)
                .and_then(|h| h.ticks_left)
        })
        .expect("ARCTIC_BURN_SLOW active");
    f.world.on_attack_landed_winter_wyvern(f.hero, f.foe);
    let left_after_refresh = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCTIC_BURN_SLOW)
                .and_then(|h| h.ticks_left)
        })
        .expect("ARCTIC_BURN_SLOW refreshed");
    assert!(
        left_after_refresh > left_before_refresh + 10,
        "Non-Scepter repeat Arctic Burn attack must refresh debuff duration (before={left_before_refresh}, after={left_after_refresh})"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Arctic Burn DoT must deal periodic current-HP% Magical damage"
    );

    // Scepter turns Arctic Burn into a toggle spending initial activation mana (115 at L4)
    // and draining 20 mana/s with +25% bonus MS; toggling OFF costs 0 mana.
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Replaced, |_| true);
    grant_scepter(&mut f.world, f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();
    let mana_before = f.world.mana.get(f.hero).expect("mana").mana;
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert_eq!(
        f.world.mana.get(f.hero).expect("mana").mana,
        mana_before - Fixed::from_int(115),
        "Scepter Arctic Burn toggle ON must spend L4 activation mana (115)"
    );
    let view = f.world.view(Team::Radiant);
    let burn = &view.unit(wire_id(f.hero)).expect("wyvern").abilities[0];
    assert!(burn.on);
    assert_eq!(burn.mana_cost, Some(0));
    assert!(f.has_effect(f.hero, EffectId::ARCTIC_BURN_FLIGHT));
    assert!(stats_of(&f.world, f.hero).move_speed.to_int() > ms_before);

    let mp_start = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    f.step(30);
    let mp_after_1s = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    assert!(
        mp_after_1s < mp_start,
        "Scepter Arctic Burn toggle must drain mana per second"
    );
    // Toggle off cleanly with 0 cooldown.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    assert!(!f.has_effect(f.hero, EffectId::ARCTIC_BURN_FLIGHT));
}

#[test]
fn splinter_blast_harmless_to_primary_shatters_onto_secondary_and_l25_stun() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 450);
    f.set_level_and_skills(f.hero, 25, [1, 4, 1, 1, 1]);
    f.world.learn_talent(f.hero, TalentSlot(6)); // L25L: +1s Splinter Blast stun
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );

    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let secondary = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(150, 0));
    let primary_hp_before = f.hp(f.foe);
    let sec_hp_before = f.hp(secondary);

    // Cast Splinter Blast (slot 1) on `f.foe`.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    f.step(30);

    assert_eq!(
        f.hp(f.foe),
        primary_hp_before,
        "Splinter Blast must deal zero damage to its primary target"
    );
    assert!(!f.has_effect(f.foe, EffectId::SPLINTER_BLAST_SLOW));
    assert!(
        f.hp(secondary) < sec_hp_before - Fixed::from_int(150),
        "Splinter Blast must shatter Magical damage onto nearby enemies"
    );
    assert!(f.has_effect(secondary, EffectId::SPLINTER_BLAST_SLOW));
    assert!(
        f.world.held(secondary),
        "L25L talent must stun secondary Splinter Blast targets"
    );
}

#[test]
fn cold_embrace_allies_only_physical_immune_heals_and_shard_damage_buff() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);

    // Refuses enemy target.
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe))),
        "Cold Embrace must be friendly-only"
    );

    // Shard reduces Cold Embrace cooldown by 4s (15s -> 11s = 330 ticks).
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::COLD_EMBRACE, 4),
        15 * 30
    );
    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::COLD_EMBRACE, 4),
        11 * 30
    );

    // Self-cast Cold Embrace at half HP: stuns, grants 100% Physical immunity, heals, and grants
    // Shard +60% attack damage buff upon expiry.
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let dmg_before = stats_of(&f.world, f.hero).damage;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.hero)))
    );
    assert!(f.has_effect(f.hero, EffectId::COLD_EMBRACE));
    assert!(f.world.held(f.hero));

    // Physical damage is 100% blocked.
    let hp_pre_phys = f.hp(f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        250,
        DamageKind::Physical,
        10_000,
    ));
    f.step(1);
    assert!(
        f.hp(f.hero) >= hp_pre_phys,
        "Cold Embrace must grant 100% Physical damage immunity"
    );

    // Step past 4.0s duration (120 ticks): healed and gains Shard damage buff.
    f.step(125);
    assert!(!f.has_effect(f.hero, EffectId::COLD_EMBRACE));
    assert!(f.hp(f.hero) > hp_pre_phys, "Cold Embrace must heal target");
    assert!(
        f.has_effect(f.hero, EffectId::COLD_EMBRACE_DAMAGE_BUFF),
        "Shard Cold Embrace must grant +60% damage buff on expiry"
    );
    assert!(stats_of(&f.world, f.hero).damage > dmg_before);
}

#[test]
fn winters_curse_pierces_primary_bkb_and_protects_taunted_units_from_other_enemies() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 450);
    f.set_level_and_skills(f.hero, 18, [1, 1, 1, 3, 1]);

    // Give foe BKB (Debuff Immunity) and spawn an allied Dire creep right next to foe.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let foe_ally = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(100, 0));

    let immune_ally = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 150));
    f.world.put_modifier(
        immune_ally,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    // Cast Winter's Curse (slot 3) through BKB.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::WINTERS_CURSE_AURA));
    assert!(f.world.held(f.foe), "Winter's Curse must pierce BKB");
    assert!(
        f.has_effect(foe_ally, EffectId::WINTERS_CURSE_TAUNT),
        "Nearby ally of cursed target must be taunted"
    );
    assert_eq!(f.world.taunted_by(foe_ally), Some(f.foe));
    assert!(!f.has_effect(immune_ally, EffectId::WINTERS_CURSE_TAUNT));

    let other_enemy = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (0, 300));
    let primary_before = f.hp(f.foe);
    let ally_before = f.hp(foe_ally);
    for target in [f.foe, foe_ally] {
        f.world
            .push_hit(Some(other_enemy), target, 400, DamageKind::Magical, None);
    }
    f.step(1);
    assert_eq!(f.hp(f.foe), primary_before);
    assert_eq!(f.hp(foe_ally), ally_before);

    f.world
        .push_hit(Some(f.hero), f.foe, 100, DamageKind::Magical, None);
    f.step(1);
    assert!(
        f.hp(f.foe) < primary_before,
        "Wyvern can damage the cursed target"
    );

    // If foe's own taunted ally kills foe during Winter's Curse, kill credits Winter Wyvern!
    assert_eq!(f.world.winters_curse_override(f.foe), Some(f.hero));
}

#[test]
fn eldwurms_edda_starts_in_inventory_and_unlocks_at_ten_minutes() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    f.step(1);
    let held_at_start = f
        .world
        .inventory
        .get(f.hero)
        .unwrap()
        .neutral
        .is_some_and(|n| n.artifact.id == ItemId::ELDWURMS_EDDA);

    let horn = f.world.schedule().horn;
    f.world.clock_shift.game = horn + 420 * rules::TICKS_PER_SECOND;
    f.step(1);
    let ready_at_seven = f.world.check_consume_edda(f.hero, 0).is_ok();
    f.world.clock_shift.game = horn + 600 * rules::TICKS_PER_SECOND;
    f.step(1);
    let ready_at_ten = f.world.check_consume_edda(f.hero, 0).is_ok();

    assert_eq!(
        (held_at_start, ready_at_seven, ready_at_ten),
        (true, false, true)
    );
}

#[test]
fn eldwurms_edda_is_consumed_after_ten_minutes_and_survives_respawn() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    let int_before = stats_of(&f.world, f.hero).attributes.intelligence;
    let spent = f.world.abilities.get(f.hero).expect("book").points_spent();

    f.world.clock_shift.game = f.world.schedule().horn + 600 * rules::TICKS_PER_SECOND;
    f.step(1);
    assert!(!f.has_effect(f.hero, EffectId::ELDWURMS_EDDA));
    assert!(f.world.check_consume_edda(f.hero, 3).is_err());
    f.order(
        0,
        bota_proto::Order::ConsumeEdda {
            slot: AbilitySlot(0),
        },
    );
    assert!(f.has_effect(f.hero, EffectId::ELDWURMS_EDDA));
    let intelligence = stats_of(&f.world, f.hero).attributes.intelligence;
    assert_eq!(intelligence, int_before + Fixed::from_int(11));
    assert_eq!(f.world.carried_level(f.hero, AbilityId::ARCTIC_BURN), 5);
    let book = f.world.abilities.get(f.hero).expect("book");
    assert_eq!(book.max_level(AbilityId::ARCTIC_BURN), 5);
    assert_eq!(book.points_spent(), spent);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::ARCTIC_BURN, 5),
        555,
    );
    assert!(f.world.check_consume_edda(f.hero, 1).is_err());

    f.world
        .push_hit(None, f.hero, 20_000, DamageKind::Pure, None);
    f.step(1);
    assert!(f.world.seats[0].dead());
    f.world.seats[0].respawn_left = 1;
    f.world.tick_respawns();
    let hero = f.world.seats[0].unit.expect("wyvern respawned");
    assert_eq!(f.world.carried_level(hero, AbilityId::ARCTIC_BURN), 5);
    assert!(f.has_effect(hero, EffectId::ELDWURMS_EDDA));
    assert_eq!(
        stats_of(&f.world, hero).attributes.intelligence,
        intelligence
    );

    f.world
        .teardown_unit_combat_state(hero, TeardownReason::Reset);
    assert!(f.world.winter_wyvern.edda_granted.is_empty());
    assert!(f.world.winter_wyvern.arctic_burn_hits.is_empty());
}

#[test]
fn arriving_hero_extends_winters_curse_without_restarting_high_resistance_taunt() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 430);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 1]);
    let ally = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (510, 0));
    let entrant = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (1400, 0));
    f.world.put_modifier(
        ally,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::ELDWURMS_EDDA,
                dispel: bota_core::Dispel::No,
                stackable: false,
                delta: bota_core::StatDelta {
                    status_resist_pct: 75,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            None,
            None,
            Some(180),
        ),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.foe)))
    );
    let start = f.hp(f.foe);
    f.step(40);
    assert!(f.hp(f.foe) < start);
    f.world.transform.get_mut(entrant).expect("transform").pos = f.mid + Vec2::from_ints(510, 100);
    f.step(71);
    assert!(f.has_effect(f.foe, EffectId::WINTERS_CURSE_AURA));
    assert_eq!(f.world.taunted_by(entrant), Some(f.foe));
}

#[test]
fn splinter_blast_primary_survives_disjoint_and_reflection_keeps_level_four() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 740);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    let radiant_at = f.pos(f.hero) - Vec2::from_ints(100, 0);
    let dire_at = f.pos(f.foe) + Vec2::from_ints(100, 0);
    let radiant = spawn_creep(&mut f.world, Team::Radiant, radiant_at);
    let dire = spawn_creep(&mut f.world, Team::Dire, dire_at);
    for unit in [f.hero, f.foe, radiant, dire] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(200)),
        );
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(200)),
    );
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    f.world.disjoint(f.foe);
    let hits: Vec<_> = (0..80)
        .flat_map(|_| f.world.step())
        .filter_map(|event| match event {
            crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::SPLINTER_BLAST)),
                        ..
                    },
                ..
            } => Some((target, amount)),
            _ => None,
        })
        .collect();
    assert!(hits.contains(&(wire_id(dire), 320)));
    assert!(hits.contains(&(wire_id(radiant), 320)));
}

#[test]
fn arctic_burn_fells_trees_and_restores_the_attack_point_on_natural_expiry() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 1000);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    let pos = f.pos(f.hero);
    f.world.trees.plant(pos, f.world.tick + 300);
    f.world.lay_passability();
    f.step(211);
    assert!(f.world.trees.planted().is_empty());
    assert!(f.world.landing_clear(f.hero, f.pos(f.hero)));
    assert_eq!(stats_of(&f.world, f.hero).attack_point, 250);
}

#[test]
fn transferred_linkens_blocks_splinter_blast_while_primary_is_astraled() {
    for shield in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 650);
        f.set_level_and_skills(f.hero, 7, [0, 4, 0, 0, 0]);
        let od = f.spawn_seated(2, Team::Dire, HeroId::OBSIDIAN_DESTROYER, (750, 0));
        f.set_level_and_skills(od, 7, [0, 4, 0, 0]);
        let neighbor = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(800, 0));
        for unit in [f.hero, f.foe, od, neighbor] {
            f.world.set_order(unit, crate::game::UnitOrder::Stand);
        }
        let target = Target::Unit(wire_id(f.foe));
        assert!(f.world.begin_ability(f.hero, AbilitySlot(1), target));
        if shield {
            f.world.put_modifier(
                f.foe,
                crate::game::Modifier::new(ModifierKind::SpellBlock, None, None, Some(100)),
            );
        }
        assert!(f.world.begin_ability(od, AbilitySlot(1), target));
        assert!(stats_of(&f.world, f.foe).out_of_world);
        let hp = f.hp(neighbor);
        f.step(70);
        assert!(stats_of(&f.world, f.foe).out_of_world);
        assert!(!f.has_effect(f.foe, EffectId::SPHERE_TARGET));
        assert_eq!(f.hp(neighbor) < hp, !shield);
    }
}

#[test]
fn basic_dispel_removes_arctic_burn_slow() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 250);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 0]);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    f.world.on_attack_landed_winter_wyvern(f.hero, f.foe);
    assert!(f.has_effect(f.foe, EffectId::ARCTIC_BURN_SLOW));
    f.world.dispel(
        f.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!f.has_effect(f.foe, EffectId::ARCTIC_BURN_SLOW));
}

#[test]
fn overlapping_free_pathing_defers_tree_felling_until_all_sources_end() {
    use bota_core::{Dispel, ModFlags, StatDelta};

    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 1000);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    let pos = f.pos(f.hero);
    f.world.trees.plant(pos, f.world.tick + 600);
    f.world.lay_passability();
    // Add a second overlapping free-pathing source (e.g., unobstructed flight) lasting longer.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::FIREFLY,
                dispel: Dispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::FREE_PATHING,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();

    // Arctic Burn expires at ~210 ticks; tree must remain standing while second source holds.
    f.step(220);
    assert!(
        !f.has_effect(f.hero, EffectId::ARCTIC_BURN_FLIGHT),
        "Arctic Burn expired"
    );
    assert!(
        !f.world.trees.planted().is_empty(),
        "overlapping free-pathing source must defer tree felling"
    );

    // Dispelling the final free-pathing source triggers landing and fells the tree once.
    f.world.dispel(
        f.hero,
        crate::game::Dispel::Buffs,
        crate::game::DispelPower::Basic,
    );
    f.step(1);
    assert!(
        f.world.trees.planted().is_empty(),
        "ending the final free-pathing source must fell overlapping tree"
    );
    assert!(f.world.landing_clear(f.hero, f.pos(f.hero)));
}

#[test]
fn losing_flight_while_tree_walking_relocates_off_impassable_cliff() {
    use bota_core::{Dispel, ModFlags, StatDelta};

    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 1000);
    f.world.clearance = crate::game::Clearance::of_map(f.world.map);
    f.world.tree_clearance = f.world.clearance.terrain_only();
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    // Find a terrain-blocked cliff spot on the map where tree-walking alone cannot stand.
    let cliff = (0..120)
        .flat_map(|ix| (0..120).map(move |iy| Vec2::from_ints(2000 + ix * 128, 2000 + iy * 128)))
        .find(|&p| !f.world.tree_clearance.stands_clear(p))
        .expect("impassable terrain cell on map");
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::NATURES_GUISE,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::TREE_WALKING,
            },
            Some(f.hero),
            None,
            Some(600),
        ),
    );
    f.world.transform.get_mut(f.hero).expect("pos").pos = cliff;
    f.world.refresh_stats();
    f.step(1);

    // Expire Arctic Burn flight while retaining TREE_WALKING -> must relocate off cliff!
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT
        });
    f.step(1);
    assert!(stats_of(&f.world, f.hero).tree_walking);
    assert!(!stats_of(&f.world, f.hero).flies);
    assert!(
        f.world.tree_walk_landing_clear(f.hero, f.pos(f.hero)),
        "losing flight while retaining tree-walking must relocate off impassable cliff"
    );
}

#[test]
fn losing_flight_during_banish_defers_and_settles_when_banish_ends() {
    let mut f = HeroTestFixture::new(HeroId::WINTER_WYVERN, 1000);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), Target::None));
    let pos = f.pos(f.hero);
    f.world.trees.plant(pos, f.world.tick + 600);
    f.world.lay_passability();
    f.step(1);

    // Banish for 12 ticks, end flight while banished: tree stays until banish finishes.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::MantaPhase, Some(f.hero), None, Some(12)),
    );
    f.world.refresh_stats();
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT
        });
    f.step(3);
    assert!(f.world.is_out_of_world(f.hero));
    assert!(
        !f.world.trees.planted().is_empty(),
        "landing settlement must defer while banished"
    );
    f.step(12);
    assert!(!f.world.is_out_of_world(f.hero));
    assert!(
        f.world.trees.planted().is_empty(),
        "deferred landing must fell overlapping tree as soon as banish ends"
    );
    assert!(f.world.landing_clear(f.hero, f.pos(f.hero)));
}
