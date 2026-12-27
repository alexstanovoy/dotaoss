//! When a cast settles: what kind of cast it is to the rules that watch casts, at which edge of
//! its action it pays its mana and starts its cooldown, how far it reaches a unit, and whether it
//! starts out on cooldown. Read from the ability's script (its `AbilityBehavior`) plus the few
//! rows the script does not say and Dota's code decides.
//!
//! The edges are those of the action a cast already has: its cast point, or the release of the
//! swing an attack modifier rides. A plan names one of them and the world settles the cast there,
//! once.

use dotaoss_proto::{Fixed, Vec2};

use crate::{AbilityDef, Behavior, ability_data};

/// Where a cast begins and up to where it finishes, measured from the caster's centre to the
/// target's centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastReach {
    pub begins: Fixed,
    pub finishes: Fixed,
}

/// How far a cast reaches before bonus cast range and target hull are added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Reaches anywhere on the map.
    Global,
    /// Finite range in world units with cast-range bonus flag and motion buffer.
    Units {
        base: i32,
        takes_bonus: bool,
        buffer: i32,
    },
}

/// Shared cast-reach formula for world admission, view projection, converter, and bots.
///
/// Returns `None` for [`Reach::Global`].
#[must_use]
pub fn cast_reach(row: Reach, bonus: i32, target_hull: Fixed) -> Option<CastReach> {
    let Reach::Units {
        base,
        takes_bonus,
        buffer,
    } = row
    else {
        return None;
    };
    let effective = if takes_bonus {
        base.saturating_add(bonus)
    } else {
        base
    };
    let begins = Fixed::from_int(effective) + target_hull;
    Some(CastReach {
        begins,
        finishes: begins + Fixed::from_int(buffer),
    })
}

/// Shared cast-reach formula for world admission, view projection, converter, and bots,
/// adding [`runner_lead`] when a target is running away at `fleeing_speed` units/s.
///
/// Returns `None` for [`Reach::Global`].
#[must_use]
pub fn cast_reach_with_lead(
    row: Reach,
    bonus: i32,
    target_hull: Fixed,
    fleeing_speed: i32,
) -> Option<CastReach> {
    let lead = Fixed::from_int(runner_lead(fleeing_speed));
    cast_reach(row, bonus, target_hull).map(|reach| CastReach {
        begins: reach.begins + lead,
        finishes: reach.finishes + lead,
    })
}

/// Extra reach granted against a target running away, in whole world units.
/// Zero at or below 133 units/s; otherwise `(3/4 * speed - 100)` clamped to `24..=150`.
#[must_use]
pub const fn runner_lead(speed: i32) -> i32 {
    use dotaoss_data::measured::{
        RUNNER_LEAD_CAP, RUNNER_LEAD_DEN, RUNNER_LEAD_FLOOR, RUNNER_LEAD_MIN_SPEED,
        RUNNER_LEAD_NUM, RUNNER_LEAD_OFFSET, RUNNER_LEAD_ZERO,
    };
    if speed <= RUNNER_LEAD_MIN_SPEED {
        return RUNNER_LEAD_ZERO;
    }
    let lead = speed * RUNNER_LEAD_NUM / RUNNER_LEAD_DEN - RUNNER_LEAD_OFFSET;
    if lead < RUNNER_LEAD_FLOOR {
        RUNNER_LEAD_FLOOR
    } else if lead > RUNNER_LEAD_CAP {
        RUNNER_LEAD_CAP
    } else {
        lead
    }
}

/// Whether `step` moves away from the caster along the `from_caster` displacement vector,
/// evaluated in exact widened `i64` fixed-point raw coordinates.
#[must_use]
pub fn away(step: Vec2, from_caster: Vec2) -> bool {
    i64::from(step.x.raw) * i64::from(from_caster.x.raw)
        + i64::from(step.y.raw) * i64::from(from_caster.y.raw)
        > 0
}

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
    // swing: two heroes' hooks, each going with its hero's lane, and a neutral's spell, which its
    // camp's mechanics cast.
    ("undying_bite", Row::Class(CastClass::Spell)),
    ("kunkka_tidebringer", Row::Class(CastClass::Spell)),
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

    #[test]
    fn cast_reach_handles_global_bonus_and_motion_buffer() {
        let hull = Fixed::from_int(24);
        assert!(cast_reach(Reach::Global, 225, hull).is_none());

        let with_bonus = cast_reach(
            Reach::Units {
                base: 525,
                takes_bonus: true,
                buffer: 250,
            },
            225,
            hull,
        )
        .expect("finite cast reach");
        assert_eq!(with_bonus.begins, Fixed::from_int(774));
        assert_eq!(with_bonus.finishes, Fixed::from_int(1024));

        let fixed_range = cast_reach(
            Reach::Units {
                base: 600,
                takes_bonus: false,
                buffer: 250,
            },
            225,
            hull,
        )
        .expect("fixed cast reach");
        assert_eq!(fixed_range.begins, Fixed::from_int(624));
        assert_eq!(fixed_range.finishes, Fixed::from_int(874));
    }

    #[test]
    fn runner_lead_and_away_match_measured_chase_reach_law() {
        assert_eq!(runner_lead(0), 0);
        assert_eq!(runner_lead(100), 0);
        assert_eq!(runner_lead(133), 0);
        assert_eq!(runner_lead(134), 24);
        assert_eq!(runner_lead(165), 24);
        assert_eq!(runner_lead(200), 50);
        assert_eq!(runner_lead(300), 125);
        assert_eq!(runner_lead(334), 150);
        assert_eq!(runner_lead(550), 150);

        assert!(away(Vec2::from_ints(10, 0), Vec2::from_ints(100, 0)));
        assert!(!away(Vec2::from_ints(-10, 0), Vec2::from_ints(100, 0)));
        assert!(!away(Vec2::from_ints(0, 10), Vec2::from_ints(100, 0)));
        assert!(!away(Vec2::ZERO, Vec2::from_ints(100, 0)));
    }
}
