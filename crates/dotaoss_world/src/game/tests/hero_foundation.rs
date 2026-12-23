//! End-to-end simulation and unit tests for the Hero Foundation (Part 1: `dotaoss_core` Data
//! Constructors, Data-Driven Talents, `lv*` Value Readers, and Declarative Modifiers).

use dotaoss_core::{
    AbilityData, AbilityValue, BarrierKind, Bonus, BonusRef, Dec, Dispel as CoreDispel, Lv,
    ModFlags, ModifierKind, StatDelta, ability_from_data, hero_talent_keys, percent_to_bp, rules,
    tenths_to_hundredths, unit_from_hero_data,
};
use dotaoss_proto::{
    AbilityId, Aim, DamageKind, EffectId, Fixed, HeroId, Inflictor, Period, TalentSlot, Team,
};

use super::support::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Dispel, DispelPower, Entity, Event, Modifier, wire_id};
use dotaoss_proto::EventKind;

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every amount of health `target` lost to damage in `events`.
fn losses_of(events: &[Event], target: Entity) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on, amount, ..
            } if on == wire_id(target) => Some(amount),
            _ => None,
        })
        .collect()
}

/// Every amount of health `target` was mended by a hand in `events`.
fn mends_of(events: &[Event], target: Entity) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Healed {
                target: on, amount, ..
            } if on == wire_id(target) => Some(amount),
            _ => None,
        })
        .collect()
}

/// Float rounding of a Q16.16 result is the only slack: 1e-3.
#[track_caller]
fn assert_fixed(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 1000),
        "{what}: {actual:?} != {expected:?}"
    );
}

#[test]
fn data_driven_talents_and_lv_readers_work_without_enum_tree() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
    f.set_level_and_skills(f.hero, 30, [4, 4, 4, 3]);

    // Simulate a new hero whose HeroDef has `talents: None` and relies entirely on
    // `HeroData.talents` (`talent_keys`).
    {
        let book = f.world.abilities.get_mut(f.hero).expect("ability book");
        book.tree = None;
        book.talent_keys = hero_talent_keys(HeroId::CRYSTAL_MAIDEN);
        assert!(book.has_tree());
    }

    // Verify talent learning via `World::learn_talent` works with `tree: None` + `talent_keys: Some`.
    let hp_before = stats_of(&f.world, f.hero).max_hp.to_int();
    let int_before = stats_of(&f.world, f.hero).attributes.intelligence.to_int();

    assert!(f.world.can_learn_talent(f.hero, TalentSlot::of::<0>()));
    assert!(f.world.learn_talent(f.hero, TalentSlot::of::<0>())); // special_bonus_intelligence_12
    assert!(f.world.learn_talent(f.hero, TalentSlot::of::<1>())); // special_bonus_hp_200
    assert!(f.world.learn_talent(f.hero, TalentSlot::of::<6>())); // special_bonus_unique_crystal_maiden_2 (+300 nova_damage)
    f.world.refresh_stats();

    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.intelligence.to_int(), int_before + 12);
    assert_eq!(st.max_hp.to_int(), hp_before + 200);

    // Verify `project_talents` still projects talents for the data-driven hero.
    let view = f.world.view(Team::Radiant);
    assert!(
        view.talents
            .iter()
            .any(|t| t.learned.has(TalentSlot::of::<0>()) && t.learned.has(TalentSlot::of::<6>())),
        "project_talents must include heroes using data-driven talent_keys"
    );

    // Verify `has_bonus_key` and `lv`, `lv_int`, `lv_ticks`, `lv_fixed`, `lv_aoe`.
    assert!(
        f.world
            .has_bonus_key(f.hero, "special_bonus_intelligence_12")
    );
    assert!(
        f.world
            .has_bonus_key(f.hero, "special_bonus_unique_crystal_maiden_2")
    );
    assert!(!f.world.has_bonus_key(f.hero, "special_bonus_scepter"));
    assert!(!f.world.has_bonus_key(f.hero, "special_bonus_shard"));

    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    assert!(f.world.has_bonus_key(f.hero, "special_bonus_scepter"));
    assert!(f.world.has_bonus_key(f.hero, "special_bonus_shard"));

    static SYNTHETIC_ABILITY: AbilityData = AbilityData {
        key: "synthetic_test_ability",
        values: &[
            AbilityValue::with(
                "damage",
                &[
                    Dec::of("100"),
                    Dec::of("200"),
                    Dec::of("300"),
                    Dec::of("400"),
                ],
                &[
                    (
                        "special_bonus_unique_crystal_maiden_2",
                        Bonus::Add(&[Dec::of("300")]),
                    ),
                    ("special_bonus_scepter", Bonus::Add(&[Dec::of("50")])),
                ],
            ),
            AbilityValue::with(
                "duration",
                &[
                    Dec::of("1.5"),
                    Dec::of("2.0"),
                    Dec::of("2.5"),
                    Dec::of("3.0"),
                ],
                &[("special_bonus_shard", Bonus::Add(&[Dec::of("1.0")]))],
            ),
            AbilityValue::with_aoe(
                "radius",
                &[Dec::of("400")],
                &[(
                    "hero_levelup",
                    Bonus::HeroLevels {
                        add: Dec::of("5"),
                        every: 10,
                    },
                )],
            ),
        ],
        ..AbilityData::DEFAULT
    };

    static DAMAGE_GRANTORS: [BonusRef; 2] = [
        BonusRef::talent(6, "special_bonus_unique_crystal_maiden_2"),
        BonusRef::Scepter,
    ];
    let damage = Lv::new(&SYNTHETIC_ABILITY.values[0], &DAMAGE_GRANTORS);
    let duration = Lv::new(&SYNTHETIC_ABILITY.values[1], &[BonusRef::Shard]);
    let radius = Lv::new(&SYNTHETIC_ABILITY.values[2], &[BonusRef::HeroLevel]);

    // Level index 3 (L4): base 400 + 300 (talent) + 50 (scepter) = 750.
    assert_eq!(f.world.lv(f.hero, &damage, 3), Dec::of("750"));
    assert_eq!(f.world.lv_int(f.hero, &damage, 3), 750);
    assert_eq!(f.world.lv_fixed(f.hero, &damage, 3), Fixed::from_int(750));

    // Duration at index 3 (L4): 3.0s + 1.0s (shard) = 4.0s = 120 ticks.
    assert_eq!(f.world.lv_ticks(f.hero, &duration, 3), 120);

    // AoE radius at hero level 30: base 400 + (30 / 10) * 5 = 415, plus unit's aoe_bonus.
    f.world.stats.get_mut(f.hero).expect("stats").aoe_bonus = 50;
    assert_eq!(f.world.lv_aoe(f.hero, &radius, 0), 465);
}

#[test]
fn stat_mod_applies_stat_deltas_flags_and_dispel_rules() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 500);
    let base = stats_of(&f.world, f.hero);

    let buff = ModifierKind::stat_mod(
        EffectId::WARCRY,
        StatDelta {
            move_speed: 25,
            move_speed_bp: percent_to_bp(10),
            attack_speed: 40,
            damage: 30,
            damage_bp: 2_000,
            armor_tenths: 35, // +3.5 armor
            magic_resist_pct: 20,
            status_resist_pct: 25,
            spell_amp_pct: 12,
            evasion_pct: 20,
            hp_regen_hundredths: tenths_to_hundredths(50), // +5.0 HP/s
            hp_regen_pct: 0,
            mana_regen_hundredths: 300, // +3.0 MP/s
            attack_range: 75,
            cast_range: 100,
            str_tenths: 100,
            agi_tenths: 50,
            int_tenths: 80,
            incoming_damage_bp: percent_to_bp(-15),
            outgoing_damage_pct: 10,
            heal_amp_pct: 20,
            outgoing_heal_amp_pct: 0,
            hp_regen_amp_pct: 0,
            total_armor_pct: 0,
        },
        ModFlags::PHASED
            .and(ModFlags::UNSLOWABLE)
            .and(ModFlags::TRUE_STRIKE),
    );

    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(
            buff,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::WARCRY)),
            Some(150),
        ),
    );
    f.world.refresh_stats();

    let boosted = stats_of(&f.world, f.hero);
    assert_eq!(
        boosted.attributes.strength,
        base.attributes.strength + Fixed::from_int(10)
    );
    assert_eq!(
        boosted.attributes.agility,
        base.attributes.agility + Fixed::from_int(5)
    );
    assert_eq!(
        boosted.attributes.intelligence,
        base.attributes.intelligence + Fixed::from_int(8)
    );
    // Sven: Warcry-like StatMod on his own body.
    assert_fixed(
        boosted.move_speed,
        Fixed::from_int(385),
        "(325 + 25) * 1.10",
    );
    assert_fixed(
        boosted.attack_speed,
        base.attack_speed + Fixed::from_int(45),
        "+40 plus 5 AGI",
    );
    assert!(boosted.damage > base.damage);
    assert_fixed(
        boosted.armor,
        base.armor + Fixed::from_ratio(35, 10) + Fixed::from_ratio(5, 6),
        "+3.5 plus 5 AGI / 6",
    );
    // 25% + 0.125% per INT is 28% with the 8 INT, then the buff's 20% multiplies in.
    assert_eq!(boosted.magic_resist.to_basis_points(), 4240);
    // +5.0 HP/s and 10 STR * 0.1, amplified by 20%; mana +3.0/s and 8 INT * 0.05.
    assert_fixed(
        boosted.hp_regen,
        (base.hp_regen + Fixed::from_ratio(6, 30)) * Fixed::from_ratio(12, 10),
        "health regeneration",
    );
    assert_fixed(
        boosted.mana_regen,
        base.mana_regen + Fixed::from_ratio(34, 300),
        "mana regeneration",
    );
    assert_eq!(boosted.status_resist_bp, 2_500);
    assert_eq!(boosted.spell_amp_pct, base.spell_amp_pct + 12);
    assert_eq!(boosted.evasion, dotaoss_core::Odds::percent(20));
    assert_eq!(boosted.accuracy, dotaoss_core::Odds::percent(100));
    assert_eq!(
        boosted.attack_range,
        base.attack_range + Fixed::from_int(75)
    );
    assert_eq!(boosted.cast_range_bonus, base.cast_range_bonus + 100);
    assert_eq!(boosted.damage_taken_bp, 8_500);
    assert_eq!(boosted.restoration.kept_bp, 12_000);
    assert!(boosted.phased);

    // Unslowable: applying a -50% slow does not reduce move speed while UNSLOWABLE holds.
    let ms_unslowable = boosted.move_speed;
    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::CRYSTAL_NOVA,
                StatDelta {
                    move_speed_bp: percent_to_bp(-50),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(f.foe),
            None,
            Some(90),
        ),
    );
    f.world.refresh_stats();
    assert_eq!(stats_of(&f.world, f.hero).move_speed, ms_unslowable);

    // Basic dispel on Buffs removes the Basic-dispellable StatMod buff.
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Basic);
    f.world.refresh_stats();
    assert!(!f.has_modifier(f.hero, |m| m.kind.effect_id() == EffectId::WARCRY));

    // Control flags on a harmful StatMod (STUNNED | SILENCED | MUTED | DISARMED | BROKEN | ROOTED | FEARED | LEASHED).
    let disable = ModifierKind::stat_mod(
        EffectId::STUNNED,
        StatDelta {
            evasion_pct: -40, // 40% blind
            magic_resist_pct: -20,
            ..StatDelta::ZERO
        },
        ModFlags::STUNNED
            .and(ModFlags::ROOTED)
            .and(ModFlags::SILENCED)
            .and(ModFlags::MUTED)
            .and(ModFlags::DISARMED)
            .and(ModFlags::BROKEN)
            .and(ModFlags::FEARED)
            .and(ModFlags::LEASHED)
            .and(ModFlags::REVEALED),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(disable, Some(f.hero), None, Some(120)),
    );
    f.world.refresh_stats();
    assert!(f.world.held(f.foe));
    assert!(f.world.rooted(f.foe));
    assert!(f.world.silenced(f.foe));
    assert!(f.world.muted(f.foe));
    assert!(f.world.disarmed(f.foe));
    assert!(f.world.broken(f.foe));
    assert!(f.world.feared(f.foe));
    assert_eq!(f.world.flees_from(f.foe), Some(f.hero));
    assert!(f.world.leashed(f.foe));
    assert_eq!(
        stats_of(&f.world, f.foe).blind,
        dotaoss_core::Odds::percent(40)
    );

    // The registry marks STUNNED as strong-dispellable.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(f.world.held(f.foe));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!f.world.held(f.foe));
}

/// Give the periodic-hit fixture a fractional health pool with no natural regeneration.
fn low_hp_without_regen(f: &mut HeroTestFixture) {
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::WARCRY,
                StatDelta {
                    hp_regen_amp_pct: -100,
                    ..StatDelta::ZERO
                },
                ModFlags::UNDISPELLABLE,
            ),
            None,
            None,
            Some(40),
        ),
    );
    f.world.refresh_stats();
    f.world.health.get_mut(f.foe).expect("hp").hp = Fixed::from_ratio(201, 4);
}

#[test]
fn periodic_modifier_deals_dot_and_hot_beats_and_respects_non_lethal() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
    // Disarm both heroes so auto-attacks do not interfere with periodic damage/healing numbers.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // 1. Periodic Pure DoT: 30 ticks (1.0s) interval for 90 ticks (3.0s) -> 3 beats of 100 Pure damage.
    let dot = ModifierKind::periodic(
        EffectId::FIREBALL_BURN,
        Period::SECOND,
        100,
        DamageKind::Pure,
        false,
        true,
        f.world.tick,
        dotaoss_core::PeriodicStats {
            move_speed_bp: percent_to_bp(-20),
            ..dotaoss_core::PeriodicStats::ZERO
        },
        ModFlags::NONE,
    );
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(
            dot,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::CRYSTAL_NOVA)),
            Some(90),
        ),
    );
    f.world.refresh_stats();
    assert_ne!(
        dot.kind.statuses()
            & (dotaoss_proto::StatusFlags::DOT | dotaoss_proto::StatusFlags::SLOWED),
        0
    );

    let events = run(&mut f, 92);
    assert!(!f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Periodic { .. })));
    assert_eq!(losses_of(&events, f.foe), [100, 100, 100]);

    // 2. Non-lethal Periodic DoT (`lethal: false`) never kills a target at low HP (stops at >= 1 HP).
    low_hp_without_regen(&mut f);
    let non_lethal = ModifierKind::periodic(
        EffectId::FIREBALL_BURN,
        Period::of_ticks::<10>(),
        200,
        DamageKind::Pure,
        false,
        false,
        f.world.tick,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::UNDISPELLABLE,
    );
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(non_lethal, Some(f.hero), None, Some(30)),
    );
    let events = run(&mut f, 32);
    assert!(
        f.world.alive(f.foe),
        "non-lethal Periodic DoT must not kill"
    );
    // The beat removes exactly 49.25 from 50.25 HP, reporting 50.
    assert_eq!(losses_of(&events, f.foe), [50]);
    assert_eq!(f.hp(f.foe), Fixed::ONE);

    // 3. Periodic Heal (`is_heal: true`): 3 beats of 80 HP every 15 ticks over 45 ticks = +240 HP.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    let hot = ModifierKind::periodic(
        EffectId::VOODOO_RESTORATION_HEAL,
        Period::of_ticks::<15>(),
        80,
        DamageKind::Magical,
        true,
        false,
        f.world.tick,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::NONE,
    );
    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(
            hot,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::BRILLIANCE_AURA)),
            Some(45),
        ),
    );
    let events = run(&mut f, 47);
    assert_eq!(mends_of(&events, f.hero), [80, 80, 80]);
}

#[test]
fn non_lethal_piercing_periodic_dot_pierces_bkb_to_1hp_and_respects_spell_amp_and_barriers() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
    // Disarm both heroes so auto-attacks cannot interfere.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // Verify DISMEMBER has Pierces::Yes so a Periodic DoT with Inflictor::Ability(DISMEMBER) sets pierces = true.
    assert_eq!(
        dotaoss_core::ability_def(AbilityId::DISMEMBER)
            .expect("dismember")
            .pierces,
        dotaoss_core::Pierces::Yes
    );

    // 1. Non-lethal Periodic Pure DoT from a Pierces::Yes ability damages a Debuff-Immune (BKB)
    //    unit down to the 1 HP non-lethal floor (proving `pierces_immunity = true` and `spares = true`).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    assert!(stats_of(&f.world, f.foe).spell_immune);

    low_hp_without_regen(&mut f);
    let piercing_non_lethal = ModifierKind::periodic(
        EffectId::FIREBALL_BURN,
        Period::of_ticks::<10>(),
        200,
        DamageKind::Pure,
        false,
        false,
        f.world.tick,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::UNDISPELLABLE,
    );
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(
            piercing_non_lethal,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::DISMEMBER)),
            Some(10),
        ),
    );
    let events = run(&mut f, 11);
    assert!(
        f.world.alive(f.foe),
        "non-lethal piercing Periodic DoT must not kill the BKB target"
    );
    // The beat removes exactly 49.25 from 50.25 HP, reporting 50.
    assert_eq!(losses_of(&events, f.foe), [50]);
    assert_eq!(f.hp(f.foe), Fixed::ONE);

    // 2. The same non-lethal piercing Periodic DoT benefits from outgoing spell amp (+25%)
    //    and is absorbed by a Barrier (proving `removal = false`, NOT HP Removal).
    f.world.health.get_mut(f.foe).expect("hp").hp = Fixed::from_int(400);
    let base_amp_pct = stats_of(&f.world, f.hero).spell_amp_pct;
    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::WARCRY,
                StatDelta {
                    spell_amp_pct: 25,
                    ..StatDelta::ZERO
                },
                ModFlags::UNDISPELLABLE,
            ),
            Some(f.hero),
            None,
            Some(200),
        ),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::RUNE_SHIELD,
                dispel: CoreDispel::No,
                kind: BarrierKind::All,
                remaining: 200,
            },
            Some(f.foe),
            None,
            Some(200),
        ),
    );
    f.world.refresh_stats();
    let total_amp_pct = stats_of(&f.world, f.hero).spell_amp_pct;
    assert_eq!(total_amp_pct, base_amp_pct + 25);

    let amp_beat = ModifierKind::periodic(
        EffectId::FIREBALL_BURN,
        Period::of_ticks::<10>(),
        100,
        DamageKind::Pure,
        false,
        false,
        f.world.tick,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::UNDISPELLABLE,
    );
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(
            amp_beat,
            Some(f.hero),
            Some(Inflictor::Ability(AbilityId::DISMEMBER)),
            Some(10),
        ),
    );
    let events = run(&mut f, 11);

    let barrier_left = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Barrier { remaining, .. } => Some(remaining),
                _ => None,
            })
        })
        .unwrap_or(0);
    let expected_dealt = 100 + total_amp_pct;
    assert_eq!(
        barrier_left,
        200 - expected_dealt,
        "non-lethal piercing Periodic DoT must be amplified by spell amp (100 -> {expected_dealt}) and absorbed by Barrier"
    );
    assert_eq!(
        losses_of(&events, f.foe).iter().sum::<i32>(),
        0,
        "Barrier must fully absorb the non-lethal Periodic beat without HP loss"
    );
}

#[test]
fn spell_barrier_meets_whole_points_of_damage_alone() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 500);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
        );
    }
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::Magical,
                remaining: 100,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    // 80 less Sven's 27 % magic resistance: 58.4 a blow.
    let blow = |f: &mut HeroTestFixture| {
        f.world
            .push_hit(Some(f.foe), f.hero, 80, DamageKind::Magical, None);
        losses_of(&run(f, 1), f.hero).iter().sum::<i32>()
    };

    assert_eq!(blow(&mut f), 0, "the first blow is absorbed whole");
    assert!(
        f.has_modifier(f.hero, |m| {
            matches!(m.kind, ModifierKind::Barrier { remaining: 42, .. })
        }),
        "58 of 58.4 come off the barrier"
    );
    assert_eq!(blow(&mut f), 16, "58 of 58.4 less the 42 left");
}

#[test]
fn barrier_absorbs_matching_damage_kinds_and_removes_on_depletion() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 500);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // 1. Physical barrier absorbs Physical damage, ignores Magical damage, and expires when depleted.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::WARCRY_BARRIER,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::Physical,
                remaining: 100,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    // 80 less Sven's 27 % magic resistance: 58.4, reported 59.
    f.world
        .push_hit(Some(f.foe), f.hero, 80, DamageKind::Magical, None);
    assert_eq!(
        losses_of(&run(&mut f, 1), f.hero),
        [59],
        "Magical damage bypasses Physical barrier"
    );
    assert!(f.has_modifier(f.hero, |m| {
        matches!(m.kind, ModifierKind::Barrier { remaining: 100, .. })
    }));

    // Physical hit of 500 post-mitigation > 100 barrier -> depletes and removes the barrier immediately.
    f.world
        .push_hit(Some(f.foe), f.hero, 500, DamageKind::Physical, None);
    f.step(1);
    assert!(
        !f.has_modifier(f.hero, |m| matches!(m.kind, ModifierKind::Barrier { .. })),
        "depleted Barrier must be removed immediately"
    );

    // 2. Universal barrier (`BarrierKind::All`) absorbs Pure, Physical, and Magical damage.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::RUNE_SHIELD,
                dispel: CoreDispel::No,
                kind: BarrierKind::All,
                remaining: 200,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    f.world
        .push_hit(Some(f.foe), f.hero, 120, DamageKind::Pure, None);
    let events = run(&mut f, 1);
    assert_eq!(
        losses_of(&events, f.hero).iter().sum::<i32>(),
        0,
        "All-barrier absorbs Pure damage"
    );
    let rem = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Barrier { remaining, .. } => Some(remaining),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(rem, 80);
}

#[test]
fn stacks_modifier_and_add_modifier_stacks_scale_and_clamp() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 500);
    let base_as = stats_of(&f.world, f.hero).attack_speed;
    let base_dmg = stats_of(&f.world, f.hero).damage;

    let per_stack = StatDelta {
        attack_speed: 15,
        damage: 10,
        armor_tenths: 20, // +2.0 armor per stack
        ..StatDelta::ZERO
    };

    // Add 2 stacks (max 4).
    let count1 = f.world.add_modifier_stacks(
        f.hero,
        Some(f.hero),
        Some(Inflictor::Ability(AbilityId::WARCRY)),
        EffectId::WARCRY,
        CoreDispel::Basic,
        2,
        4,
        per_stack,
        Some(60),
    );
    assert_eq!(count1, 2);
    let s2 = stats_of(&f.world, f.hero);
    assert_eq!(s2.attack_speed, base_as + Fixed::from_int(30));
    assert_eq!(s2.damage, base_dmg + 20);

    // Step 40 ticks, then add 5 more stacks -> clamped to max_stacks = 4 and duration refreshed to 60.
    f.step(40);
    let count2 = f.world.add_modifier_stacks(
        f.hero,
        Some(f.hero),
        Some(Inflictor::Ability(AbilityId::WARCRY)),
        EffectId::WARCRY,
        CoreDispel::Basic,
        5,
        4,
        per_stack,
        Some(60),
    );
    assert_eq!(count2, 4);
    let s4 = stats_of(&f.world, f.hero);
    assert_eq!(s4.attack_speed, base_as + Fixed::from_int(60));
    assert_eq!(s4.damage, base_dmg + 40);

    let held = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active()
                .find(|h| matches!(h.kind, ModifierKind::Stacks { .. }))
        })
        .expect("stacks modifier");
    assert_eq!(held.kind.stacks(), Some(4));
    assert_eq!(held.ticks_left, Some(60));
}

#[test]
fn wide_u16_hash_tags_and_state_hash_distinguish_declarative_modifiers() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 500);
    let stat_mod = ModifierKind::stat_mod(
        EffectId::WARCRY,
        StatDelta {
            damage: 25,
            ..StatDelta::ZERO
        },
        ModFlags::PHASED,
    );
    let periodic = ModifierKind::periodic(
        EffectId::BATTLE_HUNGER,
        Period::SECOND,
        50,
        DamageKind::Magical,
        false,
        true,
        0,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::NONE,
    );
    let stacks = ModifierKind::stacks_mod(
        EffectId::WARCRY,
        CoreDispel::Basic,
        3,
        5,
        StatDelta {
            attack_speed: 10,
            ..StatDelta::ZERO
        },
    );

    assert_eq!(stat_mod.kind.hash_tag(), 256);
    assert_eq!(periodic.kind.hash_tag(), 257);
    assert_eq!(stacks.kind.hash_tag(), 258);

    let h0 = f.world.hash();
    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(stat_mod, Some(f.hero), None, Some(90)),
    );
    let h1 = f.world.hash();
    assert_ne!(h0, h1);

    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(periodic, Some(f.hero), None, Some(90)),
    );
    let h2 = f.world.hash();
    assert_ne!(h1, h2);

    f.world.put_modifier(
        f.hero,
        Modifier::from_delta(stacks, Some(f.hero), None, Some(90)),
    );
    let h3 = f.world.hash();
    assert_ne!(h2, h3);

    // Confirm unit_from_hero_data and ability_from_data are re-exported from dotaoss_core.
    let _ = unit_from_hero_data;
    let _ = ability_from_data;
    let _ = Aim::Own;
    let _ = rules::TICKS_PER_SECOND;
}

#[test]
fn fresh_hero_book_and_grant_unlock_level_one_granted_abilities() {
    use crate::game::{AbilityBook, AbilityState};
    use dotaoss_core::Behavior;

    // 1. `ability_from_data` sets `granted_at: Some(1)` for level-1 innates (`innate && max_level == 1`).
    static INNATE_DATA: AbilityData = AbilityData {
        key: "synthetic_level_one_innate",
        behavior: Behavior::PASSIVE.and(Behavior::INNATE_UI),
        innate: true,
        max_level: 1,
        ..AbilityData::DEFAULT
    };
    let innate_def = ability_from_data(AbilityId(999), &INNATE_DATA);
    assert_eq!(innate_def.granted_at, Some(1));

    // 2. `AbilityBook::grant(1)` raises `granted_at: Some(1)` slots from level 0 to level 1
    //    without touching normal learnable abilities (`granted_at: None`) or higher-level grants.
    let mut book = AbilityBook {
        slots: vec![
            AbilityState {
                id: AbilityId::RETURN_ITEMS, // granted_at: Some(1)
                level: 0,
                cooldown: 0,
                auto_cast: false,
            },
            AbilityState {
                id: AbilityId::BURST, // granted_at: Some(10)
                level: 0,
                cooldown: 0,
                auto_cast: false,
            },
            AbilityState {
                id: AbilityId::CRYSTAL_NOVA, // granted_at: None
                level: 0,
                cooldown: 0,
                auto_cast: false,
            },
        ],
        ..AbilityBook::default()
    };
    book.grant(1);
    assert_eq!(
        book.slots[0].level, 1,
        "granted_at: Some(1) must unlock at level 1"
    );
    assert_eq!(
        book.slots[1].level, 0,
        "granted_at: Some(10) must stay locked at level 1"
    );
    assert_eq!(
        book.slots[2].level, 0,
        "learnable ability must stay at level 0"
    );
    assert_eq!(
        book.points_spent(),
        0,
        "granted abilities must not consume skill points"
    );

    // 3. `World::fresh_hero_book` invokes `book.grant(1)` cleanly and preserves legacy hero kits.
    let f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
    let fresh = f.world.fresh_hero_book(HeroId::CRYSTAL_MAIDEN);
    let hero_kit_len = dotaoss_core::hero_def(HeroId::CRYSTAL_MAIDEN)
        .expect("cm")
        .abilities
        .len();
    assert!(
        fresh.slots[..hero_kit_len].iter().all(|s| s.level == 0),
        "legacy heroes have no granted_at: Some(1) slots, so their kit starts at level 0"
    );
    assert!(
        fresh.slots[hero_kit_len..].iter().all(|s| s.level == 1),
        "objective interaction slots start at level 1"
    );
}

#[test]
fn shared_fractional_health_regen_talent_applies_when_learned() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 500);
    f.set_level_and_skills(f.hero, 10, [0, 0, 0, 0]);
    let book = f.world.abilities.get_mut(f.hero).expect("ability book");
    book.tree = None;
    book.talent_keys = Some(&["special_bonus_hp_regen_4_5", "", "", "", "", "", "", ""]);
    let before = stats_of(&f.world, f.hero).hp_regen;

    assert!(f.world.learn_talent(f.hero, TalentSlot::of::<0>()));
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).hp_regen - before,
        Fixed::from_ratio(45, 10 * rules::TICKS_PER_SECOND as i32),
    );
}

fn assert_spawn_move_speed(s: &crate::game::Stats, def: &dotaoss_core::HeroDef) {
    let base_move_speed = def.unit.move_speed;
    match def.id {
        HeroId::RAZOR
        | HeroId::DEATH_PROPHET
        | HeroId::NIGHT_STALKER
        | HeroId::CENTAUR
        | HeroId::KEEPER_OF_THE_LIGHT
        | HeroId::MORPHLING => {
            assert!(
                s.move_speed > Fixed::from_int(base_move_speed),
                "{}",
                def.key
            );
        }
        _ => assert_eq!(
            s.move_speed,
            Fixed::from_int(base_move_speed),
            "{}",
            def.key
        ),
    }
}

fn innate_attack_range(def: &dotaoss_core::HeroDef) -> Fixed {
    if def.innate != Some(AbilityId::EBB_AND_FLOW) {
        return Fixed::ZERO;
    }
    let data = &dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW;
    let share = data.value("attack_range_per_agi").at(0).int();
    def.unit.attributes.agility * Fixed::from_int(share) / Fixed::from_int(100)
}

fn assert_spawn_stats(fx: &mut HeroTestFixture, def: &dotaoss_core::HeroDef) {
    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(
        s.attributes.agility, def.unit.attributes.agility,
        "{}",
        def.key
    );
    assert_eq!(
        s.attributes.intelligence, def.unit.attributes.intelligence,
        "{}",
        def.key
    );
    if def.id == HeroId::AXE {
        assert!(s.attributes.strength >= def.unit.attributes.strength);
    } else {
        assert_eq!(
            s.attributes.strength, def.unit.attributes.strength,
            "{}",
            def.key
        );
    }
    let whole_spread = def.unit.damage_spread;
    let spread = if def.id == HeroId::JAKIRO {
        // Double Trouble leaves each of his heads a share of his attack.
        let reduction = &dotaoss_core::heroes::jakiro::data::JAKIRO_DOUBLE_TROUBLE_V;
        let cut = (reduction.attack_damage_reduction).held_at_hero_level(0, 1, |_| false);
        whole_spread * (100 - cut.int()) / 100
    } else {
        whole_spread
    };
    assert_eq!(s.damage_spread, spread, "{}", def.key);
    assert_eq!(
        s.attack_range,
        Fixed::from_int(def.unit.attack_range) + innate_attack_range(def),
        "{}",
        def.key
    );
    assert_eq!(s.attack_time, def.unit.attack_time, "{}", def.key);
    assert_eq!(
        s.projectile_speed,
        def.unit.projectile_speed.map(Fixed::from_int),
        "{}",
        def.key
    );
    assert_spawn_move_speed(&s, def);
    assert_eq!(
        s.vision,
        Fixed::from_int(def.unit.night_vision),
        "{}",
        def.key
    );
    fx.world.clock_shift.day = dotaoss_proto::Ticks::new(2 * 60 * rules::TICKS_PER_SECOND);
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).vision,
        Fixed::from_int(def.unit.day_vision),
        "{}",
        def.key
    );
}

fn assert_spawn_ability_slots(fx: &HeroTestFixture, def: &dotaoss_core::HeroDef) {
    let book = fx.world.abilities.get(fx.hero).expect("ability book");
    let slot_ids: Vec<_> = book.slots.iter().map(|slot| slot.id).collect();
    let mut expected_slots = def.abilities.to_vec();
    if def.id == HeroId::MONKEY_KING {
        expected_slots.push(AbilityId::TRANSFIGURATION);
        let view = fx.world.view(Team::Radiant);
        let shown = view
            .unit(wire_id(fx.hero))
            .expect("Monkey King in own view");
        assert!(
            shown
                .abilities
                .iter()
                .all(|slot| slot.id != AbilityId::TRANSFIGURATION),
            "Transfiguration is hidden before Wukong's Command"
        );
    }
    if def.abilities.contains(&AbilityId::INVOKE) {
        expected_slots.extend(dotaoss_core::INVOKED_SPELLS);
    }
    assert_eq!(slot_ids, expected_slots, "{}", def.key);
}

fn assert_fog_of_war_privacy(def: &dotaoss_core::HeroDef, max_levels: &[u8]) {
    use dotaoss_proto::{AbilitySlot, Order, SlotId, Target};
    let mut fog = HeroTestFixture::new(def.id, 3000);
    fog.world.all_vision = false;
    fog.set_level_and_skills(fog.hero, 18, max_levels);
    grant_shard(&mut fog.world, fog.hero);
    grant_scepter(&mut fog.world, fog.hero);
    fog.world.refresh_sight();
    assert!(!fog.world.shows(Team::Dire, fog.hero), "{}", def.key);
    for (i, &aid) in def.abilities.iter().enumerate() {
        let Some(adef) = dotaoss_core::ability_def(aid) else {
            continue;
        };
        let target = match adef.aim {
            dotaoss_proto::Aim::Own => Target::None,
            dotaoss_proto::Aim::Point | dotaoss_proto::Aim::Tree | dotaoss_proto::Aim::Building => {
                Target::Pos(fog.mid)
            }
            dotaoss_proto::Aim::Unit => continue,
            dotaoss_proto::Aim::Vector => Target::Vector {
                start: fog.mid,
                end: fog.mid,
            },
        };
        let Some(slot) = AbilitySlot::new(i as u8) else {
            continue;
        };
        let order = Order::Cast { slot, target };
        if fog
            .world
            .validate_order(SlotId::of::<0>(), None, &order)
            .is_ok()
        {
            fog.order(0, order);
            fog.step(5);
        }
    }
    fog.step(10);
    let dire_view = fog.world.view(Team::Dire);
    assert!(
        dire_view.units.iter().all(|u| u.id != wire_id(fog.hero)),
        "hidden {} leaked into enemy fog-of-war view",
        def.key
    );
}

fn full_kit_run_hash(def: &dotaoss_core::HeroDef, max_levels: &[u8]) -> u64 {
    use dotaoss_proto::{AbilitySlot, Order, SlotId, Target, Vec2};
    let mut sim = HeroTestFixture::new(def.id, 350);
    sim.set_level_and_skills(sim.hero, 18, max_levels);
    grant_shard(&mut sim.world, sim.hero);
    grant_scepter(&mut sim.world, sim.hero);
    let foe = sim.foe;
    let foe_pos = sim.pos(foe);
    for (i, &aid) in def.abilities.iter().enumerate() {
        let Some(adef) = dotaoss_core::ability_def(aid) else {
            continue;
        };
        let target = match adef.aim {
            dotaoss_proto::Aim::Own => Target::None,
            dotaoss_proto::Aim::Point | dotaoss_proto::Aim::Tree | dotaoss_proto::Aim::Building => {
                Target::Pos(foe_pos)
            }
            dotaoss_proto::Aim::Unit => Target::Unit(wire_id(foe)),
            dotaoss_proto::Aim::Vector => Target::Vector {
                start: foe_pos,
                end: foe_pos + Vec2::from_ints(100, 0),
            },
        };
        let Some(slot) = AbilitySlot::new(i as u8) else {
            continue;
        };
        let order = Order::Cast { slot, target };
        if sim
            .world
            .validate_order(SlotId::of::<0>(), None, &order)
            .is_ok()
        {
            sim.order(0, order);
            sim.step(10);
        }
    }
    sim.step(30);
    sim.world.hash()
}

#[test]
fn all_heroes_invariants() {
    for def in &dotaoss_core::HEROES {
        assert!(
            def.key.starts_with("npc_dota_hero_"),
            "unexpected hero key {}",
            def.key
        );

        let mut fx = HeroTestFixture::new(def.id, 400);
        assert_spawn_stats(&mut fx, def);
        assert_spawn_ability_slots(&fx, def);

        let max_levels: Vec<u8> = def
            .abilities
            .iter()
            .map(|&aid| dotaoss_core::ability_def(aid).map_or(1, |a| a.max_level.max(1)))
            .collect();
        assert_fog_of_war_privacy(def, &max_levels);

        assert_eq!(
            full_kit_run_hash(def, &max_levels),
            full_kit_run_hash(def, &max_levels),
            "{} simulation must be deterministic",
            def.key
        );
    }
}
