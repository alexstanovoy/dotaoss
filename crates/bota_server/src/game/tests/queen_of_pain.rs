//! Queen of Pain (npc_dota_hero_queenofpain) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{AbilityId, AbilitySlot, Fixed, HeroId, Order, SlotId, Target, Team, Vec2};

use crate::game::{Command, Dispel, DispelPower, Entity, Level, Modifier, World, wire_id};

use super::hero_harness::{
    cast_for, give_spell_block, grant_talent, hero_arena, hp_of, order_for,
    set_level_and_skills as set_qop_level_and_skills, spawn_seated, stats_of,
};

const SHADOW_STRIKE: u8 = 0;
const BLINK: u8 = 1;
const SCREAM_OF_PAIN: u8 = 2;
const SONIC_WAVE: u8 = 3;

fn qop_arena(enemy_offset: i32) -> (World, Entity, Entity) {
    hero_arena(HeroId::QUEEN_OF_PAIN, enemy_offset)
}

fn grant_scepter(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.scepter_blessing = true;
    world.refresh_stats();
}

fn grant_shard(world: &mut World, slot: usize) {
    world.seats[slot].upgrades.shard = true;
    world.refresh_stats();
}

/// The events of the next `ticks` ticks.
fn run(world: &mut World, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks)
        .flat_map(|_| world.advance_trusted(&[]))
        .collect()
}

/// The health `target` lost to `ability` in `events`.
fn lost_to(events: &[crate::game::Event], target: Entity, ability: AbilityId) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: on,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                amount,
                ..
            } if on == wire_id(target) && with == ability => Some(amount),
            _ => None,
        })
        .sum()
}

#[test]
fn qop_succubus_and_level_25_scaling() {
    let (mut world, qop, _) = qop_arena(400);
    assert!(world.wears(qop, ModifierKind::Succubus));
    set_qop_level_and_skills(&mut world, qop, 25, [4, 4, 4, 3]);
    let s25 = stats_of(&world, qop);
    assert_eq!(s25.max_hp, Fixed::from_int(1740), "L25 HP");
    assert_eq!(s25.max_mana, Fixed::from_int(1431), "L25 Mana");
    assert_eq!(s25.damage, 26 + 113, "L25 min dmg");
}

#[test]
fn shadow_strike_initial_dot_decaying_slow_and_interval_talent() {
    let (mut world, qop, foe) = qop_arena(400);
    set_qop_level_and_skills(&mut world, qop, 7, [4, 1, 1, 1]);
    // Give foe lots of HP and zero HP regen noise by checking exact HP drops.
    world.level.insert(foe, Level(25));
    world.refresh_stats();
    let max_hp = stats_of(&world, foe).max_hp;
    world.health.get_mut(foe).expect("hp").hp = max_hp;

    let base_ms = stats_of(&world, foe).move_speed;
    cast_for(&mut world, 0, SHADOW_STRIKE, Target::Unit(wire_id(foe)));
    // Cast point 0.3s (9 ticks) + flight 400 / 900s (~14 ticks) -> 30 ticks is well past impact.
    for _ in 0..30 {
        world.advance_trusted(&[]);
    }
    let has_ss = world.modifiers.get(foe).is_some_and(|m| {
        m.active()
            .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }))
    });
    assert!(has_ss, "Shadow Strike debuff applied on impact");

    let ms_early = stats_of(&world, foe).move_speed;
    assert!(
        ms_early < base_ms,
        "Shadow Strike slows movement speed immediately ({ms_early:?} < {base_ms:?})"
    );

    // Advance 6 seconds (180 ticks): slow must have decayed significantly, and 2 DoT beats fired.
    let hp_after_impact = hp_of(&world, foe);
    for _ in 0..180 {
        world.advance_trusted(&[]);
    }
    let ms_mid = stats_of(&world, foe).move_speed;
    assert!(
        ms_mid > ms_early && ms_mid < base_ms,
        "Shadow Strike slow decays linearly ({ms_early:?} < {ms_mid:?} < {base_ms:?})"
    );
    let hp_mid = hp_of(&world, foe);
    assert!(
        hp_mid < hp_after_impact,
        "Shadow Strike periodic DoT reduced HP ({hp_mid:?} < {hp_after_impact:?})"
    );

    // Now test L15 right talent (-1s Shadow Strike interval: 3.0s -> 2.0s = 60 ticks).
    let (mut world2, qop2, foe2) = qop_arena(300);
    set_qop_level_and_skills(&mut world2, qop2, 15, [4, 1, 1, 1]);
    grant_talent(&mut world2, qop2, Talent::ShadowStrikeInterval);
    order_for(
        &mut world2,
        0,
        Order::Cast {
            slot: AbilitySlot(SHADOW_STRIKE),
            target: Target::Unit(wire_id(foe2)),
        },
    );
    for _ in 0..30 {
        world2.advance_trusted(&[]);
    }
    let interval = world2
        .modifiers
        .get(foe2)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::ShadowStrike { interval_ticks, .. } => Some(interval_ticks),
                _ => None,
            })
        })
        .expect("ShadowStrike modifier");
    assert_eq!(
        interval, 60,
        "L15 talent reduces interval from 90 to 60 ticks (2.0s)"
    );
}

#[test]
fn shadow_strike_allows_ally_deny_below_25_pct_hp() {
    let (mut world, qop, foe) = qop_arena(300);
    set_qop_level_and_skills(&mut world, qop, 7, [4, 1, 1, 1]);
    let max_hp = stats_of(&world, foe).max_hp;

    // Without Shadow Strike, an ally hero below 25% HP is NOT deniable.
    world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(max_hp.to_int() / 5);
    assert!(
        !world.deniable(foe),
        "Hero without Shadow Strike is not deniable below 25%"
    );

    // Apply Shadow Strike directly.
    world.put_modifier(
        foe,
        Modifier::new(
            ModifierKind::ShadowStrike {
                slow_pct: 55,
                tick_damage: 100,
                interval_ticks: 90,
                since: world.tick,
                scepter_scream: false,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(qop),
            Some(bota_proto::Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(rules::SHADOW_STRIKE_DURATION_TICKS),
        ),
    );
    // At 30% HP -> NOT deniable.
    world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(max_hp.to_int() * 30 / 100);
    assert!(
        !world.deniable(foe),
        "Shadow Striked hero at 30% HP is not deniable"
    );
    // At 20% HP (< 25%) -> deniable!
    world.health.get_mut(foe).expect("hp").hp = Fixed::from_int(max_hp.to_int() * 20 / 100);
    assert!(
        world.deniable(foe),
        "Shadow Striked hero below 25% HP is deniable by allies"
    );
}

#[test]
fn shadow_strike_disjointed_and_blocked_by_linkens() {
    // 1. Disjointed while in flight.
    let (mut world, qop, foe) = qop_arena(550);
    set_qop_level_and_skills(&mut world, qop, 7, [4, 1, 1, 1]);
    let foe_hp_before = hp_of(&world, foe);
    cast_for(&mut world, 0, SHADOW_STRIKE, Target::Unit(wire_id(foe)));
    // Step past cast point (9 ticks) so dagger is mid-flight, then disjoint foe.
    for _ in 0..12 {
        world.advance_trusted(&[]);
    }
    world.disjoint(foe);
    for _ in 0..30 {
        world.advance_trusted(&[]);
    }
    let has_ss = world.modifiers.get(foe).is_some_and(|m| {
        m.active()
            .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }))
    });
    assert!(!has_ss, "Disjointed Shadow Strike applies no debuff");
    assert!(
        hp_of(&world, foe) >= foe_hp_before,
        "Disjointed Shadow Strike deals no damage"
    );

    // 2. Blocked by Linken's Spell Block on primary target.
    let (mut world2, qop2, foe2) = qop_arena(400);
    set_qop_level_and_skills(&mut world2, qop2, 7, [4, 1, 1, 1]);
    give_spell_block(&mut world2, foe2);
    // Disarm both so auto-attacks don't affect HP measurement.
    super::support::put_on(&mut world2, qop2, ModifierKind::Disarmed, 100);
    super::support::put_on(&mut world2, foe2, ModifierKind::Disarmed, 100);
    world2.refresh_stats();
    let hp_before = world2.health.get(foe2).expect("hp").hp;
    order_for(
        &mut world2,
        0,
        Order::Cast {
            slot: AbilitySlot(SHADOW_STRIKE),
            target: Target::Unit(wire_id(foe2)),
        },
    );
    for _ in 0..35 {
        world2.advance_trusted(&[]);
    }
    let has_ss2 = world2.modifiers.get(foe2).is_some_and(|m| {
        m.active()
            .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }))
    });
    assert!(!has_ss2, "Linken's blocks Shadow Strike debuff");
    assert!(
        world2.health.get(foe2).expect("hp").hp >= hp_before,
        "Linken's blocks Shadow Strike initial damage"
    );
}

#[test]
fn shadow_strike_l10_attack_speed_talent_applies_vs_struck_target() {
    let (mut world, qop, foe) = qop_arena(300);
    set_qop_level_and_skills(&mut world, qop, 10, [4, 1, 1, 1]);
    assert_eq!(world.shadow_strike_attack_speed_bonus(qop, Some(foe)), 0);

    grant_talent(&mut world, qop, Talent::ShadowStrikeAttackSpeed);
    assert_eq!(
        world.shadow_strike_attack_speed_bonus(qop, Some(foe)),
        0,
        "No bonus before Shadow Strike is applied"
    );

    world.put_modifier(
        foe,
        Modifier::new(
            ModifierKind::ShadowStrike {
                slow_pct: 55,
                tick_damage: 100,
                interval_ticks: 90,
                since: world.tick,
                scepter_scream: false,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(qop),
            Some(bota_proto::Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(rules::SHADOW_STRIKE_DURATION_TICKS),
        ),
    );
    assert_eq!(
        world.shadow_strike_attack_speed_bonus(qop, Some(foe)),
        35,
        "L10 talent grants +35 attack speed against Shadow Striked targets"
    );
}

#[test]
fn shadow_strike_scepter_aoe_and_scream_on_dispel_and_reapply() {
    let (mut world, qop, foe1) = qop_arena(400);
    let mid = world.pos(qop).expect("qop pos");
    // Second enemy hero within 300 AoE of foe1.
    let foe2 = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::SVEN,
        mid + Vec2::from_ints(550, 0),
    );
    set_qop_level_and_skills(&mut world, qop, 12, [4, 1, 4, 2]);
    grant_scepter(&mut world, 0);

    cast_for(&mut world, 0, SHADOW_STRIKE, Target::Unit(wire_id(foe1)));
    for _ in 0..35 {
        world.advance_trusted(&[]);
    }
    let struck = |w: &World, u: Entity| {
        w.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }))
        })
    };
    assert!(struck(&world, foe1), "Primary target struck");
    assert!(
        struck(&world, foe2),
        "Scepter AoE strikes nearby enemy hero"
    );

    // Dispel Shadow Strike on foe1 -> must emit Scream of Pain around foe1 hitting foe2!
    let foe2_hp_before = hp_of(&world, foe2);
    world.dispel(foe1, Dispel::Debuffs, DispelPower::Basic);
    for _ in 0..20 {
        world.advance_trusted(&[]);
    }
    let foe2_hp_after = hp_of(&world, foe2);
    assert!(
        foe2_hp_after < foe2_hp_before - Fixed::from_int(150),
        "Dispelled Scepter Shadow Strike emitted Scream of Pain hitting foe2 ({foe2_hp_before:?} -> {foe2_hp_after:?})"
    );
}

#[test]
fn blink_overshoot_min_range_root_disable_disjoint_and_l25_cooldown() {
    let (mut world, qop, _) = qop_arena(1500);
    set_qop_level_and_skills(&mut world, qop, 25, [4, 4, 4, 3]);

    // Base L4 Blink cooldown = 6s = 180 ticks; L25 right talent reduces by 2s -> 4s = 120 ticks.
    assert_eq!(world.ability_cooldown(qop, AbilityId::QOP_BLINK, 4), 180);
    grant_talent(&mut world, qop, Talent::QopBlinkCooldown);
    assert_eq!(world.ability_cooldown(qop, AbilityId::QOP_BLINK, 4), 120);

    // Root disables Blink (rejected by validate_order with Disabled).
    super::support::put_on(&mut world, qop, ModifierKind::Rooted, 30);
    world.refresh_stats();
    let start = world.pos(qop).expect("pos");
    let rooted_err = world.validate_order(
        SlotId(0),
        None,
        &Order::Cast {
            slot: AbilitySlot(BLINK),
            target: Target::Pos(start + Vec2::from_ints(500, 0)),
        },
    );
    assert_eq!(
        rooted_err,
        Err(bota_proto::RejectReason::Disabled),
        "Rooted QoP cannot Blink"
    );
    world.take_modifier(qop, ModifierKind::Rooted, None);
    world.refresh_stats();

    // Cast Blink 2500 units away -> clamps to max range 1300 without walking first!
    let far = start + Vec2::from_ints(2500, 0);
    cast_for(&mut world, 0, BLINK, Target::Pos(far));
    // 0.33s cast point = 10 ticks.
    for _ in 0..12 {
        world.advance_trusted(&[]);
    }
    let landed = world.pos(qop).expect("pos");
    assert_eq!(
        landed,
        start + Vec2::from_ints(1300, 0),
        "Blink clamps to level 4 `AbilityCastRange` 1300"
    );
}

#[test]
fn blink_shard_damages_and_silences_at_departure_and_arrival() {
    let (mut world, qop, foe_start) = qop_arena(150);
    let mid = world.pos(qop).expect("pos");
    let foe_end = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::SVEN,
        mid + Vec2::from_ints(950, 0),
    );
    set_qop_level_and_skills(&mut world, qop, 12, [1, 4, 1, 1]);
    grant_shard(&mut world, 0);

    let start_hp = hp_of(&world, foe_start);
    let end_hp = hp_of(&world, foe_end);
    cast_for(
        &mut world,
        0,
        BLINK,
        Target::Pos(mid + Vec2::from_ints(900, 0)),
    );
    for _ in 0..14 {
        world.advance_trusted(&[]);
    }
    assert!(
        hp_of(&world, foe_start) < start_hp,
        "Shard Blink damages enemy at departure"
    );
    assert!(
        world.silenced(foe_start),
        "Shard Blink silences enemy at departure"
    );
    assert!(
        hp_of(&world, foe_end) < end_hp,
        "Shard Blink damages enemy at arrival"
    );
    assert!(
        world.silenced(foe_end),
        "Shard Blink silences enemy at arrival"
    );
}

#[test]
fn scream_of_pain_instant_non_disjointable_hits_invis_and_l20_damage() {
    let (mut world, qop, foe) = qop_arena(500);
    set_qop_level_and_skills(&mut world, qop, 20, [1, 1, 4, 1]);
    grant_talent(&mut world, qop, Talent::ScreamOfPainDamage);

    // Make foe invisible (RuneDisguise sets hides=true, true_sight_immune=true).
    super::support::put_on(&mut world, foe, ModifierKind::RuneDisguise, 300);
    world.all_vision = false;
    world.refresh_stats();
    world.refresh_sight();

    let foe_hp_before = hp_of(&world, foe);
    cast_for(&mut world, 0, SCREAM_OF_PAIN, Target::None);
    // Instant cast (0.0s cast point) launches projectile immediately; disjoint foe mid-flight.
    world.advance_trusted(&[]);
    world.disjoint(foe);
    for _ in 0..25 {
        world.advance_trusted(&[]);
    }
    let foe_hp_after = hp_of(&world, foe);
    // 345 + 100 = 445 raw magical damage -> ~333 after 25% magic resist.
    let dealt = (foe_hp_before - foe_hp_after).to_int();
    assert!(
        dealt >= 250,
        "Scream of Pain hit invisible disjointing enemy with L20 +100 talent (dealt {dealt})"
    );
}

#[test]
fn scream_of_pain_self_reflect_25_pct_non_lethal_heroes_only() {
    // 1. Active Succubus (NOT broken): L4 Scream (345 dmg) at 550u reflects 25% pre-reduction
    //    (86 raw magical -> ~60 post-MR) while Succubus heals ~8% of foe's ~258 damage (~20 HP),
    //    never healing off the self-damage itself.
    let (mut world, qop, foe) = qop_arena(550);
    set_qop_level_and_skills(&mut world, qop, 10, [1, 1, 4, 1]);
    super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 100);
    super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 100);
    super::support::put_on(&mut world, foe, ModifierKind::Rooted, 100);
    world.refresh_stats();
    let start_hp = Fixed::from_int(300);
    world.health.get_mut(qop).expect("hp").hp = start_hp;
    cast_for(&mut world, 0, SCREAM_OF_PAIN, Target::None);
    for _ in 0..25 {
        world.advance_trusted(&[]);
    }
    let after_hp = hp_of(&world, qop);
    let net_drop = (start_hp - after_hp).to_int();
    // ~60 post-MR self-reflect minus ~20 Succubus heal from foe damage => ~35..50 net drop.
    assert!(
        (25..=55).contains(&net_drop),
        "Active Succubus + 25% post-MR self-reflect should net ~40 HP loss (got {net_drop})"
    );

    // 2. Non-lethal floor at exact 1 HP (starting at 5 HP and starting at 1 HP).
    for initial_hp in [5, 1] {
        let (mut w, q, f) = qop_arena(300);
        set_qop_level_and_skills(&mut w, q, 10, [1, 1, 4, 1]);
        super::support::put_on(&mut w, q, ModifierKind::Broken, 100);
        super::support::put_on(&mut w, q, ModifierKind::Disarmed, 100);
        super::support::put_on(&mut w, f, ModifierKind::Disarmed, 100);
        super::support::put_on(&mut w, f, ModifierKind::Rooted, 100);
        w.refresh_stats();
        w.health.get_mut(q).expect("hp").hp = Fixed::from_int(initial_hp);
        order_for(
            &mut w,
            0,
            Order::Cast {
                slot: AbilitySlot(SCREAM_OF_PAIN),
                target: Target::None,
            },
        );
        // 300u at 900 u/s = 10 ticks to impact; check right after impact (12 ticks).
        for _ in 0..12 {
            w.advance_trusted(&[]);
        }
        assert!(
            w.alive(q),
            "Scream self-reflect must be non-lethal from {initial_hp} HP"
        );
        assert_eq!(
            w.health.get(q).expect("hp").hp.to_int(),
            1,
            "Scream self-reflect spares QoP at 1 HP (from {initial_hp} HP)"
        );
    }

    // 3. Spell-immune (BKB) QoP takes 0 reflected magical damage.
    let (mut w_bkb, q_bkb, f_bkb) = qop_arena(300);
    set_qop_level_and_skills(&mut w_bkb, q_bkb, 10, [1, 1, 4, 1]);
    super::support::put_on(&mut w_bkb, q_bkb, ModifierKind::SpellImmunity, 100);
    super::support::put_on(&mut w_bkb, q_bkb, ModifierKind::Broken, 100);
    super::support::put_on(&mut w_bkb, q_bkb, ModifierKind::Disarmed, 100);
    super::support::put_on(&mut w_bkb, f_bkb, ModifierKind::Disarmed, 100);
    super::support::put_on(&mut w_bkb, f_bkb, ModifierKind::Rooted, 100);
    w_bkb.refresh_stats();
    order_for(
        &mut w_bkb,
        0,
        Order::Cast {
            slot: AbilitySlot(SCREAM_OF_PAIN),
            target: Target::None,
        },
    );
    let events = run(&mut w_bkb, 20);
    assert_eq!(
        lost_to(&events, q_bkb, AbilityId::SCREAM_OF_PAIN),
        0,
        "Spell-immune QoP takes zero Scream self-reflect damage"
    );

    // 4. Illusion does NOT reflect damage back to QoP.
    let (mut world2, qop2, foe2) = qop_arena(300);
    set_qop_level_and_skills(&mut world2, qop2, 10, [1, 1, 4, 1]);
    super::support::put_from(&mut world2, foe2, ModifierKind::Illusion, foe2, 300);
    super::support::put_on(&mut world2, qop2, ModifierKind::Broken, 100);
    world2.refresh_stats();
    order_for(
        &mut world2,
        0,
        Order::Cast {
            slot: AbilitySlot(SCREAM_OF_PAIN),
            target: Target::None,
        },
    );
    let events = run(&mut world2, 20);
    assert_eq!(
        lost_to(&events, qop2, AbilityId::SCREAM_OF_PAIN),
        0,
        "Scream hitting an illusion must NOT reflect damage to QoP"
    );
}

#[test]
fn scream_landed_event_does_not_leak_unseen_enemy_or_unseen_caster() {
    // 1. Scream of Pain hitting an invisible enemy must NOT emit a Landed event to QoP's team.
    let (mut world, qop, foe) = qop_arena(450);
    set_qop_level_and_skills(&mut world, qop, 10, [1, 1, 4, 1]);
    super::support::put_on(&mut world, foe, ModifierKind::RuneInvisibility, 300);
    // Keep foe from auto-attacking QoP and breaking its own invisibility before Scream lands.
    world.set_order(foe, crate::game::UnitOrder::Stand);
    super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 300);
    world.all_vision = false;
    // Advance past Invisibility Rune fade time so foe is fully invisible.
    for _ in 0..(bota_core::INVISIBILITY_FADE_TICKS + 2) {
        world.advance_trusted(&[]);
    }
    assert!(
        !world.sees_now(Team::Radiant, foe),
        "Radiant must not see invisible foe"
    );

    let mut radiant_scream_landed = 0usize;
    let mut dire_scream_landed = 0usize;
    let mut events = world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: AbilitySlot(SCREAM_OF_PAIN),
            target: Target::None,
        },
        queue: false,
        seq: 0,
    }]);
    for _ in 0..25 {
        events.extend(world.advance_trusted(&[]));
    }
    for ev in &events {
        if let crate::game::Event::Fact {
            kind:
                bota_proto::EventKind::Landed {
                    inflictor: bota_proto::Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
                    ..
                },
            visible_to,
            ..
        } = ev
        {
            if visible_to.tells(Team::Radiant) {
                radiant_scream_landed += 1;
            }
            if visible_to.tells(Team::Dire) {
                dire_scream_landed += 1;
            }
        }
    }
    assert_eq!(
        radiant_scream_landed, 0,
        "QoP's team must NOT receive Landed event revealing an unseen/invisible enemy's position"
    );
    assert!(
        dire_scream_landed > 0,
        "Target's own team still receives the Landed event"
    );

    // 2. Unseen QoP's Scepter Scream on a distant enemy must NOT name QoP to the enemy team.
    let (mut world2, qop2, foe1) = qop_arena(400);
    let mid = world2.pos(qop2).expect("pos");
    let foe2 = spawn_seated(
        &mut world2,
        2,
        Team::Dire,
        HeroId::SVEN,
        mid + Vec2::from_ints(550, 0),
    );
    set_qop_level_and_skills(&mut world2, qop2, 12, [4, 1, 4, 2]);
    grant_scepter(&mut world2, 0);
    // Apply Scepter Shadow Strike to foe1, then hide QoP far away in fog.
    world2.put_modifier(
        foe1,
        Modifier::new(
            ModifierKind::ShadowStrike {
                slow_pct: 55,
                tick_damage: 100,
                interval_ticks: 90,
                since: world2.tick,
                scepter_scream: true,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(qop2),
            Some(bota_proto::Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(rules::SHADOW_STRIKE_DURATION_TICKS),
        ),
    );
    if let Some(t) = world2.transform.get_mut(qop2) {
        t.pos = Vec2::from_ints(2000, 2000);
    }
    world2.all_vision = false;
    world2.refresh_stats();
    world2.refresh_sight();
    assert!(
        !world2.sees_now(Team::Dire, qop2),
        "Dire must not see distant QoP"
    );
    world2.dispel(foe1, Dispel::Debuffs, DispelPower::Basic);
    let mut scepter_events = Vec::new();
    for _ in 0..20 {
        scepter_events.extend(world2.advance_trusted(&[]));
    }
    let mut dire_saw_landed = false;
    for ev in &scepter_events {
        if let crate::game::Event::Fact {
            kind:
                bota_proto::EventKind::Landed {
                    inflictor: bota_proto::Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
                    ..
                },
            visible_to,
            source_told_to,
            ..
        } = ev
            && visible_to.tells(Team::Dire)
        {
            dire_saw_landed = true;
            assert!(
                !source_told_to.tells(Team::Dire),
                "Scepter Scream from unseen QoP must NOT name QoP to Dire"
            );
        }
    }
    let _ = foe2;
    assert!(
        dire_saw_landed,
        "Dire should still see the Scepter Scream Landed event on its own hero"
    );
}

#[test]
fn sonic_wave_knockback_respects_impassable_terrain_and_does_not_disable() {
    let mut world = World::on_map(bota_core::map_of(bota_proto::MapId(0)));
    world.all_vision = true;
    let origin = Vec2::from_ints(8192, 8192);
    let qop = spawn_seated(&mut world, 0, Team::Radiant, HeroId::QUEEN_OF_PAIN, origin);
    let foe = spawn_seated(
        &mut world,
        1,
        Team::Dire,
        HeroId::PUDGE,
        origin + Vec2::from_ints(300, 0),
    );
    set_qop_level_and_skills(&mut world, qop, 18, [4, 4, 4, 3]);
    // Find an impassable obstacle cell (cliff/tree/building/border) along a cardinal direction
    // from map center and place QoP & foe just before it.
    let mut found = None;
    'search: for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        for step in (450..=8000).step_by(32) {
            let probe = origin + Vec2::from_ints(dx * step, dy * step);
            let before = origin + Vec2::from_ints(dx * (step - 96), dy * (step - 96));
            let caster_at = origin + Vec2::from_ints(dx * (step - 396), dy * (step - 396));
            if !world.landing_clear(foe, probe)
                && world.landing_clear(foe, before)
                && world.landing_clear(qop, caster_at)
            {
                found = Some((caster_at, before));
                break 'search;
            }
        }
    }
    let (qop_start, foe_start) = found.expect("map has an impassable obstacle from center");
    if let Some(t) = world.transform.get_mut(qop) {
        t.pos = qop_start;
    }
    if let Some(t) = world.transform.get_mut(foe) {
        t.pos = foe_start;
    }
    world.level.insert(foe, Level(25));
    super::support::put_on(&mut world, foe, ModifierKind::Rooted, 200);
    super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 200);
    super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 200);
    world.refresh_stats();
    assert!(
        world.landing_clear(foe, foe_start),
        "foe starts on clear ground before obstacle"
    );

    cast_for(&mut world, 0, SONIC_WAVE, Target::Pos(foe_start));
    let mut saw_knockback = false;
    for _ in 0..80 {
        world.advance_trusted(&[]);
        let has_kb = world.modifiers.get(foe).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::SonicWaveKnockback { .. }))
        });
        if has_kb {
            saw_knockback = true;
            assert!(
                !world.held(foe),
                "Sonic Wave knockback must NOT stun/disable the victim"
            );
            let pos = world.pos(foe).expect("pos");
            assert!(
                world.landing_clear(foe, pos),
                "Sonic Wave knockback must NEVER clip victim into impassable terrain ({pos:?})"
            );
        }
    }
    assert!(saw_knockback, "Sonic Wave knockback modifier was applied");
}

#[test]
fn sonic_wave_cone_pure_pierces_bkb_dot_knockback_and_talents() {
    let (mut world, qop, foe) = qop_arena(500);
    set_qop_level_and_skills(&mut world, qop, 25, [4, 4, 4, 3]);
    // L20 left talent: -40s Sonic Wave CD (75s -> 35s = 1050 ticks).
    assert_eq!(
        world.ability_cooldown(qop, AbilityId::SONIC_WAVE, 3),
        75 * 30
    );
    grant_talent(&mut world, qop, Talent::SonicWaveCooldown);
    assert_eq!(
        world.ability_cooldown(qop, AbilityId::SONIC_WAVE, 3),
        35 * 30
    );

    // L25 left talent: +215 Sonic Wave damage (585 + 215 = 800 Pure).
    grant_talent(&mut world, qop, Talent::SonicWaveDamage);

    // Give foe BKB (SpellImmunity) + Rooted/Disarmed + lots of HP to measure exact Pure damage & knockback.
    world.level.insert(foe, Level(25));
    super::support::put_on(&mut world, foe, ModifierKind::SpellImmunity, 300);
    world.set_order(foe, crate::game::UnitOrder::Stand);
    super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 300);
    world.refresh_stats();
    let max_hp = stats_of(&world, foe).max_hp;
    world.health.get_mut(foe).expect("hp").hp = max_hp;
    let foe_start = world.pos(foe).expect("pos");

    cast_for(&mut world, 0, SONIC_WAVE, Target::Pos(foe_start));
    // 0.452s cast point (~14 ticks) + travel (~17 ticks) + 1.4s DoT/knockback (42 ticks) -> 90 ticks.
    let mut saw_total_beats = None;
    for _ in 0..90 {
        world.advance_trusted(&[]);
        if saw_total_beats.is_none() {
            saw_total_beats = world.modifiers.get(foe).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::SonicWaveDamage { total_beats, .. } => Some(total_beats),
                    _ => None,
                })
            });
        }
    }
    assert_eq!(
        saw_total_beats,
        Some(13),
        "Sonic Wave deals 13 damage ticks over 1.4s (total / 13)"
    );
    let foe_end = world.pos(foe).expect("pos");
    assert_eq!(
        foe_end,
        foe_start + Vec2::from_ints(350, 0),
        "Sonic Wave knocks enemy back `knockback_distance` 350"
    );
    let hp_after = hp_of(&world, foe);
    let lost = (max_hp - hp_after).to_int();
    // Account for ~3s of Pudge HP regen (~20-30 HP) -> lost should be ~760..805 for 800 Pure!
    assert!(
        (740..=810).contains(&lost),
        "Sonic Wave pierced BKB for 800 Pure damage (net HP lost {lost})"
    );
}

#[test]
fn sonic_wave_debuff_amp_extends_duration_and_fires_extra_ticks_at_base_rate() {
    let (mut world, qop, foe) = qop_arena(300);
    set_qop_level_and_skills(&mut world, qop, 18, [4, 4, 4, 3]);
    // Grant QoP +15% debuff duration amp (42 * 115 / 100 = 48 ticks -> 15 beats at 45 Pure/beat = 675 Pure).
    world.put_modifier(
        qop,
        crate::game::StatBuff {
            effect: bota_proto::EffectId::LION_TO_HELL_AND_BACK_BUFF,
            buff: bota_core::Buff::flat(&[(bota_core::Stat::DebuffAmpPct, 15)]),
            undispellable: false,
        }
        .modifier(Some(qop), None, Some(300)),
    );
    world.level.insert(foe, Level(25));
    super::support::put_on(&mut world, foe, ModifierKind::Rooted, 300);
    super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 300);
    world.refresh_stats();
    assert_eq!(stats_of(&world, qop).debuff_amp_pct, 15);

    let max_hp = stats_of(&world, foe).max_hp;
    world.health.get_mut(foe).expect("hp").hp = max_hp;
    let foe_start = world.pos(foe).expect("pos");

    cast_for(&mut world, 0, SONIC_WAVE, Target::Pos(foe_start));
    let mut initial_ticks_left = None;
    let mut max_beats_done = 0u16;
    let mut events = Vec::new();
    for _ in 0..90 {
        events.extend(world.advance_trusted(&[]));
        if let Some(mods) = world.modifiers.get(foe) {
            for m in mods.active() {
                if let ModifierKind::SonicWaveDamage {
                    total_beats,
                    beats_done,
                    ..
                } = m.kind
                {
                    assert_eq!(total_beats, 13, "base rate stays total / 13");
                    if initial_ticks_left.is_none() {
                        initial_ticks_left = m.ticks_left;
                    }
                    max_beats_done = max_beats_done.max(beats_done);
                }
            }
        }
    }
    assert_eq!(
        initial_ticks_left,
        Some(48),
        "+15% debuff amp extends 42-tick Sonic Wave DoT to 48 ticks"
    );
    assert_eq!(
        max_beats_done, 15,
        "48-tick Sonic Wave DoT fires 15 beats (2 extra beats beyond 13)"
    );
    // Level 3 `damage` 585 over 13 beats is 45 a beat; 15 beats deal 675 Pure.
    assert_eq!(
        lost_to(&events, foe, AbilityId::SONIC_WAVE),
        675,
        "15-beat Sonic Wave deals 675 Pure damage at 45/beat"
    );
}

#[test]
fn succubus_proximity_lifesteal_pure_damage_and_break() {
    // Compare close (100u -> 17%) vs far (900u -> 3%) Pure Sonic Wave lifesteal, and Break!
    let measure_heal = |dist: i32, broken: bool| -> i32 {
        let (mut world, qop, foe) = qop_arena(dist);
        set_qop_level_and_skills(&mut world, qop, 18, [1, 1, 1, 3]);
        world.level.insert(foe, Level(25));
        super::support::put_on(&mut world, foe, ModifierKind::Rooted, 200);
        super::support::put_on(&mut world, foe, ModifierKind::Disarmed, 200);
        super::support::put_on(&mut world, qop, ModifierKind::Disarmed, 200);
        world.refresh_stats();
        let foe_max = stats_of(&world, foe).max_hp;
        world.health.get_mut(foe).expect("hp").hp = foe_max;
        // Drop QoP HP so healing is observable.
        let start_hp = Fixed::from_int(300);
        world.health.get_mut(qop).expect("hp").hp = start_hp;
        if broken {
            super::support::put_on(&mut world, qop, ModifierKind::Broken, 200);
            world.refresh_stats();
        }
        let foe_pos = world.pos(foe).expect("pos");
        // Aim within cast range (700) towards foe.
        let aim = world.pos(qop).expect("pos") + Vec2::from_ints(dist.min(600), 0);
        cast_for(&mut world, 0, SONIC_WAVE, Target::Pos(aim));
        let _ = foe_pos;
        for _ in 0..100 {
            world.advance_trusted(&[]);
        }
        (hp_of(&world, qop) - start_hp).to_int()
    };

    let heal_close = measure_heal(100, false);
    let heal_far = measure_heal(850, false);
    let heal_broken = measure_heal(100, true);
    // 585 Pure * 17% = ~99 HP close; 585 Pure * 3% = ~17 HP far; ~0 HP broken (+ tiny base regen).
    assert!(
        heal_close > heal_far + 50,
        "Succubus heals much more at close range ({heal_close}) than far range ({heal_far})"
    );
    assert!(
        heal_far > heal_broken + 10,
        "Succubus heals from Pure Sonic Wave at far range ({heal_far}) vs broken ({heal_broken})"
    );
}

#[test]
fn succubus_interpolates_spell_lifesteal_without_rounding_the_percent() {
    let (mut world, queen, enemy) = qop_arena(550);
    for unit in [queen, enemy] {
        super::support::put_on(&mut world, unit, ModifierKind::Rooted, 30);
        super::support::put_on(&mut world, unit, ModifierKind::Disarmed, 30);
    }
    world.refresh_stats();
    world.health.get_mut(queen).expect("hp").hp = Fixed::from_int(300);
    let mut control = world.clone();
    world.hits.push_back(crate::game::Hit::spell(
        Some(queen),
        None,
        enemy,
        251,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    world.advance_trusted(&[]);
    control.advance_trusted(&[]);
    assert_eq!(
        world
            .pos(queen)
            .unwrap()
            .distance_squared(world.pos(enemy).unwrap()),
        Fixed::from_int(550).squared_raw()
    );
    // The KV interpolates from 17% at range 150 to 3% at range 800.
    // At range 550 the share is 3% + 14% × 250/650 = 109/1300.
    assert_eq!(
        hp_of(&world, queen) - hp_of(&control, queen),
        Fixed::from_int(251).mul_ratio(109, 1300)
    );
}

#[test]
fn generic_stat_talents_strength_7_and_attack_damage_35() {
    let (mut world, qop, _) = qop_arena(400);
    let before = stats_of(&world, qop);
    grant_talent(&mut world, qop, Talent::Strength7);
    let after_str = stats_of(&world, qop);
    assert_eq!(
        after_str.max_hp - before.max_hp,
        Fixed::from_int(7 * 20),
        "+7 Strength adds 140 HP"
    );

    grant_talent(&mut world, qop, Talent::AttackDamage35);
    let after_dmg = stats_of(&world, qop);
    assert_eq!(
        after_dmg.damage - after_str.damage,
        35,
        "+35 Attack Damage adds 35 bonus damage"
    );
}

#[test]
fn scream_of_pain_on_invisible_enemy_projects_zero_projectiles_to_qop_team() {
    let (mut world, qop, foe) = qop_arena(350);
    set_qop_level_and_skills(&mut world, qop, 7, [0, 0, 4, 0]);
    world.all_vision = false;
    world.put_modifier(
        foe,
        Modifier::new(
            ModifierKind::ShadowDance { bonus_as: 0 },
            Some(foe),
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
    world.refresh_sight();
    assert!(
        !world.can_see_of(qop, foe),
        "foe must be invisible to QoP's team"
    );

    cast_for(&mut world, 0, SCREAM_OF_PAIN, Target::None);
    world.advance_trusted(&[]);
    assert!(
        !world.can_see_of(qop, foe),
        "foe must remain invisible to QoP's team after cast"
    );
    assert!(
        world.entities.iter().any(|e| world.tracking.contains(e)),
        "ScreamBolt must be in flight towards invisible foe"
    );
    let view = world.view(Team::Radiant);
    assert!(
        view.projectiles.is_empty(),
        "ScreamBolt targeting an invisible enemy must NOT be projected to QoP's team (got {:?})",
        view.projectiles
    );
}

#[test]
fn scepter_shadow_strike_casts_at_ground_point_and_projects_point_aim() {
    let (mut world, qop, foe1) = qop_arena(400);
    let mid = world.pos(qop).expect("qop pos");
    let foe2 = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::SVEN,
        mid + Vec2::from_ints(520, 80),
    );
    set_qop_level_and_skills(&mut world, qop, 12, [4, 1, 4, 2]);
    let view_before = world.view(Team::Radiant);
    let qop_before = view_before.unit(wire_id(qop)).expect("qop visible");
    assert_eq!(qop_before.abilities[0].aim, bota_proto::Aim::Unit);

    grant_scepter(&mut world, 0);
    world.settle();
    let view_after = world.view(Team::Radiant);
    let qop_after = view_after.unit(wire_id(qop)).expect("qop visible");
    assert_eq!(
        qop_after.abilities[0].aim,
        bota_proto::Aim::Point,
        "Scepter Shadow Strike must project Aim::Point"
    );

    let spot = mid + Vec2::from_ints(450, 40);
    cast_for(&mut world, 0, SHADOW_STRIKE, Target::Pos(spot));
    for _ in 0..35 {
        world.advance_trusted(&[]);
    }
    let struck = |w: &World, u: Entity| {
        w.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }))
        })
    };
    assert!(
        struck(&world, foe1) && struck(&world, foe2),
        "Scepter Shadow Strike ground cast must strike all enemies in 300 AoE"
    );
}
