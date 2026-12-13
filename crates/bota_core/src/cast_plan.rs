//! When a cast settles: what kind of cast it is to the rules that watch casts, at which edge of
//! its action it pays its mana and starts its cooldown, how far it reaches a unit, and whether it
//! starts out on cooldown. Read from the ability's script (its `AbilityBehavior`) plus the few
//! rows the script does not say and Dota's code decides.
//!
//! The edges are those of the action a cast already has: its cast point, or the release of the
//! swing an attack modifier rides. A plan names one of them and the world settles the cast there,
//! once.

use crate::{AbilityDef, Behavior, ability_data};

/// What a cast is to the rules that watch casts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastClass {
    /// An ordinary spell: every on-cast trigger sees it.
    Spell,
    /// `DOTA_ABILITY_BEHAVIOR_TOGGLE`: switching it is no cast to the on-cast triggers.
    Toggle,
    /// A stance its caster steps through (Drunken Brawler, an immediate no-target cast Dota does
    /// not mark as a toggle): it switches like a toggle and is no cast to the on-cast triggers.
    Stance,
    /// `DOTA_ABILITY_BEHAVIOR_ATTACK`: an order to cast it rides the caster's next swing, which
    /// the cast goes off with.
    AttackModifier,
}

impl CastClass {
    /// Whether the on-cast triggers (Magic Stick, Brewed Up, Warpath, spell procs, ...) see it.
    #[must_use]
    pub const fn counts_as_cast(self) -> bool {
        matches!(self, Self::Spell | Self::AttackModifier)
    }
}

/// The edge of its action at which a cast pays or starts its cooldown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// When the cast point passes and the cast goes off.
    CastPoint,
    /// When the swing an attack modifier rides releases.
    AttackRelease,
    /// Not at any edge of the cast: what the ability does later starts it itself.
    Never,
}

/// What a unit-targeted cast's range is measured to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HullRule {
    /// From the caster's centre to the target's edge: the range plus the target's hull. Dota
    /// casts Storm Bolt (range 600) at Pudge from 618.3 to 629.2 away, between `600 + 24` and
    /// `600 + 24 + 24`, one 325/30 step short of the latter.
    TargetHull,
    /// Edge to edge, as an attack reaches: the range plus both hulls.
    BothHulls,
}

/// When and how one ability's cast settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastPlan {
    pub class: CastClass,
    pub pays: At,
    pub cooldown: At,
    pub reach: HullRule,
    /// Whether the ability starts on cooldown when its unit comes into the game.
    pub cooldown_at_spawn: bool,
}

/// What a row of [`DECLARED`] says that the script does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Class(CastClass),
    Pays(At),
    Cooldown(At),
    CooldownAtSpawn,
}

/// The few casts whose settlement Dota's code decides and the script does not say, by Dota key.
const DECLARED: &[(&str, Row)] = &[
    // Dota steps to the next stance without Brewed Up (verified live, 7.42a).
    ("brewmaster_drunken_brawler", Row::Class(CastClass::Stance)),
    // Hoof Stomp starts its cooldown at windup and pays its mana when the stomp lands (Dota 7.42a build 6997).
    ("centaur_hoof_stomp", Row::Pays(At::Never)),
    // Work Horse starts its cooldown when the cart buff expires (Dota 7.42a build 6997).
    ("centaur_work_horse", Row::Cooldown(At::Never)),
    // Its `AbilityCooldown` is the rush's: switching the rush off or on leaves it ready.
    ("phantom_lancer_phantom_edge", Row::Cooldown(At::Never)),
    // Dota spawns Undying with Ceaseless Dirge on its cooldown.
    ("undying_ceaseless_dirge", Row::CooldownAtSpawn),
    // Attack modifiers whose cast still swings on its own instead of riding the caster's next
    // swing: four heroes' hooks, each going with its hero's lane, and a neutral's spell, which its
    // camp's mechanics cast.
    ("undying_bite", Row::Class(CastClass::Spell)),
    ("kunkka_tidebringer", Row::Class(CastClass::Spell)),
    ("tusk_walrus_punch", Row::Class(CastClass::Spell)),
    ("kez_kazurai_katana", Row::Class(CastClass::Spell)),
    ("spawnlord_master_freeze", Row::Class(CastClass::Spell)),
];

/// The plan of `def`'s cast: its script's behaviour, then its declared rows.
#[must_use]
pub fn cast_plan(def: &AbilityDef) -> CastPlan {
    let script = ability_data(def.key).map_or(def.behavior, |data| data.behavior);
    let class = if def.toggle() {
        CastClass::Toggle
    } else if script.has(Behavior::ATTACK) {
        CastClass::AttackModifier
    } else {
        CastClass::Spell
    };
    let mut plan = plan_of(class);
    for &(_, row) in DECLARED.iter().filter(|&&(key, _)| key == def.key) {
        match row {
            Row::Class(class) => {
                plan = CastPlan {
                    cooldown_at_spawn: plan.cooldown_at_spawn,
                    ..plan_of(class)
                };
            }
            Row::Pays(at) => plan.pays = at,
            Row::Cooldown(at) => plan.cooldown = at,
            Row::CooldownAtSpawn => plan.cooldown_at_spawn = true,
        }
    }
    plan
}

const fn plan_of(class: CastClass) -> CastPlan {
    let (edge, reach) = match class {
        CastClass::AttackModifier => (At::AttackRelease, HullRule::BothHulls),
        CastClass::Spell | CastClass::Toggle | CastClass::Stance => {
            (At::CastPoint, HullRule::TargetHull)
        }
    };
    CastPlan {
        class,
        pays: edge,
        cooldown: edge,
        reach,
        cooldown_at_spawn: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ABILITIES;

    /// The hand `attack_windup` flag says no more than the plan: the lanes drop it.
    #[test]
    fn attack_windup_flags_agree_with_the_plan() {
        let disagree: Vec<&str> = ABILITIES
            .iter()
            .filter(|def| !def.retired)
            .filter(|def| def.attack_windup != (cast_plan(def).class == CastClass::AttackModifier))
            .map(|def| def.key)
            .collect();
        assert!(disagree.is_empty(), "{disagree:?}");
    }

    #[test]
    fn every_declared_row_names_a_live_ability() {
        for &(key, row) in DECLARED {
            assert!(
                ABILITIES.iter().any(|def| def.key == key && !def.retired),
                "{key} {row:?}"
            );
        }
    }
}
