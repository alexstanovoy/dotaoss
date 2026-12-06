//! Phantom Assassin (`npc_dota_hero_phantom_assassin`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, Odds, StatDelta};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Modifier, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const DAGGER: u8 = 0;
const STRIKE: u8 = 1;
const BLUR: u8 = 4;
const FAN: u8 = 5;

fn pa_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::PHANTOM_ASSASSIN, enemy_offset)
}

#[test]
fn phantom_assassin_base_stats_immaterial_evasion_break_and_talent() {
    let mut fx = pa_fixture(150);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.max_hp, Fixed::from_int(580));
    assert_eq!(s1.max_mana, Fixed::from_int(255));
    assert_eq!(s1.damage, 57);
    assert_eq!(s1.damage_spread, 2);
    assert_eq!(s1.move_speed, Fixed::from_int(310));
    assert_eq!(s1.attack_time, 1700);
    assert_eq!(s1.attack_range, Fixed::from_int(150));
    assert_eq!(fx.world.carried_level(fx.hero, AbilityId::BLUR), 1);

    // Learn Immaterial L1..L4: 20/30/40/50% evasion.
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0]);
    assert_eq!(stats_of(&fx.world, fx.hero).evasion, Odds::percent(50));

    // L15 +15% Immaterial Evasion talent (slot 3 -> 65%).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    fx.step(1);
    assert_eq!(stats_of(&fx.world, fx.hero).evasion, Odds::percent(65));

    // Break suspends Immaterial evasion.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 20);
    fx.world.refresh_stats();
    assert_eq!(stats_of(&fx.world, fx.hero).evasion, Odds::NEVER);
}

fn assert_dagger_bkb_and_triple_strike(fx: &mut HeroTestFixture, dmg1: i32) {
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        100,
    );
    fx.world.refresh_stats();
    let hp1 = fx.hp(fx.foe);
    let ms_bkb = stats_of(&fx.world, fx.foe).move_speed;
    fx.cast(0, DAGGER, Target::Unit(wire_id(fx.foe)));
    fx.step(12);
    let cd = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(DAGGER)].cooldown;
    // `AbilityCooldown` 6 - 2.5 (special_bonus_unique_phantom_assassin_7): 105 ticks from the cast,
    // which lands 9 ticks (0.3 s cast point) after the order, three of the 12 ticks ago.
    assert_eq!(cd, 105 - 3, "Stifling Dagger CD reduced to 105t");
    fx.step(10);
    assert_eq!(stats_of(&fx.world, fx.foe).move_speed, ms_bkb);
    let dmg2 = (hp1 - fx.hp(fx.foe)).to_int();
    assert!(
        dmg2 > dmg1,
        "L15 +20% dagger damage talent increased hit ({dmg2} > {dmg1})"
    );

    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    let extra1 = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (350, 100));
    let extra2 = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (350, -100));
    super::support::put_on(&mut fx.world, extra1, ModifierKind::Rooted, 300);
    super::support::put_on(&mut fx.world, extra2, ModifierKind::Rooted, 300);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.step(150);
    let foe_hp = fx.hp(fx.foe);
    let e1_hp = fx.hp(extra1);
    let e2_hp = fx.hp(extra2);
    fx.cast(0, DAGGER, Target::Unit(wire_id(fx.foe)));
    fx.step(25);
    assert!(fx.hp(fx.foe) >= foe_hp, "Linken's blocked primary dagger");
    assert!(
        fx.hp(extra1) < e1_hp,
        "Triple Strike secondary dagger 1 landed"
    );
    assert!(
        fx.hp(extra2) < e2_hp,
        "Triple Strike secondary dagger 2 landed"
    );
}

#[test]
fn phantom_assassin_stifling_dagger_slow_instant_attack_evasion_bkb_linkens_and_talents() {
    let mut fx = pa_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0]);
    super::support::put_on(&mut fx.world, fx.hero, ModifierKind::Rooted, 900);
    super::support::put_on(&mut fx.world, fx.foe, ModifierKind::Rooted, 900);
    let hp0 = fx.hp(fx.foe);

    // Cast L4 Stifling Dagger: applies -50% slow (Basic dispellable) and instant attack damage.
    fx.cast(0, DAGGER, Target::Unit(wire_id(fx.foe)));
    fx.step(20);
    assert!(fx.has_effect(fx.foe, EffectId::STIFLING_DAGGER_SLOW));
    let dmg1 = (hp0 - fx.hp(fx.foe)).to_int();
    assert!(
        dmg1 > 80,
        "expected Stifling Dagger physical damage, got {dmg1}"
    );
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::STIFLING_DAGGER_SLOW));

    // L10 -2.5s Stifling Dagger Cooldown (slot 0: 6s -> 3.5s = 105t)
    // and L15 +20% Stifling Dagger Attack Damage (slot 2: 70% -> 90%).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    fx.step(180);

    // Stifling Dagger does NOT force True Strike and misses against 100% evasion.
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::COUNTERSPELL,
                stackable: false,
                delta: StatDelta {
                    evasion_pct: 100,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::UNDISPELLABLE,
            },
            Some(fx.foe),
            None,
            Some(40),
        ),
    );
    fx.world.refresh_stats();
    let hp_evade = fx.hp(fx.foe);
    fx.cast(0, DAGGER, Target::Unit(wire_id(fx.foe)));
    fx.step(20);
    assert!(
        fx.hp(fx.foe) >= hp_evade,
        "Stifling Dagger must miss against 100% evasion without True Strike"
    );
    fx.step(120);

    assert_dagger_bkb_and_triple_strike(&mut fx, dmg1);
}

#[test]
fn phantom_assassin_phantom_strike_charges_ally_no_buff_reflect_no_leak_dead_tick_and_talents() {
    let mut fx = pa_fixture(1050);
    fx.set_level_and_skills(fx.hero, 30, [0, 4, 0, 0]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 400));
    super::support::put_on(&mut fx.world, fx.hero, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut fx.world, fx.foe, ModifierKind::Rooted, 300);
    super::support::put_on(&mut fx.world, ally, ModifierKind::Rooted, 300);

    // L10 +0.5s Phantom Strike Duration (slot 1 -> 3.5s = 105t),
    // L20 +60 Attack Speed (slot 4 -> +210 AS),
    // L20 +200 Cast Range (slot 5 -> 1150u reaches foe at 1050u).
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(5)));
    let base_as = stats_of(&fx.world, fx.hero).attack_speed;

    // P1 #7: Put Lotus Orb Echo Shell on `fx.foe` before Charge 1 -> reflecting Phantom Strike
    // must NOT insert a leaked charge entry for `fx.foe` in `death_prophet.charges`!
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    fx.use_item_on(1, 0, fx.foe);
    fx.step(2);

    // Charge 1: blink to enemy at 1050u (within 1150u talented range).
    fx.cast(0, STRIKE, Target::Unit(wire_id(fx.foe)));
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::PHANTOM_STRIKE));
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|c| c.owner == fx.foe),
        "Lotus reflection of Phantom Strike must not leak a charge slot for reflector"
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        base_as + Fixed::from_int(210)
    );
    // Still active at tick 95 (> 3.0s = 90t) thanks to +0.5s talent.
    fx.step(90);
    assert!(fx.has_effect(fx.hero, EffectId::PHANTOM_STRIKE));
    fx.step(15);
    assert!(!fx.has_effect(fx.hero, EffectId::PHANTOM_STRIKE));

    // Charge 2: blink to allied hero -> P1 #7: must NOT grant `EffectId::PHANTOM_STRIKE` buff!
    fx.cast(0, STRIKE, Target::Unit(wire_id(ally)));
    fx.step(20);
    assert!(fx.pos(fx.hero).within(fx.pos(ally), Fixed::from_int(100)));
    assert!(
        !fx.has_effect(fx.hero, EffectId::PHANTOM_STRIKE),
        "Phantom Strike on an allied unit must not grant the attack speed buff"
    );
    // Both charges spent -> slot is now on charge restore cooldown.
    let strike_slot = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(STRIKE)];
    let strike_def = bota_core::ability_def(strike_slot.id).expect("Phantom Strike def");
    assert!(fx.world.cast_wait(fx.hero, strike_slot, strike_def) > 0);
    assert_eq!(fx.world.project_ability_charges(fx.hero, &strike_slot).0, 0);

    // P1 #8: Kill PA while charges == 0 and verify Phantom Strike charges continue recharging while dead.
    let recharge_before_death = fx
        .world
        .death_prophet
        .charges
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::PHANTOM_STRIKE)
        .unwrap()
        .recharge_left;
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert!(!fx.world.alive(fx.hero));
    fx.step(30);
    let recharge_while_dead = fx
        .world
        .death_prophet
        .charges
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::PHANTOM_STRIKE)
        .unwrap()
        .recharge_left;
    assert!(
        recharge_while_dead < recharge_before_death,
        "Phantom Strike charges must continue recharging while dead ({recharge_while_dead} < {recharge_before_death})"
    );
}

#[test]
fn phantom_assassin_blur_active_true_sight_immunity_and_proximity_fade() {
    let mut fx = pa_fixture(900);
    fx.set_level_and_skills(fx.hero, 12, [4, 4, 0, 0]);
    let base_ms = stats_of(&fx.world, fx.hero).move_speed;

    // Cast Blur (slot 4): invisible, true_sight_immune, bonus MS, disjoints projectiles.
    fx.cast(0, BLUR, Target::None);
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));
    assert!(fx.has_effect(fx.hero, EffectId::BLURRED));
    let st = stats_of(&fx.world, fx.hero);
    assert!(st.hides && st.true_sight_immune);
    assert!(st.move_speed > base_ms);

    // Casting Stifling Dagger does NOT break Blur.
    fx.cast(0, DAGGER, Target::Unit(wire_id(fx.foe)));
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));

    // Moving enemy hero within 600u starts 0.8s (24t) vanish buffer: PA becomes visible
    // (`!hides`) while remaining untargetable (`untargetable`) until the buffer ends.
    let pa_pos = fx.pos(fx.hero);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = pa_pos + Vec2::from_ints(400, 0);
    fx.step(10);
    assert!(fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));
    let buffer_st = stats_of(&fx.world, fx.hero);
    let untargetable = fx.world.is_untargetable(fx.hero);
    assert!(
        !buffer_st.hides && untargetable,
        "during 0.8s vanish buffer PA must be visible yet untargetable (hides={}, untargetable={untargetable})",
        buffer_st.hides
    );
    fx.step(20);
    assert!(!fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));

    // Normal attack also breaks Blur immediately.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(BLUR)].cooldown = 0;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = pa_pos + Vec2::from_ints(900, 0);
    fx.cast(0, BLUR, Target::None);
    fx.step(12);
    assert!(fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));
    fx.world.reveal_from_attack(fx.hero, fx.foe);
    assert!(!fx.has_effect(fx.hero, EffectId::BLUR_ACTIVE));
}

/// Upgrades held by Phantom Assassin when the enemy hero dies: `(scepter, shard)`.
fn blur_kill_cooldowns(scepter: bool, shard: bool) -> (u32, u32) {
    let mut fx = pa_fixture(900);
    fx.set_level_and_skills(fx.hero, 12, [4, 4, 0, 0]);
    if scepter {
        grant_scepter(&mut fx.world, fx.hero);
    }
    if shard {
        grant_shard(&mut fx.world, fx.hero);
    }
    fx.step(1);
    let full = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::STIFLING_DAGGER, 4);
    let left = full - 10;
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(DAGGER)].cooldown = left;
    fx.world.kill_by_hp_removal(fx.hero, fx.foe);
    let after = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(DAGGER)].cooldown;
    (full, after)
}

#[test]
fn phantom_assassin_blur_kill_without_shard_keeps_cooldowns() {
    let (full, after) = blur_kill_cooldowns(false, false);
    assert_eq!(after, full - 10);
}

#[test]
fn phantom_assassin_scepter_blur_does_not_refresh_cooldowns_on_hero_kill() {
    let (full, after) = blur_kill_cooldowns(true, false);
    assert_eq!(
        after,
        full - 10,
        "build 6997 Scepter adds no Blur kill refresh"
    );
}

#[test]
fn phantom_assassin_shard_blur_refunds_sixty_percent_of_max_cooldown_on_hero_kill() {
    let (full, after) = blur_kill_cooldowns(false, true);
    assert_eq!(after, full - 10 - full * 60 / 100);
}

#[test]
fn phantom_assassin_shard_blur_refund_also_applies_with_scepter() {
    let (full, after) = blur_kill_cooldowns(true, true);
    assert_eq!(after, full - 10 - full * 60 / 100);
}

#[test]
fn phantom_assassin_fan_of_knives_is_granted_by_scepter_only() {
    let mut fx = pa_fixture(150);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 3]);
    grant_shard(&mut fx.world, fx.hero);
    fx.step(1);
    assert_eq!(fx.world.carried_level(fx.hero, AbilityId::FAN_OF_KNIVES), 0);
    assert!(!fx.world.cast_fan_of_knives(fx.hero, 0));
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);
    assert_eq!(fx.world.carried_level(fx.hero, AbilityId::FAN_OF_KNIVES), 1);
}

#[test]
fn phantom_assassin_fan_of_knives_degen_dot_and_coup_de_grace_deadly_focus_and_reset() {
    let mut fx = pa_fixture(150);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 3]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7))); // +10% Coup de Grace chance
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);
    assert_eq!(fx.world.carried_level(fx.hero, AbilityId::FAN_OF_KNIVES), 1);
    super::support::put_on(&mut fx.world, fx.hero, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut fx.world, fx.foe, ModifierKind::Disarmed, 300);
    super::support::put_on(&mut fx.world, fx.foe, ModifierKind::Rooted, 300);

    // 7.42a: Fan of Knives pierces Debuff Immunity, deals 30% max HP initial Physical damage and
    // applies 4s Break, with NO heal reduction (`degen`) and NO periodic DoT.
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        100,
    );
    fx.world.refresh_stats();
    let hp0 = fx.hp(fx.foe);
    fx.cast(0, FAN, Target::None);
    // 0.15s cast point (5 ticks) + 150u ring travel at 1000 u/s (5 ticks).
    fx.step(12);
    assert!(fx.has_effect(fx.foe, EffectId::FAN_OF_KNIVES));
    assert!(fx.world.broken(fx.foe));
    assert_eq!(
        stats_of(&fx.world, fx.foe).restoration_bp,
        10_000,
        "7.42a: Fan of Knives must NOT apply heal reduction"
    );
    let hp_after_init = fx.hp(fx.foe);
    assert!(hp_after_init < hp0 - Fixed::from_int(100));
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(400);
    let (healed, _) = fx.world.refill_pools(fx.foe, fx.foe, 200, 0);
    assert_eq!(
        healed, 200,
        "7.42a: 200 HP heal is NOT reduced by Fan of Knives"
    );
    let hp_before_dot = fx.hp(fx.foe);
    fx.step(30);
    assert!(
        fx.hp(fx.foe) >= hp_before_dot,
        "7.42a: Fan of Knives must deal NO periodic DoT after initial burst"
    );

    // P1 #9: Coup de Grace `MARK_OF_DEATH` is undispellable and cannot re-proc on the crit attack
    // that consumes it.
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(5000);
    fx.world.stats.get_mut(fx.foe).unwrap().max_hp = Fixed::from_int(5000);
    let stats = stats_of(&fx.world, fx.hero);
    for _ in 0..50 {
        if !fx.has_effect(fx.hero, EffectId::MARK_OF_DEATH) {
            let _ = fx.world.boost_of_attack(fx.hero, fx.foe, &stats, false);
        }
        if fx.has_effect(fx.hero, EffectId::MARK_OF_DEATH) {
            fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Strong);
            assert!(
                fx.has_effect(fx.hero, EffectId::MARK_OF_DEATH),
                "MARK_OF_DEATH must be undispellable"
            );
            let crit_boost = fx.world.boost_of_attack(fx.hero, fx.foe, &stats, false);
            assert!(crit_boost.critical);
            assert_eq!(crit_boost.crit_pct, 450);
            assert!(
                !fx.has_effect(fx.hero, EffectId::MARK_OF_DEATH),
                "Attack consuming MARK_OF_DEATH must never re-proc MARK_OF_DEATH on the same swing"
            );
        }
    }

    // ResetHero cleans up charge state and modifiers.
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut events);
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|c| c.owner == fx.hero)
    );
}
