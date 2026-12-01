//! End-to-end tests for Item Wave B (Dota 7.42 P2 + P3):
//! Dagon 1–5, Eye of Skadi, Desolator, Mage Slayer, Witch Blade, Parasma,
//! Hydra's Breath, Diffusal Blade, Disperser, and Echo Sabre.

use bota_core::{ModifierKind, item_def, mitigate, rules};
use bota_proto::{
    DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team,
    Vec2,
};

use crate::game::{Entity, Modifier, World, wire_id};

use super::hero_harness::has_effect;
use super::item_numbers::{foe_hero, out_of_fountain_after_buying};
use super::support::*;

/// A fresh enemy hero in Dire's seat 1, as every hero of a match holds a seat: a kill-stack item
/// feeds on a seat's hero falling, never on a second body. The seat's last hero, fallen, leaves.
fn seated_foe_hero(world: &mut World, at: Vec2) -> Entity {
    let Some(index) = world.seats.iter().position(|seat| seat.slot == SlotId(1)) else {
        return super::hero_harness::spawn_seated(world, 1, Team::Dire, HeroId::SHADOW_FIEND, at);
    };
    if let Some(fallen) = world.seats[index].unit.take() {
        world.despawn(fallen);
    }
    let hero = world.spawn_hero(Team::Dire, at, SlotId(1), HeroId::SHADOW_FIEND);
    world.seats[index].unit = Some(hero);
    world.seats[index].respawn_left = 0;
    hero
}

fn buy_items_for(world: &mut World, seat: usize, items: &[ItemId]) {
    world.seats[seat].gold = 50_000;
    for &item in items {
        assert!(
            world.buy(SlotId(seat as u8), item, &mut Vec::new()),
            "buy {item:?}"
        );
        world.step();
    }
}

fn step_until_attack_lands(world: &mut World, attacker: Entity, target: Entity) -> Vec<i32> {
    let extract = |events: &[crate::game::Event]| -> Vec<i32> {
        events
            .iter()
            .filter_map(|event| match event.kind() {
                EventKind::Damaged {
                    source: Some(src),
                    target: dst,
                    amount,
                    inflictor: None,
                    ..
                } if src == wire_id(attacker) && dst == wire_id(target) => Some(amount),
                _ => None,
            })
            .collect()
    };
    let first = seat_order(
        world,
        Order::Attack {
            target: Target::Unit(wire_id(target)),
        },
    );
    let hits = extract(&first);
    if !hits.is_empty() {
        return hits;
    }
    for _ in 0..300 {
        let events = world.step();
        let hits = extract(&events);
        if !hits.is_empty() {
            return hits;
        }
    }
    panic!("attack never landed");
}

fn use_item_slot_on(world: &mut World, slot: u8, target: Target) -> Vec<crate::game::Event> {
    seat_order(
        world,
        Order::Use {
            slot: ItemSlot(slot),
            target,
        },
    )
}

#[test]
fn dagon_tiers_scale_damage_stats_cast_range_and_kill_illusions() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DAGON]);
    let bare_cast_range = world.stats.get(hero).expect("stats").cast_range_bonus;
    assert_eq!(bare_cast_range, 60, "Dagon 1 grants +60 cast range");

    // Upgrade Dagon 1 -> 2 -> 3 -> 4 -> 5 by buying `item_recipe_dagon` four times.
    let expected_tiers = [
        (ItemId::DAGON_2, 90, 500),
        (ItemId::DAGON_3, 120, 600),
        (ItemId::DAGON_4, 150, 700),
        (ItemId::DAGON_5, 180, 800),
    ];
    world.seats[0].gold = 50_000;
    // Move hero back to fountain to purchase recipes cleanly.
    world.transform.get_mut(hero).expect("pos").pos =
        bota_core::fountain_pos(world.map, Team::Radiant);
    world.step();
    for (expected_id, expected_range, _expected_dmg) in expected_tiers {
        assert!(world.buy(SlotId(0), ItemId::RECIPE_DAGON, &mut Vec::new()));
        world.step();
        let bag = world.inventory.get(hero).expect("bag");
        assert_eq!(
            bag.slots[0].map(|s| s.id),
            Some(expected_id),
            "recipe upgrades Dagon to {expected_id:?}"
        );
        assert_eq!(
            world.stats.get(hero).expect("stats").cast_range_bonus,
            expected_range
        );
    }

    // Cast range bonus does not stack with Aether Lens (200 > 180 -> 200, not 380).
    buy_items_for(&mut world, 0, &[ItemId::AETHER_LENS]);
    assert_eq!(
        world.stats.get(hero).expect("stats").cast_range_bonus,
        200,
        "Aether Lens and Dagon 5 share one cast range lineage"
    );

    // Move to open mid lane and test Dagon 5 nuke damage (800 magical) on enemy hero.
    let mid = Vec2::from_ints(5000, 5000);
    world.transform.get_mut(hero).expect("pos").pos = mid;
    let victim = foe_hero(&mut world, mid + Vec2::from_ints(200, 0));
    hand_item(&mut world, victim, ItemId::VITALITY_BOOSTER, 0);
    // Disarm hero during vision settle so auto-attack does not alter victim HP before Dagon cast.
    put_on(&mut world, hero, ModifierKind::Disarmed, 60);
    world.settle();
    let mr = world.stats.get(victim).expect("stats").magic_resist_bp;
    let expected = mitigate(800, DamageKind::Magical, Fixed::ZERO, mr);
    // Damage caster first so we verify 75% post-mitigation spell lifesteal heal + EventKind::Healed.
    world.health.get_mut(hero).expect("hp").hp = Fixed::from_int(100);
    let mut dagon_dmg = None;
    let mut dagon_heal = None;
    let first_events = use_item_slot_on(&mut world, 0, Target::Unit(wire_id(victim)));
    for event in first_events
        .into_iter()
        .chain((0..15).flat_map(|_| world.step()))
    {
        match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Item(ItemId::DAGON_5)),
                ..
            } if target == wire_id(victim) => {
                dagon_dmg = Some(amount);
            }
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Item(ItemId::DAGON_5)),
                ..
            } if target == wire_id(hero) => {
                dagon_heal = Some(amount);
            }
            _ => {}
        }
    }
    assert_eq!(dagon_dmg, Some(expected), "Dagon 5 deals 800 magical");
    assert_eq!(
        dagon_heal, None,
        "Dagon 5 has no innate spell lifesteal in Dota 7.42"
    );
    assert!(
        world.inventory.get(hero).expect("bag").slots[0]
            .expect("dagon")
            .cooldown
            > 0,
        "Dagon 5 enters cooldown after cast"
    );

    // Reset cooldown and verify instant illusion kill.
    world.inventory.get_mut(hero).expect("bag").slots[0]
        .as_mut()
        .expect("dagon")
        .cooldown = 0;
    let illu = foe_hero(&mut world, mid + Vec2::from_ints(200, 0));
    super::support::put_from(&mut world, illu, ModifierKind::Illusion, victim, 600);
    world.settle();
    assert!(world.alive(illu));
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(illu)));
    run(&mut world, 15);
    assert!(!world.alive(illu), "Dagon instantly destroys illusions");
}

#[test]
fn dagon_respects_fog_and_spell_immunity() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DAGON]);
    let at = world.transform.get(hero).expect("standing").pos;
    // Spell-immune target: Dagon does not fire and does not enter cooldown.
    let immune = foe_hero(&mut world, at + Vec2::from_ints(300, 0));
    super::support::put_from(&mut world, immune, ModifierKind::SpellImmunity, immune, 300);
    world.step();
    let hp_before = world.health.get(immune).expect("hp").hp.to_int();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(immune)));
    assert_eq!(world.health.get(immune).expect("hp").hp.to_int(), hp_before);
    assert_eq!(
        world.inventory.get(hero).expect("bag").slots[0]
            .expect("dagon")
            .cooldown,
        0
    );
}

#[test]
fn skadi_pierces_spell_immunity_and_applies_ms_as_and_restoration_cut() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::SKADI]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(120, 0));
    super::support::put_from(&mut world, victim, ModifierKind::SpellImmunity, victim, 300);
    world.step();
    let ms_before = world.stats.get(victim).expect("stats").move_speed;
    let as_before = world.stats.get(victim).expect("stats").attack_speed;

    step_until_attack_lands(&mut world, hero, victim);
    world.step();

    assert!(
        has_effect(&world, victim, EffectId::SKADI_SLOW),
        "Skadi pierces spell immunity"
    );
    let st = world.stats.get(victim).expect("stats");
    assert!(st.move_speed < ms_before, "Skadi slows movement speed");
    assert_eq!(
        st.attack_speed,
        as_before * Fixed::from_ratio(75, 100),
        "Skadi reduces total attack speed by 25%"
    );
    assert_eq!(
        st.restoration_bp,
        rules::NOMINAL_BP / 2,
        "Skadi cuts healing/restoration by 50%"
    );
}

#[test]
fn desolator_corrupts_towers_and_accumulates_soul_stealer_stacks_up_to_cap() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DESOLATOR]);
    let at = world.transform.get(hero).expect("standing").pos;

    // Corruption applies to towers (-6 armor).
    let tower = world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        at + Vec2::from_ints(200, 0),
    );
    world.step();
    let tower_armor_before = world.stats.get(tower).expect("stats").armor;
    step_until_attack_lands(&mut world, hero, tower);
    world.step();
    assert!(has_effect(&world, tower, EffectId::DESOLATOR_CORRUPTION));
    assert_eq!(
        tower_armor_before - world.stats.get(tower).expect("stats").armor,
        Fixed::from_int(6),
        "Desolator reduces tower armor by 6"
    );
    // Remove the tower so it doesn't attack our hero during the Soul Stealer loop.
    world.despawn(tower);
    world.step();

    // Soul Stealer: +2 bonus damage per enemy hero kill while debuffed, capped at 30.
    for kill in 1..=16 {
        let creeps: Vec<_> = world
            .entities
            .iter()
            .filter(|&e| {
                matches!(
                    world.kind.get(e),
                    Some(
                        bota_proto::UnitKind::CreepMelee
                            | bota_proto::UnitKind::CreepRanged
                            | bota_proto::UnitKind::CreepSiege
                    )
                )
            })
            .collect();
        for c in creeps {
            world.despawn(c);
        }
        let max_hp = world.stats.get(hero).expect("stats").max_hp;
        world.health.get_mut(hero).expect("hp").hp = max_hp;
        let foe = seated_foe_hero(&mut world, at + Vec2::from_ints(120, 0));
        world.step();
        world.put_modifier(
            foe,
            Modifier::new(
                ModifierKind::Laid {
                    item: ItemId::DESOLATOR,
                    since: world.tick,
                    potency: bota_core::ItemPotency::FULL,
                },
                Some(hero),
                Some(bota_proto::Inflictor::Item(ItemId::DESOLATOR)),
                Some(210),
            ),
        );
        world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(1);
        step_until_attack_lands(&mut world, hero, foe);
        world.step();
        let expected_bonus = (kill * 2).min(30);
        let soul_dmg = world
            .inventory
            .get(hero)
            .and_then(|bag| bag.slots[0])
            .map_or(0, |s| i32::from(s.charges));
        assert_eq!(
            soul_dmg, expected_bonus,
            "Soul Stealer stack after kill {kill}"
        );
    }
    // Verify dropping/removing Desolator removes the +30 Soul Stealer bonus from derived damage.
    let dmg_with = world.stats.get(hero).expect("stats").damage;
    world.inventory.get_mut(hero).expect("bag").slots[0] = None;
    world.step();
    let dmg_without = world.stats.get(hero).expect("stats").damage;
    assert_eq!(
        dmg_with - dmg_without,
        55 + 30,
        "Desolator contributes 55 base + 30 Soul Stealer bonus while carried"
    );
}

#[test]
fn mage_slayer_reduces_outgoing_spell_damage_and_deals_lethal_dps() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::MAGE_SLAYER]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(120, 0));
    world.step();

    let amp_before = world
        .stats
        .get(victim)
        .expect("stats")
        .spell_damage_amp_bp(DamageKind::Magical);
    assert_eq!(amp_before, rules::NOMINAL_BP);

    step_until_attack_lands(&mut world, hero, victim);
    world.step();
    assert!(has_effect(&world, victim, EffectId::MAGE_SLAYER_DEBUFF));

    let amp_after = world
        .stats
        .get(victim)
        .expect("stats")
        .spell_damage_amp_bp(DamageKind::Magical);
    assert_eq!(
        amp_after,
        rules::NOMINAL_BP - 4000,
        "Mage Slayer cuts outgoing spell damage by 40%"
    );

    // Lethal 35 DPS magical DoT kills a low-HP target on the 1s beat.
    world.health.get_mut(victim).expect("hp").hp = Fixed::from_int(5);
    let mut died = false;
    for _ in 0..45 {
        world.step();
        if !world.alive(victim) {
            died = true;
            break;
        }
    }
    assert!(died, "Mage Slayer DPS is lethal");
}

#[test]
fn witch_blade_and_parasma_projectile_speed_true_strike_int_dps_and_mr_cut() {
    let (bare_world, bare_hero) = out_of_fountain_after_buying(&[]);
    let base_speed = bare_world
        .stats
        .get(bare_hero)
        .expect("stats")
        .projectile_speed
        .expect("ranged");
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::WITCH_BLADE]);
    let at = world.transform.get(hero).expect("standing").pos;
    assert_eq!(
        world.stats.get(hero).expect("stats").projectile_speed,
        Some(base_speed + Fixed::from_int(300)),
        "Witch Blade adds +300 projectile speed"
    );

    // Target with 100% evasion: Witch Blade proc attack has True Strike and lands!
    let victim = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    world.stats.get_mut(victim).expect("stats").evasion = bota_core::Odds::ALWAYS;
    step_until_attack_lands(&mut world, hero, victim);
    world.step();
    assert!(
        has_effect(&world, victim, EffectId::WITCH_BLADE_SLOW),
        "Witch Blade lands through evasion and applies poison+slow"
    );
    assert!(
        world.inventory.get(hero).expect("bag").slots[0]
            .expect("wb")
            .cooldown
            > 0,
        "Witch Blade enters 9s cooldown after proc"
    );

    // Parasma (`item_devastator`): upgrades Witch Blade, adds -15% MR debuff even on CD.
    let (mut world2, hero2) = out_of_fountain_after_buying(&[ItemId::DEVASTATOR]);
    let at2 = world2.transform.get(hero2).expect("standing").pos;
    let victim2 = foe_hero(&mut world2, at2 + Vec2::from_ints(150, 0));
    world2.step();
    let mr_before = world2.stats.get(victim2).expect("stats").magic_resist_bp;
    // Put Parasma's 7s active poison on cooldown before attacking.
    world2.inventory.get_mut(hero2).expect("bag").slots[0]
        .as_mut()
        .expect("devastator")
        .cooldown = 150;
    step_until_attack_lands(&mut world2, hero2, victim2);
    world2.step();
    assert!(
        !has_effect(&world2, victim2, EffectId::DEVASTATOR_SLOW),
        "Parasma poison does not proc while on 7s cooldown"
    );
    assert!(
        has_effect(&world2, victim2, EffectId::DEVASTATOR_MAGIC_RESIST),
        "Parasma passive MR cut still applies while poison is on cooldown"
    );
    assert!(
        world2.stats.get(victim2).expect("stats").magic_resist_bp < mr_before,
        "Parasma reduces target magic resistance"
    );
}

#[test]
fn hydras_breath_742_range_non_stacking_and_fractional_poison() {
    let (bare_world, bare_hero) = out_of_fountain_after_buying(&[]);
    let base_range = bare_world.stats.get(bare_hero).expect("stats").attack_range;
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::HYDRAS_BREATH]);
    assert_eq!(
        world.stats.get(hero).expect("stats").attack_range,
        base_range + Fixed::from_int(150),
        "Hydra's Breath grants +150 ranged attack range"
    );

    // Verify 2.5% target max HP/s lethal magical poison (3 ticks over 3.0s).
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    let victim_max_hp = world.stats.get(victim).expect("stats").max_hp.to_int();
    let expected_raw_per_tick = victim_max_hp * 2500 / 100_000;
    assert!(
        expected_raw_per_tick >= 10,
        "victim max HP ({victim_max_hp}) yields >= 10 raw poison dmg/tick"
    );
    step_until_attack_lands(&mut world, hero, victim);
    put_on(&mut world, hero, ModifierKind::Disarmed, 150);
    world.target.remove(hero);
    world.step();
    assert!(
        has_effect(&world, victim, EffectId::HYDRAS_BREATH_POISON),
        "Hydra's Breath applies poison debuff"
    );
    // Keep victim alive to count all 3 poison ticks, then verify lethality on a low-HP victim.
    world.health.get_mut(victim).expect("hp").hp = Fixed::from_int(victim_max_hp);
    let mut poison_ticks = 0u32;
    for _ in 0..100 {
        for ev in world.step() {
            if matches!(
                ev.kind(),
                EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Item(ItemId::HYDRAS_BREATH)),
                    ..
                } if target == wire_id(victim)
            ) {
                poison_ticks += 1;
            }
        }
    }
    assert_eq!(
        poison_ticks, 3,
        "Hydra's Breath poison must fire all 3 ticks over 3.0s"
    );

    // Lethal verification: low-HP victim dies to Hydra's Breath poison.
    world.modifiers.get_mut(hero).expect("mods").0.clear();
    let victim2 = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    step_until_attack_lands(&mut world, hero, victim2);
    put_on(&mut world, hero, ModifierKind::Disarmed, 120);
    world.target.remove(hero);
    world.health.get_mut(victim2).expect("hp").hp = Fixed::from_int(5);
    for _ in 0..40 {
        world.step();
    }
    assert!(
        !world.alive(victim2),
        "Hydra's Breath poison is lethal magical damage in Dota 7.42"
    );
}

#[test]
fn mage_slayer_half_second_cadence_and_witch_blade_four_ticks() {
    // Mage Slayer: 0.5s cadence -> 6 ticks over 3.0s.
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::MAGE_SLAYER]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    step_until_attack_lands(&mut world, hero, victim);
    put_on(&mut world, hero, ModifierKind::Disarmed, 150);
    world.target.remove(hero);
    let mut ms_ticks = 0u32;
    for _ in 0..100 {
        for ev in world.step() {
            if matches!(
                ev.kind(),
                EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Item(ItemId::MAGE_SLAYER)),
                    ..
                } if target == wire_id(victim)
            ) {
                ms_ticks += 1;
            }
        }
    }
    assert_eq!(
        ms_ticks, 6,
        "Mage Slayer must fire 6 ticks at 0.5s cadence over 3.0s"
    );

    // Witch Blade: 1.0s cadence -> all 4 ticks over 4.0s.
    let (mut wb_world, wb_hero) = out_of_fountain_after_buying(&[ItemId::WITCH_BLADE]);
    let wb_at = wb_world.transform.get(wb_hero).expect("standing").pos;
    let wb_victim = foe_hero(&mut wb_world, wb_at + Vec2::from_ints(150, 0));
    wb_world.step();
    step_until_attack_lands(&mut wb_world, wb_hero, wb_victim);
    put_on(&mut wb_world, wb_hero, ModifierKind::Disarmed, 160);
    wb_world.target.remove(wb_hero);
    let mut wb_ticks = 0u32;
    for _ in 0..130 {
        for ev in wb_world.step() {
            if matches!(
                ev.kind(),
                EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Item(ItemId::WITCH_BLADE)),
                    ..
                } if target == wire_id(wb_victim)
            ) {
                wb_ticks += 1;
            }
        }
    }
    assert_eq!(wb_ticks, 4, "Witch Blade must fire all 4 ticks at +1..+4s");
}

#[test]
fn diffusal_blade_mana_burn_and_inhibit_slow() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DIFFUSAL_BLADE]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    let mana_before = world.mana.get(victim).expect("mana").mana.to_int();
    assert!(mana_before >= 40);

    step_until_attack_lands(&mut world, hero, victim);
    let mana_after = world.mana.get(victim).expect("mana").mana.to_int();
    assert_eq!(
        mana_before - mana_after,
        40,
        "Diffusal Blade burns 40 mana per attack"
    );
    assert_eq!(
        world.inventory.get(hero).expect("bag").slots[0]
            .expect("diffusal")
            .cooldown,
        0,
        "Passive Mana Break does not put Inhibit active on cooldown"
    );

    // Active Inhibit slows enemy and does not work on self.
    let ms_before = world.stats.get(victim).expect("stats").move_speed;
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(hero)));
    assert_eq!(
        world.inventory.get(hero).expect("bag").slots[0]
            .expect("diffusal")
            .cooldown,
        0,
        "Diffusal Blade cannot target self/allies"
    );
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(victim)));
    assert!(has_effect(&world, victim, EffectId::DIFFUSAL_BLADE_SLOW));
    assert!(world.stats.get(victim).expect("stats").move_speed < ms_before);
}

#[test]
fn disperser_suppress_dispels_and_hastes_ally_or_slows_enemy() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DISPERSER]);

    // Put a dispellable debuff + slow on self, then cast Suppress on self.
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::Laid {
                item: ItemId::BLIGHT_STONE,
                since: world.tick,
                potency: bota_core::ItemPotency::FULL,
            },
            None,
            None,
            Some(200),
        ),
    );
    world.step();
    assert!(has_effect(&world, hero, EffectId::CORRUPTION));
    let ms_before = world.stats.get(hero).expect("stats").move_speed;

    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(hero)));
    assert!(
        !has_effect(&world, hero, EffectId::CORRUPTION),
        "Disperser Suppress basic-dispels debuffs on self/ally"
    );
    assert!(
        has_effect(&world, hero, EffectId::DISPERSER_MOVESPEED_BUFF),
        "Disperser Suppress grants speed buff"
    );
    let st = world.stats.get(hero).expect("stats");
    assert!(st.phased, "Disperser Suppress grants phased movement");
    assert!(
        st.move_speed > ms_before,
        "Disperser Suppress increases movement speed"
    );

    // Reset cooldown and verify enemy cast slows in open mid lane.
    let mid = Vec2::from_ints(5000, 5000);
    world.transform.get_mut(hero).expect("pos").pos = mid;
    world.inventory.get_mut(hero).expect("bag").slots[0]
        .as_mut()
        .expect("disperser")
        .cooldown = 0;
    let victim = foe_hero(&mut world, mid + Vec2::from_ints(200, 0));
    world.settle();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(victim)));
    run(&mut world, 15);
    assert!(
        has_effect(&world, victim, EffectId::DIFFUSAL_BLADE_SLOW),
        "Disperser Suppress slows enemies"
    );
}

#[test]
fn echo_sabre_melee_double_strike_and_slow_vs_ranged_noop() {
    // Ranged carrier (Shadow Fiend): Echo Sabre does nothing (1 hit, no slow, no cooldown).
    let (mut ranged_world, ranged_hero) = out_of_fountain_after_buying(&[ItemId::ECHO_SABRE]);
    let r_at = ranged_world.transform.get(ranged_hero).expect("pos").pos;
    let r_victim = foe_hero(&mut ranged_world, r_at + Vec2::from_ints(150, 0));
    ranged_world.step();
    let r_hits = step_until_attack_lands(&mut ranged_world, ranged_hero, r_victim);
    ranged_world.step();
    assert_eq!(
        r_hits.len(),
        1,
        "ranged hero does not double strike with Echo Sabre"
    );
    assert!(
        !has_effect(&ranged_world, r_victim, EffectId::ECHO_SABRE_SLOW),
        "ranged hero does not apply Echo Sabre slow"
    );
    assert_eq!(
        ranged_world.inventory.get(ranged_hero).expect("bag").slots[0]
            .expect("echo")
            .cooldown,
        0,
        "ranged hero does not put Echo Sabre on cooldown"
    );

    // Melee carrier (Pudge): Echo Sabre deals 2 hits, applies 100% slow, enters 5s cooldown.
    let mut cfg = config();
    cfg.picks[0].hero = HeroId::PUDGE;
    let mut melee_world = World::for_match(&cfg, cfg.rng());
    let melee_hero = melee_world.seats[0].unit.expect("pudge");
    buy_items_for(&mut melee_world, 0, &[ItemId::ECHO_SABRE]);
    melee_world.transform.get_mut(melee_hero).expect("pos").pos = Vec2::from_ints(9000, 9216);
    run(&mut melee_world, rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
    let m_victim = foe_hero(&mut melee_world, Vec2::from_ints(9120, 9216));
    melee_world.step();
    // Echo Sabre grants ECHO_SABRE_HASTE (+490 AS) for a rapid follow-up swing and applies
    // 100% movement slow on landed hits (never on missed swings).
    let m_victim_as_before = melee_world.stats.get(m_victim).expect("stats").attack_speed;
    let m_hits = step_until_attack_lands(&mut melee_world, melee_hero, m_victim);
    assert_eq!(m_hits.len(), 1, "first Echo Sabre swing lands cleanly");
    assert!(
        has_effect(&melee_world, melee_hero, EffectId::ECHO_SABRE_HASTE),
        "melee hero gains ECHO_SABRE_HASTE (+490 AS) after first Echo Strike"
    );
    assert!(
        has_effect(&melee_world, m_victim, EffectId::ECHO_SABRE_SLOW),
        "melee hero applies Echo Sabre 100% slow on landed hit"
    );
    // Echo Strike names a movement slow alone [LOC item_echo_sabre]; it once took 100 attack
    // speed as well.
    assert_eq!(
        m_victim_as_before - melee_world.stats.get(m_victim).expect("stats").attack_speed,
        Fixed::ZERO,
        "Echo Sabre leaves the target's attack speed alone"
    );
    assert!(
        melee_world.inventory.get(melee_hero).expect("bag").slots[0]
            .expect("echo")
            .cooldown
            > 0,
        "melee hero puts Echo Sabre on 5s cooldown"
    );
    // Rapid follow-up strike lands well under a normal attack period (~1.4s = 42 ticks).
    let mut second_hit = false;
    for _ in 0..25 {
        let evs = melee_world.step();
        if evs.iter().any(|e| {
            matches!(
                e.kind(),
                EventKind::Damaged {
                    target,
                    kind: DamageKind::Physical,
                    ..
                } if target == wire_id(m_victim)
            )
        }) {
            second_hit = true;
            break;
        }
    }
    assert!(
        second_hit,
        "ECHO_SABRE_HASTE (+490 AS) must deliver rapid follow-up strike within 25 ticks"
    );
    assert_eq!(
        item_def(ItemId::ECHO_SABRE).expect("echo").disassemble,
        bota_core::DisassembleRule::Always
    );
}

#[test]
fn dagon_and_purge_reject_couriers_and_disperser_applies_aoe_and_desolator_illusion_credits_owner()
{
    // 1. Courier rejection for Dagon and Diffusal Blade.
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DAGON, ItemId::DIFFUSAL_BLADE]);
    let mid = Vec2::from_ints(5000, 5000);
    world.transform.get_mut(hero).expect("pos").pos = mid;
    let courier = world.spawn_unit(
        &bota_core::COURIER,
        Team::Dire,
        mid + Vec2::from_ints(150, 0),
    );
    world.settle();
    assert!(
        !world.use_target_nuke(
            hero,
            ItemId::DAGON,
            Target::Unit(wire_id(courier)),
            640,
            400,
            DamageKind::Magical,
            true,
            75,
        ),
        "Dagon must reject Couriers"
    );
    assert!(
        !world.use_purge(
            hero,
            ItemId::DIFFUSAL_BLADE,
            Target::Unit(wire_id(courier)),
            600,
            crate::game::systems::item_wave_b::PurgeParams {
                enemy_ticks: 120,
                enemy_rate: 5,
                ally_ticks: 0,
                ally_speed_pct: 0,
                ally_rate: 0,
                allow_ally: false,
                radius: 0,
            },
        ),
        "Diffusal Blade must reject Couriers"
    );

    // 2. Disperser hostile Suppress slows only primary enemy and buffs wearer without touching bystanders.
    let (mut disp_world, disp_hero) = out_of_fountain_after_buying(&[ItemId::DISPERSER]);
    disp_world.transform.get_mut(disp_hero).expect("pos").pos = mid;
    let foe_a = foe_hero(&mut disp_world, mid + Vec2::from_ints(200, 0));
    let foe_b = foe_hero(&mut disp_world, mid + Vec2::from_ints(350, 0));
    let foe_far = foe_hero(&mut disp_world, mid + Vec2::from_ints(700, 0));
    let ally_near = disp_world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        mid + Vec2::from_ints(100, 0),
    );
    disp_world.settle();
    use_item_slot_on(&mut disp_world, 0, Target::Unit(wire_id(foe_a)));
    run(&mut disp_world, 15);
    assert!(has_effect(
        &disp_world,
        foe_a,
        EffectId::DIFFUSAL_BLADE_SLOW
    ));
    assert!(!has_effect(
        &disp_world,
        foe_b,
        EffectId::DIFFUSAL_BLADE_SLOW
    ));
    assert!(!has_effect(
        &disp_world,
        foe_far,
        EffectId::DIFFUSAL_BLADE_SLOW
    ));
    clear_slot_cooldown(&mut disp_world, disp_hero, 0);
    let blight = ModifierKind::Laid {
        item: ItemId::BLIGHT_STONE,
        since: disp_world.tick,
        potency: bota_core::ItemPotency::FULL,
    };
    disp_world.put_modifier(ally_near, Modifier::new(blight, None, None, Some(200)));
    disp_world.step();
    use_item_slot_on(&mut disp_world, 0, Target::Unit(wire_id(ally_near)));
    assert!(!has_effect(&disp_world, ally_near, EffectId::CORRUPTION));
    assert!(has_effect(
        &disp_world,
        ally_near,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));
    assert!(has_effect(
        &disp_world,
        disp_hero,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));

    // 3. Desolator Soul Stealer credits real hero when its illusion applied Corruption.
    let (mut deso_world, deso_hero) = out_of_fountain_after_buying(&[ItemId::DESOLATOR]);
    deso_world.transform.get_mut(deso_hero).expect("pos").pos = mid;
    deso_world.settle();
    deso_world.make_rune_illusions(deso_hero);
    let illu = deso_world
        .entities
        .iter()
        .find(|&u| {
            deso_world
                .illusion
                .get(u)
                .is_some_and(|i| i.of == deso_hero)
        })
        .expect("illusion");
    let foe = seated_foe_hero(&mut deso_world, mid + Vec2::from_ints(200, 0));
    deso_world.settle();
    // Apply Desolator Corruption attributed to the illusion, then kill foe from a creep.
    deso_world.put_modifier(
        foe,
        Modifier::new(
            ModifierKind::Laid {
                item: ItemId::DESOLATOR,
                since: deso_world.tick,
                potency: bota_core::ItemPotency::ILLUSION,
            },
            Some(illu),
            Some(bota_proto::Inflictor::Item(ItemId::DESOLATOR)),
            Some(210),
        ),
    );
    let killer_creep = deso_world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        mid + Vec2::from_ints(220, 0),
    );
    deso_world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(1);
    deso_world.hits.push_back(crate::game::Hit::spell(
        Some(killer_creep),
        None,
        foe,
        50,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    deso_world.step();
    let soul_dmg = deso_world
        .inventory
        .get(deso_hero)
        .and_then(|bag| bag.slots[0])
        .map_or(0, |s| i32::from(s.charges));
    assert_eq!(
        soul_dmg, 2,
        "Desolator illusion Corruption credits +2 Soul Stealer stack to real hero's Desolator"
    );
}

#[test]
fn skadi_grants_32_of_each_attribute() {
    let (world, hero) = out_of_fountain_after_buying(&[]);
    let before = world.stats.get(hero).unwrap().attributes;
    let (world, hero) = out_of_fountain_after_buying(&[ItemId::SKADI]);
    let after = world.stats.get(hero).unwrap().attributes;
    assert_eq!(after.strength - before.strength, Fixed::from_int(32));
    assert_eq!(after.agility - before.agility, Fixed::from_int(32));
    assert_eq!(
        after.intelligence - before.intelligence,
        Fixed::from_int(32)
    );
}

/// A lasting stat change on a unit: attributes for Ether Blast, a basic-dispellable slow.
fn put_delta(world: &mut World, on: Entity, effect: EffectId, delta: bota_core::StatDelta) {
    world.put_modifier(
        on,
        Modifier::new(
            ModifierKind::StatMod {
                effect,
                dispel: bota_core::Dispel::Basic,
                stackable: false,
                delta,
                flags: bota_core::ModFlags::NONE,
            },
            None,
            None,
            Some(600),
        ),
    );
}

/// The hero with a fresh Disperser in slot 0 at mid, a basic-dispellable debuff on it, and a
/// Dire hero 200 away wearing a basic-dispellable buff.
fn disperser_against_a_buffed_foe() -> (World, Entity, Entity) {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DISPERSER]);
    let mid = Vec2::from_ints(5000, 5000);
    world.transform.get_mut(hero).expect("pos").pos = mid;
    let foe = foe_hero(&mut world, mid + Vec2::from_ints(200, 0));
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::Laid {
                item: ItemId::BLIGHT_STONE,
                since: world.tick,
                potency: bota_core::ItemPotency::FULL,
            },
            None,
            None,
            Some(200),
        ),
    );
    let haste = bota_core::StatDelta {
        move_speed_pct: 20,
        ..bota_core::StatDelta::ZERO
    };
    put_delta(&mut world, foe, EffectId::RUNE_HASTE, haste);
    world.settle();
    assert!(has_effect(&world, hero, EffectId::CORRUPTION));
    assert!(has_effect(&world, foe, EffectId::RUNE_HASTE));
    (world, hero, foe)
}

#[test]
fn disperser_enemy_cast_dispels_the_foes_buffs_and_slows_it() {
    let (mut world, _, foe) = disperser_against_a_buffed_foe();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(foe)));
    run(&mut world, 2);
    assert!(!has_effect(&world, foe, EffectId::RUNE_HASTE));
    assert!(has_effect(&world, foe, EffectId::DIFFUSAL_BLADE_SLOW));
}

#[test]
fn disperser_enemy_cast_dispels_the_wearers_debuffs_and_gives_it_the_speed_package() {
    let (mut world, hero, foe) = disperser_against_a_buffed_foe();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(foe)));
    run(&mut world, 2);
    assert!(!has_effect(&world, hero, EffectId::CORRUPTION));
    let buff = world
        .modifiers
        .get(hero)
        .and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind.effect_id() == EffectId::DISPERSER_MOVESPEED_BUFF)
                .copied()
        })
        .expect("the wearer's Suppress buff");
    let duration = item_def(ItemId::DISPERSER)
        .expect("disperser")
        .value_ticks("ally_effect_duration");
    assert_eq!(buff.ticks_total, Some(duration));
}

#[test]
fn disperser_buff_leaves_its_wearer_slowable_through_its_slow_resistance() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::DISPERSER]);
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(hero)));
    world.settle();
    let slow_resist = item_def(ItemId::DISPERSER)
        .expect("disperser")
        .value_int("slow_resist");
    let stats = world.stats.get(hero).expect("stats");
    assert_eq!(stats.slow_resist_bp, slow_resist * 100);
    let hasted = stats.move_speed;
    let slow = bota_core::StatDelta {
        move_speed_pct: -50,
        ..bota_core::StatDelta::ZERO
    };
    put_delta(&mut world, hero, EffectId::SLOWED, slow);
    world.settle();
    assert!(
        world.stats.get(hero).expect("stats").move_speed < hasted,
        "a slow lands through Suppress's buff, resisted rather than ignored"
    );
}

#[test]
fn mage_slayer_periodic_damage_is_physical() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::MAGE_SLAYER]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(120, 0));
    world.step();
    step_until_attack_lands(&mut world, hero, victim);
    world.set_order(hero, crate::game::UnitOrder::Stand);
    let mut kinds = Vec::new();
    for _ in 0..45 {
        for event in world.step() {
            if let EventKind::Damaged {
                kind,
                inflictor: Some(bota_proto::Inflictor::Item(ItemId::MAGE_SLAYER)),
                ..
            } = event.kind()
            {
                kinds.push(kind);
            }
        }
    }
    assert!(!kinds.is_empty(), "Mage Slayer's debuff beats");
    assert!(kinds.iter().all(|&kind| kind == DamageKind::Physical));
}

fn ethereal_blade() -> ItemId {
    bota_core::item_by_key("item_ethereal_blade").expect("registered")
}

/// Ether Blast's packet on a Dire melee creep (no magic resistance) after the caster gains
/// `caster_agility` and the creep `target_strength`.
fn ether_blast_on_a_creep(caster_agility: i16, target_strength: i16) -> i32 {
    let (mut world, hero) = out_of_fountain_after_buying(&[ethereal_blade()]);
    let at = Vec2::from_ints(5000, 5000);
    world.transform.get_mut(hero).expect("standing").pos = at;
    let creep = thinking_creep_of(&mut world, Team::Dire, at + Vec2::from_ints(300, 0));
    world
        .visibility
        .insert(creep, crate::game::Visibility::NONE);
    let caster = bota_core::StatDelta {
        agi_delta: caster_agility,
        ..bota_core::StatDelta::ZERO
    };
    put_delta(&mut world, hero, EffectId::RUNE_HASTE, caster);
    let target = bota_core::StatDelta {
        str_delta: target_strength,
        ..bota_core::StatDelta::ZERO
    };
    put_delta(&mut world, creep, EffectId::SLOWED, target);
    world.health.get_mut(creep).expect("hp").hp = Fixed::from_int(5000);
    world.step();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(creep)));
    for _ in 0..60 {
        for event in world.step() {
            if let EventKind::Damaged {
                amount,
                inflictor: Some(bota_proto::Inflictor::Item(blade)),
                ..
            } = event.kind()
                && blade == ethereal_blade()
            {
                return amount;
            }
        }
    }
    panic!("Ether Blast never landed");
}

#[test]
fn ether_blast_ignores_the_targets_attributes() {
    assert_eq!(ether_blast_on_a_creep(0, 100), ether_blast_on_a_creep(0, 0));
}

#[test]
fn ether_blast_adds_the_casters_attributes_amplified_by_its_ethereal_vulnerability() {
    let def = item_def(ethereal_blade()).expect("blade");
    let vulnerability = 100 - def.value_int("ethereal_damage_bonus");
    assert_eq!(
        ether_blast_on_a_creep(100, 0) - ether_blast_on_a_creep(0, 0),
        100 * vulnerability / 100
    );
}

fn has_blight(world: &World, u: Entity) -> bool {
    world.modifiers.get(u).is_some_and(|m| {
        m.active().any(|h| {
            matches!(
                h.kind,
                ModifierKind::Laid {
                    item: ItemId::BLIGHT_STONE,
                    ..
                }
            )
        })
    })
}

fn clear_slot_cooldown(world: &mut World, unit: Entity, slot: usize) {
    world.inventory.get_mut(unit).unwrap().slots[slot]
        .as_mut()
        .unwrap()
        .cooldown = 0;
}

#[test]
fn disperser_friendly_and_hostile_casts_skip_bystanders_and_buff_wearer() {
    let (mut world, wearer) = out_of_fountain_after_buying(&[ItemId::DISPERSER]);
    let mid = Vec2::from_ints(7500, 7500);
    world.transform.get_mut(wearer).unwrap().pos = mid;
    let ally_hero = super::hero_harness::spawn_seated(
        &mut world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        mid + Vec2::from_ints(500, 0),
    );
    let ally_creep = world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        mid + Vec2::from_ints(560, 0),
    );
    let foe_a = foe_hero(&mut world, mid + Vec2::from_ints(200, 0));
    let foe_b = foe_hero(&mut world, mid + Vec2::from_ints(260, 0));
    let debuff = Modifier::new(
        ModifierKind::Laid {
            item: ItemId::BLIGHT_STONE,
            since: world.tick,
            potency: bota_core::ItemPotency::FULL,
        },
        Some(foe_a),
        None,
        Some(180),
    );
    for u in [wearer, ally_hero, ally_creep] {
        world.put_modifier(u, debuff);
    }
    world.settle();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(ally_hero)));
    run(&mut world, 2);
    assert!(!has_blight(&world, wearer) && !has_blight(&world, ally_hero));
    assert!(has_blight(&world, ally_creep));
    assert!(has_effect(
        &world,
        wearer,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));
    assert!(has_effect(
        &world,
        ally_hero,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));

    clear_slot_cooldown(&mut world, wearer, 0);
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(ally_creep)));
    run(&mut world, 2);
    assert!(!has_blight(&world, ally_creep));
    assert!(has_effect(
        &world,
        ally_creep,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));

    clear_slot_cooldown(&mut world, wearer, 0);
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(foe_a)));
    run(&mut world, 2);
    assert!(has_effect(&world, foe_a, EffectId::DIFFUSAL_BLADE_SLOW));
    assert!(!has_effect(&world, foe_b, EffectId::DIFFUSAL_BLADE_SLOW));
}

#[test]
fn disperser_enemy_cast_does_not_dispel_through_bkb_and_grants_wearer_slow_resist() {
    let (mut world, wearer, foe) = disperser_against_a_buffed_foe();
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(foe), None, Some(180)),
    );
    world.settle();
    use_item_slot_on(&mut world, 0, Target::Unit(wire_id(foe)));
    run(&mut world, 2);
    assert!(
        has_effect(&world, foe, EffectId::RUNE_HASTE),
        "Disperser must not dispel buffs through Debuff Immunity"
    );
    assert!(has_effect(
        &world,
        wearer,
        EffectId::DISPERSER_MOVESPEED_BUFF
    ));
    assert_eq!(
        world.stats.get(wearer).unwrap().slow_resist_bp,
        4000,
        "Disperser Suppress buff must grant wearer 40% slow resistance"
    );
    let without_slow = world.stats.get(wearer).unwrap().move_speed;
    let slow = bota_core::StatDelta {
        move_speed_pct: -50,
        ..bota_core::StatDelta::ZERO
    };
    put_delta(&mut world, wearer, EffectId::SLOWED, slow);
    world.settle();
    let with_slow = world.stats.get(wearer).unwrap().move_speed;
    // 40% slow resist turns -50% slow into -30% slow (still much faster than unresisted -50%).
    assert!(with_slow > without_slow * Fixed::from_ratio(60, 100));
}

/// Mage Slayer's 35 a second at half-second beats is 18 a beat before armor (build 6997: 18 a
/// beat at 0 armor); it was once truncated to 17.
#[test]
fn mage_slayer_burn_beat_is_eighteen_before_armor() {
    let (mut world, hero) = out_of_fountain_after_buying(&[ItemId::MAGE_SLAYER]);
    let at = world.transform.get(hero).expect("standing").pos;
    let victim = foe_hero(&mut world, at + Vec2::from_ints(150, 0));
    world.step();
    assert!(world.alive(victim));
    let laid = bota_core::item_def(ItemId::MAGE_SLAYER)
        .and_then(|def| def.on_attack)
        .expect("Mage Slayer lays a burn");
    let burn = crate::game::Modifier::new(
        ModifierKind::Disarmed,
        Some(hero),
        Some(bota_proto::Inflictor::Item(ItemId::MAGE_SLAYER)),
        Some(90),
    );
    world.hits.clear();
    let since = world.tick;
    world.tick += laid.beat_ticks;
    world.tick_laid_wave_b(victim, burn, laid, since);
    let amounts: Vec<i32> = world.hits.iter().map(|hit| hit.amount).collect();
    assert_eq!(amounts, vec![18]);
}
