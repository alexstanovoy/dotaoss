//! Failing converter parity contracts for hero modifiers, uncapped attack speed, True Sight AoE
//! widening, Dormant Curio artifact potency, and real-replay armor/MR parity (`DC-024`..`DC-035`).

use crate::support::{
    AbilitySpec, DecodedDemo, ExtraTick, HERO_ANTIMAGE, HERO_BEX, HERO_LEGION_COMMANDER, HERO_LINA,
    HERO_MARCI, HERO_PANGOLIER, HERO_RAZOR, HERO_STORM_SPIRIT, HERO_TECHIES, ItemSpec, ModSpec,
    SyntheticDemo, convert_and_validate,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, Fixed, UnitView};

fn unit_by_index(replay: &DecodedDemo, snap_idx: usize, ent_idx: u32) -> &UnitView {
    replay.snapshots[snap_idx]
        .units
        .iter()
        .find(|u| u.id.index() == ent_idx)
        .unwrap_or_else(|| panic!("expected entity {ent_idx} in snapshot {snap_idx}"))
}

fn ent_handle(idx: u32) -> u32 {
    Handle::new(idx, 1).raw()
}

/// `DC-024`: Razor's level-25 Static Link talent (`special_bonus_unique_razor_static_link_aspd`,
/// `attack_speed_factor = 1`) transfers attack speed equal to stolen damage (`stack_count`) from
/// the victim (`modifier_razor_static_link_debuff`) to Razor (`modifier_razor_static_link_buff`).
/// `derived_stats` has no rule for Static Link modifiers.
#[test]
#[ignore = "pv3 RED: Razor Static Link level-25 talent attack speed steal missing in derived_stats"]
fn razor_static_link_talent_transfers_attack_speed_between_caster_and_target() {
    let run = |with_link: bool| -> (Fixed, Fixed) {
        let mut demo = SyntheticDemo::new(HERO_RAZOR, HERO_ANTIMAGE);
        demo.rad_hero.level = 25;
        demo.rad_hero.agility = 60.0;
        demo.dire_hero.agility = 120.0;

        let link_h = demo.give_rad_ability(40, "razor_static_link", 4);
        demo.give_rad_ability(41, "special_bonus_unique_razor_static_link_aspd", 1);

        if with_link {
            let buff_cls = demo.add_modifier_name("modifier_razor_static_link_buff");
            let debuff_cls = demo.add_modifier_name("modifier_razor_static_link_debuff");

            let mut buff = ModSpec::new(ent_handle(10), 1, buff_cls);
            buff.ability_level = 4;
            buff.duration = 18.0;
            buff.stack_count = 180;
            buff.caster_handle = Some(ent_handle(10));
            buff.ability_handle = Some(link_h);
            demo.modifiers.push(buff);

            let mut debuff = ModSpec::new(ent_handle(11), 2, debuff_cls);
            debuff.ability_level = 4;
            debuff.duration = 18.0;
            debuff.stack_count = 180;
            debuff.caster_handle = Some(ent_handle(10));
            debuff.ability_handle = Some(link_h);
            demo.modifiers.push(debuff);
        }

        // Advance one tick so caster talents are populated.
        demo.extra_ticks.push(ExtraTick {
            server_tick: demo.base_server_tick + 1,
            ops: Vec::new(),
            msgs: Vec::new(),
        });

        let replay = convert_and_validate(demo.build());
        let last = replay.snapshots.len() - 1;
        let razor = unit_by_index(&replay, last, 10);
        let victim = unit_by_index(&replay, last, 11);
        (razor.attack_speed, victim.attack_speed)
    };

    let (base_razor_as, base_victim_as) = run(false);
    let (linked_razor_as, linked_victim_as) = run(true);
    assert_eq!(
        linked_razor_as,
        base_razor_as + Fixed::from_int(180),
        "Razor with L25 Static Link talent and 180 stacks must gain +180 AS \
         (base={base_razor_as}, got={linked_razor_as})"
    );
    assert_eq!(
        linked_victim_as,
        base_victim_as - Fixed::from_int(180),
        "Static Link debuff victim under L25 talent must lose 180 AS \
         (base={base_victim_as}, got={linked_victim_as})"
    );
}

/// `DC-025`: Marci's level-3 Unleash Flurry (`+1150` attack speed) exceeds both the normal `700`
/// cap and the converter's arbitrary `1000` cap, and `attack_time` must reflect the uncapped
/// attack speed rather than re-clamping to `700` inside `dotaoss_core::attack_duration`.
#[test]
#[ignore = "pv3 RED: Marci Unleash Flurry caps attack_speed at 1000 and clamps attack_time at 700 AS"]
fn marci_unleash_flurry_exceeds_caps_for_both_attack_speed_and_attack_time() {
    let mut demo = SyntheticDemo::new(HERO_MARCI, HERO_LINA);
    demo.rad_hero.level = 18;
    demo.rad_hero.agility = 60.0;

    let unleash_h = demo.give_rad_ability(40, "marci_unleash", 3);

    let flurry_cls = demo.add_modifier_name("modifier_marci_unleash_flurry");
    let mut flurry = ModSpec::new(ent_handle(10), 1, flurry_cls);
    flurry.ability_level = 3;
    flurry.duration = 18.0;
    flurry.stack_count = 5;
    flurry.caster_handle = Some(ent_handle(10));
    flurry.ability_handle = Some(unleash_h);
    demo.modifiers.push(flurry);

    let replay = convert_and_validate(demo.build());
    let marci = unit_by_index(&replay, 0, 10);
    assert!(
        marci.attack_speed > Fixed::from_int(1_000),
        "Lv3 Unleash Flurry (+1150 AS) must exceed 1000 AS, got {}",
        marci.attack_speed
    );
    assert!(
        marci.attack_time.millis() < 200,
        "Lv3 Unleash Flurry attack_time must not clamp back to 700 AS (242 ms); \
         got {} ms at {} AS",
        marci.attack_time.millis(),
        marci.attack_speed
    );
}

/// `DC-026`: Gem of True Sight's passive 900-unit True Sight radius widens with AoE bonus items
/// such as Gleipnir (`item_gungir`, `+60` AoE -> `960`), matching `dotaoss_world`.
/// `derived_stats.rs` hardcodes `if has_active_gem { 900 }`.
#[test]
#[ignore = "pv3 RED: Gem of True Sight radius ignores AoE bonus items in derived_stats"]
fn gem_of_true_sight_radius_widens_with_aoe_bonus_items() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.give_rad_item(50, 0, "item_gem");
    demo.give_rad_item(51, 1, "item_gungir");

    let replay = convert_and_validate(demo.build());
    let lina = unit_by_index(&replay, 0, 10);
    assert_eq!(
        lina.true_sight_radius(),
        Some(Fixed::from_int(960)),
        "Gem of True Sight (900) + Gleipnir (+60 AoE) must project true_sight_radius=960, \
         got {:?}",
        lina.true_sight_radius()
    );
}

/// `DC-027`: Harmonizer (`item_harmonizer`) scales its per-ready-spell mana cost reduction by
/// Dormant Curio artifact potency (`+30%`, `7% -> 9.1%` per ready spell) when crafted at level 2.
/// `mana_costs.rs::harmonizer_cut` ignores artifact potency.
#[test]
#[ignore = "pv3 RED: Harmonizer mana cost reduction ignores Dormant Curio artifact potency"]
fn harmonizer_dormant_curio_potency_increases_mana_cost_reduction() {
    let laguna_cost = |curio_level: i32| -> i32 {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.rad_hero.level = 18;
        let ds = demo.add_entity_name("lina_dragon_slave");
        let lsa = demo.add_entity_name("lina_light_strike_array");
        let laguna = demo.add_entity_name("lina_laguna_blade");

        let mut ab_ds = AbilitySpec::new(40, ds, 4);
        ab_ds.mana_cost = 145;
        let mut ab_lsa = AbilitySpec::new(41, lsa, 4);
        ab_lsa.mana_cost = 145;
        let mut ab_laguna = AbilitySpec::new(42, laguna, 3);
        ab_laguna.mana_cost = 450;
        demo.abilities.extend([ab_ds, ab_lsa, ab_laguna]);
        demo.rad_hero.abilities = vec![ent_handle(40), ent_handle(41), ent_handle(42)];

        let harm_name = demo.add_entity_name("item_harmonizer");
        let mut harm = ItemSpec::new(50, harm_name, 0);
        harm.level = curio_level;
        demo.items.push(harm);
        demo.rad_hero.items = vec![(16, ent_handle(50))];

        let harm_mod = demo.add_modifier_name("modifier_item_harmonizer");
        let mut m = ModSpec::new(ent_handle(10), 1, harm_mod);
        m.ability_level = curio_level;
        m.duration = -1.0;
        m.caster_handle = Some(ent_handle(10));
        m.ability_handle = Some(ent_handle(50));
        demo.modifiers.push(m);

        let replay = convert_and_validate(demo.build());
        let lina = unit_by_index(&replay, 0, 10);
        lina.abilities
            .iter()
            .find(|ab| ab.id == AbilityId::LAGUNA_BLADE)
            .and_then(|ab| ab.mana_cost())
            .expect("Laguna Blade mana_cost")
    };

    let normal = laguna_cost(1);
    let curio = laguna_cost(2);
    assert!(
        curio <= normal - 20,
        "Dormant Curio must boost 3-ready Harmonizer discount on 450-mana Laguna Blade from 21% \
         (~355) to 27.3% (~327); normal={normal}, curio={curio}"
    );
}

/// `DC-028`: Enchanter's Bauble (`item_enchanters_bauble`) scales its per-tier enchantment growth
/// (`enchantment_bonus_growth = 35`) by Dormant Curio potency (`130%` -> `45`) when upgraded.
/// `derived_stats.rs::carried_stats` hardcodes potency `100` in `enchantment_multiplier`.
#[test]
#[ignore = "pv3 RED: Enchanter's Bauble ignores Dormant Curio artifact potency in derived_stats"]
fn enchanters_bauble_dormant_curio_potency_scales_enchantment_growth() {
    let move_speed_at = |curio_level: i32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.rad_hero.move_speed = 310;

        let bauble_name = demo.add_entity_name("item_enchanters_bauble");
        let ench_name = demo.add_entity_name("item_enhancement_quickened");
        let mut bauble = ItemSpec::new(50, bauble_name, 0);
        bauble.level = curio_level;
        let mut ench = ItemSpec::new(51, ench_name, 0);
        ench.level = 3; // +30 flat MS
        demo.items.extend([bauble, ench]);
        demo.rad_hero.items = vec![(16, ent_handle(50)), (17, ent_handle(51))];

        let bauble_mod = demo.add_modifier_name("modifier_item_enchanters_bauble");
        let mut m = ModSpec::new(ent_handle(10), 1, bauble_mod);
        m.ability_level = curio_level;
        m.duration = -1.0;
        m.caster_handle = Some(ent_handle(10));
        m.ability_handle = Some(ent_handle(50));
        m.stack_count = 3; // bauble_rank = 4 (3 growth steps)
        demo.modifiers.push(m);

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).move_speed
    };

    let normal = move_speed_at(1);
    let curio = move_speed_at(2);
    assert!(
        curio >= normal + Fixed::from_int(8),
        "Dormant Curio Enchanter's Bauble at rank 4 must raise Quickened L3 MS from ~374 (215%) \
         to ~383 (245%); normal={normal:?}, curio={curio:?}"
    );
}

/// `DC-029`: Ceremonial Robe aura (`modifier_ceremonial_robe_aura`) scales its magic and status
/// resistance debuffs by Dormant Curio artifact potency (`130%`, `-10% -> -13%`) when crafted with
/// Dormant Curio. `scripted_modifiers.rs` passes `modifier.stacks` (`0`) instead of `130`.
#[test]
#[ignore = "pv3 RED: Ceremonial Robe aura ignores Dormant Curio artifact potency in scripted_modifiers"]
fn ceremonial_robe_aura_dormant_curio_potency_scales_resistance_debuffs() {
    let enemy_mr = |curio_level: i32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.dire_hero.intelligence = 0.0;

        let robe_name = demo.add_entity_name("item_ceremonial_robe");
        let mut robe = ItemSpec::new(50, robe_name, 0);
        robe.level = curio_level;
        demo.items.push(robe);
        demo.rad_hero.items = vec![(16, ent_handle(50))];

        let aura_cls = demo.add_modifier_name("modifier_ceremonial_robe_aura");
        let mut aura = ModSpec::new(ent_handle(11), 1, aura_cls);
        aura.ability_level = curio_level;
        aura.duration = -1.0;
        aura.caster_handle = Some(ent_handle(10));
        aura.ability_handle = Some(ent_handle(50));
        aura.aura = true;
        demo.modifiers.push(aura);

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 11).magic_resist
    };

    let normal = enemy_mr(1);
    let curio = enemy_mr(2);
    assert!(
        curio < normal - Fixed::from_ratio(1, 100),
        "Curio Ceremonial Robe (-13% MR) must reduce enemy MR more than normal (-10% MR); \
         normal={normal:?}, curio={curio:?}"
    );
}

/// `DC-030`: Storm Spirit's Aghanim's Shard active (`modifier_storm_spirit_electric_rave`) grants
/// `+40` attack speed while stacks remain, which `dotaoss_dem_convert` completely omits.
#[test]
#[ignore = "pv3 RED: Storm Spirit Electric Rave Shard attack speed bonus missing in derived_stats"]
fn storm_spirit_electric_rave_adds_shard_attack_speed_bonus() {
    let run = |with_rave: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_STORM_SPIRIT, HERO_ANTIMAGE);
        demo.rad_hero.agility = 40.0;

        let overload_h = demo.give_rad_ability(40, "storm_spirit_overload", 4);

        let shard_cls = demo.add_modifier_name("modifier_item_aghanims_shard");
        let mut shard = ModSpec::new(ent_handle(10), 1, shard_cls);
        shard.ability_level = 1;
        shard.duration = -1.0;
        shard.caster_handle = Some(ent_handle(10));
        demo.modifiers.push(shard);

        if with_rave {
            let rave_cls = demo.add_modifier_name("modifier_storm_spirit_electric_rave");
            let mut rave = ModSpec::new(ent_handle(10), 2, rave_cls);
            rave.ability_level = 4;
            rave.duration = 12.0;
            rave.stack_count = 3;
            rave.caster_handle = Some(ent_handle(10));
            rave.ability_handle = Some(overload_h);
            rave.has_shard = true;
            demo.modifiers.push(rave);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).attack_speed
    };

    let base_as = run(false);
    let rave_as = run(true);
    assert_eq!(
        rave_as,
        base_as + Fixed::from_int(40),
        "Electric Rave with 3 charges must grant +40 AS (base={base_as}, got={rave_as})"
    );
}

/// `DC-031`: Legion Commander's Moment of Courage counterattack buff
/// (`modifier_legion_commander_moment_of_courage_lifesteal`) grants `+1000` attack speed
/// (clamped to `700`), which `dotaoss_dem_convert` completely omits.
#[test]
#[ignore = "pv3 RED: Legion Commander Moment of Courage lifesteal +1000 AS missing in derived_stats"]
fn legion_commander_moment_of_courage_lifesteal_grants_bonus_attack_speed() {
    let mut demo = SyntheticDemo::new(HERO_LEGION_COMMANDER, HERO_ANTIMAGE);
    demo.rad_hero.agility = 25.0;

    let moc_h = demo.give_rad_ability(40, "legion_commander_moment_of_courage", 4);

    let moc_cls = demo.add_modifier_name("modifier_legion_commander_moment_of_courage_lifesteal");
    let mut moc = ModSpec::new(ent_handle(10), 1, moc_cls);
    moc.ability_level = 4;
    moc.duration = 5.0;
    moc.caster_handle = Some(ent_handle(10));
    moc.ability_handle = Some(moc_h);
    demo.modifiers.push(moc);

    let replay = convert_and_validate(demo.build());
    let lc = unit_by_index(&replay, 0, 10);
    assert!(
        lc.effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::MOMENT_OF_COURAGE_LIFESTEAL),
        "test setup must project active Moment of Courage lifesteal effect; effects={:?}",
        lc.effects
    );
    assert_eq!(
        lc.attack_speed,
        Fixed::from_int(700),
        "Moment of Courage lifesteal (+1000 AS) must hit 700 AS cap, got {}",
        lc.attack_speed
    );
}

/// `DC-032`: Bex & Bogg's Madness debuff (`modifier_bex_madness_debuff`) enforces a `600`-unit
/// minimum attack range on affected non-debuff-immune targets (`post_derive_bex_stats`), whereas
/// `dotaoss_dem_convert` only adds `+150` range (`150 + 150 = 300` on a melee hero).
#[test]
#[ignore = "pv3 RED: Bex Madness debuff 600 minimum attack range floor missing in derived_stats"]
fn bex_madness_debuff_enforces_600_minimum_attack_range_on_melee_targets() {
    let mut demo = SyntheticDemo::new(HERO_BEX, HERO_ANTIMAGE);
    demo.dire_hero.attack_range = Some(150);
    let madness_h = demo.give_rad_ability(40, "bex_madness", 1);

    let debuff_cls = demo.add_modifier_name("modifier_bex_madness_debuff");
    let mut debuff = ModSpec::new(ent_handle(11), 1, debuff_cls);
    debuff.ability_level = 1;
    debuff.duration = 3.0;
    debuff.caster_handle = Some(ent_handle(10));
    debuff.ability_handle = Some(madness_h);
    demo.modifiers.push(debuff);

    let replay = convert_and_validate(demo.build());
    let am = unit_by_index(&replay, 0, 11);
    assert!(
        am.effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::BEX_MADNESS_DEBUFF),
        "test setup must project active Bex Madness debuff effect; effects={:?}",
        am.effects
    );
    assert_eq!(
        am.attack_range,
        Fixed::from_int(600),
        "Melee Anti-Mage under Bex Madness debuff must have attack_range floored to 600, got {:?} \
         (as={}, ms={:?})",
        am.attack_range,
        am.attack_speed,
        am.move_speed
    );
}

/// `DC-033`: Pangolier's Rolling Thunder (`modifier_pangolier_gyroshell`) grants `+80%` magic
/// resistance in `dotaoss_core::heroes::pangolier::stats::gyroshell`, but `HAND_LISTED` in
/// `scripted_modifiers.rs` shadows its stat table and only overrides `settled_pace`.
#[test]
#[ignore = "pv3 RED: modifier_pangolier_gyroshell in HAND_LISTED drops +80% magic resistance"]
fn pangolier_rolling_thunder_grants_80_pct_magic_resistance() {
    let mut demo = SyntheticDemo::new(HERO_PANGOLIER, HERO_LINA);
    demo.rad_hero.intelligence = 0.0;
    let gyro_h = demo.give_rad_ability(40, "pangolier_gyroshell", 1);

    let gyro_cls = demo.add_modifier_name("modifier_pangolier_gyroshell");
    let mut gyro = ModSpec::new(ent_handle(10), 1, gyro_cls);
    gyro.ability_level = 1;
    gyro.duration = 10.0;
    gyro.caster_handle = Some(ent_handle(10));
    gyro.ability_handle = Some(gyro_h);
    demo.modifiers.push(gyro);

    let replay = convert_and_validate(demo.build());
    let pango = unit_by_index(&replay, 0, 10);
    // Base 25% MR + 80% Rolling Thunder MR = 1 - 0.75 * 0.20 = 0.85 (85%).
    assert!(
        pango.magic_resist >= Fixed::from_ratio(80, 100),
        "Pangolier in Rolling Thunder must gain +80% MR (~0.85 total), got {:?}",
        pango.magic_resist
    );
}

/// `DC-034`: On-hit corruption armor debuffs (`modifier_blight_stone_buff` `-2` and
/// `modifier_desolator_buff` `-6`) do not stack in Dota 2 or `dotaoss_world`
/// (`effective_blight_armor_cut` takes `max = 6`), whereas `scripted_modifiers.rs` subtracts every
/// `CataloguedModifier::Hit` armor reduction additively (`-8`).
#[test]
#[ignore = "pv3 RED: Blight Stone and Desolator armor debuffs stack additively instead of taking max"]
fn blight_stone_and_desolator_armor_debuffs_do_not_stack() {
    let armor_under = |with_blight: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
        demo.dire_hero.agility = 60.0;
        let deso_h = demo.give_rad_item(50, 0, "item_desolator");
        let blight_h = demo.give_rad_item(51, 1, "item_blight_stone");

        let deso_cls = demo.add_modifier_name("modifier_desolator_buff");
        let mut deso = ModSpec::new(ent_handle(11), 1, deso_cls);
        deso.caster_handle = Some(ent_handle(10));
        deso.ability_handle = Some(deso_h);
        demo.modifiers.push(deso);

        if with_blight {
            let blight_cls = demo.add_modifier_name("modifier_blight_stone_buff");
            let mut blight = ModSpec::new(ent_handle(11), 2, blight_cls);
            blight.caster_handle = Some(ent_handle(10));
            blight.ability_handle = Some(blight_h);
            demo.modifiers.push(blight);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 11).armor
    };

    let deso_only = armor_under(false);
    let deso_plus_blight = armor_under(true);
    assert_eq!(
        deso_plus_blight, deso_only,
        "Blight Stone (-2) must not stack on top of Desolator (-6); \
         deso_only={deso_only:?}, deso_plus_blight={deso_plus_blight:?}"
    );
}

/// `DC-035`: Multiple Techies Proximity Mine burn debuffs (`modifier_techies_land_mine_burn`,
/// `-12%/-16%/-20%` MR per mine) stack independently in Dota 2, whereas `scripted_modifiers.rs`
/// deduplicates `PROXIMITY_MINE_BURN` via `alone = true` and drops the 2nd+ mine's MR reduction.
#[test]
#[ignore = "pv3 RED: multiple Techies Proximity Mine burn debuffs fail to stack magic resist reduction"]
fn multiple_techies_proximity_mine_burn_debuffs_stack_magic_resist_reduction() {
    let enemy_mr = |mine_count: i32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_TECHIES, HERO_ANTIMAGE);
        demo.dire_hero.intelligence = 0.0;
        let mine_h = demo.give_rad_ability(40, "techies_land_mines", 2);
        let burn_cls = demo.add_modifier_name("modifier_techies_land_mine_burn");

        for i in 0..mine_count {
            let mut burn = ModSpec::new(ent_handle(11), i + 1, burn_cls);
            burn.ability_level = 2; // -16% MR per mine
            burn.duration = 4.0;
            burn.caster_handle = Some(ent_handle(10));
            burn.ability_handle = Some(mine_h);
            demo.modifiers.push(burn);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 11).magic_resist
    };

    let one_mine = enemy_mr(1);
    let two_mines = enemy_mr(2);
    // Base 25%: 1 mine (-16%) -> 1 - 0.75 * 1.16 = 0.13; 2 mines -> 1 - 0.75 * 1.16^2 = -0.0092.
    assert!(
        two_mines < one_mine - Fixed::from_ratio(10, 100),
        "Two Lv2 Proximity Mine burns (-16% each) must stack multiplicatively below one mine; \
         one_mine={one_mine:?}, two_mines={two_mines:?}"
    );
}
