//! synthetic RED parity and Fog-of-War tests (`DC-059`..`DC-070`).

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{AbilityId, EventKind, Fixed, HeroId, StatusFlags, Team};

// DC-059: `write_pause` re-emits `last_written_view` without re-emitting `SideFacts`.
// Because `SideProjector` already consumed `SideFacts` on the normal snapshot for that tick,
// enemy private ability swaps (`bex_shriek_stop`) leak onto the opponent's projected view on
// pause entry and exit.
#[test]
#[ignore = "pv3 RED: write_pause omits SideFacts and leaks enemy own-side ability swaps on pause"]
fn pause_snapshot_preserves_side_facts_enemy_bar_redaction() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_BEX);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.give_dire_ability(50, "bex_cosmic_horrors", 1);
    demo.give_dire_ability(51, "bex_eldritch_grasp", 1);
    demo.give_dire_ability(52, "bex_shriek_stop", 1);
    demo.give_dire_ability(53, "bex_howling_mass", 1);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(true))])],
        msgs: vec![],
    });
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3004,
        ops: vec![DeltaEnt::Update(1, vec![(&[0, 1], Val::Bool(false))])],
        msgs: vec![],
    });

    let decoded = convert_and_validate(demo.build());
    let paused_views: Vec<_> = decoded
        .rad_views
        .iter()
        .filter(|v| v.pause.is_some())
        .collect();
    assert!(
        !paused_views.is_empty(),
        "expected pause snapshots in Radiant projected stream"
    );
    for view in paused_views {
        let bex = view
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::BEX))
            .expect("Dire Bex visible to Radiant");
        assert!(
            !bex.abilities
                .iter()
                .any(|ab| ab.id == AbilityId::BEX_SHRIEK_STOP),
            "pause snapshot leaked private own-side swap BEX_SHRIEK_STOP to Radiant: {:?}",
            bex.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
        );
    }
}

// DC-060: `opposing_ability_bar` checks only `granted_by_scepter || granted_by_shard`,
// missing `BarRule::WithUpgrade(HeroUpgrade::Scepter)` abilities whose data rows do not carry
// `granted_by_scepter` (such as Pugna's `OBLIVION_SAVANT`).
#[test]
#[ignore = "pv3 RED: opposing_ability_bar omits BarRule::WithUpgrade(Scepter) abilities"]
fn opposing_ability_bar_hides_with_upgrade_bar_rule() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_PUGNA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.give_dire_ability(50, "pugna_nether_blast", 1);
    demo.give_dire_ability(51, "pugna_decrepify", 1);
    demo.give_dire_ability(52, "pugna_nether_ward", 1);
    demo.give_dire_ability(53, "pugna_oblivion_savant", 1);
    demo.give_dire_ability(54, "pugna_life_drain", 1);
    demo.give_dire_item(60, 0, "item_ultimate_scepter");

    let decoded = convert_and_validate(demo.build());
    let pugna = decoded.rad_views[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::PUGNA))
        .expect("Dire Pugna visible to Radiant");
    assert!(
        !pugna
            .abilities
            .iter()
            .any(|ab| ab.id == AbilityId::OBLIVION_SAVANT),
        "Radiant enemy view must hide BarRule::WithUpgrade(Scepter) OBLIVION_SAVANT: {:?}",
        pugna.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
}

// DC-061: `opposing_ability_bar` omits `BarRule::WhileEffectWithUpgrade` abilities such as
// Crystal Maiden's Scepter-gated `FREEZING_FIELD_STOP`.
#[test]
fn opposing_ability_bar_hides_while_effect_with_upgrade_bar_rule() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_CRYSTAL_MAIDEN);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.give_dire_ability(50, "crystal_maiden_crystal_nova", 1);
    demo.give_dire_ability(51, "crystal_maiden_frostbite", 1);
    demo.give_dire_ability(52, "crystal_maiden_brilliance_aura", 1);
    demo.give_dire_ability(53, "crystal_maiden_freezing_field_stop", 1);
    demo.give_dire_item(60, 0, "item_ultimate_scepter");

    let decoded = convert_and_validate(demo.build());
    let cm = decoded.rad_views[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
        .expect("Dire Crystal Maiden visible to Radiant");
    assert!(
        !cm.abilities
            .iter()
            .any(|ab| ab.id == AbilityId::FREEZING_FIELD_STOP),
        "Radiant enemy view must hide BarRule::WhileEffectWithUpgrade FREEZING_FIELD_STOP: {:?}",
        cm.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
}

// DC-062: `opposing_ability_bar` omits `own_side`-only active release sub-abilities
// (`HOODWINK_SHARPSHOOTER_RELEASE` and `TINY_TOSS_TREE`), leaking Hoodwink's Sharpshooter
// windup state onto the opposing team's ability bar.
#[test]
fn opposing_ability_bar_hides_hoodwink_sharpshooter_release() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_HOODWINK);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.give_dire_ability(50, "hoodwink_acorn_shot", 1);
    demo.give_dire_ability(51, "hoodwink_bushwhack", 1);
    demo.give_dire_ability(52, "hoodwink_scurry", 1);
    demo.give_dire_ability(53, "hoodwink_sharpshooter_release", 1);

    let decoded = convert_and_validate(demo.build());
    let hoodwink = decoded.rad_views[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::HOODWINK))
        .expect("Dire Hoodwink visible to Radiant");
    assert!(
        !hoodwink
            .abilities
            .iter()
            .any(|ab| ab.id == AbilityId::HOODWINK_SHARPSHOOTER_RELEASE),
        "Radiant enemy view must hide own-side-only HOODWINK_SHARPSHOOTER_RELEASE: {:?}",
        hoodwink.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
}

// DC-063: `opposing_ability_bar` restricts `own_side_ability_swap` with
// `.filter(|base| native.contains(base))`, so drafted or stolen own-side swaps carried by
// another hero body leak onto the opposing side's ability bar.
#[test]
fn opposing_ability_bar_redacts_non_native_own_side_swap() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_ANTIMAGE);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.give_dire_ability(50, "antimage_mana_break", 1);
    demo.give_dire_ability(51, "bex_shriek_stop", 1);

    let decoded = convert_and_validate(demo.build());
    let am = decoded.rad_views[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ANTIMAGE))
        .expect("Dire Anti-Mage visible to Radiant");
    assert!(
        !am.abilities
            .iter()
            .any(|ab| ab.id == AbilityId::BEX_SHRIEK_STOP),
        "Radiant enemy view must replace non-native BEX_SHRIEK_STOP with BEX_SHRIEK: {:?}",
        am.abilities.iter().map(|a| a.id).collect::<Vec<_>>()
    );
}

// DC-064: `ActiveProjectile::seen_by` unconditionally grants visibility to `self.team` and any
// team seeing the projectile's point, ignoring `TrackingPayload::hides_fogged_target()`.
// A Necrophos Death Pulse homing onto a fogged Dire hero leaks its flight and heading to Radiant
// even though the target is hidden in fog.
#[test]
fn hides_fogged_target_tracking_projectile_withheld_from_caster_team() {
    let mut demo = SyntheticDemo::new(HERO_NECROPHOS, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (450.0, 0.0);
    // Dire Lina is invisible/fogged to Radiant (not visible in Radiant's m_bNPCVisibleState).
    demo.rad_hidden_indices.push(demo.dire_hero.idx);
    let pulse_h = demo.give_rad_ability(50, "necrolyte_death_pulse", 1);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let proj_msg = encode_tracking_projectile(rad_h, dire_h, 400, false, Some(pulse_h), 77, 3001);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_TE_PROJECTILE, proj_msg)],
    });

    let decoded = convert_and_validate(demo.build());
    let leaked = decoded.rad_views.iter().any(|v| {
        v.projectiles
            .iter()
            .any(|p| p.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::DEATH_PULSE)))
    });
    assert!(
        !leaked,
        "DEATH_PULSE homing onto a fogged target must be withheld from Radiant's projected view"
    );
}

#[test]
fn static_unblockable_homing_spells_withhold_view_and_launch_for_fogged_target() {
    for (ab_key, expected_ab) in [
        ("visage_soul_assumption", AbilityId::SOUL_ASSUMPTION),
        ("dazzle_poison_touch", AbilityId::POISON_TOUCH),
        ("alchemist_berserk_potion", AbilityId::BERSERK_POTION),
        ("brewmaster_liquid_courage", AbilityId::LIQUID_COURAGE),
        ("arc_warden_spark_wraith", AbilityId::SPARK_WRAITH),
    ] {
        let mut demo = SyntheticDemo::new(HERO_NECROPHOS, HERO_LINA);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (450.0, 0.0);
        demo.rad_hidden_indices.push(demo.dire_hero.idx);
        let ab_h = demo.give_rad_ability(50, ab_key, 1);

        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let proj_msg = encode_tracking_projectile(rad_h, dire_h, 600, false, Some(ab_h), 78, 3001);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![],
            msgs: vec![(DOTA_UM_TE_PROJECTILE, proj_msg)],
        });

        let decoded = convert_and_validate(demo.build());
        let expected = Some(dotaoss_proto::Inflictor::Ability(expected_ab));
        let leaked_view = decoded
            .rad_views
            .iter()
            .any(|v| v.projectiles.iter().any(|p| p.inflictor == expected));
        let leaked_launch = decoded.rad_events.iter().any(|(_, evs)| {
            evs.iter().any(|ev| {
                matches!(
                    ev,
                    EventKind::ProjectileLaunched { inflictor, .. } if *inflictor == expected
                )
            })
        });
        assert!(
            !leaked_view && !leaked_launch,
            "{ab_key} homing onto a fogged enemy must withhold both ProjectileView and ProjectileLaunched from Radiant"
        );
    }
}

// DC-065: `ProjectileTracker::drain_events` (`resolve_target`) hardcodes
// `SeenBy { radiant: true, dire: true }` for attacked ground loot instead of using the loot's
// `seen_by`, leaking a remapped handle for a fogged ground item on `ProjectileLaunched`.
#[test]
fn attack_projectile_on_fogged_loot_does_not_leak_target_audience() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SNIPER);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.rad_hero.vision = Some((500, 500));
    // Dire Sniper stands inside Radiant's flat river vision, attacking a ground Tango dropped
    // far outside Radiant's 500-unit vision (at x = 1500).
    demo.dire_hero.pos = (100.0, -100.0);
    let tango_name = demo.add_entity_name("item_tango");
    demo.items.push(ItemSpec::new(60, tango_name, 1));
    demo.ground_items.push(GroundItemSpec {
        idx: 61,
        pos: (1500.0, 0.0),
        item_handle: Handle::new(60, 1).raw(),
    });

    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let loot_h = Handle::new(61, 1).raw();
    let atk_msg = encode_tracking_projectile(dire_h, loot_h, 1200, true, None, 88, 3001);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_TE_PROJECTILE, atk_msg)],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.rad_views.iter().all(|v| v.loot.is_empty()),
        "ground item at x=1500 must be hidden in Radiant fog"
    );
    let saw_launch = decoded.rad_events.iter().any(|(_, evs)| {
        evs.iter().any(|ev| {
            matches!(
                ev,
                EventKind::ProjectileLaunched {
                    inflictor: None,
                    ..
                }
            )
        })
    });
    assert!(
        saw_launch,
        "sanity check: Radiant sees Sniper launch the attack projectile from lit river ground"
    );
    let leaked_target = decoded.rad_events.iter().any(|(_, evs)| {
        evs.iter().any(|ev| {
            matches!(
                ev,
                EventKind::ProjectileLaunched {
                    target: Some(_),
                    inflictor: None,
                    ..
                }
            )
        })
    });
    assert!(
        !leaked_target,
        "ProjectileLaunched on a fogged ground item must not disclose a target handle to Radiant"
    );
}

// DC-066: `is_reveal_modifier` omits `modifier_sniper_assassinate`, even though `dotaoss_core`
// marks it `with_caster_sight(200, true)` (`true_sight_target = true`). An invisible enemy
// locked by Sniper's Assassinate is wrongly hidden (`seen_by.radiant = false`).
#[test]
fn sniper_assassinate_reveals_invisible_enemy() {
    let mut demo = SyntheticDemo::new(HERO_SNIPER, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.dire_hero.state64 = S2_INVISIBLE;
    let mod_idx = demo.add_modifier_name("modifier_sniper_assassinate");
    let mut m = ModSpec::new(Handle::new(demo.dire_hero.idx, 1).raw(), 0, mod_idx);
    m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    m.duration = 4.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let seen = decoded.rad_views[0]
        .units
        .iter()
        .any(|u| u.hero == Some(HeroId::RIKI));
    assert!(
        seen,
        "invisible Dire Riki afflicted by Radiant modifier_sniper_assassinate must be revealed to Radiant"
    );
}

// DC-067 (refuted by live Dota and `dotaoss_sim` `grimstroke/definition.rs:119`):
// `modifier_grimstroke_ink_trail_debuff` does NOT grant True Sight reveal, so an invisible
// enemy afflicted by Ink Trail must stay hidden from Grimstroke's team.
#[test]
fn grimstroke_ink_trail_does_not_reveal_invisible_enemy() {
    let mut demo = SyntheticDemo::new(HERO_GRIMSTROKE, HERO_RIKI);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    demo.dire_hero.state64 = S2_INVISIBLE;
    let mod_idx = demo.add_modifier_name("modifier_grimstroke_ink_trail_debuff");
    let mut m = ModSpec::new(Handle::new(demo.dire_hero.idx, 1).raw(), 0, mod_idx);
    m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    m.duration = 5.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let riki = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::RIKI))
        .expect("sanity: Riki must exist in the omniscient snapshot");
    assert_ne!(
        riki.statuses.bits & StatusFlags::INVISIBLE,
        0,
        "sanity: Riki must be invisible"
    );
    assert!(
        riki.effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::INK_TRAIL_DEBUFF),
        "sanity: Riki must carry Ink Trail debuff"
    );
    let seen = decoded.rad_views[0]
        .units
        .iter()
        .any(|u| u.hero == Some(HeroId::RIKI));
    assert!(
        !seen,
        "invisible Dire Riki afflicted by Radiant modifier_grimstroke_ink_trail_debuff must NOT be revealed to Radiant"
    );
}

// DC-068: `enrich_ability_cast_events` derives `AbilityCast`'s `SceneAudience` from raw
// `unit.seen_by` without suppressing disguised Mischief (`MISCHIEF_TRANSFORM`), so
// `SideProjector` delivers `EventKind::AbilityCast` to enemies and exposes Monkey King's disguise.
#[test]
#[ignore = "pv3 RED: AbilityCast SceneAudience leaks disguised Monkey King casts to enemies"]
fn mischief_disguised_ability_cast_does_not_leak_to_enemy() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_MONKEY_KING);
    demo.rad_hero.pos = (0.0, 0.0);
    // Beyond Mischief's 200-unit reveal radius, inside Radiant's normal vision.
    demo.dire_hero.pos = (500.0, 0.0);
    demo.give_dire_ability(50, "monkey_king_boundless_strike", 1);
    let mod_idx = demo.add_modifier_name("modifier_monkey_king_transform");
    let mut m = ModSpec::new(Handle::new(demo.dire_hero.idx, 1).raw(), 0, mod_idx);
    m.caster_handle = Some(Handle::new(demo.dire_hero.idx, 1).raw());
    m.creation_time = 95.0;
    m.duration = -1.0;
    demo.modifiers.push(m);
    demo.combat_log_names.push("npc_dota_hero_monkey_king");
    demo.combat_log_names.push("monkey_king_boundless_strike");
    let cast_msg = encode_combat_log_ability(0, 1, TEAM_DIRE as u32, 1, 100.067);
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(DOTA_UM_COMBAT_LOG_DATA_HLTV, cast_msg)],
    });

    let decoded = convert_and_validate(demo.build());
    // Sanity check: Monkey King is actually disguised as a melee creep in Radiant's view.
    assert!(
        decoded
            .rad_views
            .iter()
            .all(|v| v.units.iter().all(|u| u.hero != Some(HeroId::MONKEY_KING))),
        "Dire Monkey King under Mischief at 500 range should be disguised in Radiant's view"
    );
    let leaked_cast = decoded.rad_events.iter().any(|(_, evs)| {
        evs.iter()
            .any(|ev| matches!(ev, EventKind::AbilityCast { .. }))
    });
    assert!(
        !leaked_cast,
        "disguised Monkey King AbilityCast must not be delivered to Radiant's projected event stream"
    );
}

// DC-069: `UnitView::vision_grant` is populated only from Watcher `lit_for`, omitting
// Silencer's `modifier_silencer_last_word` (which grants 300 vision to the caster's team in
// `dotaoss_world` and feeds `SideProjector`'s geometric sight map).
#[test]
#[ignore = "pv3 RED: UnitView::vision_grant omits Silencer Last Word 300-radius caster sight"]
fn silencer_last_word_projects_enemy_vision_grant() {
    let mut demo = SyntheticDemo::new(HERO_SILENCER, HERO_LINA);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    let mod_idx = demo.add_modifier_name("modifier_silencer_last_word");
    let mut m = ModSpec::new(Handle::new(demo.dire_hero.idx, 1).raw(), 0, mod_idx);
    m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    m.duration = 4.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let lina = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Dire Lina present");
    assert_eq!(
        lina.vision_grant,
        Some((Team::Radiant, Fixed::from_int(300))),
        "modifier_silencer_last_word should grant (Radiant, 300) vision_grant on afflicted Dire Lina"
    );
}

// DC-070: `modifiers.rs` (`effect_intrinsic_controls`) unconditionally maps
// `EffectId::SHADOW_SHAMAN_VOODOO` to `HEX_BITS | StatusFlags::BROKEN`, attributing
// `StatusFlags::BROKEN` in `EffectView::effective_controls` even when a level-1 Shadow Shaman
// has not learned the level-15 break talent (`special_bonus_unique_shadow_shaman_7`).
#[test]
#[ignore = "pv3 RED: Shadow Shaman Hex effective_controls unconditionally sets BROKEN without talent"]
fn shadow_shaman_hex_without_talent_does_not_set_broken() {
    const S2_HEXED: u64 = 1 << 6;
    let mut demo = SyntheticDemo::new(HERO_SHADOW_SHAMAN, HERO_LINA);
    demo.rad_hero.level = 1;
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    // Dire Lina is simultaneously hexed by level-1 Shadow Shaman and broken by another source
    // (Silver Edge). Only the break source should claim `StatusFlags::BROKEN` in
    // `effective_controls`, never the untalented Shadow Shaman Hex.
    demo.dire_hero.state64 = S2_HEXED | S2_PASSIVES_DISABLED;
    demo.give_rad_ability(50, "shadow_shaman_voodoo", 1);
    let hex_idx = demo.add_modifier_name("modifier_shadow_shaman_voodoo");
    let mut m_hex = ModSpec::new(Handle::new(demo.dire_hero.idx, 1).raw(), 0, hex_idx);
    m_hex.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    m_hex.duration = 2.0;
    demo.modifiers.push(m_hex);

    let decoded = convert_and_validate(demo.build());
    let lina = decoded.snapshots[0]
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::LINA))
        .expect("Dire Lina present");
    let voodoo = lina
        .effects
        .iter()
        .find(|e| e.id == dotaoss_proto::EffectId::SHADOW_SHAMAN_VOODOO)
        .expect("SHADOW_SHAMAN_VOODOO effect present on Dire Lina");
    assert_ne!(
        voodoo.effective_controls & StatusFlags::HEXED,
        0,
        "sanity check: SHADOW_SHAMAN_VOODOO must report HEXED in effective_controls"
    );
    assert_eq!(
        voodoo.effective_controls & StatusFlags::BROKEN,
        0,
        "level-1 Shadow Shaman Hex without break talent must not claim StatusFlags::BROKEN in effective_controls"
    );
}
