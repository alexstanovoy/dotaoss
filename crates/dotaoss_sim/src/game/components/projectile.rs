use dotaoss_proto::{DamageKind, Inflictor, ItemId, ProjectileModel};

use crate::engine::{Specimen, StateHash};
use crate::game::{AttackShare, Entity, HitEffect, VendettaStrike};

/// A missile on its way to somebody.
///
/// It carries a [`Transform`] for where it is and a team of its own; whoever
/// threw it may be gone by the time it lands.
///
/// [`Transform`]: crate::game::Transform
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Projectile {
    /// World units per second.
    pub speed: dotaoss_proto::Fixed,
    /// Who threw it. The handle may outlive the body.
    pub source: Option<Entity>,
    /// The ability or item it carries. Absent for an attack's missile.
    pub inflictor: Option<Inflictor>,
    /// How an attack's missile looks, taken from its thrower when thrown:
    /// told with the missile, whoever sees the thrower. Absent for a spell's.
    pub model: Option<ProjectileModel>,
    pub target: Entity,
    pub damage: dotaoss_core::Damage,
    pub kind: DamageKind,
    /// What `damage` is dealt at.
    pub share: AttackShare,
    /// Effective elevation tier under its source when it was released
    /// (terrain tier plus any release-time high-ground bonus).
    pub launch_tier: u8,
    /// Whether higher ground at impact may evade it.
    pub can_miss_uphill: bool,
    /// Whether it goes through evasion and an uphill miss.
    pub pierces: bool,
    /// The magical damage each pierce that landed adds, and the item that
    /// pierced. Empty for none.
    pub pierced: Vec<(i32, ItemId)>,
    /// What pierced is dealt at.
    pub pierce_share: AttackShare,
    /// What its blow does besides its damage.
    pub effect: HitEffect,
    /// Who threw it, for health counted in hits: set on an attack's missile,
    /// absent for a spell's.
    pub striker: Option<dotaoss_core::Striker>,
    /// The items whose passive its blow lays on the struck: an attack's.
    pub laid: crate::game::Laid,
    pub proc: Option<crate::game::AttackProc>,
    /// What the attack's item procs let loose once it lands: an attack's.
    pub riders: crate::game::Riders,
    /// What its blow is: a critical strike's where the attack struck critically.
    pub category: crate::game::Category,
    /// Suppresses attack lifesteal on impact (e.g. Flak Cannon secondary projectiles).
    #[state_hash(ext = 0xBA)]
    pub no_lifesteal: bool,
    /// True only when Chaos Knight's Chaos Strike was the winning critical strike on this shot.
    #[state_hash(ext = 0xBD)]
    pub chaos_strike: bool,
    #[state_hash(ext = 0x89)]
    pub vendetta: Option<VendettaStrike>,
    #[state_hash(ext = 0x91)]
    pub tidebringer: Option<crate::game::TidebringerStrike>,
    /// True on the release tick so a newly launched attack missile rests at its hand origin
    /// for its first snapshot before advancing toward the target hull on the following tick.
    #[state_hash(ext = 0xCE)]
    pub launch_wait: bool,
    /// Winning item physical crit carried to impact for `EventKind::ItemProc`.
    #[state_hash(skip = "client item-proc event provenance")]
    pub crit_item: Option<ItemId>,
}
