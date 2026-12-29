//! Failing converter parity contracts for derived stats, barriers, vision, orders, and effects.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EffectId, Fixed, ItemSlot, Order, RecordedOrder, UnitKind};

fn unit_by_index(replay: &DecodedDemo, snap_idx: usize, ent_idx: u32) -> &dotaoss_proto::UnitView {
    replay.snapshots[snap_idx]
        .units
        .iter()
        .find(|u| u.id.index() == ent_idx)
        .unwrap_or_else(|| panic!("expected entity {ent_idx} in snapshot {snap_idx}"))
}

#[test]
fn tormentor_armor_respects_min_armor_floor_of_zero() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let mut tormentor = NpcSpec::new(25, CLS_TORMENTOR, TEAM_NEUTRAL, (0.0, 0.0));
    tormentor.hp = 1;
    tormentor.max_hp = 1;
    demo.npcs.push(tormentor);

    let tormentor_h = Handle::new(25, 1).raw();
    let rad_h = Handle::new(10, 1).raw();
    let amp_mod = demo.add_modifier_name("modifier_slardar_amplify_damage");
    let deso_mod = demo.add_modifier_name("modifier_desolator_buff");
    let deso_item = demo.give_rad_item(60, 0, "item_desolator");

    // Tormentor base armor is 20 with `min_armor = Some(0)`. Level 3 Corrosive Haze (-20)
    // plus Desolator (-6) would drive armor to -6 unless clamped to the floor.
    let mut m1 = ModSpec::new(tormentor_h, 0, amp_mod);
    m1.ability_level = 3;
    m1.caster_handle = Some(rad_h);
    let mut m2 = ModSpec::new(tormentor_h, 1, deso_mod);
    m2.caster_handle = Some(rad_h);
    m2.ability_handle = Some(deso_item);
    demo.modifiers.extend([m1, m2]);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 25);
    assert_eq!(unit.kind, UnitKind::Tormentor);
    assert!(
        unit.armor >= Fixed::ZERO,
        "Tormentor has `min_armor = Some(0)` in `dotaoss_core::objective::TORMENTOR`; got armor {:?}",
        unit.armor
    );
}

#[test]
fn riki_smoke_screen_shard_armor_reduction_is_blocked_by_debuff_immunity() {
    let run = |with_smoke: bool| {
        let mut demo = SyntheticDemo::new(HERO_RIKI, HERO_LINA);
        let smoke_ab = demo.give_rad_ability(50, "riki_smoke_screen", 4);
        let bkb_item = demo.give_dire_item(60, 0, "item_black_king_bar");
        demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_MAGIC_IMMUNE;

        let rad_h = Handle::new(10, 1).raw();
        let dire_h = Handle::new(11, 1).raw();
        let shard_mod = demo.add_modifier_name("modifier_item_aghanims_shard");
        let bkb_mod = demo.add_modifier_name("modifier_black_king_bar_immune");
        let smoke_mod = demo.add_modifier_name("modifier_riki_smoke_screen");

        let mut riki_shard = ModSpec::new(rad_h, 0, shard_mod);
        riki_shard.caster_handle = Some(rad_h);
        riki_shard.duration = -1.0;

        let mut lina_bkb = ModSpec::new(dire_h, 0, bkb_mod);
        lina_bkb.caster_handle = Some(dire_h);
        lina_bkb.ability_handle = Some(bkb_item);
        demo.modifiers.extend([riki_shard, lina_bkb]);

        if with_smoke {
            let mut smoke = ModSpec::new(dire_h, 1, smoke_mod);
            smoke.ability_level = 4;
            smoke.caster_handle = Some(rad_h);
            smoke.ability_handle = Some(smoke_ab);
            smoke.has_shard = true;
            demo.modifiers.push(smoke);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 11).armor
    };

    let without_smoke = run(false);
    let with_smoke = run(true);
    assert_eq!(
        with_smoke, without_smoke,
        "Riki Smoke Screen does not pierce debuff immunity; BKB-immune target armor must stay \
         {without_smoke:?}, got {with_smoke:?}"
    );
}

#[test]
fn viper_own_nethertoxin_aura_does_not_slow_vipers_attack_speed() {
    let run = |with_self_toxin: bool| {
        let mut demo = SyntheticDemo::new(HERO_VIPER, HERO_LINA);
        let toxin_ab = demo.give_rad_ability(50, "viper_nethertoxin", 4);
        let rad_h = Handle::new(10, 1).raw();
        let scepter_mod = demo.add_modifier_name("modifier_item_ultimate_scepter_consumed");
        let toxin_mod = demo.add_modifier_name("modifier_viper_nethertoxin");

        let mut scepter = ModSpec::new(rad_h, 0, scepter_mod);
        scepter.caster_handle = Some(rad_h);
        scepter.duration = -1.0;
        demo.modifiers.push(scepter);

        if with_self_toxin {
            let mut toxin = ModSpec::new(rad_h, 1, toxin_mod);
            toxin.ability_level = 4;
            toxin.caster_handle = Some(rad_h);
            toxin.ability_handle = Some(toxin_ab);
            toxin.aura = true;
            toxin.has_scepter = true;
            demo.modifiers.push(toxin);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).attack_speed
    };

    let baseline = run(false);
    let in_own_toxin = run(true);
    assert_eq!(
        in_own_toxin, baseline,
        "Viper's own Scepter Nethertoxin aura must not apply enemy attack_slow to Viper; expected \
         attack_speed {baseline}, got {in_own_toxin}"
    );
}

#[test]
fn broodmother_insatiable_hunger_level_25_talent_reduces_base_attack_time() {
    let mut demo = SyntheticDemo::new(HERO_BROODMOTHER, HERO_LINA);
    demo.rad_hero.level = 25;
    let hunger_ab = demo.give_rad_ability(50, "broodmother_insatiable_hunger", 4);
    demo.give_rad_ability(51, "special_bonus_unique_broodmother_1", 1);

    let rad_h = Handle::new(10, 1).raw();
    let hunger_mod = demo.add_modifier_name("modifier_broodmother_insatiable_hunger");
    let mut m = ModSpec::new(rad_h, 0, hunger_mod);
    m.ability_level = 4;
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(hunger_ab);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let snap = replay.snapshots.len() - 1;
    let unit = unit_by_index(&replay, snap, 10);
    assert!(
        replay.snapshots[snap]
            .talents
            .iter()
            .any(|t| t.learned.bits != 0),
        "expected Broodmother's level-25 talent to be parsed before asserting BAT"
    );
    // Broodmother base BAT is 1700 ms; talent `special_bonus_unique_broodmother_1` cuts 150 ms -> 1550 ms.
    let expected_ms = dotaoss_core::attack_duration(1550, unit.attack_speed);
    assert_eq!(
        unit.attack_time.millis(),
        expected_ms,
        "Broodmother Insatiable Hunger with level-25 BAT talent must use 1.55s BAT (expected \
         {expected_ms} ms at AS {}), got {} ms",
        unit.attack_speed,
        unit.attack_time.millis()
    );
}

#[test]
fn queen_of_pain_shadow_strike_buff_does_not_unconditionally_add_attack_speed() {
    let run = |with_buff: bool| {
        let mut demo = SyntheticDemo::new(HERO_QUEEN_OF_PAIN, HERO_LINA);
        let strike_ab = demo.give_rad_ability(50, "queenofpain_shadow_strike", 4);
        demo.give_rad_ability(51, "special_bonus_unique_queen_of_pain_1", 1);

        if with_buff {
            let rad_h = Handle::new(10, 1).raw();
            let buff_mod = demo.add_modifier_name("modifier_queenofpain_shadow_strike_buff");
            let mut m = ModSpec::new(rad_h, 0, buff_mod);
            m.ability_level = 4;
            m.duration = -1.0;
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(strike_ab);
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        let snap = replay.snapshots.len() - 1;
        assert!(
            replay.snapshots[snap]
                .talents
                .iter()
                .any(|t| t.learned.bits != 0),
            "expected Queen of Pain talent to be parsed"
        );
        unit_by_index(&replay, snap, 10).attack_speed
    };

    let baseline = run(false);
    let with_permanent_buff = run(true);
    assert_eq!(
        with_permanent_buff, baseline,
        "modifier_queenofpain_shadow_strike_buff is a permanent target-conditional tracker and \
         must not add +35 baseline attack speed (expected {baseline}, got {with_permanent_buff})"
    );
}

#[test]
fn troll_warlord_switch_stance_armor_scales_with_total_armor_pct() {
    let run = |with_mandible: bool| {
        let mut demo = SyntheticDemo::new(HERO_TROLL_WARLORD, HERO_LINA);
        demo.rad_hero.agility = 100.0;
        demo.give_rad_ability(50, "troll_warlord_switch_stance", 1);
        let mandible_item = demo.give_rad_item(60, 0, "item_metamorphic_mandible");

        if with_mandible {
            let rad_h = Handle::new(10, 1).raw();
            let mand_mod = demo.add_modifier_name("modifier_metamorphic_mandible_active");
            let mut m = ModSpec::new(rad_h, 0, mand_mod);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(mandible_item);
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).armor
    };

    let full_armor = run(false);
    let mandible_armor = run(true);
    // Metamorphic Mandible applies `total_armor_pct = -30%` to ALL armor including Switch Stance.
    let expected = full_armor.scale_pct(70);
    let diff = (mandible_armor.raw - expected.raw).abs();
    assert!(
        diff <= 16,
        "Switch Stance armor must be scaled by total_armor_pct (-30%): unscaled={full_armor:?}, \
         expected 70%={expected:?}, got {mandible_armor:?}"
    );
}

#[test]
fn winter_wyvern_arctic_burn_flight_sets_attack_point_to_100ms() {
    let mut demo = SyntheticDemo::new(HERO_WINTER_WYVERN, HERO_LINA);
    let burn_ab = demo.give_rad_ability(50, "winter_wyvern_arctic_burn", 4);
    let rad_h = Handle::new(10, 1).raw();
    let flight_mod = demo.add_modifier_name("modifier_winter_wyvern_arctic_burn_flight");
    let mut m = ModSpec::new(rad_h, 0, flight_mod);
    m.ability_level = 4;
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(burn_ab);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 10);
    let expected_ms = dotaoss_core::attack_duration(100, unit.attack_speed);
    assert_eq!(
        unit.attack_point.millis(),
        expected_ms,
        "Arctic Burn flight overrides base attack_point to 100 ms (expected {expected_ms} ms at \
         AS {}), got {} ms",
        unit.attack_speed,
        unit.attack_point.millis()
    );
}

#[test]
fn nyx_assassin_vendetta_reduces_attack_point_by_animation_bonus() {
    let mut demo = SyntheticDemo::new(HERO_NYX_ASSASSIN, HERO_LINA);
    let vend_ab = demo.give_rad_ability(50, "nyx_assassin_vendetta", 3);
    let rad_h = Handle::new(10, 1).raw();
    let vend_mod = demo.add_modifier_name("modifier_nyx_assassin_vendetta");
    let mut m = ModSpec::new(rad_h, 0, vend_mod);
    m.ability_level = 3;
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(vend_ab);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 10);
    let base_pt = dotaoss_core::hero_def(dotaoss_proto::HeroId::NYX_ASSASSIN)
        .expect("nyx hero def")
        .unit
        .attack_point;
    let reduced_pt = base_pt * 30 / 100; // Vendetta `attack_animation_bonus = 70%`
    let expected_ms = dotaoss_core::attack_duration(reduced_pt, unit.attack_speed);
    assert_eq!(
        unit.attack_point.millis(),
        expected_ms,
        "Nyx Vendetta reduces attack_point by 70% (expected {expected_ms} ms at AS {}), got {} ms",
        unit.attack_speed,
        unit.attack_point.millis()
    );
}

#[test]
fn nyx_assassin_burrow_adds_cast_range_bonus_and_multiplies_scarab_metabolism_speed() {
    let run = |burrowed: bool| {
        let mut demo = SyntheticDemo::new(HERO_NYX_ASSASSIN, HERO_LINA);
        demo.give_rad_ability(50, "nyx_assassin_impale", 4);
        let burrow_ab = demo.give_rad_ability(51, "nyx_assassin_burrow", 1);
        let scarab_ab = demo.give_rad_ability(52, "nyx_assassin_scarab_metabolism", 1);

        let rad_h = Handle::new(10, 1).raw();
        let scarab_mod = demo.add_modifier_name("modifier_nyx_assassin_scarab_metabolism");
        let burrow_mod = demo.add_modifier_name("modifier_nyx_assassin_burrow");

        let mut scarab = ModSpec::new(rad_h, 0, scarab_mod);
        scarab.caster_handle = Some(rad_h);
        scarab.ability_handle = Some(scarab_ab);
        scarab.duration = -1.0;
        demo.modifiers.push(scarab);

        if burrowed {
            let mut burrow = ModSpec::new(rad_h, 1, burrow_mod);
            burrow.caster_handle = Some(rad_h);
            burrow.ability_handle = Some(burrow_ab);
            burrow.duration = -1.0;
            demo.modifiers.push(burrow);
        }

        let replay = convert_and_validate(demo.build());
        let unit = unit_by_index(&replay, 0, 10);
        let impale_range = unit
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::NYX_IMPALE)
            .expect("impale ability")
            .range()
            .expect("impale range");
        (impale_range, unit.move_speed)
    };

    let (unburrowed_range, unburrowed_ms) = run(false);
    let (burrowed_range, burrowed_ms) = run(true);
    let expected_range = unburrowed_range + 400;
    assert_eq!(
        burrowed_range, expected_range,
        "Nyx Burrow grants +400 cast range to Impale (unburrowed={unburrowed_range:?}, expected \
         {expected_range:?}, got {burrowed_range:?})"
    );
    assert!(
        burrowed_ms > unburrowed_ms,
        "Nyx Burrow applies 3x scarab_metabolism_multiplier to move_speed \
         (unburrowed={unburrowed_ms:?}, burrowed={burrowed_ms:?})"
    );
}

#[test]
fn nyx_assassin_burrow_scarab_metabolism_scales_before_percentage_speed() {
    let run = |burrowed: bool| {
        let mut demo = SyntheticDemo::new(HERO_NYX_ASSASSIN, HERO_LINA);
        demo.rad_hero.level = 14;
        demo.rad_hero.move_speed = 310;
        let burrow_ab = demo.give_rad_ability(51, "nyx_assassin_burrow", 1);
        let scarab_ab = demo.give_rad_ability(52, "nyx_assassin_scarab_metabolism", 1);
        let smoke_item = demo.give_rad_item(53, 0, "item_smoke_of_deceit");

        let rad_h = Handle::new(10, 1).raw();
        let scarab_mod = demo.add_modifier_name("modifier_nyx_assassin_scarab_metabolism");
        let burrow_mod = demo.add_modifier_name("modifier_nyx_assassin_burrow");
        let smoke_mod = demo.add_modifier_name("modifier_smoke_of_deceit");

        let mut scarab = ModSpec::new(rad_h, 0, scarab_mod);
        scarab.caster_handle = Some(rad_h);
        scarab.ability_handle = Some(scarab_ab);
        scarab.duration = -1.0;
        demo.modifiers.push(scarab);

        let mut smoke = ModSpec::new(rad_h, 1, smoke_mod);
        smoke.caster_handle = Some(rad_h);
        smoke.ability_handle = Some(smoke_item);
        smoke.duration = 45.0;
        demo.modifiers.push(smoke);

        if burrowed {
            let mut burrow = ModSpec::new(rad_h, 2, burrow_mod);
            burrow.caster_handle = Some(rad_h);
            burrow.ability_handle = Some(burrow_ab);
            burrow.duration = -1.0;
            demo.modifiers.push(burrow);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).move_speed
    };

    // Level 14 Nyx: base 310 + Scarab (5 + 14 = 19) = 329; under Smoke (+25%) = 411.25.
    // Burrowed (3x Scarab = 57): (310 + 57) * 1.25 = 458.75 (not 411.25 + 38 = 449.25).
    assert_eq!(
        run(false),
        Fixed::from_ratio(41125, 100),
        "sanity: standing level 14 Nyx under Smoke must move at 411.25"
    );
    assert_eq!(
        run(true),
        Fixed::from_ratio(45875, 100),
        "burrowed level 14 Nyx under Smoke must scale 3x Scarab flat speed by +25% to 458.75"
    );
}

#[test]
fn tiny_insurmountable_slow_resistance_scales_enemy_attack_speed_slows() {
    let run = |with_aura: bool| {
        let mut demo = SyntheticDemo::new(HERO_TINY, HERO_LINA);
        demo.rad_hero.strength = 100.0;
        demo.give_rad_ability(50, "tiny_insurmountable", 1);
        let shiva_item = demo.give_dire_item(60, 0, "item_shivas_guard");

        if with_aura {
            let rad_h = Handle::new(10, 1).raw();
            let dire_h = Handle::new(11, 1).raw();
            let aura_mod = demo.add_modifier_name("modifier_item_shivas_guard_aura");
            let mut m = ModSpec::new(rad_h, 0, aura_mod);
            m.caster_handle = Some(dire_h);
            m.ability_handle = Some(shiva_item);
            m.aura = true;
            demo.modifiers.push(m);
        }

        let replay = convert_and_validate(demo.build());
        unit_by_index(&replay, 0, 10).attack_speed
    };

    let baseline = run(false);
    let slowed = run(true);
    let full_shiva_slow = dotaoss_core::ITEMS
        .iter()
        .find(|def| def.key == "item_shivas_guard")
        .expect("shivas guard")
        .value_int("aura_attack_speed")
        .abs();
    let observed_slow = baseline - slowed;
    let slow_resist_per_str = dotaoss_core::heroes::tiny::data::TINY_INSURMOUNTABLE_V
        .str_to_slow_resist_pct
        .first()
        .int();
    let keep_bp = dotaoss_core::rules::NOMINAL_BP - 100 * slow_resist_per_str;
    let expected_slow =
        Fixed::from_int(full_shiva_slow).mul_ratio(keep_bp, dotaoss_core::rules::NOMINAL_BP);
    assert_eq!(
        observed_slow, expected_slow,
        "Tiny with 100 STR and Insurmountable must resist 15% of enemy Shiva's Guard \
         -{full_shiva_slow} AS slow to -{expected_slow} (got -{observed_slow}, \
         baseline={baseline}, slowed={slowed})"
    );
}

#[test]
fn pangolier_shield_crash_barrier_maximum_preserves_initial_multi_hero_shield() {
    let mut demo = SyntheticDemo::new(HERO_PANGOLIER, HERO_LINA);
    let crash_ab = demo.give_rad_ability(50, "pangolier_shield_crash", 4);
    let rad_h = Handle::new(10, 1).raw();
    let buff_mod = demo.add_modifier_name("modifier_pangolier_shield_crash_buff");

    // Level 4 Shield Crash grants 240 shield per hero hit -> 3 heroes = 720 initial shield.
    let mut initial = ModSpec::new(rad_h, 0, buff_mod);
    initial.ability_level = 4;
    initial.caster_handle = Some(rad_h);
    initial.ability_handle = Some(crash_ab);
    initial.armor = Some(720);
    demo.modifiers.push(initial);

    let mut damaged = initial;
    damaged.armor = Some(500);
    let damaged_blob = damaged.encode();
    let update = update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&damaged_blob))]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(SVC_UPDATE_STRING_TABLE, update)],
    });

    let replay = convert_and_validate(demo.build());
    let b1 = unit_by_index(&replay, 0, 10)
        .barriers
        .first()
        .expect("barrier on tick 1");
    assert_eq!((b1.remaining, b1.maximum), (720, 720));

    let b2 = unit_by_index(&replay, 1, 10)
        .barriers
        .first()
        .expect("barrier on tick 2");
    assert_eq!(b2.remaining, 500);
    assert_eq!(
        b2.maximum, 720,
        "after absorbing 220 damage from a 3-hero 720 Shield Crash barrier, maximum must remain \
         720 rather than shrinking to {}",
        b2.maximum
    );
}

#[test]
#[ignore = "pv3 RED: Courier inside Roshan pit does not apply pit_vision blindness"]
fn courier_inside_roshan_pit_reports_zero_vision_radius() {
    // World point (12000, 6550) lies strictly inside `DOTA_BOSS_ZONES[0]`.
    // Source 2 coordinates are world coordinates minus MAP_ORIGIN_OFFSET (9216.0).
    let world_pt = dotaoss_proto::Vec2::from_ints(12000, 6550);
    assert!(dotaoss_core::DOTA_BOSS_ZONES[0].contains(world_pt));

    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let mut courier = NpcSpec::new(
        25,
        CLS_COURIER,
        TEAM_RADIANT,
        (12000.0 - 9216.0, 6550.0 - 9216.0),
    );
    courier.owner_handle = Handle::new(10, 1).raw();
    courier.player_id = 0;
    courier.vision = Some((200, 200));
    demo.npcs.push(courier);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 25);
    assert_eq!(unit.kind, UnitKind::Courier);
    assert_eq!(
        unit.vision_radius(),
        Some(Fixed::ZERO),
        "Courier is pit_blind inside Roshan's pit and must report vision_radius = 0; got {:?}",
        unit.vision_radius()
    );
}

#[test]
fn comes_and_goes_sub_ability_cast_is_not_dropped_when_hidden_on_prior_tick() {
    let mut demo = SyntheticDemo::new(HERO_KUNKKA, HERO_LINA);
    demo.give_rad_ability(50, "kunkka_x_marks_the_spot", 4);
    demo.give_rad_hidden_ability(51, "kunkka_return", 4);

    // Tick 2: `kunkka_return` unhides on the same tick the player casts it (`CAST_NO_TARGET`).
    let order = encode_order_cast_no_target(5, 10, 51);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            51,
            vec![(ABILITY_HIDDEN, Val::Bool(false))],
        )],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, order)],
    });

    let replay = convert_and_validate(demo.build());
    let has_cast = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                unit,
                order: Order::Cast { .. },
                ..
            } if unit.is_none() || unit.is_some_and(|u| u.index() == 10)
        )
    });
    assert!(
        has_cast,
        "CAST_NO_TARGET on kunkka_return when unhiding on the cast tick must emit Order::Cast; \
         got orders {:?}",
        replay.orders
    );
}

#[test]
#[ignore = "pv3 RED: SELL_ITEM on courier item with empty units list is silently dropped"]
fn sell_item_on_courier_with_empty_units_list_is_not_dropped() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let item_name = demo.add_entity_name("item_branches");
    demo.items.push(ItemSpec::new(60, item_name, 0));
    let item_h = Handle::new(60, 1).raw();

    // Place Radiant courier at Radiant fountain holding `item_branches` in slot 0.
    let mut courier = NpcSpec::new(25, CLS_COURIER, TEAM_RADIANT, (-7000.0, -6600.0));
    courier.owner_handle = Handle::new(10, 1).raw();
    courier.player_id = 0;
    courier.items.push((0, item_h));
    demo.npcs.push(courier);

    // Source 2 encodes right-click sell of a courier item with empty `units = []`.
    let sell = encode_order_sell_item(5, &[], 60);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_SPECTATOR_UNIT_ORDERS, sell)],
    });

    let replay = convert_and_validate(demo.build());
    let has_sell = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Sell { slot },
                ..
            } if slot == ItemSlot::new(0).expect("slot 0")
        )
    });
    assert!(
        has_sell,
        "SELL_ITEM with empty units list targeting a courier-held item must emit Order::Sell; \
         got orders {:?}",
        replay.orders
    );
}

#[test]
fn skywrath_shard_stack_burst_does_not_evict_higher_id_effects() {
    let mut demo = SyntheticDemo::new(HERO_SKYWRATH_MAGE, HERO_LINA);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let scion_mod = demo.add_modifier_name("modifier_skywrath_mage_shard_bonus");
    let amp_mod = demo.add_modifier_name("modifier_slardar_amplify_damage");

    // 132 live SHIELD_OF_THE_SCION_STACK (EffectId 310) instances overflow MAX_EFFECTS_PER_UNIT (130).
    for i in 0..132 {
        let mut m = ModSpec::new(rad_h, i, scion_mod);
        m.caster_handle = Some(rad_h);
        m.duration = 25.0;
        demo.modifiers.push(m);
    }
    // AMPLIFY_DAMAGE has EffectId 541 (> 310), so BTreeMap order puts it past index 130.
    let mut amp = ModSpec::new(rad_h, 200, amp_mod);
    amp.ability_level = 3;
    amp.caster_handle = Some(dire_h);
    demo.modifiers.push(amp);

    let replay = convert_and_validate(demo.build());
    let unit = unit_by_index(&replay, 0, 10);
    assert!(
        unit.effects
            .iter()
            .any(|e| e.id == EffectId::SLARDAR_AMPLIFY_DAMAGE),
        "burst of 132 SHIELD_OF_THE_SCION_STACK instances must not evict unrelated higher-ID \
         effects like SLARDAR_AMPLIFY_DAMAGE (projected {} effects, unique IDs: {:?})",
        unit.effects.len(),
        unit.effects
            .iter()
            .map(|e| e.id)
            .collect::<std::collections::BTreeSet<_>>()
    );
}
