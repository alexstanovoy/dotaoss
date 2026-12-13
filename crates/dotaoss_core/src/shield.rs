//! Spell shields: what a hostile spell meets on its target.
//!
//! A spell meets the target's shields once, at the moment its data names: when it is cast or
//! when its projectile lands ([`BlockTiming`]). An Echo Shell (Lotus Orb) or an active
//! Counterspell sends a copy back at the caster, and the copy lands before the original does;
//! a spell block (Linken's Sphere and its kin) absorbs the original. A copy that was sent back
//! is never sent back again.

use crate::{AbilityDef, BlockTiming, ReflectPolicy};

/// How many reflections deep a copy may be: Dota never reflects a reflected spell.
pub const MAX_REFLECTION_DEPTH: u8 = 1;

/// When and how one ability meets spell shields: its row of Dota's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldPolicy {
    pub timing: BlockTiming,
    pub reflect: ReflectPolicy,
}

impl ShieldPolicy {
    #[must_use]
    pub const fn of(def: &AbilityDef) -> Self {
        Self {
            timing: def.block,
            reflect: def.reflect,
        }
    }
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
        ReflectPolicy::Reflect => ShieldVerdict {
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
