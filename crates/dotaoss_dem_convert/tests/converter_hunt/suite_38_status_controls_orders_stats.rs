//! Converter parity RED tests (): Sniper active Take Aim bonus vision,
//! `TRAIN_ABILITY` learn-group resolution, Muerta learned Pierce the Veil ethereal disarm
//! exemption, Slark Shadow Dance concealed invisibility flag, Anti-Mage Persecutor wearer-mana
//! slow, non-piercing Reaper's Scythe effective controls under Debuff Immunity, allied Shard
//! Savage Roar effective controls, Meteor Hammer burn fallback without inflictor, Slardar puddle
//! water detection for Polliwog Charm, and Glimmer Cape re-fade flat speed gating.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, AbilitySlot, EffectId, Fixed, Order, RecordedOrder, StatusFlags};

/// `dotaoss_core::heroes::sniper::stats::take_aim_buff` grants `(Stat::Vision, bonus_vision)`
/// (`+500/+750/+1000/+1250`), which `dotaoss_world` adds directly to unit vision, whereas
/// `EffectStat::of_buff` has no `vision` field and silently drops `Stat::Vision` when
/// `derived_stats::scripted_modifiers::add_tabled` evaluates `modifier_sniper_take_aim_bonus`.
#[test]
#[ignore = "pv3 RED: EffectStat::of_buff drops Stat::Vision from Sniper active Take Aim"]
fn sniper_take_aim_active_adds_bonus_vision() {
    let build_case = |active_buff: bool| {
        let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_ANTIMAGE);
        demo.rad_hero.vision = Some((1800, 800));
        demo.rad_hero.attack_range = Some(550);
        let take_aim_h = demo.give_rad_ability(20, "sniper_take_aim", 4);
        if active_buff {
            let mod_cls = demo.add_modifier_name("modifier_sniper_take_aim_bonus");
            let rad_h = Handle::new(10, 1).raw();
            let mut m = ModSpec::new(rad_h, 0, mod_cls);
            m.ability_level = 4;
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(take_aim_h);
            demo.modifiers.push(m);
        }
        convert_and_validate(demo.build())
    };

    let base_replay = build_case(false);
    let base_sniper = base_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("baseline Radiant Sniper must exist");

    let active_replay = build_case(true);
    let sniper = active_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("active Radiant Sniper must exist");

    // Sanity: modifier is projected, baseline vision is 1800, and active Take Aim adds +300 range.
    assert!(
        sniper
            .effects
            .iter()
            .any(|e| e.id == EffectId::TAKE_AIM_BONUS),
        "sanity: Sniper must carry TAKE_AIM_BONUS; effects={:?}",
        sniper.effects
    );
    assert_eq!(
        base_sniper.vision_radius(),
        Some(Fixed::from_int(1800)),
        "sanity: baseline Sniper daytime vision must be 1800"
    );
    assert_eq!(
        sniper.attack_range - base_sniper.attack_range,
        Fixed::from_int(300),
        "sanity: rank-4 active Take Aim must add +300 active attack range"
    );

    // Rank-4 active Take Aim adds +1250 vision on top of 1800 daytime vision -> 3050.
    assert_eq!(
        sniper.vision_radius(),
        Some(Fixed::from_int(1800 + 1250)),
        "active rank-4 Take Aim must add +1250 bonus vision (1800 -> 3050)"
    );
}

/// When a player issues `DOTA_UNIT_ORDER_TRAIN_ABILITY` targeting a non-learnable sub-ability
/// belonging to a shared `learn_group` (such as Morphling clicking `morphling_morph_str` at
/// slot 4 instead of `morphling_morph_agi` at slot 3), `orders.rs` emits `Order::Learn` for the
/// non-learnable sub-ability slot (`learnable == Some(false)`), which admission rejects with
/// `CannotLearn` instead of resolving to the learnable group primary slot.
#[test]
#[ignore = "pv3 RED: orders.rs emits Order::Learn for non-learnable learn_group sub-ability slot instead of primary slot"]
fn train_ability_on_learn_group_sub_maps_to_primary_learnable_slot() {
    let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_ANTIMAGE);
    demo.rad_hero.ability_points = 1;
    demo.give_rad_ability(20, "morphling_waveform", 1);
    demo.give_rad_ability(21, "morphling_adaptive_strike_agi", 1);
    demo.give_rad_ability(22, "morphling_adaptive_strike_str", 1);
    demo.give_rad_ability(23, "morphling_morph_agi", 1);
    demo.give_rad_ability(24, "morphling_morph_str", 1);
    demo.give_rad_ability(25, "morphling_replicate", 0);

    // Target `morphling_morph_str` (entity 24, slot 4) with `TRAIN_ABILITY`.
    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 3,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_train_ability(5, 10, 24),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let morph = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Morphling must exist");

    // Sanity: slot 3 is ATTRIBUTE_SHIFT_AGI (learnable) and slot 4 is ATTRIBUTE_SHIFT_STR (not learnable).
    let slot3 = morph
        .abilities
        .get(3)
        .expect("sanity: Morphling must have slot 3");
    let slot4 = morph
        .abilities
        .get(4)
        .expect("sanity: Morphling must have slot 4");
    assert_eq!(slot3.id, AbilityId::ATTRIBUTE_SHIFT_AGI);
    assert_eq!(
        slot3.learnable(),
        Some(true),
        "sanity: primary slot ATTRIBUTE_SHIFT_AGI must be learnable"
    );
    assert_eq!(slot4.id, AbilityId::ATTRIBUTE_SHIFT_STR);
    assert_eq!(
        slot4.learnable(),
        Some(false),
        "sanity: sub-ability slot ATTRIBUTE_SHIFT_STR must not be directly learnable"
    );

    let learned_slots: Vec<AbilitySlot> = replay
        .orders
        .iter()
        .filter_map(|o| match o.order {
            RecordedOrder::Unit {
                order: Order::Learn { slot },
                ..
            } => Some(slot),
            _ => None,
        })
        .collect();
    assert_eq!(
        learned_slots,
        vec![AbilitySlot::of::<3>()],
        "TRAIN_ABILITY on ATTRIBUTE_SHIFT_STR must resolve through learn_group to primary slot 3 (ATTRIBUTE_SHIFT_AGI)"
    );
}

/// In `dotaoss_world`, a non-illusion, non-broken Muerta with learned `PIERCE_THE_VEIL` can
/// attack ethereal targets even without the active ultimate buff, so wearing Ghost Scepter
/// sets `StatusFlags::ETHEREAL` without `StatusFlags::DISARMED`. `compute_unit_status_bits`
/// only checks active `EffectId::PIERCE_THE_VEIL | SPECTRAL_SLUG_ETHEREAL`, falsely setting
/// `StatusFlags::DISARMED` on Muerta.
#[test]
#[ignore = "pv3 RED: compute_unit_status_bits disarms ethereal Muerta despite learned Pierce the Veil passive"]
fn muerta_with_learned_pierce_the_veil_under_ghost_form_not_disarmed() {
    let mut demo = SyntheticDemo::new(HERO_MUERTA, HERO_AXE);
    demo.give_rad_ability(20, "muerta_pierce_the_veil", 1);
    let ghost_cls = demo.add_modifier_name("modifier_ghost_state");
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();

    demo.rad_hero.state64 = S2_ATTACK_IMMUNE;
    demo.dire_hero.state64 = S2_ATTACK_IMMUNE;
    demo.modifiers.push(ModSpec::new(rad_h, 0, ghost_cls));
    demo.modifiers.push(ModSpec::new(dire_h, 1, ghost_cls));

    let replay = convert_and_validate(demo.build());
    let muerta = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Muerta must exist");
    let axe = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");

    // Sanity control: Axe under identical Ghost Form is both ETHEREAL and DISARMED.
    assert_ne!(
        axe.statuses.bits & StatusFlags::ETHEREAL,
        0,
        "sanity: Ghost Form Axe must set StatusFlags::ETHEREAL"
    );
    assert_ne!(
        axe.statuses.bits & StatusFlags::DISARMED,
        0,
        "sanity: Ghost Form Axe must set StatusFlags::DISARMED"
    );
    // Sanity: Muerta has learned Pierce the Veil (no active buff) and is ETHEREAL.
    assert!(
        muerta
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::PIERCE_THE_VEIL && a.level == Some(1)),
        "sanity: Muerta must have learned Pierce the Veil"
    );
    assert!(
        !muerta
            .effects
            .iter()
            .any(|e| e.id == EffectId::PIERCE_THE_VEIL),
        "sanity: Muerta must not carry active PIERCE_THE_VEIL buff"
    );
    assert_ne!(
        muerta.statuses.bits & StatusFlags::ETHEREAL,
        0,
        "sanity: Ghost Form Muerta must set StatusFlags::ETHEREAL"
    );

    assert_eq!(
        muerta.statuses.bits & StatusFlags::DISARMED,
        0,
        "Muerta with learned Pierce the Veil must not be DISARMED while ethereal under Ghost Form"
    );
}

/// `EffectId::SHADOW_DANCE` (`modifier_slark_shadow_dance`) grants `State::CONCEALED` rather
/// than `State::INVISIBLE`, and `dotaoss_world` explicitly withholds `StatusFlags::INVISIBLE`
/// whenever a concealed unit has no separate `State::INVISIBLE` source (while keeping
/// `StatusFlags::TRUESIGHT_IMMUNE`). Source 2 sets `unit_state::INVISIBLE | TRUESIGHT_IMMUNE`,
/// and `compute_unit_status_bits` copies `StatusFlags::INVISIBLE` unconditionally.
#[test]
#[ignore = "pv3 RED: compute_unit_status_bits sets StatusFlags::INVISIBLE on concealed Slark Shadow Dance"]
fn concealed_shadow_dance_without_invisibility_omits_invisible_status_flag() {
    let mut demo = SyntheticDemo::new(HERO_SLARK, HERO_ANTIMAGE);
    let sd_h = demo.give_rad_ability(20, "slark_shadow_dance", 1);
    let sd_cls = demo.add_modifier_name("modifier_slark_shadow_dance");
    let rad_h = Handle::new(10, 1).raw();

    demo.rad_hero.state64 = S2_INVISIBLE | S2_TRUESIGHT_IMMUNE;
    let mut m = ModSpec::new(rad_h, 0, sd_cls);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(sd_h);
    demo.modifiers.push(m);

    let replay = convert_and_validate(demo.build());
    let slark = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Slark must exist");

    assert!(
        slark.effects.iter().any(|e| e.id == EffectId::SHADOW_DANCE),
        "sanity: Slark must carry SHADOW_DANCE; effects={:?}",
        slark.effects
    );
    assert_ne!(
        slark.statuses.bits & StatusFlags::TRUESIGHT_IMMUNE,
        0,
        "sanity: Slark during Shadow Dance must set StatusFlags::TRUESIGHT_IMMUNE"
    );

    assert_eq!(
        slark.statuses.bits & StatusFlags::INVISIBLE,
        0,
        "concealed Shadow Dance without an invisibility effect must omit StatusFlags::INVISIBLE"
    );
}

/// `dotaoss_core::heroes::antimage::stats::persecutor_slow` reads `laying.wearer_mana`
/// (`(mana, max_mana)`) and returns `EffectStat::ZERO` when `max_mana == 0`. `add_tabled` never
/// populates `laying.wearer_mana`, so an enemy at 10% mana carrying `modifier_antimage_persectur_slow`
/// without a Source 2 `damage` override receives 0% slow instead of Persecutor's mana-scaled slow.
#[test]
#[ignore = "pv3 RED: add_tabled omits Laying::with_wearer_mana, dropping Anti-Mage Persecutor slow"]
fn antimage_persecutor_slow_uses_wearer_mana_fraction() {
    let build_case = |mana: f32| {
        let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
        demo.rad_hero.level = 1;
        let per_h = demo.give_rad_ability(20, "antimage_persectur", 1);
        demo.dire_hero.move_speed = 400;
        demo.dire_hero.mana = (mana, 500.0);

        let mod_cls = demo.add_modifier_name("modifier_antimage_persectur_slow");
        let rad_h = Handle::new(10, 1).raw();
        let dire_h = Handle::new(11, 1).raw();
        let mut m = ModSpec::new(dire_h, 0, mod_cls);
        m.ability_level = 1;
        m.caster_handle = Some(rad_h);
        m.ability_handle = Some(per_h);
        demo.modifiers.push(m);
        convert_and_validate(demo.build())
    };

    // Sanity control: at 100% mana (above 60% threshold), Persecutor applies 0% slow.
    let full_mana = build_case(500.0);
    let axe_full = full_mana.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");
    assert!(
        axe_full
            .effects
            .iter()
            .any(|e| e.id == EffectId::PERSECUTOR_SLOW),
        "sanity: Dire Axe must carry PERSECUTOR_SLOW"
    );
    assert_eq!(
        axe_full.move_speed,
        Fixed::from_int(400),
        "sanity: full-mana target above 60% threshold must not be slowed"
    );

    // At 50/500 mana (10%) against level-1 Anti-Mage: min 12.5%, max 25%, threshold 300 -> 22% slow -> 312 MS.
    let low_mana = build_case(50.0);
    let axe_low = low_mana.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");
    assert_eq!(axe_low.mana, 50, "sanity: target mana must be 50");
    assert_eq!(axe_low.max_mana, 500, "sanity: target max_mana must be 500");
    assert_eq!(
        axe_low.move_speed,
        Fixed::from_int(312),
        "Persecutor slow on 10%-mana target must slow 400 MS by 22% down to 312 MS"
    );
}

/// `AbilityId::REAPERS_SCYTHE` has `Pierces::No` and `EffectId::NECROPHOS_REAPERS_SCYTHE` does
/// not pierce Debuff Immunity in `dotaoss_core` or `dotaoss_world`. `effect_pierces_debuff_immunity`
/// hardcodes `EffectId::NECROPHOS_REAPERS_SCYTHE`, attributing `StatusFlags::STUNNED` to a
/// dormant Reaper's Scythe debuff when a Debuff Immune target is stunned by a piercing source.
#[test]
#[ignore = "pv3 RED: effect_pierces_debuff_immunity hardcodes non-piercing NECROPHOS_REAPERS_SCYTHE"]
fn non_piercing_reapers_scythe_suppressed_by_debuff_immunity_in_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_NECROPHOS, HERO_AXE);
    let scythe_h = demo.give_rad_ability(20, "necrolyte_reapers_scythe", 1);
    let dismember_h = demo.give_rad_ability(21, "pudge_dismember", 1);
    let bkb_cls = demo.add_modifier_name("modifier_black_king_bar_immune");
    let scythe_cls = demo.add_modifier_name("modifier_necrolyte_reapers_scythe");
    let dismember_cls = demo.add_modifier_name("modifier_pudge_dismember");

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_MAGIC_IMMUNE | S2_STUNNED;

    demo.modifiers.push(ModSpec::new(dire_h, 0, bkb_cls));
    let mut dism = ModSpec::new(dire_h, 1, dismember_cls);
    dism.caster_handle = Some(rad_h);
    dism.ability_handle = Some(dismember_h);
    demo.modifiers.push(dism);

    let mut scythe = ModSpec::new(dire_h, 2, scythe_cls);
    scythe.caster_handle = Some(rad_h);
    scythe.ability_handle = Some(scythe_h);
    demo.modifiers.push(scythe);

    let replay = convert_and_validate(demo.build());
    let axe = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");

    // Sanity: piercing Dismember holds STUNNED through Debuff Immunity.
    let dism_ev = axe
        .effects
        .iter()
        .find(|e| e.id == EffectId::DISMEMBERED)
        .expect("sanity: Axe must carry DISMEMBERED");
    assert_ne!(
        dism_ev.effective_controls & StatusFlags::STUNNED,
        0,
        "sanity: piercing DISMEMBERED must carry STUNNED effective_controls under Debuff Immunity"
    );

    let scythe_ev = axe
        .effects
        .iter()
        .find(|e| e.id == EffectId::NECROPHOS_REAPERS_SCYTHE)
        .expect("sanity: Axe must carry dormant NECROPHOS_REAPERS_SCYTHE");
    assert_eq!(
        scythe_ev.effective_controls, 0,
        "non-piercing NECROPHOS_REAPERS_SCYTHE must have effective_controls == 0 under Debuff Immunity"
    );
}

/// With Aghanim's Shard, Lone Druid's Savage Roar applies `modifier_lone_druid_savage_roar`
/// (`EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR`, `dynamic_allegiance: true`) to allies and himself
/// as a friendly haste buff (`ModFlags::NONE`), not a fear. `populate_effective_controls` ignores
/// caster allegiance and unconditionally maps `LONE_DRUID_SAVAGE_ROAR_FEAR` to fear control bits,
/// attributing `FEARED` controls to the friendly Shard buff whenever the unit is feared by an enemy.
#[test]
#[ignore = "pv3 RED: populate_effective_controls attributes FEARED controls to friendly Shard Savage Roar haste buff"]
fn allied_shard_savage_roar_does_not_claim_feared_effective_controls() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_LION);
    demo.rad_hero.move_speed = 300;
    let roar_h = demo.give_rad_ability(20, "lone_druid_savage_roar", 4);
    let shard_cls = demo.add_modifier_name("modifier_item_aghanims_shard");
    let roar_cls = demo.add_modifier_name("modifier_lone_druid_savage_roar");
    let fear_cls = demo.add_modifier_name("modifier_dark_willow_debuff_fear");

    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    demo.rad_hero.state64 = S2_FEARED | S2_SILENCED | S2_DISARMED | S2_MUTED;

    let mut shard = ModSpec::new(rad_h, 0, shard_cls);
    shard.duration = -1.0;
    demo.modifiers.push(shard);

    // Friendly Shard Savage Roar cast by Lone Druid onto himself (haste buff, not fear).
    let mut roar = ModSpec::new(rad_h, 1, roar_cls);
    roar.ability_level = 4;
    roar.caster_handle = Some(rad_h);
    roar.ability_handle = Some(roar_h);
    roar.has_shard = true;
    demo.modifiers.push(roar);

    // Hostile enemy fear from Dire hero.
    let mut fear = ModSpec::new(rad_h, 2, fear_cls);
    fear.caster_handle = Some(dire_h);
    demo.modifiers.push(fear);

    let replay = convert_and_validate(demo.build());
    let druid = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lone Druid must exist");

    // Sanity: converter recognized Shard haste (+10% MS -> 330 MS) and enemy fear owns FEARED.
    assert_eq!(
        druid.move_speed,
        Fixed::from_int(330),
        "sanity: friendly Shard Savage Roar must grant +10% move speed (300 -> 330)"
    );
    let dw_fear = druid
        .effects
        .iter()
        .find(|e| e.id == EffectId::DARK_WILLOW_FEAR)
        .expect("sanity: Lone Druid must carry enemy DARK_WILLOW_FEAR");
    assert_ne!(
        dw_fear.effective_controls & StatusFlags::FEARED,
        0,
        "sanity: hostile DARK_WILLOW_FEAR must carry FEARED effective_controls"
    );

    let friendly_roar = druid
        .effects
        .iter()
        .find(|e| e.id == EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .expect("sanity: Lone Druid must carry friendly LONE_DRUID_SAVAGE_ROAR_FEAR");
    assert_eq!(
        friendly_roar.caster,
        Some(druid.id),
        "sanity: friendly Savage Roar caster must be Lone Druid"
    );
    assert_eq!(
        friendly_roar.effective_controls, 0,
        "friendly Shard Savage Roar haste buff must have effective_controls == 0"
    );
}

/// `scripted_modifiers.rs` returns early on `"modifier_item_meteor_hammer_burn"` whenever
/// `modifier.inflictor` is not `Some(Inflictor::Item(_))`. When Source 2 omits `ability_handle`
/// (or the item entity was dropped/sold after cast), Meteor Hammer's `-15%` burn slow disappears
/// completely instead of falling back to `ItemId::METEOR_HAMMER`.
#[test]
#[ignore = "pv3 RED: modifier_item_meteor_hammer_burn drops -15% burn slow when ability_handle is absent"]
fn meteor_hammer_burn_fallback_applies_slow_when_inflictor_unresolved() {
    let build_case = |with_ability_handle: bool| {
        let mut demo = SyntheticDemo::new(HERO_LION, HERO_AXE);
        demo.dire_hero.move_speed = 400;
        let hammer_h = demo.give_rad_item(20, 0, "item_meteor_hammer");
        let burn_cls = demo.add_modifier_name("modifier_item_meteor_hammer_burn");
        let rad_h = Handle::new(10, 1).raw();
        let dire_h = Handle::new(11, 1).raw();

        let mut burn = ModSpec::new(dire_h, 0, burn_cls);
        burn.caster_handle = Some(rad_h);
        if with_ability_handle {
            burn.ability_handle = Some(hammer_h);
        }
        demo.modifiers.push(burn);
        convert_and_validate(demo.build())
    };

    // Sanity control: with ability_handle present, Meteor Hammer burn slows 400 MS by 15% -> 340 MS.
    let with_handle = build_case(true);
    let axe_with = with_handle.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");
    assert_eq!(
        axe_with.move_speed,
        Fixed::from_int(340),
        "sanity: Meteor Hammer burn with item handle must slow 400 MS by 15% to 340 MS"
    );

    // Without ability_handle, modifier_item_meteor_hammer_burn must still apply -15% burn_slow.
    let without_handle = build_case(false);
    let axe_without = without_handle.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire Axe must exist");
    assert!(
        axe_without
            .effects
            .iter()
            .any(|e| e.id == EffectId::METEOR_HAMMER_BURN),
        "sanity: Dire Axe must carry METEOR_HAMMER_BURN even without ability_handle"
    );
    assert_eq!(
        axe_without.move_speed,
        Fixed::from_int(340),
        "modifier_item_meteor_hammer_burn without ability_handle must fall back to ItemId::METEOR_HAMMER (-15% slow -> 340 MS)"
    );
}

/// In `dotaoss_world`, `World::in_water` checks both the river terrain and every live water
/// `GroundZone` (such as a Slardar puddle), so any hero carrying Polliwog Charm inside a Slardar
/// puddle receives `+10%` water movement speed. `tick_passes.rs` only checks `map_data.in_water`
/// and Slardar's own `modifier_slardar_puddle` buff, denying Polliwog Charm's water speed bonus
/// to non-Slardar heroes standing inside a `modifier_slardar_puddle_thinker` puddle zone.
#[test]
#[ignore = "pv3 RED: tick_passes::in_water ignores Slardar puddle thinker GroundZones for non-Slardar Polliwog Charm carriers"]
fn slardar_puddle_thinker_zone_activates_polliwog_charm_water_speed() {
    let dry_land = (-4500.0_f32, -4500.0_f32);
    let river = (0.0_f32, 0.0_f32);

    let build_case = |pos: (f32, f32), with_puddle: bool| {
        let mut demo = SyntheticDemo::new(HERO_LION, HERO_SLARDAR);
        demo.rad_hero.pos = pos;
        demo.rad_hero.move_speed = 300;
        let crush_h = demo.give_dire_ability(20, "slardar_slithereen_crush", 4);
        let charm_cls = demo.add_modifier_name("modifier_item_polliwog_charm_buff");
        let rad_h = Handle::new(10, 1).raw();
        let dire_h = Handle::new(11, 1).raw();

        let mut charm = ModSpec::new(rad_h, 0, charm_cls);
        charm.caster_handle = Some(rad_h);
        demo.modifiers.push(charm);

        if with_puddle {
            let thinker_idx = 50;
            let thinker_h = Handle::new(thinker_idx, 1).raw();
            let puddle_cls = demo.add_modifier_name("modifier_slardar_puddle_thinker");
            demo.npcs
                .push(NpcSpec::new(thinker_idx, CLS_THINKER, TEAM_DIRE, pos));
            let mut puddle = ModSpec::new(thinker_h, 1, puddle_cls);
            puddle.ability_level = 4;
            puddle.caster_handle = Some(dire_h);
            puddle.ability_handle = Some(crush_h);
            demo.modifiers.push(puddle);
        }
        convert_and_validate(demo.build())
    };

    // Sanity control A: dry land without puddle gives 0% water speed (300 MS).
    let dry_replay = build_case(dry_land, false);
    let lion_dry = dry_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lion must exist");
    assert_eq!(
        lion_dry.move_speed,
        Fixed::from_int(300),
        "sanity: Polliwog Charm on dry land without puddle must remain 300 MS"
    );

    // Sanity control B: river water gives +10% water speed (330 MS).
    let river_replay = build_case(river, false);
    let lion_river = river_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lion must exist");
    assert_eq!(
        lion_river.move_speed,
        Fixed::from_int(330),
        "sanity: Polliwog Charm in river water must gain +10% move speed (300 -> 330)"
    );

    // Target: dry land inside a live Slardar puddle thinker zone must also count as water (+10% -> 330 MS).
    let puddle_replay = build_case(dry_land, true);
    assert!(
        puddle_replay.snapshots[0]
            .ground_zones
            .iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::SLITHEREEN_CRUSH)),
        "sanity: Slardar puddle thinker must project a SLITHEREEN_CRUSH GroundZone; zones={:?}",
        puddle_replay.snapshots[0].ground_zones
    );
    let lion_puddle = puddle_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lion must exist");
    assert_eq!(
        lion_puddle.move_speed,
        Fixed::from_int(330),
        "Polliwog Charm carrier standing inside a Slardar puddle ground zone must gain +10% water move speed (300 -> 330)"
    );
}

/// In `dotaoss_world`, breaking Glimmer Cape invisibility by attacking or casting resets
/// `fade_left = secondary_fade_delay` while keeping `EffectId::GLIMMER_CAPE_FADE` active, and
/// `fold.rs` removes Glimmer Cape's `+20` flat movement speed whenever `fade_left > 0` (unit is
/// visible). `scripted_modifiers.rs` gates Glimmer Cape's `+20` flat speed solely on
/// `modifier.elapsed >= spec.fade_ticks`, keeping `+20` MS active while re-fading visibly.
#[test]
#[ignore = "pv3 RED: CataloguedModifier::Active Glimmer Cape checks elapsed >= fade_ticks instead of faded/invisible state"]
fn glimmer_cape_refading_without_invisibility_omits_flat_move_speed() {
    let build_case = |invisible: bool| {
        let mut demo = SyntheticDemo::new(HERO_LION, HERO_AXE);
        demo.rad_hero.move_speed = 300;
        demo.rad_hero.state64 = if invisible { S2_INVISIBLE } else { 0 };
        let cape_h = demo.give_rad_item(20, 0, "item_glimmer_cape");
        let fade_cls = demo.add_modifier_name("modifier_item_glimmer_cape_fade");
        let rad_h = Handle::new(10, 1).raw();

        // 3.0s elapsed (> initial 0.5s fade_time) out of 5.0s duration.
        let mut fade = ModSpec::new(rad_h, 0, fade_cls);
        fade.creation_time = 97.0;
        fade.duration = 5.0;
        fade.caster_handle = Some(rad_h);
        fade.ability_handle = Some(cape_h);
        demo.modifiers.push(fade);
        convert_and_validate(demo.build())
    };

    // Sanity control: faded/invisible hero under Glimmer Cape gets +20 flat move speed (320 MS).
    let faded_replay = build_case(true);
    let lion_invis = faded_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lion must exist");
    assert_eq!(
        lion_invis.move_speed,
        Fixed::from_int(320),
        "sanity: faded invisible Glimmer Cape wearer must gain +20 flat move speed (300 -> 320)"
    );

    // Visible hero re-fading after breaking Glimmer Cape invisibility must not get +20 flat MS.
    let visible_replay = build_case(false);
    let lion_vis = visible_replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Lion must exist");
    assert!(
        lion_vis
            .effects
            .iter()
            .any(|e| e.id == EffectId::GLIMMER_CAPE_FADE),
        "sanity: re-fading hero must still carry GLIMMER_CAPE_FADE"
    );
    assert_eq!(
        lion_vis.statuses.bits & StatusFlags::INVISIBLE,
        0,
        "sanity: re-fading hero must not have StatusFlags::INVISIBLE"
    );
    assert_eq!(
        lion_vis.move_speed,
        Fixed::from_int(300),
        "Glimmer Cape wearer re-fading while visible must not receive +20 flat move speed"
    );
}
