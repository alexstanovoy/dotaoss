use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, Angle, DamageKind, Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

pub const MAX_GROUND_WAVES: usize = 512;

/// Maximum units one ground wave can record as struck (bounded safety cap).
pub const MAX_WAVE_STRUCK: usize = 128;

/// Collision geometry for a [`GroundWave`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Line, high = ExpandingCone)]
pub enum WaveShape {
    /// Constant half-width line along `(dir_x_milli, dir_y_milli)` from `0..=traveled`.
    #[state_hash(tag = 0)]
    Line { half_width: i32 },
    /// Line with angular spread: `half_width + fwd * tan_milli / 1000`.
    #[state_hash(tag = 1)]
    AngularCone { half_width: i32, tan_milli: i32 },
    /// Swept circle interpolating `start_radius -> end_radius` over `0..=max_distance`.
    #[state_hash(tag = 2)]
    ExpandingCone { start_radius: i32, end_radius: i32 },
    /// Expanding radial ring centered at `origin` with current radius `traveled`.
    #[state_hash(tag = 3)]
    ExpandingRing,
    #[state_hash(tag = 4)]
    TravelOnly,
    #[state_hash(tag = 5)]
    Swept { radius: Fixed },
}

/// Ability-specific payload carried by a [`GroundWave`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = EarthSpike, high = SonicWave)]
pub enum WavePayload {
    #[state_hash(tag = 0)]
    EarthSpike {
        damage: i32,
        damage_amp_bp: i32,
        stun_ticks: u32,
    },
    #[state_hash(tag = 1)]
    SonicWave {
        total_damage: i32,
        damage_amp_bp: i32,
        knockback_distance: i32,
        knockback_ticks: u16,
        tick_rate_ticks: u16,
    },
    #[state_hash(tag = 2)]
    SluggerBody { damage: i32, damage_amp_bp: i32 },
    #[state_hash(tag = 4)]
    GushWave { gush: crate::game::GushPayload },
    #[state_hash(tag = 3)]
    Ravage {
        damage: i32,
        damage_amp_bp: i32,
        stun_ticks: u32,
    },
    #[state_hash(tag = 5)]
    CryptSwarm {
        damage: i32,
        damage_amp_bp: i32,
        slow_pct: u8,
        slow_ticks: u16,
    },
    #[state_hash(tag = 6)]
    Spell(WaveSpell),
    #[state_hash(tag = 7)]
    Orb(OrbFlight),
    #[state_hash(tag = 8)]
    Travel(AbilityId),
    #[state_hash(tag = 9)]
    Gust(crate::game::GustImpact),
    #[state_hash(tag = 10)]
    Hookshot {
        stun_radius: i32,
        stun_ticks: u32,
        damage: i32,
        damage_amp_bp: i32,
    },
}

impl WavePayload {
    pub(crate) fn ability(self) -> AbilityId {
        match self {
            Self::EarthSpike { .. } => AbilityId::EARTH_SPIKE,
            Self::SonicWave { .. } => AbilityId::SONIC_WAVE,
            Self::SluggerBody { .. } => AbilityId::SLUGGER,
            Self::GushWave { .. } => AbilityId::GUSH,
            Self::Ravage { .. } => AbilityId::RAVAGE,
            Self::CryptSwarm { .. } => AbilityId::CRYPT_SWARM,
            Self::Spell(spell) => spell.ability,
            Self::Orb(_) => AbilityId::ILLUSORY_ORB,
            Self::Travel(ability) => ability,
            Self::Gust(_) => AbilityId::GUST,
            Self::Hookshot { .. } => AbilityId::HOOKSHOT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WaveSpell {
    pub ability: AbilityId,
    pub damage: i32,
    pub damage_kind: DamageKind,
    pub damage_amp_bp: i32,
    pub modifier: Option<(ModifierKind, u32)>,
    pub level: u8,
    pub scepter: bool,
}

impl WaveSpell {
    pub(crate) fn magical(ability: AbilityId, damage: i32, damage_amp_bp: i32) -> Self {
        Self {
            ability,
            damage,
            damage_kind: DamageKind::Magical,
            damage_amp_bp,
            modifier: None,
            level: 0,
            scepter: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OrbFlight {
    pub end_heading: Angle,
    pub turn_rate: u16,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub vision_ticks: u32,
    pub pulse_damage_pct: i32,
    pub pulse_interval: u32,
    pub next_pulse: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum WaveArrival {
    #[state_hash(tag = 0)]
    Rocket(crate::game::RocketImpact),
    #[state_hash(tag = 1)]
    DeathSeeker {
        target: Entity,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 2)]
    GrapplingClawTree {
        tree: Option<crate::game::Tree>,
        level: u8,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct CastHitSet(Vec<Entity>);

impl CastHitSet {
    pub(crate) fn insert(&mut self, unit: Entity) -> bool {
        if self.0.len() >= MAX_WAVE_STRUCK || self.0.contains(&unit) {
            return false;
        }
        self.0.push(unit);
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xC3)]
pub struct WaveHitSets(pub Vec<(u32, CastHitSet)>);

/// A directional ground wave or expanding cone travelling along the map.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GroundWave {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: Fixed,
    pub max_distance: i32,
    pub speed: i32,
    pub shape: WaveShape,
    pub pierces_immunity: bool,
    pub struck: Vec<Entity>,
    pub payload: WavePayload,
    pub stop_on_first_hit: bool,
    pub dedup_group: Option<u32>,
    pub vision_radius: i32,
    pub destination: Option<Vec2>,
    pub on_arrive: Option<WaveArrival>,
    pub launch_at: u32,
}

impl GroundWave {
    /// Creates a fresh [`GroundWave`] with `traveled = 0` and empty `struck`.
    pub fn new(
        owner: Entity,
        origin: Vec2,
        dir_milli: (i32, i32),
        max_distance: i32,
        speed: i32,
        shape: WaveShape,
        payload: WavePayload,
    ) -> Self {
        Self {
            owner,
            origin,
            dir_x_milli: dir_milli.0,
            dir_y_milli: dir_milli.1,
            traveled: Fixed::ZERO,
            max_distance,
            speed,
            shape,
            pierces_immunity: false,
            struck: Vec::new(),
            payload,
            stop_on_first_hit: false,
            dedup_group: None,
            vision_radius: 0,
            destination: None,
            on_arrive: None,
            launch_at: 0,
        }
    }
}
