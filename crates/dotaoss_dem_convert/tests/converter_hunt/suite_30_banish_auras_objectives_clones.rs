//! converter RED contract tests (`DC-308`..`DC-317`).
//!
//! Covers Ringmaster Escape Act enemy visibility, Void Spirit Dissimilate hidden-body FoW leak,
//! Lich Sinister Gaze forced hypnotic walk speed, LinearFade item slow fractional precision,
//! broken aura-source suppression of breakable hero auras, Outpost readiness under active
//! capture, mobile `UnitDef` flying/spell-immune status inheritance on Visage Familiar and
//! Undying Zombie, living Tempest Double casts while primary Arc Warden is dead, Meepo clone
//! rune activation attribution, and immediate `EventKind::MegaCreeps` emission upon last enemy
//! barracks destruction.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, EffectId, EventKind, Fixed, HeroId, ItemId, ObjectiveReadiness, RuneKind,
    StatusFlags, Team, UnitKind, UnitView, WorldView,
};

fn add_cl_name(demo: &mut SyntheticDemo, name: &'static str) -> u32 {
    let idx = demo.combat_log_names.len() as u32;
    demo.combat_log_names.push(name);
    idx
}

fn find_hero(view: &WorldView, team: Team) -> &UnitView {
    view.units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == team && !u.is_illusion)
        .expect("expected real hero unit")
}

/// DC-308: In Source 2 replays, Ringmaster's Escape Act (`modifier_ringmaster_the_box_buff`)
/// sets `OUT_OF_GAME | INVULNERABLE` (`EF_NODRAW = 0`) on the boxed hero. Because
/// `modifiers.rs:464` (`BanishNodrawExempt`) omits `modifier_ringmaster_the_box_buff`,
/// `compute_unit_seen_by` (`convert.rs:5206`) treats `OUT_OF_GAME` as `hidden = true` and
/// sets `seen_by.enemy = false`, erasing the visible Escape Act box from the enemy's
/// `WorldView` contrary to `dotaoss_core/src/heroes/ringmaster/definition.rs:45` (no `HIDDEN_BODY`).
#[test]
#[ignore = "pv3 RED: compute_unit_seen_by hides Ringmaster Escape Act (OUT_OF_GAME) because BanishNodrawExempt omits modifier_ringmaster_the_box_buff"]
fn ringmaster_escape_act_box_remains_visible_to_enemies() {
    let run = |boxed: bool| -> (bool, bool, bool) {
        let mut demo = SyntheticDemo::new(HERO_RINGMASTER, HERO_LINA);
        // Flat mid river sightline so Dire Lina sees Radiant Ringmaster unimpeded.
        demo.rad_hero.pos = (-200.0, 200.0);
        demo.dire_hero.pos = (100.0, -100.0);
        if boxed {
            demo.rad_hero.state64 = S2_OUT_OF_GAME | S2_INVULNERABLE;
            let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
            let esc_ab = demo.give_rad_ability(30, "ringmaster_the_box", 4);
            let box_name = demo.add_modifier_name("modifier_ringmaster_the_box_buff");
            let mut m = ModSpec::new(rad_h, 0, box_name);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(esc_ab);
            m.ability_level = 4;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        let raw = &decoded.snapshots[0];
        let rm = find_hero(raw, Team::Radiant);
        let has_box = rm
            .effects
            .iter()
            .any(|e| e.id == EffectId::RINGMASTER_ESCAPE_ACT);
        let seen_dire = rm.seen_by.is_some_and(|s| s.dire);
        let in_dire_view = decoded.dire_views[0]
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::RINGMASTER));
        (has_box, seen_dire, in_dire_view)
    };

    let (_, base_seen, base_in_view) = run(false);
    assert!(
        base_seen && base_in_view,
        "sanity: unboxed Ringmaster standing beside Dire Lina must be visible to Dire"
    );

    let (has_box, box_seen, box_in_view) = run(true);
    assert!(
        has_box,
        "sanity: RINGMASTER_ESCAPE_ACT effect must be projected on boxed Ringmaster"
    );
    assert!(
        box_seen && box_in_view,
        "Ringmaster Escape Act box is visible to enemies (no HIDDEN_BODY), got seen_dire={box_seen}, in_dire_view={box_in_view}"
    );
}

/// DC-309: In Source 2 replays, Void Spirit's Dissimilate (`modifier_void_spirit_dissimilate_phase`)
/// appears with `OUT_OF_GAME | INVULNERABLE` and `EF_NODRAW = 0` on live ticks. Because
/// `modifiers.rs:466` puts `modifier_void_spirit_dissimilate_phase` into `BanishNodrawExempt`
/// and `tick_passes.rs:2134` sets `StatusFlags::HIDDEN_BODY` solely from `EF_NODRAW` (ignoring
/// `State::HIDDEN_BODY` on `EffectId::DISSIMILATE_PHASE` in `void_spirit/definition.rs:38`),
/// Void Spirit projects `HIDDEN_BODY = false` and `seen_by.enemy = true`, leaking his live
/// position/portal choice into the enemy team's `SideProjector` view.
#[test]
fn void_spirit_dissimilate_hides_body_and_redacts_enemy_sight() {
    let mut demo = SyntheticDemo::new(HERO_VOID_SPIRIT, HERO_LINA);
    demo.rad_hero.pos = (-200.0, 200.0);
    demo.dire_hero.pos = (100.0, -100.0);
    demo.rad_hero.state64 = S2_OUT_OF_GAME | S2_INVULNERABLE;

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let diss_ab = demo.give_rad_ability(30, "void_spirit_dissimilate", 4);
    let diss_name = demo.add_modifier_name("modifier_void_spirit_dissimilate_phase");
    let mut m = ModSpec::new(rad_h, 0, diss_name);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(diss_ab);
    m.ability_level = 4;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let raw = &decoded.snapshots[0];
    let vs = find_hero(raw, Team::Radiant);
    assert!(
        vs.effects
            .iter()
            .any(|e| e.id == EffectId::DISSIMILATE_PHASE),
        "sanity: DISSIMILATE_PHASE effect must be active on Void Spirit"
    );

    let hidden_body = vs.statuses.bits & StatusFlags::HIDDEN_BODY != 0;
    let seen_dire = vs.seen_by.is_some_and(|s| s.dire);
    let in_dire_view = decoded.dire_views[0]
        .units
        .iter()
        .any(|u| u.hero == Some(HeroId::VOID_SPIRIT));

    assert!(
        hidden_body && !seen_dire && !in_dire_view,
        "Void Spirit during Dissimilate must set HIDDEN_BODY and stay hidden from Dire (hidden_body={hidden_body}, seen_dire={seen_dire}, in_dire_view={in_dire_view})"
    );
}

/// DC-310: `derived_stats` completely omits `modifier_lich_sinister_gaze`. In `dotaoss_world`
/// (`lich.rs:772`, `stats/speed.rs:146-148`), Sinister Gaze enforces
/// `MoveRule::absolute(speed).and(MoveRule::limit(speed))` where
/// `speed = dist * destination% / channel_duration` (e.g. `500 * 46% / 2.0s = 115 MS` at
/// rank 4), overriding base speed and Haste. The converter leaves the victim at `315` / `550 MS`.
#[test]
fn lich_sinister_gaze_forces_hypnotic_walk_speed_over_haste() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LICH);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (500.0, 0.0);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let gaze_ab = demo.give_dire_ability(30, "lich_sinister_gaze", 4);
    let gaze_name = demo.add_modifier_name("modifier_lich_sinister_gaze");
    let haste_name = demo.add_modifier_name("modifier_rune_haste");

    let mut gm = ModSpec::new(rad_h, 0, gaze_name);
    gm.caster_handle = Some(dire_h);
    gm.ability_handle = Some(gaze_ab);
    gm.ability_level = 4;
    gm.creation_time = 99.5;
    gm.duration = 2.0;
    demo.modifiers.push(gm);

    let mut hm = ModSpec::new(rad_h, 1, haste_name);
    hm.caster_handle = Some(rad_h);
    demo.modifiers.push(hm);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let axe = find_hero(snap, Team::Radiant);
    let lich = find_hero(snap, Team::Dire);
    assert!(
        axe.effects
            .iter()
            .any(|e| e.id == EffectId::LICH_SINISTER_GAZE && e.caster == Some(lich.id)),
        "sanity: LICH_SINISTER_GAZE must be active on Axe with Lich as caster"
    );
    assert_eq!(
        axe.move_speed,
        Fixed::from_int(125),
        "rank-4 Sinister Gaze at 500u must force exact hypnotic walk speed (500 * 50% / 2.0s = 125 MS) even over Haste, got {}",
        axe.move_speed
    );
}

#[test]
fn lich_sinister_gaze_latches_initial_pull_speed_across_ticks_and_status_resist() {
    let move_axe = |x: f32| -> DeltaEnt {
        let (cx, cy, vx, vy) = s2_pos(x, 0.0);
        DeltaEnt::Update(
            10,
            vec![
                (&[0, 0], Val::U32(cx)),
                (&[0, 1], Val::U32(cy)),
                (&[0, 2], Val::F32(vx)),
                (&[0, 3], Val::F32(vy)),
            ],
        )
    };

    // Rank 4 Sinister Gaze cast from 400u (destination = 50%, duration = 2.0s -> 100 MS exact).
    // Pull speed must stay fixed at 100 MS even as Axe walks closer (360u, 280u, 210u) and wears Haste.
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LICH);
    demo.rad_hero.pos = (0.0, 0.0);
    demo.dire_hero.pos = (400.0, 0.0);
    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let gaze_ab = demo.give_dire_ability(30, "lich_sinister_gaze", 4);
    let gaze_name = demo.add_modifier_name("modifier_lich_sinister_gaze");
    let haste_name = demo.add_modifier_name("modifier_rune_haste");

    let mut gm = ModSpec::new(rad_h, 0, gaze_name);
    gm.caster_handle = Some(dire_h);
    gm.ability_handle = Some(gaze_ab);
    gm.ability_level = 4;
    gm.creation_time = 100.0;
    gm.duration = 2.0;
    demo.modifiers.push(gm);

    let mut hm = ModSpec::new(rad_h, 1, haste_name);
    hm.caster_handle = Some(rad_h);
    demo.modifiers.push(hm);

    // +0.4s (360u), +1.2s (280u), +1.9s (210u) from base_server_tick 3000 (100.0s).
    for (server_tick, axe_x) in [(3012, 40.0), (3036, 120.0), (3057, 190.0)] {
        demo.extra_ticks.push(ExtraTick {
            server_tick,
            ops: vec![move_axe(axe_x)],
            msgs: Vec::new(),
        });
    }

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded.snapshots.len() >= 4,
        "sanity: expected at least 4 snapshots at 0.0s, 0.4s, 1.2s, and 1.9s, got {}",
        decoded.snapshots.len()
    );
    for ((label, expected_dist), snap) in [
        ("0.0s (400u)", 400),
        ("0.4s (360u)", 360),
        ("1.2s (280u)", 280),
        ("1.9s (210u)", 210),
    ]
    .into_iter()
    .zip(&decoded.snapshots[..4])
    {
        let axe = find_hero(snap, Team::Radiant);
        let lich = find_hero(snap, Team::Dire);
        assert_eq!(
            lich.pos.x - axe.pos.x,
            Fixed::from_int(expected_dist),
            "sanity: Lich-to-Axe distance at {label} must equal {expected_dist}u, got {}",
            lich.pos.x - axe.pos.x
        );
        assert_eq!(
            axe.move_speed,
            Fixed::from_int(100),
            "Sinister Gaze cast from 400u must hold exact 100 MS at {label}, got {}",
            axe.move_speed
        );
    }

    // Status Resistance shortening duration to 1.0s doubles pull speed (400 * 50% / 1.0s = 200 MS)
    // and likewise remains latched as Axe walks toward Lich.
    let mut sr_demo = SyntheticDemo::new(HERO_AXE, HERO_LICH);
    sr_demo.rad_hero.pos = (0.0, 0.0);
    sr_demo.dire_hero.pos = (400.0, 0.0);
    let rad_h = Handle::new(sr_demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(sr_demo.dire_hero.idx, 1).raw();
    let gaze_ab = sr_demo.give_dire_ability(30, "lich_sinister_gaze", 4);
    let gaze_name = sr_demo.add_modifier_name("modifier_lich_sinister_gaze");

    let mut gm = ModSpec::new(rad_h, 0, gaze_name);
    gm.caster_handle = Some(dire_h);
    gm.ability_handle = Some(gaze_ab);
    gm.ability_level = 4;
    gm.creation_time = 100.0;
    gm.duration = 1.0;
    sr_demo.modifiers.push(gm);
    sr_demo.extra_ticks.push(ExtraTick {
        server_tick: 3015,
        ops: vec![move_axe(100.0)],
        msgs: Vec::new(),
    });

    let sr_decoded = convert_and_validate(sr_demo.build());
    assert!(sr_decoded.snapshots.len() >= 2);
    for ((label, expected_dist), snap) in [("0.0s (400u)", 400), ("0.5s (300u)", 300)]
        .into_iter()
        .zip(&sr_decoded.snapshots[..2])
    {
        let axe = find_hero(snap, Team::Radiant);
        let lich = find_hero(snap, Team::Dire);
        assert_eq!(
            lich.pos.x - axe.pos.x,
            Fixed::from_int(expected_dist),
            "sanity: SR Lich-to-Axe distance at {label} must equal {expected_dist}u, got {}",
            lich.pos.x - axe.pos.x
        );
        assert_eq!(
            axe.move_speed,
            Fixed::from_int(200),
            "Status-Resistance-shortened 1.0s Sinister Gaze must hold exact 200 MS at {label}, got {}",
            axe.move_speed
        );
    }
}

/// DC-311: `ActiveStats::add_buff` (`derived_stats.rs:370`) computes fading item slows via
/// integer division `(pace * left / total) as i32` before `percent_to_bp`, instead of
/// preserving fractional percentage via `dotaoss_core::faded(Fixed::from_int(pace), left, total)`
/// (`dotaoss_world` `fold.rs:161`). On Crippling Crossbow's 4.0s (120-tick) -65% linear-fade
/// slow, at `left = 60` ticks (-32.5% exact) Axe moves at `214.2 MS` (-32% truncated) instead
/// of `212.625 MS`, and at `left = 1` tick (-0.5417%) the slow truncates to `0%` (`315.0 MS`
/// instead of `~313.29 MS`).
#[test]
fn linear_fade_item_slow_preserves_fractional_percentage_until_expiry() {
    let run_with_left_ticks = |left_ticks: u32| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let xbow_it = demo.give_dire_item(30, 0, "item_crippling_crossbow");
        let slow_name = demo.add_modifier_name("modifier_item_crippling_crossbow");

        let mut m = ModSpec::new(rad_h, 0, slow_name);
        m.caster_handle = Some(dire_h);
        m.ability_handle = Some(xbow_it);
        m.duration = 4.0;
        // Snapshot 0 is at now_secs = 100.0s (tick 3000).
        m.creation_time = 100.0 - (120 - left_ticks) as f32 / 30.0;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let axe = find_hero(&decoded.snapshots[0], Team::Radiant);
        let eff = axe
            .effects
            .iter()
            .find(|e| e.id == EffectId::CRIPPLING_CROSSBOW)
            .expect("sanity: CRIPPLING_CROSSBOW must be active");
        assert_eq!(
            eff.time.map(|t| t.left.count()),
            Some(left_ticks),
            "sanity: CRIPPLING_CROSSBOW must have exactly {left_ticks} ticks left"
        );
        axe.move_speed
    };

    // Sanity control: at 120/120 ticks (-65% exact), 315 * 0.35 = 110.25 MS.
    let full = run_with_left_ticks(120);
    assert_eq!(
        full,
        Fixed::from_ratio(315 * 35, 100),
        "sanity: at 120/120 ticks (-65% exact), Axe moves at 110.25 MS"
    );

    // At 60/120 ticks (-32.5% exact), 315 * 0.675 = 212.625 MS (converter truncates to -32% = 214.2 MS).
    // At 1/120 tick (-0.5417%), Axe must still be slowed (< 315 MS; converter truncates to 0% = 315 MS).
    let half_way = run_with_left_ticks(60);
    let one_tick_left = run_with_left_ticks(1);
    assert!(
        half_way <= Fixed::from_ratio(2127, 10) && one_tick_left < Fixed::from_int(315),
        "LinearFade Crippling Crossbow slow must preserve fractional percentage (at 60/120 ticks ~212.625 MS, at 1/120 tick < 315 MS), got half={half_way}, left1={one_tick_left}"
    );
}

/// DC-312: `dotaoss_dem_convert` never inspects whether an aura modifier's source entity
/// (`caster_handle`) is Broken (`PASSIVES_DISABLED`). In `dotaoss_world`
/// (`components/modifiers.rs:1220` `disabled_in`, `stats/mod.rs:2870`, `shadow_fiend/kit.rs:148`),
/// breaking Shadow Fiend immediately suppresses his breakable Presence of the Dark Lord aura
/// (`modifier_nevermore_presence`) on nearby enemies even while the lingering aura modifier
/// stays present.
#[test]
fn broken_aura_source_suppresses_breakable_hero_auras_on_other_units() {
    let run = |with_presence: bool, sf_broken: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_SHADOW_FIEND);
        if sf_broken {
            demo.dire_hero.state64 = S2_PASSIVES_DISABLED;
        }
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let pres_ab = demo.give_dire_ability(30, "nevermore_dark_lord", 4);

        if with_presence {
            let pres_name = demo.add_modifier_name("modifier_nevermore_presence");
            let mut m = ModSpec::new(rad_h, 0, pres_name);
            m.caster_handle = Some(dire_h);
            m.ability_handle = Some(pres_ab);
            m.ability_level = 4;
            m.aura = true;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        let snap = &decoded.snapshots[0];
        let sf = find_hero(snap, Team::Dire);
        if sf_broken {
            assert!(
                sf.statuses.bits & StatusFlags::BROKEN != 0,
                "sanity: Shadow Fiend must have StatusFlags::BROKEN"
            );
        }
        find_hero(snap, Team::Radiant).armor
    };

    let base_armor = run(false, false);
    let unbroken_presence = run(true, false);
    let broken_presence = run(true, true);

    assert!(
        unbroken_presence < base_armor - Fixed::from_int(5),
        "sanity: unbroken rank-4 Shadow Fiend Presence must reduce Axe's armor (base={base_armor}, with_presence={unbroken_presence})"
    );
    assert_eq!(
        broken_presence, base_armor,
        "Broken Shadow Fiend must suppress Presence armor reduction on Axe (base={base_armor}, unbroken={unbroken_presence}, broken={broken_presence})"
    );
}

/// DC-313: `compute_objective_ready` (`convert/projection.rs:145`) never inspects active
/// `ability_capture` channels on Outposts. In `dotaoss_world` (`project.rs:1388-1399`), while
/// Radiant is actively channeling capture on a Neutral Outpost, Dire's readiness must be `false`
/// (`capturing.is_none_or(|held| held == side)`).
#[test]
fn outpost_being_captured_marks_opposing_team_objective_ready_false() {
    let run = |radiant_capturing: bool| -> ObjectiveReadiness {
        let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
        // Past 10:00 horn+objectives_open threshold so Outposts are open for capture.
        demo.base_server_tick = 22_000;
        demo.game_start_time = 90.0;
        demo.rad_hero.pos = (200.0, 0.0);

        if radiant_capturing {
            let cap_idx = 30u32;
            let cap_name = demo.add_entity_name("ability_capture");
            let mut cap_ab = AbilitySpec::new(cap_idx, cap_name, 1);
            // Active channel at tick 22000 -> now_secs = 22000/30 = 733.33s.
            cap_ab.channel_start_time = 731.0;
            demo.abilities.push(cap_ab);
            demo.rad_hero.abilities.push(Handle::new(cap_idx, 1).raw());
        }

        let mut outpost = NpcSpec::new(50, CLS_OUTPOST, TEAM_NEUTRAL, (250.0, 0.0));
        outpost.hp = 100;
        outpost.max_hp = 100;
        demo.npcs.push(outpost);

        let decoded = convert_and_validate(demo.build());
        let snap = &decoded.snapshots[0];
        if radiant_capturing {
            let axe = find_hero(snap, Team::Radiant);
            assert!(
                axe.action
                    .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel),
                "sanity: Radiant Axe must be actively channeling capture"
            );
        }
        snap.units
            .iter()
            .find(|u| u.id.index() == 50 && u.kind == UnitKind::Outpost)
            .expect("sanity: Neutral Outpost must be present")
            .objective_ready
            .expect("sanity: Outpost must have objective_ready")
    };

    let idle = run(false);
    assert_eq!(
        idle,
        ObjectiveReadiness {
            radiant: true,
            dire: true,
        },
        "sanity: uncontested Neutral Outpost must be ready for both teams"
    );

    let capturing = run(true);
    assert_eq!(
        capturing,
        ObjectiveReadiness {
            radiant: true,
            dire: false,
        },
        "Neutral Outpost actively being captured by Radiant must set dire=false, got {capturing:?}"
    );
}

/// DC-314: `unit_bodies::settle` (`convert/unit_bodies.rs:236-239`) applies `def.flies`
/// (`FLYING_MOVEMENT | FLYING_VISION`) and `def.spell_immune` (`MAGIC_IMMUNE`) only inside
/// `if is_a_thing(def)` (static structures, wards, and zero-speed invulnerables). In
/// `dotaoss_world` (`stats/mod.rs:3867-3872`, `project.rs:4015-4025`), EVERY unit inherits
/// `flies`, `flying_vision`, and `spell_immune` from its `UnitDef`, so mobile naturally-flying
/// Visage Familiars (`def.flies == true`) and naturally spell-immune Undying Tombstone Zombies
/// (`def.spell_immune == true`) omit `FLYING_MOVEMENT | FLYING_VISION` and `MAGIC_IMMUNE`
/// whenever Source 2 `m_nUnitState64` does not redundantly network those bits.
#[test]
fn mobile_units_inherit_unit_def_flies_and_spell_immune_statuses() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_AXE);
    let fam_cls = demo.register_npc_class("CDOTA_Unit_VisageFamiliar");
    let zom_cls = demo.register_npc_class("CDOTA_Unit_Undying_Zombie");
    let fam_name = demo.add_unit_name("npc_dota_visage_familiar1");
    let zom_name = demo.add_unit_name("npc_dota_unit_undying_zombie");
    let stone_cls = demo.register_npc_class("CDOTA_Unit_Earth_Spirit_Stone");
    let stone_name = demo.add_unit_name("npc_dota_earth_spirit_stone");

    let mut fam = NpcSpec::new(50, fam_cls, TEAM_RADIANT, (100.0, 0.0));
    fam.unit_name_idx = Some(fam_name);
    fam.hp = 500;
    fam.max_hp = 500;
    demo.npcs.push(fam);

    let mut zom = NpcSpec::new(51, zom_cls, TEAM_RADIANT, (200.0, 0.0));
    zom.unit_name_idx = Some(zom_name);
    zom.hp = 2;
    zom.max_hp = 2;
    demo.npcs.push(zom);

    // Sanity control: static Earth Spirit Stone (`is_a_thing == true`) DOES inherit def.flies.
    let mut stone = NpcSpec::new(52, stone_cls, TEAM_RADIANT, (300.0, 0.0));
    stone.unit_name_idx = Some(stone_name);
    stone.hp = 100;
    stone.max_hp = 100;
    demo.npcs.push(stone);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let fam_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 50)
        .expect("sanity: Visage Familiar present");
    let zom_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 51)
        .expect("sanity: Undying Zombie present");
    let stone_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 52)
        .expect("sanity: Earth Spirit Stone present");

    assert_eq!(
        fam_u.kind,
        UnitKind::CreepHero,
        "sanity: Visage Familiar projected as CreepHero"
    );
    assert_eq!(
        fam_u.summoned_by,
        Some(dotaoss_proto::Inflictor::Ability(
            AbilityId::SUMMON_FAMILIARS
        )),
        "sanity: Visage Familiar settled via UnitDef body"
    );
    assert_eq!(
        zom_u.summoned_by,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::UNDYING_BITE)),
        "sanity: Undying Zombie settled via UnitDef body"
    );
    let flying_bits = StatusFlags::FLYING_MOVEMENT | StatusFlags::FLYING_VISION;
    assert_eq!(
        stone_u.statuses.bits & flying_bits,
        flying_bits,
        "sanity: static Earth Spirit Stone inherits FLYING_MOVEMENT | FLYING_VISION from def.flies"
    );

    let fam_flying = fam_u.statuses.bits & flying_bits == flying_bits;
    let zom_immune = zom_u.statuses.bits & StatusFlags::MAGIC_IMMUNE != 0;
    assert!(
        fam_flying && zom_immune,
        "mobile units must inherit def.flies and def.spell_immune (familiar_bits={:#x}, zombie_bits={:#x})",
        fam_u.statuses.bits,
        zom_u.statuses.bits
    );
}

#[test]
fn visage_familiar_in_stone_form_does_not_inherit_flying_statuses() {
    let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_AXE);
    let fam_cls = demo.register_npc_class("CDOTA_Unit_VisageFamiliar");
    let fam_name = demo.add_unit_name("npc_dota_visage_familiar1");
    let stone_form_mod = demo.add_modifier_name("modifier_visage_summon_familiars_stone_form_buff");

    let mut flying_fam = NpcSpec::new(50, fam_cls, TEAM_RADIANT, (100.0, 0.0));
    flying_fam.unit_name_idx = Some(fam_name);
    flying_fam.hp = 500;
    flying_fam.max_hp = 500;
    demo.npcs.push(flying_fam);

    let mut stone_fam = NpcSpec::new(51, fam_cls, TEAM_RADIANT, (200.0, 0.0));
    stone_fam.unit_name_idx = Some(fam_name);
    stone_fam.hp = 500;
    stone_fam.max_hp = 500;
    demo.npcs.push(stone_fam);

    let stone_h = Handle::new(51, 1).raw();
    let mut m = ModSpec::new(stone_h, 0, stone_form_mod);
    m.caster_handle = Some(stone_h);
    m.duration = 6.0;
    m.creation_time = 99.0;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let flying_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 50)
        .expect("flying Visage Familiar present");
    let stone_u = snap
        .units
        .iter()
        .find(|u| u.id.index() == 51)
        .expect("Stone Form Visage Familiar present");

    let flying_bits = StatusFlags::FLYING_MOVEMENT | StatusFlags::FLYING_VISION;
    assert_eq!(
        flying_u.statuses.bits & flying_bits,
        flying_bits,
        "airborne Visage Familiar must keep FLYING_MOVEMENT | FLYING_VISION"
    );
    assert!(
        stone_u
            .effects
            .iter()
            .any(|e| e.id == EffectId::FAMILIAR_STONE_FORM),
        "sanity: grounded Familiar must wear FAMILIAR_STONE_FORM"
    );
    assert_eq!(
        stone_u.statuses.bits & flying_bits,
        0,
        "Visage Familiar in Stone Form must not inherit FLYING_MOVEMENT or FLYING_VISION (bits={:#x})",
        stone_u.statuses.bits
    );
}

/// DC-315: When Arc Warden's primary hero is dead (`m_lifeState == 2`, absent from `view.units`)
/// while his living Tempest Double (`is_illusion == false`) casts an ability or uses an item,
/// `events.rs:926` resolves `attacker_unit` to the dead primary hero, `bodies::name_who_cast`
/// returns empty `namesakes` because `view.unit(primary)` is `None`, and
/// `enrich_ability_cast_events` (`projection.rs:837`) searches only `u.is_illusion == true`
/// proxies (never `ItemUsed` and never non-illusion clones). Both `AbilityCast::caster` and
/// `ItemUsed::caster` point to the dead primary hero instead of the living Tempest Double.
#[test]
fn living_tempest_double_cast_while_primary_hero_dead_attributes_double() {
    let mut demo = SyntheticDemo::new(HERO_ARC_WARDEN, HERO_LINA);
    // Primary Arc Warden is dead on tick 3000.
    demo.rad_hero.life_state = 2;
    demo.rad_hero.hp = 0;
    demo.rad_hero.respawn_time = 130.0;
    demo.dire_hero.pos = (300.0, 0.0);

    // Living Tempest Double stands beside Dire Lina at (200, 0).
    let dbl_idx = 20u32;
    let dbl_h = Handle::new(dbl_idx, 1).raw();
    let flux_ab = demo.give_rad_ability(30, "arc_warden_flux", 4);
    let blink_it = demo.give_rad_item(31, 0, "item_blink");
    let mut dbl = HeroSpec::new(dbl_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    dbl.pos = (200.0, 0.0);
    dbl.abilities.push(flux_ab);
    dbl.items.push((0, blink_it));
    demo.extra_heroes.push(dbl);

    let td_mod = demo.add_modifier_name("modifier_arc_warden_tempest_double");
    let mut m = ModSpec::new(dbl_h, 0, td_mod);
    m.caster_handle = Some(Handle::new(demo.rad_hero.idx, 1).raw());
    demo.modifiers.push(m);

    let cl_aw = add_cl_name(&mut demo, "npc_dota_hero_arc_warden");
    let cl_flux = add_cl_name(&mut demo, "arc_warden_flux");
    let cl_blink = add_cl_name(&mut demo, "item_blink");

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[
                encode_combat_log_ability(cl_aw, cl_flux, TEAM_RADIANT as u32, 4, 100.0667),
                encode_combat_log_item(cl_aw, cl_blink, TEAM_RADIANT as u32, 100.0667),
            ]),
        )],
    });

    let primary_idx = demo.rad_hero.idx;
    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    assert!(
        snap.units.iter().all(|u| u.id.index() != primary_idx),
        "sanity: dead primary Arc Warden must not stand in snapshot units"
    );
    let double = snap
        .units
        .iter()
        .find(|u| u.id.index() == dbl_idx && !u.is_illusion)
        .expect("sanity: living Tempest Double must be present as non-illusion Hero");

    let cast_caster = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::AbilityCast {
                caster,
                ability: AbilityId::FLUX,
                ..
            } => Some(*caster),
            _ => None,
        })
        .expect("sanity: AbilityCast(FLUX) must be emitted");
    let item_caster = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::ItemUsed {
                caster,
                item: ItemId::BLINK_DAGGER,
                ..
            } => *caster,
            _ => None,
        })
        .expect("sanity: ItemUsed(BLINK) must be emitted");

    assert_eq!(
        (cast_caster, item_caster),
        (double.id, double.id),
        "Tempest Double casting FLUX and using BLINK while primary Arc Warden is dead must attribute Double ({:?}), got cast={cast_caster:?}, item={item_caster:?}",
        double.id
    );
}

/// DC-316: `project_combat_log_entry_inner` (`events.rs:1212`) hardcodes
/// `combat_log::PICKUP_RUNE` to `attacker_hero.or(target_hero)` (always the primary hero's
/// `EntityId`), ignoring clone bodies. When a Meepo clone picks up a Haste Rune across the map
/// while primary Meepo is in base, `EventKind::RuneActivated::unit` must name the clone entity
/// (`dotaoss_world` `rune.rs:380`), not the primary hero.
#[test]
fn meepo_clone_rune_pickup_attributes_clone_entity_on_rune_activated() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_LINA);
    demo.rad_hero.pos = (-6000.0, -6000.0);

    let dws_ab = demo.give_rad_ability(30, "meepo_divided_we_stand", 2);
    let clone_idx = 20u32;
    let clone_h = Handle::new(clone_idx, 1).raw();
    let mut clone = HeroSpec::new(clone_idx, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    clone.pos = (0.0, 0.0);
    clone.is_clone = true;
    clone.abilities.push(dws_ab);
    demo.extra_heroes.push(clone);

    // Haste rune (m_iRuneType = 1) stands right under the Meepo clone at (0, 0).
    demo.runes.push((60, (0.0, 0.0), 1));

    let cl_meepo = add_cl_name(&mut demo, "npc_dota_hero_meepo");
    let haste_mod = demo.add_modifier_name("modifier_rune_haste");

    // Tick 3002: rune disappears, clone receives modifier_rune_haste, and combat log reports PICKUP_RUNE.
    let mut hm = ModSpec::new(clone_h, 0, haste_mod);
    hm.caster_handle = Some(clone_h);
    hm.creation_time = 100.0667;
    hm.duration = 22.0;
    let hm_bytes = hm.encode();

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(60)],
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_BULK_DATA,
                encode_combat_log_bulk(&[encode_combat_log_pickup_rune(
                    cl_meepo,
                    TEAM_RADIANT as u32,
                    1, // Haste
                    100.0667,
                )]),
            ),
            (
                SVC_UPDATE_STRING_TABLE,
                update_string_table(5, &[(0, "0", Some(&hm_bytes))]),
            ),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let clone_unit = snap
        .units
        .iter()
        .find(|u| u.id.index() == clone_idx && !u.is_illusion)
        .expect("sanity: Meepo clone must be present as real Hero");

    let activated_unit = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .find_map(|ev| match ev {
            EventKind::RuneActivated {
                unit,
                kind: RuneKind::Haste,
                ..
            } => Some(*unit),
            _ => None,
        })
        .expect("sanity: EventKind::RuneActivated(Haste) must be emitted");

    assert_eq!(
        activated_unit, clone_unit.id,
        "Meepo clone picking up Haste Rune at (0, 0) must emit RuneActivated::unit = clone ({:?}), got {activated_unit:?}",
        clone_unit.id
    );
}

#[test]
fn two_meepo_clones_taking_same_kind_runes_together_attribute_each_clone() {
    let mut demo = SyntheticDemo::new(HERO_MEEPO, HERO_LINA);
    demo.rad_hero.pos = (-6000.0, -6000.0);

    let dws_ab = demo.give_rad_ability(30, "meepo_divided_we_stand", 3);
    let mut clone1 = HeroSpec::new(20, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    clone1.pos = (0.0, 0.0);
    clone1.is_clone = true;
    clone1.abilities.push(dws_ab);
    let mut clone2 = HeroSpec::new(21, demo.rad_hero.class_id, TEAM_RADIANT, 0);
    clone2.pos = (1000.0, 0.0);
    clone2.is_clone = true;
    clone2.abilities.push(dws_ab);
    demo.extra_heroes.push(clone1);
    demo.extra_heroes.push(clone2);

    // Two Haste runes vanish in the same tick under clone 1 (0, 0) and clone 2 (1000, 0).
    demo.runes.push((60, (0.0, 0.0), 1));
    demo.runes.push((61, (1000.0, 0.0), 1));

    let cl_meepo = add_cl_name(&mut demo, "npc_dota_hero_meepo");
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Delete(60), DeltaEnt::Delete(61)],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[
                encode_combat_log_pickup_rune(cl_meepo, TEAM_RADIANT as u32, 1, 100.0667),
                encode_combat_log_pickup_rune(cl_meepo, TEAM_RADIANT as u32, 1, 100.0667),
            ]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let c1 = snap
        .units
        .iter()
        .find(|u| u.id.index() == 20)
        .expect("clone 1")
        .id;
    let c2 = snap
        .units
        .iter()
        .find(|u| u.id.index() == 21)
        .expect("clone 2")
        .id;
    let mut activated: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter_map(|ev| match *ev {
            EventKind::RuneActivated {
                unit,
                kind: RuneKind::Haste,
                ..
            } => Some(unit),
            _ => None,
        })
        .collect();
    activated.sort_unstable();
    assert_eq!(
        activated,
        vec![c1, c2],
        "simultaneous same-kind rune pickups must attribute each clone rather than duplicating the first"
    );
}

/// DC-317: `tick_passes.rs:1224` emits `EventKind::MegaCreeps` only when the first Mega creep
/// spawns (up to 30 seconds after the last barracks falls, or never if the Ancient falls first).
/// In `dotaoss_world` (`fight.rs:408-417`), destroying the last standing enemy barracks emits
/// `EventKind::MegaCreeps { team: other_side(side) }` immediately on the barracks-destruction tick.
#[test]
#[ignore = "pv3 RED: tick_passes defers EventKind::MegaCreeps until a Mega creep spawns instead of emitting it immediately when the last enemy barracks falls"]
fn destroying_last_enemy_barracks_emits_mega_creeps_immediately() {
    let mut demo = SyntheticDemo::new(HERO_AXE, HERO_LINA);
    let rax_ename = demo.add_entity_name("bad_rax_melee_mid");
    let rax_uname = demo.add_unit_name("npc_dota_badguys_melee_rax_mid");

    let mut rax = NpcSpec::new(50, CLS_BARRACKS, TEAM_DIRE, (200.0, 0.0));
    rax.hp = 100;
    rax.max_hp = 2200;
    rax.entity_name_idx = Some(rax_ename);
    rax.unit_name_idx = Some(rax_uname);
    demo.npcs.push(rax);

    let cl_axe = add_cl_name(&mut demo, "npc_dota_hero_axe");
    let cl_rax = add_cl_name(&mut demo, "npc_dota_badguys_melee_rax_mid");

    // Tick 3002: Radiant Axe destroys Dire's final standing barracks (no Mega creeps spawned yet).
    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: vec![DeltaEnt::Update(
            50,
            vec![(&[5], Val::I32(2)), (&[6], Val::I32(0))],
        )],
        msgs: vec![(
            DOTA_UM_COMBAT_LOG_BULK_DATA,
            encode_combat_log_bulk(&[encode_combat_log_building_death(
                cl_axe,
                cl_rax,
                TEAM_RADIANT as u32,
                TEAM_DIRE as u32,
                100.0667,
            )]),
        )],
    });

    let decoded = convert_and_validate(demo.build());
    assert!(
        decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| matches!(
                ev,
                EventKind::StructureDestroyed {
                    team: Team::Dire,
                    kind: UnitKind::Barracks,
                    ..
                }
            )),
        "sanity: EventKind::StructureDestroyed for Dire's last Barracks must be emitted"
    );
    assert!(
        decoded
            .snapshots
            .last()
            .unwrap()
            .units
            .iter()
            .all(|u| !(u.kind == UnitKind::Barracks && u.team == Team::Dire)),
        "sanity: 0 Dire Barracks remain standing after destruction"
    );

    let has_mega = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .any(|ev| {
            matches!(
                ev,
                EventKind::MegaCreeps {
                    team: Team::Radiant
                }
            )
        });
    assert!(
        has_mega,
        "destroying Dire's last standing Barracks must immediately emit EventKind::MegaCreeps {{ team: Radiant }}"
    );
}
