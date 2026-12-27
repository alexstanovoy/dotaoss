//! Trusted setup modifiers: which spawns they take and how long they hold.

use dotaoss_core::MELEE_CREEP;

use super::support::{a_spec, spec};
use crate::game::tests::support;
use crate::game::{
    AppliedModifier, AppliedModifiers, AppliedOrigin, MAX_SPAWN_MODIFIERS, MAX_SPAWN_TARGETS,
    MatchConfig, MatchConfigError, ModifierDuration, SpawnCategory, SpawnModifier,
    SpawnModifierError, SpawnSelector, SpawnTarget, World,
};
use dotaoss_proto::{MAX_MODIFIER_TICKS, MapId, ModifierSpec, Team, UnitKind, Vec2};

/// A rule taking everything either side, running until the body falls.
fn a_rule(spec: ModifierSpec) -> SpawnModifier {
    SpawnModifier {
        select: SpawnSelector {
            team: None,
            targets: Vec::new(),
        },
        spec,
        duration: ModifierDuration::MatchLong,
    }
}

/// A one-seat match on the full map with the given rules.
fn config(cheats: bool, rules: Vec<SpawnModifier>) -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        map: MapId(0),
        cheats,
        spawn_modifiers: rules,
        ..support::config()
    }
}

/// A rule scaling maximum health by `scale` basis points on everything.
fn hp_rule(scale: i32) -> SpawnModifier {
    a_rule(spec(|s| s.max_hp = scale))
}

/// The hash of a world holding one applied spec.
fn hash_with_spec(spec: ModifierSpec) -> u64 {
    let mut world = World::new(&crate::KITS);
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(2000, 2000));
    let mut applied = AppliedModifiers::default();
    applied.push(AppliedModifier {
        spec,
        ticks_left: Some(10),
        origin: AppliedOrigin::Setup,
    });
    world.applied.insert(creep, applied);
    world.settle();
    world.hash()
}

/// One named change to a spec field.
type FieldChange = (&'static str, fn(&mut ModifierSpec));

#[test]
fn every_modifier_field_changes_the_hash() {
    let base = a_spec();
    let baseline = hash_with_spec(base);
    let changes: [FieldChange; 11] = [
        ("magic_resist", |s| s.magic_resist += 1),
        ("status_resist", |s| s.status_resist += 1),
        ("physical_damage", |s| s.physical_damage += 1),
        ("magic_damage", |s| s.magic_damage += 1),
        ("pure_damage", |s| s.pure_damage += 1),
        ("cooldown_rate", |s| s.cooldown_rate += 1),
        ("mana_cost_rate", |s| s.mana_cost_rate += 1),
        ("move_speed", |s| s.move_speed += 1),
        ("max_hp", |s| s.max_hp += 1),
        ("max_mana", |s| s.max_mana += 1),
        ("gold_income", |s| s.gold_income += 1),
    ];
    for (name, change) in changes {
        let mut changed = base;
        change(&mut changed);
        assert_ne!(
            hash_with_spec(changed),
            baseline,
            "{name} must show in the hash"
        );
    }
}

/// The hash of a world carrying one trusted spawn rule.
fn hash_with_rule(rule: SpawnModifier) -> u64 {
    let mut world = World::new(&crate::KITS);
    world.spawn_modifiers = vec![rule];
    world.hash()
}

/// One named change to a spawn rule.
type RuleChange = (&'static str, fn(&mut SpawnModifier));

#[test]
fn every_spawn_rule_field_changes_the_hash() {
    let base = hp_rule(12_500);
    let baseline = hash_with_rule(base.clone());
    let changes: [RuleChange; 5] = [
        ("team", |r| r.select.team = Some(Team::Dire)),
        ("category", |r| {
            r.select.targets = vec![SpawnTarget::Category(SpawnCategory::Hero)];
        }),
        ("kind", |r| {
            r.select.targets = vec![SpawnTarget::Kind(UnitKind::Tower)];
        }),
        ("duration", |r| r.duration = ModifierDuration::Ticks(5)),
        ("spec", |r| r.spec.max_hp = 12_501),
    ];
    for (name, change) in changes {
        let mut changed = base.clone();
        change(&mut changed);
        assert_ne!(
            hash_with_rule(changed),
            baseline,
            "{name} must show in the hash"
        );
    }
    let mut two = World::new(&crate::KITS);
    two.spawn_modifiers = vec![base.clone(), base];
    assert_ne!(two.hash(), baseline, "the number of rules must show");
}

#[test]
fn invalid_rules_are_refused_at_setup() {
    let refused = |error| Err(MatchConfigError::SpawnModifier { at: 0, error });
    let mut cfg = config(false, vec![a_rule(ModifierSpec::NOMINAL)]);
    cfg.spawn_modifiers[0].spec.status_resist = ModifierSpec::MAX_STATUS_RESIST + 1;
    assert_eq!(cfg.validate(), refused(SpawnModifierError::UnboundedSpec));
    cfg.spawn_modifiers[0].spec = ModifierSpec::NOMINAL;
    for ticks in [0, MAX_MODIFIER_TICKS + 1] {
        cfg.spawn_modifiers[0].duration = ModifierDuration::Ticks(ticks);
        assert_eq!(
            cfg.validate(),
            refused(SpawnModifierError::BadDuration),
            "{ticks} ticks"
        );
    }
    cfg.spawn_modifiers[0].duration = ModifierDuration::MatchLong;
    let selector = &mut cfg.spawn_modifiers[0].select.targets;
    *selector = vec![SpawnTarget::Kind(UnitKind::Hero); MAX_SPAWN_TARGETS];
    assert_eq!(cfg.validate(), Ok(()), "the selector bound is allowed");
    cfg.spawn_modifiers[0]
        .select
        .targets
        .push(SpawnTarget::Kind(UnitKind::Hero));
    assert_eq!(
        cfg.validate(),
        refused(SpawnModifierError::TooManyTargets {
            count: MAX_SPAWN_TARGETS + 1,
        })
    );
    cfg.spawn_modifiers = vec![a_rule(ModifierSpec::NOMINAL); MAX_SPAWN_MODIFIERS + 1];
    assert_eq!(
        cfg.validate(),
        Err(MatchConfigError::TooManySpawnModifiers {
            count: MAX_SPAWN_MODIFIERS + 1,
        })
    );
    cfg.spawn_modifiers = vec![a_rule(ModifierSpec::NOMINAL); MAX_SPAWN_MODIFIERS];
    assert_eq!(cfg.validate(), Ok(()), "the bound itself is allowed");
}

#[test]
#[should_panic(
    expected = "the match setup was refused: spawn modifier 0 is refused: 17 selector targets exceed the 16 a rule may carry"
)]
fn for_match_refuses_an_oversized_selector_loudly() {
    let mut rule = a_rule(ModifierSpec::NOMINAL);
    rule.select.targets = vec![SpawnTarget::Kind(UnitKind::Hero); MAX_SPAWN_TARGETS + 1];
    let cfg = config(false, vec![rule]);
    let _ = World::for_match(&crate::KITS, &cfg, cfg.rng());
}

#[test]
#[should_panic(
    expected = "the match setup was refused: 65 spawn modifiers exceed the 64 a match may carry"
)]
fn for_match_refuses_an_oversized_rule_list_loudly() {
    let cfg = config(
        false,
        vec![a_rule(ModifierSpec::NOMINAL); MAX_SPAWN_MODIFIERS + 1],
    );
    let _ = World::for_match(&crate::KITS, &cfg, cfg.rng());
}

#[test]
#[should_panic(
    expected = "spawn modifier 1 was applied without being checked: 17 selector targets exceed the 16 a rule may carry"
)]
fn a_spawn_refuses_an_unchecked_rule_with_its_index_and_reason() {
    let mut invalid = a_rule(ModifierSpec::NOMINAL);
    invalid.select.targets = vec![SpawnTarget::Kind(UnitKind::CreepMelee); MAX_SPAWN_TARGETS + 1];
    let mut world = World::new(&crate::KITS);
    world.spawn_modifiers = vec![a_rule(ModifierSpec::NOMINAL), invalid];
    world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(2000, 2000));
}
