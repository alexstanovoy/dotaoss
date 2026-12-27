//! converter RED-contract tests (`DC-288`..`DC-297`):
//! FoW true-sight aura liveness, specialist-body teleports, illusion passive inheritance,
//! post-fold Ebb and Flow speed, multiplicative channel move speed, base-damage percentage
//! attack roll scaling, clone/double combat-log attacker resolution, and delayed team
//! showcase capture.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    EffectId, EventKind, Fixed, HeroId, SlotId, Team, UnitKind, UnitView, WorldView,
};
use dotaoss_replay::meta::{DotaShowcaseScene, MetaRecord};

fn find_hero(view: &WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team && !u.is_illusion)
        .expect("primary hero must be present in snapshot")
}

/// DC-288: `is_truesight_aura_modifier` omits `modifier_item_ward_true_sight` (Sentry Ward),
/// `modifier_item_seer_stone_truesight`, `modifier_zuus_cloud_truesight`, and
/// `modifier_fountain_truesight_aura` even though all four are listed in `is_reveal_modifier`.
/// When a Sentry Ward dies (`m_lifeState == 2`) and its stale `modifier_item_ward_true_sight`
/// aura entry (`aura = true`) lingers on an invisible enemy hero, `requires_alive` evaluates
/// `false` and the dead Sentry Ward corpse leaks the invisible enemy into Radiant's view.
#[test]
#[ignore = "pv3 RED: is_truesight_aura_modifier omits modifier_item_ward_true_sight so a destroyed Sentry Ward leaks an invisible enemy hero"]
fn destroyed_sentry_ward_true_sight_aura_does_not_reveal_invisible_enemy() {
    let run = |sentry_life_state: i32| {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_RIKI);
        let sentry_cls = demo.register_npc_class("CDOTA_NPC_Observer_Ward_TrueSight");
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (300.0, 0.0);
        demo.dire_hero.state64 = S2_INVISIBLE;

        let mut sentry = NpcSpec::new(25, sentry_cls, TEAM_RADIANT, (200.0, 0.0));
        sentry.life_state = sentry_life_state;
        sentry.hp = if sentry_life_state == 0 { 200 } else { 0 };
        sentry.max_hp = 200;
        let sentry_name = demo.add_unit_name("npc_dota_sentry_wards");
        sentry.unit_name_idx = Some(sentry_name);
        demo.npcs.push(sentry);

        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let sentry_h = Handle::new(25, 1).raw();
        let ts_cls = demo.add_modifier_name("modifier_item_ward_true_sight");
        let mut m_ts = ModSpec::new(dire_h, 0, ts_cls);
        m_ts.caster_handle = Some(sentry_h);
        m_ts.aura = true;
        demo.modifiers.push(m_ts);

        let decoded = convert_and_validate(demo.build());
        let dire = find_hero(&decoded.snapshots[0], Team::Dire);
        let seen_radiant = dire.seen_by.is_some_and(|s| s.radiant);
        let in_rad_view = decoded.rad_views[0]
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::RIKI));
        (seen_radiant, in_rad_view)
    };

    // Sanity control: a living Sentry Ward with `modifier_item_ward_true_sight` reveals Riki.
    let (alive_seen, alive_in_view) = run(0);
    assert!(
        alive_seen && alive_in_view,
        "sanity: living Sentry Ward must reveal invisible Riki via modifier_item_ward_true_sight"
    );

    // Destroyed Sentry Ward (`m_lifeState == 2`) must NOT reveal invisible Riki.
    let (dead_seen, dead_in_view) = run(2);
    assert!(
        !dead_seen && !dead_in_view,
        "destroyed Sentry Ward corpse must not reveal invisible enemy hero: seen_radiant={dead_seen}, in_rad_view={dead_in_view}"
    );
}

/// DC-289: `Converter::build_teleports` looks up `modifier_teleporting` parents only in
/// `primary_hero_by_handle`, and `diff_teleports` resolves only `self.hero_entity_id`. When a
/// specialist body such as Lone Druid's Spirit Bear channels a Town Portal to an allied tower and
/// lands there, `WorldView::teleports` omits the channel and `EventKind::Teleported` is never
/// emitted, diverging from `dotaoss_world`'s `body_teleport` / `teleport_seat` contract.
#[test]
#[ignore = "pv3 RED: build_teleports and diff_teleports ignore non-primary specialist bodies, dropping TeleportView and EventKind::Teleported for Spirit Bear"]
fn specialist_body_town_portal_emits_teleport_view_and_teleported_event() {
    let run = |on_bear: bool| {
        let mut demo = SyntheticDemo::new(HERO_LONE_DRUID, HERO_AXE);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (-2000.0, 0.0);
        demo.give_rad_ability(30, "lone_druid_spirit_bear", 4);

        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let bear_idx = 20u32;
        let bear_h = Handle::new(bear_idx, 1).raw();
        let mut bear = NpcSpec::new(bear_idx, CLS_SPIRIT_BEAR, TEAM_RADIANT, (100.0, 0.0));
        bear.owner_handle = rad_h;
        bear.player_id = 0;
        bear.hp = 1800;
        bear.max_hp = 1800;
        bear.level = Some(4);
        let bear_name = demo.add_unit_name("npc_dota_lone_druid_bear4");
        bear.unit_name_idx = Some(bear_name);
        demo.npcs.push(bear);

        let tower_idx = 25u32;
        let tower_h = Handle::new(tower_idx, 1).raw();
        let mut tower = NpcSpec::new(tower_idx, CLS_TOWER, TEAM_RADIANT, (2500.0, 0.0));
        tower.hp = 1800;
        tower.max_hp = 1800;
        let tower_name = demo.add_unit_name("npc_dota_goodguys_tower1_mid");
        tower.unit_name_idx = Some(tower_name);
        demo.npcs.push(tower);

        let tp_target_h = if on_bear { bear_h } else { rad_h };
        let tp_target_idx = if on_bear { bear_idx } else { demo.rad_hero.idx };
        let tp_cls = demo.add_modifier_name("modifier_teleporting");
        let mut m_tp = ModSpec::new(tp_target_h, 0, tp_cls);
        m_tp.caster_handle = Some(tp_target_h);
        m_tp.creation_time = 99.0;
        m_tp.duration = 3.0;
        m_tp.v_end = Some((2500.0, 0.0, 128.0));
        m_tp.custom_entity = Some(tower_h);
        demo.modifiers.push(m_tp);

        // Next tick: TP finishes, modifier is removed, and the teleporting unit moves to the tower.
        let (cx, cy, vx, vy) = s2_pos(2500.0, 0.0);
        let removed_tp = encode_modifier_removed(tp_target_h, 0, 1);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Update(
                tp_target_idx,
                vec![
                    (&[0, 0], Val::U32(cx)),
                    (&[0, 1], Val::U32(cy)),
                    (&[0, 2], Val::F32(vx)),
                    (&[0, 3], Val::F32(vy)),
                ],
            )],
            msgs: vec![(
                SVC_UPDATE_STRING_TABLE,
                update_string_table(ST_ACTIVE_MODIFIERS, &[(0, "0", Some(&removed_tp))]),
            )],
        });

        let decoded = convert_and_validate(demo.build());
        let bear_present = decoded.snapshots[0]
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero && u.owner == Some(SlotId::of::<0>()));
        assert!(
            bear_present,
            "sanity: Spirit Bear must be projected with owner SlotId(0)"
        );
        let has_tp_view = decoded.snapshots[0]
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId::of::<0>());
        let landed_event = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(
                    ev,
                    EventKind::Teleported {
                        slot,
                        landed: true
                    } if *slot == SlotId::of::<0>()
                )
            });
        (has_tp_view, landed_event)
    };

    // Sanity control: primary hero teleporting emits both TeleportView and Teleported(landed=true).
    let (hero_view, hero_event) = run(false);
    assert!(
        hero_view && hero_event,
        "sanity: primary hero TP must project TeleportView and EventKind::Teleported(landed=true)"
    );

    // Spirit Bear teleporting must likewise project TeleportView and EventKind::Teleported.
    let (bear_view, bear_event) = run(true);
    assert!(
        bear_view && bear_event,
        "Spirit Bear Town Portal must project TeleportView and EventKind::Teleported(landed=true): view={bear_view}, event={bear_event}"
    );
}

/// DC-290: `ActiveStats::apply_passives` wraps `apply_attack_speed_passives` in `if !self.illusion`,
/// stripping Dark Seer's `AGGRANDIZE` innate (`+1` attack speed per point of Intelligence) from
/// Dark Seer illusions even though `IllusionPolicy::Inherits` grants Aggrandize to Manta illusions
/// in `dotaoss_world` and live Dota 7.42a.
#[test]
#[ignore = "pv3 RED: apply_passives skips apply_attack_speed_passives for illusions, stripping Dark Seer Aggrandize INT-to-attack-speed from illusions"]
fn dark_seer_illusion_inherits_aggrandize_int_attack_speed() {
    let mut demo = SyntheticDemo::new(HERO_DARK_SEER, HERO_AXE);
    demo.rad_hero.level = 10;
    demo.rad_hero.strength = 30.0;
    demo.rad_hero.agility = 20.0;
    demo.rad_hero.intelligence = 60.0;
    demo.give_rad_ability(30, "dark_seer_aggrandize", 1);

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.level = 10;
    ill.strength = 30.0;
    ill.agility = 20.0;
    ill.intelligence = 60.0;
    ill.is_phantom = true;
    let agg_name = demo.add_entity_name("dark_seer_aggrandize");
    demo.abilities.push(AbilitySpec::new(31, agg_name, 1));
    ill.abilities.push(Handle::new(31, 1).raw());
    demo.extra_heroes.push(ill);

    let ill_cls = demo.add_modifier_name("modifier_illusion");
    let mut m_ill = ModSpec::new(ill_h, 0, ill_cls);
    m_ill.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(m_ill);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::DARK_SEER) && u.is_illusion)
        .expect("sanity: Dark Seer illusion must be present in snapshot");

    assert_eq!(
        real.attack_speed,
        Fixed::from_int(180),
        "sanity: real Dark Seer must have 100 base + 20 AGI + 60 Aggrandize = 180 AS"
    );
    assert_eq!(
        illusion.attributes.intelligence,
        Fixed::from_int(60),
        "sanity: Dark Seer illusion must have 60 INT"
    );
    assert_eq!(
        illusion.attack_speed, real.attack_speed,
        "Dark Seer illusion must inherit Aggrandize INT-to-attack-speed (+60 AS -> 180, not 120): real={}, illusion={}",
        real.attack_speed, illusion.attack_speed
    );
}

/// DC-291: `compute_derived_stats` gates Elder Titan's `MOMENTUM` innate bonus armor (and level-25
/// attack speed) behind `&& !is_illusion`, omitting Momentum armor on Elder Titan illusions even
/// though `dotaoss_world` applies Momentum to every unbroken Elder Titan body including illusions.
#[test]
#[ignore = "pv3 RED: compute_derived_stats gates Elder Titan Momentum behind !is_illusion, stripping Momentum bonus armor from illusions"]
fn elder_titan_illusion_inherits_momentum_armor_and_attack_speed() {
    let mut demo = SyntheticDemo::new(HERO_ELDER_TITAN, HERO_AXE);
    demo.rad_hero.level = 11;
    demo.rad_hero.move_speed = 305;
    demo.rad_hero.agility = 18.0;
    demo.give_rad_ability(30, "elder_titan_momentum", 1);
    demo.give_rad_item(40, 0, "item_boots");

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.level = 11;
    ill.move_speed = 305;
    ill.agility = 18.0;
    ill.is_phantom = true;
    let mom_name = demo.add_entity_name("elder_titan_momentum");
    demo.abilities.push(AbilitySpec::new(31, mom_name, 1));
    ill.abilities.push(Handle::new(31, 1).raw());
    let boots_name = demo.add_entity_name("item_boots");
    demo.items.push(ItemSpec::new(41, boots_name, 0));
    ill.items.push((0, Handle::new(41, 1).raw()));
    demo.extra_heroes.push(ill);

    let ill_cls = demo.add_modifier_name("modifier_illusion");
    let mut m_ill = ModSpec::new(ill_h, 0, ill_cls);
    m_ill.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(m_ill);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ELDER_TITAN) && u.is_illusion)
        .expect("sanity: Elder Titan illusion must be present in snapshot");

    assert_eq!(
        real.move_speed,
        Fixed::from_int(350),
        "sanity: real Elder Titan with Boots must have 350 move speed (+45 bonus)"
    );
    assert_eq!(
        illusion.move_speed,
        Fixed::from_int(350),
        "sanity: Elder Titan illusion with Boots must have 350 move speed (+45 bonus)"
    );
    assert!(
        real.armor > Fixed::from_int(8),
        "sanity: real L11 Elder Titan with +45 MS must gain +5.625 Momentum armor (total ~8.625, got {:?})",
        real.armor
    );
    assert_eq!(
        illusion.armor, real.armor,
        "Elder Titan illusion must inherit Momentum armor from bonus move speed: real={:?}, illusion={:?}",
        real.armor, illusion.armor
    );
}

/// DC-292: `ActiveStats::apply_slow_resistance_passives` returns early on `if self.illusion`,
/// withholding Morphling's `EBB_AND_FLOW` Strength-based slow resistance (`0.25%` per STR) from
/// Morphling illusions even though `dotaoss_world`'s `StatOverlay::EbbAndFlow` grants illusions
/// the full Ebb and Flow overlay (attack range, move speed, and slow resistance).
#[test]
#[ignore = "pv3 RED: apply_slow_resistance_passives returns early for illusions, stripping Morphling Ebb and Flow slow resistance from illusions"]
fn morphling_illusion_inherits_ebb_and_flow_slow_resistance() {
    let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_CRYSTAL_MAIDEN);
    demo.rad_hero.move_speed = 285;
    demo.rad_hero.strength = 80.0;
    demo.rad_hero.agility = 20.0;
    demo.give_rad_ability(30, "morphling_ebb_and_flow", 1);
    let nova_ab = demo.give_dire_ability(35, "crystal_maiden_crystal_nova", 4);

    let ill_idx = 20u32;
    let ill_h = Handle::new(ill_idx, 1).raw();
    let mut ill = HeroSpec::new(ill_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    ill.pos = (100.0, 0.0);
    ill.move_speed = 285;
    ill.strength = 80.0;
    ill.agility = 20.0;
    ill.is_phantom = true;
    let ebb_name = demo.add_entity_name("morphling_ebb_and_flow");
    demo.abilities.push(AbilitySpec::new(31, ebb_name, 1));
    ill.abilities.push(Handle::new(31, 1).raw());
    demo.extra_heroes.push(ill);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let ill_cls = demo.add_modifier_name("modifier_illusion");
    let mut m_ill = ModSpec::new(ill_h, 0, ill_cls);
    m_ill.caster_handle = Some(rad_h);
    demo.modifiers.push(m_ill);

    let nova_cls = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
    for (slot, target_h) in [(1, rad_h), (2, ill_h)] {
        let mut m_nova = ModSpec::new(target_h, slot, nova_cls);
        m_nova.caster_handle = Some(dire_h);
        m_nova.ability_handle = Some(nova_ab);
        m_nova.ability_level = 4;
        demo.modifiers.push(m_nova);
    }

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let real = find_hero(snap, Team::Radiant);
    let illusion = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MORPHLING) && u.is_illusion)
        .expect("sanity: Morphling illusion must be present in snapshot");

    // Sanity: Crystal Nova rank 4 applies a 50% slow, and 80 STR Ebb and Flow gives 20% slow resist,
    // reducing the slow on real Morphling to 40% (so real.move_speed > unresisted 50% speed).
    assert!(
        real.move_speed < Fixed::from_int(200) && real.move_speed > Fixed::from_int(165),
        "sanity: real Morphling with 80 STR under 50% Crystal Nova slow must resist to ~40% slow (got {:?})",
        real.move_speed
    );
    assert_eq!(
        illusion.attributes.strength,
        Fixed::from_int(80),
        "sanity: Morphling illusion must carry 80 STR"
    );
    assert_eq!(
        illusion.move_speed, real.move_speed,
        "Morphling illusion must inherit Ebb and Flow slow resistance like real Morphling: real={:?}, illusion={:?}",
        real.move_speed, illusion.move_speed
    );
}

/// DC-293: `compute_derived_stats` feeds `EBB_AND_FLOW.move_speed_per_agi` (`+0.15 MS / AGI`) into
/// pre-fold `active.attribute_pace` (`MoveFold::flat`), causing percentage slows and bonuses to
/// scale the Agility speed bonus. `dotaoss_world` adds `EbbAndFlow::speed` in `settle_stat_overlays`
/// post-fold (`now.move_speed += agility.scale_pct(speed)`), unscaled by percentage slows.
#[test]
#[ignore = "pv3 RED: Ebb and Flow agility move speed is folded pre-slow in MoveFold::flat instead of added post-fold as in StatOverlay::EbbAndFlow"]
fn morphling_ebb_and_flow_move_speed_applies_post_fold_without_slow_scaling() {
    let run = |with_slow: bool| {
        let mut demo = SyntheticDemo::new(HERO_MORPHLING, HERO_CRYSTAL_MAIDEN);
        demo.rad_hero.move_speed = 285;
        demo.rad_hero.strength = 0.0;
        demo.rad_hero.agility = 100.0;
        demo.give_rad_ability(30, "morphling_ebb_and_flow", 1);
        let nova_ab = demo.give_dire_ability(35, "crystal_maiden_crystal_nova", 4);

        if with_slow {
            let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
            let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
            let nova_cls = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
            let mut m_nova = ModSpec::new(rad_h, 0, nova_cls);
            m_nova.caster_handle = Some(dire_h);
            m_nova.ability_handle = Some(nova_ab);
            m_nova.ability_level = 4;
            demo.modifiers.push(m_nova);
        }

        find_hero(
            &convert_and_validate(demo.build()).snapshots[0],
            Team::Radiant,
        )
        .move_speed
    };

    // Sanity control without slow: 285 base + 0.15 * 100 AGI = 300.0.
    assert_eq!(
        run(false),
        Fixed::from_int(300),
        "sanity: unslowed Morphling with 100 AGI must have 285 + 15 = 300 MS"
    );

    // Under 50% Crystal Nova slow (0 STR -> 0% slow resist):
    // Post-fold overlay = 285 * 0.5 + 15 = 157.5 (pre-fold erroneously yields (285 + 15) * 0.5 = 150.0).
    let slowed = run(true);
    assert_eq!(
        slowed,
        Fixed::from_ratio(315, 2),
        "Ebb and Flow +15 MS must apply post-fold (285 * 0.5 + 15 = 157.5), not pre-fold (150.0): got {slowed:?}"
    );
}

/// DC-294: `dotaoss_world` multiplies `UnitView::move_speed` by `ChannelPolicy::move_speed_pct`
/// post-fold during active channels (`1%` for Snapfire Mortimer Kisses, `65%` for Drow Ranger
/// Multishot). The converter omits `modifier_snapfire_mortimer_kisses` speed scaling entirely
/// (leaving 300 MS instead of 3 MS) and models `modifier_drow_ranger_multishot` as an additive
/// `-35%` slow bypassed by Haste/unslowable instead of multiplying speed by `65%`.
#[test]
#[ignore = "pv3 RED: converter omits ChannelPolicy::move_speed_pct for Snapfire Mortimer Kisses (1%) and models Drow Multishot as an additive slow bypassed by Haste"]
fn snapfire_mortimer_kisses_and_drow_multishot_apply_multiplicative_channel_speed() {
    // Part A: Snapfire Mortimer Kisses (`ChannelPolicy::move_speed_pct == 1`).
    let run_snapfire = |channeling: bool| {
        let mut demo = SyntheticDemo::new(HERO_SNAPFIRE, HERO_AXE);
        demo.rad_hero.move_speed = 300;
        let kisses_ab = demo.give_rad_ability(30, "snapfire_mortimer_kisses", 1);
        if channeling {
            let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
            let cls = demo.add_modifier_name("modifier_snapfire_mortimer_kisses");
            let mut m = ModSpec::new(rad_h, 0, cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(kisses_ab);
            demo.modifiers.push(m);
        }
        find_hero(
            &convert_and_validate(demo.build()).snapshots[0],
            Team::Radiant,
        )
        .move_speed
    };

    assert_eq!(
        run_snapfire(false),
        Fixed::from_int(300),
        "sanity: idle Snapfire must have 300 MS"
    );
    let snap_chan = run_snapfire(true);

    // Part B: Drow Ranger Multishot (`ChannelPolicy::move_speed_pct == 65`) under Haste Rune.
    let run_drow = |hasted: bool, channeling: bool| {
        let mut demo = SyntheticDemo::new(HERO_DROW_RANGER, HERO_AXE);
        demo.rad_hero.move_speed = 310;
        let multi_ab = demo.give_rad_ability(30, "drow_ranger_multishot", 1);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        if hasted {
            let haste_cls = demo.add_modifier_name("modifier_rune_haste");
            let mut m = ModSpec::new(rad_h, 0, haste_cls);
            m.caster_handle = Some(rad_h);
            demo.modifiers.push(m);
        }
        if channeling {
            let multi_cls = demo.add_modifier_name("modifier_drow_ranger_multishot");
            let mut m = ModSpec::new(rad_h, 1, multi_cls);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(multi_ab);
            demo.modifiers.push(m);
        }
        find_hero(
            &convert_and_validate(demo.build()).snapshots[0],
            Team::Radiant,
        )
        .move_speed
    };

    assert_eq!(
        run_drow(false, true),
        Fixed::from_ratio(310 * 65, 100),
        "sanity: bare Drow Multishot must be 201.5 MS"
    );
    assert_eq!(
        run_drow(true, false),
        Fixed::from_int(550),
        "sanity: Haste Rune alone must grant 550 MS"
    );
    let drow_hasted_chan = run_drow(true, true);
    assert_eq!(
        (snap_chan, drow_hasted_chan),
        (Fixed::from_int(3), Fixed::from_ratio(550 * 65, 100)),
        "Snapfire Mortimer Kisses (1% = 3.0) and Hasted Drow Multishot (65% = 357.5) must apply multiplicative ChannelPolicy::move_speed_pct: got snapfire={snap_chan:?}, drow={drow_hasted_chan:?}"
    );
}

/// DC-295: `AttackDamage::of` (`attack_damage.rs:64`) adds `told_bonus` (`m_iDamageBonus`)
/// directly to both `least` and `most` rolls (`roll + bonus`) when a non-illusion hero has
/// percentage base-damage modifiers (`change.whole.base_bp`), ignoring that `m_iDamageBonus`
/// holds `share(average, base_bp)` rather than `share(roll, base_bp)`. Under rank-3 Sven
/// God's Strength (+190% base damage) on base roll 60..100 (average 80, `m_iDamageBonus = 152`),
/// `dotaoss_world` projects `(174, 290)` while the converter emits `(212, 252)`.
#[test]
#[ignore = "pv3 RED: AttackDamage::of ignores change.whole.base_bp roll scaling when m_iDamageBonus is present, shifting attack_damage_min/max by average instead of each roll"]
fn hero_base_damage_percent_modifiers_scale_attack_damage_min_and_max_rolls() {
    let mut demo = SyntheticDemo::new(HERO_SVEN, HERO_LINA);
    // Base roll 60..100 (average 80) under rank-3 God's Strength (+190% base damage):
    // Source 2 reports m_iDamageBonus = floor(80 * 190 / 100) = 152 (HUD shown = 232).
    // Live Dota & dotaoss_world compute:
    //   attack_damage_min = 60 + floor(60 * 190 / 100) = 174
    //   attack_damage_max = 100 + floor(100 * 190 / 100) = 290
    demo.rad_hero.damage = (60, 100, 152);
    let gs_ab = demo.give_rad_ability(30, "sven_gods_strength", 3);

    let gs_mod = demo.add_modifier_name("modifier_sven_gods_strength");
    let mut gs = ModSpec::new(Handle::new(demo.rad_hero.idx, 1).raw(), 0, gs_mod);
    gs.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    gs.ability_handle = Some(gs_ab);
    gs.ability_level = 3;
    demo.modifiers.push(gs);

    let decoded = convert_and_validate(demo.build());
    let sven = find_hero(&decoded.snapshots[0], Team::Radiant);
    assert!(
        sven.effects.iter().any(|e| e.id == EffectId::GODS_STRENGTH),
        "sanity: Sven must wear GODS_STRENGTH"
    );
    assert_eq!(
        sven.attack_damage, 232,
        "sanity: HUD shown damage reflects average base + m_iDamageBonus (80 + 152 = 232)"
    );
    assert_eq!(
        (sven.attack_damage_min, sven.attack_damage_max),
        (174, 290),
        "base-damage percentage (+190% God's Strength) must scale min/max rolls individually (174..290), not shift both by average (212..252)"
    );
}

/// DC-296: `project_combat_log_entry_inner` resolves `attacker_unit` by returning
/// `named_attacker` (the primary hero's `EntityId`) immediately without calling
/// `CombatUnits::resolve(..., Wanted::Body, ..., target_at)`. When Arc Warden's Tempest Double
/// strikes or kills an enemy while the primary Arc Warden stands far away, `EventKind::Damaged::source`
/// and `EventKind::Died::killer` blame the distant primary hero instead of the Tempest Double.
#[test]
#[ignore = "pv3 RED: project_combat_log_entry_inner short-circuits attacker_unit to primary hero instead of resolving Wanted::Body for Tempest Double and Meepo clones"]
fn tempest_double_and_meepo_clone_damage_and_kills_attribute_clone_entity() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_LINA);
    // Primary Arc Warden stands in Radiant fountain far away from combat.
    demo.rad_hero.pos = (-6000.0, -6000.0);
    // Dire Lina stands at (2000, 0).
    demo.dire_hero.pos = (2000.0, 0.0);
    demo.dire_hero.hp = 120;
    demo.dire_hero.max_hp = 1000;

    // Tempest Double stands 100u away from Dire Lina at (1900, 0).
    let double_idx = 20u32;
    let double_h = Handle::new(double_idx, 1).raw();
    let mut double = HeroSpec::new(double_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    double.pos = (1900.0, 0.0);
    double.is_phantom = false;
    demo.extra_heroes.push(double);

    let td_cls = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    let mut m_td = ModSpec::new(double_h, 0, td_cls);
    m_td.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(m_td);

    let arc_cl = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push("npc_dota_hero_arc_warden");
    let lina_cl = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push("npc_dota_hero_lina");

    let dmg = encode_combat_log_damage(arc_cl, lina_cl, 120, 1, 100.066_666);
    let death = encode_combat_log_death_ex(
        arc_cl,
        lina_cl,
        None,
        true,
        true,
        TEAM_RADIANT as u32,
        TEAM_DIRE as u32,
        100.066_666,
    );
    let bulk = encode_combat_log_bulk(&[dmg, death]);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_BULK_DATA, bulk)],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let primary_id = snap
        .player(SlotId::of::<0>())
        .and_then(|p| p.unit)
        .expect("sanity: primary Arc Warden unit must exist");
    let double_id = snap
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ARC_WARDEN) && u.id != primary_id && !u.is_illusion)
        .expect("sanity: Tempest Double clone must be projected as non-illusion Hero body")
        .id;
    let lina_id = find_hero(snap, Team::Dire).id;

    let dmg_source = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::Damaged {
                source,
                target,
                amount: 120,
                ..
            } if *target == lina_id => Some(*source),
            _ => None,
        })
        .expect("sanity: Tempest Double attack must emit EventKind::Damaged(120)");

    let killer = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::Died { unit, killer, .. } if *unit == lina_id => Some(*killer),
            _ => None,
        })
        .expect("sanity: Tempest Double lethal blow must emit EventKind::Died");

    assert_eq!(
        (dmg_source, killer),
        (Some(double_id), Some(double_id)),
        "Tempest Double standing beside Dire Lina must be attributed as Damaged::source and Died::killer (double={double_id:?}, primary={primary_id:?}), got source={dmg_source:?}, killer={killer:?}"
    );
}

/// DC-297: `Converter::observe_showcase` creates `self.showcase = Some(...)` on the very first
/// `DOTA_STATE_TEAM_SHOWCASE` (8) tick even when `m_nTeamVersusScreen` / `m_flShowcaseTime`
/// have not yet replicated, and then returns early on every subsequent showcase tick without
/// backfilling empty scenes or players.
#[test]
#[ignore = "pv3 RED: observe_showcase locks self.showcase on the first DOTA_STATE_TEAM_SHOWCASE tick and ignores scenes that replicate on later showcase ticks"]
fn team_showcase_populates_when_roster_or_scenes_arrive_after_first_tick() {
    let run = |delayed_scenes: bool| {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
        demo.initial_game_state = 8; // DOTA_STATE_TEAM_SHOWCASE
        if !delayed_scenes {
            demo.extra_gr_fields.push((vec![0, 17, 2], Val::U32(1001)));
            demo.extra_gr_fields.push((vec![0, 18, 2], Val::F32(5.0)));
        } else {
            demo.extra_gr_fields.push((vec![0, 17, 2], Val::U32(0)));
            demo.extra_gr_fields.push((vec![0, 18, 2], Val::F32(0.0)));
        }

        // Tick 2: still in DOTA_STATE_TEAM_SHOWCASE; delayed versus-screen fields arrive now.
        if delayed_scenes {
            demo.extra_ticks.push(ExtraTick {
                server_tick: 3002,
                ops: vec![DeltaEnt::Update(
                    1,
                    vec![(&[0, 17, 2], Val::U32(1001)), (&[0, 18, 2], Val::F32(5.0))],
                )],
                msgs: vec![],
            });
        }

        // Exit team showcase into GAME_IN_PROGRESS (5) so Capture::record emits MetaRecord::DotaShowcase.
        let exit_tick = if delayed_scenes { 3004 } else { 3002 };
        demo.extra_ticks.push(ExtraTick {
            server_tick: exit_tick,
            ops: vec![DeltaEnt::Update(1, vec![(&[0, 0], Val::I32(5))])],
            msgs: vec![],
        });

        let (_, _, meta) = convert_and_validate_full(demo.build());
        meta.into_iter()
            .find_map(|rec| match rec {
                MetaRecord::DotaShowcase(showcase) => Some(showcase),
                _ => None,
            })
            .expect("sanity: exiting DOTA_STATE_TEAM_SHOWCASE must record MetaRecord::DotaShowcase")
    };

    let expected_scene = Some(DotaShowcaseScene {
        item_def: 1001,
        duration_ticks: 150,
    });
    // Sanity control: scenes present on the first showcase tick are captured.
    let immediate = run(false);
    assert_eq!(
        immediate.scenes[0], expected_scene,
        "sanity: Radiant showcase scene present on tick 1 must be recorded"
    );

    // Delayed scenes arriving on tick 2 (while still in DOTA_STATE_TEAM_SHOWCASE) must also be captured.
    let delayed = run(true);
    assert_eq!(
        delayed.scenes[0], expected_scene,
        "showcase scenes arriving on a subsequent DOTA_STATE_TEAM_SHOWCASE tick must not be dropped: got {:?}",
        delayed.scenes[0]
    );
}
