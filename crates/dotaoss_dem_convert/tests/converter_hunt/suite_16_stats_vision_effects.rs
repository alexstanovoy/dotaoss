//! RED contracts for `dotaoss_dem_convert`:
//! - Invoker Forged Spirit Melting Strike armor double-counting in `add_stat`
//! - Lane creep HP/mana regeneration aura buffs omitted in `ActiveStats::add_buff`
//! - Early-wave `CREEP_HASTE`/`CREEP_SLOW` setting `caster: Some(wearer)` instead of `None`
//! - `effect_pierces_debuff_immunity` ignoring `ImmunityPolicy::HeldOff` on `WINTERS_CURSE_TAUNT`
//! - `PUGNA_DECREPIFY` stacking multiplicatively with Ethereal Blade instead of maxing via `ethereal_pct`
//! - Dust of Appearance slowing True-Sight-Immune invisible heroes (Slark Shadow Dance)
//! - Tiny illusions erroneously receiving `TINY_GROW` bonus armor
//! - Aeon Disk `ComboBreaker` buff omitting `+75%` status resistance
//! - Negative status resistance debuffs (Ceremonial Robe) ignored and clamped to zero
//! - Hoodwink Bushwhack Trap omitting `ModFlags::ZERO_VISION` (`vision_radius = 0`)
//! - Bane Nightmare clamping vision to `200` instead of `0` (`ModFlags::ZERO_VISION`)

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{EffectId, Fixed, SlotId, StatusFlags, Team, UnitKind};

/// `dotaoss_core::heroes::invoker::stats::melting_strike` populates both `delta.armor_tenths`
/// (one strike's worth) and `EffectStat::armor` (all stacks' worth, "in place of them").
/// `dotaoss_world`'s `fold.rs` explicitly zeroes `scaled.armor_tenths = 0` before adding
/// `stat.armor`, whereas `ActiveStats::add_stat` adds both `stat.delta` and `stat.armor`,
/// subtracting `(stacks + 1)` strikes of armor reduction instead of `stacks`.
#[test]
#[ignore = "pv3 RED: ActiveStats::add_stat double-counts Invoker Melting Strike delta.armor_tenths and stat.armor"]
fn invoker_melting_strike_does_not_double_count_armor_reduction() {
    let run = |stacks: i32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_ANTIMAGE);
        demo.dire_hero.agility = 0.0;
        if stacks > 0 {
            let ms_ab = demo.add_entity_name("forged_spirit_melting_strike");
            demo.abilities.push(AbilitySpec::new(20, ms_ab, 1));
            let ms_cls = demo.add_modifier_name("modifier_forged_spirit_melting_strike_debuff");
            let mut m = ModSpec::new(Handle::new(11, 1).raw(), 0, ms_cls);
            m.ability_level = 1;
            m.stack_count = stacks;
            m.duration = 5.0;
            m.caster_handle = Some(Handle::new(10, 1).raw());
            m.ability_handle = Some(Handle::new(20, 1).raw());
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        let id = replay.snapshots[0]
            .player(SlotId::of::<5>())
            .unwrap()
            .unit
            .unwrap();
        let u = replay.snapshots[0].unit(id).unwrap();
        if stacks > 0 {
            assert!(
                u.effects.iter().any(|e| e.id == EffectId::MELTING_STRIKE),
                "sanity: MELTING_STRIKE effect must be projected on target"
            );
        }
        u.armor
    };

    let base_armor = run(0);
    let one_stack = run(1);
    let lost = base_armor - one_stack;
    // Level 1 Melting Strike removes 0.8 armor per stack (not 1.6 from double-counting).
    assert!(
        (lost - Fixed::from_ratio(8, 10)).abs() <= Fixed::from_ratio(1, 100),
        "1 stack of level-1 Melting Strike must reduce armor by 0.8, not double-counted 1.6; \
         base={base_armor:?}, one_stack={one_stack:?}, lost={lost:?}"
    );
}

/// `tick_passes.rs` adds `derived_stats.regen_gained` to lane creep `hp_regen` and `mana_regen`
/// because Source 2 only networks a lane creep's intrinsic regeneration. However,
/// `ActiveStats::add_buff` omits `Stat::HpRegen` (`hp_regen_hundredths`) and `Stat::ManaRegen`
/// (`mana_regen_hundredths`), leaving lane creeps under Headdress (+2.0 HP/s) and Ring of
/// Basilius (+1.0 MP/s) with zero aura regeneration.
#[test]
#[ignore = "pv3 RED: ActiveStats::add_buff omits Stat::HpRegen and Stat::ManaRegen for lane creep aura regeneration"]
fn lane_creep_aura_buffs_add_hp_and_mana_regeneration() {
    let run = |with_auras: bool| -> (Fixed, Fixed) {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_ranged");
        let mut creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_RADIANT, (0.0, 0.0));
        creep.unit_name_idx = Some(creep_name);
        creep.hp_regen = Some(0.5);
        creep.mana_regen = Some(0.0);
        creep.mana = Some((500.0, 500.0));
        demo.npcs.push(creep);

        if with_auras {
            let head_h = demo.give_rad_item(30, 0, "item_headdress");
            let basi_h = demo.give_rad_item(31, 1, "item_ring_of_basilius");

            let head_cls = demo.add_modifier_name("modifier_item_headdress_aura");
            let mut m1 = ModSpec::new(Handle::new(25, 1).raw(), 0, head_cls);
            m1.duration = -1.0;
            m1.caster_handle = Some(Handle::new(10, 1).raw());
            m1.ability_handle = Some(head_h);
            m1.aura = true;
            demo.modifiers.push(m1);

            let basi_cls = demo.add_modifier_name("modifier_item_ring_of_basilius_aura");
            let mut m2 = ModSpec::new(Handle::new(25, 1).raw(), 1, basi_cls);
            m2.duration = -1.0;
            m2.caster_handle = Some(Handle::new(10, 1).raw());
            m2.ability_handle = Some(basi_h);
            m2.aura = true;
            demo.modifiers.push(m2);
        }

        let replay = convert_and_validate(demo.build());
        let creep_u = replay.snapshots[0]
            .units
            .iter()
            .find(|u| u.id.index() == 25)
            .expect("lane creep must be present in snapshot");
        assert_eq!(creep_u.kind, UnitKind::CreepRanged);
        if with_auras {
            assert!(
                creep_u
                    .effects
                    .iter()
                    .any(|e| e.id == EffectId::HEADDRESS_AURA)
                    && creep_u
                        .effects
                        .iter()
                        .any(|e| e.id == EffectId::RING_OF_BASILIUS_AURA),
                "sanity: Headdress and Ring of Basilius auras must be projected on the lane creep"
            );
        }
        (creep_u.hp_regen, creep_u.mana_regen)
    };

    let (base_hp_reg, base_mp_reg) = run(false);
    let (aura_hp_reg, aura_mp_reg) = run(true);
    assert_eq!(base_hp_reg, Fixed::from_ratio(5, 10));
    assert_eq!(base_mp_reg, Fixed::ZERO);
    // Headdress adds +2.0 HP/s (0.5 -> 2.5) and Ring of Basilius adds +1.0 MP/s (0.0 -> 1.0).
    assert!(
        aura_hp_reg >= Fixed::from_ratio(24, 10) && aura_mp_reg >= Fixed::from_ratio(9, 10),
        "lane creep under Headdress and Basilius auras must gain +2.0 HP/s and +1.0 MP/s; \
         base=({base_hp_reg:?}, {base_mp_reg:?}), aura=({aura_hp_reg:?}, {aura_mp_reg:?})"
    );
}

/// `dotaoss_world` applies early-wave `CREEP_HASTE` and `CREEP_SLOW` with `source = None`
/// (`caster: None`), and `effect_terms::comes_of_no_one` explicitly strips `caster` for
/// `"modifier_creep_haste"` and `"modifier_creep_slow"`. However, `EarlyWaves::pace` synthesizes
/// `EffectView` with `caster: Some(wearer)`.
#[test]
#[ignore = "pv3 RED: EarlyWaves::pace sets caster=Some(wearer) instead of None on CREEP_HASTE/CREEP_SLOW"]
fn early_wave_creep_haste_and_slow_report_caster_none() {
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let schedule = dotaoss_core::rules::Schedule::of(dotaoss_core::rules::DOTA_PREGAME_TICKS);
    let wave0_tick = dotaoss_core::wave_spawn_tick(0, schedule);
    let rad_bot_spawn = dotaoss_core::creep_spawn_pos(map, Team::Radiant, 2);
    let spawn_s2 = (
        rad_bot_spawn.x.to_int() as f32 - 9216.0,
        rad_bot_spawn.y.to_int() as f32 - 9216.0,
    );

    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    // Set game_start_time = 90.0 so horn is at server tick 2700, and place snapshot 0 right at
    // spawn tick (`wave0_tick`, i.e., `dotaoss_tick == wave0_tick`).
    let pregame_secs = dotaoss_core::rules::DOTA_PREGAME_TICKS as f32 / 30.0;
    demo.game_start_time = pregame_secs;
    demo.base_server_tick = wave0_tick;

    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_RADIANT, spawn_s2);
    creep.unit_name_idx = Some(creep_name);
    demo.npcs.push(creep);

    let replay = convert_and_validate(demo.build());
    let creep_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("wave-0 Radiant bot lane creep must exist");
    let haste = creep_u
        .effects
        .iter()
        .find(|e| e.id == EffectId::CREEP_HASTE)
        .expect("sanity: EarlyWaves must project CREEP_HASTE on wave-0 Radiant bot lane creep");
    assert_eq!(
        haste.caster, None,
        "early-wave CREEP_HASTE must have caster=None matching dotaoss_world wave.rs; got {:?}",
        haste.caster
    );
}

/// `EffectId::WINTERS_CURSE_TAUNT` is defined with `ImmunityPolicy::HeldOff` in `dotaoss_core`
/// (secondary taunted allies are not taunted while debuff-immune), even though `WINTERS_CURSE`
/// itself has `Pierces::Yes` for the primary target. `effect_pierces_debuff_immunity` checks
/// `ability_def.pierces` before `EffectDef::immunity` and also hardcodes `WINTERS_CURSE_TAUNT`
/// as piercing, falsely setting `effective_controls = TAUNTED` on a debuff-immune hero.
#[test]
#[ignore = "pv3 RED: effect_pierces_debuff_immunity ignores ImmunityPolicy::HeldOff and hardcodes WINTERS_CURSE_TAUNT"]
fn winters_curse_taunt_held_off_by_debuff_immunity_in_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_WINTER_WYVERN, HERO_ANTIMAGE);
    // Dire hero is debuff-immune (BKB) AND currently taunted by a real piercing taunt (Axe Call),
    // while also carrying WINTERS_CURSE_TAUNT (which is HeldOff by debuff immunity).
    demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_TAUNTED;

    let curse_ab = demo.give_rad_ability(20, "winter_wyvern_winters_curse", 3);
    let call_ab = demo.give_rad_ability(21, "axe_berserkers_call", 4);

    let bkb_cls = demo.add_modifier_name("modifier_black_king_bar_immune");
    let mut bkb = ModSpec::new(Handle::new(11, 1).raw(), 0, bkb_cls);
    bkb.duration = 6.0;
    bkb.caster_handle = Some(Handle::new(11, 1).raw());
    demo.modifiers.push(bkb);

    let taunt_cls = demo.add_modifier_name("modifier_winter_wyvern_winters_curse");
    let mut taunt = ModSpec::new(Handle::new(11, 1).raw(), 1, taunt_cls);
    taunt.ability_level = 3;
    taunt.duration = 5.0;
    taunt.caster_handle = Some(Handle::new(10, 1).raw());
    taunt.ability_handle = Some(curse_ab);
    demo.modifiers.push(taunt);

    let call_cls = demo.add_modifier_name("modifier_axe_berserkers_call");
    let mut call = ModSpec::new(Handle::new(11, 1).raw(), 2, call_cls);
    call.ability_level = 4;
    call.duration = 3.0;
    call.caster_handle = Some(Handle::new(10, 1).raw());
    call.ability_handle = Some(call_ab);
    demo.modifiers.push(call);

    let replay = convert_and_validate(demo.build());
    let dire_id = replay.snapshots[0]
        .player(SlotId::of::<5>())
        .unwrap()
        .unit
        .unwrap();
    let dire = replay.snapshots[0].unit(dire_id).unwrap();
    assert!(
        dire.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0
            && dire.statuses.bits & StatusFlags::TAUNTED != 0,
        "sanity: target must be both DEBUFF_IMMUNE and TAUNTED"
    );
    let call_eff = dire
        .effects
        .iter()
        .find(|e| e.id == EffectId::BERSERKERS_CALL)
        .expect("sanity: BERSERKERS_CALL effect must be present");
    assert_eq!(
        call_eff.effective_controls & StatusFlags::TAUNTED,
        StatusFlags::TAUNTED,
        "sanity: piercing Berserker's Call must carry TAUNTED effective_controls"
    );
    let curse_taunt = dire
        .effects
        .iter()
        .find(|e| e.id == EffectId::WINTERS_CURSE_TAUNT)
        .expect("sanity: WINTERS_CURSE_TAUNT effect must be present");
    assert_eq!(
        curse_taunt.effective_controls, 0,
        "ImmunityPolicy::HeldOff WINTERS_CURSE_TAUNT must have effective_controls=0 on a \
         debuff-immune unit; got {:#x}",
        curse_taunt.effective_controls
    );
}

/// In Dota 7.42a and `dotaoss_world` (`fold.rs`), ethereal magic-damage amplification does not
/// stack across multiple ethereal sources (`sums.ethereal_pct = max(...)`). `scripted_modifiers`
/// applies `PUGNA_DECREPIFY` directly via `add_delta` (`self.magic_resist`) instead of routing it
/// through `self.ethereal_pct`, multiplicatively stacking Decrepify (-40%) with Ethereal Blade (-30%).
#[test]
#[ignore = "pv3 RED: PUGNA_DECREPIFY applies magic_resist_pct via add_delta and stacks with Ethereal Blade instead of maxing via ethereal_pct"]
fn pugna_decrepify_and_ethereal_blade_magic_resist_do_not_stack() {
    let run = |with_eblade: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_PUGNA, HERO_ANTIMAGE);
        demo.dire_hero.intelligence = 0.0;
        let dec_ab = demo.give_rad_ability(20, "pugna_decrepify", 4);
        let dec_cls = demo.add_modifier_name("modifier_pugna_decrepify");
        let mut dec = ModSpec::new(Handle::new(11, 1).raw(), 0, dec_cls);
        dec.ability_level = 4;
        dec.duration = 3.5;
        dec.caster_handle = Some(Handle::new(10, 1).raw());
        dec.ability_handle = Some(dec_ab);
        demo.modifiers.push(dec);

        if with_eblade {
            let eb_h = demo.give_rad_item(21, 0, "item_ethereal_blade");
            let eb_cls = demo.add_modifier_name("modifier_item_ethereal_blade_ethereal");
            let mut eb = ModSpec::new(Handle::new(11, 1).raw(), 1, eb_cls);
            eb.duration = 4.0;
            eb.caster_handle = Some(Handle::new(10, 1).raw());
            eb.ability_handle = Some(eb_h);
            demo.modifiers.push(eb);
        }

        let replay = convert_and_validate(demo.build());
        let id = replay.snapshots[0]
            .player(SlotId::of::<5>())
            .unwrap()
            .unit
            .unwrap();
        let u = replay.snapshots[0].unit(id).unwrap();
        assert!(
            u.effects.iter().any(|e| e.id == EffectId::PUGNA_DECREPIFY),
            "sanity: PUGNA_DECREPIFY must be present on target"
        );
        u.magic_resist
    };

    let decrep_only = run(false);
    let decrep_plus_eblade = run(true);
    // Sanity: level-4 Decrepify (-40%) on a 25% base MR hero yields 1 - 0.75 * 1.40 = -5%.
    assert!(
        (decrep_only - Fixed::from_ratio(-5, 100)).abs() <= Fixed::from_ratio(1, 100),
        "sanity: Decrepify alone should produce -5% MR; got {decrep_only:?}"
    );
    // Adding weaker Ethereal Blade (-30%) must not stack below -5% (max(40%, 30%) = 40%).
    assert_eq!(
        decrep_plus_eblade, decrep_only,
        "PUGNA_DECREPIFY (-40%) and Ethereal Blade (-30%) must not stack multiplicatively; \
         decrep_only={decrep_only:?}, both={decrep_plus_eblade:?}"
    );
}

/// `dotaoss_world` (`stats/mod.rs::settle_reveals`) only applies the Dust of Appearance slow when
/// `self.now.hides && !self.now.true_sight_immune`. `tick_passes.rs` computes
/// `SourceStatFacts::hides` without excluding `TRUESIGHT_IMMUNE`, slowing Slark during Shadow Dance.
#[test]
#[ignore = "pv3 RED: SourceStatFacts::hides omits !truesight_immune so Dust of Appearance slows Slark in Shadow Dance"]
fn dust_of_appearance_does_not_slow_truesight_immune_slark() {
    let run = |with_dust: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_SLARK, HERO_ANTIMAGE);
        demo.rad_hero.move_speed = 300;
        demo.rad_hero.state64 = S2_INVISIBLE | S2_TRUESIGHT_IMMUNE;
        let sd_ab = demo.give_rad_ability(20, "slark_shadow_dance", 1);

        let sd_cls = demo.add_modifier_name("modifier_slark_shadow_dance");
        let mut sd = ModSpec::new(Handle::new(10, 1).raw(), 0, sd_cls);
        sd.ability_level = 1;
        sd.duration = 4.0;
        sd.caster_handle = Some(Handle::new(10, 1).raw());
        sd.ability_handle = Some(sd_ab);
        demo.modifiers.push(sd);

        if with_dust {
            let dust_h = demo.give_dire_item(21, 0, "item_dust");
            let dust_cls = demo.add_modifier_name("modifier_item_dustofappearance");
            let mut dust = ModSpec::new(Handle::new(10, 1).raw(), 1, dust_cls);
            dust.duration = 12.0;
            dust.caster_handle = Some(Handle::new(11, 1).raw());
            dust.ability_handle = Some(dust_h);
            demo.modifiers.push(dust);
        }

        let replay = convert_and_validate(demo.build());
        let id = replay.snapshots[0]
            .player(SlotId::of::<0>())
            .unwrap()
            .unit
            .unwrap();
        let u = replay.snapshots[0].unit(id).unwrap();
        assert!(
            u.statuses.bits & StatusFlags::TRUESIGHT_IMMUNE != 0,
            "sanity: Slark must carry TRUESIGHT_IMMUNE"
        );
        if with_dust {
            assert!(
                u.effects
                    .iter()
                    .any(|e| e.id == EffectId::DUST_OF_APPEARANCE),
                "sanity: Dust debuff must be present on Slark"
            );
        }
        u.move_speed
    };

    let without_dust = run(false);
    let with_dust = run(true);
    assert_eq!(
        with_dust, without_dust,
        "Dust of Appearance must not slow a True-Sight-Immune invisible hero (Slark Shadow Dance); \
         without_dust={without_dust:?}, with_dust={with_dust:?}"
    );
}

/// In Dota 7.42a and `dotaoss_world` (`stats/mod.rs`), Tiny illusions inherit Grow's base damage
/// but NOT Grow's bonus armor (`kept(wearer.illusion, armor)`). `derived_stats::apply_passives`
/// adds `GROW.bonus_armor` unconditionally without checking `!self.illusion`.
#[test]
#[ignore = "pv3 RED: derived_stats::apply_passives adds TINY_GROW bonus_armor to Tiny illusions"]
fn tiny_illusion_does_not_receive_grow_bonus_armor() {
    let run = |grow_level: i32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_TINY, HERO_ANTIMAGE);
        let tiny_cls = demo.rad_hero.class_id;
        let mut illu = HeroSpec::new(25, tiny_cls, TEAM_RADIANT, 0);
        illu.agility = 0.0;
        if grow_level > 0 {
            let grow_name = demo.add_entity_name("tiny_grow");
            demo.abilities
                .push(AbilitySpec::new(30, grow_name, grow_level));
            illu.abilities.push(Handle::new(30, 1).raw());
        }
        demo.extra_heroes.push(illu);

        let illu_cls = demo.add_modifier_name("modifier_illusion");
        let mut m = ModSpec::new(Handle::new(25, 1).raw(), 0, illu_cls);
        m.duration = 20.0;
        m.caster_handle = Some(Handle::new(10, 1).raw());
        demo.modifiers.push(m);

        let replay = convert_and_validate(demo.build());
        let u = replay.snapshots[0]
            .units
            .iter()
            .find(|u| u.id.index() == 25)
            .expect("Tiny illusion must be present in snapshot");
        assert!(u.is_illusion, "sanity: unit 25 must be marked is_illusion");
        u.armor
    };

    let no_grow = run(0);
    let rank3_grow = run(3);
    assert_eq!(
        rank3_grow, no_grow,
        "Tiny illusion must not gain Grow bonus armor; rank0={no_grow:?}, rank3={rank3_grow:?}"
    );
}

/// In Dota 7.42a and `dotaoss_world` (`stats/mod.rs`), Aeon Disk's Combo Breaker buff
/// (`modifier_item_aeon_disk_buff`, `EffectId::AEON_DISK_BUFF`) grants `+75%` status resistance.
/// `derived_stats` and `scripted_modifiers` omit `modifier_item_aeon_disk_buff` completely,
/// leaving `UnitView::status_resist` at `0`.
#[test]
#[ignore = "pv3 RED: derived_stats omits Aeon Disk modifier_item_aeon_disk_buff +75% status resistance"]
fn aeon_disk_combo_breaker_grants_status_resistance() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let aeon_h = demo.give_rad_item(20, 0, "item_aeon_disk");
    let buff_cls = demo.add_modifier_name("modifier_item_aeon_disk_buff");
    let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, buff_cls);
    m.duration = 2.5;
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(aeon_h);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let id = replay.snapshots[0]
        .player(SlotId::of::<0>())
        .unwrap()
        .unit
        .unwrap();
    let u = replay.snapshots[0].unit(id).unwrap();
    assert!(
        u.effects.iter().any(|e| e.id == EffectId::AEON_DISK_BUFF),
        "sanity: AEON_DISK_BUFF must be projected on hero"
    );
    assert_eq!(
        u.status_resist,
        Fixed::from_ratio(75, 100),
        "Aeon Disk Combo Breaker buff must grant 0.75 status resistance; got {:?}",
        u.status_resist
    );
}

/// `derived_stats.rs` folds `active.status_resist` only when `active.status_resist > 0` and clamps
/// the final result to `>= 0`. Enemy Ceremonial Robe aura (`-10%` status resistance) is therefore
/// completely ignored — both on a hero carrying Sange and Yasha (`+16%` -> should drop to `+7.6%`)
/// and on a bare hero (`0%` -> should drop to `-10%`).
#[test]
#[ignore = "pv3 RED: derived_stats drops negative active.status_resist and clamps status_resist to non-negative"]
fn ceremonial_robe_negative_status_resistance_applies_and_reduces_sange_and_yasha() {
    let run = |with_sny: bool, with_robe: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        if with_sny {
            demo.give_dire_item(20, 0, "item_sange_and_yasha");
        }
        if with_robe {
            let robe_h = demo.give_rad_item(21, 16, "item_ceremonial_robe");
            let robe_cls = demo.add_modifier_name("modifier_ceremonial_robe_aura");
            let mut m = ModSpec::new(Handle::new(11, 1).raw(), 0, robe_cls);
            m.ability_level = 1;
            m.duration = -1.0;
            m.caster_handle = Some(Handle::new(10, 1).raw());
            m.ability_handle = Some(robe_h);
            m.aura = true;
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        let id = replay.snapshots[0]
            .player(SlotId::of::<5>())
            .unwrap()
            .unit
            .unwrap();
        let u = replay.snapshots[0].unit(id).unwrap();
        if with_robe {
            assert!(
                u.effects.iter().any(|e| e.id == EffectId::CEREMONIAL_ROBE),
                "sanity: CEREMONIAL_ROBE must be projected on target"
            );
        }
        u.status_resist
    };

    let sny_only = run(true, false);
    let sny_plus_robe = run(true, true);
    let bare_plus_robe = run(false, true);
    assert!(
        sny_only >= Fixed::from_ratio(15, 100),
        "sanity: Sange and Yasha alone must grant +16% status resistance; got {sny_only:?}"
    );
    assert!(
        sny_plus_robe < sny_only && bare_plus_robe < Fixed::ZERO,
        "Ceremonial Robe (-10% status resist) must reduce Sange and Yasha status resistance and \
         go negative on a bare hero; sny_only={sny_only:?}, sny+robe={sny_plus_robe:?}, \
         bare+robe={bare_plus_robe:?}"
    );
}

/// In Dota 7.42a and `dotaoss_world` (`hoodwink.rs`), `HOODWINK_BUSHWHACK_TRAP` applies
/// `ModFlags::ZERO_VISION`, reducing the trapped unit's `vision_radius` to `0`. `derived_stats.rs`
/// omits `modifier_hoodwink_bushwhack_trap` from vision reduction, leaving `vision_radius` at `1800`.
#[test]
#[ignore = "pv3 RED: derived_stats omits ModFlags::ZERO_VISION for modifier_hoodwink_bushwhack_trap"]
fn hoodwink_bushwhack_trap_sets_target_vision_radius_to_zero() {
    let mut demo = SyntheticDemo::new(HERO_HOODWINK, HERO_ANTIMAGE);
    demo.dire_hero.vision = Some((1800, 800));
    let bw_ab = demo.give_rad_ability(20, "hoodwink_bushwhack", 4);
    let bw_cls = demo.add_modifier_name("modifier_hoodwink_bushwhack_trap");
    let mut m = ModSpec::new(Handle::new(11, 1).raw(), 0, bw_cls);
    m.ability_level = 4;
    m.duration = 2.2;
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(bw_ab);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let id = replay.snapshots[0]
        .player(SlotId::of::<5>())
        .unwrap()
        .unit
        .unwrap();
    let u = replay.snapshots[0].unit(id).unwrap();
    assert!(
        u.effects
            .iter()
            .any(|e| e.id == EffectId::HOODWINK_BUSHWHACK_TRAP),
        "sanity: HOODWINK_BUSHWHACK_TRAP must be projected on target"
    );
    assert_eq!(
        u.vision_radius(),
        Some(Fixed::ZERO),
        "Bushwhack trap must reduce target vision_radius to 0; got {:?}",
        u.vision_radius()
    );
}

/// In Dota 7.42a and `dotaoss_world` (`bane.rs`), `BANE_NIGHTMARE` applies `ModFlags::ZERO_VISION`,
/// reducing the nightmared unit's `vision_radius` to `0`. `derived_stats.rs` clamps Nightmare
/// vision to `200` (`vision_int.min(200)`) instead of `0`.
#[test]
#[ignore = "pv3 RED: derived_stats clamps Bane Nightmare vision_radius to 200 instead of 0 (ModFlags::ZERO_VISION)"]
fn bane_nightmare_sets_target_vision_radius_to_zero() {
    let mut demo = SyntheticDemo::new(HERO_BANE, HERO_ANTIMAGE);
    demo.dire_hero.vision = Some((1800, 800));
    let nm_ab = demo.give_rad_ability(20, "bane_nightmare", 1);
    let nm_cls = demo.add_modifier_name("modifier_bane_nightmare");
    let mut m = ModSpec::new(Handle::new(11, 1).raw(), 0, nm_cls);
    m.ability_level = 1;
    m.duration = 4.0;
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(nm_ab);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let id = replay.snapshots[0]
        .player(SlotId::of::<5>())
        .unwrap()
        .unit
        .unwrap();
    let u = replay.snapshots[0].unit(id).unwrap();
    assert!(
        u.effects.iter().any(|e| e.id == EffectId::BANE_NIGHTMARE),
        "sanity: BANE_NIGHTMARE must be projected on target"
    );
    assert_eq!(
        u.vision_radius(),
        Some(Fixed::ZERO),
        "Bane Nightmare must reduce target vision_radius to 0 (not 200); got {:?}",
        u.vision_radius()
    );
}
