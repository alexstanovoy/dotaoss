//! Centaur Warrunner (`npc_dota_hero_centaur`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};

fn centaur_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::CENTAUR, enemy_offset)
}

fn set_centaur_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::HOOF_STOMP => q,
                    AbilityId::DOUBLE_EDGE => w,
                    AbilityId::RETALIATE => e,
                    AbilityId::STAMPEDE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

/// Amounts of every blow `victim` took over `ticks`, in the order they landed.
fn damage_over(victim: Entity, f: &mut HeroTestFixture, ticks: u32) -> Vec<i32> {
    let mut taken = Vec::new();
    for _ in 0..ticks {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind()
                && target == wire_id(victim)
            {
                taken.push(amount);
            }
        }
    }
    taken
}

fn apply_bkb(world: &mut World, unit: Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
}

#[test]
fn centaur_horsepower_innate_str_ms_cap_and_break() {
    let mut f = centaur_arena(400);
    set_centaur_skills(&mut f, 1, 0, 0, 0, 0);

    // Base MS 295 + 40% of 28 STR (11.2) = 306.2 MS.
    let ms_l1 = stats_of(&f.world, f.hero).move_speed;
    assert!(
        (ms_l1 - Fixed::from_ratio(3062, 10)).abs() <= Fixed::from_ratio(1, 1000),
        "Horsepower must add 40% of Strength to move speed: {ms_l1:?}"
    );

    // Break disables Horsepower bonus MS.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    let ms_broken = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(ms_broken, 295, "Break must disable Horsepower bonus MS");

    // High STR + speed items respect the standard 550 move speed cap (Patch 7.39b removed 600 cap).
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |_| true);
    set_centaur_skills(&mut f, 25, 0, 0, 0, 0);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::HEART);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::HEART);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::TRAVEL_BOOTS_2);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::YASHA);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Hastened { pct: 50 }, None, None, Some(150)),
    );
    f.world.refresh_stats();
    let ms_capped = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(
        ms_capped, 550,
        "Horsepower must respect the standard 550 MS cap (ms={ms_capped})"
    );
}

#[test]
fn centaur_hoof_stomp_movable_windup_bkb_and_cancel() {
    let mut f = centaur_arena(450);
    set_centaur_skills(&mut f, 25, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 6); // L25 +1s Hoof Stomp stun
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Start Hoof Stomp outside 325 radius (at 450) and walk toward foe during the 0.5s wind-up!
    let q_slot = slot_of(&f.world, f.hero, AbilityId::HOOF_STOMP);
    let start_pos = f.pos(f.hero);
    f.cast(0, q_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::HOOF_STOMP_WINDUP),
        "Hoof Stomp must apply wind-up buff"
    );
    let foe_pos = f.pos(f.foe);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(foe_pos),
        },
    );
    let blows = damage_over(f.foe, &mut f, 18);
    assert!(
        f.pos(f.hero).x > start_pos.x + Fixed::from_int(80),
        "Centaur must be able to move freely during Hoof Stomp wind-up"
    );
    // stomp_damage 280 at rank 4 through Pudge's 27 % magic resistance: 204.4, reported 205
    // (the real server reports 205).
    assert_eq!(
        blows,
        [205],
        "Hoof Stomp must detonate at Centaur's new position and damage enemy"
    );
    assert!(f.world.held(f.foe), "Hoof Stomp must stun enemy");

    // 7.42 BKB: Magical damage hits BKB'd enemy; stun attaches dormantly and activates when BKB ends.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    apply_bkb(&mut f.world, f.foe);
    f.cast(0, q_slot, Target::None);
    // Through BKB's 60 % on top of the 27 %: 280 * 0.73 * 0.4 = 81.76, reported 82.
    assert_eq!(
        damage_over(f.foe, &mut f, 20),
        [82],
        "7.42 BKB: Hoof Stomp magical damage must hit BKB'd enemy"
    );
    assert!(
        !f.world.held(f.foe),
        "7.42 BKB: Hoof Stomp must NOT stun while BKB holds"
    );
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::SERPENT_WARD
        });
    f.world.refresh_stats();
    assert!(
        f.world.held(f.foe),
        "7.42 BKB: dormant Hoof Stomp stun must activate once BKB expires"
    );

    // Stunning Centaur during wind-up cancels Hoof Stomp.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, q_slot, Target::None);
    f.step(3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(30)),
    );
    f.world.refresh_stats();
    assert_eq!(
        damage_over(f.foe, &mut f, 20),
        Vec::<i32>::new(),
        "Stunning Centaur during Hoof Stomp wind-up must cancel detonation"
    );
}

#[test]
fn centaur_double_edge_str_nuke_nonlethal_self_bkb_and_shard() {
    let mut f = centaur_arena(150);
    set_centaur_skills(&mut f, 15, 0, 4, 0, 0);
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 2); // L15 +25% Double Edge STR damage
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Put Centaur at 10 HP to verify non-lethal self-damage!
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(10);
    }
    let str_before = stats_of(&f.world, f.hero).attributes.strength.to_int();
    let w_slot = slot_of(&f.world, f.hero, AbilityId::DOUBLE_EDGE);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    // The tick the self-damage lands, a lethal one is spared at 1 HP.
    let mut hp_after_self_damage = None;
    let mut foe_damage = Vec::new();
    for _ in 0..15 {
        let events = f.world.advance_trusted(&[]);
        foe_damage.extend(super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::DOUBLE_EDGE)),
        ));
        let hurt = events.iter().any(|event| {
            matches!(
                event.kind(),
                bota_proto::EventKind::Damaged { target, .. } if target == wire_id(f.hero)
            )
        });
        if hurt && hp_after_self_damage.is_none() {
            hp_after_self_damage = Some(f.hp(f.hero).to_int());
        }
    }

    assert!(
        f.world.alive(f.hero),
        "Double Edge self-damage must be non-lethal"
    );
    assert_eq!(
        hp_after_self_damage,
        Some(1),
        "Non-lethal Double Edge self-damage leaves Centaur alive at 1 HP"
    );
    // Rank-four Shard Double Edge applies +12% STR (+10.5 -> 98.7 STR) BEFORE damage:
    // 330 + 160% of 98.7 STR = 487 raw, through 27% resistance -> 356.
    assert_eq!(foe_damage, [356]);
    assert!(
        f.has_effect(f.foe, EffectId::DOUBLE_EDGE_SLOW),
        "Shard Double Edge must slow enemy"
    );
    assert!(
        f.has_effect(f.hero, EffectId::DOUBLE_EDGE_BUFF),
        "Shard Double Edge must grant stacking STR buff on hero hit"
    );
    assert!(
        stats_of(&f.world, f.hero).attributes.strength.to_int() > str_before,
        "Shard Double Edge buff must increase Centaur Strength"
    );

    // Shard Double Edge hitting a BKB'd enemy hero still grants STR stacks and dormant slow.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::DOUBLE_EDGE_BUFF
        });
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    apply_bkb(&mut f.world, f.foe);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    assert_eq!(
        f.step_hits_of(
            15,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::DOUBLE_EDGE)
        ),
        [143] // Avatar reduces the same Shard pre-damage STR hit by another 60%.
    );
    assert!(
        f.has_effect(f.hero, EffectId::DOUBLE_EDGE_BUFF),
        "Shard Double Edge must grant STR stack even when hitting a BKB'd enemy hero"
    );
    assert!(
        f.has_effect(f.foe, EffectId::DOUBLE_EDGE_SLOW),
        "Shard Double Edge slow attaches dormantly under BKB"
    );
}

#[test]
fn centaur_retaliate_return_damage_break_and_talent() {
    let mut f = centaur_arena(140);
    set_centaur_skills(&mut f, 20, 0, 0, 4, 0);
    grant_talent(&mut f.world, f.hero, 5); // L20 +45 Retaliate damage
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(f.hero)),
        },
    );
    // Rank-four Retaliate 90 + 35% of 109.7 STR through 13/6 armor.
    assert_eq!(
        f.step_hits_of(
            30,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::RETALIATE)
        ),
        [114]
    );

    // Break disables Retaliate.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    assert_eq!(
        damage_over(f.foe, &mut f, 40),
        Vec::<i32>::new(),
        "Break must disable Retaliate return damage"
    );
}

#[test]
fn centaur_stampede_global_haste_trample_once_bkb_and_scepter() {
    let mut f = centaur_arena(150);
    set_centaur_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Spawn an allied courier to verify Stampede does NOT buff couriers.
    let courier = f.world.spawn_unit(
        &bota_core::COURIER,
        Team::Radiant,
        f.pos(f.hero) - Vec2::from_ints(100, 0),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::STAMPEDE);
    let foe_hp = f.hp(f.foe);
    f.cast(0, r_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::CENTAUR_STAMPEDE),
        "Stampede must buff Centaur"
    );
    assert!(
        !f.has_effect(courier, EffectId::CENTAUR_STAMPEDE),
        "Stampede must NOT buff allied couriers"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        Fixed::from_int(550),
        "Stampede must grant max haste speed"
    );
    assert!(
        stats_of(&f.world, f.hero).phased,
        "Stampede must grant phased movement"
    );

    // Walk through foe to trample them once.
    let fpos = f.pos(f.foe);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: fpos.x + Fixed::from_int(150),
                y: fpos.y,
            }),
        },
    );
    f.step(30);
    let hp_after_trample = f.hp(f.foe);
    assert!(
        hp_after_trample < foe_hp,
        "Stampede must trample enemy for STR-scaled Magical damage"
    );
    assert!(
        f.has_effect(f.foe, EffectId::CENTAUR_STAMPEDE_SLOW),
        "Stampede trample must apply movement slow"
    );

    // Walking back over the same enemy during the same Stampede must NOT trample twice.
    f.order(
        0,
        Order::Move {
            target: Target::Pos(fpos),
        },
    );
    assert_eq!(
        damage_over(f.foe, &mut f, 25),
        Vec::<i32>::new(),
        "Stampede must trample each enemy at most once per cast"
    );
}

#[test]
fn centaur_work_horse_and_hitch_a_ride_cart_and_teardown() {
    let mut f = centaur_arena(500);
    set_centaur_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.refresh_stats();

    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::WORK_HORSE),
        1,
        "Scepter must grant Work Horse"
    );
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::CENTAUR_MOUNT),
        1,
        "Scepter must grant Hitch a Ride (centaur_mount)"
    );

    // Spawn an allied hero right next to Centaur, an unmounted allied positive control,
    // plus Dire Lion (Hex) and Tidehunter (Ravage).
    let cpos = f.pos(f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (100, 0));
    let dire_lion = f.spawn_seated(3, Team::Dire, HeroId::LION, (250, 0));
    f.set_level_and_skills(dire_lion, 6, [0, 1, 0, 0]);
    let dire_tide = f.spawn_seated(4, Team::Dire, HeroId::TIDEHUNTER, (250, 100));
    f.set_level_and_skills(dire_tide, 6, [0, 0, 0, 0, 1]);
    let unmounted = f.spawn_seated(5, Team::Radiant, HeroId::SVEN, (100, 30));
    let foe_pos = f.pos(f.foe);
    let _creep = spawn_creep(&mut f.world, Team::Dire, foe_pos);

    // Cast Work Horse -> grants self-Stampede.
    let wh_slot = slot_of(&f.world, f.hero, AbilityId::WORK_HORSE);
    f.cast(0, wh_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::CENTAUR_WORK_HORSE)
            && f.has_effect(f.hero, EffectId::CENTAUR_STAMPEDE),
        "Work Horse must grant CENTAUR_WORK_HORSE and CENTAUR_STAMPEDE"
    );

    // Cast Hitch a Ride on ally -> ally enters the cart, becomes invulnerable, and follows Centaur.
    let mount_slot = slot_of(&f.world, f.hero, AbilityId::CENTAUR_MOUNT);
    f.cast(0, mount_slot, Target::Unit(wire_id(ally)));
    f.step(5);
    assert!(
        f.has_effect(ally, EffectId::CENTAUR_CART),
        "Hitch a Ride must put ally in cart"
    );
    assert!(
        stats_of(&f.world, ally).invulnerable,
        "Hitch a Ride must grant true invulnerability"
    );
    assert!(
        !f.world.is_out_of_world(ally),
        "Cart passenger remains in-world (not banished)"
    );

    // Hostile targeted Hex is rejected without spending mana or cooldown.
    let hex_slot = slot_of(&f.world, dire_lion, AbilityId::HEX);
    let lion_mana_before = f.world.mana.get(dire_lion).expect("mana").mana;
    f.cast(3, hex_slot, Target::Unit(wire_id(ally)));
    f.step(2);
    assert_eq!(
        f.world.mana.get(dire_lion).expect("mana").mana,
        lion_mana_before,
        "invulnerable cart passenger rejects Hex without spending mana"
    );
    assert_eq!(
        f.world.abilities.get(dire_lion).expect("book").slots[usize::from(hex_slot)].cooldown,
        0,
        "invulnerable cart passenger rejects Hex without starting cooldown"
    );

    // Positive control for Hex: the same Dire Lion lands Hex on the unmounted ally right beside it.
    f.cast(3, hex_slot, Target::Unit(wire_id(unmounted)));
    f.step(3);
    assert!(
        f.has_effect(unmounted, EffectId::LION_VOODOO),
        "positive control: Dire Lion Hex must land on unmounted ally"
    );

    let dest = Vec2 {
        x: cpos.x - Fixed::from_int(300),
        y: cpos.y,
    };
    // Issue a Move order to the cart passenger in the opposite direction: passenger must stay on cart!
    f.order(
        2,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: cpos.x + Fixed::from_int(800),
                y: cpos.y,
            }),
        },
    );
    f.order(
        0,
        Order::Move {
            target: Target::Pos(dest),
        },
    );
    f.step(20);
    assert!(
        f.pos(f.hero).x < cpos.x,
        "Centaur must actually move toward destination"
    );
    let dist_sq = f.pos(ally).distance_squared(f.pos(f.hero));
    assert!(
        dist_sq <= Fixed::from_int(120).squared_raw(),
        "Cart passenger must ignore Move orders and follow Centaur's movement"
    );

    // Area damage/disables (Ravage + direct hit) deal 0 damage and do not stun the passenger,
    // while Ravage still damages and stuns Centaur right next to the passenger.
    let before = f.hp(ally);
    let hero_before = f.hp(f.hero);
    let ravage_slot = slot_of(&f.world, dire_tide, AbilityId::RAVAGE);
    f.cast(4, ravage_slot, Target::None);
    f.world
        .push_hit(Some(f.foe), ally, 100, bota_proto::DamageKind::Pure, None);
    f.step(55);
    assert_eq!(
        f.hp(ally),
        before,
        "invulnerable cart passenger takes 0 damage from Ravage and AoE hits"
    );
    assert!(
        !f.has_effect(ally, EffectId::TIDEHUNTER_RAVAGE),
        "invulnerable cart passenger is not stunned by Ravage"
    );
    assert!(
        f.hp(f.hero) < hero_before && f.has_effect(f.hero, EffectId::TIDEHUNTER_RAVAGE),
        "positive control: Ravage must damage and stun Centaur at the same location"
    );

    // Full reset teardown releases cart passenger and clears all Centaur state cleanly.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(
        !f.has_effect(ally, EffectId::CENTAUR_CART),
        "Teardown must release cart passenger"
    );
    assert!(f.world.centaur.stomps.is_empty());
    assert!(f.world.centaur.stampedes.is_empty());
    assert!(f.world.centaur.carts.is_empty());
}

/// Damage Retaliate deals each tick, by the unit it strikes.
fn retaliations(events: &[crate::game::Event]) -> Vec<(bota_proto::EntityId, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::RETALIATE)),
                ..
            } => Some((target, amount)),
            _ => None,
        })
        .collect()
}

/// Retaliate's blows on a Sniper after one attack of its on Centaur, Centaur disjointing the
/// attack in flight or not.
fn retaliate_on_a_sniper_shot(disjointed: bool) -> Vec<(bota_proto::EntityId, i32)> {
    let mut f = HeroTestFixture::with_foe(HeroId::CENTAUR, HeroId::SNIPER, 500);
    set_centaur_skills(&mut f, 20, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(f.hero)),
        },
    );
    let mut struck = Vec::new();
    for _ in 0..60 {
        struck.extend(retaliations(&f.world.step()));
        let in_flight = f
            .world
            .projectile
            .iter()
            .any(|(_, shot)| shot.target == f.hero && shot.source == Some(f.foe));
        if in_flight {
            break;
        }
    }
    // One shot only.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    if disjointed {
        f.world.disjoint(f.hero);
    }
    for _ in 0..60 {
        struck.extend(retaliations(&f.world.step()));
    }
    struck
}

#[test]
fn retaliate_answers_an_attack_when_it_hits_and_not_one_disjointed_in_flight() {
    let hit = retaliate_on_a_sniper_shot(false);
    assert_eq!(
        hit.len(),
        1,
        "the shot that lands is answered once: {hit:?}"
    );
    assert!(
        retaliate_on_a_sniper_shot(true).is_empty(),
        "a shot disjointed in flight never hit, so nothing answers it"
    );
}

#[test]
fn retaliate_deals_half_its_damage_to_a_tower() {
    let mut f = centaur_arena(2000);
    set_centaur_skills(&mut f, 20, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let at = f.pos(f.hero) + Vec2::from_ints(400, 0);
    let tower = f.world.spawn_unit(bota_core::tower_def(1), Team::Dire, at);
    f.world.refresh_stats();
    let mut struck = Vec::new();
    for _ in 0..90 {
        struck.extend(retaliations(&f.world.step()));
    }
    let dealt = struck
        .iter()
        .find(|(target, _)| *target == wire_id(tower))
        .map(|&(_, amount)| amount)
        .expect("the tower's shot is answered");
    let lvl = 3;
    let strength = stats_of(&f.world, f.hero).attributes.strength.to_int();
    let rv = &bota_core::heroes::centaur::data::CENTAUR_RETURN_V;
    let full = f.world.lv_int(f.hero, &rv.return_damage, lvl)
        + strength * f.world.lv_int(f.hero, &rv.return_damage_str, lvl) / 100;
    let armor = stats_of(&f.world, tower).armor;
    let on_tower = |raw: i32| {
        bota_core::Damage::whole(raw)
            .mitigate(bota_proto::DamageKind::Physical, armor, 0)
            .floor()
    };
    assert!(
        (on_tower(full / 2) - 1..=on_tower(full / 2) + 1).contains(&dealt),
        "half of {full} after the tower's armor, not {dealt} (full would be {})",
        on_tower(full)
    );
}

#[test]
fn shard_double_edge_slows_the_enemy_heroes_it_hits_and_no_creep() {
    let mut f = centaur_arena(150);
    set_centaur_skills(&mut f, 15, 0, 4, 0, 0);
    grant_shard(&mut f.world, f.hero);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    let beside = f.pos(f.foe) + Vec2::from_ints(0, 60);
    let creep = spawn_creep(&mut f.world, Team::Dire, beside);
    f.world.refresh_stats();
    let w_slot = slot_of(&f.world, f.hero, AbilityId::DOUBLE_EDGE);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(
        f.has_effect(f.foe, EffectId::DOUBLE_EDGE_SLOW),
        "the hero is slowed"
    );
    assert!(f.hp(creep) < f.max_hp(creep), "the creep is struck");
    assert!(
        !f.has_effect(creep, EffectId::DOUBLE_EDGE_SLOW),
        "but not slowed: the Shard slows heroes"
    );
}
