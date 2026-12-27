//! Emits standalone, idiomatic, compiling `dotaoss_testkit` Rust `#[test]` regression tests from
//! any [`ScenarioIr`] and Dota 7.42a [`OracleEvidence`].

use core::fmt::Write as _;
use std::collections::BTreeSet;

use dotaoss_proto::{TickRate, Ticks};

use super::catalog::{deg_to_forward_xy, resolve_neutral_key};
use super::ir::{
    AssertionIr, AssertionKind, CheatOpIr, ControlKindIr, CreepTierIr, DamageKindIr, DotaBugRef,
    HeroSetupIr, LaneCreepKindIr, ModifierSetupIr, OracleEvidence, OrderIr, Pos2, ScenarioIr,
    SpawnUnitKindIr, StatusFlagKind, StepIr, TeamIr, UnitSetupIr, WaitEventIr,
};

#[derive(Default)]
struct EmitUsage {
    proto_imports: BTreeSet<&'static str>,
    core_imports: BTreeSet<&'static str>,
    testkit_imports: BTreeSet<&'static str>,
    used_actors: BTreeSet<String>,
    hp_snapshots: BTreeSet<(String, String)>,
    xp_snapshots: BTreeSet<(String, String)>,
    uses_start_mark: bool,
    used_damage_windows: BTreeSet<String>,
    hero_ids: BTreeSet<String>,
}

/// Generates a clean, standalone Rust `#[test]` written strictly through `dotaoss_testkit`'s public
/// black-box causal API (zero `dotaoss_server` imports, zero raw tick calls, zero helper boilerplate).
#[must_use]
pub fn emit_dotaoss_testkit_rust(scenario: &ScenarioIr, evidence: &OracleEvidence) -> String {
    let tick_rate = TickRate::DOTA;
    let usage = scan_usage(scenario);
    let mut out = String::with_capacity(4096);
    let fn_name = sanitize_ident(&scenario.name);

    writeln!(
        out,
        "//! Auto-emitted regression test verified against Dota {}.",
        evidence.dota_build
    )
    .expect("write to String");
    if let Some(seed) = evidence.seed {
        writeln!(out, "//! Fuzzer seed: {seed}").expect("write to String");
    }
    if !evidence.summary.is_empty() {
        writeln!(out, "//! Summary: {}", evidence.summary).expect("write to String");
    }
    for diff in &evidence.diffs {
        writeln!(
            out,
            "//! Discrepancy @{} [{}] {}: DotaOSS={} vs dota={}",
            diff.checkpoint, diff.actor, diff.property, diff.dotaoss_value, diff.dota_value
        )
        .expect("write to String");
    }
    writeln!(out).expect("write to String");

    if !usage.core_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_core", &usage.core_imports);
    }
    if !usage.proto_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_proto", &usage.proto_imports);
    }
    writeln!(out, "use dotaoss_scenarios::Build as _;").expect("write to String");
    if !usage.testkit_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_testkit", &usage.testkit_imports);
    }
    writeln!(out).expect("write to String");
    writeln!(out, "#[test]").expect("write to String");
    writeln!(out, "fn {fn_name}() {{").expect("write to String");

    let hero_bindings: Vec<String> = scenario
        .setup
        .heroes
        .iter()
        .map(|h| {
            let var = sanitize_ident(&h.id);
            if usage.used_actors.contains(&h.id) {
                var
            } else {
                format!("_{var}")
            }
        })
        .collect();
    let hero_vars: Vec<String> = scenario
        .setup
        .heroes
        .iter()
        .map(|h| sanitize_ident(&h.id))
        .collect();

    let needs_mut = scenario_needs_mut(scenario);
    let srv_binding = if needs_mut { "mut s" } else { "s" };
    writeln!(
        out,
        "    let ({srv_binding}, [{}]) = ScenarioBuilder::new()",
        hero_bindings.join(", ")
    )
    .expect("write to String");
    writeln!(out, "        .seed({})", scenario.setup.seed).expect("write to String");
    writeln!(out, "        .all_vision({})", scenario.setup.all_vision).expect("write to String");
    if scenario.setup.disable_creeps {
        writeln!(out, "        .no_creeps()").expect("write to String");
    }
    if scenario.setup.wtf {
        writeln!(out, "        .wtf(true)").expect("write to String");
    }
    if let Some(night) = scenario.setup.night {
        writeln!(out, "        .{}()", if night { "night" } else { "day" })
            .expect("write to String");
    }
    if let Some(bug) = &scenario.expected_dota_bug {
        writeln!(
            out,
            "        .expect_dota_bug({:?}, {:?})",
            bug.id, bug.reason
        )
        .expect("write to String");
    }
    writeln!(out, "        .neutral_items(true)").expect("write to String");
    writeln!(out, "        .immortal_structures(true)").expect("write to String");
    writeln!(out, "        .seats([").expect("write to String");
    for h in &scenario.setup.heroes {
        emit_seat_spec(&mut out, h);
    }
    writeln!(out, "        ])").expect("write to String");
    writeln!(out, "        .build();").expect("write to String");

    for (h, var) in scenario.setup.heroes.iter().zip(&hero_vars) {
        for _ in 0..h.attribute_bonus {
            writeln!(out, "    s.hero({var}).level_attribute();").expect("write to String");
        }
        if let Some(rel_gold) = h.reliable_gold {
            writeln!(out, "    s.hero({var}).reliable_gold({rel_gold});").expect("write to String");
        }
        for m in &h.modifiers {
            match m {
                ModifierSetupIr::Control {
                    control,
                    duration_secs,
                } => {
                    writeln!(
                        out,
                        "    s.hero({var}).control({var}, ControlKind::{}, {});",
                        control_variant(*control),
                        rust_secs(*duration_secs)
                    )
                    .expect("write to String");
                }
                ModifierSetupIr::SpellImmunity { duration_secs } => {
                    writeln!(
                        out,
                        "    s.hero({var}).spell_immune({});",
                        rust_secs(*duration_secs)
                    )
                    .expect("write to String");
                }
                ModifierSetupIr::Invulnerable => {
                    writeln!(out, "    s.hero({var}).invulnerable(true);")
                        .expect("write to String");
                }
                ModifierSetupIr::RawModifier {
                    modifier_key,
                    duration_secs,
                } => {
                    writeln!(
                        out,
                        "    // Raw modifier setup (not directly representable via black-box API): {modifier_key} ({duration_secs:.3}s)"
                    )
                    .expect("write to String");
                }
            }
        }
    }

    let viewer = hero_vars.first().map_or("rad_0", String::as_str);
    for unit in &scenario.setup.units {
        emit_rust_unit_spawn(&mut out, viewer, unit, &usage.used_actors);
    }
    for tree in &scenario.setup.trees {
        writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(tree.pos))
            .expect("write to String");
    }
    if needs_mut {
        writeln!(out, "    s.clear_events();").expect("write to String");
    }
    if usage.uses_start_mark {
        writeln!(out, "    let start_mark = s.checkpoint();").expect("write to String");
    }

    for step in &scenario.steps {
        match step {
            StepIr::AdvanceTicks { ticks } => {
                let millis = ticks_to_ms(*ticks, tick_rate);
                writeln!(out, "    s.advance({});", rust_ms(millis)).expect("write to String");
            }
            StepIr::WaitUntil { event, max_ticks } => {
                let millis = ticks_to_ms(*max_ticks, tick_rate);
                emit_rust_wait(&mut out, viewer, event, millis);
            }
            StepIr::Order {
                actor,
                order,
                expect_rejected,
            } => {
                let method = if usage.hero_ids.contains(actor) {
                    "hero"
                } else {
                    "unit"
                };
                emit_rust_order(
                    &mut out,
                    method,
                    &sanitize_ident(actor),
                    order,
                    *expect_rejected,
                );
            }
            StepIr::Cheat { op } => {
                emit_rust_cheat(&mut out, viewer, op, &usage);
            }
            StepIr::BindIllusion {
                actor,
                owner,
                ordinal,
            } => {
                let (actor, owner) = (sanitize_ident(actor), sanitize_ident(owner));
                writeln!(out, "    let {actor} = s.illusion({owner}, {ordinal});")
                    .expect("write to String");
            }
            StepIr::BindCourier { actor, owner } => {
                let (actor, owner) = (sanitize_ident(actor), sanitize_ident(owner));
                writeln!(out, "    let {actor} = s.bind_courier({owner});")
                    .expect("write to String");
            }
            StepIr::BindSummon {
                actor,
                owner,
                ability_key,
                unit_key,
                ordinal,
            } => {
                let (actor, owner) = (sanitize_ident(actor), sanitize_ident(owner));
                if ability_key.is_empty() {
                    writeln!(
                        out,
                        "    let {actor} = s.summoned_by_template({owner}, {unit_key:?}, {ordinal});"
                    )
                    .expect("write to String");
                } else {
                    writeln!(
                        out,
                        "    let {actor} = s.summoned({owner}, ability({ability_key:?}), {unit_key:?}, {ordinal});"
                    )
                    .expect("write to String");
                }
            }
            StepIr::Checkpoint(cp) => {
                if !cp.assertions.is_empty()
                    || usage
                        .hp_snapshots
                        .iter()
                        .any(|(label, _)| label == &cp.label)
                    || usage
                        .xp_snapshots
                        .iter()
                        .any(|(label, _)| label == &cp.label)
                {
                    writeln!(out, "    // Checkpoint: {}", cp.label).expect("write to String");
                }
                let cp_var = sanitize_ident(&cp.label);
                for (label, actor_id) in &usage.hp_snapshots {
                    if label == &cp.label {
                        let var = sanitize_ident(actor_id);
                        writeln!(out, "    let hp_{cp_var}_{var} = s.observe({var}).hp;")
                            .expect("write to String");
                    }
                }
                for (label, actor_id) in &usage.xp_snapshots {
                    if label == &cp.label {
                        let var = sanitize_ident(actor_id);
                        writeln!(out, "    let xp_{cp_var}_{var} = s.observe({var}).xp;")
                            .expect("write to String");
                    }
                }
                for assertion in &cp.assertions {
                    emit_rust_assertion(&mut out, viewer, assertion);
                }
            }
        }
    }

    writeln!(out, "}}").expect("write to String");
    out
}

fn emit_use_line(out: &mut String, crate_name: &str, items: &BTreeSet<&'static str>) {
    if items.len() == 1 {
        let only = items.iter().next().expect("non-empty set");
        writeln!(out, "use {crate_name}::{only};").expect("write to String");
    } else {
        let joined: Vec<&str> = items.iter().copied().collect();
        writeln!(out, "use {crate_name}::{{{}}};", joined.join(", ")).expect("write to String");
    }
}

fn scenario_needs_mut(scenario: &ScenarioIr) -> bool {
    !scenario.setup.units.is_empty()
        || !scenario.setup.trees.is_empty()
        || scenario
            .setup
            .heroes
            .iter()
            .any(|h| !h.modifiers.is_empty() || h.reliable_gold.is_some() || h.attribute_bonus > 0)
        || scenario
            .steps
            .iter()
            .any(|s| !matches!(s, StepIr::Checkpoint(_)))
}

fn scan_usage(scenario: &ScenarioIr) -> EmitUsage {
    let mut u = EmitUsage::default();
    u.proto_imports.insert("HeroId");
    u.proto_imports.insert("Vec2");
    u.testkit_imports.insert("ScenarioBuilder");
    u.testkit_imports.insert("Seat");

    let first_hero = scenario.setup.heroes.first().map(|h| h.id.clone());
    for h in &scenario.setup.heroes {
        u.hero_ids.insert(h.id.clone());
        if h.abilities
            .iter()
            .any(|ab| ability_learn_ranks(&ab.ability_key, ab.level, h.level) > 0)
        {
            u.testkit_imports.insert("ability");
        }
        if h.reliable_gold.is_some() || h.attribute_bonus > 0 {
            u.used_actors.insert(h.id.clone());
        }
        for m in &h.modifiers {
            u.used_actors.insert(h.id.clone());
            match m {
                ModifierSetupIr::Control { .. } => {
                    u.proto_imports.insert("ControlKind");
                    u.testkit_imports.insert("DurationExt");
                }
                ModifierSetupIr::SpellImmunity { .. } => {
                    u.testkit_imports.insert("DurationExt");
                }
                ModifierSetupIr::Invulnerable | ModifierSetupIr::RawModifier { .. } => {}
            }
        }
    }

    let mark_viewer = |u: &mut EmitUsage| {
        if let Some(v) = &first_hero {
            u.used_actors.insert(v.clone());
        }
    };

    for unit in &scenario.setup.units {
        mark_viewer(&mut u);
        scan_unit_spawn(&mut u, unit);
    }
    if !scenario.setup.trees.is_empty() {
        mark_viewer(&mut u);
    }

    for step in &scenario.steps {
        match step {
            StepIr::AdvanceTicks { .. } => {
                u.testkit_imports.insert("DurationExt");
            }
            StepIr::WaitUntil { event, .. } => {
                u.testkit_imports.insert("DurationExt");
                match event {
                    WaitEventIr::HealthDecreased {
                        actor,
                        from_checkpoint,
                    } => {
                        u.used_actors.insert(actor.clone());
                        u.hp_snapshots
                            .insert((from_checkpoint.clone(), actor.clone()));
                    }
                    WaitEventIr::RuneGone { rune } => {
                        mark_viewer(&mut u);
                        u.used_actors.insert(rune.clone());
                    }
                    WaitEventIr::Damage { victim, .. } => {
                        mark_viewer(&mut u);
                        u.used_actors.insert(victim.clone());
                    }
                    WaitEventIr::Status { actor, .. } => {
                        u.proto_imports.insert("StatusFlags");
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::Effect { actor, .. } => {
                        u.testkit_imports.insert("effect");
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::Death { actor } => {
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::CastComplete { actor, .. } => {
                        u.testkit_imports.insert("ability");
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::ItemUsed { actor, .. } => {
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::Arrived { actor, .. }
                    | WaitEventIr::LeftPosition { actor, .. } => {
                        u.testkit_imports.insert("fixed");
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::AbilityCooldownReady { actor, .. } => {
                        u.testkit_imports.insert("ability");
                        u.used_actors.insert(actor.clone());
                    }
                    WaitEventIr::ItemCooldownReady { actor, .. } => {
                        u.used_actors.insert(actor.clone());
                    }
                }
            }
            StepIr::Order { actor, order, .. } => {
                u.used_actors.insert(actor.clone());
                match order {
                    OrderIr::AttackUnit { target }
                    | OrderIr::UseItemTarget { target, .. }
                    | OrderIr::GiveItem { target, .. } => {
                        u.used_actors.insert(target.clone());
                    }
                    OrderIr::CastTarget { target, .. } | OrderIr::CastVectorUnit { target, .. } => {
                        u.testkit_imports.insert("ability");
                        u.used_actors.insert(target.clone());
                    }
                    OrderIr::CastNoTarget { .. }
                    | OrderIr::CastPoint { .. }
                    | OrderIr::CastVector { .. }
                    | OrderIr::ToggleAbility { .. }
                    | OrderIr::ToggleAuto { .. }
                    | OrderIr::LearnAbility { .. } => {
                        u.testkit_imports.insert("ability");
                    }
                    OrderIr::SwapItems { .. } => {
                        u.proto_imports.insert("ItemSlot");
                    }
                    OrderIr::PickupRune { rune } => {
                        u.used_actors.insert(rune.clone());
                    }
                    _ => {}
                }
            }
            StepIr::Cheat { op } => match op {
                CheatOpIr::SetVitals { actor, .. }
                | CheatOpIr::SetPools { actor, .. }
                | CheatOpIr::SetFacing { actor, .. }
                | CheatOpIr::Teleport { actor, .. }
                | CheatOpIr::Dispel { actor, .. }
                | CheatOpIr::ResetCooldowns { actor, .. }
                | CheatOpIr::Gold { actor, .. }
                | CheatOpIr::GrantItem { actor, .. }
                | CheatOpIr::GrantUpgrade { actor, .. }
                | CheatOpIr::MaxAbilities { actor }
                | CheatOpIr::Suicide { actor }
                | CheatOpIr::Respawn { actor }
                | CheatOpIr::Invulnerable { actor, .. } => {
                    u.used_actors.insert(actor.clone());
                }
                CheatOpIr::LevelUp { actor, .. } | CheatOpIr::AddExperience { actor, .. } => {
                    u.proto_imports.insert("Cheat");
                    u.used_actors.insert(actor.clone());
                }
                CheatOpIr::RefreshAll => {
                    mark_viewer(&mut u);
                }
                CheatOpIr::CreepSpawning { .. } => {
                    u.proto_imports.insert("Cheat");
                }
                CheatOpIr::AllVision { .. } | CheatOpIr::Wtf { .. } => {}
                CheatOpIr::LearnAbilityCheat { actor, .. } => {
                    u.testkit_imports.insert("ability");
                    u.used_actors.insert(actor.clone());
                }
                CheatOpIr::Hit {
                    attacker, target, ..
                } => {
                    u.proto_imports.insert("DamageKind");
                    u.used_actors.insert(target.clone());
                    if let Some(a) = attacker {
                        u.used_actors.insert(a.clone());
                    }
                }
                CheatOpIr::ApplyControl { caster, target, .. } => {
                    u.proto_imports.insert("ControlKind");
                    u.testkit_imports.insert("DurationExt");
                    u.used_actors.insert(target.clone());
                    if let Some(c) = caster {
                        u.used_actors.insert(c.clone());
                    }
                }
                CheatOpIr::ApplySpellImmunity { caster, target, .. } => {
                    u.testkit_imports.insert("DurationExt");
                    u.used_actors.insert(target.clone());
                    if let Some(c) = caster {
                        u.used_actors.insert(c.clone());
                    }
                }
                CheatOpIr::DestroyUnit { actor } => {
                    mark_viewer(&mut u);
                    u.used_actors.insert(actor.clone());
                }
                CheatOpIr::PlantTree { .. } | CheatOpIr::SpawnRune { .. } => mark_viewer(&mut u),
                CheatOpIr::SpawnUnit { unit } => {
                    mark_viewer(&mut u);
                    scan_unit_spawn(&mut u, unit);
                }
                CheatOpIr::TimeOfDay { .. } | CheatOpIr::MarkDamageWindow { .. } => {}
            },
            StepIr::BindSummon {
                actor,
                owner,
                ability_key,
                ..
            } => {
                if !ability_key.is_empty() {
                    u.testkit_imports.insert("ability");
                }
                u.used_actors.insert(actor.clone());
                u.used_actors.insert(owner.clone());
            }
            StepIr::BindIllusion { actor, owner, .. } | StepIr::BindCourier { actor, owner } => {
                u.used_actors.insert(actor.clone());
                u.used_actors.insert(owner.clone());
            }
            StepIr::Checkpoint(cp) => {
                for a in &cp.assertions {
                    u.used_actors.insert(a.actor.clone());
                    match &a.kind {
                        AssertionKind::HpDeltaEq {
                            from_checkpoint, ..
                        }
                        | AssertionKind::HpDeltaRange {
                            from_checkpoint, ..
                        }
                        | AssertionKind::HpDeltaBeatRange {
                            from_checkpoint, ..
                        } => {
                            u.hp_snapshots
                                .insert((from_checkpoint.clone(), a.actor.clone()));
                        }
                        AssertionKind::XpDeltaEq {
                            from_checkpoint, ..
                        }
                        | AssertionKind::XpDeltaRange {
                            from_checkpoint, ..
                        } => {
                            u.xp_snapshots
                                .insert((from_checkpoint.clone(), a.actor.clone()));
                        }
                        AssertionKind::HealthFractionEq { .. }
                        | AssertionKind::HealthFractionRange { .. }
                        | AssertionKind::PositionOutside { .. }
                        | AssertionKind::PosEq { .. }
                        | AssertionKind::PosWithin { .. }
                        | AssertionKind::ArmorEq { .. }
                        | AssertionKind::ArmorRange { .. }
                        | AssertionKind::MoveSpeedEq { .. }
                        | AssertionKind::MoveSpeedRange { .. } => {
                            u.testkit_imports.insert("fixed");
                        }
                        AssertionKind::HasEffect { .. } => {
                            u.testkit_imports.insert("effect");
                        }
                        AssertionKind::AbilityCooldownEq { .. }
                        | AssertionKind::AbilityCooldownEq10Hz { .. }
                        | AssertionKind::AbilityCooldownRange { .. }
                        | AssertionKind::AbilityCooldownRange10Hz { .. } => {
                            u.testkit_imports.insert("ability");
                            u.testkit_imports.insert("DurationExt");
                        }
                        AssertionKind::AbilityChargesEq { .. }
                        | AssertionKind::AbilityLevelEq { .. }
                        | AssertionKind::AbilityOn { .. } => {
                            u.testkit_imports.insert("ability");
                        }
                        AssertionKind::RuneExists { .. } => {
                            mark_viewer(&mut u);
                        }
                        AssertionKind::ItemCooldownEq { .. }
                        | AssertionKind::ItemCooldownEq10Hz { .. }
                        | AssertionKind::ItemCooldownRange { .. }
                        | AssertionKind::ItemCooldownRange10Hz { .. }
                        | AssertionKind::CooldownReadyElapsedEq { .. }
                        | AssertionKind::CooldownReadyElapsedRange { .. } => {
                            u.testkit_imports.insert("DurationExt");
                        }
                        AssertionKind::VisibleTo { viewer, .. } => {
                            u.used_actors.insert(viewer.clone());
                        }
                        AssertionKind::DamageTakenEq {
                            window,
                            damage_kind,
                            inflictor,
                            ..
                        }
                        | AssertionKind::DamageTakenRange {
                            window,
                            damage_kind,
                            inflictor,
                            ..
                        }
                        | AssertionKind::DamageTakenBeatRange {
                            window,
                            damage_kind,
                            inflictor,
                            ..
                        } => {
                            if let Some(w) = window {
                                u.used_damage_windows.insert(w.clone());
                            } else {
                                u.uses_start_mark = true;
                            }
                            if damage_kind.is_some() {
                                u.proto_imports.insert("DamageKind");
                            }
                            if let Some(ik) = inflictor.as_deref()
                                && ik != "__attack__"
                                && !ik.starts_with("item_")
                            {
                                u.testkit_imports.insert("ability");
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    u
}

fn scan_unit_spawn(u: &mut EmitUsage, unit: &UnitSetupIr) {
    match &unit.unit {
        SpawnUnitKindIr::LaneCreep { .. } => {
            u.proto_imports.insert("CreepTier");
            u.proto_imports.insert("DemoUnit");
            u.proto_imports.insert("Team");
            u.proto_imports.insert("UnitKind");
        }
        SpawnUnitKindIr::Neutral { .. } => {
            u.core_imports.insert("NeutralKind");
        }
        SpawnUnitKindIr::TargetDummy => {}
    }
    if unit.hp.is_some() || unit.mana.is_some() {
        u.used_actors.insert(unit.id.clone());
    }
}

fn emit_rust_unit_spawn(
    out: &mut String,
    viewer: &str,
    u: &UnitSetupIr,
    used_actors: &BTreeSet<String>,
) {
    let var = sanitize_ident(&u.id);
    let binding = if used_actors.contains(&u.id) {
        var.clone()
    } else {
        format!("_{var}")
    };
    let pos = rust_vec2(u.pos);
    match &u.unit {
        SpawnUnitKindIr::LaneCreep { creep, tier } => {
            let team = match u.team {
                TeamIr::Radiant => "Team::Radiant",
                TeamIr::Dire => "Team::Dire",
                TeamIr::Neutral => "Team::Neutral",
            };
            let kind = match creep {
                LaneCreepKindIr::Melee => "dotaoss_proto::LaneCreepKind::MELEE",
                LaneCreepKindIr::Ranged => "dotaoss_proto::LaneCreepKind::RANGED",
                LaneCreepKindIr::Siege => "dotaoss_proto::LaneCreepKind::SIEGE",
                LaneCreepKindIr::Flagbearer => "dotaoss_proto::LaneCreepKind::FLAGBEARER",
            };
            let tier = match tier {
                CreepTierIr::Normal => "CreepTier::Normal",
                CreepTierIr::Super => "CreepTier::Super",
                CreepTierIr::Mega => "CreepTier::Mega",
            };
            writeln!(
                out,
                "    let {binding} = s.spawn_unit({viewer}, {team}, DemoUnit::LaneCreep {{ kind: {kind}, tier: {tier} }}, {pos});"
            ).expect("write to String");
        }
        SpawnUnitKindIr::Neutral { unit_key } => {
            if let Some(kind) = resolve_neutral_key(unit_key) {
                writeln!(
                    out,
                    "    let {binding} = s.spawn_demo_neutral_at({viewer}, NeutralKind::{kind:?}, {pos});"
                ).expect("write to String");
            }
        }
        SpawnUnitKindIr::TargetDummy => {
            writeln!(
                out,
                "    let {binding} = s.spawn_demo_dummy_at({viewer}, {pos});"
            )
            .expect("write to String");
        }
    }
    if let Some(hp) = u.hp {
        writeln!(out, "    s.set_unit_hp({var}, {hp});").expect("write to String");
    }
    if let Some(mana) = u.mana {
        writeln!(out, "    s.set_mana({var}, {mana});").expect("write to String");
    }
}

fn emit_seat_spec(out: &mut String, h: &HeroSetupIr) {
    let ctor = match h.team {
        TeamIr::Radiant => "Seat::rad",
        TeamIr::Dire | TeamIr::Neutral => "Seat::dire",
    };
    write!(
        out,
        "            {ctor}({}).at({})",
        hero_const_expr(&h.hero_key),
        rust_vec2(h.pos)
    )
    .expect("write to String");
    if h.level > 1 {
        write!(out, ".level({})", h.level).expect("write to String");
    }
    if h.max_abilities {
        write!(out, ".max_abilities()").expect("write to String");
    }
    for ab in &h.abilities {
        let ranks = ability_learn_ranks(&ab.ability_key, ab.level, h.level);
        if ranks > 0 {
            write!(out, ".learn(ability({:?}), {ranks})", ab.ability_key).expect("write to String");
        }
    }
    for tal in &h.talents {
        write!(out, ".talent({tal:?})").expect("write to String");
    }
    for it in &h.items {
        write!(out, ".item({it:?})").expect("write to String");
    }
    if let Some(n) = &h.neutral_item {
        let m = if n.curio_boost {
            "neutral_curio"
        } else {
            "neutral"
        };
        let ench = n.enchantment_key.as_deref().map_or_else(
            || "None".to_string(),
            |k| format!("Some(dotaoss_testkit::item({k:?}))"),
        );
        write!(out, ".{m}({}, {:?}, {ench})", n.tier, n.artifact_key).expect("write to String");
    }
    if !h.teleport_requires_halt {
        write!(out, ".teleport_requires_halt(false)").expect("write to String");
    }
    if h.shard {
        write!(out, ".shard()").expect("write to String");
    }
    if h.scepter {
        write!(out, ".scepter()").expect("write to String");
    }
    if let Some(g) = h.gold {
        write!(out, ".gold({g})").expect("write to String");
    }
    if let Some(deg) = h.facing_deg {
        write!(out, ".facing({})", rust_vec2(facing_target(h.pos, deg))).expect("write to String");
    }
    if let (Some(hp_pct), Some(mp_pct)) = (h.hp_pct, h.mana_pct) {
        write!(out, ".pools({hp_pct}, {mp_pct})").expect("write to String");
    } else if let Some(hp_pct) = h.hp_pct {
        write!(out, ".pools({hp_pct}, 100)").expect("write to String");
    } else if let Some(mp_pct) = h.mana_pct {
        write!(out, ".pools(100, {mp_pct})").expect("write to String");
    }
    if let Some(hp) = h.hp {
        write!(out, ".hp({hp})").expect("write to String");
    }
    if let Some(mana) = h.mana {
        write!(out, ".mana({mana})").expect("write to String");
    }
    if h.no_auto_attack && h.held && !h.disarmed {
        write!(out, ".passive()").expect("write to String");
    } else {
        if h.no_auto_attack {
            write!(out, ".no_auto_attack()").expect("write to String");
        }
        if h.disarmed {
            write!(out, ".disarmed()").expect("write to String");
        }
        if h.held {
            write!(out, ".held()").expect("write to String");
        }
    }
    writeln!(out, ",").expect("write to String");
}

fn emit_rust_order(
    out: &mut String,
    actor_method: &str,
    actor: &str,
    order: &OrderIr,
    expect_rejected: Option<bool>,
) {
    let (prefix, suffix) = match expect_rejected {
        Some(true) => ("", ".expect_any_rejected();"),
        Some(false) => ("", ";"),
        None => ("let _ = ", ";"),
    };
    // `expect_rejected: None` mirrors `runner.rs` & Dota `ExecuteOrderFromTable` (a hero stunned,
    // taunted, silenced, or dead mid-teamfight may ignore an order without aborting the test).
    // `Some(false)` uses the clean asserting form (`.cast(...)` / `.use_item(...)` / `.move_to(...)`).
    let use_try = !matches!(expect_rejected, Some(false));
    match order {
        OrderIr::MoveTo { pos } => {
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_move_to({}){suffix}",
                    rust_vec2(*pos)
                )
                .expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).move_to({});",
                    rust_vec2(*pos)
                )
                .expect("write to String");
            }
        }
        OrderIr::AttackUnit { target } => {
            let t = sanitize_ident(target);
            writeln!(out, "    s.{actor_method}({actor}).attack({t});").expect("write to String");
        }
        OrderIr::AttackMove { pos } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).attack({});",
                rust_vec2(*pos)
            )
            .expect("write to String");
        }
        OrderIr::Stop => {
            writeln!(out, "    s.{actor_method}({actor}).stop();").expect("write to String");
        }
        OrderIr::Hold => {
            writeln!(out, "    s.{actor_method}({actor}).hold();").expect("write to String");
        }
        OrderIr::ToggleAuto { ability_key } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).toggle_auto(ability({ability_key:?}));"
            )
            .expect("write to String");
        }
        OrderIr::CastNoTarget { ability_key } | OrderIr::ToggleAbility { ability_key } => {
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast(ability({ability_key:?})){suffix}"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast(ability({ability_key:?}));"
                )
                .expect("write to String");
            }
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let t = sanitize_ident(target);
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast_on(ability({ability_key:?}), {t}){suffix}"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast_on(ability({ability_key:?}), {t});"
                )
                .expect("write to String");
            }
        }
        OrderIr::CastPoint { ability_key, pos } => {
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast_on(ability({ability_key:?}), {}){suffix}",
                    rust_vec2(*pos)
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast_on(ability({ability_key:?}), {});",
                    rust_vec2(*pos)
                )
                .expect("write to String");
            }
        }
        OrderIr::CastVector {
            ability_key,
            start,
            end,
        } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).cast_vector(ability({ability_key:?}), {}, {});",
                rust_vec2(*start),
                rust_vec2(*end)
            )
            .expect("write to String");
        }
        OrderIr::CastVectorUnit {
            ability_key,
            target,
            end,
        } => {
            let t = sanitize_ident(target);
            writeln!(
                out,
                "    s.{actor_method}({actor}).cast_vector(ability({ability_key:?}), {t}, {});",
                rust_vec2(*end)
            )
            .expect("write to String");
        }
        OrderIr::UseItemNoTarget { item_key } | OrderIr::ToggleItem { item_key } => {
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item({item_key:?}){suffix}"
                )
                .expect("write to String");
            } else {
                writeln!(out, "    s.{actor_method}({actor}).use_item({item_key:?});")
                    .expect("write to String");
            }
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let t = sanitize_ident(target);
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item_on({item_key:?}, {t}){suffix}"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).use_item_on({item_key:?}, {t});"
                )
                .expect("write to String");
            }
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            if use_try {
                writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item_on({item_key:?}, {}){suffix}",
                    rust_vec2(*pos)
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{actor_method}({actor}).use_item_on({item_key:?}, {});",
                    rust_vec2(*pos)
                )
                .expect("write to String");
            }
        }
        OrderIr::LearnAbility { ability_key } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).learn_ability_order(ability({ability_key:?}));"
            )
            .expect("write to String");
        }
        OrderIr::LearnTalent { talent_key } => {
            writeln!(out, "    s.{actor_method}({actor}).talent({talent_key:?});")
                .expect("write to String");
        }
        OrderIr::BuyItem { item_key } => {
            writeln!(out, "    s.{actor_method}({actor}).buy({item_key:?});")
                .expect("write to String");
        }
        OrderIr::SellItem { item_key } => {
            writeln!(out, "    s.{actor_method}({actor}).sell({item_key:?});")
                .expect("write to String");
        }
        OrderIr::DropItem { item_key, pos } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).drop_item({item_key:?}, {});",
                rust_vec2(*pos)
            )
            .expect("write to String");
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).move_item(ItemSlot::of::<{from_slot}>(), ItemSlot::of::<{to_slot}>());"
            ).expect("write to String");
        }
        OrderIr::GiveItem { item_key, target } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).put_item({item_key:?}, {});",
                sanitize_ident(target)
            )
            .expect("write to String");
        }
        OrderIr::PickupRune { rune } => {
            writeln!(
                out,
                "    s.{actor_method}({actor}).take({});",
                sanitize_ident(rune)
            )
            .expect("write to String");
        }
    }
}

fn emit_rust_cheat(out: &mut String, viewer: &str, op: &CheatOpIr, usage: &EmitUsage) {
    let method_of = |id: &str| {
        if usage.hero_ids.contains(id) {
            "hero"
        } else {
            "unit"
        }
    };
    match op {
        CheatOpIr::SetVitals { actor, hp, mana } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).set_vitals({hp:?}, {mana:?});").expect("write to String");
        }
        CheatOpIr::SetPools {
            actor,
            hp_pct,
            mana_pct,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).set_pools({hp_pct}, {mana_pct});")
                .expect("write to String");
        }
        CheatOpIr::SetFacing { actor, toward } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).face_toward({});", rust_vec2(*toward))
                .expect("write to String");
        }
        CheatOpIr::Teleport { actor, pos } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).at({});", rust_vec2(*pos)).expect("write to String");
        }
        CheatOpIr::Dispel {
            actor,
            strong,
            buffs,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).dispel({strong}, {buffs});").expect("write to String");
        }
        CheatOpIr::Hit {
            attacker,
            target,
            amount,
            kind,
            attributed,
        } => {
            let t = sanitize_ident(target);
            let a_id = attacker.as_deref().unwrap_or(target);
            let a = sanitize_ident(a_id);
            let m = method_of(a_id);
            if *attributed {
                writeln!(
                    out,
                    "    s.{m}({a}).hit({t}, {amount}, DamageKind::{});",
                    damage_variant(*kind)
                )
                .expect("write to String");
            } else {
                writeln!(
                    out,
                    "    s.{m}({a}).hit_unattributed({t}, {amount}, DamageKind::{});",
                    damage_variant(*kind)
                )
                .expect("write to String");
            }
        }
        CheatOpIr::ResetCooldowns {
            actor,
            spells,
            restore_vitals,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(
                out,
                "    s.{m}({a}).refresh_hero({spells}, {restore_vitals});"
            )
            .expect("write to String");
        }
        CheatOpIr::RefreshAll => {
            writeln!(out, "    s.hero({viewer}).refresh();").expect("write to String");
        }
        CheatOpIr::Gold {
            actor,
            amount,
            reliable,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            if *reliable {
                writeln!(out, "    s.{m}({a}).reliable_gold({amount});").expect("write to String");
            } else {
                writeln!(out, "    s.{m}({a}).add_gold({amount});").expect("write to String");
            }
        }
        CheatOpIr::AddExperience { actor, amount } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(
                out,
                "    s.{m}({a}).cheat(Cheat::Experience {{ amount: dotaoss_proto::CheatExperience::new({amount}).expect(\"xp within bounds\") }});"
            )
            .expect("write to String");
        }
        CheatOpIr::CreepSpawning { on } => {
            writeln!(
                out,
                "    s.world_cheat(Cheat::CreepSpawning {{ on: {on} }});"
            )
            .expect("write to String");
        }
        CheatOpIr::AllVision { on } => {
            writeln!(out, "    s.all_vision({on});").expect("write to String");
        }
        CheatOpIr::Wtf { on } => {
            writeln!(out, "    s.wtf({on});").expect("write to String");
        }
        CheatOpIr::ApplyControl {
            caster,
            target,
            control,
            duration_secs,
        } => {
            let t = sanitize_ident(target);
            let c_id = caster.as_deref().unwrap_or(target);
            let c = sanitize_ident(c_id);
            let m = method_of(c_id);
            writeln!(
                out,
                "    s.{m}({c}).control({t}, ControlKind::{}, {});",
                control_variant(*control),
                rust_secs(*duration_secs)
            )
            .expect("write to String");
        }
        CheatOpIr::ApplySpellImmunity {
            caster,
            target,
            duration_secs,
        } => {
            let t = sanitize_ident(target);
            let c_id = caster.as_deref().unwrap_or(target);
            let c = sanitize_ident(c_id);
            let m = method_of(c_id);
            writeln!(
                out,
                "    s.{m}({c}).spell_immune_on({t}, {});",
                rust_secs(*duration_secs)
            )
            .expect("write to String");
        }
        CheatOpIr::GrantItem { actor, item_key } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).item({item_key:?});").expect("write to String");
        }
        CheatOpIr::GrantUpgrade { actor, scepter } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let upgrade = if *scepter { "scepter" } else { "shard" };
            writeln!(out, "    s.{m}({a}).{upgrade}();").expect("write to String");
        }
        CheatOpIr::LevelUp { actor, levels } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(
                out,
                "    s.{m}({a}).cheat(Cheat::Levels {{ count: {levels} }});"
            )
            .expect("write to String");
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).learn(ability({ability_key:?}), 1);")
                .expect("write to String");
        }
        CheatOpIr::MaxAbilities { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).max_abilities();").expect("write to String");
        }
        CheatOpIr::Suicide { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).suicide();").expect("write to String");
        }
        CheatOpIr::Respawn { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).respawn();").expect("write to String");
        }
        CheatOpIr::Invulnerable { actor, on } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            writeln!(out, "    s.{m}({a}).invulnerable({on});").expect("write to String");
        }
        CheatOpIr::PlantTree { pos, .. } => {
            writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(*pos))
                .expect("write to String");
        }
        CheatOpIr::SpawnRune { id, kind, pos } => {
            let ident = sanitize_ident(id);
            let variant = match kind.as_str() {
                "water" => "Water",
                "bounty" => "Bounty",
                "amplify_damage" => "AmplifyDamage",
                "arcane" => "Arcane",
                "regeneration" => "Regeneration",
                "illusion" => "Illusion",
                "invisibility" => "Invisibility",
                "shield" => "Shield",
                _ => "Haste",
            };
            writeln!(
                out,
                "    let {ident} = s.spawn_rune_at({viewer}, dotaoss_proto::RuneKind::{variant}, {});",
                rust_vec2(*pos)
            ).expect("write to String");
        }
        CheatOpIr::DestroyUnit { actor } => {
            let a = sanitize_ident(actor);
            writeln!(out, "    s.hero({viewer}).destroy({a});").expect("write to String");
        }
        CheatOpIr::TimeOfDay { night } => {
            writeln!(out, "    s.time_of_day({night});").expect("write to String");
        }
        CheatOpIr::MarkDamageWindow { label } => {
            if usage.used_damage_windows.contains(label) {
                let w = sanitize_ident(label);
                writeln!(out, "    let mark_{w} = s.checkpoint();").expect("write to String");
            }
        }
        CheatOpIr::SpawnUnit { unit } => {
            emit_rust_unit_spawn(out, viewer, unit, &usage.used_actors);
        }
    }
}

fn emit_rust_wait(out: &mut String, viewer: &str, event: &WaitEventIr, timeout_ms: u64) {
    match event {
        WaitEventIr::Damage { victim, .. } => {
            let v = sanitize_ident(victim);
            writeln!(
                out,
                "    s.wait_for_damage_on({viewer}, {v}, {});",
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
        WaitEventIr::Status {
            actor,
            flag,
            expected,
        } => {
            let a = sanitize_ident(actor);
            let bits = status_const(*flag);
            let method = if *expected {
                "wait_for_status"
            } else {
                "wait_for_status_end"
            };
            writeln!(out, "    s.{method}({a}, {bits}, {});", rust_ms(timeout_ms))
                .expect("write to String");
        }
        WaitEventIr::Effect {
            actor,
            effect_key,
            expected,
        } => {
            let a = sanitize_ident(actor);
            let method = if *expected {
                "wait_for_effect"
            } else {
                "wait_for_effect_end"
            };
            writeln!(
                out,
                "    s.{method}({a}, effect({effect_key:?}), {});",
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
        WaitEventIr::Death { actor } => {
            let a = sanitize_ident(actor);
            writeln!(out, "    s.wait_for_death({a}, {});", rust_ms(timeout_ms))
                .expect("write to String");
        }
        WaitEventIr::CastComplete {
            actor, ability_key, ..
        } => {
            let a = sanitize_ident(actor);
            writeln!(
                out,
                "    s.wait_until({}, \"cast {ability_key}\", |srv| srv.observe({a}).ability(ability({ability_key:?})).cooldown.value() > 0.ms());",
                rust_ms(timeout_ms)
            ).expect("write to String");
        }
        WaitEventIr::ItemUsed { actor, item_key } => {
            let a = sanitize_ident(actor);
            writeln!(
                out,
                "    s.wait_until({}, \"item {item_key}\", |srv| !srv.observe({a}).item({item_key:?}).has.value() || srv.observe({a}).item({item_key:?}).cooldown.value() > 0.ms());",
                rust_ms(timeout_ms)
            ).expect("write to String");
        }
        WaitEventIr::HealthDecreased {
            actor,
            from_checkpoint,
        } => {
            let (actor, checkpoint) = (sanitize_ident(actor), sanitize_ident(from_checkpoint));
            writeln!(
                out,
                "    s.wait_health_decrease({actor}, hp_{checkpoint}_{actor}.clone());"
            )
            .expect("write to String");
        }
        WaitEventIr::RuneGone { rune } => {
            let r = sanitize_ident(rune);
            writeln!(
                out,
                "    s.wait_rune_gone({viewer}, {r}, {});",
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
        WaitEventIr::Arrived { actor, pos, radius } => {
            let a = sanitize_ident(actor);
            let r = radius.ceil().max(1.0) as i32;
            writeln!(
                out,
                "    s.wait_until({}, \"arrived\", |srv| srv.observe({a}).pos.value().within({}, fixed!({r})));",
                rust_ms(timeout_ms),
                rust_vec2(*pos)
            ).expect("write to String");
        }
        WaitEventIr::LeftPosition { actor, pos, radius } => {
            let a = sanitize_ident(actor);
            let r = radius.ceil().max(1.0) as i32;
            writeln!(
                out,
                "    s.hero({a}).wait_left_position({}, fixed!({r}), {});",
                rust_vec2(*pos),
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
        WaitEventIr::AbilityCooldownReady { actor, ability_key } => {
            let a = sanitize_ident(actor);
            writeln!(
                out,
                "    let ready_{a} = s.cooldown_ready_at({a}, ability({ability_key:?}), {});",
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
        WaitEventIr::ItemCooldownReady { actor, item_key } => {
            let a = sanitize_ident(actor);
            writeln!(
                out,
                "    let ready_{a} = s.cooldown_ready_at({a}, {item_key:?}, {});",
                rust_ms(timeout_ms)
            )
            .expect("write to String");
        }
    }
}

fn bug_chain(bug: Option<&DotaBugRef>) -> String {
    match bug {
        Some(b) => format!(".expect_dota_bug({:?}, {:?})", b.id, b.reason),
        None => String::new(),
    }
}

fn emit_rust_assertion(out: &mut String, viewer: &str, a: &AssertionIr) {
    let var = sanitize_ident(&a.actor);
    let bug = bug_chain(a.expected_dota_bug.as_ref());
    let source = a.derivation.as_deref().unwrap_or(&a.id);
    match &a.kind {
        AssertionKind::HealthFractionEq { expected } => {
            writeln!(
                out,
                "    s.observe({var}).health_fraction{bug}.assert_eq({});",
                rust_fixed(*expected)
            )
            .expect("write to String");
        }
        AssertionKind::HealthFractionRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).health_fraction{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            ).expect("write to String");
        }
        AssertionKind::HpEq { expected } => {
            writeln!(out, "    s.observe({var}).hp{bug}.assert_eq({expected});")
                .expect("write to String");
        }
        AssertionKind::HpRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).hp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::HpBeatRange { exact, min, max } => {
            writeln!(
                out,
                "    s.observe({var}).hp{bug}.assert_beat_count({exact}, dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::MaxHpRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).max_hp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::MaxManaRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).max_mana{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::HpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            writeln!(
                out,
                "    (s.observe({var}).hp - hp_{fc}_{var}.clone()){bug}.assert_eq({expected});"
            )
            .expect("write to String");
        }
        AssertionKind::HpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            writeln!(
                out,
                "    (s.observe({var}).hp - hp_{fc}_{var}.clone()){bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::HpDeltaBeatRange {
            from_checkpoint,
            exact,
            min,
            max,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            writeln!(
                out,
                "    (s.observe({var}).hp - hp_{fc}_{var}.clone()){bug}.assert_beat_count({exact}, dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::ManaEq { expected } => {
            writeln!(out, "    s.observe({var}).mana{bug}.assert_eq({expected});")
                .expect("write to String");
        }
        AssertionKind::ManaRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).mana{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::Alive { expected } => {
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(out, "    s.observe({var}).alive{bug}.{method}();").expect("write to String");
        }
        AssertionKind::PositionOutside { center, radius } => {
            writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_outside(Vec2 {{ x: {}, y: {} }}, {});",
                rust_fixed(center.x),
                rust_fixed(center.y),
                rust_fixed(*radius)
            )
            .expect("write to String");
        }
        AssertionKind::PosEq { expected } => {
            writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_eq(Vec2 {{ x: {}, y: {} }});",
                rust_fixed(expected.x),
                rust_fixed(expected.y)
            )
            .expect("write to String");
        }
        AssertionKind::PosWithin { center, radius } => {
            writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_within(Vec2 {{ x: {}, y: {} }}, dotaoss_testkit::Interval::data({source:?}, fixed!(0)..={}));",
                rust_fixed(center.x),
                rust_fixed(center.y),
                rust_fixed(*radius)
            ).expect("write to String");
        }
        AssertionKind::StatusFlag { flag, expected } => {
            let field = status_field_name(*flag);
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(out, "    s.observe({var}).{field}{bug}.{method}();")
                .expect("write to String");
        }
        AssertionKind::HasEffect {
            effect_key,
            expected,
        } => {
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(
                out,
                "    s.observe({var}).has_effect(effect({effect_key:?})){bug}.{method}();"
            )
            .expect("write to String");
        }
        AssertionKind::AbilityCooldownEq {
            ability_key,
            expected,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_eq({});",
                rust_secs(expected.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownEq10Hz {
            ability_key,
            expected,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_eq_10hz({});",
                rust_secs(expected.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownRange {
            ability_key,
            min,
            max,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownRange10Hz {
            ability_key,
            min,
            max,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_in_10hz(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::AbilityChargesEq {
            ability_key,
            expected,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).charges{bug}.assert_eq({expected});"
            ).expect("write to String");
        }
        AssertionKind::AbilityLevelEq {
            ability_key,
            expected,
        } => {
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).level{bug}.assert_eq({expected});"
            ).expect("write to String");
        }
        AssertionKind::ItemCooldownEq { item_key, expected } => {
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_eq({});",
                rust_secs(expected.as_secs_f64())
            )
            .expect("write to String");
        }
        AssertionKind::ItemCooldownEq10Hz { item_key, expected } => {
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_eq_10hz({});",
                rust_secs(expected.as_secs_f64())
            )
            .expect("write to String");
        }
        AssertionKind::ItemCooldownRange { item_key, min, max } => {
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::ItemCooldownRange10Hz { item_key, min, max } => {
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_in_10hz(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            ).expect("write to String");
        }
        AssertionKind::CooldownReadyElapsedEq {
            expected,
            clock_10hz,
        } => {
            let m = if *clock_10hz {
                "assert_eq_10hz"
            } else {
                "assert_eq"
            };
            writeln!(
                out,
                "    ready_{var}{bug}.{m}({});",
                rust_secs(expected.as_secs_f64())
            )
            .expect("write to String");
        }
        AssertionKind::CooldownReadyElapsedRange {
            min,
            max,
            clock_10hz,
        } => {
            let m = if *clock_10hz {
                "assert_in_10hz"
            } else {
                "assert_in"
            };
            writeln!(
                out,
                "    ready_{var}{bug}.{m}(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            )
            .expect("write to String");
        }
        AssertionKind::ItemChargesEq { item_key, expected } => {
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).charges{bug}.assert_eq({expected});"
            )
            .expect("write to String");
        }
        AssertionKind::HasItem { item_key, expected } => {
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).has{bug}.{method}();"
            )
            .expect("write to String");
        }
        AssertionKind::ArmorEq { expected } => {
            writeln!(
                out,
                "    s.observe({var}).armor{bug}.assert_eq({});",
                rust_fixed(*expected)
            )
            .expect("write to String");
        }
        AssertionKind::ArmorRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).armor{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            ).expect("write to String");
        }
        AssertionKind::MoveSpeedEq { expected } => {
            writeln!(
                out,
                "    s.observe({var}).move_speed{bug}.assert_eq({});",
                rust_fixed(*expected)
            )
            .expect("write to String");
        }
        AssertionKind::MoveSpeedRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).move_speed{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            ).expect("write to String");
        }
        AssertionKind::AttackDamageEq { expected } => {
            writeln!(
                out,
                "    s.observe({var}).attack_damage{bug}.assert_eq({expected});"
            )
            .expect("write to String");
        }
        AssertionKind::AttackDamageRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).attack_damage{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::DamageTakenEq {
            window,
            damage_kind,
            inflictor,
            expected,
        } => {
            let chain =
                rust_damage_chain(&var, window.as_deref(), *damage_kind, inflictor.as_deref());
            writeln!(out, "    {chain}{bug}.assert_eq({expected});").expect("write to String");
        }
        AssertionKind::DamageTakenRange {
            window,
            damage_kind,
            inflictor,
            min,
            max,
        } => {
            let chain =
                rust_damage_chain(&var, window.as_deref(), *damage_kind, inflictor.as_deref());
            writeln!(
                out,
                "    {chain}{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::DamageTakenBeatRange {
            window,
            damage_kind,
            inflictor,
            exact,
            min,
            max,
        } => {
            let chain =
                rust_damage_chain(&var, window.as_deref(), *damage_kind, inflictor.as_deref());
            writeln!(
                out,
                "    {chain}{bug}.assert_beat_count({exact}, dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::OrderRejected { .. } => {}
        AssertionKind::XpEq { expected } => {
            writeln!(out, "    s.observe({var}).xp{bug}.assert_eq({expected});")
                .expect("write to String");
        }
        AssertionKind::XpRange { min, max } => {
            writeln!(
                out,
                "    s.observe({var}).xp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            ).expect("write to String");
        }
        AssertionKind::XpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            writeln!(
                out,
                "    (s.observe({var}).xp - xp_{fc}_{var}){bug}.assert_eq({expected});"
            )
            .expect("write to String");
        }
        AssertionKind::XpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            writeln!(
                out,
                "    (s.observe({var}).xp - xp_{fc}_{var}){bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            )
            .expect("write to String");
        }
        AssertionKind::AbilityOn {
            ability_key,
            expected,
        } => {
            let m = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).on{bug}.{m}();"
            )
            .expect("write to String");
        }
        AssertionKind::RuneExists { expected } => {
            let m = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(
                out,
                "    s.observe_rune_exists({viewer}, {var}){bug}.{m}();"
            )
            .expect("write to String");
        }
        AssertionKind::VisibleTo {
            viewer: vis_viewer,
            expected,
        } => {
            let vvar = sanitize_ident(vis_viewer);
            let m = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            writeln!(out, "    s.observe_visible({vvar}, {var}){bug}.{m}();")
                .expect("write to String");
        }
    }
}

fn rust_damage_chain(
    var: &str,
    window: Option<&str>,
    damage_kind: Option<DamageKindIr>,
    inflictor: Option<&str>,
) -> String {
    let base = match window {
        Some(w) => format!("s.observe_damage_since(mark_{}, {var})", sanitize_ident(w)),
        None => format!("s.observe_damage_since(start_mark, {var})"),
    };
    let kind_chain = damage_kind.map_or_else(String::new, |dk| {
        format!(".kind(DamageKind::{})", damage_variant(dk))
    });
    let infl_chain = match inflictor {
        Some("__attack__") => ".by_attack()".to_string(),
        Some(k) if k.starts_with("item_") => format!(".by_item({k:?})"),
        Some(k) => format!(".by_ability(ability({k:?}))"),
        None => String::new(),
    };
    format!("{base}{kind_chain}{infl_chain}")
}

/// Maps a canonical Dota hero key (`"npc_dota_hero_..."`) to its typed `HeroId::*` constant.
#[must_use]
pub fn hero_const_expr(hero_key: &str) -> String {
    let symbol = match hero_key {
        "npc_dota_hero_nevermore" => "SHADOW_FIEND",
        "npc_dota_hero_queenofpain" => "QUEEN_OF_PAIN",
        "npc_dota_hero_necrolyte" => "NECROPHOS",
        "npc_dota_hero_skeleton_king" => "WRAITH_KING",
        "npc_dota_hero_zuus" => "ZEUS",
        "npc_dota_hero_vengefulspirit" => "VENGEFUL_SPIRIT",
        other => {
            let suffix = other.strip_prefix("npc_dota_hero_").unwrap_or(other);
            return format!("HeroId::{}", suffix.to_ascii_uppercase());
        }
    };
    format!("HeroId::{symbol}")
}

fn rust_fixed(value: dotaoss_proto::Fixed) -> String {
    format!("fixed!({})", value.shortest_decimal())
}

const fn status_field_name(flag: StatusFlagKind) -> &'static str {
    match flag {
        StatusFlagKind::Stunned => "stunned",
        StatusFlagKind::Silenced => "silenced",
        StatusFlagKind::Rooted => "rooted",
        StatusFlagKind::Muted => "muted",
        StatusFlagKind::Hexed => "hexed",
        StatusFlagKind::Disarmed => "disarmed",
        StatusFlagKind::Ethereal => "ethereal",
        StatusFlagKind::DebuffImmune => "debuff_immune",
        StatusFlagKind::Invulnerable => "invulnerable",
        StatusFlagKind::Invisible => "invisible",
        StatusFlagKind::Broken => "broken",
        StatusFlagKind::Taunted => "taunted",
        StatusFlagKind::Phased => "phased",
    }
}

fn rust_vec2(pos: Pos2) -> String {
    let p = pos.to_vec2();
    let (x, y) = (p.x.to_int(), p.y.to_int());
    if p == dotaoss_proto::Vec2::from_ints(x, y) {
        return format!("Vec2::from_ints({x}, {y})");
    }
    format!(
        "Vec2 {{ x: dotaoss_testkit::{}, y: dotaoss_testkit::{} }}",
        rust_fixed(p.x),
        rust_fixed(p.y)
    )
}

fn ticks_to_ms(ticks: u32, tick_rate: TickRate) -> u64 {
    // The scenario driver rounds elapsed time up to a tick, so round down here.
    crate::ticks_to_duration(Ticks::new(ticks), tick_rate).as_millis() as u64
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        out.insert_str(0, "sc_");
    }
    out
}

const fn control_variant(c: ControlKindIr) -> &'static str {
    match c {
        ControlKindIr::Stun => "Stun",
        ControlKindIr::Root => "Root",
        ControlKindIr::Disarm => "Disarm",
        ControlKindIr::Silence => "Silence",
        ControlKindIr::Break | ControlKindIr::SilverEdgeBreak => "Break",
        ControlKindIr::Mute => "Mute",
        ControlKindIr::Hex => "Hex",
        ControlKindIr::Ethereal => "Ethereal",
    }
}

const fn damage_variant(d: DamageKindIr) -> &'static str {
    match d {
        DamageKindIr::Physical => "Physical",
        DamageKindIr::Magical => "Magical",
        DamageKindIr::Pure => "Pure",
    }
}

const fn status_const(flag: StatusFlagKind) -> &'static str {
    match flag {
        StatusFlagKind::Stunned => "StatusFlags::STUNNED",
        StatusFlagKind::Silenced => "StatusFlags::SILENCED",
        StatusFlagKind::Rooted => "StatusFlags::ROOTED",
        StatusFlagKind::Muted => "StatusFlags::MUTED",
        StatusFlagKind::Hexed => "StatusFlags::HEXED",
        StatusFlagKind::Disarmed => "StatusFlags::DISARMED",
        StatusFlagKind::Ethereal => "StatusFlags::ETHEREAL",
        StatusFlagKind::DebuffImmune => "StatusFlags::DEBUFF_IMMUNE",
        StatusFlagKind::Invulnerable => "StatusFlags::INVULNERABLE",
        StatusFlagKind::Invisible => "StatusFlags::INVISIBLE",
        StatusFlagKind::Broken => "StatusFlags::BROKEN",
        StatusFlagKind::Taunted => "StatusFlags::TAUNTED",
        StatusFlagKind::Phased => "StatusFlags::PHASED",
    }
}

fn rust_ms(millis: u64) -> String {
    if millis > 0 && millis.is_multiple_of(1000) {
        format!("{}.s()", millis / 1000)
    } else {
        format!("{millis}.ms()")
    }
}

fn rust_secs(secs: f64) -> String {
    format!("{secs:?}.s()")
}

#[allow(
    clippy::float_arithmetic,
    reason = "converting facing degrees into a target point for Seat::facing"
)]
fn facing_target(origin: Pos2, deg: f64) -> Pos2 {
    let (fx, fy) = deg_to_forward_xy(deg);
    Pos2::new(origin.x + fx * 200.0, origin.y + fy * 200.0)
}

fn ability_learn_ranks(ability_key: &str, target_level: u8, hero_level: u8) -> u8 {
    let Some(def) = dotaoss_core::ABILITIES
        .iter()
        .find(|d| d.key == ability_key)
    else {
        return target_level;
    };
    let starts_at_one = def.innate
        || dotaoss_core::is_hero_innate(def.id)
        || def.granted_at.is_some_and(|from| hero_level >= from);
    target_level.saturating_sub(u8::from(starts_at_one))
}

#[cfg(test)]
mod margins {
    use std::time::Duration;

    use dotaoss_proto::{Fixed, Vec2};

    use super::*;

    fn assertion(kind: AssertionKind) -> String {
        let mut rust = String::new();
        emit_rust_assertion(
            &mut rust,
            "viewer",
            &AssertionIr::new("source", "unit", kind),
        );
        rust
    }

    #[test]
    fn exact_armor_and_health_fraction_emit_typed_equalities() {
        let armor = assertion(AssertionKind::ArmorEq {
            expected: Fixed::from_int(1),
        });
        assert!(armor.contains(".armor.assert_eq(fixed!(1))"), "{armor}");
        let frac = assertion(AssertionKind::HealthFractionEq {
            expected: Fixed::from_ratio(1, 2),
        });
        assert!(
            frac.contains(".health_fraction.assert_eq(fixed!(0.5))"),
            "{frac}"
        );
    }

    #[test]
    fn fractional_distance_is_not_rounded_up_to_a_whole_unit() {
        let rust = assertion(AssertionKind::PosWithin {
            center: Vec2 {
                x: Fixed::from_ratio(1, 2),
                y: Fixed::from_ratio(-1, 4),
            },
            radius: Fixed::from_ratio(1, 8),
        });
        assert!(rust.contains("fixed!(0.5)"), "{rust}");
        assert!(rust.contains("fixed!(-0.25)"), "{rust}");
        assert!(rust.contains("fixed!(0.125)"), "{rust}");
    }

    #[test]
    fn ticks_to_ms_follows_the_declared_tick_rate() {
        let twenty = TickRate::new(20).expect("20 Hz is a valid tick rate");
        assert_eq!(ticks_to_ms(1, TickRate::DOTA), 33);
        assert_eq!(ticks_to_ms(1, twenty), 50);
    }

    #[test]
    fn cooldown_ranges_preserve_their_typed_endpoints() {
        let rust = assertion(AssertionKind::ItemCooldownRange {
            item_key: "item".into(),
            min: Duration::from_millis(100),
            max: Duration::from_millis(200),
        });
        assert!(
            rust.contains(
                ".cooldown.assert_in(dotaoss_testkit::Interval::data(\"source\", 0.1.s()..=0.2.s()))"
            ),
            "{rust}"
        );
    }

    #[test]
    fn emitted_test_imports_scenarios_build_trait() {
        let mut sc = ScenarioIr::new("build_import_smoke");
        sc.setup.heroes.push(HeroSetupIr::new(
            "rad_0",
            TeamIr::Radiant,
            "npc_dota_hero_axe",
            Pos2::new(0.0, 0.0),
        ));
        let ev = OracleEvidence {
            dota_build: "7.42a".into(),
            seed: None,
            summary: String::new(),
            diffs: Vec::new(),
        };
        let rust = emit_dotaoss_testkit_rust(&sc, &ev);
        assert!(
            rust.contains("use dotaoss_scenarios::Build as _;"),
            "emitted test must import Build trait for `.build()`:\n{rust}"
        );
        assert!(rust.contains(".build();"), "{rust}");
    }
}
