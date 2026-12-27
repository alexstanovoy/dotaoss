//! RED contracts covering sticky `CombatUnits::fallen` across Spirit Bear resummon,
//! forced-movement `ForcedView` projections (Marci Rebound, Crystal Maiden Crystal Clone,
//! Monkey King Shard Boundless Strike, Roshan Grab and Throw), Bloodseeker Thirst zero-stack
//! unbounded speed, Centaur Horsepower 550 speed cap, and Disperser ally slow resistance
//! (`DC-215`..`DC-222`).

use crate::support::{
    AbilitySpec, CLS_ROSHAN, CLS_SPIRIT_BEAR, DOTA_UM_COMBAT_LOG_DATA_HLTV, DeltaEnt, ExtraTick,
    HERO_AXE, HERO_BLOODSEEKER, HERO_CENTAUR, HERO_CRYSTAL_MAIDEN, HERO_LINA, HERO_LONE_DRUID,
    HERO_MARCI, HERO_MONKEY_KING, HERO_SVEN, ModSpec, NpcSpec, S2_STUNNED, ST_ACTIVE_MODIFIERS,
    SVC_UPDATE_STRING_TABLE, SyntheticDemo, TEAM_DIRE, TEAM_NEUTRAL, TEAM_RADIANT, Val,
    convert_and_validate, encode_combat_log_unit_death, encode_modifier_removed,
    update_string_table,
};
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EffectId, EventKind, Fixed, ForcedPhase, HeroId, UnitKind};

// ---------------------------------------------------------------------------
// DC-215: CombatUnits::fallen must clear when a persistent unit respawns alive
// ---------------------------------------------------------------------------

#[test]
fn resummoned_spirit_bear_second_death_not_dropped_by_stale_fallen_set() {
    let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_AXE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (250.0, 0.0);

    let bear_uname = demo.add_unit_name("npc_dota_lone_druid_bear1");
    let mut bear = NpcSpec::new(25, CLS_SPIRIT_BEAR, TEAM_RADIANT, (200.0, 0.0));
    bear.unit_name_idx = Some(bear_uname);
    bear.owner_handle = Handle::new(10, 1).raw();
    bear.player_id = 0;
    bear.hp = 1100;
    bear.max_hp = 1100;
    demo.npcs.push(bear);

    demo.combat_log_names = vec!["npc_dota_hero_axe", "npc_dota_lone_druid_bear1"];

    // Tick 3002 (t = 100.067s): Dire Axe kills Spirit Bear for the first time.
    let death1 = encode_combat_log_unit_death(0, 1, TEAM_DIRE as u32, TEAM_RADIANT as u32, 100.067);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            25,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, death1)],
    });

    // Tick 3060 (t = 102.0s, < RETAIN_TICKS = 210): Lone Druid resummons the same Spirit Bear
    // entity back to life with full HP.
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3060,
        ops: vec![DeltaEnt::Update(
            25,
            vec![(&[5], Val::I32(0)), (&[6], Val::I32(1100))],
        )],
        msgs: Vec::new(),
    });

    // Tick 3120 (t = 104.0s): Dire Axe kills the resummoned Spirit Bear a second time.
    let death2 = encode_combat_log_unit_death(0, 1, TEAM_DIRE as u32, TEAM_RADIANT as u32, 104.0);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3120,
        ops: vec![DeltaEnt::Update(
            25,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, death2)],
    });

    let decoded = convert_and_validate(demo.build());
    let bear_id = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero && u.id.index() == 25)
        .expect("sanity: Spirit Bear present on initial snapshot")
        .id;

    let bear_deaths: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|&(tick, ref evs)| {
            evs.iter().filter_map(move |e| match e {
                EventKind::Died { unit, .. } if *unit == bear_id => Some(tick),
                _ => None,
            })
        })
        .collect();

    assert!(
        !bear_deaths.is_empty(),
        "sanity: first Spirit Bear death must emit EventKind::Died"
    );
    assert_eq!(
        bear_deaths.len(),
        2,
        "resummoned Spirit Bear's second death must also emit EventKind::Died instead of being suppressed by stale CombatUnits::fallen; deaths_at_ticks={bear_deaths:?}"
    );
}

// ---------------------------------------------------------------------------
// DC-216: Marci Rebound (modifier_marci_lunge_arc) projects ForcedView
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: modifiers omits modifier_marci_lunge_arc from ModFlagTag::ForcedAirborne, leaving UnitView::forced=None during Marci Rebound"]
fn marci_rebound_lunge_arc_projects_forced_airborne_view() {
    let mut demo = SyntheticDemo::new(HERO_MARCI, HERO_AXE);
    demo.rad_hero.state64 = S2_STUNNED;
    let rebound = demo.give_rad_ability(30, "marci_companion_run", 4);
    let arc_mod = demo.add_modifier_name("modifier_marci_lunge_arc");

    let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, arc_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(rebound);
    m.ability_level = 4;
    m.creation_time = 99.8;
    m.duration = 0.5;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.first().expect("initial snapshot");
    let marci = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MARCI))
        .expect("sanity: Marci unit present");

    let forced = marci.forced.expect(
        "Marci mid-Rebound (modifier_marci_lunge_arc, stunned) must project ForcedView; got None",
    );
    assert_eq!(
        forced.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::MARCI_REBOUND))
    );
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert!(
        forced.height > Fixed::ZERO
            && forced.height <= Fixed::from_int(dotaoss_core::MARCI_FORCED_HEIGHT),
        "Marci Rebound arc height must be in (0, {}]; got {:?}",
        dotaoss_core::MARCI_FORCED_HEIGHT,
        forced.height
    );
}

// ---------------------------------------------------------------------------
// DC-217: Crystal Maiden Crystal Clone hop projects ForcedView
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: modifiers omits modifier_crystal_maiden_crystal_clone from ModFlagTag::ForcedAirborne, leaving UnitView::forced=None during Crystal Clone hop"]
fn crystal_maiden_crystal_clone_hop_projects_forced_airborne_view() {
    let mut demo = SyntheticDemo::new(HERO_CRYSTAL_MAIDEN, HERO_AXE);
    let clone_ab = demo.give_rad_ability(30, "crystal_maiden_crystal_clone", 1);
    let hop_mod = demo.add_modifier_name("modifier_crystal_maiden_crystal_clone");

    let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, hop_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(clone_ab);
    m.ability_level = 1;
    m.creation_time = 99.85;
    m.duration = 0.3;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.first().expect("initial snapshot");
    let cm = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
        .expect("sanity: Crystal Maiden unit present");

    let forced = cm.forced.expect(
        "Crystal Maiden mid-Crystal Clone hop must project ForcedView without requiring stun; got None",
    );
    assert_eq!(
        forced.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::CRYSTAL_CLONE))
    );
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert!(
        forced.height > Fixed::ZERO
            && forced.height <= Fixed::from_int(dotaoss_core::CRYSTAL_CLONE_FORCED_HEIGHT),
        "Crystal Clone arc height must be in (0, {}]; got {:?}",
        dotaoss_core::CRYSTAL_CLONE_FORCED_HEIGHT,
        forced.height
    );
}

// ---------------------------------------------------------------------------
// DC-218: Monkey King Shard Boundless Strike spring projects ForcedView
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: modifiers omits modifier_monkey_king_boundless_strike_shard_movement from ModFlagTag::ForcedAirborne, leaving UnitView::forced=None"]
fn monkey_king_shard_boundless_strike_projects_forced_airborne_view() {
    let mut demo = SyntheticDemo::new(HERO_MONKEY_KING, HERO_AXE);
    demo.rad_hero.state64 = S2_STUNNED;
    let strike_ab = demo.give_rad_ability(30, "monkey_king_boundless_strike", 4);
    let spring_mod = demo.add_modifier_name("modifier_monkey_king_boundless_strike_shard_movement");

    let mut m = ModSpec::new(Handle::new(10, 1).raw(), 0, spring_mod);
    m.caster_handle = Some(Handle::new(10, 1).raw());
    m.ability_handle = Some(strike_ab);
    m.ability_level = 4;
    m.creation_time = 99.8;
    m.duration = 0.5;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.first().expect("initial snapshot");
    let mk = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MONKEY_KING))
        .expect("sanity: Monkey King unit present");

    let forced = mk
        .forced
        .expect("Monkey King Shard Boundless Strike spring must project ForcedView; got None");
    assert_eq!(
        forced.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(
            AbilityId::BOUNDLESS_STRIKE
        ))
    );
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert!(
        forced.height > Fixed::ZERO
            && forced.height <= Fixed::from_int(dotaoss_core::MONKEY_KING_LEAP_HEIGHT),
        "Boundless Strike arc height must be in (0, {}]; got {:?}",
        dotaoss_core::MONKEY_KING_LEAP_HEIGHT,
        forced.height
    );
}

// ---------------------------------------------------------------------------
// DC-219: Roshan Grab and Throw projects ForcedPhase::Held and Airborne
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: modifiers and derive_forced_view omit modifier_roshan_grab and modifier_roshan_grab_thrown, never projecting ForcedPhase::Held or Airborne"]
fn roshan_grab_and_throw_projects_forced_held_and_airborne_views() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_AXE);
    demo.rad_hero.state64 = S2_STUNNED;

    let grab_ab_name = demo.add_entity_name("roshan_grab_and_throw");
    demo.abilities.push(AbilitySpec::new(30, grab_ab_name, 1));
    let grab_ab_h = Handle::new(30, 1).raw();

    let rosh_uname = demo.add_unit_name("npc_dota_roshan");
    let mut rosh = NpcSpec::new(25, CLS_ROSHAN, TEAM_NEUTRAL, (100.0, 0.0));
    rosh.unit_name_idx = Some(rosh_uname);
    rosh.abilities.push(grab_ab_h);
    demo.npcs.push(rosh);

    let grab_mod = demo.add_modifier_name("modifier_roshan_grab");
    let thrown_mod = demo.add_modifier_name("modifier_roshan_grab_thrown");

    let mut m_grab = ModSpec::new(Handle::new(10, 1).raw(), 0, grab_mod);
    m_grab.caster_handle = Some(Handle::new(25, 1).raw());
    m_grab.ability_handle = Some(grab_ab_h);
    m_grab.creation_time = 99.8;
    m_grab.duration = 0.6;
    demo.modifiers.push(m_grab);

    let remove_grab = encode_modifier_removed(Handle::new(10, 1).raw(), 0, 1);
    let mut m_thrown = ModSpec::new(Handle::new(10, 1).raw(), 1, thrown_mod);
    m_thrown.caster_handle = Some(Handle::new(25, 1).raw());
    m_thrown.ability_handle = Some(grab_ab_h);
    m_thrown.creation_time = 100.0;
    m_thrown.duration = 0.6;
    let thrown_bytes = m_thrown.encode();
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3006,
        ops: Vec::new(),
        msgs: vec![(
            SVC_UPDATE_STRING_TABLE,
            update_string_table(
                ST_ACTIVE_MODIFIERS,
                &[
                    (0, "0", Some(remove_grab.as_slice())),
                    (1, "1", Some(thrown_bytes.as_slice())),
                ],
            ),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let roshan_grab = dotaoss_core::NeutralAbility::GrabAndThrow.id();

    let sven_grab = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("sanity: Sven on grab tick");
    let forced_held = sven_grab
        .forced
        .expect("Sven held by modifier_roshan_grab must project ForcedPhase::Held; got None");
    assert_eq!(
        forced_held.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(roshan_grab))
    );
    assert_eq!(forced_held.phase, ForcedPhase::Held);
    assert_eq!(forced_held.height, Fixed::ZERO);

    let sven_thrown = decoded.snapshots[1]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::SVEN))
        .expect("sanity: Sven on thrown tick");
    let forced_thrown = sven_thrown.forced.expect(
        "Sven thrown by modifier_roshan_grab_thrown must project ForcedPhase::Airborne; got None",
    );
    assert_eq!(
        forced_thrown.inflictor,
        Some(dotaoss_proto::Inflictor::Ability(roshan_grab))
    );
    assert_eq!(forced_thrown.phase, ForcedPhase::Airborne);
    assert!(
        forced_thrown.height > Fixed::ZERO,
        "Roshan thrown arc must report positive height; got {:?}",
        forced_thrown.height
    );
}

// ---------------------------------------------------------------------------
// DC-220: Bloodseeker Thirst lifts move speed cap even at 0 stacks
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: scripted_modifiers sets unbounded on modifier_bloodseeker_thirst only when delta.move_speed_bp > 0, capping Bloodseeker at 550 when enemies are full HP"]
fn bloodseeker_thirst_lifts_move_speed_cap_even_at_zero_stacks() {
    let mut demo = SyntheticDemo::new(HERO_BLOODSEEKER, HERO_AXE);
    demo.rad_hero.move_speed = 300;
    let thirst_ab = demo.give_rad_ability(30, "bloodseeker_thirst", 4);
    demo.give_rad_item(40, 0, "item_travel_boots_2");
    demo.give_rad_item(41, 1, "item_yasha");

    // Thirst active at 0 stacks (all enemy heroes at full HP).
    let thirst_mod = demo.add_modifier_name("modifier_bloodseeker_thirst");
    let mut mt = ModSpec::new(Handle::new(10, 1).raw(), 0, thirst_mod);
    mt.caster_handle = Some(Handle::new(10, 1).raw());
    mt.ability_handle = Some(thirst_ab);
    mt.ability_level = 4;
    mt.stack_count = 0;
    demo.modifiers.push(mt);

    // Allied Windrun / Dark Seer Surge +60% haste pushes speed well above 550:
    // (300 + 110) * (1 + 0.10 + 0.60) = 697.
    let windrun_mod = demo.add_modifier_name("modifier_windrunner_windrun");
    let mut mw = ModSpec::new(Handle::new(10, 1).raw(), 1, windrun_mod);
    mw.caster_handle = Some(Handle::new(10, 1).raw());
    mw.ability_level = 4;
    mw.creation_time = 99.0;
    mw.duration = 6.0;
    demo.modifiers.push(mw);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let bs = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::BLOODSEEKER))
        .expect("sanity: Bloodseeker unit");

    assert!(
        bs.abilities
            .iter()
            .any(|a| a.id == AbilityId::THIRST && a.level == Some(4)),
        "sanity: Bloodseeker has learned level-4 Thirst"
    );
    assert!(
        bs.move_speed > Fixed::from_int(550),
        "learned non-broken Thirst must keep Bloodseeker's move speed unbounded (> 550) even at 0 missing-HP stacks; got {:?}",
        bs.move_speed
    );
}

// ---------------------------------------------------------------------------
// DC-221: Centaur Warrunner Horsepower respects 550 move speed cap
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: derived_stats raises Centaur Horsepower speed cap to 600, diverging from dotaoss_world 550 cap"]
fn centaur_horsepower_respects_550_move_speed_cap() {
    let mut demo = SyntheticDemo::new(HERO_CENTAUR, HERO_AXE);
    demo.rad_hero.move_speed = 305;
    demo.rad_hero.strength = 200.0; // Horsepower grants +80 boots speed -> base+boots = 385.
    demo.give_rad_ability(30, "centaur_horsepower", 1);

    // +60% MS buff -> 385 * 1.60 = 616, capped at 550 in dotaoss_world (not 600).
    let windrun_mod = demo.add_modifier_name("modifier_windrunner_windrun");
    let mut mw = ModSpec::new(Handle::new(10, 1).raw(), 0, windrun_mod);
    mw.caster_handle = Some(Handle::new(10, 1).raw());
    mw.ability_level = 4;
    mw.creation_time = 99.0;
    mw.duration = 6.0;
    demo.modifiers.push(mw);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.last().expect("final snapshot");
    let centaur = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CENTAUR))
        .expect("sanity: Centaur unit");

    assert!(
        centaur.move_speed >= Fixed::from_int(550),
        "sanity: hasted Centaur reaches the 550 move speed cap; got {:?}",
        centaur.move_speed
    );
    assert_eq!(
        centaur.move_speed,
        Fixed::from_int(550),
        "Centaur Horsepower does not raise the 550 move speed cap in Dota 7.42a; got {:?}",
        centaur.move_speed
    );
}

// ---------------------------------------------------------------------------
// DC-222: Disperser ally Suppress buff applies 40% slow resistance
// ---------------------------------------------------------------------------

#[test]
#[ignore = "pv3 RED: scripted_modifiers applies only decaying haste for modifier_disperser_movespeed_buff and omits its 40% slow_resist"]
fn disperser_ally_suppress_buff_applies_forty_percent_slow_resistance() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    demo.rad_hero.move_speed = 300;
    let disperser = demo.give_rad_item(40, 0, "item_disperser");

    // Disperser ally buff in its final quarter (creation=96.5, duration=4.0, now=100.0 -> +25% haste + 40% slow resist).
    let disp_mod = demo.add_modifier_name("modifier_disperser_movespeed_buff");
    let mut md = ModSpec::new(Handle::new(10, 1).raw(), 0, disp_mod);
    md.caster_handle = Some(Handle::new(10, 1).raw());
    md.ability_handle = Some(disperser);
    md.creation_time = 96.5;
    md.duration = 4.0;
    demo.modifiers.push(md);

    // Enemy Venomous Gale level 4 (-50% slow).
    // With 40% slow resist: effective slow = -30%, net pct = +25% - 30% = -5% -> 285 MS.
    // Without slow resist: effective slow = -50%, net pct = +25% - 50% = -25% -> 225 MS.
    let gale_ab = demo.give_dire_ability(31, "venomancer_venomous_gale", 4);
    let gale_mod = demo.add_modifier_name("modifier_venomancer_venomous_gale");
    let mut mg = ModSpec::new(Handle::new(10, 1).raw(), 1, gale_mod);
    mg.caster_handle = Some(Handle::new(11, 1).raw());
    mg.ability_handle = Some(gale_ab);
    mg.ability_level = 4;
    mg.creation_time = 99.9;
    mg.duration = 15.0;
    demo.modifiers.push(mg);

    let decoded = convert_and_validate(demo.build());
    let snap = decoded.snapshots.first().expect("initial snapshot");
    let lina = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("sanity: Lina unit");

    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::DISPERSER_MOVESPEED_BUFF),
        "sanity: Lina wears EffectId::DISPERSER_SPEED"
    );
    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::VENOMANCER_VENOMOUS_GALE),
        "sanity: Lina wears enemy Venomous Gale slow"
    );
    assert!(
        lina.move_speed >= Fixed::from_int(275),
        "Disperser ally Suppress buff must apply 40% slow resistance (~285 MS instead of ~225 MS); got {:?}",
        lina.move_speed
    );
}
