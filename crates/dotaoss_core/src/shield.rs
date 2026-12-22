//! Spell shields: what a hostile spell meets on its target.
//!
//! A spell meets each of the target's shields once, at the moment its data names: when it is
//! cast or when it lands ([`BlockTiming`]). An Echo Shell (Lotus Orb) or an active Counterspell
//! sends a copy back at the caster, and the copy lands before the original does; a spell block
//! (Linken's Sphere and its kin) absorbs the original. A copy that was sent back is never sent
//! back again.

use dotaoss_proto::AbilityId;

use crate::{AbilityDef, BlockTiming, ReflectPolicy};

/// How many reflections deep a copy may be: Dota never reflects a reflected spell.
pub const MAX_REFLECTION_DEPTH: u8 = 1;

/// When and how one ability meets spell shields: its row of Dota's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldPolicy {
    /// When a spell block absorbs it.
    pub block: BlockTiming,
    /// When an Echo Shell answers it.
    pub echo: BlockTiming,
    /// An Echo Shell answers the spell only if no block stopped it. It answers any other spell
    /// whether or not the wearer also blocks it.
    pub echo_needs_arrival: bool,
    pub reflect: ReflectPolicy,
}

impl ShieldPolicy {
    #[must_use]
    pub const fn of(def: &AbilityDef) -> Self {
        let travels = takes_its_caster_to_the_target(def.id);
        Self {
            block: if travels {
                BlockTiming::Cast
            } else {
                def.block
            },
            echo: def.block,
            echo_needs_arrival: travels,
            reflect: def.reflect,
        }
    }

    /// Whether a spell block stops the spell where it lands.
    #[must_use]
    pub const fn blocked_on_landing(self) -> bool {
        matches!(self.block, BlockTiming::Impact)
    }

    /// What an Echo Shell does with the spell as it is cast.
    #[must_use]
    pub const fn reflect_on_cast(self) -> ReflectPolicy {
        match self.echo {
            BlockTiming::Cast => self.reflect,
            BlockTiming::Never | BlockTiming::Impact => ReflectPolicy::Ignore,
        }
    }
}

/// Dota 7.42a: a spell that takes its caster to the target is blocked before the caster sets
/// off, and a Lotus Orb sends back only the one that arrives. So a Counterspell, which would do
/// both, stops these and answers none of them; raised while the caster is on his way, it stops
/// nothing and answers, as a Lotus Orb does.
pub(crate) const fn takes_its_caster_to_the_target(ability: AbilityId) -> bool {
    matches!(
        ability,
        AbilityId::PHANTOM_STRIKE
            | AbilityId::LIFE_BREAK
            | AbilityId::SNOWBALL
            | AbilityId::DEATH_SEEKER
    )
}

/// The part one unit plays in a cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastRole {
    /// The caster's own cast, at the target it chose.
    Primary,
    /// The copy a reflecting shield sends back: its wearer casts it at the original caster.
    Reflected,
    /// The copy Grimstroke's Soulbind duplicates onto the bound partner.
    Soulbound,
}

impl CastRole {
    /// How many reflections deep a cast in this role is.
    #[must_use]
    pub const fn depth(self) -> u8 {
        match self {
            Self::Primary | Self::Soulbound => 0,
            Self::Reflected => 1,
        }
    }
}

/// What one hostile spell finds on its target, as the world reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldFacts {
    /// The target stands on another side than the spell.
    pub hostile: bool,
    /// The target wears an Echo Shell or an active Counterspell.
    pub reflecting_shield: bool,
    pub caster_alive: bool,
    pub target_alive: bool,
    /// How many reflections deep the spell already is.
    pub depth: u8,
}

/// What the target's reflecting shield does to one spell. A spell block is consumed apart, by
/// the world, since taking it spends the block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShieldVerdict {
    /// A copy goes back at the caster, before the original lands.
    pub reflects: bool,
    /// The reflecting shield absorbs the spell without sending it back.
    pub absorbs: bool,
}

/// What a reflecting shield does to a spell of `policy`.
#[must_use]
pub fn resolve_shields(policy: ReflectPolicy, facts: ShieldFacts) -> ShieldVerdict {
    debug_assert!(
        facts.depth <= MAX_REFLECTION_DEPTH,
        "a cast {} reflections deep",
        facts.depth
    );
    if !facts.hostile || !facts.reflecting_shield {
        return ShieldVerdict::default();
    }
    match policy {
        ReflectPolicy::Reflect | ReflectPolicy::ReflectLanded => ShieldVerdict {
            reflects: facts.depth < MAX_REFLECTION_DEPTH
                && facts.caster_alive
                && facts.target_alive,
            absorbs: false,
        },
        ReflectPolicy::BlockOnly => ShieldVerdict {
            reflects: false,
            absorbs: true,
        },
        ReflectPolicy::Ignore => ShieldVerdict::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(id: AbilityId) -> ShieldPolicy {
        ShieldPolicy::of(crate::ability_def(id).expect("ability"))
    }

    #[test]
    fn a_leap_at_the_target_is_blocked_on_cast_and_reflected_on_landing() {
        for leap in [AbilityId::LIFE_BREAK, AbilityId::SNOWBALL] {
            let policy = policy(leap);
            assert_eq!(policy.block, BlockTiming::Cast, "{leap:?}");
            assert!(!policy.blocked_on_landing(), "{leap:?}");
            assert_eq!(policy.echo, BlockTiming::Impact, "{leap:?}");
            assert_eq!(policy.reflect, ReflectPolicy::ReflectLanded, "{leap:?}");
            assert_eq!(policy.reflect_on_cast(), ReflectPolicy::Ignore, "{leap:?}");
        }
    }

    #[test]
    fn a_blink_to_the_target_is_reflected_on_cast_unless_it_is_blocked() {
        let policy = policy(AbilityId::PHANTOM_STRIKE);
        assert_eq!(policy.block, BlockTiming::Cast);
        assert_eq!(policy.reflect_on_cast(), ReflectPolicy::Reflect);
        assert!(policy.echo_needs_arrival);
    }

    #[test]
    fn every_other_spell_meets_both_shields_at_the_moment_its_data_names() {
        for def in crate::ABILITIES.iter().filter(|def| !def.retired) {
            let policy = ShieldPolicy::of(def);
            assert_eq!(policy.echo, def.block, "{}", def.key);
            if !takes_its_caster_to_the_target(def.id) {
                assert_eq!(policy.block, def.block, "{}", def.key);
                assert!(!policy.echo_needs_arrival, "{}", def.key);
                assert_ne!(policy.reflect, ReflectPolicy::ReflectLanded, "{}", def.key);
            }
        }
    }

    #[test]
    fn a_projectile_is_not_reflected_on_cast_and_an_instant_spell_is() {
        assert_eq!(
            policy(AbilityId::STORM_BOLT).reflect_on_cast(),
            ReflectPolicy::Ignore
        );
        assert_eq!(
            policy(AbilityId::DOOM).reflect_on_cast(),
            ReflectPolicy::Reflect
        );
    }

    #[test]
    fn a_reflecting_shield_answers_a_hostile_spell_once_and_never_a_copy() {
        let facts = ShieldFacts {
            hostile: true,
            reflecting_shield: true,
            caster_alive: true,
            target_alive: true,
            depth: CastRole::Primary.depth(),
        };
        let sent_back = resolve_shields(ReflectPolicy::Reflect, facts);
        assert!(sent_back.reflects);
        assert!(!sent_back.absorbs);
        let copy = ShieldFacts {
            depth: CastRole::Reflected.depth(),
            ..facts
        };
        assert_eq!(
            resolve_shields(ReflectPolicy::Reflect, copy),
            ShieldVerdict::default()
        );
        let allied = ShieldFacts {
            hostile: false,
            ..facts
        };
        assert_eq!(
            resolve_shields(ReflectPolicy::Reflect, allied),
            ShieldVerdict::default()
        );
    }

    #[test]
    fn a_block_only_spell_is_absorbed_and_an_ignoring_one_passes_the_echo_shell() {
        let facts = ShieldFacts {
            hostile: true,
            reflecting_shield: true,
            caster_alive: true,
            target_alive: true,
            depth: 0,
        };
        let absorbed = resolve_shields(ReflectPolicy::BlockOnly, facts);
        assert!(absorbed.absorbs);
        assert!(!absorbed.reflects);
        assert_eq!(
            resolve_shields(ReflectPolicy::Ignore, facts),
            ShieldVerdict::default()
        );
    }
}
