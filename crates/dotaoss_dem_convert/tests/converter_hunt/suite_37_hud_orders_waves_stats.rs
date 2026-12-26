//! Converter parity RED tests (): Ability Draft & contextual HUD layouts (`layout_shift_hud`,
//! `layout_invoker_hud`, `layout_morphling_hud`, `layout_rubick_hud`), early-wave HLTV broadcast
//! step tolerance, Largo Double Time / Warlock Golem slow resistance, standard illusion vision
//! under Manic enchantment, and ethereal magic resistance without `ability_handle`.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EffectId, Fixed, Order, RecordedOrder, Team};

/// `kit::layout_shift_hud` skips every entry in `hidden_sub_entities` except
/// `AbilityId::MORPH_REPLICATE`. When a hero holds `ATTRIBUTE_SHIFT_AGI` and `ATTRIBUTE_SHIFT_STR`
/// alongside a spell with an active relabeling sub-ability (`ICARUS_DIVE` + `ICARUS_DIVE_STOP`),
/// `ICARUS_DIVE_STOP` is never swapped onto the parent HUD button and its entity is never bound
/// in `bar.places`, dropping `Order::Cast` issued on the sub-ability.
#[test]
#[ignore = "pv3 RED: layout_shift_hud skips non-Morph contextual sub-abilities, breaking HUD swap and Order::Cast"]
fn shift_hud_swaps_and_maps_active_contextual_sub_ability() {
    let mut demo = SyntheticDemo::new(HERO_LION, HERO_ANTIMAGE);
    demo.game_mode = 18; // Ability Draft
    // Drafted shift pair triggers `layout_shift_hud`, plus Phoenix Icarus Dive (hidden while
    // diving) and its active relabeling cancel sub-ability `phoenix_icarus_dive_stop`.
    demo.give_rad_hidden_ability(20, "phoenix_icarus_dive", 1);
    demo.give_rad_ability(21, "phoenix_icarus_dive_stop", 1);
    demo.give_rad_ability(22, "morphling_morph_agi", 1);
    demo.give_rad_ability(23, "morphling_morph_str", 1);
    demo.give_rad_ability(24, "lion_finger_of_death", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 3,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_no_target(5, 10, 21),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let rad_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant hero unit must exist");
    let abilities = &rad_u.abilities;

    // Sanity control: `layout_shift_hud` placed the shift pair in slots 3 and 4 and Finger at 5.
    assert_eq!(
        abilities.get(3).map(|a| a.id),
        Some(AbilityId::ATTRIBUTE_SHIFT_AGI),
        "sanity: layout_shift_hud must place ATTRIBUTE_SHIFT_AGI at slot 3; got {:?}",
        abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
    assert_eq!(
        abilities.get(4).map(|a| a.id),
        Some(AbilityId::ATTRIBUTE_SHIFT_STR),
        "sanity: layout_shift_hud must place ATTRIBUTE_SHIFT_STR at slot 4"
    );

    assert_eq!(
        abilities.first().map(|a| a.id),
        Some(AbilityId::ICARUS_DIVE_STOP),
        "layout_shift_hud must swap active sub-ability ICARUS_DIVE_STOP onto ICARUS_DIVE's slot 0; got {:?}",
        abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
    let cast_emitted = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Cast { slot, .. },
                ..
            } if slot.index() == 0
        )
    });
    assert!(
        cast_emitted,
        "layout_shift_hud must bind ICARUS_DIVE_STOP entity to slot 0 so Order::Cast is emitted; orders={:?}",
        replay.orders
    );
}

/// `kit::layout_hero_abilities_with_context` dispatches Invoker into `layout_invoker_hud`
/// whenever Invoker holds ANY orb (`QUAS`/`WEX`/`EXORT`), even without `AbilityId::INVOKE`.
/// In Ability Draft when Invoker holds `QUAS` and three drafted non-Invoker spells without
/// `INVOKE`, `layout_invoker_hud` reserves slots `1..=5` as `EMPTY`, appends only two drafted
/// spells at slots `6..=7`, and truncates the third drafted spell (`MAX_ABILITY_SLOTS = 8`).
#[test]
#[ignore = "pv3 RED: layout_hero_abilities_with_context runs layout_invoker_hud for Invoker orbs without Invoke, truncating drafted spells"]
fn ability_draft_invoker_orb_without_invoke_preserves_drafted_abilities() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_ANTIMAGE);
    demo.game_mode = 18; // Ability Draft
    demo.give_rad_ability(20, "invoker_quas", 1);
    demo.give_rad_ability(21, "sven_storm_bolt", 1);
    demo.give_rad_ability(22, "lion_impale", 1);
    demo.give_rad_ability(23, "lion_finger_of_death", 1);

    let replay = convert_and_validate(demo.build());
    let rad_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Invoker unit must exist");
    let ids: Vec<AbilityId> = rad_u.abilities.iter().map(|a| a.id).collect();

    assert!(
        ids.contains(&AbilityId::QUAS),
        "sanity: Invoker kit must contain QUAS; got {ids:?}"
    );
    for expected in [
        AbilityId::STORM_BOLT,
        AbilityId::EARTH_SPIKE,
        AbilityId::FINGER_OF_DEATH,
    ] {
        assert!(
            ids.contains(&expected),
            "Ability Draft Invoker without INVOKE must keep drafted ability {expected:?} on HUD; got {ids:?}"
        );
    }
}

/// `kit::layout_invoker_hud` maps `hidden_sub_entities` to `parent_slot` for order decoding,
/// but skips `s2_hidden` parents in `raw_visible` and discards `sub_s2_hidden`/`sub_view` on
/// `hidden_sub_entities`, dropping an active relabeling sub-ability (`ICARUS_DIVE_STOP`) from
/// Invoker's HUD completely.
#[test]
#[ignore = "pv3 RED: layout_invoker_hud ignores active contextual sub-abilities and never swaps them onto the parent slot"]
fn invoker_hud_swaps_active_contextual_sub_ability_onto_parent_slot() {
    let mut demo = SyntheticDemo::new(HERO_INVOKER, HERO_ANTIMAGE);
    demo.game_mode = 18; // Ability Draft
    demo.give_rad_ability(20, "invoker_quas", 1);
    demo.give_rad_ability(21, "invoker_wex", 1);
    demo.give_rad_ability(22, "invoker_exort", 1);
    demo.give_rad_ability(23, "invoker_invoke", 1);
    demo.give_rad_hidden_ability(24, "phoenix_icarus_dive", 1);
    demo.give_rad_ability(25, "phoenix_icarus_dive_stop", 1);

    let replay = convert_and_validate(demo.build());
    let rad_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Invoker unit must exist");
    let ids: Vec<AbilityId> = rad_u.abilities.iter().map(|a| a.id).collect();

    // Sanity control: Invoker layout ran (`QUAS`/`WEX`/`EXORT` at 0..=2, `INVOKE` at 5).
    assert_eq!(
        ids.get(5).copied(),
        Some(AbilityId::INVOKE),
        "sanity: layout_invoker_hud must place INVOKE at slot 5; got {ids:?}"
    );

    assert_eq!(
        ids.get(6).copied(),
        Some(AbilityId::ICARUS_DIVE_STOP),
        "layout_invoker_hud must swap active sub-ability ICARUS_DIVE_STOP onto slot 6; got {ids:?}"
    );
}

/// `kit::layout_morphed_hud` partitions copied spells using `companion_actions` (`is_action_of`)
/// and skips hidden parents unless a `companion_actions` entry is visible. Relabeling sub-abilities
/// like `ICARUS_DIVE_STOP` are not in `companion_actions`, so when Morphling morphs into Phoenix
/// and casts Icarus Dive (`ICARUS_DIVE` hidden, `ICARUS_DIVE_STOP` visible), `layout_morphed_hud`
/// appends `ICARUS_DIVE_STOP` after `FIRE_SPIRITS` and `SUN_RAY` at slot 2, scrambling slots 0..=2.
#[test]
#[ignore = "pv3 RED: layout_morphed_hud misplaces active relabeling sub-ability ICARUS_DIVE_STOP to slot 2, scrambling morphed basic slots"]
fn morphed_phoenix_keeps_icarus_dive_stop_at_slot_zero() {
    let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_PHOENIX);
    // Morphling's own hidden abilities + active Morph Replicate toggle + copied Phoenix basic spells
    // while Icarus Dive is active (`phoenix_icarus_dive` hidden, `phoenix_icarus_dive_stop` visible).
    demo.give_rad_hidden_ability(20, "morphling_waveform", 1);
    demo.give_rad_hidden_ability(21, "morphling_adaptive_strike_agi", 1);
    demo.give_rad_hidden_ability(22, "morphling_adaptive_strike_str", 1);
    demo.give_rad_hidden_ability(23, "morphling_morph_agi", 1);
    demo.give_rad_hidden_ability(24, "morphling_morph_str", 1);
    demo.give_rad_hidden_ability(25, "morphling_replicate", 1);
    demo.give_rad_ability(26, "morphling_morph_replicate", 1);
    demo.give_rad_hidden_ability(27, "phoenix_icarus_dive", 1);
    demo.give_rad_ability(28, "phoenix_icarus_dive_stop", 1);
    demo.give_rad_ability(29, "phoenix_fire_spirits", 1);
    demo.give_rad_ability(30, "phoenix_sun_ray", 1);

    let replay = convert_and_validate(demo.build());
    let rad_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Morphling unit must exist");
    let ids: Vec<AbilityId> = rad_u.abilities.iter().map(|a| a.id).collect();

    // Sanity control: `layout_morphed_hud` ran (`MORPH_REPLICATE` at slot 5) and all three copied
    // Phoenix basic spells are present.
    assert_eq!(
        ids.get(5).copied(),
        Some(AbilityId::MORPH_REPLICATE),
        "sanity: layout_morphed_hud must place MORPH_REPLICATE at slot 5; got {ids:?}"
    );
    assert!(
        ids.contains(&AbilityId::FIRE_SPIRITS)
            && ids.contains(&AbilityId::SUN_RAY)
            && ids.contains(&AbilityId::ICARUS_DIVE_STOP),
        "sanity: morphed Phoenix HUD must contain all three spells; got {ids:?}"
    );

    assert_eq!(
        ids.first().copied(),
        Some(AbilityId::ICARUS_DIVE_STOP),
        "morphed Phoenix active ICARUS_DIVE_STOP must occupy ICARUS_DIVE's slot 0 (with FIRE_SPIRITS at 1, SUN_RAY at 2); got {ids:?}"
    );
}

/// `kit::layout_rubick_hud` reserves slots `0..=2` exclusively for Rubick's native abilities
/// (`TELEKINESIS`, `FADE_BOLT`, `ARCANE_SUPREMACY`) and filters remaining spells by
/// `stolen_entities.contains(&entity) || !expected_order.contains(&view.id)`. In Ability Draft
/// `expected_order` contains Rubick's drafted abilities, so ALL THREE drafted non-Rubick basic
/// spells are dropped, leaving `[EMPTY; 5]` + `SPELL_STEAL` and dropping all their `Order::Cast`s.
#[test]
#[ignore = "pv3 RED: layout_rubick_hud drops all drafted basic spells in Ability Draft when Rubick holds SPELL_STEAL"]
fn ability_draft_rubick_with_spell_steal_preserves_all_three_drafted_spells() {
    let mut demo = SyntheticDemo::new(HERO_RUBICK, HERO_ANTIMAGE);
    demo.game_mode = 18; // Ability Draft
    demo.give_rad_ability(20, "sven_storm_bolt", 1);
    demo.give_rad_ability(21, "lion_impale", 1);
    demo.give_rad_ability(22, "weaver_shukuchi", 1);
    demo.give_rad_ability(23, "rubick_spell_steal", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: demo.base_server_tick + 3,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_SPECTATOR_UNIT_ORDERS,
            encode_order_cast_no_target(5, 10, 22),
        )],
    });

    let replay = convert_and_validate(demo.build());
    let rad_u = replay.snapshots[0]
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant Rubick unit must exist");
    let ids: Vec<AbilityId> = rad_u.abilities.iter().map(|a| a.id).collect();

    // Sanity control: `layout_rubick_hud` ran and placed `SPELL_STEAL` at slot 5.
    assert_eq!(
        ids.get(5).copied(),
        Some(AbilityId::SPELL_STEAL),
        "sanity: layout_rubick_hud must place SPELL_STEAL at slot 5; got {ids:?}"
    );

    for expected in [
        AbilityId::STORM_BOLT,
        AbilityId::EARTH_SPIKE,
        AbilityId::SHUKUCHI,
    ] {
        assert!(
            ids.contains(&expected),
            "Ability Draft Rubick with SPELL_STEAL must preserve drafted spell {expected:?} on HUD; got {ids:?}"
        );
    }
    let cast_emitted = replay.orders.iter().any(|o| {
        matches!(
            o.order,
            RecordedOrder::Unit {
                order: Order::Cast { .. },
                ..
            }
        )
    });
    assert!(
        cast_emitted,
        "Order::Cast on Rubick's drafted spell SHUKUCHI must not be dropped; orders={:?}",
        replay.orders
    );
}

/// `early_waves::EarlyWaves::observe` classifies a newly observed lane creep as belonging to the
/// wave only when `tick - due <= 1`. Source 2 HLTV broadcasts step by 2 or 3 ticks, so a wave-0
/// safe-lane creep whose creation is first sampled at `due + 2` loses `EffectId::CREEP_HASTE`
/// even though it spawned right at the wave spawner.
#[test]
#[ignore = "pv3 RED: EarlyWaves::observe requires tick - due <= 1, dropping CREEP_HASTE on 2-3 tick HLTV steps"]
fn early_wave_creep_spawned_on_two_tick_hltv_step_receives_creep_haste() {
    let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
    let schedule = dotaoss_core::rules::Schedule::of(dotaoss_core::rules::DOTA_PREGAME_TICKS);
    let wave0_tick = dotaoss_core::wave_spawn_tick(0, schedule);
    let rad_bot_spawn = dotaoss_core::creep_spawn_pos(map, Team::Radiant, 2);
    let spawn_s2 = (
        rad_bot_spawn.x.to_int() as f32 - 9216.0,
        rad_bot_spawn.y.to_int() as f32 - 9216.0,
    );

    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    let pregame_secs = dotaoss_core::rules::DOTA_PREGAME_TICKS as f32 / 30.0;
    demo.game_start_time = pregame_secs;
    // Snapshot 0 at `wave0_tick + 1` (`tick - due == 1`) carries control creep 25.
    demo.base_server_tick = wave0_tick + 1;

    let creep_name = demo.add_unit_name("npc_dota_creep_goodguys_melee");
    let mut ctrl_creep = NpcSpec::new(25, CLS_CREEP_LANE, TEAM_RADIANT, spawn_s2);
    ctrl_creep.unit_name_idx = Some(creep_name);
    demo.npcs.push(ctrl_creep);

    // Snapshot 1 at `wave0_tick + 2` (`tick - due == 2`, standard 2-3 tick HLTV broadcast delta
    // after `wave0_tick - 1` or staggered wave spawn) introduces creep 26 at the exact same spawner.
    let mut late_creep = NpcSpec::new(26, CLS_CREEP_LANE, TEAM_RADIANT, spawn_s2);
    late_creep.unit_name_idx = Some(creep_name);
    demo.extra_ticks.push(ExtraTick {
        server_tick: wave0_tick + 2,
        ops: vec![DeltaEnt::Create(26, CLS_CREEP_LANE, late_creep.fields())],
        msgs: Vec::new(),
    });

    let replay = convert_and_validate(demo.build());
    let snap1 = replay
        .snapshots
        .get(1)
        .expect("snapshot 1 at wave0_tick + 2 must exist");

    // Sanity control: creep 25 seen at `due + 1` DOES carry CREEP_HASTE at `due + 2`.
    let ctrl_u = snap1
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("control creep 25 must exist on snapshot 1");
    assert!(
        ctrl_u.effects.iter().any(|e| e.id == EffectId::CREEP_HASTE),
        "sanity: control creep observed at due+1 must carry CREEP_HASTE"
    );

    let late_u = snap1
        .units
        .iter()
        .find(|u| u.id.index() == 26)
        .expect("wave-0 creep 26 created at due+2 must exist on snapshot 1");
    assert!(
        late_u.effects.iter().any(|e| e.id == EffectId::CREEP_HASTE),
        "wave-0 safe-lane creep first observed at due+2 on HLTV broadcast step must still receive CREEP_HASTE; effects={:?}",
        late_u.effects
    );
}

/// `dotaoss_world` (`systems/stats/mod.rs:4077`) grants `+70%/75%/80%` slow resistance while a
/// unit wears `EffectId::LARGO_DOUBLE_TIME_SLOWRES` (`modifier_largo_song_speed_burst_slowres`).
/// `derived_stats` omits this slow resistance completely, applying 100% of enemy slows instead
/// of resisting 70% at rank 1.
#[test]
#[ignore = "pv3 RED: derived_stats omits +70/75/80% slow resistance from modifier_largo_song_speed_burst_slowres"]
fn largo_double_time_slowres_reduces_enemy_movement_slow() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_ANTIMAGE);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();

    let nova_ab_rad = demo.give_rad_ability(20, "crystal_maiden_crystal_nova", 4);
    let nova_ab_dire = demo.give_dire_ability(21, "crystal_maiden_crystal_nova", 4);

    let nova_cls = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
    let slowres_cls = demo.add_modifier_name("modifier_largo_song_speed_burst_slowres");

    // Radiant hero: Double Time Slowres (rank 1 = 70% slow resist) + enemy Crystal Nova (-50%).
    let mut slowres = ModSpec::new(rad_h, 0, slowres_cls);
    slowres.ability_level = 1;
    slowres.duration = 5.0;
    slowres.caster_handle = Some(rad_h);
    demo.modifiers.push(slowres);

    let mut nova_on_rad = ModSpec::new(rad_h, 1, nova_cls);
    nova_on_rad.ability_level = 4;
    nova_on_rad.duration = 5.0;
    nova_on_rad.caster_handle = Some(dire_h);
    nova_on_rad.ability_handle = Some(nova_ab_dire);
    demo.modifiers.push(nova_on_rad);

    // Dire hero (control): ONLY enemy Crystal Nova (-50%), no slow resistance.
    let mut nova_on_dire = ModSpec::new(dire_h, 0, nova_cls);
    nova_on_dire.ability_level = 4;
    nova_on_dire.duration = 5.0;
    nova_on_dire.caster_handle = Some(rad_h);
    nova_on_dire.ability_handle = Some(nova_ab_rad);
    demo.modifiers.push(nova_on_dire);

    let replay = convert_and_validate(demo.build());
    let snap = &replay.snapshots[0];
    let rad_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant hero must exist");
    let dire_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire control hero must exist");

    // Sanity control: bare Anti-Mage (315 base MS) under rank-4 Crystal Nova (-50%) drops to 157.5.
    let unresisted = Fixed::from_int(315).scale_pct(50);
    assert_eq!(
        dire_u.move_speed, unresisted,
        "sanity: bare Anti-Mage under rank-4 Crystal Nova must have {unresisted:?} MS; got {:?}",
        dire_u.move_speed
    );

    // With 70% slow resistance, -50% slow becomes -15% -> 315 * 0.85 = 267.75.
    let resisted = Fixed::from_int(315).scale_pct(85);
    assert_eq!(
        rad_u.move_speed, resisted,
        "Largo Double Time Slowres (70% slow resist) must reduce -50% Crystal Nova to -15% ({resisted:?} MS), not {:?}",
        rad_u.move_speed
    );
}

/// `dotaoss_world` (`systems/stats/mod.rs:4081`) grants `+60%` slow resistance to a Warlock Golem
/// wearing `EffectId::WARLOCK_GOLEM_IMMOLATION` (`modifier_warlock_golem_permanent_immolation`).
/// `derived_stats` omits this slow resistance, leaving Warlock Golems taking 100% of enemy slows.
#[test]
#[ignore = "pv3 RED: derived_stats omits +60% slow resistance from modifier_warlock_golem_permanent_immolation"]
fn warlock_golem_permanent_immolation_grants_60_pct_slow_resistance() {
    let mut demo = SyntheticDemo::new(HERO_WARLOCK, HERO_CRYSTAL_MAIDEN);
    let golem_cls = demo.register_npc_class("CDOTA_BaseNPC_Warlock_Golem");
    let golem_name = demo.add_unit_name("npc_dota_warlock_golem_1");
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();

    // Control golem (idx 25): no permanent immolation modifier.
    let mut ctrl_golem = NpcSpec::new(25, golem_cls, TEAM_RADIANT, (100.0, 100.0));
    ctrl_golem.unit_name_idx = Some(golem_name);
    ctrl_golem.owner_handle = rad_h;
    ctrl_golem.player_id = 0;
    demo.npcs.push(ctrl_golem);

    // Target golem (idx 26): wears `modifier_warlock_golem_permanent_immolation` (+60% SR).
    let mut target_golem = NpcSpec::new(26, golem_cls, TEAM_RADIANT, (200.0, 100.0));
    target_golem.unit_name_idx = Some(golem_name);
    target_golem.owner_handle = rad_h;
    target_golem.player_id = 0;
    demo.npcs.push(target_golem);

    let nova_ab = demo.give_dire_ability(20, "crystal_maiden_crystal_nova", 4);
    let nova_cls = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
    let immol_cls = demo.add_modifier_name("modifier_warlock_golem_permanent_immolation");

    let ctrl_h = Handle::new(25, 1).raw();
    let target_h = Handle::new(26, 1).raw();

    let mut nova_ctrl = ModSpec::new(ctrl_h, 0, nova_cls);
    nova_ctrl.ability_level = 4;
    nova_ctrl.duration = 5.0;
    nova_ctrl.caster_handle = Some(dire_h);
    nova_ctrl.ability_handle = Some(nova_ab);
    demo.modifiers.push(nova_ctrl);

    let mut immol = ModSpec::new(target_h, 0, immol_cls);
    immol.ability_level = 1;
    immol.duration = -1.0;
    immol.caster_handle = Some(target_h);
    demo.modifiers.push(immol);

    let mut nova_target = ModSpec::new(target_h, 1, nova_cls);
    nova_target.ability_level = 4;
    nova_target.duration = 5.0;
    nova_target.caster_handle = Some(dire_h);
    nova_target.ability_handle = Some(nova_ab);
    demo.modifiers.push(nova_target);

    let replay = convert_and_validate(demo.build());
    let snap = &replay.snapshots[0];
    let ctrl_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 25)
        .expect("control Warlock Golem must exist");
    let target_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 26)
        .expect("target Warlock Golem must exist");

    // Sanity control: Warlock Golem level-1 base MS (325) under unresisted -50% Crystal Nova -> 162.5.
    let unresisted = Fixed::from_int(325).scale_pct(50);
    assert_eq!(
        ctrl_u.move_speed, unresisted,
        "sanity: control Warlock Golem under -50% Crystal Nova must have {unresisted:?} MS; got {:?}",
        ctrl_u.move_speed
    );

    // With 60% slow resistance, -50% slow becomes -20% -> 325 * 0.80 = 260.
    let resisted = Fixed::from_int(325).scale_pct(80);
    assert_eq!(
        target_u.move_speed, resisted,
        "Warlock Golem with permanent immolation (60% slow resist) must have {resisted:?} MS under -50% slow, not {:?}",
        target_u.move_speed
    );
}

/// In `dotaoss_world`, `add_carried_combat` applies `carried.vision_reduce_pct` (Manic `-20%`)
/// before `apply_illusion_shares` sets standard illusions to fixed `800` day / `400` night vision.
/// `derived_stats.rs:1191` applies `carried.vision_reduce_pct` AFTER `standard_illusion_vision`,
/// shrinking a standard illusion carrying Manic from `800` day vision down to `640`.
#[test]
#[ignore = "pv3 RED: derived_stats applies Manic vision_reduce_pct after standard_illusion_vision, shrinking illusion day vision from 800 to 640"]
fn manic_enchantment_does_not_reduce_standard_illusion_vision_below_800() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_AXE);
    let rad_h = Handle::new(10, 1).raw();
    // Real hero carries a neutral artifact (slot 16) + `item_enhancement_manic` (slot 17).
    demo.give_rad_item(20, 16, "item_safety_bubble");
    demo.give_rad_item(21, 17, "item_enhancement_manic");

    // Standard Radiant illusion (idx 12) carries the identical neutral pair.
    let art_illu_name = demo.add_entity_name("item_safety_bubble");
    let manic_illu_name = demo.add_entity_name("item_enhancement_manic");
    demo.items.push(ItemSpec::new(22, art_illu_name, 0));
    demo.items.push(ItemSpec::new(23, manic_illu_name, 0));

    let mut illu = HeroSpec::new(12, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    illu.pos = (150.0, 0.0);
    illu.is_phantom = true;
    illu.replicating_hero = Some(rad_h);
    illu.items.push((16, Handle::new(22, 1).raw()));
    illu.items.push((17, Handle::new(23, 1).raw()));
    demo.extra_heroes.push(illu);

    let illu_cls = demo.add_modifier_name("modifier_illusion");
    let mut illu_mod = ModSpec::new(Handle::new(12, 1).raw(), 0, illu_cls);
    illu_mod.duration = 20.0;
    illu_mod.caster_handle = Some(Handle::new(10, 1).raw());
    demo.modifiers.push(illu_mod);

    let replay = convert_and_validate(demo.build());
    let snap = &replay.snapshots[0];
    let hero_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("real hero must exist");
    let illu_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 12)
        .expect("standard illusion must exist");

    // Sanity control: real hero daytime vision (1800) IS cut by Manic -20% to 1440.
    assert_eq!(
        hero_u.vision_radius(),
        Some(Fixed::from_int(1440)),
        "sanity: real hero with Manic must have 1440 daytime vision; got {:?}",
        hero_u.vision_radius()
    );

    assert_eq!(
        illu_u.vision_radius(),
        Some(Fixed::from_int(800)),
        "standard illusion carrying Manic must retain 800 daytime vision matching dotaoss_world, not {:?}",
        illu_u.vision_radius()
    );
}

/// `scripted_modifiers.rs:1479` resolves the ethereal magic resistance penalty of
/// `modifier_ghost_state`, `modifier_item_ethereal_blade_ethereal`,
/// `modifier_item_crellas_crozier_active`, and `modifier_necrolyte_ghost_shroud_active`
/// exclusively through `modifier.inflictor`. When the modifier entry has no `ability_handle`
/// (e.g. item moved/dropped/sold or omitted handle), `modifier.inflictor` is `None` and the
/// `-30%` / `-20%` ethereal magic vulnerability is dropped completely.
#[test]
#[ignore = "pv3 RED: scripted_modifiers drops ethereal magic resist penalty on modifier_ghost_state and modifier_necrolyte_ghost_shroud_active when ability_handle is absent"]
fn ethereal_modifiers_without_ability_handle_apply_magic_resist_penalty() {
    let mut demo = SyntheticDemo::new(HERO_NECROPHOS, HERO_NECROPHOS);
    let rad_h = Handle::new(10, 1).raw();
    let dire_h = Handle::new(11, 1).raw();
    let ghost_item = demo.give_rad_item(20, 0, "item_ghost");

    // Extra Radiant hero (idx 12) as control: `modifier_ghost_state` WITH valid `item_ghost` handle.
    let mut ctrl = HeroSpec::new(12, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ctrl.pos = (120.0, 0.0);
    demo.extra_heroes.push(ctrl);
    let ctrl_h = Handle::new(12, 1).raw();

    let ghost_cls = demo.add_modifier_name("modifier_ghost_state");
    let shroud_cls = demo.add_modifier_name("modifier_necrolyte_ghost_shroud_active");

    // Control (idx 12): `modifier_ghost_state` WITH `ability_handle = Some(ghost_item)`.
    let mut ghost_with_handle = ModSpec::new(ctrl_h, 0, ghost_cls);
    ghost_with_handle.duration = 4.0;
    ghost_with_handle.caster_handle = Some(rad_h);
    ghost_with_handle.ability_handle = Some(ghost_item);
    demo.modifiers.push(ghost_with_handle);

    // Target 1 (Radiant hero idx 10): `modifier_ghost_state` WITHOUT `ability_handle`.
    let mut ghost_no_handle = ModSpec::new(rad_h, 0, ghost_cls);
    ghost_no_handle.duration = 4.0;
    ghost_no_handle.caster_handle = Some(rad_h);
    demo.modifiers.push(ghost_no_handle);

    // Target 2 (Dire hero idx 11): `modifier_necrolyte_ghost_shroud_active` WITHOUT `ability_handle`.
    let mut shroud_no_handle = ModSpec::new(dire_h, 0, shroud_cls);
    shroud_no_handle.duration = 4.0;
    shroud_no_handle.caster_handle = Some(dire_h);
    demo.modifiers.push(shroud_no_handle);

    let replay = convert_and_validate(demo.build());
    let snap = &replay.snapshots[0];
    let ctrl_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 12)
        .expect("control hero with Ghost Scepter handle must exist");
    let ghost_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 10)
        .expect("Radiant hero with handle-less modifier_ghost_state must exist");
    let shroud_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 11)
        .expect("Dire hero with handle-less modifier_necrolyte_ghost_shroud_active must exist");

    // Sanity control: Ghost Scepter (-30% ethereal MR) drops magic resist well below base 25%.
    let base_mr = Fixed::from_ratio(25, 100);
    assert!(
        ctrl_u.magic_resist < Fixed::from_ratio(10, 100),
        "sanity: modifier_ghost_state with item_ghost handle must cut magic_resist below 10%; got {:?}",
        ctrl_u.magic_resist
    );

    assert_eq!(
        ghost_u.magic_resist, ctrl_u.magic_resist,
        "modifier_ghost_state without ability_handle must still apply -30% ethereal magic resist penalty ({:?}), not {:?}",
        ctrl_u.magic_resist, ghost_u.magic_resist
    );
    assert!(
        shroud_u.magic_resist < base_mr,
        "modifier_necrolyte_ghost_shroud_active without ability_handle must still apply -20% ethereal magic resist penalty below {base_mr:?}, got {:?}",
        shroud_u.magic_resist
    );
}
