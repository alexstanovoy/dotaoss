//! converter parity RED contracts: attack forms, speed caps/unslowable rules,
//! armlet ramp timing, intrinsic effect control flags, and hidden ability cast enrichment.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, SlotId, StatusFlags, TalentSlot, UnitKind,
};

// ============================================================================
// DC-199: Lion Fist of Death (`modifier_lion_finger_punch`) switches to melee form
//         and melee item bonuses (`derived_stats.rs:780`).
// ============================================================================

#[test]
fn lion_finger_punch_switches_to_melee_form_and_melee_items() {
    let mut demo = SyntheticDemo::new(HERO_LION, HERO_ANTIMAGE);
    let base_ms = dotaoss_core::hero_def(HeroId::LION)
        .expect("lion def")
        .unit
        .move_speed;
    demo.rad_hero.move_speed = base_ms;
    demo.rad_hero.attack_range = Some(600);
    let finger_h = demo.give_rad_ability(30, "lion_finger_of_death", 3);
    demo.give_rad_item(40, 0, "item_dragon_lance");
    demo.give_rad_item(41, 1, "item_power_treads");

    let punch_cls = demo.add_modifier_name("modifier_lion_finger_punch");
    let mut punch = ModSpec::new(Handle::new(10, 1).raw(), 1, punch_cls);
    punch.ability_level = 3;
    punch.caster_handle = Some(Handle::new(10, 1).raw());
    punch.ability_handle = Some(finger_h);
    punch.duration = 20.0;
    demo.modifiers.push(punch);

    let replay = convert_and_validate(demo.build());
    let lion = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Lion unit");
    assert!(
        lion.effects
            .iter()
            .any(|e| e.id == EffectId::LION_FINGER_PUNCH),
        "setup sanity: Lion wears LION_FINGER_PUNCH"
    );

    // Melee Fist of Death sets attack range to FINGER_PUNCH_ATTACK_RANGE (250) plus melee
    // Dragon Lance bonus (+25 = 275, not ranged +130), and Power Treads grants melee +55 MS.
    let expected_range = Fixed::from_int(dotaoss_core::rules::FINGER_PUNCH_ATTACK_RANGE + 25);
    let expected_ms = Fixed::from_int(base_ms + 55 + dotaoss_core::rules::FINGER_PUNCH_BONUS_MS);
    assert_eq!(
        lion.attack_range, expected_range,
        "Fist of Death switches Lion to melee attack range with melee Dragon Lance (+25), not ranged (+130)"
    );
    assert_eq!(
        lion.move_speed, expected_ms,
        "Fist of Death switches Lion to melee Power Treads (+55) speed"
    );
}

// ============================================================================
// DC-200: Clockwerk Overclocking near allied Power Cog adds +25% bonus armor
//         (`derived_stats.rs:1010`).
// ============================================================================

#[test]
fn clockwerk_overclocking_near_allied_power_cog_adds_bonus_armor() {
    let mut demo = SyntheticDemo::new(HERO_CLOCKWERK, HERO_ANTIMAGE);
    let base_armor = dotaoss_core::hero_def(HeroId::RATTLETRAP)
        .expect("rattletrap def")
        .unit
        .armor;
    // Choose AGI divisible by 6 so base_armor + agi/6 is a clean positive integer multiple of 4.
    let agi_armor = 4 - (base_armor.rem_euclid(4)) + 4;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.agility = (agi_armor * 6) as f32;
    let oc_h = demo.give_rad_ability(30, "rattletrap_overclocking", 1);

    let cog_unit = demo.add_unit_name("npc_dota_rattletrap_cog");
    let cog_ent = demo.add_entity_name("npc_dota_rattletrap_cog");
    let mut cog = NpcSpec::new(50, CLS_ADDITIVE, TEAM_RADIANT, (150.0, 0.0));
    cog.hp = 2;
    cog.max_hp = 2;
    cog.unit_name_idx = Some(cog_unit);
    cog.entity_name_idx = Some(cog_ent);
    cog.owner_handle = Handle::new(10, 1).raw();
    cog.player_id = 0;
    demo.npcs.push(cog);

    let oc_cls = demo.add_modifier_name("modifier_rattletrap_overclocking");
    let mut oc = ModSpec::new(Handle::new(10, 1).raw(), 1, oc_cls);
    oc.caster_handle = Some(Handle::new(10, 1).raw());
    oc.ability_handle = Some(oc_h);
    oc.duration = 13.0;
    let cog_cls = demo.add_modifier_name("modifier_rattletrap_cog");
    let mut cog_mod = ModSpec::new(Handle::new(50, 1).raw(), 1, cog_cls);
    cog_mod.caster_handle = Some(Handle::new(10, 1).raw());
    cog_mod.duration = 8.0;
    demo.modifiers.extend([oc, cog_mod]);

    let replay = convert_and_validate(demo.build());
    let view = replay.snapshots.last().expect("snapshot");
    let cw = view
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Clockwerk unit");
    assert!(
        cw.effects.iter().any(|e| e.id == EffectId::OVERCLOCKING),
        "setup sanity: Clockwerk wears OVERCLOCKING"
    );
    assert!(
        view.units
            .iter()
            .any(|u| u.id.index() == 50 && u.team == dotaoss_proto::Team::Radiant && u.hp > 0),
        "setup sanity: allied Power Cog is present and alive within 330u"
    );

    let unboosted = Fixed::from_int(base_armor + agi_armor);
    let expected = unboosted.scale_pct(125);
    assert_eq!(
        cw.armor, expected,
        "Overclocking within 330u of an own Power Cog must multiply positive armor by +25% ({unboosted} -> {expected})"
    );
}

#[test]
fn clockwerk_overclocking_ignores_other_allied_power_cog() {
    let mut demo = SyntheticDemo::new(HERO_CLOCKWERK, HERO_ANTIMAGE);
    let base_armor = dotaoss_core::hero_def(HeroId::RATTLETRAP)
        .expect("rattletrap def")
        .unit
        .armor;
    let agi_armor = 4 - (base_armor.rem_euclid(4)) + 4;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.agility = (agi_armor * 6) as f32;
    let oc_h = demo.give_rad_ability(30, "rattletrap_overclocking", 1);

    // Spawn an allied hero (idx 12) who owns the Power Cog standing next to Clockwerk.
    let mut ally = HeroSpec::new(12, demo.dire_hero.class_id, TEAM_RADIANT, 1);
    ally.pos = (200.0, 0.0);
    demo.extra_heroes.push(ally);
    let ally_h = Handle::new(12, 1).raw();

    let cog_unit = demo.add_unit_name("npc_dota_rattletrap_cog");
    let cog_ent = demo.add_entity_name("npc_dota_rattletrap_cog");
    let mut cog = NpcSpec::new(50, CLS_ADDITIVE, TEAM_RADIANT, (150.0, 0.0));
    cog.hp = 2;
    cog.max_hp = 2;
    cog.unit_name_idx = Some(cog_unit);
    cog.entity_name_idx = Some(cog_ent);
    cog.owner_handle = ally_h;
    cog.player_id = 1;
    demo.npcs.push(cog);

    let oc_cls = demo.add_modifier_name("modifier_rattletrap_overclocking");
    let mut oc = ModSpec::new(Handle::new(10, 1).raw(), 1, oc_cls);
    oc.caster_handle = Some(Handle::new(10, 1).raw());
    oc.ability_handle = Some(oc_h);
    oc.duration = 13.0;
    let cog_cls = demo.add_modifier_name("modifier_rattletrap_cog");
    let mut cog_mod = ModSpec::new(Handle::new(50, 1).raw(), 1, cog_cls);
    cog_mod.caster_handle = Some(ally_h);
    cog_mod.duration = 8.0;
    demo.modifiers.extend([oc, cog_mod]);

    let replay = convert_and_validate(demo.build());
    let view = replay.snapshots.last().expect("snapshot");
    let cw = view
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Clockwerk unit");
    let unboosted = Fixed::from_int(base_armor + agi_armor);
    assert_eq!(
        cw.armor, unboosted,
        "Overclocking must only grant +25% armor near Clockwerk's own Power Cog, not another ally's"
    );
}

// ============================================================================
// DC-201: Skull Basher passive bash sets STUNNED in effective_controls through
//         debuff immunity (`modifiers.rs:1395`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: effect_pierces_debuff_immunity omits carried Strike::Bash items, zeroing EffectView::effective_controls on a BKB-piercing Skull Basher stun"]
fn skull_basher_bash_sets_stunned_effective_controls_through_debuff_immunity() {
    let mut demo = SyntheticDemo::new(HERO_ANTIMAGE, HERO_LINA);
    let basher_h = demo.give_rad_item(40, 0, "item_basher");
    demo.dire_hero.state64 = S2_DEBUFF_IMMUNE | S2_STUNNED;

    let bash_cls = demo.add_modifier_name("modifier_bashed");
    let mut bash = ModSpec::new(Handle::new(11, 1).raw(), 1, bash_cls);
    bash.caster_handle = Some(Handle::new(10, 1).raw());
    bash.ability_handle = Some(basher_h);
    bash.duration = 1.2;
    demo.modifiers.push(bash);

    let replay = convert_and_validate(demo.build());
    let lina = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.id.index() == 11 && u.kind == UnitKind::Hero)
        .expect("Dire Lina");
    assert_ne!(
        lina.statuses.bits & StatusFlags::DEBUFF_IMMUNE,
        0,
        "setup sanity: target is debuff-immune"
    );
    assert_ne!(
        lina.statuses.bits & StatusFlags::STUNNED,
        0,
        "setup sanity: target is stunned by BKB-piercing bash"
    );
    let bashed = lina
        .effects
        .iter()
        .find(|e| e.id == EffectId::BASHED)
        .expect("setup sanity: target wears EffectId::BASHED");
    assert_eq!(
        bashed.inflictor,
        Some(dotaoss_proto::Inflictor::Item(
            dotaoss_proto::ItemId::SKULL_BASHER
        )),
        "setup sanity: BASHED inflictor resolves to SKULL_BASHER"
    );
    assert_eq!(
        bashed.effective_controls,
        StatusFlags::STUNNED,
        "Skull Basher passive bash pierces debuff immunity and must report StatusFlags::STUNNED in effective_controls"
    );
}

// ============================================================================
// DC-202: Lycan Shapeshift grants UNSLOWABLE and UNBOUNDED_SPEED
//         (`derived_stats/scripted_modifiers.rs:1387`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: scripted_modifiers sets only floor=550 on modifier_lycan_shapeshift, omitting UNSLOWABLE and UNBOUNDED_SPEED so hasted Shapeshift is capped at 550 and slowed"]
fn lycan_shapeshift_grants_unslowable_and_unbounded_move_speed() {
    let mut demo = SyntheticDemo::new(HERO_LYCAN, HERO_QUEEN_OF_PAIN);
    let base_ms = dotaoss_core::hero_def(HeroId::LYCAN)
        .expect("lycan def")
        .unit
        .move_speed;
    demo.rad_hero.move_speed = base_ms;
    let ult_h = demo.give_rad_ability(30, "lycan_shapeshift", 3);
    let slow_h = demo.give_dire_ability(31, "queenofpain_shadow_strike", 4);
    let phase_h = demo.give_rad_item(40, 0, "item_phase_boots");
    demo.give_rad_item(41, 1, "item_sange_and_yasha");

    let ss_cls = demo.add_modifier_name("modifier_lycan_shapeshift");
    let mut ss = ModSpec::new(Handle::new(10, 1).raw(), 1, ss_cls);
    ss.ability_level = 3;
    ss.caster_handle = Some(Handle::new(10, 1).raw());
    ss.ability_handle = Some(ult_h);
    ss.duration = 28.0;

    let phase_cls = demo.add_modifier_name("modifier_item_phase_boots_active");
    let mut phase = ModSpec::new(Handle::new(10, 1).raw(), 2, phase_cls);
    phase.caster_handle = Some(Handle::new(10, 1).raw());
    phase.ability_handle = Some(phase_h);
    phase.duration = 3.0;

    let wr_cls = demo.add_modifier_name("modifier_windrunner_windrun");
    let mut wr = ModSpec::new(Handle::new(10, 1).raw(), 3, wr_cls);
    wr.ability_level = 4;
    wr.caster_handle = Some(Handle::new(10, 1).raw());
    wr.duration = 6.0;

    let slow_cls = demo.add_modifier_name("modifier_queenofpain_shadow_strike");
    let mut strike = ModSpec::new(Handle::new(10, 1).raw(), 4, slow_cls);
    strike.ability_level = 4;
    strike.caster_handle = Some(Handle::new(11, 1).raw());
    strike.ability_handle = Some(slow_h);
    strike.duration = 15.0;

    demo.modifiers.extend([ss, phase, wr, strike]);

    let replay = convert_and_validate(demo.build());
    let lycan = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Lycan unit");
    assert!(
        lycan.effects.iter().any(|e| e.id == EffectId::SHAPESHIFT),
        "setup sanity: Lycan wears SHAPESHIFT"
    );

    // With UNBOUNDED_SPEED + UNSLOWABLE, Lycan ignores Shadow Strike (-65% slow) and exceeds
    // the 550 cap: (305 + 50 Phase) * (1 + 0.10 S&Y + 0.20 Phase + 0.60 Windrun) = 674.5 > 600.
    assert!(
        lycan.move_speed > Fixed::from_int(600),
        "Shapeshift grants UNSLOWABLE and UNBOUNDED_SPEED (>600 MS under Windrun+Phase+S&Y despite Shadow Strike), got {}",
        lycan.move_speed
    );
}

// ============================================================================
// DC-203: Spirit Breaker Bull Rush lifts the 550 move-speed cap
//         (`derived_stats/scripted_modifiers.rs:1516`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: modifier_spirit_breaker_bull_rush_intrinsic omits self.unbounded = true, clamping Spirit Breaker at 550 MS during Bull Rush"]
fn spirit_breaker_bull_rush_lifts_move_speed_cap() {
    let mut demo = SyntheticDemo::new(HERO_SPIRIT_BREAKER, HERO_ANTIMAGE);
    let base_ms = dotaoss_core::hero_def(HeroId::SPIRIT_BREAKER)
        .expect("spirit breaker def")
        .unit
        .move_speed;
    demo.rad_hero.move_speed = base_ms;

    let rush_cls = demo.add_modifier_name("modifier_spirit_breaker_bull_rush_intrinsic");
    let mut rush = ModSpec::new(Handle::new(10, 1).raw(), 1, rush_cls);
    rush.stack_count = 100; // +100% move speed -> 2 * base_ms (unbounded > 550)
    rush.caster_handle = Some(Handle::new(10, 1).raw());
    rush.duration = 4.0;
    demo.modifiers.push(rush);

    let replay = convert_and_validate(demo.build());
    let sb = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Spirit Breaker unit");

    let expected = Fixed::from_int(base_ms * 2);
    assert!(
        expected > Fixed::from_int(550),
        "setup sanity: 2 * base_ms ({expected}) exceeds 550 cap"
    );
    assert_eq!(
        sb.move_speed, expected,
        "Bull Rush sets UNBOUNDED_SPEED so +100% on {base_ms} base yields {expected}, not capped at 550"
    );
}

// ============================================================================
// DC-204: Death Prophet Exorcism level-25 talent grants UNSLOWABLE
//         (`derived_stats/scripted_modifiers.rs:945`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: derived_stats omits Death Prophet level-25 Exorcism unslowable talent (special_bonus_unique_death_prophet_4), applying enemy slows during Exorcism"]
fn death_prophet_exorcism_level_25_talent_grants_unslowable() {
    let mut demo = SyntheticDemo::new(HERO_DEATH_PROPHET, HERO_QUEEN_OF_PAIN);
    let base_ms = dotaoss_core::hero_def(HeroId::DEATH_PROPHET)
        .expect("dp def")
        .unit
        .move_speed;
    demo.rad_hero.level = 25;
    demo.rad_hero.move_speed = base_ms;
    let exo_h = demo.give_rad_ability(30, "death_prophet_exorcism", 3);
    demo.give_rad_hidden_ability(31, "special_bonus_unique_death_prophet_4", 1);
    let slow_h = demo.give_dire_ability(32, "queenofpain_shadow_strike", 4);

    let exo_cls = demo.add_modifier_name("modifier_death_prophet_exorcism");
    let mut exo = ModSpec::new(Handle::new(10, 1).raw(), 1, exo_cls);
    exo.ability_level = 3;
    exo.caster_handle = Some(Handle::new(10, 1).raw());
    exo.ability_handle = Some(exo_h);
    exo.duration = 35.0;

    let slow_cls = demo.add_modifier_name("modifier_queenofpain_shadow_strike");
    let mut strike = ModSpec::new(Handle::new(10, 1).raw(), 2, slow_cls);
    strike.ability_level = 4;
    strike.caster_handle = Some(Handle::new(11, 1).raw());
    strike.ability_handle = Some(slow_h);
    strike.duration = 15.0;

    demo.modifiers.extend([exo, strike]);

    let replay = convert_and_validate(demo.build());
    let view = replay.snapshots.last().expect("snapshot");
    let dp = view
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Death Prophet unit");
    assert!(
        dp.effects.iter().any(|e| e.id == EffectId::EXORCISM),
        "setup sanity: Death Prophet wears EXORCISM"
    );
    let dp_talents = view
        .talents
        .iter()
        .find(|t| t.slot == SlotId::of::<0>())
        .expect("DP talents");
    assert!(
        dp_talents.learned.has(TalentSlot::new(7).expect("slot 7")),
        "setup sanity: special_bonus_unique_death_prophet_4 (slot 7) is learned"
    );

    // With unslowable talent learned, Exorcism ignores enemy Shadow Strike (-65% slow),
    // keeping move speed >= base_ms instead of dropping to ~103.
    assert!(
        dp.move_speed >= Fixed::from_int(base_ms),
        "Exorcism with special_bonus_unique_death_prophet_4 must be unslowable (>={base_ms} MS), got {}",
        dp.move_speed
    );
}

// ============================================================================
// DC-205: Armlet Unholy Strength omits +4 bonus armor during its initial 0.6s ramp
//         (`derived_stats/scripted_modifiers.rs:828`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: item_stats::unholy_strength hardcodes UNHOLY_RAMP_TICKS, granting +4 Armlet bonus armor immediately during the initial 0.6s ramp"]
fn armlet_unholy_strength_omits_bonus_armor_during_initial_ramp() {
    let mut demo = SyntheticDemo::new(HERO_MARS, HERO_ANTIMAGE);
    let base_armor = dotaoss_core::hero_def(HeroId::MARS)
        .expect("mars def")
        .unit
        .armor;
    demo.rad_hero.agility = 18.0; // +3.0 armor from agility
    let armlet_h = demo.give_rad_item(40, 0, "item_armlet");

    // SyntheticDemo final snapshot runs at game_time ~= 100.07s (server_tick = 3002).
    // Creating Unholy Strength at 99.9s leaves elapsed ~= 5 ticks (< UNHOLY_RAMP_TICKS = 18).
    let unholy_cls = demo.add_modifier_name("modifier_item_armlet_unholy_strength");
    let mut unholy = ModSpec::new(Handle::new(10, 1).raw(), 1, unholy_cls);
    unholy.creation_time = 99.9;
    unholy.duration = -1.0;
    unholy.caster_handle = Some(Handle::new(10, 1).raw());
    unholy.ability_handle = Some(armlet_h);
    demo.modifiers.push(unholy);

    let replay = convert_and_validate(demo.build());
    let mars = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Mars unit");
    assert!(
        mars.effects
            .iter()
            .any(|e| e.id == EffectId::UNHOLY_STRENGTH),
        "setup sanity: Mars wears UNHOLY_STRENGTH"
    );

    // During the initial 0.6s ramp (< 18 ticks), Armlet grants passive +6 armor + 3 AGI armor
    // + base_armor, NOT +4 unholy_bonus_armor until the ramp finishes.
    let expected = Fixed::from_int(base_armor + 3 + 6);
    assert_eq!(
        mars.armor, expected,
        "Armlet Unholy Strength must grant 0 unholy_bonus_armor while elapsed < 18 ticks (0.6s ramp)"
    );
}

// ============================================================================
// DC-206: `effect_intrinsic_controls` stale hardcoded arms disagree with core
//         `EffectDef::states` (`modifiers.rs:1544-1672`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: modifiers::effect_intrinsic_controls adds stale hardcoded control bits beyond core EffectDef::states (DISARMED on Huskar Inner Fire, ROOTED on Ringmaster Escape Act, STUNNED on Lone Druid True Form)"]
fn effect_intrinsic_controls_matches_core_states_without_stale_extra_bits() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_HUSKAR);
    // Co-occurring controls from other effects expose stale intrinsic bits on each effect.
    demo.rad_hero.state64 = S2_SILENCED | S2_DISARMED | S2_ROOTED | S2_MUTED | S2_STUNNED;

    let inner_cls = demo.add_modifier_name("modifier_huskar_inner_fire_disarm");
    let mut inner_fire = ModSpec::new(Handle::new(10, 1).raw(), 1, inner_cls);
    inner_fire.caster_handle = Some(Handle::new(11, 1).raw());
    inner_fire.duration = 4.0;

    let box_cls = demo.add_modifier_name("modifier_ringmaster_the_box_buff");
    let mut escape_box = ModSpec::new(Handle::new(10, 1).raw(), 2, box_cls);
    escape_box.caster_handle = Some(Handle::new(10, 1).raw());
    escape_box.duration = 3.25;

    let tf_cls = demo.add_modifier_name("modifier_lone_druid_true_form");
    let mut true_form = ModSpec::new(Handle::new(10, 1).raw(), 3, tf_cls);
    true_form.caster_handle = Some(Handle::new(10, 1).raw());
    true_form.duration = 40.0;

    demo.modifiers.extend([inner_fire, escape_box, true_form]);

    let replay = convert_and_validate(demo.build());
    let ld = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Lone Druid unit");

    let inner = ld
        .effects
        .iter()
        .find(|e| e.id == EffectId::HUSKAR_INNER_FIRE_DISARM)
        .expect("setup sanity: HUSKAR_INNER_FIRE_DISARM present");
    let boxed = ld
        .effects
        .iter()
        .find(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT)
        .expect("setup sanity: RINGMASTER_ESCAPE_ACT present");
    let form = ld
        .effects
        .iter()
        .find(|e| e.id == EffectId::LONE_DRUID_TRUE_FORM)
        .expect("setup sanity: LONE_DRUID_TRUE_FORM present");

    assert_eq!(
        inner.effective_controls & StatusFlags::DISARMED,
        0,
        "Huskar Inner Fire in 7.42a silences only and must not report DISARMED"
    );
    assert_eq!(
        boxed.effective_controls & StatusFlags::ROOTED,
        0,
        "Ringmaster Escape Act lets the boxed ally walk and must not report ROOTED"
    );
    assert_eq!(
        form.effective_controls & StatusFlags::STUNNED,
        0,
        "Lone Druid True Form is a 40s transformation buff and must not report STUNNED"
    );
}

// ============================================================================
// DC-207: Hidden ability cast enriches `EventKind::AbilityCast::level` from
//         `UnitView::hidden_abilities` (`convert/projection.rs:885`).
// ============================================================================

#[test]
#[ignore = "pv3 RED: enrich_ability_cast_events searches only unit.abilities, leaving EventKind::AbilityCast::level None for abilities in unit.hidden_abilities"]
fn hidden_ability_cast_enriches_level_from_hidden_abilities() {
    let mut demo = SyntheticDemo::new(HERO_KUNKKA, HERO_ANTIMAGE);
    demo.give_rad_ability(30, "kunkka_x_marks_the_spot", 4);
    demo.give_rad_hidden_ability(31, "kunkka_return", 4);
    demo.combat_log_names = vec!["npc_dota_hero_kunkka", "kunkka_return"];
    // CombatLog ABILITY entry with ability_level = 0 (unpopulated) forces fallback lookup.
    demo.extra_ticks = vec![ExtraTick {
        server_tick: 3004,
        ops: Vec::new(),
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_DATA_HLTV,
            encode_combat_log_ability(0, 1, TEAM_RADIANT as u32, 0, 100.1),
        )],
    }];

    let replay = convert_and_validate(demo.build());
    let kunkka = replay
        .snapshots
        .last()
        .expect("snapshot")
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.kind == UnitKind::Hero)
        .expect("Kunkka unit");
    assert!(
        kunkka
            .hidden_abilities()
            .iter()
            .any(|a| a.id == AbilityId::KUNKKA_RETURN && a.level == Some(4)),
        "setup sanity: KUNKKA_RETURN sits in hidden_abilities at level 4 (abilities={:?}, hidden={:?})",
        kunkka.abilities,
        kunkka.hidden_abilities()
    );
    let cast = replay
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::AbilityCast { ability, level, .. }
                if *ability == AbilityId::KUNKKA_RETURN =>
            {
                Some(*level)
            }
            _ => None,
        })
        .expect("setup sanity: AbilityCast for KUNKKA_RETURN emitted");
    assert_eq!(
        cast,
        Some(4),
        "enrich_ability_cast_events must fall back to unit.hidden_abilities when combat log omits ability_level"
    );
}
