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

    let _ = writeln!(
        out,
        "//! Auto-emitted regression test verified against Dota {}.",
        evidence.dota_build
    );
    if let Some(seed) = evidence.seed {
        let _ = writeln!(out, "//! Fuzzer seed: {seed}");
    }
    if !evidence.summary.is_empty() {
        let _ = writeln!(out, "//! Summary: {}", evidence.summary);
    }
    for diff in &evidence.diffs {
        let _ = writeln!(
            out,
            "//! Discrepancy @{} [{}] {}: DotaOSS={} vs dota={}",
            diff.checkpoint, diff.actor, diff.property, diff.dotaoss_value, diff.dota_value
        );
    }
    let _ = writeln!(out);

    if !usage.core_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_core", &usage.core_imports);
    }
    if !usage.proto_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_proto", &usage.proto_imports);
    }
    if !usage.testkit_imports.is_empty() {
        emit_use_line(&mut out, "dotaoss_testkit", &usage.testkit_imports);
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "#[test]");
    let _ = writeln!(out, "fn {fn_name}() {{");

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
    let _ = writeln!(
        out,
        "    let ({srv_binding}, [{}]) = ScenarioBuilder::new()",
        hero_bindings.join(", ")
    );
    let _ = writeln!(out, "        .seed({})", scenario.setup.seed);
    let _ = writeln!(out, "        .all_vision({})", scenario.setup.all_vision);
    if scenario.setup.disable_creeps {
        let _ = writeln!(out, "        .no_creeps()");
    }
    if scenario.setup.wtf {
        let _ = writeln!(out, "        .wtf(true)");
    }
    if let Some(night) = scenario.setup.night {
        let _ = writeln!(out, "        .{}()", if night { "night" } else { "day" });
    }
    if let Some(bug) = &scenario.expected_dota_bug {
        let _ = writeln!(
            out,
            "        .expect_dota_bug({:?}, {:?})",
            bug.id, bug.reason
        );
    }
    let _ = writeln!(out, "        .neutral_items(true)");
    let _ = writeln!(out, "        .immortal_structures(true)");
    let _ = writeln!(out, "        .seats([");
    for h in &scenario.setup.heroes {
        emit_seat_spec(&mut out, h);
    }
    let _ = writeln!(out, "        ])");
    let _ = writeln!(out, "        .build();");

    for (h, var) in scenario.setup.heroes.iter().zip(&hero_vars) {
        if let Some(rel_gold) = h.reliable_gold {
            let _ = writeln!(out, "    s.hero({var}).reliable_gold({rel_gold});");
        }
        for m in &h.modifiers {
            match *m {
                ModifierSetupIr::Control {
                    control,
                    duration_secs,
                } => {
                    let _ = writeln!(
                        out,
                        "    s.hero({var}).control({var}, ControlKind::{}, {});",
                        control_variant(control),
                        rust_secs(duration_secs)
                    );
                }
                ModifierSetupIr::SpellImmunity { duration_secs } => {
                    let _ = writeln!(
                        out,
                        "    s.hero({var}).spell_immune({});",
                        rust_secs(duration_secs)
                    );
                }
                ModifierSetupIr::Invulnerable => {
                    let _ = writeln!(out, "    s.hero({var}).invulnerable(true);");
                }
                ModifierSetupIr::RawModifier { .. } => {}
            }
        }
    }

    let viewer = hero_vars.first().map_or("rad_0", String::as_str);
    for unit in &scenario.setup.units {
        emit_rust_unit_spawn(&mut out, viewer, unit, &usage.used_actors);
    }
    for tree in &scenario.setup.trees {
        let _ = writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(tree.pos));
    }
    if needs_mut {
        let _ = writeln!(out, "    s.clear_events();");
    }
    if usage.uses_start_mark {
        let _ = writeln!(out, "    let start_mark = s.checkpoint();");
    }

    for step in &scenario.steps {
        match step {
            StepIr::AdvanceTicks { ticks } => {
                let millis = ticks_to_ms(*ticks, tick_rate);
                let _ = writeln!(out, "    s.advance({});", rust_ms(millis));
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
                let _ = writeln!(out, "    let {actor} = s.illusion({owner}, {ordinal});");
            }
            StepIr::BindCourier { actor, owner } => {
                let (actor, owner) = (sanitize_ident(actor), sanitize_ident(owner));
                let _ = writeln!(out, "    let {actor} = s.bind_courier({owner});");
            }
            StepIr::BindSummon {
                actor,
                owner,
                ability_key,
                unit_key,
                ordinal,
            } => {
                let (actor, owner) = (sanitize_ident(actor), sanitize_ident(owner));
                let _ = writeln!(
                    out,
                    "    let {actor} = s.summoned({owner}, ability({ability_key:?}), {unit_key:?}, {ordinal});"
                );
            }
            StepIr::Checkpoint(cp) => {
                if !cp.assertions.is_empty()
                    || usage
                        .hp_snapshots
                        .iter()
                        .any(|(label, _)| label == &cp.label)
                {
                    let _ = writeln!(out, "    // Checkpoint: {}", cp.label);
                }
                let cp_var = sanitize_ident(&cp.label);
                for (label, actor_id) in &usage.hp_snapshots {
                    if label == &cp.label {
                        let var = sanitize_ident(actor_id);
                        let _ = writeln!(out, "    let hp_{cp_var}_{var} = s.observe({var}).hp;");
                    }
                }
                for assertion in &cp.assertions {
                    emit_rust_assertion(&mut out, viewer, assertion);
                }
            }
        }
    }

    let _ = writeln!(out, "}}");
    out
}

fn emit_use_line(out: &mut String, crate_name: &str, items: &BTreeSet<&'static str>) {
    if items.len() == 1 {
        let only = items.iter().next().expect("non-empty set");
        let _ = writeln!(out, "use {crate_name}::{only};");
    } else {
        let joined: Vec<&str> = items.iter().copied().collect();
        let _ = writeln!(out, "use {crate_name}::{{{}}};", joined.join(", "));
    }
}

fn scenario_needs_mut(scenario: &ScenarioIr) -> bool {
    !scenario.setup.units.is_empty()
        || !scenario.setup.trees.is_empty()
        || scenario
            .setup
            .heroes
            .iter()
            .any(|h| !h.modifiers.is_empty() || h.reliable_gold.is_some())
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
        if h.reliable_gold.is_some() {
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
                    WaitEventIr::Arrived { actor, .. } => {
                        u.testkit_imports.insert("fixed");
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
                | CheatOpIr::GrantItem { actor, .. }
                | CheatOpIr::GrantUpgrade { actor, .. }
                | CheatOpIr::MaxAbilities { actor }
                | CheatOpIr::Suicide { actor }
                | CheatOpIr::Respawn { actor }
                | CheatOpIr::Invulnerable { actor, .. } => {
                    u.used_actors.insert(actor.clone());
                }
                CheatOpIr::LevelUp { actor, .. } => {
                    u.proto_imports.insert("Cheat");
                    u.used_actors.insert(actor.clone());
                }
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
            StepIr::BindSummon { actor, owner, .. } => {
                u.testkit_imports.insert("ability");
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
                        } => {
                            u.hp_snapshots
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
                        | AssertionKind::AbilityCooldownRange { .. } => {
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
                        | AssertionKind::ItemCooldownRange { .. } => {
                            u.testkit_imports.insert("DurationExt");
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
                LaneCreepKindIr::Melee => "UnitKind::CreepMelee",
                LaneCreepKindIr::Ranged => "UnitKind::CreepRanged",
                LaneCreepKindIr::Siege => "UnitKind::CreepSiege",
                LaneCreepKindIr::Flagbearer => "UnitKind::CreepFlagbearer",
            };
            let tier = match tier {
                CreepTierIr::Normal => "CreepTier::Normal",
                CreepTierIr::Super => "CreepTier::Super",
                CreepTierIr::Mega => "CreepTier::Mega",
            };
            let _ = writeln!(
                out,
                "    let {binding} = s.spawn_unit({viewer}, {team}, DemoUnit::LaneCreep {{ kind: {kind}, tier: {tier} }}, {pos});"
            );
        }
        SpawnUnitKindIr::Neutral { unit_key } => {
            if let Some(kind) = resolve_neutral_key(unit_key) {
                let _ = writeln!(
                    out,
                    "    let {binding} = s.spawn_demo_neutral_at({viewer}, NeutralKind::{kind:?}, {pos});"
                );
            }
        }
        SpawnUnitKindIr::TargetDummy => {
            let _ = writeln!(
                out,
                "    let {binding} = s.spawn_demo_dummy_at({viewer}, {pos});"
            );
        }
    }
    if let Some(hp) = u.hp {
        let _ = writeln!(out, "    s.set_unit_hp({var}, {hp});");
    }
    if let Some(mana) = u.mana {
        let _ = writeln!(out, "    s.set_mana({var}, {mana});");
    }
}

fn emit_seat_spec(out: &mut String, h: &HeroSetupIr) {
    let ctor = match h.team {
        TeamIr::Radiant => "Seat::rad",
        TeamIr::Dire | TeamIr::Neutral => "Seat::dire",
    };
    let _ = write!(
        out,
        "            {ctor}({}).at({})",
        hero_const_expr(&h.hero_key),
        rust_vec2(h.pos)
    );
    if h.level > 1 {
        let _ = write!(out, ".level({})", h.level);
    }
    if h.max_abilities {
        let _ = write!(out, ".max_abilities()");
    }
    for ab in &h.abilities {
        let ranks = ability_learn_ranks(&ab.ability_key, ab.level, h.level);
        if ranks > 0 {
            let _ = write!(out, ".learn(ability({:?}), {ranks})", ab.ability_key);
        }
    }
    for tal in &h.talents {
        let _ = write!(out, ".talent({tal:?})");
    }
    for it in &h.items {
        let _ = write!(out, ".item({it:?})");
    }
    if h.shard {
        let _ = write!(out, ".shard()");
    }
    if h.scepter {
        let _ = write!(out, ".scepter()");
    }
    if let Some(g) = h.gold {
        let _ = write!(out, ".gold({g})");
    }
    if let Some(deg) = h.facing_deg {
        let _ = write!(out, ".facing({})", rust_vec2(facing_target(h.pos, deg)));
    }
    if let (Some(hp_pct), Some(mp_pct)) = (h.hp_pct, h.mana_pct) {
        let _ = write!(out, ".pools({hp_pct}, {mp_pct})");
    } else if let Some(hp_pct) = h.hp_pct {
        let _ = write!(out, ".pools({hp_pct}, 100)");
    } else if let Some(mp_pct) = h.mana_pct {
        let _ = write!(out, ".pools(100, {mp_pct})");
    }
    if let Some(hp) = h.hp {
        let _ = write!(out, ".hp({hp})");
    }
    if let Some(mana) = h.mana {
        let _ = write!(out, ".mana({mana})");
    }
    if h.no_auto_attack && h.held && !h.disarmed {
        let _ = write!(out, ".passive()");
    } else {
        if h.no_auto_attack {
            let _ = write!(out, ".no_auto_attack()");
        }
        if h.disarmed {
            let _ = write!(out, ".disarmed()");
        }
        if h.held {
            let _ = write!(out, ".held()");
        }
    }
    let _ = writeln!(out, ",");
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
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_move_to({}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).move_to({});",
                    rust_vec2(*pos)
                );
            }
        }
        OrderIr::AttackUnit { target } => {
            let t = sanitize_ident(target);
            let _ = writeln!(out, "    s.{actor_method}({actor}).attack({t});");
        }
        OrderIr::AttackMove { pos } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).attack({});",
                rust_vec2(*pos)
            );
        }
        OrderIr::Stop => {
            let _ = writeln!(out, "    s.{actor_method}({actor}).stop();");
        }
        OrderIr::Hold => {
            let _ = writeln!(out, "    s.{actor_method}({actor}).hold();");
        }
        OrderIr::ToggleAuto { ability_key } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).toggle_auto(ability({ability_key:?}));"
            );
        }
        OrderIr::CastNoTarget { ability_key } | OrderIr::ToggleAbility { ability_key } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast(ability({ability_key:?})){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast(ability({ability_key:?}));"
                );
            }
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let t = sanitize_ident(target);
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast_on(ability({ability_key:?}), {t}){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast_on(ability({ability_key:?}), {t});"
                );
            }
        }
        OrderIr::CastPoint { ability_key, pos } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_cast_on(ability({ability_key:?}), {}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).cast_on(ability({ability_key:?}), {});",
                    rust_vec2(*pos)
                );
            }
        }
        OrderIr::CastVector {
            ability_key,
            start,
            end,
        } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).cast_vector(ability({ability_key:?}), {}, {});",
                rust_vec2(*start),
                rust_vec2(*end)
            );
        }
        OrderIr::CastVectorUnit {
            ability_key,
            target,
            end,
        } => {
            let t = sanitize_ident(target);
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).cast_vector(ability({ability_key:?}), {t}, {});",
                rust_vec2(*end)
            );
        }
        OrderIr::UseItemNoTarget { item_key } | OrderIr::ToggleItem { item_key } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item({item_key:?}){suffix}"
                );
            } else {
                let _ = writeln!(out, "    s.{actor_method}({actor}).use_item({item_key:?});");
            }
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let t = sanitize_ident(target);
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item_on({item_key:?}, {t}){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).use_item_on({item_key:?}, {t});"
                );
            }
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    {prefix}s.{actor_method}({actor}).try_use_item_on({item_key:?}, {}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.{actor_method}({actor}).use_item_on({item_key:?}, {});",
                    rust_vec2(*pos)
                );
            }
        }
        OrderIr::LearnAbility { ability_key } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).learn_ability_order(ability({ability_key:?}));"
            );
        }
        OrderIr::LearnTalent { talent_key } => {
            let _ = writeln!(out, "    s.{actor_method}({actor}).talent({talent_key:?});");
        }
        OrderIr::BuyItem { item_key } => {
            let _ = writeln!(out, "    s.{actor_method}({actor}).buy({item_key:?});");
        }
        OrderIr::SellItem { item_key } => {
            let _ = writeln!(out, "    s.{actor_method}({actor}).sell({item_key:?});");
        }
        OrderIr::DropItem { item_key, pos } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).drop_item({item_key:?}, {});",
                rust_vec2(*pos)
            );
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).move_item(ItemSlot({from_slot}), ItemSlot({to_slot}));"
            );
        }
        OrderIr::GiveItem { item_key, target } => {
            let _ = writeln!(
                out,
                "    s.{actor_method}({actor}).put_item({item_key:?}, {});",
                sanitize_ident(target)
            );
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
            let _ = writeln!(out, "    s.{m}({a}).set_vitals({hp:?}, {mana:?});");
        }
        CheatOpIr::SetPools {
            actor,
            hp_pct,
            mana_pct,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).set_pools({hp_pct}, {mana_pct});");
        }
        CheatOpIr::SetFacing { actor, toward } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).face_toward({});", rust_vec2(*toward));
        }
        CheatOpIr::Teleport { actor, pos } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).at({});", rust_vec2(*pos));
        }
        CheatOpIr::Dispel {
            actor,
            strong,
            buffs,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).dispel({strong}, {buffs});");
        }
        CheatOpIr::Hit {
            attacker,
            target,
            amount,
            kind,
            ..
        } => {
            let t = sanitize_ident(target);
            let a = attacker
                .as_deref()
                .map_or_else(|| t.clone(), sanitize_ident);
            let _ = writeln!(
                out,
                "    s.hit({a}, {t}, {amount}, DamageKind::{});",
                damage_variant(*kind)
            );
        }
        CheatOpIr::ResetCooldowns {
            actor,
            restore_vitals,
        } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).refresh_hero(true, {restore_vitals});");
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
            let _ = writeln!(
                out,
                "    s.{m}({c}).control({t}, ControlKind::{}, {});",
                control_variant(*control),
                rust_secs(*duration_secs)
            );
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
            let _ = writeln!(
                out,
                "    s.{m}({c}).spell_immune_on({t}, {});",
                rust_secs(*duration_secs)
            );
        }
        CheatOpIr::GrantItem { actor, item_key } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).item({item_key:?});");
        }
        CheatOpIr::GrantUpgrade { actor, scepter } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let upgrade = if *scepter { "scepter" } else { "shard" };
            let _ = writeln!(out, "    s.{m}({a}).{upgrade}();");
        }
        CheatOpIr::LevelUp { actor, levels } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(
                out,
                "    s.{m}({a}).cheat(Cheat::Levels {{ count: {levels} }});"
            );
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).learn(ability({ability_key:?}), 1);");
        }
        CheatOpIr::MaxAbilities { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).max_abilities();");
        }
        CheatOpIr::Suicide { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).suicide();");
        }
        CheatOpIr::Respawn { actor } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).respawn();");
        }
        CheatOpIr::Invulnerable { actor, on } => {
            let a = sanitize_ident(actor);
            let m = method_of(actor);
            let _ = writeln!(out, "    s.{m}({a}).invulnerable({on});");
        }
        CheatOpIr::PlantTree { pos, .. } => {
            let _ = writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(*pos));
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
            let _ = writeln!(
                out,
                "    let {ident} = s.spawn_rune_at({viewer}, dotaoss_proto::RuneKind::{variant}, {});",
                rust_vec2(*pos)
            );
        }
        CheatOpIr::DestroyUnit { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({viewer}).destroy({a});");
        }
        CheatOpIr::TimeOfDay { night } => {
            let _ = writeln!(out, "    s.time_of_day({night});");
        }
        CheatOpIr::MarkDamageWindow { label } => {
            if usage.used_damage_windows.contains(label) {
                let w = sanitize_ident(label);
                let _ = writeln!(out, "    let mark_{w} = s.checkpoint();");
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
            let _ = writeln!(
                out,
                "    s.wait_for_damage_on({viewer}, {v}, {});",
                rust_ms(timeout_ms)
            );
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
            let _ = writeln!(out, "    s.{method}({a}, {bits}, {});", rust_ms(timeout_ms));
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
            let _ = writeln!(
                out,
                "    s.{method}({a}, effect({effect_key:?}), {});",
                rust_ms(timeout_ms)
            );
        }
        WaitEventIr::Death { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.wait_for_death({a}, {});", rust_ms(timeout_ms));
        }
        WaitEventIr::CastComplete { actor, ability_key } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(
                out,
                "    s.wait_until({}, \"cast {ability_key}\", |srv| srv.observe({a}).ability(ability({ability_key:?})).cooldown.value() > 0.ms());",
                rust_ms(timeout_ms)
            );
        }
        WaitEventIr::ItemUsed { actor, item_key } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(
                out,
                "    s.wait_until({}, \"item {item_key}\", |srv| !srv.observe({a}).item({item_key:?}).has.value() || srv.observe({a}).item({item_key:?}).cooldown.value() > 0.ms());",
                rust_ms(timeout_ms)
            );
        }
        WaitEventIr::HealthDecreased {
            actor,
            from_checkpoint,
        } => {
            let (actor, checkpoint) = (sanitize_ident(actor), sanitize_ident(from_checkpoint));
            let _ = writeln!(
                out,
                "    s.wait_health_decrease({actor}, hp_{checkpoint}_{actor}.clone());"
            );
        }
        WaitEventIr::RuneGone { rune } => {
            let r = sanitize_ident(rune);
            let _ = writeln!(
                out,
                "    s.wait_rune_gone({viewer}, {r}, {});",
                rust_ms(timeout_ms)
            );
        }
        WaitEventIr::Arrived { actor, pos, radius } => {
            let a = sanitize_ident(actor);
            let r = radius.ceil().max(1.0) as i32;
            let _ = writeln!(
                out,
                "    s.wait_until({}, \"arrived\", |srv| srv.observe({a}).pos.value().within({}, fixed!({r})));",
                rust_ms(timeout_ms),
                rust_vec2(*pos)
            );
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
            let _ = writeln!(
                out,
                "    s.observe({var}).health_fraction{bug}.assert_eq({});",
                rust_fixed(*expected)
            );
        }
        AssertionKind::HealthFractionRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).health_fraction{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            );
        }
        AssertionKind::HpEq { expected } => {
            let _ = writeln!(out, "    s.observe({var}).hp{bug}.assert_eq({expected});");
        }
        AssertionKind::HpRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).hp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::MaxHpRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).max_hp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::MaxManaRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).max_mana{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::HpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            let _ = writeln!(
                out,
                "    (s.observe({var}).hp - hp_{fc}_{var}.clone()){bug}.assert_eq({expected});"
            );
        }
        AssertionKind::HpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let fc = sanitize_ident(from_checkpoint);
            let _ = writeln!(
                out,
                "    (s.observe({var}).hp - hp_{fc}_{var}.clone()){bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::ManaEq { expected } => {
            let _ = writeln!(out, "    s.observe({var}).mana{bug}.assert_eq({expected});");
        }
        AssertionKind::ManaRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).mana{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::Alive { expected } => {
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            let _ = writeln!(out, "    s.observe({var}).alive{bug}.{method}();");
        }
        AssertionKind::PositionOutside { center, radius } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_outside(Vec2 {{ x: {}, y: {} }}, {});",
                rust_fixed(center.x),
                rust_fixed(center.y),
                rust_fixed(*radius)
            );
        }
        AssertionKind::PosEq { expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_eq(Vec2 {{ x: {}, y: {} }});",
                rust_fixed(expected.x),
                rust_fixed(expected.y)
            );
        }
        AssertionKind::PosWithin { center, radius } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).pos{bug}.assert_within(Vec2 {{ x: {}, y: {} }}, dotaoss_testkit::Interval::data({source:?}, fixed!(0)..={}));",
                rust_fixed(center.x),
                rust_fixed(center.y),
                rust_fixed(*radius)
            );
        }
        AssertionKind::StatusFlag { flag, expected } => {
            let field = status_field_name(*flag);
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            let _ = writeln!(out, "    s.observe({var}).{field}{bug}.{method}();");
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
            let _ = writeln!(
                out,
                "    s.observe({var}).has_effect(effect({effect_key:?})){bug}.{method}();"
            );
        }
        AssertionKind::AbilityCooldownEq {
            ability_key,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_eq({});",
                rust_secs(expected.as_secs_f64())
            );
        }
        AssertionKind::AbilityCooldownRange {
            ability_key,
            min,
            max,
        } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).cooldown{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            );
        }
        AssertionKind::AbilityChargesEq {
            ability_key,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).charges{bug}.assert_eq({expected});"
            );
        }
        AssertionKind::AbilityLevelEq {
            ability_key,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).level{bug}.assert_eq({expected});"
            );
        }
        AssertionKind::ItemCooldownEq { item_key, expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_eq({});",
                rust_secs(expected.as_secs_f64())
            );
        }
        AssertionKind::ItemCooldownRange { item_key, min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).cooldown{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_secs(min.as_secs_f64()),
                rust_secs(max.as_secs_f64())
            );
        }
        AssertionKind::ItemChargesEq { item_key, expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).charges{bug}.assert_eq({expected});"
            );
        }
        AssertionKind::HasItem { item_key, expected } => {
            let method = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            let _ = writeln!(
                out,
                "    s.observe({var}).item({item_key:?}).has{bug}.{method}();"
            );
        }
        AssertionKind::ArmorEq { expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).armor{bug}.assert_eq({});",
                rust_fixed(*expected)
            );
        }
        AssertionKind::ArmorRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).armor{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            );
        }
        AssertionKind::MoveSpeedEq { expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).move_speed{bug}.assert_eq({});",
                rust_fixed(*expected)
            );
        }
        AssertionKind::MoveSpeedRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).move_speed{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {}..={}));",
                rust_fixed(*min),
                rust_fixed(*max)
            );
        }
        AssertionKind::AttackDamageEq { expected } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).attack_damage{bug}.assert_eq({expected});"
            );
        }
        AssertionKind::AttackDamageRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).attack_damage{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::DamageTakenEq {
            window,
            damage_kind,
            inflictor,
            expected,
        } => {
            let chain =
                rust_damage_chain(&var, window.as_deref(), *damage_kind, inflictor.as_deref());
            let _ = writeln!(out, "    {chain}{bug}.assert_eq({expected});");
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
            let _ = writeln!(
                out,
                "    {chain}{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::OrderRejected { .. } => {}
        AssertionKind::XpEq { expected } => {
            let _ = writeln!(out, "    s.observe({var}).xp{bug}.assert_eq({expected});");
        }
        AssertionKind::XpRange { min, max } => {
            let _ = writeln!(
                out,
                "    s.observe({var}).xp{bug}.assert_in(dotaoss_testkit::Interval::data({source:?}, {min}..={max}));"
            );
        }
        AssertionKind::XpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    // XP delta from {from_checkpoint}: expected {expected}"
            );
        }
        AssertionKind::XpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let _ = writeln!(
                out,
                "    // XP delta from {from_checkpoint}: expected {min}..={max}"
            );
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
            let _ = writeln!(
                out,
                "    s.observe({var}).ability(ability({ability_key:?})).on{bug}.{m}();"
            );
        }
        AssertionKind::RuneExists { expected } => {
            let m = if *expected {
                "assert_true"
            } else {
                "assert_false"
            };
            let _ = writeln!(
                out,
                "    s.observe_rune_exists({viewer}, {var}){bug}.{m}();"
            );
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
        ControlKindIr::Break => "Break",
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
}
