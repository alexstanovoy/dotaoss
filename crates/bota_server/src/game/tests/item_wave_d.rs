//! End-to-end tests for Item Wave D (7 Dota 7.42 shop items):
//! Urn of Shadows, Spirit Vessel, Holy Locket, Phylactery, Bloodslinger,
//! Essence Distiller, and Consecrated Wraps.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilitySlot, DamageKind, EffectId, Fixed, HeroId, ItemId, ItemSlot, Order, Pick, SlotId,
    Target, Team, Vec2,
};

use crate::game::{Entity, MatchConfig, World, wire_id};

use super::hero_harness::{give_item_charges as give_item, has_effect};
use super::support::*;

fn heroes_on_spot(spec: &[(Team, HeroId, i32)]) -> (World, Vec<Entity>) {
    let cfg = MatchConfig {
        picks: spec
            .iter()
            .enumerate()
            .map(|(i, &(team, hero, _))| Pick {
                slot: SlotId(i as u8),
                team,
                hero,
            })
            .collect(),
        ..config()
    };
    let mut world = World::for_match(&cfg, cfg.rng());
    let at = an_empty_spot(&world);
    let units: Vec<Entity> = spec
        .iter()
        .enumerate()
        .map(|(i, &(_, _, dx))| {
            let u = world.seats[i].unit.expect("hero");
            world.transform.get_mut(u).expect("pos").pos = at + Vec2::from_ints(dx, 0);
            u
        })
        .collect();
    // Each faces the first hero of the other side, so that a cast takes its own time.
    for (&unit, &(team, _, _)) in units.iter().zip(spec) {
        let opposed = units
            .iter()
            .zip(spec)
            .find(|&(_, &(other, _, _))| other != team)
            .map(|(&other, _)| other);
        if let Some(other) = opposed {
            let at = world.pos(other).expect("hero stands");
            super::hero_harness::face_toward(&mut world, unit, at);
        }
    }
    world.step();
    (world, units)
}

fn two_heroes(radiant: HeroId, dire: HeroId, apart: i32) -> (World, Entity, Entity) {
    let (w, u) = heroes_on_spot(&[(Team::Radiant, radiant, 0), (Team::Dire, dire, apart)]);
    (w, u[0], u[1])
}

fn three_heroes(apart_ally: i32, apart_enemy: i32) -> (World, Entity, Entity, Entity) {
    let (w, u) = heroes_on_spot(&[
        (Team::Radiant, HeroId::SHADOW_FIEND, 0),
        (Team::Radiant, HeroId::PUDGE, apart_ally),
        (Team::Dire, HeroId::SHADOW_FIEND, apart_enemy),
    ]);
    (w, u[0], u[1], u[2])
}

fn charges_at(world: &World, hero: Entity, slot: usize) -> u8 {
    world
        .inventory
        .get(hero)
        .and_then(|bag| bag.slots[slot])
        .map_or(0, |s| s.charges)
}

#[test]
fn urn_of_shadows_death_charge_closest_holder_and_initial_vs_additional() {
    // 7.40+: All allied Urn holders in range gain charges alongside 1 closest Spirit Vessel holder.
    // r1 at 0, r2 at 500, enemy d at 900 -> r2 is 400 away, r1 is 900 away (both within 1500).
    let (mut world, r1, r2, d) = three_heroes(500, 900);
    give_item(&mut world, r1, 0, ItemId::URN_OF_SHADOWS, 0);
    give_item(&mut world, r2, 0, ItemId::SPIRIT_VESSEL, 0);

    // First death: BOTH Urn (r1) and Spirit Vessel (r2) gain +2 charges from 0.
    world.kill_by_hp_removal(r1, d);
    assert_eq!(
        charges_at(&world, r2, 0),
        2,
        "closest Spirit Vessel holder gets +2 from 0"
    );
    assert_eq!(
        charges_at(&world, r1, 0),
        2,
        "7.40+: allied Urn holder also gains +2 charges alongside Spirit Vessel"
    );

    // Two Spirit Vessels still compete: closer non-empty Vessel (r2) wins over farther Vessel (r1).
    give_item(&mut world, r1, 0, ItemId::SPIRIT_VESSEL, 1);
    world.seats[2].respawn_left = 1;
    world.step();
    let d_pos = world.pos(r2).expect("r2") + Vec2::from_ints(200, 0);
    world.transform.get_mut(d).expect("d").pos = d_pos;
    world.step();
    world.kill_by_hp_removal(r2, d);
    assert_eq!(
        charges_at(&world, r2, 0),
        3,
        "closest non-empty Spirit Vessel holder gains +1 charge on subsequent death"
    );
    assert_eq!(charges_at(&world, r1, 0), 1);
}

#[test]
fn urn_of_shadows_ally_heal_broken_by_player_damage_and_enemy_dot() {
    let (mut world, r1, r2, d) = three_heroes(300, 1500);
    give_item(&mut world, r1, 0, ItemId::URN_OF_SHADOWS, 2);
    world.health.get_mut(r2).expect("r2 hp").hp = Fixed::from_int(300);

    // Cast Urn on wounded ally r2.
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(r2)),
        },
    );
    assert!(has_effect(&world, r2, EffectId::URN_HEAL));
    assert_eq!(charges_at(&world, r1, 0), 1);

    let hp_before = world.health.get(r2).expect("hp").hp;
    for _ in 0..rules::TICKS_PER_SECOND {
        world.step();
    }
    let hp_after = world.health.get(r2).expect("hp").hp;
    assert!(
        hp_after - hp_before >= Fixed::from_int(28),
        "Urn ally heal should restore ~30 HP/s, got {}",
        (hp_after - hp_before).to_int()
    );

    // Enemy player damage immediately breaks Urn heal.
    world.push_hit(Some(d), r2, 50, DamageKind::Magical, None);
    world.step();
    assert!(
        !has_effect(&world, r2, EffectId::URN_HEAL),
        "enemy player damage must break Urn ally heal"
    );

    // Wait out 10s cooldown, move enemy d into cast range, then cast Urn on enemy d.
    for _ in 0..(10 * rules::TICKS_PER_SECOND) {
        world.step();
    }
    world.transform.get_mut(d).expect("d pos").pos =
        world.pos(r1).expect("r1") + Vec2::from_ints(500, 0);
    world.step();
    let d_hp_before = world.health.get(d).expect("d hp").hp.to_int();
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(d)),
        },
    );
    assert!(has_effect(&world, d, EffectId::URN_DAMAGE));
    assert_eq!(charges_at(&world, r1, 0), 0);
    for _ in 0..(3 * rules::TICKS_PER_SECOND + 1) {
        world.step();
    }
    let d_hp_after = world.health.get(d).expect("d hp").hp.to_int();
    assert!(
        d_hp_after < d_hp_before - 40,
        "Urn enemy DoT should deal periodic magical damage: {d_hp_before} -> {d_hp_after}"
    );
}

#[test]
fn spirit_vessel_enemy_percent_drain_and_restoration_reduction() {
    let (mut world, r, d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    give_item(&mut world, r, 0, ItemId::SPIRIT_VESSEL, 2);
    // Boost Pudge HP so 4% current HP drain is unmistakable.
    world.stats.get_mut(d).expect("d stats").max_hp = Fixed::from_int(2000);
    world.health.get_mut(d).expect("d hp").hp = Fixed::from_int(1500);

    let rest_before = world.stats.get(d).expect("d stats").restoration_bp;
    assert_eq!(rest_before, 10_000);

    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(d)),
        },
    );
    world.step();
    assert!(has_effect(&world, d, EffectId::SPIRIT_VESSEL_DAMAGE));
    let rest_after = world.stats.get(d).expect("d stats").restoration_bp;
    assert_eq!(
        rest_after, 3000,
        "Spirit Vessel must cut enemy restoration by 70% (10000 -> 3000 bp)"
    );

    // Verify 1s tick deals more than flat 25 (25 + 4% of current HP before MR).
    let hp_before = world.health.get(d).expect("d hp").hp.to_int();
    for _ in 0..rules::TICKS_PER_SECOND {
        world.step();
    }
    let hp_after = world.health.get(d).expect("d hp").hp.to_int();
    let dmg = hp_before - hp_after;
    assert!(
        dmg > 25,
        "Spirit Vessel 1s tick should exceed flat 25 due to 4% current HP drain, got {dmg}"
    );
}

#[test]
fn holy_locket_periodic_recharge_and_ally_cast_with_heal_amp() {
    let (mut world, r1, r2, _d) = three_heroes(300, 1800);
    give_item(&mut world, r1, 0, ItemId::HOLY_LOCKET, 1);

    // Passive +10% outgoing heal amp on carrier (does not alter self restoration/regen).
    let r1_stats = *world.stats.get(r1).expect("r1 stats");
    assert_eq!(r1_stats.outgoing_heal_bp, 11_000);
    assert_eq!(r1_stats.restoration_bp, 10_000);

    // Step 10 seconds (300 ticks) -> periodic +1 charge (1 -> 2).
    for _ in 0..(10 * rules::TICKS_PER_SECOND) {
        world.step();
    }
    assert_eq!(
        charges_at(&world, r1, 0),
        2,
        "Holy Locket must gain +1 charge every 10s"
    );

    // Wound ally r2 and drain mana, then cast Holy Locket on r2.
    world.health.get_mut(r2).expect("r2 hp").hp = Fixed::from_int(200);
    world.mana.get_mut(r2).expect("r2 mana").mana = Fixed::from_int(50);
    let hp_before = world.health.get(r2).expect("r2 hp").hp.to_int();
    let mana_before = world.mana.get(r2).expect("r2 mana").mana.to_int();

    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(r2)),
        },
    );

    assert_eq!(charges_at(&world, r1, 0), 0, "all charges spent on use");
    assert!(
        has_effect(&world, r2, EffectId::HOLY_LOCKET_BUFF),
        "ally receives Holy Locket active heal amp buff"
    );
    let hp_gained = world.health.get(r2).expect("r2 hp").hp.to_int() - hp_before;
    let mana_gained = world.mana.get(r2).expect("r2 mana").mana.to_int() - mana_before;
    // 2 charges * 17 HP = 34 base * 1.15 active heal amp = 39 HP; 2 * 15 = 30 mana.
    assert!(
        hp_gained >= 38,
        "expected >= 38 HP restored with +15% active amp, got {hp_gained}"
    );
    assert!(
        mana_gained >= 29,
        "expected ~30 mana restored, got {mana_gained}"
    );
    let cd = world
        .inventory
        .get(r1)
        .and_then(|b| b.slots[0])
        .map_or(0, |s| s.cooldown);
    assert_eq!(
        cd,
        13 * rules::TICKS_PER_SECOND,
        "Holy Locket must enter use_cooldown (13s)"
    );
}

#[test]
fn phylactery_unit_target_spell_proc_and_cooldown() {
    let (mut world, r, d) = two_heroes(HeroId::LION, HeroId::PUDGE, 400);
    give_item(&mut world, r, 0, ItemId::PHYLACTERY, 0);
    // Learn Hex (slot 1, unit-target, deals 0 damage of its own!).
    world.abilities.get_mut(r).expect("book").slots[1].level = 1;
    world.step();

    let hp_before = world.health.get(d).expect("d hp").hp.to_int();
    advance_validated(
        &mut world,
        None,
        Order::Cast {
            slot: AbilitySlot(1),
            target: Target::Unit(wire_id(d)),
        },
    );
    world.step();

    let hp_after = world.health.get(d).expect("d hp").hp.to_int();
    assert!(
        hp_before - hp_after >= 80,
        "Phylactery must deal 130 bonus Magical dmg on unit-target Hex: {hp_before} -> {hp_after}"
    );
    assert!(
        has_effect(&world, d, EffectId::PHYLACTERY_SLOW),
        "Phylactery must apply 40% slow debuff"
    );
    let cd = world
        .inventory
        .get(r)
        .and_then(|b| b.slots[0])
        .map_or(0, |s| s.cooldown);
    // 8 s, whole as Hex (cast point 0) resolves on the order's tick, a tick of countdown since.
    assert_eq!(
        cd,
        8 * rules::TICKS_PER_SECOND - 1,
        "Phylactery must enter 8s cooldown"
    );
}

#[test]
fn bloodslinger_reusable_cooldown_and_decaying_slow() {
    let (mut world, r, d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    give_item(&mut world, r, 0, ItemId::BLOODSLINGER, 0);

    let r_hp_before = world.health.get(r).expect("r hp").hp.to_int();
    let d_pos = world.pos(d).expect("d pos");
    let d_ms_base = world.stats.get(d).expect("d stats").move_speed.to_int();
    let d_hp_before = world.health.get(d).expect("d hp").hp.to_int();

    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(d_pos),
        },
    );
    // Cast point (0.2s = 6 ticks) + flight (~9 ticks for 400u at 1400 spd).
    for _ in 0..25 {
        world.step();
    }

    // Reusable: still in slot 0 and on ~30s cooldown.
    assert_eq!(
        world
            .inventory
            .get(r)
            .and_then(|b| b.slots[0])
            .map(|s| s.id),
        Some(ItemId::BLOODSLINGER),
        "Bloodslinger must be reusable (not consumed)"
    );
    let cd = world
        .inventory
        .get(r)
        .and_then(|b| b.slots[0])
        .map_or(0, |s| s.cooldown);
    // 30 s whole when the 0.2 s cast point (6 ticks) resolved, 19 ticks before.
    assert_eq!(cd, 30 * rules::TICKS_PER_SECOND - 19, "30s cooldown active");
    assert_eq!(
        bota_core::item_def(ItemId::BLOODSLINGER)
            .unwrap()
            .health_cost,
        100
    );
    let paid = r_hp_before - world.health.get(r).expect("r hp").hp.to_int();
    assert!(
        (95..=100).contains(&paid),
        "100 HP cost less passive regeneration: {paid}"
    );

    assert!(has_effect(&world, d, EffectId::BLOODSLINGER_DEBUFF));
    let ms_early = world.stats.get(d).expect("d stats").move_speed.to_int();
    assert!(
        ms_early < d_ms_base - 60,
        "early slow should be near 30%: base {d_ms_base}, early {ms_early}"
    );

    // Advance 4 seconds: DoT ticks and slow decays toward 15%.
    for _ in 0..(4 * rules::TICKS_PER_SECOND) {
        world.step();
    }
    let ms_late = world.stats.get(d).expect("d stats").move_speed.to_int();
    assert!(
        ms_late > ms_early && ms_late < d_ms_base,
        "slow must decay over time: early {ms_early} < late {ms_late} < base {d_ms_base}"
    );
    let d_hp_after = world.health.get(d).expect("d hp").hp.to_int();
    assert!(
        d_hp_before - d_hp_after >= 60,
        "Bloodslinger impact + DoT should deal substantial damage: {d_hp_before} -> {d_hp_after}"
    );
}

#[test]
fn essence_distiller_ground_latch_vision_and_15s_expiry() {
    let (mut world, r1, r2, d) = three_heroes(300, 1200);
    give_item(&mut world, r1, 0, ItemId::ESSENCE_DISTILLER, 3);

    // 1. Drop bottle on ground away from enemy -> expires after 15s (450 ticks).
    let spot = world.pos(r1).expect("r1") + Vec2::from_ints(400, 0);
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(spot),
        },
    );
    assert_eq!(world.item_wave_d.ground_distillers.len(), 1);
    assert_eq!(charges_at(&world, r1, 0), 2);
    for _ in 0..(15 * rules::TICKS_PER_SECOND + 2) {
        world.step();
    }
    assert!(
        world.item_wave_d.ground_distillers.is_empty(),
        "unlatched ground bottle must expire after 15s"
    );

    // 2. Drop bottle on ground, then move enemy d within 450r -> latches and applies debuff!
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(spot),
        },
    );
    assert_eq!(world.item_wave_d.ground_distillers.len(), 1);
    world.transform.get_mut(d).expect("d pos").pos = spot + Vec2::from_ints(200, 0);
    world.step();
    assert!(
        has_effect(&world, d, EffectId::ESSENCE_DISTILLER_DAMAGE),
        "ground bottle must latch onto enemy hero within 450r"
    );
    assert!(
        world.item_wave_d.ground_distillers[0].latched,
        "bottle switches to lingering vision state after latching"
    );
    // 0.5s linger (15 ticks) -> bottle cleans up.
    for _ in 0..20 {
        world.step();
    }
    assert!(world.item_wave_d.ground_distillers.is_empty());

    // 3. Wait out 10s CD and cast directly on allied hero r2 -> applies ally heal.
    for _ in 0..(10 * rules::TICKS_PER_SECOND) {
        world.step();
    }
    world.health.get_mut(r2).expect("r2 hp").hp = Fixed::from_int(250);
    advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(r2)),
        },
    );
    assert!(has_effect(&world, r2, EffectId::ESSENCE_DISTILLER_HEAL));
}

#[test]
fn consecrated_wraps_barrier_absorption_ms_burst_and_recharge() {
    let (mut world, r, d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    give_item(&mut world, r, 0, ItemId::CONSECRATED_WRAPS, 3);
    world.inventory.get_mut(r).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .touched = false;

    let ms_base = world.stats.get(r).expect("r stats").move_speed.to_int();

    // Enemy player damage consumes all 3 charges -> 360 all-damage barrier (NO speed buff on damage!).
    world.push_hit(Some(d), r, 40, DamageKind::Pure, None);
    world.step();
    world.step();

    assert_eq!(charges_at(&world, r, 0), 0, "all 3 charges consumed on hit");
    assert!(slot_of(&world, r, 0).unwrap().touched);
    assert!(has_effect(&world, r, EffectId::CONSECRATED_WRAPS_BARRIER));
    assert!(
        !has_effect(&world, r, EffectId::CONSECRATED_WRAPS_SPEED_BUFF),
        "Consecrated Wraps speed buff must NOT be granted on taking damage"
    );
    let barrier_left = world
        .modifiers
        .get(r)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::ConsecratedBarrier { left, .. } => Some(left),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(barrier_left, 360, "3 charges grant 360 max barrier");
    assert_eq!(
        world.stats.get(r).expect("r stats").move_speed.to_int(),
        ms_base,
        "MS must remain unchanged on damage until a charge is gained"
    );

    // Subsequent 200 Pure damage is completely soaked by the 360 barrier (HP untouched).
    let hp_before = world.health.get(r).expect("r hp").hp.to_int();
    world.push_hit(Some(d), r, 200, DamageKind::Pure, None);
    world.step();
    let hp_after = world.health.get(r).expect("r hp").hp.to_int();
    assert_eq!(
        hp_after, hp_before,
        "barrier must absorb 200 damage cleanly"
    );

    // Waiting 4s (120 ticks) without player/Roshan damage recharges +1 charge (0 -> 1)
    // AND grants the independent 5.0s speed buff!
    for _ in 0..(4 * rules::TICKS_PER_SECOND + 1) {
        world.step();
    }
    assert_eq!(
        charges_at(&world, r, 0),
        1,
        "Consecrated Wraps must recharge +1 charge after 4s without player damage"
    );
    assert!(
        has_effect(&world, r, EffectId::CONSECRATED_WRAPS_SPEED_BUFF),
        "Consecrated Wraps speed buff must be granted on gaining a charge"
    );
    let ms_boosted = world.stats.get(r).expect("r stats").move_speed.to_int();
    // `movement_speed_pct_on_stack_gain` 15: 305 * 1.15 = 350.75.
    assert_eq!(
        ms_boosted, 350,
        "15% MS burst must apply on charge gain: base {ms_base}, boosted {ms_boosted}"
    );
}

#[test]
fn urn_fires_all_eight_ticks_and_essence_distiller_reveals_invis() {
    let (mut world, r, d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 400);
    give_item(&mut world, r, 0, ItemId::URN_OF_SHADOWS, 2);
    // Keep Pudge healthy so all 8 ticks land cleanly.
    world.health.get_mut(d).expect("d hp").hp = Fixed::from_int(2000);
    let mut cast_events = Vec::new();
    assert!(
        world.use_item(r, 0, Target::Unit(wire_id(d)), &mut cast_events),
        "Urn of Shadows cast on enemy succeeds"
    );
    assert!(
        has_effect(&world, d, EffectId::URN_DAMAGE),
        "Urn of Shadows applies URN_DAMAGE"
    );
    let mut urn_ticks = 0u32;
    for _ in 0..(8 * rules::TICKS_PER_SECOND + 5) {
        for ev in world.step() {
            if matches!(
                ev.kind(),
                bota_proto::EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Item(ItemId::URN_OF_SHADOWS)),
                    ..
                } if target == wire_id(d)
            ) {
                urn_ticks += 1;
            }
        }
    }
    assert_eq!(
        urn_ticks, 8,
        "Urn of Shadows must fire all 8 DoT ticks over 8.0s"
    );

    // Essence Distiller True Sight reveals an invisible enemy hero (shares Urn's 10s CD).
    give_item(&mut world, r, 1, ItemId::ESSENCE_DISTILLER, 2);
    clear_item_cooldown(&mut world, r, 1);
    assert!(
        world.use_item(r, 1, Target::Unit(wire_id(d)), &mut cast_events),
        "Essence Distiller cast on enemy succeeds"
    );
    world.put_modifier(
        d,
        crate::game::Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_AMULET_FADE,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(d),
            None,
            Some(120),
        ),
    );
    world.step();
    assert!(
        world.can_see_of(r, d),
        "Essence Distiller debuff must provide True Sight over invisible enemies"
    );
}

#[test]
fn wave_d_recipes_and_charge_inheritance() {
    let (mut world, r, _d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 800);
    // Upgrade Urn (4 charges) -> Spirit Vessel: preserves 4 charges.
    give_item(&mut world, r, 0, ItemId::URN_OF_SHADOWS, 4);
    give_item(&mut world, r, 1, ItemId(63), 0); // Diadem
    give_item(
        &mut world,
        r,
        2,
        bota_core::item_by_key("item_recipe_spirit_vessel").expect("recipe"),
        0,
    );
    world.step();
    let vessel_slot = world
        .inventory
        .get(r)
        .expect("bag")
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == ItemId::SPIRIT_VESSEL))
        .expect("Spirit Vessel assembled");
    assert_eq!(
        charges_at(&world, r, vessel_slot),
        4,
        "Spirit Vessel must inherit Urn charges"
    );

    // Upgrade Magic Wand (12 charges) -> Holy Locket: preserves 12 charges.
    give_item(&mut world, r, 3, ItemId::MAGIC_WAND, 12);
    give_item(&mut world, r, 4, ItemId(62), 0); // Crown
    give_item(
        &mut world,
        r,
        5,
        bota_core::item_by_key("item_recipe_holy_locket").expect("recipe"),
        0,
    );
    world.step();
    let locket_slot = world
        .inventory
        .get(r)
        .expect("bag")
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == ItemId::HOLY_LOCKET))
        .expect("Holy Locket assembled");
    assert_eq!(
        charges_at(&world, r, locket_slot),
        12,
        "Holy Locket must inherit Magic Wand charges"
    );
}

#[test]
fn urn_soul_damage_pure_dot_not_shortened_by_status_resistance() {
    let (mut world, r, d) = two_heroes(HeroId::SHADOW_FIEND, HeroId::PUDGE, 600);
    // Grant 50% Status Resistance to target.
    let mut mods = crate::game::AppliedModifiers::default();
    mods.push(crate::game::AppliedModifier {
        spec: bota_proto::ModifierSpec {
            status_resist: 5000,
            ..bota_proto::ModifierSpec::NOMINAL
        },
        ticks_left: Some(1000),
        origin: crate::game::AppliedOrigin::Setup,
    });
    world.applied.insert(d, mods);
    give_item(&mut world, r, 0, ItemId::URN_OF_SHADOWS, 2);
    world.settle();
    assert_eq!(world.stats.get(d).expect("stats").status_resist_bp, 5000);

    let mut events = Vec::new();
    assert!(world.use_item(r, 0, Target::Unit(wire_id(d)), &mut events));
    let soul = world
        .modifiers
        .get(d)
        .and_then(|list| {
            list.0
                .iter()
                .find(|m| matches!(m.kind, ModifierKind::SoulDamage { .. }))
        })
        .expect("SoulDamage applied");
    // 7.42: timed non-aura enemy debuffs (including SoulDamage) are shortened by 50% SR.
    assert_eq!(
        soul.ticks_total,
        Some(120),
        "SoulDamage duration is shortened by 50% status resistance"
    );
}

#[test]
fn holy_locket_rejects_illusions_and_preserves_charges() {
    let (mut world, user, ally, _) = three_heroes(200, 1800);
    world.make_rune_illusions(ally);
    let illusion = world
        .entities
        .iter()
        .find(|&unit| world.wears_illusion(unit))
        .unwrap();
    let target = Target::Unit(wire_id(illusion));
    give_item(&mut world, user, 0, ItemId::HOLY_LOCKET, 20);
    assert!(!world.use_item(user, 0, target, &mut Vec::new()));
    assert_eq!(charges_at(&world, user, 0), 20);
}

#[test]
fn holy_locket_restores_cycloned_and_astraled_allies() {
    use bota_core::{ModFlags, StatDelta};

    let modifiers = [
        ModifierKind::Cyclone {
            effect: EffectId::CYCLONE,
            drop_damage: 0,
            movable_speed: 0,
            damage_amp_bp: 10_000,
        },
        ModifierKind::StatMod {
            effect: EffectId::ASTRAL_IMPRISONMENT_PRISON,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED),
        },
    ];
    for modifier in modifiers {
        let (mut world, user, ally, _) = three_heroes(200, 1800);
        let effect = modifier.effect_id();
        put_on(&mut world, ally, modifier, 60);
        world.ensure_stats(ally);
        let stats = world.stats.get(ally).expect("ally stats");
        assert!(stats.invulnerable);
        assert_eq!(stats.cyclone, effect == EffectId::CYCLONE);
        assert_eq!(
            stats.out_of_world,
            effect == EffectId::ASTRAL_IMPRISONMENT_PRISON
        );

        let hp = Fixed::from_int(200);
        let mana = Fixed::from_int(50);
        world.health.get_mut(ally).expect("ally health").hp = hp;
        world.mana.get_mut(ally).expect("ally mana").mana = mana;
        give_item(&mut world, user, 0, ItemId::HOLY_LOCKET, 2);

        assert!(world.use_item(user, 0, Target::Unit(wire_id(ally)), &mut Vec::new()));
        assert_eq!(charges_at(&world, user, 0), 0);
        assert!(world.health.get(ally).expect("ally health").hp > hp);
        assert_eq!(
            world.mana.get(ally).expect("ally mana").mana,
            mana + Fixed::from_int(30)
        );
    }
}

#[test]
fn empty_death_charge_items_win_before_distance_then_holder_and_slot() {
    // An empty Vessel beats a closer charged Vessel. Its holder's Urn is excluded.
    let (mut world, close, far, victim) = three_heroes(900, 100);
    give_item(&mut world, close, 0, ItemId::SPIRIT_VESSEL, 3);
    give_item(&mut world, far, 0, ItemId::URN_OF_SHADOWS, 0);
    give_item(&mut world, far, 1, ItemId::SPIRIT_VESSEL, 0);
    world.kill_by_hp_removal(close, victim);
    assert_eq!(charges_at(&world, close, 0), 3);
    assert_eq!(charges_at(&world, far, 0), 0);
    assert_eq!(charges_at(&world, far, 1), 2);
}

#[test]
fn spirit_vessel_gains_charges_on_its_bearers_death() {
    let (mut world, bearer, enemy) = two_heroes(HeroId::SVEN, HeroId::LION, 200);
    give_item(&mut world, bearer, 0, ItemId::URN_OF_SHADOWS, 0);
    give_item(&mut world, bearer, 1, ItemId::SPIRIT_VESSEL, 0);
    world.kill_by_hp_removal(enemy, bearer);
    assert_eq!(charges_at(&world, bearer, 0), 0);
    assert_eq!(charges_at(&world, bearer, 1), 2);
}

#[test]
fn soul_release_leaves_linkens_sphere_ready() {
    for (item, effect) in [
        (ItemId::URN_OF_SHADOWS, EffectId::URN_DAMAGE),
        (ItemId::SPIRIT_VESSEL, EffectId::SPIRIT_VESSEL_DAMAGE),
    ] {
        let (mut world, user, enemy) = two_heroes(HeroId::LION, HeroId::SVEN, 200);
        give_item(&mut world, user, 0, item, 2);
        give_item(&mut world, enemy, 0, ItemId::LINKENS_SPHERE, 0);
        assert!(world.use_item(user, 0, Target::Unit(wire_id(enemy)), &mut Vec::new()));
        assert!(has_effect(&world, enemy, effect));
        assert_eq!(slot_of(&world, enemy, 0).unwrap().cooldown, 0);
        assert_eq!(charges_at(&world, user, 0), 1);
    }
}

#[test]
fn equal_distance_empty_vessels_award_the_earlier_holder_and_exclude_both_urns() {
    let (mut world, earlier, later, victim) = three_heroes(800, 400);
    let pos = world.pos(victim).unwrap();
    world.transform.get_mut(earlier).unwrap().pos = pos - Vec2::from_ints(400, 0);
    world.transform.get_mut(later).unwrap().pos = pos + Vec2::from_ints(400, 0);
    give_item(&mut world, earlier, 0, ItemId::SPIRIT_VESSEL, 0);
    give_item(&mut world, later, 0, ItemId::SPIRIT_VESSEL, 0);
    give_item(&mut world, earlier, 1, ItemId::URN_OF_SHADOWS, 0);
    give_item(&mut world, later, 1, ItemId::URN_OF_SHADOWS, 0);
    world.kill_by_hp_removal(later, victim);
    assert_eq!(charges_at(&world, earlier, 0), 2);
    assert_eq!(charges_at(&world, later, 0), 0);
    assert_eq!(charges_at(&world, earlier, 1), 0);
    assert_eq!(charges_at(&world, later, 1), 0);
}

#[test]
fn soul_release_refuses_an_undetected_enemy_at_execution() {
    let (mut world, user, enemy) = two_heroes(HeroId::LION, HeroId::SVEN, 200);
    let item = ItemId::SPIRIT_VESSEL;
    give_item(&mut world, user, 0, item, 2);
    world.all_vision = false;
    put_on(&mut world, enemy, ModifierKind::RuneDisguise, 120);
    world.settle();
    assert!(!world.can_see_of(user, enemy));
    assert!(!world.use_effect(
        user,
        0,
        (item, bota_core::item_def(item).unwrap()),
        Target::Unit(wire_id(enemy))
    ));
    assert_eq!(charges_at(&world, user, 0), 2);
}

#[test]
fn holy_locket_passive_amplifies_outgoing_heals_and_active_amplifies_incoming_heals_only() {
    let mut world = World::new();
    world.all_vision = true;
    let mid = Vec2::from_ints(7500, 7500);
    let holder = super::hero_harness::spawn_seated(&mut world, 0, Team::Radiant, HeroId::LION, mid);
    let ally = super::hero_harness::spawn_seated(
        &mut world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        mid + Vec2::from_ints(200, 0),
    );
    give_item(&mut world, holder, 0, ItemId::HOLY_LOCKET, 16);
    world.refresh_stats();
    let regen_before = world.stats.get(ally).unwrap().hp_regen;

    world.health.get_mut(ally).unwrap().hp = Fixed::from_int(100);
    world.heal_from_ability(
        holder,
        ally,
        bota_proto::AbilityId::PURIFICATION,
        Fixed::from_int(100),
    );
    let healed_ally = (world.health.get(ally).unwrap().hp - Fixed::from_int(100)).to_int();
    assert_eq!(
        healed_ally, 110,
        "Holy Blessing passive must amplify outgoing heals provided to allies by 10%"
    );

    world.health.get_mut(holder).unwrap().hp = Fixed::from_int(100);
    world.heal_from_ability(
        ally,
        holder,
        bota_proto::AbilityId::PURIFICATION,
        Fixed::from_int(100),
    );
    let healed_holder = (world.health.get(holder).unwrap().hp - Fixed::from_int(100)).to_int();
    assert_eq!(
        healed_holder, 100,
        "Holy Blessing passive must NOT amplify heals received from another ally"
    );

    world.health.get_mut(ally).unwrap().hp = Fixed::from_int(100);
    let mut events = Vec::new();
    assert!(world.use_item(holder, 0, Target::Unit(wire_id(ally)), &mut events));
    let gained = (world.health.get(ally).unwrap().hp - Fixed::from_int(100)).to_int();
    assert_eq!(
        gained, 344,
        "16-charge Locket on ally must heal 16 * 17 * 1.10 * 1.15 = 344 HP"
    );
    assert_eq!(
        world.stats.get(ally).unwrap().hp_regen,
        regen_before,
        "Holy Locket active buff must amplify incoming heals only, not HP regeneration"
    );
}
