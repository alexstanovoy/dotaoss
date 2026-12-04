//! End-to-end tests for Hero #7: Necrophos (`npc_dota_hero_necrolyte`) at Dota 7.42.

use bota_core::{ModifierKind, NeutralKind, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, EffectId, EventKind, Fixed, HeroId, ItemId, Order, SlotId, Target,
    Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, grant_talent,
    hits_on, hp_of, set_level_and_skills, stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};

/// Fixed-point percent arithmetic lands within a few raw units of the exact value.
#[track_caller]
fn assert_near(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual.raw - expected.raw).abs() <= 64,
        "{what}: {} vs expected {} (raw)",
        actual.raw,
        expected.raw
    );
}

fn set_necro_skills(world: &mut World, hero: Entity, hero_level: u8, qwer: [u8; 4]) {
    set_level_and_skills(
        world,
        hero,
        hero_level,
        [qwer[0], qwer[1], qwer[2], 0, qwer[3]],
    );
}

#[test]
fn necrophos_shard_unlocks_death_seeker() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 400);
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[3].level,
        0
    );
    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[3].level,
        1
    );
}

#[test]
fn death_pulse_damages_enemies_heals_self_and_allies_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 300);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (-250, 0));
    set_necro_skills(&mut f.world, f.hero, 15, [4, 0, 0, 0]);

    // Hurt Necrophos and ally so heal is observable.
    f.world.health.get_mut(f.hero).expect("hp").hp -= Fixed::from_int(300);
    f.world.health.get_mut(ally).expect("hp").hp -= Fixed::from_int(300);
    let (hero_idle, ally_idle) = (hp_of(&f.world, f.hero), hp_of(&f.world, ally));
    f.step(1);
    let hero_regen = hp_of(&f.world, f.hero) - hero_idle;
    let ally_regen = hp_of(&f.world, ally) - ally_idle;
    let self_before = hp_of(&f.world, f.hero);
    let ally_before = hp_of(&f.world, ally);
    let foe_before = hp_of(&f.world, f.foe);

    // Debuff-immune ally should still be healed (SPELL_IMMUNITY_ALLIES_YES_ENEMIES_NO).
    f.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::SpellImmunity, Some(ally), None, Some(120)),
    );
    f.world.refresh_stats();

    f.cast(0, 0, Target::None);
    // Self-heal is immediate (130 HP at L4), next to the cast tick's regeneration.
    assert_near(
        hp_of(&f.world, f.hero) - self_before,
        Fixed::from_int(130) + hero_regen,
        "self heal immediate",
    );

    // Step enough ticks for 400 u/s projectiles to cover 300 units (~25 ticks).
    let pulse = f.step_hits_of(
        30,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::DEATH_PULSE),
    );
    assert_near(
        hp_of(&f.world, ally) - ally_before,
        Fixed::from_int(130) + ally_regen.mul_ratio(31, 1),
        "ally healed even while debuff immune (130 plus 31 ticks of regeneration)",
    );
    // L4 `AbilityDamage` 280 Magical; a level-one Pudge resists 27% (25% base, 0.125% for each
    // of his 16 intelligence).
    assert_eq!(
        pulse,
        [204],
        "enemy took Magical Death Pulse damage (hp was {foe_before:?})"
    );

    // Check L25 -2.5s CD talent (5.0s -> 2.5s = 75 ticks) and L15 +60 heal talent (130 -> 190).
    grant_talent(&mut f.world, f.hero, Talent::DeathPulseCooldown);
    grant_talent(&mut f.world, f.hero, Talent::DeathPulseHeal);
    let cd = f.world.ability_cooldown(f.hero, AbilityId::DEATH_PULSE, 4);
    assert_eq!(cd, 75, "L25 talent reduces L4 Death Pulse CD to 2.5s");

    f.world.abilities.get_mut(f.hero).expect("book").slots[0].cooldown = 0;
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    let before_talented = hp_of(&f.world, f.hero);
    f.cast(0, 0, Target::None);
    assert_near(
        hp_of(&f.world, f.hero) - before_talented,
        Fixed::from_int(190) + hero_regen,
        "L15 talent adds +60 Death Pulse heal",
    );
}

#[test]
fn ghost_shroud_ethereal_restoration_amp_slow_aura_dispel_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 400);
    set_necro_skills(&mut f.world, f.hero, 15, [4, 4, 0, 0]);
    let base_mr = stats_of(&f.world, f.hero).magic_resist_bp;
    let base_hp_regen = stats_of(&f.world, f.hero).hp_regen;
    let base_mp_regen = stats_of(&f.world, f.hero).mana_regen;
    let foe_base_ms = stats_of(&f.world, f.foe).move_speed;
    // Intelligence 23 + 2.7 * 14 at level 15: 25% + 0.125% each is 32.6%.
    assert!(
        (base_mr - 3260).abs() <= 1,
        "base magic resistance {base_mr} bp"
    );

    f.cast(0, 1, Target::None);
    f.step(2);

    let st = stats_of(&f.world, f.hero);
    assert!(st.ethereal, "Ghost Shroud turns Necrophos ethereal");
    // bonus_damage -20 multiplies the damage taken by 1.2: 1 - 0.674 * 1.2 = 19.12%.
    assert!(
        (st.magic_resist_bp - 1912).abs() <= 2,
        "Ghost Shroud reduces Necrophos magic resistance by -20%: {} bp",
        st.magic_resist_bp
    );
    assert_near(
        st.hp_regen,
        base_hp_regen.scale_pct(175),
        "L4 Ghost Shroud amplifies HP regen by +75%",
    );
    assert!(
        st.mana_regen > base_mp_regen + base_mp_regen / Fixed::from_int(2),
        "L4 Ghost Shroud amplifies Mana regen by +75%"
    );
    // L4 movement_speed 25% slow within the slow_aoe.
    assert_near(
        stats_of(&f.world, f.foe).move_speed,
        foe_base_ms.scale_pct(75),
        "Ghost Shroud slows nearby enemy by 25%",
    );

    // Self-heal via Death Pulse during Ghost Shroud is amplified by +75% (130 * 1.75 = 227).
    // Kept weak: 227.5 is fractional (held for W0).
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    let before = hp_of(&f.world, f.hero);
    f.cast(0, 0, Target::None);
    assert!(
        hp_of(&f.world, f.hero) >= before + Fixed::from_int(220),
        "Ghost Shroud amplifies incoming Death Pulse self-heal"
    );

    // Basic dispel removes Ghost Shroud.
    f.world.dispel(
        f.hero,
        crate::game::Dispel::Buffs,
        crate::game::DispelPower::Basic,
    );
    f.world.refresh_stats();
    assert!(
        !stats_of(&f.world, f.hero).ethereal,
        "Basic dispel removes Ghost Shroud"
    );

    // L10 -2.5s CD talent (16s -> 13.5s = 405 ticks) & L15 +15% slow talent (25% -> 40%).
    grant_talent(&mut f.world, f.hero, Talent::GhostShroudCooldown);
    grant_talent(&mut f.world, f.hero, Talent::GhostShroudSlow);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::GHOST_SHROUD, 4),
        405
    );
    f.world.abilities.get_mut(f.hero).expect("book").slots[1].cooldown = 0;
    f.cast(0, 1, Target::None);
    f.step(2);
    assert_near(
        stats_of(&f.world, f.foe).move_speed,
        foe_base_ms.scale_pct(60),
        "L15 talent increases Ghost Shroud slow to 40%",
    );
}

#[test]
fn heartstopper_aura_decays_hp_removal_pierces_bkb_ignores_ancients_breakable_and_scepter() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 600);
    set_necro_skills(&mut f.world, f.hero, 20, [0, 0, 4, 0]);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::BLINK_DAGGER);
    // Give foe enough max HP so 2.4%/s Magical decay still exceeds natural HP regen under
    // 7.33+ Debuff Immunity's +60% Magic Resistance.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::VITALITY_BOOSTER);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::VITALITY_BOOSTER);
    f.world.refresh_stats();
    f.world.health.get_mut(f.foe).expect("hp").hp = f.max_hp(f.foe);
    // Disarm both heroes so auto-attacks cannot interfere with Blink Dagger cooldown or HP loss.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(300)),
    );

    // Debuff-immune enemy still takes Heartstopper Aura decay.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(40)),
    );
    f.world.refresh_stats();
    let foe_before = hp_of(&f.world, f.foe);

    // Spawn an ancient neutral creep within 300 units: must NOT be affected.
    let ancient = f.world.spawn_neutral(
        NeutralKind::BlackDragon,
        f.mid + Vec2::from_ints(0, 300),
        0,
        0,
    );
    f.world.refresh_stats();
    let ancient_before = hp_of(&f.world, ancient);

    f.step(35);
    assert!(
        hp_of(&f.world, f.foe) < foe_before,
        "Heartstopper Aura decays debuff-immune enemy"
    );
    assert_eq!(
        hp_of(&f.world, ancient),
        ancient_before,
        "Heartstopper Aura does not affect ancient creeps"
    );
    let blink_cd = f
        .world
        .inventory
        .get(f.foe)
        .expect("bag")
        .slots
        .iter()
        .flatten()
        .find(|s| s.id == ItemId::BLINK_DAGGER)
        .expect("blink")
        .cooldown;
    assert_eq!(
        blink_cd, 0,
        "Heartstopper HP-removal must not disable Blink Dagger"
    );

    // L20 left talent adds 20% heal/regen reduction on enemies in aura.
    let base_restoration = stats_of(&f.world, f.foe).restoration_bp;
    grant_talent(&mut f.world, f.hero, Talent::HeartstopperHealReduction);
    f.step(2);
    assert_eq!(
        stats_of(&f.world, f.foe).restoration_bp,
        base_restoration - 2000,
        "L20 talent: heal_reduction_pct 20"
    );

    // Break disables Heartstopper Aura decay and heal reduction.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let hp_while_broken = hp_of(&f.world, f.foe);
    f.step(20);
    assert!(
        hp_of(&f.world, f.foe) >= hp_while_broken,
        "Break disables Heartstopper Aura decay"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).restoration_bp,
        base_restoration,
        "Break disables Heartstopper Aura heal reduction"
    );

    // Scepter adds 45% of Necrophos's HP regen as bonus Heartstopper DPS.
    f.step(45); // Break expires.
    let hp_no_scepter = hp_of(&f.world, f.foe);
    f.step(30);
    let loss_no_scepter = hp_no_scepter - hp_of(&f.world, f.foe);

    grant_scepter(&mut f.world, f.hero);
    // Give Necrophos big HP regen via Heart of Tarrasque.
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::HEART);
    f.world.health.get_mut(f.foe).expect("hp").hp = f.max_hp(f.foe);
    let hp_with_scepter = hp_of(&f.world, f.foe);
    f.step(30);
    let loss_with_scepter = hp_with_scepter - hp_of(&f.world, f.foe);
    assert!(
        loss_with_scepter > loss_no_scepter,
        "Scepter increases Heartstopper DPS from Necrophos HP regen: {loss_with_scepter:?} vs {loss_no_scepter:?}"
    );
}

#[test]
fn reapers_scythe_stuns_executes_credits_kill_and_grants_permanent_regen() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 400);
    set_necro_skills(&mut f.world, f.hero, 25, [0, 0, 0, 3]);

    // Linken's / Spell Block blocks Reaper's Scythe on cast.
    give_spell_block(&mut f.world, f.foe);
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(16);
    assert!(
        !f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::ReapersScythe { .. }
        )),
        "Spell Block absorbs Reaper's Scythe"
    );

    // Now test real cast on injured enemy (below 40% HP so L3 0.9x missing HP + L25 +0.3x executes).
    f.world.abilities.get_mut(f.hero).expect("book").slots[4].cooldown = 0;
    grant_talent(&mut f.world, f.hero, Talent::ReapersScytheDamage);
    let max_hp = f.max_hp(f.foe);
    f.world.health.get_mut(f.foe).expect("hp").hp = max_hp / Fixed::from_int(3);
    let base_hp_regen = stats_of(&f.world, f.hero).hp_regen;
    let base_mp_regen = stats_of(&f.world, f.hero).mana_regen;

    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(16); // 0.45s cast point -> applied.
    assert!(f.world.held(f.foe), "Reaper's Scythe stuns target");
    let scythe_total = f
        .world
        .modifiers
        .get(f.foe)
        .expect("mods")
        .active()
        .find_map(|m| matches!(m.kind, ModifierKind::ReapersScythe { .. }).then_some(m.ticks_total))
        .flatten();
    assert_eq!(
        scythe_total,
        Some(47),
        "Reaper's Scythe debuff lasts 47 ticks (45 stun + 2 post-damage kill-credit window)"
    );

    // Step past 1.5s (45 ticks) -> execute kills foe, credits Necrophos, grants +3 permanent HP/MP regen.
    f.step(50);
    assert!(!f.world.alive(f.foe), "Reaper's Scythe executes low-HP foe");
    assert_eq!(f.world.seats[0].kills, 1, "Necrophos credited with kill");
    let count = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .count_of(ModifierKind::reapers_scythe_kills);
    assert_eq!(
        count, 3,
        "L3 Reaper's Scythe kill grants +3 permanent regen"
    );
    // The hero kill's Sadist stacks lapse after 8 s; hp_per_kill and mana_per_kill 3 stay.
    f.step(300);
    assert_near(
        stats_of(&f.world, f.hero).hp_regen - base_hp_regen,
        Fixed::from_ratio(3, rules::TICKS_PER_SECOND as i32),
        "+3 permanent HP regen per second",
    );
    assert_near(
        stats_of(&f.world, f.hero).mana_regen - base_mp_regen,
        Fixed::from_ratio(3, rules::TICKS_PER_SECOND as i32),
        "+3 permanent mana regen per second",
    );
}

#[test]
fn reapers_scythe_credits_necrophos_when_ally_finishes_target() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 400);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    set_necro_skills(&mut f.world, f.hero, 18, [0, 0, 0, 2]);

    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(16);
    assert!(f.has_modifier(f.foe, |m| matches!(
        m.kind,
        ModifierKind::ReapersScythe { .. }
    )));

    // Ally finishes the target while Reaper's Scythe is active.
    f.world.kill_by_hp_removal(ally, f.foe);
    assert_eq!(
        f.world.seats[0].kills, 1,
        "Necrophos gets kill credit when ally kills Scythed target"
    );
    assert_eq!(f.world.seats[2].kills, 0, "Ally does not steal Scythe kill");
    let count = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .count_of(ModifierKind::reapers_scythe_kills);
    assert_eq!(count, 2, "L2 Scythe kill grants +2 permanent regen");
}

#[test]
fn sadist_innate_grants_stacking_regen_on_kills_4x_on_hero_breakable_and_l10_duration() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 400);
    set_necro_skills(&mut f.world, f.hero, 10, [0, 0, 0, 0]);
    let base_hp_regen = stats_of(&f.world, f.hero).hp_regen;
    let base_mp_regen = stats_of(&f.world, f.hero).mana_regen;

    // Kill a neutral creep -> 1 Sadist stack (5.3 HP/s & MP/s at L10).
    let creep = f
        .world
        .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(150, 0), 0, 0);
    f.world.refresh_stats();
    f.world.kill_by_hp_removal(f.hero, creep);
    f.world.refresh_stats();
    // regen 3.3 + 0.2 * 10 = 5.3 per second a stack, for both pools.
    assert_near(
        stats_of(&f.world, f.hero).hp_regen - base_hp_regen,
        Fixed::from_ratio(53, 300),
        "one Sadist stack: 5.3 HP regen per second",
    );
    assert_near(
        stats_of(&f.world, f.hero).mana_regen - base_mp_regen,
        Fixed::from_ratio(53, 300),
        "one Sadist stack: 5.3 mana regen per second",
    );

    // Kill enemy hero -> 4x Sadist stacks!
    f.world.kill_by_hp_removal(f.hero, f.foe);
    f.world.refresh_stats();
    let total_stacks: u32 = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter_map(|m| match m.kind {
            ModifierKind::SadistStack { stacks, .. } => Some(u32::from(stacks)),
            _ => None,
        })
        .sum();
    assert_eq!(total_stacks, 5, "1 creep stack + 4 hero stacks = 5");
    assert_near(
        stats_of(&f.world, f.hero).hp_regen - base_hp_regen,
        Fixed::from_ratio(53 * 5, 300),
        "five Sadist stacks: 26.5 HP regen per second",
    );

    // Break prevents gaining new stacks, but existing stacks remain.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let creep2 = f
        .world
        .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(150, 50), 0, 0);
    f.world.refresh_stats();
    f.world.kill_by_hp_removal(f.hero, creep2);
    let stacks_while_broken: u32 = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter_map(|m| match m.kind {
            ModifierKind::SadistStack { stacks, .. } => Some(u32::from(stacks)),
            _ => None,
        })
        .sum();
    assert_eq!(
        stacks_while_broken, 5,
        "Break prevents gaining new Sadist stacks while keeping existing ones"
    );

    // L10 left talent increases Sadist stack duration from 8s (240) to 10s (300).
    grant_talent(&mut f.world, f.hero, Talent::SadistDuration);
    f.step(65); // Break expires.
    let creep3 =
        f.world
            .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(150, -50), 0, 0);
    f.world.refresh_stats();
    f.world.kill_by_hp_removal(f.hero, creep3);
    let newest_dur = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter_map(|m| matches!(m.kind, ModifierKind::SadistStack { .. }).then_some(m.ticks_total))
        .flatten()
        .max()
        .expect("sadist stack");
    assert_eq!(newest_dur, 300, "L10 talent extends Sadist duration to 10s");
}

#[test]
fn death_seeker_shard_travels_ethereals_target_emits_death_pulse_and_root_disables() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 500);
    set_necro_skills(&mut f.world, f.hero, 12, [4, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);

    // Root disables Death Seeker (rejected by validate_order with Disabled).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, Some(f.foe), None, Some(30)),
    );
    f.world.refresh_stats();
    let rooted_err = f.world.validate_order(
        SlotId(0),
        None,
        &Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    assert_eq!(
        rooted_err,
        Err(bota_proto::RejectReason::Disabled),
        "Root disables Death Seeker"
    );

    // Step past root, then cast Death Seeker at enemy.
    f.step(35);
    let foe_before = hp_of(&f.world, f.foe);
    let foe_base_mr = stats_of(&f.world, f.foe).magic_resist_bp;
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(10); // 0.2s cast point -> in flight.
    assert!(
        f.world.is_death_seeker_hidden(f.hero),
        "Necrophos is hidden/invulnerable during Death Seeker flight"
    );

    // 500 units at 700 u/s (~22 ticks) + Death Pulse travel.
    f.step(30);
    assert!(
        !f.world.is_death_seeker_hidden(f.hero),
        "Necrophos released on arrival"
    );
    assert!(
        stats_of(&f.world, f.foe).ethereal,
        "Death Seeker turns target ethereal"
    );
    // Pudge L1 resists 27%; magic_resistance_reduction 25 multiplies damage taken by 1.25:
    // 1 - 0.73 * 1.25 = 8.75%.
    assert_eq!(foe_base_mr, 2700);
    assert!(
        (stats_of(&f.world, f.foe).magic_resist_bp - 875).abs() <= 1,
        "Death Seeker reduces target magic resistance by -25%"
    );
    assert!(
        hp_of(&f.world, f.foe) < foe_before,
        "Death Seeker emits Death Pulse on arrival"
    );
}

#[test]
fn spell_aoe_50_talent_widens_death_pulse_ghost_shroud_and_heartstopper() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 530);
    set_necro_skills(&mut f.world, f.hero, 20, [4, 4, 4, 0]);
    // 530 units is outside base Death Pulse radius (500), inside widened (550).
    let foe_before = hp_of(&f.world, f.foe);
    f.cast(0, 0, Target::None);
    f.step(45);
    // Heartstopper (700 radius) ticks, so check directly via widened_of:
    assert_eq!(f.world.aoe_bonus_of(f.hero), 0);
    grant_talent(&mut f.world, f.hero, Talent::SpellAoe50);
    assert_eq!(f.world.aoe_bonus_of(f.hero), 50);
    assert_eq!(
        f.world.widened_of(f.hero, rules::DEATH_PULSE_RADIUS),
        rules::units(550)
    );
    assert_eq!(
        f.world.widened_of(f.hero, rules::GHOST_SHROUD_SLOW_RADIUS),
        rules::units(750)
    );
    assert_eq!(
        f.world.widened_of(f.hero, rules::HEARTSTOPPER_RADIUS),
        rules::units(750)
    );
    let _ = foe_before;
}

#[test]
fn death_pulse_respects_fog_privacy() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 3000);
    f.world.all_vision = false;
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    set_necro_skills(&mut f.world, f.hero, 7, [4, 0, 0, 0]);
    f.world.refresh_sight();

    f.cast(0, 0, Target::None);
    f.step(20);
    let dire_sees_landed = f.world.events.iter().any(|ev| {
        if let crate::game::Event::Fact {
            kind: EventKind::Landed { .. },
            visible_to,
            ..
        } = ev
        {
            matches!(
                visible_to,
                crate::game::EventVisibility::Everyone
                    | crate::game::EventVisibility::OneTeam(Team::Dire)
            )
        } else {
            false
        }
    });
    assert!(
        !dire_sees_landed,
        "Dire must not receive Death Pulse Landed events for unseen Radiant units"
    );
    let _ = ally;
    let _ = EffectId::NECROPHOS_GHOST_SHROUD;
}

#[test]
fn death_seeker_speed_is_1100_and_blocked_by_linkens_and_reflected_by_lotus() {
    assert_eq!(
        rules::DEATH_SEEKER_SPEED,
        1100,
        "Death Seeker speed is +175% bonus (2.75x) over 400 u/s Death Pulse = 1100 u/s"
    );
    assert_eq!(
        bota_core::ability_def(AbilityId::DEATH_SEEKER)
            .expect("def")
            .block,
        bota_core::BlockTiming::Impact
    );

    // 1. Linken's Sphere blocks Death Seeker on impact: Necrophos still lands, but
    //    foe is NOT turned ethereal and takes no Death Pulse damage.
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 500);
    set_necro_skills(&mut f.world, f.hero, 12, [4, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);
    give_spell_block(&mut f.world, f.foe);

    let events = f.cast_events((0, 3, Target::Unit(wire_id(f.foe))), 25);
    assert!(
        !f.world.is_death_seeker_hidden(f.hero),
        "Necrophos must still be released when Linken's blocks Death Seeker"
    );
    assert!(
        !stats_of(&f.world, f.foe).ethereal,
        "Linken's Sphere must block Death Seeker ethereal debuff"
    );
    assert_eq!(
        hits_on(&events, f.foe).collect::<Vec<_>>(),
        Vec::<i32>::new(),
        "Linken's Sphere must prevent Death Seeker impact Death Pulse"
    );

    // 2. Dota 7.42a (`B45`): Lotus Orb Echo Shell does NOT reflect Death Seeker onto Necrophos.
    let mut f2 = HeroTestFixture::new(HeroId::NECROPHOS, 450);
    set_necro_skills(&mut f2.world, f2.hero, 12, [4, 0, 0, 0]);
    grant_shard(&mut f2.world, f2.hero);
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f2.foe), None, Some(180)),
    );
    f2.world.refresh_stats();

    f2.cast(0, 3, Target::Unit(wire_id(f2.foe)));
    f2.step(25);
    assert!(
        !stats_of(&f2.world, f2.hero).ethereal,
        "Lotus Orb Echo Shell must NOT reflect Death Seeker back onto Necrophos (Dota 7.42a)"
    );
    assert!(
        stats_of(&f2.world, f2.foe).ethereal,
        "Death Seeker must still apply ethereal to the original target"
    );
}

#[test]
fn reapers_scythe_credits_necrophos_and_grants_regen_on_linked_clone_death() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 4000);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    let meepo = f.spawn_seated(3, Team::Dire, HeroId::MEEPO, (400, 0));
    f.set_level_and_skills(meepo, 4, [0, 0, 0, 0, 1, 1, 1]);
    set_necro_skills(&mut f.world, f.hero, 18, [0, 0, 0, 2]);
    f.step(1);
    let clone = f.world.linked_members(meepo).next().expect("Meepo clone");
    let regen = stats_of(&f.world, f.hero).hp_regen;
    f.cast(0, 4, Target::Unit(wire_id(clone)));
    f.step(16);
    assert!(f.has_modifier(clone, |held| matches!(
        held.kind,
        ModifierKind::ReapersScythe { .. }
    )));

    f.world.kill_by_hp_removal(ally, clone);
    assert!(!f.world.alive(meepo));
    assert_eq!(f.world.seats[0].kills, 1);
    assert_eq!(
        f.world.seat(SlotId(2)).unwrap().kills,
        0,
        "Scythe takes credit from the ally"
    );
    assert_eq!(
        f.world
            .modifiers
            .get(f.hero)
            .unwrap()
            .count_of(ModifierKind::reapers_scythe_kills),
        2,
        "rank-two Scythe grants two permanent regen stacks"
    );
    f.step(300);
    assert_eq!(
        stats_of(&f.world, f.hero).hp_regen - regen,
        Fixed::from_ratio(2, rules::TICKS_PER_SECOND as i32)
    );
}

/// Eldwurm's Edda lifts Heartstopper Aura to a fifth rank: its decay is half a step past rank
/// four's `2.3%` per second (`2.55%`), not rank four's again.
#[test]
fn heartstopper_aura_decays_at_eldwurms_edda_fifth_rank() {
    let mut f = HeroTestFixture::new(HeroId::NECROPHOS, 300);
    set_necro_skills(&mut f.world, f.hero, 10, [0, 0, 4, 0]);
    super::hero_harness::consume_edda(&mut f.world, f.hero, AbilityId::HEARTSTOPPER_AURA);
    f.step(2);
    let decay = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|held| {
            held.active().find_map(|h| match h.kind {
                ModifierKind::HeartstopperAura {
                    decay_milli_pct, ..
                } => Some(decay_milli_pct),
                _ => None,
            })
        })
        .expect("the aura reaches the foe");
    assert_eq!(decay, 2550);
}
