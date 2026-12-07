//! Emits standalone, idiomatic, compiling `bota_testkit` Rust `#[test]` regression tests from
//! any [`ScenarioIr`] and Dota 7.42a [`OracleEvidence`].

use core::fmt::Write as _;

use bota_core::rules;

use super::ir::{
    AssertionIr, AssertionKind, CheatOpIr, ControlKindIr, DamageKindIr, HeroSetupIr,
    ModifierSetupIr, OracleEvidence, OrderIr, Pos2, ScenarioIr, StatusFlagKind, StepIr, TeamIr,
};

/// Generates a clean, standalone Rust `#[test]` written strictly through `bota_testkit`'s public
/// black-box causal API (zero `bota_server` imports, zero raw tick calls).
#[must_use]
pub fn emit_bota_testkit_rust(scenario: &ScenarioIr, evidence: &OracleEvidence) -> String {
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
            "//! Discrepancy @{} [{}] {}: bota={} vs dota={}",
            diff.checkpoint, diff.actor, diff.property, diff.bota_value, diff.dota_value
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "#![allow(unused_imports, unused_variables)]");
    let _ = writeln!(
        out,
        "use bota_core::{{hero_by_key, item_by_key, ABILITIES}};"
    );
    let _ = writeln!(
        out,
        "use bota_proto::{{AbilityId, ControlKind, DamageKind, Fixed, HeroId, ItemId, StatusFlags, Vec2}};"
    );
    let _ = writeln!(
        out,
        "use bota_testkit::{{ScenarioBuilder, Seat, assert_duration_approx, assert_fixed_near, ms, secs}};"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "#[allow(dead_code)]");
    let _ = writeln!(out, "fn hero_key(key: &str) -> HeroId {{");
    let _ = writeln!(
        out,
        "    hero_by_key(key).unwrap_or_else(|| panic!(\"unknown hero key: {{key}}\"))"
    );
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let _ = writeln!(out, "#[allow(dead_code)]");
    let _ = writeln!(out, "fn ability_key(key: &str) -> AbilityId {{");
    let _ = writeln!(
        out,
        "    ABILITIES.iter().find(|d| d.key == key).map(|d| d.id).unwrap_or_else(|| panic!(\"unknown ability key: {{key}}\"))"
    );
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let _ = writeln!(out, "#[allow(dead_code)]");
    let _ = writeln!(out, "fn item_key(key: &str) -> ItemId {{");
    let _ = writeln!(
        out,
        "    item_by_key(key).unwrap_or_else(|| panic!(\"unknown item key: {{key}}\"))"
    );
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let _ = writeln!(out, "#[test]");
    let _ = writeln!(out, "fn {fn_name}() {{");

    let hero_vars: Vec<String> = scenario
        .setup
        .heroes
        .iter()
        .map(|h| sanitize_ident(&h.id))
        .collect();

    let _ = writeln!(out, "    let builder = ScenarioBuilder::new()");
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
    let _ = writeln!(out, "        .neutral_items(true);");
    let _ = writeln!(out, "    let (mut s, [{}]) = builder", hero_vars.join(", "));
    let _ = writeln!(out, "        .seats([");
    for h in &scenario.setup.heroes {
        emit_seat_spec(&mut out, h);
    }
    let _ = writeln!(out, "        ])");
    let _ = writeln!(out, "        .build();");

    for (h, var) in scenario.setup.heroes.iter().zip(&hero_vars) {
        for m in &h.modifiers {
            match *m {
                ModifierSetupIr::Control {
                    control,
                    duration_secs,
                } => {
                    let _ = writeln!(
                        out,
                        "    s.hero({var}).control({var}, ControlKind::{}, secs({duration_secs:.3}));",
                        control_variant(control)
                    );
                }
                ModifierSetupIr::SpellImmunity { duration_secs } => {
                    let _ = writeln!(
                        out,
                        "    s.hero({var}).spell_immune(secs({duration_secs:.3}));"
                    );
                }
                ModifierSetupIr::Invulnerable => {
                    let _ = writeln!(out, "    s.hero({var}).invulnerable(true);");
                }
                ModifierSetupIr::RawModifier { .. } => {}
            }
        }
    }

    let viewer = hero_vars.first().map_or("s0", String::as_str);
    for tree in &scenario.setup.trees {
        let _ = writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(tree.pos));
    }
    let _ = writeln!(out, "    s.clear_events();");
    let _ = writeln!(out, "    let _start_mark = s.checkpoint();");

    for step in &scenario.steps {
        match step {
            StepIr::AdvanceTicks { ticks } => {
                let millis = ticks_to_ms(*ticks);
                let _ = writeln!(out, "    s.advance(ms({millis}));");
            }
            StepIr::Order {
                actor,
                order,
                expect_rejected,
            } => {
                emit_rust_order(&mut out, &sanitize_ident(actor), order, *expect_rejected);
            }
            StepIr::Cheat { op } => {
                emit_rust_cheat(&mut out, viewer, op);
            }
            StepIr::Checkpoint(cp) => {
                let _ = writeln!(out, "    // Checkpoint: {}", cp.label);
                let cp_var = sanitize_ident(&cp.label);
                for (h, var) in scenario.setup.heroes.iter().zip(&hero_vars) {
                    let _ = writeln!(
                        out,
                        "    let _hp_{cp_var}_{var} = s.try_view({var}).map_or(0, |v| v.hp); // {}",
                        h.id
                    );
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

fn emit_seat_spec(out: &mut String, h: &HeroSetupIr) {
    let ctor = match h.team {
        TeamIr::Radiant => "Seat::rad",
        TeamIr::Dire | TeamIr::Neutral => "Seat::dire",
    };
    let _ = write!(
        out,
        "            {ctor}(hero_key({:?})).at({})",
        h.hero_key,
        rust_vec2(h.pos)
    );
    if h.level > 1 {
        let _ = write!(out, ".level({})", h.level);
    }
    if h.max_abilities {
        let _ = write!(out, ".max_abilities()");
    }
    for ab in &h.abilities {
        let _ = write!(
            out,
            ".learn(ability_key({:?}), {})",
            ab.ability_key, ab.level
        );
    }
    for tal in &h.talents {
        let _ = write!(out, ".talent({tal:?})");
    }
    for it in &h.items {
        let _ = write!(out, ".item(item_key({it:?}))");
    }
    if h.shard {
        let _ = write!(out, ".shard()");
    }
    if h.scepter {
        let _ = write!(out, ".scepter()");
    }
    if let Some(hp) = h.hp {
        let _ = write!(out, ".hp({hp})");
    }
    if let Some(mana) = h.mana {
        let _ = write!(out, ".mana({mana})");
    }
    if h.disarmed {
        let _ = write!(out, ".disarmed()");
    }
    if h.held {
        let _ = write!(out, ".held()");
    }
    let _ = writeln!(out, ",");
}

fn emit_rust_order(out: &mut String, actor: &str, order: &OrderIr, expect_rejected: Option<bool>) {
    let suffix = match expect_rejected {
        Some(true) => ".expect_any_rejected();",
        Some(false) => ".expect_accepted();",
        None => ";",
    };
    let use_try = expect_rejected.is_some();
    match order {
        OrderIr::MoveTo { pos } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_move_to({}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(out, "    s.hero({actor}).move_to({});", rust_vec2(*pos));
            }
        }
        OrderIr::AttackUnit { target } => {
            let t = sanitize_ident(target);
            let _ = writeln!(out, "    s.hero({actor}).attack({t});");
        }
        OrderIr::AttackMove { pos } => {
            let _ = writeln!(out, "    s.hero({actor}).attack({});", rust_vec2(*pos));
        }
        OrderIr::Stop => {
            let _ = writeln!(out, "    s.hero({actor}).stop();");
        }
        OrderIr::Hold => {
            let _ = writeln!(out, "    s.hero({actor}).hold();");
        }
        OrderIr::CastNoTarget { ability_key } | OrderIr::ToggleAbility { ability_key } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_cast(ability_key({ability_key:?})){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).cast(ability_key({ability_key:?}));"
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
                    "    s.hero({actor}).try_cast_on(ability_key({ability_key:?}), {t}){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).cast_on(ability_key({ability_key:?}), {t});"
                );
            }
        }
        OrderIr::CastPoint { ability_key, pos } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_cast_on(ability_key({ability_key:?}), {}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).cast_on(ability_key({ability_key:?}), {});",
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
                "    s.hero({actor}).cast_vector(ability_key({ability_key:?}), {}, {});",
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
                "    s.hero({actor}).cast_vector(ability_key({ability_key:?}), {t}, {});",
                rust_vec2(*end)
            );
        }
        OrderIr::UseItemNoTarget { item_key } | OrderIr::ToggleItem { item_key } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_use_item(item_key({item_key:?})){suffix}"
                );
            } else {
                let _ = writeln!(out, "    s.hero({actor}).use_item(item_key({item_key:?}));");
            }
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let t = sanitize_ident(target);
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_use_item_on(item_key({item_key:?}), {t}){suffix}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).use_item_on(item_key({item_key:?}), {t});"
                );
            }
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            if use_try {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).try_use_item_on(item_key({item_key:?}), {}){suffix}",
                    rust_vec2(*pos)
                );
            } else {
                let _ = writeln!(
                    out,
                    "    s.hero({actor}).use_item_on(item_key({item_key:?}), {});",
                    rust_vec2(*pos)
                );
            }
        }
        OrderIr::LearnAbility { ability_key } => {
            let _ = writeln!(
                out,
                "    s.hero({actor}).learn_ability_order(ability_key({ability_key:?}));"
            );
        }
        OrderIr::LearnTalent { talent_key } => {
            let _ = writeln!(out, "    s.hero({actor}).talent({talent_key:?});");
        }
        OrderIr::BuyItem { item_key } => {
            let _ = writeln!(out, "    s.hero({actor}).buy(item_key({item_key:?}));");
        }
        OrderIr::SellItem { item_key } => {
            let _ = writeln!(out, "    s.hero({actor}).sell(item_key({item_key:?}));");
        }
        OrderIr::DropItem { item_key, pos } => {
            let _ = writeln!(
                out,
                "    s.hero({actor}).drop_item(item_key({item_key:?}), {});",
                rust_vec2(*pos)
            );
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            let _ = writeln!(
                out,
                "    s.hero({actor}).move_item(bota_proto::ItemSlot({from_slot}), bota_proto::ItemSlot({to_slot}));"
            );
        }
    }
}

fn emit_rust_cheat(out: &mut String, viewer: &str, op: &CheatOpIr) {
    match op {
        CheatOpIr::SetVitals { actor, hp, mana } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).set_vitals({hp:?}, {mana:?});");
        }
        CheatOpIr::SetPools {
            actor,
            hp_pct,
            mana_pct,
        } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).set_pools({hp_pct}, {mana_pct});");
        }
        CheatOpIr::SetFacing { actor, toward } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).face_toward({});", rust_vec2(*toward));
        }
        CheatOpIr::Teleport { actor, pos } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).at({});", rust_vec2(*pos));
        }
        CheatOpIr::Dispel {
            actor,
            strong,
            buffs,
        } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).dispel({strong}, {buffs});");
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
            let _ = writeln!(out, "    s.hero({a}).refresh_hero(true, {restore_vitals});");
        }
        CheatOpIr::ApplyControl {
            caster,
            target,
            control,
            duration_secs,
        } => {
            let t = sanitize_ident(target);
            let c = caster.as_deref().map_or_else(|| t.clone(), sanitize_ident);
            let _ = writeln!(
                out,
                "    s.hero({c}).control({t}, ControlKind::{}, secs({duration_secs:.3}));",
                control_variant(*control)
            );
        }
        CheatOpIr::ApplySpellImmunity {
            caster,
            target,
            duration_secs,
        } => {
            let t = sanitize_ident(target);
            let c = caster.as_deref().map_or_else(|| t.clone(), sanitize_ident);
            let _ = writeln!(
                out,
                "    s.hero({c}).spell_immune_on({t}, secs({duration_secs:.3}));"
            );
        }
        CheatOpIr::GrantItem { actor, item_key } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).item(item_key({item_key:?}));");
        }
        CheatOpIr::GrantUpgrade { actor, scepter } => {
            let a = sanitize_ident(actor);
            let method = if *scepter { "scepter" } else { "shard" };
            let _ = writeln!(out, "    s.hero({a}).{method}();");
        }
        CheatOpIr::LevelUp { actor, levels } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(
                out,
                "    s.hero({a}).cheat(bota_proto::Cheat::Levels {{ count: {levels} }});"
            );
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(
                out,
                "    s.hero({a}).learn(ability_key({ability_key:?}), 1);"
            );
        }
        CheatOpIr::MaxAbilities { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).max_abilities();");
        }
        CheatOpIr::Suicide { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).suicide();");
        }
        CheatOpIr::Respawn { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).respawn();");
        }
        CheatOpIr::Invulnerable { actor, on } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({a}).invulnerable({on});");
        }
        CheatOpIr::PlantTree { pos, .. } => {
            let _ = writeln!(out, "    s.plant_tree({viewer}, {});", rust_vec2(*pos));
        }
        CheatOpIr::DestroyUnit { actor } => {
            let a = sanitize_ident(actor);
            let _ = writeln!(out, "    s.hero({viewer}).destroy({a});");
        }
        CheatOpIr::TimeOfDay { night } => {
            let _ = writeln!(out, "    s.time_of_day({night});");
        }
        CheatOpIr::MarkDamageWindow { label } => {
            let w = sanitize_ident(label);
            let _ = writeln!(out, "    let mark_{w} = s.checkpoint();");
        }
        CheatOpIr::SpawnUnit { .. } => {}
    }
}

fn emit_rust_assertion(out: &mut String, viewer: &str, a: &AssertionIr) {
    let var = sanitize_ident(&a.actor);
    let aid = &a.id;
    match &a.kind {
        AssertionKind::HpEq { expected } => {
            let _ = writeln!(
                out,
                "    assert_eq!(s.try_view({var}).map_or(0, |v| v.hp), {expected}, \"{aid}\");"
            );
        }
        AssertionKind::HpNear { expected, tol } => {
            let _ = writeln!(out, "    let hp = s.try_view({var}).map_or(0, |v| v.hp);");
            let _ = writeln!(
                out,
                "    assert!((hp - {expected}).abs() <= {tol}, \"{aid}: expected {expected} +/- {tol}, got {{hp}}\");"
            );
        }
        AssertionKind::HpRange { min, max } => {
            let _ = writeln!(out, "    let hp = s.try_view({var}).map_or(0, |v| v.hp);");
            let _ = writeln!(
                out,
                "    assert!(({min}..={max}).contains(&hp), \"{aid}: expected [{min}, {max}], got {{hp}}\");"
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
                "    let delta = s.try_view({var}).map_or(0, |v| v.hp) - _hp_{fc}_{var};"
            );
            let _ = writeln!(
                out,
                "    assert!(({min}..={max}).contains(&delta), \"{aid}: expected delta [{min}, {max}], got {{delta}}\");"
            );
        }
        AssertionKind::ManaEq { expected } => {
            let _ = writeln!(
                out,
                "    assert_eq!(s.try_view({var}).map_or(0, |v| v.mana), {expected}, \"{aid}\");"
            );
        }
        AssertionKind::ManaNear { expected, tol } => {
            let _ = writeln!(out, "    let mp = s.try_view({var}).map_or(0, |v| v.mana);");
            let _ = writeln!(
                out,
                "    assert!((mp - {expected}).abs() <= {tol}, \"{aid}: expected {expected} +/- {tol}, got {{mp}}\");"
            );
        }
        AssertionKind::ManaRange { min, max } => {
            let _ = writeln!(out, "    let mp = s.try_view({var}).map_or(0, |v| v.mana);");
            let _ = writeln!(
                out,
                "    assert!(({min}..={max}).contains(&mp), \"{aid}: expected [{min}, {max}], got {{mp}}\");"
            );
        }
        AssertionKind::Alive { expected } => {
            if *expected {
                let _ = writeln!(out, "    assert!(s.is_alive({var}), \"{aid}\");");
            } else {
                let _ = writeln!(out, "    assert!(!s.is_alive({var}), \"{aid}\");");
            }
        }
        AssertionKind::PosNear { x, y, tol } => {
            let radius = tol.ceil().max(1.0) as i32;
            let _ = writeln!(
                out,
                "    s.expect_near({var}, {}, {radius});",
                rust_vec2(Pos2::new(*x, *y))
            );
        }
        AssertionKind::StatusFlag { flag, expected } => {
            let bits = status_const(*flag);
            if *expected {
                let _ = writeln!(
                    out,
                    "    assert!(s.try_view({var}).is_some_and(|v| v.has_status({bits})), \"{aid}\");"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    assert!(!s.try_view({var}).is_some_and(|v| v.has_status({bits})), \"{aid}\");"
                );
            }
        }
        AssertionKind::AbilityCooldownNear {
            ability_key,
            expected,
            tol,
        } => {
            let _ = writeln!(
                out,
                "    assert_duration_approx(s.view({var}).ability_cooldown_remaining(ability_key({ability_key:?})), secs({expected:.3}), secs({tol:.3}), {aid:?});"
            );
        }
        AssertionKind::AbilityChargesEq {
            ability_key,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    assert_eq!(s.view({var}).ability_charges(ability_key({ability_key:?})), {expected}, \"{aid}\");"
            );
        }
        AssertionKind::AbilityLevelEq {
            ability_key,
            expected,
        } => {
            let _ = writeln!(
                out,
                "    assert_eq!(s.view({var}).ability_level(ability_key({ability_key:?})), Some({expected}), \"{aid}\");"
            );
        }
        AssertionKind::ItemCooldownNear {
            item_key,
            expected,
            tol,
        } => {
            let _ = writeln!(
                out,
                "    assert_duration_approx(s.view({var}).item_cooldown(item_key({item_key:?})), secs({expected:.3}), secs({tol:.3}), {aid:?});"
            );
        }
        AssertionKind::ItemChargesEq { item_key, expected } => {
            let _ = writeln!(
                out,
                "    assert_eq!(s.view({var}).item_charges(item_key({item_key:?})), {expected}, \"{aid}\");"
            );
        }
        AssertionKind::HasItem { item_key, expected } => {
            if *expected {
                let _ = writeln!(
                    out,
                    "    assert!(s.view({var}).has_item(item_key({item_key:?})), \"{aid}\");"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    assert!(!s.view({var}).has_item(item_key({item_key:?})), \"{aid}\");"
                );
            }
        }
        AssertionKind::ArmorNear { expected, tol } => {
            let (exp_m, tol_m) = (milli(*expected), milli(*tol).max(1));
            let _ = writeln!(
                out,
                "    assert_fixed_near(s.view({var}).armor, Fixed::from_ratio({exp_m}, 1000), Fixed::from_ratio({tol_m}, 1000), {aid:?});"
            );
        }
        AssertionKind::MoveSpeedNear { expected, tol } => {
            let (exp_m, tol_m) = (milli(*expected), milli(*tol).max(1));
            let _ = writeln!(
                out,
                "    assert_fixed_near(s.view({var}).move_speed, Fixed::from_ratio({exp_m}, 1000), Fixed::from_ratio({tol_m}, 1000), {aid:?});"
            );
        }
        AssertionKind::AttackDamageRange { min, max } => {
            let _ = writeln!(out, "    let dmg = s.view({var}).attack_damage;");
            let _ = writeln!(
                out,
                "    assert!(({min}..={max}).contains(&dmg), \"{aid}: expected attack dmg [{min}, {max}], got {{dmg}}\");"
            );
        }
        AssertionKind::DamageTakenRange {
            window,
            damage_kind,
            inflictor,
            min,
            max,
        } => {
            let mark = window.as_deref().map_or_else(
                || "_start_mark".to_string(),
                |w| format!("mark_{}", sanitize_ident(w)),
            );
            let kind_chain = damage_kind.map_or_else(String::new, |dk| {
                format!(".kind(DamageKind::{})", damage_variant(dk))
            });
            let infl_chain = match inflictor.as_deref() {
                Some("__attack__") => ".by_attack()".to_string(),
                Some(k) if k.starts_with("item_") => format!(".by_item(item_key({k:?}))"),
                Some(k) => format!(".by_ability(ability_key({k:?}))"),
                None => String::new(),
            };
            let _ = writeln!(
                out,
                "    let dmg = s.events_for({viewer}).since({mark}).damaged({var}){kind_chain}{infl_chain}.total();"
            );
            let _ = writeln!(
                out,
                "    assert!(({min}..={max}).contains(&dmg), \"{aid}: expected damage [{min}, {max}], got {{dmg}}\");"
            );
        }
        AssertionKind::OrderRejected { .. } => {}
    }
}

fn rust_vec2(pos: Pos2) -> String {
    format!(
        "Vec2::from_ints({}, {})",
        pos.x.round() as i32,
        pos.y.round() as i32
    )
}

fn ticks_to_ms(ticks: u32) -> u64 {
    let rate = u64::from(rules::TICKS_PER_SECOND);
    u64::from(ticks).saturating_mul(1000).div_ceil(rate)
}

#[allow(
    clippy::float_arithmetic,
    reason = "milli-unit rounding for Fixed::from_ratio"
)]
fn milli(v: f64) -> i32 {
    (v * 1000.0).round() as i32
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
    }
}
