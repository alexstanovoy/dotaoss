//! Axe (`npc_dota_hero_axe`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Talent, facing_towards, rules};
use bota_proto::{
    Angle, EffectId, Fixed, HeroId, ItemId, Order, RejectReason, SlotId, Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, Modifier, UnitOrder, wire_id};

use super::hero_harness::{
    HeroTestFixture, attack_hit_events, damage_on, give_item, grant_scepter, grant_shard,
    grant_talent, hits_on, push_attack_hit, spawn_creep, stats_of,
};

const CALL: u8 = 0;
const HUNGER: u8 = 1;
const CULL: u8 = 3;

fn axe_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::AXE, enemy_offset)
}

#[test]
fn axe_base_stats_one_man_army_solo_linger_illusions_break_and_armor_feed() {
    let mut fx = axe_fixture(1200);
    // Level 1 solo: STR 25, AGI 18 -> ~3.0 armor -> One Man Army = 50% of armor (~+1.5 STR).
    let s1 = stats_of(&fx.world, fx.hero);
    let expected_armor = bota_core::agility_armor(s1.attributes);
    let expected_str = Fixed::from_int(25) + bota_core::one_man_army_strength(expected_armor);
    assert_eq!(s1.armor, expected_armor);
    assert_eq!(s1.attributes.strength, expected_str);

    // Ally illusion within 700 does NOT cancel One Man Army.
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::Illusion, Some(ally), None, None),
    );
    fx.step(100);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength,
        expected_str,
        "allied illusion must not cancel One Man Army"
    );

    // Real allied hero within 700: lingers for 3.0s (90 ticks), then drops off.
    if let Some(mods) = fx.world.modifiers.get_mut(ally) {
        mods.0.retain(|m| m.kind != ModifierKind::Illusion);
    }
    fx.step(45);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength,
        Fixed::from_int(25) + (expected_str - Fixed::from_int(25)) * Fixed::from_ratio(1, 2),
        "half the bonus remains at 1.5s"
    );
    fx.step(46);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength,
        Fixed::from_int(25),
        "dropped after 3.0s linger"
    );

    // Ally leaves 700 range -> refreshes immediately.
    if let Some(t) = fx.world.transform.get_mut(ally) {
        t.pos = fx.mid + Vec2::from_ints(900, 0);
    }
    fx.step(1);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength,
        expected_str,
        "refreshed immediately when ally left 700"
    );

    // Berserker's Call bonus armor (+15 at L4) feeds into One Man Army (+7.5 STR),
    // which also increases HP regen by +0.1 HP/s per bonus STR.
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0]);
    let base_l7 = stats_of(&fx.world, fx.hero);
    fx.cast(0, CALL, Target::None);
    fx.step(11);
    let called = stats_of(&fx.world, fx.hero);
    assert_eq!(called.armor, base_l7.armor + Fixed::from_int(15));
    assert_eq!(
        called.attributes.strength,
        base_l7.attributes.strength + Fixed::from_ratio(15, 2)
    );
    let expected_regen_delta = rules::HP_REGEN_PER_STRENGTH * called.attributes.strength
        - rules::HP_REGEN_PER_STRENGTH * base_l7.attributes.strength;
    assert_eq!(
        called.hp_regen - base_l7.hp_regen,
        expected_regen_delta,
        "One Man Army bonus STR must grant +0.1 HP/s regen per STR"
    );

    // Break disables One Man Army.
    super::support::put_on(&mut fx.world, fx.hero, ModifierKind::Broken, 60);
    fx.world.refresh_stats();
    let broken = stats_of(&fx.world, fx.hero);
    assert_eq!(
        broken.attributes.strength,
        called.attributes.strength - bota_core::one_man_army_strength(called.armor)
    );

    // L20R +15 STR talent adds +15 STR cleanly.
    let before_talent = stats_of(&fx.world, fx.hero).attributes.strength;
    grant_talent(&mut fx.world, fx.hero, Talent::Strength15);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength,
        before_talent + Fixed::from_int(15)
    );
}

#[test]
fn berserkers_call_taunt_blocks_orders_pierces_immunity_ends_on_death_and_shard() {
    let mut fx = axe_fixture(250);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 0, 0]);
    fx.set_level_and_skills(fx.foe, 7, [4, 0, 0, 0]);
    // Give foe Spell Immunity: Berserker's Call must pierce it.
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        300,
    );
    fx.world.refresh_stats();

    // L15L +10 Call armor -> +15 + 10 = +25 armor.
    grant_talent(&mut fx.world, fx.hero, Talent::BerserkersCallArmor);
    let armor_before = stats_of(&fx.world, fx.hero).armor;
    // Shard without Battle Hunger learned must NOT apply Battle Hunger.
    grant_shard(&mut fx.world, fx.hero);

    fx.cast(0, CALL, Target::None);
    fx.step(11);

    assert!(
        fx.world.taunted(fx.foe),
        "foe taunted through debuff immunity"
    );
    assert_eq!(fx.world.taunted_by(fx.foe), Some(fx.hero));
    assert_eq!(
        stats_of(&fx.world, fx.hero).armor,
        armor_before + Fixed::from_int(25)
    );
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::BattleHunger { .. }
        )),
        "Shard must not apply Battle Hunger when unlearned"
    );

    // Manual orders and casts are rejected while taunted.
    let move_err = fx.world.validate_order(
        SlotId(1),
        None,
        &Order::Move {
            target: Target::Pos(fx.mid + Vec2::from_ints(1500, 0)),
        },
    );
    assert_eq!(move_err, Err(RejectReason::Disabled));
    let cast_err = fx.world.validate_order(
        SlotId(1),
        None,
        &Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: Target::Pos(fx.mid),
        },
    );
    assert_eq!(cast_err, Err(RejectReason::Disabled));

    // Taunted foe walks toward Axe and attacks Axe.
    let axe_hp_before = fx.hp(fx.hero);
    fx.step(40);
    assert!(
        fx.hp(fx.hero) < axe_hp_before,
        "taunted enemy was forced to walk in and attack Axe"
    );

    // Taunt ends immediately if Axe dies.
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    fx.step(1);
    assert!(!fx.world.taunted(fx.foe), "taunt ends when Axe dies");
}

#[test]
fn berserkers_call_radius_talent_aoe_bonus_and_shard_battle_hunger() {
    let mut fx = axe_fixture(360);
    fx.set_level_and_skills(fx.hero, 25, [4, 2, 0, 0]);
    grant_shard(&mut fx.world, fx.hero);

    // At 360 distance (> 315 base), base Call misses (hold foe still so it doesn't walk in).
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    fx.cast(0, CALL, Target::None);
    fx.step(11);
    assert!(!fx.world.taunted(fx.foe), "360 is outside base 315 radius");

    // Reset CD, learn L25R +70 radius (385) -> hits 360 and applies Shard Battle Hunger L2!
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[0].cooldown = 0;
    }
    grant_talent(&mut fx.world, fx.hero, Talent::BerserkersCallRadius);
    fx.cast(0, CALL, Target::None);
    fx.step(11);
    assert!(fx.world.taunted(fx.foe), "L25 +70 radius hits at 360");
    assert!(
        fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::BattleHunger {
                tick_damage: 8,
                slow_pct: 19,
                ..
            }
        )),
        "Shard applied L2 Battle Hunger to taunted enemy"
    );
}

#[test]
fn battle_hunger_tick_timing_pure_dps_facing_slow_kill_removal_dispel_l10_and_shard() {
    let mut fx = axe_fixture(500);
    fx.set_level_and_skills(fx.hero, 15, [0, 1, 0, 0]);
    // Disable regen on foe for exact Pure damage accounting.
    if let Some(h) = fx.world.health.get_mut(fx.foe) {
        h.hp = Fixed::from_int(500);
    }

    // Face foe TOWARD Axe: no slow!
    let toward = facing_towards(
        fx.world.pos(fx.foe).unwrap(),
        fx.world.pos(fx.hero).unwrap(),
    );
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.facing = toward;
    }
    let ms_normal = stats_of(&fx.world, fx.foe).move_speed;

    fx.cast(0, HUNGER, Target::Unit(wire_id(fx.foe)));
    // Cast point 0.3s = 9 ticks -> applied on tick 10.
    fx.step(10);
    assert!(fx.has_modifier(fx.foe, |m| matches!(
        m.kind,
        ModifierKind::BattleHunger { .. }
    )));
    assert_eq!(
        stats_of(&fx.world, fx.foe).move_speed,
        ms_normal,
        "no slow while facing toward Axe"
    );

    // Turn foe AWAY from Axe (180°): 16% slow applies!
    if let Some(t) = fx.world.transform.get_mut(fx.foe) {
        t.facing = Angle {
            brads: toward.brads.wrapping_add(32_768),
        };
    }
    fx.step(1);
    let ms_slowed = stats_of(&fx.world, fx.foe).move_speed;
    assert!(
        ms_slowed < ms_normal,
        "16% slow must apply when facing away from Axe"
    );

    // Verify +0.5s (15 ticks) first Pure tick = 6 damage (L1 12 DPS / 2).
    // Hold both heroes so auto-attacks don't interfere; check right before and at tick +15.
    fx.world.set_order(fx.hero, UnitOrder::Hold);
    fx.world.set_order(fx.foe, UnitOrder::Hold);
    let since = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .find_map(|m| match m.kind {
            ModifierKind::BattleHunger { since, .. } => Some(since),
            _ => None,
        })
        .expect("Battle Hunger active");
    let remaining_until_first = (since + rules::BATTLE_HUNGER_INTERVAL_TICKS)
        .saturating_sub(fx.world.tick)
        .saturating_sub(1);
    let hp_before_tick = fx.hp(fx.foe);
    fx.step(remaining_until_first);
    assert!(
        fx.hp(fx.foe) >= hp_before_tick,
        "no tick before +0.5s elapsed"
    );
    fx.step(1);
    assert!(
        fx.hp(fx.foe) < hp_before_tick,
        "first Pure tick fires at exact +0.5s"
    );

    // L10L +8% MS per active affected unit.
    let axe_ms_base = stats_of(&fx.world, fx.hero).move_speed;
    grant_talent(&mut fx.world, fx.hero, Talent::BattleHungerMoveSpeed);
    fx.step(1);
    assert!(
        stats_of(&fx.world, fx.hero).move_speed > axe_ms_base,
        "L10 grants Axe +8% MS while Battle Hunger is active"
    );

    // Killing ANY unit immediately removes Battle Hunger and drops Axe's L10 MS buff!
    let creep = spawn_creep(
        &mut fx.world,
        Team::Radiant,
        fx.mid + Vec2::from_ints(550, 0),
    );
    fx.world.kill_by_hp_removal(fx.foe, creep);
    fx.step(1);
    assert!(
        !fx.has_modifier(fx.foe, |m| matches!(
            m.kind,
            ModifierKind::BattleHunger { .. }
        )),
        "Battle Hunger removed immediately on unit kill"
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        axe_ms_base,
        "Axe L10 MS buff drops when no units remain affected"
    );

    // Non-Shard recasting refreshes (1 instance); Shard stacks independently (2 instances); basic dispellable.
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::BattleHungerDps);
    fx.world.apply_battle_hunger(fx.hero, fx.foe, 3);
    fx.world.apply_battle_hunger(fx.hero, fx.foe, 3);
    let count_no_shard = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::BattleHunger { .. }))
        .count();
    assert_eq!(count_no_shard, 1, "without Shard, recasting refreshes");

    grant_shard(&mut fx.world, fx.hero);
    fx.world.apply_battle_hunger(fx.hero, fx.foe, 3);
    let count_with_shard = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::BattleHunger { .. }))
        .count();
    assert_eq!(
        count_with_shard, 2,
        "with Shard, Battle Hunger stacks independently"
    );

    // Basic dispel removes Battle Hunger.
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_modifier(fx.foe, |m| matches!(
        m.kind,
        ModifierKind::BattleHunger { .. }
    )));
}

/// The count Axe's Counter Helix holds.
fn helix_count(fx: &HeroTestFixture) -> u8 {
    fx.world
        .modifiers
        .get(fx.hero)
        .and_then(|on_it| {
            on_it.active().find_map(|m| match m.kind {
                ModifierKind::CounterHelix { count, .. } => Some(count),
                _ => None,
            })
        })
        .unwrap_or(0)
}

/// Blinds a unit fully: every attack it throws misses.
fn blind(fx: &mut HeroTestFixture, unit: crate::game::Entity) {
    let smoke = ModifierKind::SmokeScreen {
        miss_pct: 100,
        armor_reduction: 0,
        block_targeting: false,
    };
    super::support::put_from(&mut fx.world, unit, smoke, unit, 600);
    fx.world.refresh_stats();
}

#[test]
fn counter_helix_counts_an_attack_that_misses_axe_and_spins_on_it() {
    // PN 7.42: "Attacks that miss Axe (due to evasion, blindness, or uphill disadvantage) now
    // count towards the Counter Helix counter". Rank four spins on every fourth for 160 pure.
    let mut fx = axe_fixture(150);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 0]);
    for unit in [fx.hero, fx.foe] {
        super::support::put_on(&mut fx.world, unit, ModifierKind::Disarmed, 600);
    }
    for _ in 0..3 {
        push_attack_hit(&mut fx.world, fx.foe, fx.hero, 10);
    }
    assert_eq!(helix_count(&fx), 3);
    let foe = fx.foe;
    blind(&mut fx, foe);
    let mut events = attack_hit_events(&mut fx.world, fx.foe, fx.hero, 10);
    events.extend(fx.world.advance_trusted(&[]));
    assert_eq!(
        damage_on(&events, fx.hero),
        0,
        "the fourth attack missed Axe"
    );
    assert_eq!(
        hits_on(&events, fx.foe).collect::<Vec<_>>(),
        [160],
        "the miss spun 160 pure"
    );
    assert_eq!(helix_count(&fx), 0);
}

#[test]
fn axes_own_missed_attacks_count_nothing_even_with_scepter() {
    let mut fx = axe_fixture(150);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 0]);
    grant_scepter(&mut fx.world, fx.hero);
    for unit in [fx.hero, fx.foe] {
        super::support::put_on(&mut fx.world, unit, ModifierKind::Disarmed, 600);
    }
    let axe = fx.hero;
    blind(&mut fx, axe);
    for _ in 0..3 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    }
    assert_eq!(
        helix_count(&fx),
        0,
        "a Scepter counts Axe's landed attacks only"
    );
}

#[test]
fn counter_helix_deterministic_counter_vanguard_block_cd_break_and_scepter() {
    let mut fx = axe_fixture(150);
    // L4 Counter Helix: triggers every 4 landed attacks, 160 Pure (+40 L20L = 200 Pure), 0.3s CD.
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 4, 0]);
    grant_talent(&mut fx.world, fx.hero, Talent::CounterHelixDamage);
    // Vanguard can fully block small attacks. They still advance Counter Helix.
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::VANGUARD);
    // Give foe Spell Immunity: Counter Helix Pure damage must pierce it!
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        600,
    );
    fx.world.refresh_stats();

    let mut three = Vec::new();
    for _ in 0..3 {
        three.extend(attack_hit_events(&mut fx.world, fx.foe, fx.hero, 10));
    }
    assert_eq!(
        damage_on(&three, fx.foe),
        0,
        "3 attacks must not trigger L4 Counter Helix (needs 4)"
    );
    // The fourth landed attack triggers 200 Pure Counter Helix.
    let mut fourth = attack_hit_events(&mut fx.world, fx.foe, fx.hero, 10);
    fourth.extend(fx.world.advance_trusted(&[]));
    assert_eq!(
        hits_on(&fourth, fx.foe).collect::<Vec<_>>(),
        [200],
        "4th landed attack triggered 200 Pure Counter Helix through Spell Immunity"
    );

    // Internal 0.3s (9 ticks) cooldown blocks immediate counter increment without Scepter.
    push_attack_hit(&mut fx.world, fx.foe, fx.hero, 10);
    let count_during_cd = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find_map(|m| match m.kind {
            ModifierKind::CounterHelix { count, .. } => Some(count),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(count_during_cd, 0, "0.3s internal CD blocks increment");

    // Hold both units still so only our explicit attack hits fire (no auto-attacks).
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);

    // Break disables Counter Helix.
    fx.step(10);
    super::support::put_on(&mut fx.world, fx.hero, ModifierKind::Broken, 60);
    let mut broken = Vec::new();
    for _ in 0..5 {
        broken.extend(attack_hit_events(&mut fx.world, fx.foe, fx.hero, 10));
    }
    assert_eq!(
        damage_on(&broken, fx.foe),
        0,
        "Break must disable Counter Helix"
    );

    // Scepter removes the cooldown and Axe's own attacks advance the counter.
    fx.step(65);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.immortal_heroes = true;
    let foe_dmg_before = stats_of(&fx.world, fx.foe).damage;
    // Six spins cap the debuff at five stacks.
    for _ in 0..24 {
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 1);
    }
    let stacks = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .find_map(|m| match m.kind {
            ModifierKind::CounterHelixDamageReduction { stacks } => Some(stacks),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(stacks, 5, "Scepter debuff caps at 5 stacks");
    assert_eq!(stats_of(&fx.world, fx.foe).damage, foe_dmg_before);
}

#[test]
fn counter_helix_scepter_reduces_only_physical_damage_to_axe_after_block() {
    use bota_proto::DamageKind;

    let mut fx = axe_fixture(120);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (400, 0));
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(
            ModifierKind::CounterHelixDamageReduction { stacks: 5 },
            Some(fx.hero),
            None,
            Some(210),
        ),
    );
    let axe = fx.world.stats.get_mut(fx.hero).unwrap();
    axe.armor = Fixed::ZERO;
    axe.magic_resist_bp = 0;
    axe.damage_blocks[0] = Some(bota_core::DamageBlock {
        amount: 50,
        chance: bota_core::Odds::ALWAYS,
    });
    fx.world.stats.get_mut(ally).unwrap().armor = Fixed::ZERO;

    for (target, kind, attack, expected) in [
        (fx.hero, DamageKind::Physical, true, 20),
        // Dota 7.42a: Scepter Counter Helix reduces attack damage only, not physical spell damage.
        (fx.hero, DamageKind::Physical, false, 100),
        (ally, DamageKind::Physical, false, 100),
        (fx.hero, DamageKind::Magical, true, 100),
        (fx.hero, DamageKind::Pure, true, 100),
    ] {
        let hit = crate::game::Hit {
            attack,
            spell: !attack,
            ..crate::game::Hit::spell(Some(fx.foe), None, target, 100, kind, rules::NOMINAL_BP)
        };
        fx.world.resolve_single_hit_now(hit);
        assert_eq!(
            fx.world.landed.pop_back().unwrap().amount,
            expected,
            "{kind:?} damage to {target:?}, attack={attack}"
        );
    }
}

#[test]
fn culling_blade_threshold_kill_reset_boost_permanent_armor_and_non_hero_cases() {
    let mut fx = axe_fixture(120);
    // L1 Culling Blade: 275 threshold, +10 armor / +25% MS boost for 6s (+3s L10R), +1/1.5/2 perm armor/stack.
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 1]);
    grant_talent(&mut fx.world, fx.hero, Talent::CullingBladeBoostDuration);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));

    // Above threshold (400 HP > 275): deals 275 Pure damage, NO reset, NO boost, NO stack.
    if let Some(h) = fx.world.health.get_mut(fx.foe) {
        h.hp = Fixed::from_int(400);
    }
    fx.cast(0, CULL, Target::Unit(wire_id(fx.foe)));
    fx.step(12);
    assert!(fx.world.alive(fx.foe), "above threshold must not execute");
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[3].cooldown > 0,
        "above threshold puts Culling Blade on cooldown"
    );
    assert!(!fx.has_modifier(ally, |m| {
        m.kind.effect_id() == EffectId::CULLING_BLADE_BOOST
    }));

    // Reset CD & set foe HP <= 275 (exact threshold = 275) + immortal_heroes to prove lethal bypass!
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[3].cooldown = 0;
    }
    if let Some(h) = fx.world.health.get_mut(fx.foe) {
        h.hp = Fixed::from_int(275);
    }
    fx.world.immortal_heroes = true;
    let ally_armor_before = stats_of(&fx.world, ally).armor;
    let axe_armor_before = stats_of(&fx.world, fx.hero).armor;
    fx.cast(0, CULL, Target::Unit(wire_id(fx.foe)));
    fx.step(12);

    assert!(
        !fx.world.alive(fx.foe),
        "HP <= threshold executes instantly"
    );
    assert_eq!(
        fx.world.abilities.get(fx.hero).unwrap().slots[3].cooldown,
        0,
        "real enemy hero kill resets Culling Blade cooldown to 0"
    );
    assert!(fx.has_modifier(ally, |m| {
        m.kind.effect_id() == EffectId::CULLING_BLADE_BOOST
    }));
    assert_eq!(
        stats_of(&fx.world, ally).armor,
        ally_armor_before + Fixed::from_int(10)
    );
    // Boost duration with L10R talent is 6s + 3s = 9s (270 ticks) and basic dispellable.
    let boost_ticks = fx
        .world
        .modifiers
        .get(ally)
        .unwrap()
        .active()
        .find_map(|m| {
            (m.kind.effect_id() == EffectId::CULLING_BLADE_BOOST)
                .then_some(m.ticks_left)
                .flatten()
        })
        .unwrap_or(0);
    assert!(
        boost_ticks > 250,
        "L10R extends boost to 9s, got {boost_ticks}"
    );
    fx.world.dispel(ally, Dispel::Buffs, DispelPower::Basic);
    assert!(!fx.has_modifier(ally, |m| {
        m.kind.effect_id() == EffectId::CULLING_BLADE_BOOST
    }));

    // Permanent armor stack: +1 at L1, retroactively updates to +1.5 at L2 and +2 at L3!
    // (Dispel Axe's temporary boost first so we measure permanent armor cleanly.)
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).armor,
        axe_armor_before + Fixed::from_int(1)
    );
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 3]);
    let perm_stacks = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .count_of(ModifierKind::culling_blade_kills);
    assert_eq!(perm_stacks, 1);
    assert_eq!(
        bota_core::culling_blade_armor_bonus(perm_stacks, 2),
        Fixed::from_int(2)
    );

    // Killing a creep at <= threshold does NOT reset CD or grant stack.
    let creep = spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(120, 0));
    if let Some(h) = fx.world.health.get_mut(creep) {
        h.hp = Fixed::from_int(100);
    }
    fx.cast(0, CULL, Target::Unit(wire_id(creep)));
    fx.step(12);
    assert!(!fx.world.alive(creep));
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[3].cooldown > 0,
        "creep kill must NOT reset Culling Blade cooldown"
    );
    assert_eq!(
        fx.world
            .modifiers
            .get(fx.hero)
            .unwrap()
            .count_of(ModifierKind::culling_blade_kills),
        1,
        "creep kill must NOT grant permanent stack"
    );
    assert!(
        !bota_core::effect_def(EffectId::ONE_MAN_ARMY)
            .expect("def")
            .kept_through_death,
        "modifier_axe_one_man_army must clear on death (MED-8)"
    );
    assert!(
        bota_core::effect_def(EffectId::BATTLE_HUNGER_SELF_MOVESPEED)
            .expect("def")
            .kept_through_death,
        "modifier_axe_battle_hunger_self_movespeed must persist through death (MED-8)"
    );

    // L25L +150 threshold (475 + 150 = 625) executes a 600 HP enemy hero!
    let foe2 = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (120, 0));
    if let Some(h) = fx.world.health.get_mut(foe2) {
        h.hp = Fixed::from_int(600);
    }
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        book.slots[3].cooldown = 0;
    }
    grant_talent(&mut fx.world, fx.hero, Talent::CullingBladeDamage);
    fx.cast(0, CULL, Target::Unit(wire_id(foe2)));
    fx.step(12);
    assert!(
        !fx.world.alive(foe2),
        "L25 +150 threshold executes 600 HP hero"
    );
}

#[test]
fn culling_blade_against_aegis_reincarnation_does_not_reset_or_grant_stack() {
    let mut fx = axe_fixture(120);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 1]);
    fx.world.cheats = true;
    fx.order(
        1,
        Order::Cheat {
            cheat: bota_proto::Cheat::Item {
                item: ItemId::AEGIS,
            },
        },
    );
    fx.step(1);
    if let Some(h) = fx.world.health.get_mut(fx.foe) {
        h.hp = Fixed::from_int(200);
    }
    fx.cast(0, CULL, Target::Unit(wire_id(fx.foe)));
    fx.step(12);

    assert!(
        fx.world.seats[1].reincarnating_at.is_some(),
        "Aegis must trigger reincarnation"
    );
    assert!(
        fx.world.abilities.get(fx.hero).unwrap().slots[3].cooldown > 0,
        "Aegis reincarnation must NOT reset Culling Blade cooldown"
    );
    assert!(
        !fx.has_modifier(fx.hero, |m| {
            m.kind.effect_id() == EffectId::CULLING_BLADE_BOOST
        }),
        "Aegis reincarnation must NOT grant Culling Blade boost"
    );
    assert_eq!(
        fx.world
            .modifiers
            .get(fx.hero)
            .unwrap()
            .count_of(ModifierKind::culling_blade_kills),
        0,
        "Aegis reincarnation must NOT grant permanent armor stack"
    );
}

#[test]
fn culling_blade_starts_full_cooldown_at_both_cast_commit_paths() {
    let cooldown_after_commit = |ordered: bool| {
        let mut f = axe_fixture(150);
        f.set_level_and_skills(f.hero, 6, [0, 0, 0, 1]);
        let ability = bota_proto::AbilityId::CULLING_BLADE;
        let target = Target::Unit(wire_id(f.foe));
        let cooldown = |f: &HeroTestFixture| {
            f.world
                .abilities
                .get(f.hero)
                .unwrap()
                .slots
                .iter()
                .find(|held| held.id == ability)
                .unwrap()
                .cooldown
        };
        if !ordered {
            assert!(
                f.world
                    .begin_ability(f.hero, bota_proto::AbilitySlot(CULL), target)
            );
            return cooldown(&f);
        }
        f.cast_hero_projected(ability, target);
        // Build 6997 KV gives a 0.3 s windup. The cooldown starts with the cast's effect.
        for _ in 0..=9 {
            let remaining = cooldown(&f);
            if remaining != 0 {
                return remaining;
            }
            f.step(1);
        }
        panic!("the ordered cast committed during its KV windup");
    };
    // Build 6997 KV gives rank one an 80-second cooldown.
    assert_eq!(
        (cooldown_after_commit(false), cooldown_after_commit(true)),
        (80 * rules::TICKS_PER_SECOND, 80 * rules::TICKS_PER_SECOND)
    );
}
