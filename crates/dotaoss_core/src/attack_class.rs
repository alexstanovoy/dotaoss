//! Dota's attack classes: how much of an attack's damage reaches a target,
//! by what struck and what was struck, before armor.

use dotaoss_proto::UnitKind;

use crate::kind_def;

/// How a kind of unit's attacks or body answer the class table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackClass {
    /// A hero: full damage but to what is reinforced.
    Hero,
    /// Melee and flagbearer lane creeps.
    Runty,
    /// Ranged lane creeps.
    Piercing,
    /// Siege creeps and every building.
    Reinforced,
    /// Everything else: full damage everywhere.
    Plain,
    /// The jungle's attack, and the attack of a summon that strikes as the jungle does: full
    /// damage but 70% to what is reinforced. Build 6997 takes 70 off a tower of no armor from
    /// an attack of 100 by a Kobold, wild or dominated, a Warlock Golem or a Treant of no player.
    Basic,
    /// The attack of a player's Treant or Bone Guard skeleton: full damage but 60% to what is
    /// reinforced (build 6997: 60 off a tower of no armor from an attack of 100).
    Summoned,
}

/// Percent of an attack's damage that reaches a target, by the attacker's
/// kind and the target's.
#[inline]
pub fn attack_class_pct(attacker: UnitKind, target: UnitKind) -> i32 {
    class_pct(kind_def(attacker).attack_class, target)
}

/// The same for an attacker whose class is not its kind's: a neutral with
/// the Piercing ability attacks as [`AttackClass::Piercing`]. The target
/// answers with its kind's [`defense_class`](crate::KindDef::defense_class).
#[inline]
pub fn class_pct(attacker: AttackClass, target: UnitKind) -> i32 {
    class_pct_between(attacker, kind_def(target).defense_class)
}

/// Percent of an attack's damage that reaches a target with an explicit defense class.
#[inline]
pub fn class_pct_between(attacker: AttackClass, target: AttackClass) -> i32 {
    match (attacker, target) {
        (AttackClass::Runty, AttackClass::Hero) => 75,
        (AttackClass::Runty, AttackClass::Reinforced) => 70,
        (AttackClass::Piercing, AttackClass::Hero) => 50,
        (AttackClass::Piercing, AttackClass::Reinforced) => 35,
        (AttackClass::Piercing, _) => 150,
        (AttackClass::Hero, AttackClass::Reinforced) => 50,
        (AttackClass::Basic, AttackClass::Reinforced) => 70,
        (AttackClass::Summoned, AttackClass::Reinforced) => 60,
        (AttackClass::Reinforced, AttackClass::Reinforced) => 250,
        _ => 100,
    }
}
