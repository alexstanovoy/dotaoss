//! converter RED contract tests (`DC-318`..`DC-327`).
//!
//! Covers Grimstroke Dark Portrait public enemy-illusion disclosure, Hurricane Pike enemy push
//! forced movement, Visage alt-cast Summon Familiars recall cooldown projection, Alchemist
//! Chemical Rage BAT upper-bound semantics, broken aura-source zero-stack effect projection,
//! Berserker's Sabatons carrier-HP-scaled slow resistance, Debuff Immunity suppression of
//! Meteor Hammer burn and Slark Saltwater Shiv slows, Lotus Orb Echo Shell reflection
//! `ItemProc` emission, homing spell projectile impact/landed preservation on simultaneous
//! target deletion, and Templar Assassin Refraction per-instance barrier projection.

use crate::support::*;
use dotadem::Handle;
use dotaoss_proto::{
    AbilityId, BarrierKind, EffectId, EventKind, Fixed, FlightEnd, ForcedPhase, HeroId, Inflictor,
    ItemId, Team, Ticks, UnitKind, UnitView, WorldView,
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

/// DC-318: In Source 2 replays, Grimstroke's Dark Portrait spawns an enemy-copied hero illusion
/// wearing `modifier_illusion` (`ability_handle = None`) alongside `modifier_grimstroke_scepter_buff`
/// (`EffectId::DARK_PORTRAIT_BUFF`). Because `modifiers.rs:1244` projects `EffectId::ILLUSION`
/// with `inflictor: None` instead of `Some(Inflictor::Ability(AbilityId::DARK_PORTRAIT))`,
/// `dotaoss_core::disclosure::public_illusion_effect` returns false and `SideProjector` strips
/// `EffectId::ILLUSION` and clears `is_illusion` on enemy views, disguising the visibly public
/// Dark Portrait as a real hero.
#[test]
fn grimstroke_dark_portrait_illusion_projects_as_public_illusion_to_enemies() {
    let mut demo = SyntheticDemo::new(HERO_GRIMSTROKE, HERO_STORM_SPIRIT);
    demo.rad_hero.pos = (-200.0, 200.0);
    demo.dire_hero.pos = (100.0, -100.0);

    let gs_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dp_ab = demo.give_rad_ability(30, "grimstroke_scepter", 1);

    let storm_cls = demo.register_hero_class(HERO_STORM_SPIRIT);
    let mut portrait = HeroSpec::new(35, storm_cls, TEAM_RADIANT, 0);
    portrait.pos = (-50.0, 50.0);
    let portrait_h = Handle::new(portrait.idx, 1).raw();
    demo.extra_heroes.push(portrait);

    // Match Source 2 wire layout: `modifier_illusion` carries no ability handle while
    // `modifier_grimstroke_scepter_buff` identifies Dark Portrait.
    let illu_name = demo.add_modifier_name("modifier_illusion");
    let mut illu_mod = ModSpec::new(portrait_h, 0, illu_name);
    illu_mod.caster_handle = Some(gs_h);
    demo.modifiers.push(illu_mod);

    let dp_name = demo.add_modifier_name("modifier_grimstroke_scepter_buff");
    let mut dp_mod = ModSpec::new(portrait_h, 1, dp_name);
    dp_mod.caster_handle = Some(gs_h);
    dp_mod.ability_handle = Some(dp_ab);
    demo.modifiers.push(dp_mod);

    let decoded = convert_and_validate(demo.build());
    let own_portrait = decoded.rad_views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::STORM_SPIRIT))
        .expect("sanity: own-team view must contain the Radiant Dark Portrait unit");
    assert!(
        own_portrait.is_illusion
            && own_portrait
                .effects
                .iter()
                .any(|e| e.id == EffectId::DARK_PORTRAIT_BUFF),
        "sanity: own-team view must see Dark Portrait as an illusion with DARK_PORTRAIT_BUFF"
    );

    let enemy_portrait = decoded.dire_views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::STORM_SPIRIT))
        .expect("sanity: enemy view must see the Dark Portrait unit standing beside Dire");
    assert!(
        enemy_portrait.is_illusion
            && enemy_portrait
                .effects
                .iter()
                .any(|e| e.id == EffectId::ILLUSION),
        "enemy view must disclose Grimstroke Dark Portrait as a public illusion (is_illusion={}, effects={:?})",
        enemy_portrait.is_illusion,
        enemy_portrait
            .effects
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    );
}

/// DC-319: Hurricane Pike applies `modifier_item_hurricane_pike_active` to the caster and
/// `modifier_item_hurricane_pike_active_alternate` to the pushed enemy target. Because
/// `ModFlagTag::ForcedPush` (`modifiers.rs:388`) omits `modifier_item_hurricane_pike_active_alternate`,
/// pushed enemy heroes project `UnitView::forced == None` instead of `ForcedPhase::Pushed`.
#[test]
fn hurricane_pike_enemy_push_modifier_emits_forced_view() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_LION);
    demo.rad_hero.pos = (-100.0, 0.0);
    demo.dire_hero.pos = (100.0, 0.0);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
    let pike_h = demo.give_rad_item(30, 0, "item_hurricane_pike");

    let caster_push = demo.add_modifier_name("modifier_item_hurricane_pike_active");
    let mut m_caster = ModSpec::new(rad_h, 0, caster_push);
    m_caster.caster_handle = Some(rad_h);
    m_caster.ability_handle = Some(pike_h);
    m_caster.creation_time = 99.9;
    m_caster.duration = 0.2;
    demo.modifiers.push(m_caster);

    let enemy_push = demo.add_modifier_name("modifier_item_hurricane_pike_active_alternate");
    let mut m_enemy = ModSpec::new(dire_h, 0, enemy_push);
    m_enemy.caster_handle = Some(rad_h);
    m_enemy.ability_handle = Some(pike_h);
    m_enemy.creation_time = 99.9;
    m_enemy.duration = 0.2;
    demo.modifiers.push(m_enemy);

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let lina = find_hero(snap, Team::Radiant);
    let lion = find_hero(snap, Team::Dire);

    assert!(
        matches!(
            lina.forced,
            Some(ref f) if f.phase == ForcedPhase::Pushed
        ),
        "sanity: caster under modifier_item_hurricane_pike_active must project ForcedPhase::Pushed, got {:?}",
        lina.forced
    );
    assert!(
        matches!(
            lion.forced,
            Some(ref f) if f.phase == ForcedPhase::Pushed
        ),
        "enemy under modifier_item_hurricane_pike_active_alternate must project ForcedPhase::Pushed, got {:?}",
        lion.forced
    );
}

/// DC-320: When Visage toggles `visage_summon_familiars` into alt-cast mode (recall familiars),
/// Source 2 continues networking the 130s summon cooldown on `m_fCooldown`. `dotaoss_world`
/// (`project.rs:3230`, `visage.rs:501`) replaces `SUMMON_FAMILIARS.cooldown_left` with the
/// minimum `SUMMON_FAMILIARS_RECALL` cooldown across Visage's living Familiars (`0` when ready),
/// whereas `kit.rs:1265` always projects raw `m_fCooldown`.
#[test]
fn visage_alt_cast_summon_familiars_projects_familiar_recall_cooldown() {
    let run = |alt_cast: bool| -> (bool, Ticks, bool) {
        let mut demo = SyntheticDemo::new(HERO_VISAGE, HERO_LINA);
        let visage_h = Handle::new(demo.rad_hero.idx, 1).raw();

        let summon_name = demo.add_entity_name("visage_summon_familiars");
        let mut summon_ab = AbilitySpec::new(30, summon_name, 1);
        summon_ab.mana_cost = 150;
        summon_ab.altcast = alt_cast;
        let summon_h = Handle::new(summon_ab.idx, 1).raw();
        demo.abilities.push(summon_ab);
        demo.rad_hero.abilities.push(summon_h);

        // Spawn a living Visage Familiar whose recall ability is off cooldown (ready = 0).
        let fam_cls = demo.register_npc_class("CDOTA_Unit_VisageFamiliar");
        let fam_unit_name = demo.add_unit_name("npc_dota_visage_familiar1");
        let recall_name = demo.add_entity_name("visage_summon_familiars_recall");
        let recall_ab = AbilitySpec::new(31, recall_name, 1);
        let recall_h = Handle::new(recall_ab.idx, 1).raw();
        demo.abilities.push(recall_ab);

        let mut familiar = NpcSpec::new(32, fam_cls, TEAM_RADIANT, (-100.0, 0.0));
        familiar.owner_handle = visage_h;
        familiar.player_id = 0;
        familiar.unit_name_idx = Some(fam_unit_name);
        familiar.abilities.push(recall_h);
        demo.npcs.push(familiar);

        // Put `visage_summon_familiars` on ~45s remaining summon cooldown at t=100.067s.
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: vec![DeltaEnt::Update(
                30,
                vec![(&[2], Val::F32(145.0)), (&[8], Val::F32(130.0))],
            )],
            msgs: Vec::new(),
        });

        let decoded = convert_and_validate(demo.build());
        let snap = decoded.snapshots.last().expect("expected final snapshot");
        let visage = find_hero(snap, Team::Radiant);
        let summon_view = visage
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::SUMMON_FAMILIARS)
            .expect("sanity: SUMMON_FAMILIARS must appear on Visage's bar");
        let fam_alive = snap
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero && u.hp > 0);
        (summon_view.on, summon_view.cooldown_left(), fam_alive)
    };

    let (off_on, off_cd, off_fam) = run(false);
    assert!(
        !off_on && off_fam && off_cd.count() >= 1200,
        "sanity: with alt-cast OFF, SUMMON_FAMILIARS must report the ~45s summon cooldown (got on={off_on}, fam={off_fam}, cd={off_cd:?})"
    );

    let (alt_on, alt_cd, alt_fam) = run(true);
    assert!(
        alt_on && alt_fam,
        "sanity: with alt-cast ON, SUMMON_FAMILIARS must report on=true with a living Familiar (got on={alt_on}, fam={alt_fam})"
    );
    assert_eq!(
        alt_cd,
        Ticks::ZERO,
        "alt-cast SUMMON_FAMILIARS must project the living Familiar's ready recall cooldown (0 ticks), not the raw summon cooldown"
    );
}

/// DC-321: `dotaoss_world` (`stats/mod.rs:344, 2124`) models Alchemist's Chemical Rage as a
/// `BatPlan::upper_bound` cap (`bat = bat.min(cap)`), so rank-1 Chemical Rage (`1.2s` BAT) never
/// slows a unit whose active BAT is already faster (`1.0s` from Snapfire's Lil' Shredder).
/// `scripted_modifiers.rs:952` sets `self.bat = Some(1200)` unconditionally, overwriting the
/// faster `1.0s` BAT up to `1.2s`.
#[test]
fn chemical_rage_acts_as_bat_upper_bound_without_slowing_lower_bat() {
    let run = |hero: HeroClass, with_shredder: bool, with_chem_rage: bool| -> u32 {
        let mut demo = SyntheticDemo::new(hero, HERO_LINA);
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let mut next_mod_idx = 0;

        if with_shredder {
            let shred_ab = demo.give_rad_ability(30, "snapfire_lil_shredder", 4);
            let shred_mod_name = demo.add_modifier_name("modifier_snapfire_lil_shredder_buff");
            let mut m = ModSpec::new(rad_h, next_mod_idx, shred_mod_name);
            next_mod_idx += 1;
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(shred_ab);
            m.ability_level = 4;
            m.stack_count = 6;
            demo.modifiers.push(m);
        }
        if with_chem_rage {
            let rage_ab = demo.give_rad_ability(31, "alchemist_chemical_rage", 1);
            let rage_mod_name = demo.add_modifier_name("modifier_alchemist_chemical_rage");
            let mut m = ModSpec::new(rad_h, next_mod_idx, rage_mod_name);
            m.caster_handle = Some(rad_h);
            m.ability_handle = Some(rage_ab);
            m.ability_level = 1;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        let u = find_hero(&decoded.snapshots[0], Team::Radiant);
        u.attack_time.millis()
    };

    let alch_base = run(HERO_ALCHEMIST, false, false);
    let alch_rage = run(HERO_ALCHEMIST, false, true);
    assert!(
        alch_rage < alch_base,
        "sanity: rank-1 Chemical Rage must speed up Alchemist's 1.7s BAT (base={alch_base}ms, rage={alch_rage}ms)"
    );

    let snap_base = run(HERO_SNAPFIRE, false, false);
    let snap_shred = run(HERO_SNAPFIRE, true, false);
    let snap_both = run(HERO_SNAPFIRE, true, true);
    assert!(
        snap_shred < snap_base,
        "sanity: Lil' Shredder must lower Snapfire's BAT to 1.0s (base={snap_base}ms, shred={snap_shred}ms)"
    );
    assert_eq!(
        snap_both, snap_shred,
        "rank-1 Chemical Rage (1.2s BAT cap) must not slow Snapfire's faster 1.0s Lil' Shredder BAT (shred={snap_shred}ms, both={snap_both}ms)"
    );
}

/// DC-322: In `dotaoss_world` (`project.rs:3698`, `components/modifiers.rs:1220`), when the
/// source hero of a breakable passive aura (e.g. Crystal Maiden's Brilliance Aura) is Broken
/// (`PASSIVES_DISABLED`), affected units still carry the aura effect with `EffectView::stacks = Some(0)`.
/// `modifiers.rs:1250` never inspects whether the aura source is Broken, projecting `stacks: None`.
#[test]
fn breakable_aura_modifier_projects_zero_stacks_when_source_is_broken() {
    let run = |cm_broken: bool| -> Option<u32> {
        let mut demo = SyntheticDemo::new(HERO_CRYSTAL_MAIDEN, HERO_LION);
        let cm_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let aura_ab = demo.give_rad_ability(30, "crystal_maiden_brilliance_aura", 4);
        if cm_broken {
            demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
        }

        let lina_cls = demo.register_hero_class(HERO_LINA);
        let mut ally = HeroSpec::new(35, lina_cls, TEAM_RADIANT, 1);
        ally.pos = (-150.0, 0.0);
        let ally_h = Handle::new(ally.idx, 1).raw();
        demo.extra_heroes.push(ally);

        let aura_mod_name =
            demo.add_modifier_name("modifier_crystal_maiden_brilliance_aura_effect");
        let mut m = ModSpec::new(ally_h, 0, aura_mod_name);
        m.caster_handle = Some(cm_h);
        m.ability_handle = Some(aura_ab);
        m.ability_level = 4;
        m.aura = true;
        demo.modifiers.push(m);

        let decoded = convert_and_validate(demo.build());
        let ally_view = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::LINA))
            .expect("sanity: allied Lina must be present");
        let aura_eff = ally_view
            .effects
            .iter()
            .find(|e| e.id == EffectId::BRILLIANCE_AURA_EFFECT)
            .expect("sanity: BRILLIANCE_AURA_EFFECT must be projected on allied Lina");
        aura_eff.stacks
    };

    assert_eq!(
        run(false),
        None,
        "sanity: unbroken Crystal Maiden's Brilliance Aura projects stacks=None"
    );
    assert_eq!(
        run(true),
        Some(0),
        "broken Crystal Maiden's Brilliance Aura must project EffectView::stacks == Some(0) on affected allies"
    );
}

#[test]
fn overlapping_breakable_aura_stays_active_while_one_source_is_unbroken() {
    let run = |first_broken: bool, second_broken: bool| -> (usize, Option<u32>) {
        let mut demo = SyntheticDemo::new(HERO_CRYSTAL_MAIDEN, HERO_LION);
        let cm_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let aura_ab = demo.give_rad_ability(30, "crystal_maiden_brilliance_aura", 4);
        if first_broken {
            demo.rad_hero.state64 = S2_PASSIVES_DISABLED;
        }

        let rubick_cls = demo.register_hero_class(HERO_RUBICK);
        let mut second = HeroSpec::new(34, rubick_cls, TEAM_RADIANT, 1);
        second.pos = (-100.0, 0.0);
        if second_broken {
            second.state64 = S2_PASSIVES_DISABLED;
        }
        let second_h = Handle::new(second.idx, 1).raw();
        demo.extra_heroes.push(second);

        let lina_cls = demo.register_hero_class(HERO_LINA);
        let mut ally = HeroSpec::new(35, lina_cls, TEAM_RADIANT, 2);
        ally.pos = (-150.0, 0.0);
        let ally_h = Handle::new(ally.idx, 1).raw();
        demo.extra_heroes.push(ally);

        let aura_mod_name =
            demo.add_modifier_name("modifier_crystal_maiden_brilliance_aura_effect");
        for (slot, source_h) in [(0, cm_h), (1, second_h)] {
            let mut m = ModSpec::new(ally_h, slot, aura_mod_name);
            m.caster_handle = Some(source_h);
            m.aura_owner = Some(source_h);
            m.ability_handle = Some(aura_ab);
            m.ability_level = 4;
            m.aura = true;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        let ally_view = decoded.snapshots[0]
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.hero == Some(HeroId::LINA))
            .expect("sanity: allied Lina must be present");
        let auras: Vec<_> = ally_view
            .effects
            .iter()
            .filter(|e| e.id == EffectId::BRILLIANCE_AURA_EFFECT)
            .collect();
        (auras.len(), auras[0].stacks)
    };

    assert_eq!(
        run(true, false),
        (1, None),
        "when first Brilliance Aura source is broken and second is unbroken, deduplicated aura must remain active (stacks != Some(0))"
    );
    assert_eq!(
        run(true, true),
        (1, Some(0)),
        "when all Brilliance Aura sources are broken, deduplicated aura must project stacks == Some(0)"
    );
}

/// DC-323: `dotaoss_core/src/item_stats.rs:213` and `dotaoss_world` (`stats/mod.rs:139, 735`)
/// scale Berserker's Sabatons active slow resistance (`40%`) by the carrier's current health
/// fraction (`hp / max_hp`, via `StatCurve::CarrierHpFrac`), yielding `40%` slow resist at 100%
/// HP but only `10%` at 25% HP. `scripted_modifiers.rs:854` applies the unscaled `40%` slow
/// resistance regardless of carrier HP.
#[test]
fn berserkers_sabatons_active_slow_resistance_scales_with_carrier_health_fraction() {
    let run = |hp: i32, with_sabatons_active: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_CRYSTAL_MAIDEN);
        demo.rad_hero.max_hp = 1000;
        demo.rad_hero.hp = hp;
        demo.rad_hero.move_speed = 300;

        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();
        let sab_h = demo.give_rad_item(30, 0, "item_berserkers_sabatons");
        let nova_ab = demo.give_dire_ability(31, "crystal_maiden_crystal_nova", 4);

        // Enemy rank-4 Crystal Nova (-50% move slow).
        let nova_mod = demo.add_modifier_name("modifier_crystal_maiden_crystal_nova");
        let mut m_slow = ModSpec::new(rad_h, 0, nova_mod);
        m_slow.caster_handle = Some(dire_h);
        m_slow.ability_handle = Some(nova_ab);
        m_slow.ability_level = 4;
        demo.modifiers.push(m_slow);

        if with_sabatons_active {
            let sab_mod = demo.add_modifier_name("modifier_item_berserkers_sabatons_active");
            let mut m_sab = ModSpec::new(rad_h, 1, sab_mod);
            m_sab.caster_handle = Some(rad_h);
            m_sab.ability_handle = Some(sab_h);
            demo.modifiers.push(m_sab);
        }

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots[0], Team::Radiant).move_speed
    };

    let slowed_no_active = run(1000, false);
    let full_hp_active = run(1000, true);
    let quarter_hp_active = run(250, true);

    assert!(
        full_hp_active > slowed_no_active,
        "sanity: active Berserker's Sabatons at 100% HP must outrun slowed baseline (no_active={slowed_no_active:?}, full_hp={full_hp_active:?})"
    );
    assert!(
        quarter_hp_active < full_hp_active,
        "Berserker's Sabatons slow resistance scales with carrier hp/max_hp (40% at 100% HP vs 10% at 25% HP), so 25% HP move_speed must be strictly lower than 100% HP (quarter={quarter_hp_active:?}, full={full_hp_active:?})"
    );
}

/// DC-324: Slark's Saltwater Shiv move-speed steal (`pierces_immunity: false`) is suppressed by
/// Debuff Immunity (`DEBUFF_IMMUNE`). Hand-listed `scripted_modifiers.rs:1106`
/// (`modifier_slark_saltwater_shiv_effect` enemy branch) omits `!context.debuff_immune`, slowing
/// Debuff Immune targets.
#[test]
fn saltwater_shiv_slow_is_suppressed_by_debuff_immunity() {
    let run = |with_shiv: bool, debuff_immune: bool| -> Fixed {
        let mut demo = SyntheticDemo::new(HERO_LINA, HERO_SLARK);
        demo.rad_hero.move_speed = 320;
        if debuff_immune {
            demo.rad_hero.state64 = S2_DEBUFF_IMMUNE;
        }
        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let dire_h = Handle::new(demo.dire_hero.idx, 1).raw();

        if with_shiv {
            let shiv_ab = demo.give_dire_ability(30, "slark_saltwater_shiv", 4);
            let shiv_mod = demo.add_modifier_name("modifier_slark_saltwater_shiv_effect");
            let mut m = ModSpec::new(rad_h, 0, shiv_mod);
            m.caster_handle = Some(dire_h);
            m.ability_handle = Some(shiv_ab);
            m.ability_level = 4;
            demo.modifiers.push(m);
        }

        let decoded = convert_and_validate(demo.build());
        find_hero(&decoded.snapshots[0], Team::Radiant).move_speed
    };

    let base_ms = run(false, false);
    let shiv_vul = run(true, false);
    assert!(
        shiv_vul < base_ms,
        "sanity: Saltwater Shiv ({shiv_vul:?}) must slow non-immune Lina (base={base_ms:?})"
    );

    let shiv_bkb = run(true, true);
    assert_eq!(
        shiv_bkb, base_ms,
        "DEBUFF_IMMUNE must suppress enemy Saltwater Shiv slow (got shiv={shiv_bkb:?}, expected base={base_ms:?})"
    );
}

/// DC-325: In `dotaoss_world` (`item_runtime/spell_shields.rs:353`), when Lotus Orb's Echo Shell
/// (`EffectId::LOTUS_ORB_REFLECT`) reflects a hostile unit-targeted spell back at the caster, it
/// emits `EventKind::ItemProc { item: ItemId::LOTUS_ORB, carrier: Some(target), target: Some(caster) }`.
/// `ItemProcs` (`convert/item_procs.rs`) has no Echo Shell reflection detection, dropping the
/// `ItemProc` event entirely.
#[test]
fn lotus_orb_echo_shell_reflection_emits_item_proc() {
    let mut demo = SyntheticDemo::new(HERO_LINA, HERO_LION);
    demo.rad_hero.pos = (-100.0, 0.0);
    demo.dire_hero.pos = (200.0, 0.0);

    let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let lotus_h = demo.give_rad_item(30, 0, "item_lotus_orb");
    let lotus_mod = demo.add_modifier_name("modifier_item_lotus_orb_active");
    let mut m = ModSpec::new(rad_h, 0, lotus_mod);
    m.caster_handle = Some(rad_h);
    m.ability_handle = Some(lotus_h);
    demo.modifiers.push(m);

    let lina_cl = add_cl_name(&mut demo, "npc_dota_hero_lina");
    let lion_cl = add_cl_name(&mut demo, "npc_dota_hero_lion");
    let hex_cl = add_cl_name(&mut demo, "lion_voodoo");

    // Hostile unit-targeted spell accompanied by live Source 2 Lotus Orb reflection cues
    // (`particles/items3_fx/lotus_orb_reflect.vpcf` + `Item.LotusOrb.Activate` on the wearer).
    let cl_hostile = encode_combat_log_ability_target(
        lion_cl,
        lina_cl,
        hex_cl,
        TEAM_DIRE as u32,
        TEAM_RADIANT as u32,
        4,
        100.067,
    );
    let reflect_particle =
        encode_particle_create_on_entity(82, "particles/items3_fx/lotus_orb_reflect.vpcf", rad_h);
    let mut sound_hash = vec![(2u8 << 3) | 5];
    sound_hash.extend_from_slice(
        &dotadem::name_hash::soundevent_hash("Item.LotusOrb.Activate").to_le_bytes(),
    );
    let reflect_sound = pb_msg(&[
        pb_i32(1, 95),
        sound_hash,
        pb_i32(3, demo.rad_hero.idx as i32),
    ]);

    demo.extra_ticks.push(ExtraTick {
        server_tick: 3002,
        ops: Vec::new(),
        msgs: vec![
            (
                DOTA_UM_COMBAT_LOG_BULK_DATA,
                encode_combat_log_bulk(&[cl_hostile]),
            ),
            (DOTA_UM_PARTICLE_MANAGER, reflect_particle),
            (
                dotadem::kinds::base_game_events::SOS_START_SOUND_EVENT,
                reflect_sound,
            ),
        ],
    });

    let decoded = convert_and_validate(demo.build());
    let snap = &decoded.snapshots[0];
    let lina = find_hero(snap, Team::Radiant);
    let lion = find_hero(snap, Team::Dire);
    assert!(
        lina.effects
            .iter()
            .any(|e| e.id == EffectId::LOTUS_ORB_ACTIVE),
        "sanity: Lina must carry active Lotus Orb Echo Shell modifier"
    );

    let cast_count = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                ev,
                EventKind::AbilityCast {
                    ability: AbilityId::HEX,
                    ..
                }
            )
        })
        .count();
    assert_eq!(
        cast_count, 1,
        "sanity: hostile Lion Hex AbilityCast event must be emitted"
    );

    let lotus_procs: Vec<_> = decoded
        .events
        .iter()
        .flat_map(|(_, evs)| evs.iter())
        .filter(|ev| {
            matches!(
                **ev,
                EventKind::Proc {
                    inflictor: Inflictor::Item(ItemId::LOTUS_ORB),
                    ..
                }
            )
        })
        .collect();
    assert_eq!(
        lotus_procs.len(),
        1,
        "paired particle + sound Echo Shell reflection must emit exactly one Lotus Orb proc: {lotus_procs:?}"
    );
    assert!(
        matches!(
            *lotus_procs[0],
            EventKind::Proc {
                inflictor: Inflictor::Item(ItemId::LOTUS_ORB),
                carrier,
                target,
            } if carrier == Some(lina.id) && target == Some(lion.id)
        ),
        "Lotus Orb Echo Shell reflection must emit EventKind::Proc {{ inflictor: Item(LOTUS_ORB), carrier: Some(lina), target: Some(lion) }}"
    );
}

/// DC-326: When a homing spell projectile (`TE_Projectile`, `is_attack = false`) reaches a creep
/// target on the exact tick the creep is killed and deleted without a separate
/// `TE_DestroyProjectile`, `ActiveProjectile::advance` (`projectiles.rs:148`) short-circuits on
/// `!(scene.is_active)(target_handle)` and returns `FlightEnd::Expired` before checking arrival
/// or corroborating combat-log spell damage, dropping `FlightEnd::Impact` and `EventKind::Landed`.
#[test]
fn homing_spell_projectile_killing_deleted_target_emits_impact_and_landed() {
    let run = |delete_on_impact: bool| -> (Option<FlightEnd>, bool) {
        let mut demo = SyntheticDemo::new(HERO_VENGEFUL, HERO_LINA);
        demo.rad_hero.pos = (0.0, 0.0);
        demo.dire_hero.pos = (2000.0, 0.0);

        let rad_h = Handle::new(demo.rad_hero.idx, 1).raw();
        let mm_h = demo.give_rad_ability(30, "vengefulspirit_magic_missile", 4);

        let creep_name = demo.add_unit_name("npc_dota_creep_badguys_melee");
        let mut creep = NpcSpec::new(40, CLS_CREEP_LANE, TEAM_DIRE, (360.0, 0.0));
        creep.hp = 100;
        creep.max_hp = 550;
        creep.unit_name_idx = Some(creep_name);
        let creep_h = Handle::new(creep.idx, 1).raw();
        demo.npcs.push(creep);

        let vs_cl = add_cl_name(&mut demo, "npc_dota_hero_vengefulspirit");
        let creep_cl = add_cl_name(&mut demo, "npc_dota_creep_badguys_melee");
        let mm_cl = add_cl_name(&mut demo, "vengefulspirit_magic_missile");

        // Launch Magic Missile at speed 1350 over 360u -> arrives in ~0.27s (~8 ticks).
        let launch = encode_tracking_projectile(rad_h, creep_h, 1350, false, Some(mm_h), 77, 3002);
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3002,
            ops: Vec::new(),
            msgs: vec![(DOTA_UM_TE_PROJECTILE, launch)],
        });
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3006,
            ops: Vec::new(),
            msgs: Vec::new(),
        });

        let mut impact_ops = Vec::new();
        let mut impact_msgs = Vec::new();
        if delete_on_impact {
            impact_ops.push(DeltaEnt::Delete(40));
            let dmg = encode_combat_log_damage_ex(
                vs_cl,
                creep_cl,
                Some(mm_cl),
                100,
                2,
                true,
                false,
                false,
                TEAM_RADIANT as u32,
                TEAM_DIRE as u32,
                100.333,
            );
            let death = encode_combat_log_death_ex(
                vs_cl,
                creep_cl,
                Some(mm_cl),
                true,
                false,
                TEAM_RADIANT as u32,
                TEAM_DIRE as u32,
                100.333,
            );
            impact_msgs.push((
                DOTA_UM_COMBAT_LOG_BULK_DATA,
                encode_combat_log_bulk(&[dmg, death]),
            ));
        }
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3010,
            ops: impact_ops,
            msgs: impact_msgs,
        });
        demo.extra_ticks.push(ExtraTick {
            server_tick: 3014,
            ops: Vec::new(),
            msgs: Vec::new(),
        });

        let decoded = convert_and_validate(demo.build());
        let missile_id = decoded
            .snapshots
            .iter()
            .flat_map(|s| s.projectiles.iter())
            .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)))
            .expect("sanity: Magic Missile homing projectile must appear in flight")
            .id;

        let end_reason = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .find_map(|ev| match *ev {
                EventKind::ProjectileEnded {
                    missile, reason, ..
                } if missile == missile_id => Some(reason),
                _ => None,
            });
        let saw_landed = decoded
            .events
            .iter()
            .flat_map(|(_, evs)| evs.iter())
            .any(|ev| {
                matches!(
                    *ev,
                    EventKind::Landed {
                        inflictor: Inflictor::Ability(AbilityId::MAGIC_MISSILE),
                        missile,
                        ..
                    } if missile == Some(missile_id)
                )
            });
        (end_reason, saw_landed)
    };

    let (survive_end, survive_landed) = run(false);
    assert_eq!(
        (survive_end, survive_landed),
        (Some(FlightEnd::Impact), true),
        "sanity: surviving creep target must produce FlightEnd::Impact and EventKind::Landed"
    );

    let (kill_end, kill_landed) = run(true);
    assert_eq!(
        (kill_end, kill_landed),
        (Some(FlightEnd::Impact), true),
        "homing Magic Missile killing and deleting a creep on the impact tick must still emit FlightEnd::Impact and EventKind::Landed"
    );
}

/// DC-327: In `dotaoss_world` (`templar_assassin.rs:157`, `project.rs:3605, 3626`), Templar
/// Assassin's Refraction lays one independent `ModifierKind::Barrier` of `shield_per_instance`
/// per charge, emitting `N` separate `BarrierView` entries (one per remaining instance) while
/// collapsing `EffectView` into a single `REFRACTION_ABSORB` row with `stacks = Some(N)`.
/// `barriers.rs:124` multiplies `shield_per_instance * stacks` into a single merged `BarrierView`.
#[test]
fn templar_assassin_refraction_projects_per_instance_barriers() {
    let mut demo = SyntheticDemo::new(HERO_TEMPLAR_ASSASSIN, HERO_LINA);
    let ta_h = Handle::new(demo.rad_hero.idx, 1).raw();
    let ref_ab = demo.give_rad_ability(30, "templar_assassin_refraction", 4);

    let ref_mod = demo.add_modifier_name("modifier_templar_assassin_refraction_absorb");
    let mut m = ModSpec::new(ta_h, 0, ref_mod);
    m.caster_handle = Some(ta_h);
    m.ability_handle = Some(ref_ab);
    m.ability_level = 4;
    m.stack_count = 6;
    demo.modifiers.push(m);

    let decoded = convert_and_validate(demo.build());
    let ta = find_hero(&decoded.snapshots[0], Team::Radiant);

    let eff = ta
        .effects
        .iter()
        .find(|e| e.id == EffectId::REFRACTION_ABSORB)
        .expect("sanity: REFRACTION_ABSORB effect must be projected on Templar Assassin");
    assert_eq!(
        eff.stacks,
        Some(6),
        "sanity: collapsed REFRACTION_ABSORB effect must report 6 stacks"
    );

    let per_instance = dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION_V
        .shield_per_instance
        .at(3)
        .int() as u32;
    let ref_barriers: Vec<_> = ta
        .barriers
        .iter()
        .filter(|b| b.effect == Some(EffectId::REFRACTION_ABSORB))
        .collect();
    assert!(
        !ref_barriers.is_empty() && ref_barriers.iter().all(|b| b.kind == BarrierKind::All),
        "sanity: Refraction must project All-damage BarrierView entries"
    );

    assert_eq!(
        ref_barriers.len(),
        6,
        "rank-4 Refraction with 6 charges must emit 6 per-instance BarrierView entries of {per_instance}/{per_instance} each, got {ref_barriers:?}"
    );
    for barrier in &ref_barriers {
        assert_eq!(
            (barrier.remaining, barrier.maximum),
            (per_instance, per_instance),
            "each unhit Refraction BarrierView must report {per_instance}/{per_instance}, got {barrier:?}"
        );
    }
}
