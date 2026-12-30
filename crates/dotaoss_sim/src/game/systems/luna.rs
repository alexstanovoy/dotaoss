//! Luna (`npc_dota_hero_luna`) abilities: Lucent Beam, Lunar Orbit, Moon Glaives,
//! Lunar Blessing (innate), and Eclipse.

use dotaoss_core::ItemPotency;
use dotaoss_proto::{AbilityId, Angle, Fixed, Inflictor, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_MOON_GLAIVES: usize = 64;
pub const MOON_GLAIVE: Inflictor = Inflictor::Ability(AbilityId::MOON_GLAIVE);

#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct MoonGlaiveChain {
    pub missile: Entity,
    pub attacker: Entity,
    pub team: Team,
    pub at: Vec2,
    pub struck: Vec<Entity>,
    pub leaps_left: u8,
    pub damage: Fixed,
    pub keep_pct: i32,
    pub radius: Fixed,
    pub speed: i32,
    pub item_potency: ItemPotency,
    pub keep_potency_pct: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x9a)]
pub struct MoonGlaiveState {
    pub chains: Vec<MoonGlaiveChain>,
}

/// A glaive of a Lunar Orbit that has a foe in its reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct GlaiveTouch {
    pub glaive: u8,
    pub foe: Entity,
}

/// The glaives that turn around a Luna.
#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct LunarOrbit {
    pub luna: Entity,
    pub level: u8,
    /// Where the first glaive is; the rest are spread evenly behind it.
    pub heading: Angle,
    pub radius: Fixed,
    pub touches: Vec<GlaiveTouch>,
}

/// How many beams of an Eclipse a foe has taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct BeamCount {
    pub foe: Entity,
    pub beams: u32,
}

/// One cast of Eclipse. Each calls its own beams down, whatever another does.
#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct Eclipse {
    pub luna: Entity,
    /// Who wears the effect: the beams end with it.
    pub host: Entity,
    /// Where the beams fall, unless they follow the host.
    pub spot: Option<Vec2>,
    pub level: u8,
    pub interval: u32,
    pub wait: u32,
    pub beams: u32,
    pub called: u32,
    pub struck: Vec<BeamCount>,
}

/// The casts of Luna's that go on. Emits zero bytes to `StateHash` when there are none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xd1)]
pub struct LunaState {
    pub orbits: Vec<LunarOrbit>,
    pub eclipses: Vec<Eclipse>,
}

impl LunaState {
    pub fn forget(&mut self, entity: Entity) {
        self.orbits.retain(|orbit| orbit.luna != entity);
        self.eclipses
            .retain(|eclipse| eclipse.luna != entity && eclipse.host != entity);
    }
}

pub fn diminished_potency(potency: ItemPotency, keep_pct: i32) -> ItemPotency {
    ItemPotency::from_bp(potency.scale(keep_pct * 100).clamp(0, i32::from(u16::MAX)) as u16)
}

impl World {
    pub fn drop_moon_glaive_missile(&mut self, missile: Entity) {
        if let Some(at) = self.pos(missile) {
            self.tell_flight_end(missile, at, None, dotaoss_proto::FlightEnd::Expired);
        }
        self.tracking.remove(missile);
        self.discard(missile);
    }

    pub fn tick_moon_glaives(&mut self) {
        if self.moon_glaives.is_idle() {
            return;
        }
        self.moon_glaives
            .chains
            .retain(|chain| self.tracking.contains(chain.missile));
    }

    /// Hero reset retires the same projectile chains as every other cast.
    pub fn reset_moon_glaives(&mut self, source: Entity) {
        let mut removed = Vec::new();
        self.moon_glaives.chains.retain(|chain| {
            let keep = chain.attacker != source;
            if !keep {
                removed.push(chain.missile);
            }
            keep
        });
        for missile in removed {
            self.drop_moon_glaive_missile(missile);
        }
    }

    pub fn has_eclipse_night(&self) -> bool {
        self.owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.ability == AbilityId::ECLIPSE && zone.remaining_ticks > 0)
    }
}
