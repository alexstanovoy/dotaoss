use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// A homing spell projectile flying towards a target unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TrackingProjectile {
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub speed: i32,
    pub disjointable: bool,
    pub payload: TrackingPayload,
}

/// The published body of a projectile whose path is advanced by its spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct LinearFlight {
    pub owner: Entity,
    pub ability: dotaoss_proto::AbilityId,
}

/// Summon values fixed when the original Spirit Lance leaves the caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiritLanceSummon {
    pub level: u8,
    pub duration: u32,
    pub dealt_bp: i32,
    pub taken_bp: i32,
}

/// Ability-specific payload carried by a [`TrackingProjectile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = ScreamBolt, high = SpellHit)]
pub enum TrackingPayload {
    #[state_hash(tag = 0)]
    StormBolt {
        damage: i32,
        stun_ticks: u32,
        aoe: i32,
        damage_amp_bp: i32,
        scepter: bool,
        carrying_sven: bool,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 1)]
    QopDagger {
        initial_damage: i32,
        dot_damage: i32,
        slow_pct: u8,
        duration_ticks: u32,
        interval_ticks: u16,
        damage_amp_bp: i32,
        primary: bool,
        scepter_scream: bool,
        source_team: Team,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 2)]
    ScreamBolt {
        damage: i32,
        damage_amp_bp: i32,
        reflect_to_self: bool,
    },
    #[state_hash(tag = 3)]
    ParalyzingCask {
        bounces_left: u8,
        bounce_index: u8,
        base_damage: i32,
        bounce_bonus_damage: i32,
        stun_ticks: u16,
        bounce_range: i32,
        bounce_delay_ticks: u8,
        damage_amp_bp: i32,
        source_team: Team,
        primary: bool,
        level: u8,
        reflected: bool,
    },
    #[state_hash(tag = 4)]
    MaledictSpread { damage: i32, damage_amp_bp: i32 },
    #[state_hash(tag = 5)]
    DeathWardShot {
        damage: i32,
        scepter_lifesteal_pct: u8,
        bounce_radius: i32,
        hit_count: u8,
        hit: [Entity; 8],
    },
    #[state_hash(tag = 6)]
    ItemEffect {
        item: dotaoss_proto::ItemId,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    #[state_hash(tag = 7)]
    EchoSlam { damage: i32, damage_amp_bp: i32 },
    #[state_hash(tag = 8)]
    DeathPulse {
        damage: i32,
        heal: i32,
        damage_amp_bp: i32,
        ally: bool,
    },
    #[state_hash(tag = 10)]
    Assassinate {
        bonus_damage: i32,
        attack_damage: i32,
        stun_ticks: u32,
        damage_amp_bp: i32,
        physical_amp_bp: i32,
        source_team: Team,
    },
    #[state_hash(tag = 11)]
    ConcussiveGrenade {
        damage: i32,
        radius: i32,
        kb_dist: i32,
        damage_amp_bp: i32,
        source_team: Team,
    },
    #[state_hash(tag = 12)]
    Gush(crate::game::GushPayload),
    #[state_hash(tag = 13)]
    DeadInTheWater { duration_ticks: u32 },
    #[state_hash(tag = 14)]
    ViperStrike {
        dps: i32,
        move_slow_pct: u8,
        attack_slow: u16,
        duration_ticks: u32,
        damage_amp_bp: i32,
        source_team: Team,
    },
    #[state_hash(tag = 15)]
    RocketBarrage {
        damage: i32,
        damage_amp_bp: i32,
        shard_missile: bool,
    },
    #[state_hash(tag = 0x6a)]
    SplinterBlast {
        level: u8,
        source_team: Team,
        blockable: bool,
        reflected: bool,
    },
    #[state_hash(tag = 0x49)]
    Spiderlings(crate::game::SpiderlingPayload),
    #[state_hash(tag = 0x57)]
    WarpFlare(crate::game::WarpFlare),
    #[state_hash(tag = 17)]
    FortunesEnd(FortunesEndImpact),
    #[state_hash(tag = 16)]
    SpellHit {
        ability: dotaoss_proto::AbilityId,
        damage: i32,
        damage_kind: dotaoss_proto::DamageKind,
        damage_amp_bp: i32,
        stun_ticks: u16,
        modifier: Option<dotaoss_core::DeltaModifier>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
        reflected: bool,
        source_team: Team,
        #[state_hash(ext = 0x45)]
        lance_summon: Option<SpiritLanceSummon>,
    },
    #[state_hash(tag = 27)]
    Neutral {
        ability: dotaoss_proto::AbilityId,
        level: u8,
        reflected: bool,
        damage_amp_bp: i32,
    },
    #[state_hash(tag = 28)]
    GrapplingClaw { level: u8, reflected: bool },
    #[state_hash(tag = 29)]
    Point { spell: PointSpell, launched_at: u32 },
    #[state_hash(tag = 30)]
    Cookie {
        level: u8,
        team: Team,
        amp: i32,
        shard: bool,
    },
    #[state_hash(tag = 31)]
    Shuriken(crate::game::ShurikenFlight),
}

/// Impact data for a projectile whose destination is a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum PointSpell {
    #[state_hash(tag = 0)]
    Flamebreak { level: u8, damage_amp_bp: i32 },
    #[state_hash(tag = 1)]
    Silence { radius: i32, duration: u32 },
}

impl TrackingPayload {
    pub(crate) const fn targets_unit(&self) -> bool {
        !matches!(self, Self::ConcussiveGrenade { .. } | Self::Point { .. })
    }

    pub(crate) const fn flight_capacity(&self) -> Option<(usize, u32)> {
        match *self {
            Self::Point {
                spell: PointSpell::Flamebreak { .. },
                launched_at,
            } => Some((32, launched_at)),
            Self::Point {
                spell: PointSpell::Silence { .. },
                launched_at,
            } => Some((crate::game::MAX_SILENCE_ORBS, launched_at)),
            Self::Shuriken(flight) => Some((crate::game::MAX_SHURIKENS, flight.launched_at)),
            _ => None,
        }
    }

    /// The missile's position and heading would disclose a target in fog.
    pub(crate) const fn hides_fogged_target(&self) -> bool {
        matches!(
            self,
            Self::Neutral { .. }
                | Self::GrapplingClaw { .. }
                | Self::ItemEffect {
                    item: dotaoss_proto::ItemId::HARPOON,
                    ..
                }
                | Self::ScreamBolt { .. }
                | Self::DeathPulse { .. }
                | Self::EchoSlam { .. }
                | Self::RocketBarrage { .. }
                | Self::ParalyzingCask { primary: false, .. }
                | Self::MaledictSpread { .. }
                | Self::DeathWardShot { .. }
                | Self::SplinterBlast {
                    blockable: false,
                    ..
                }
                | Self::SpellHit {
                    blockable: false,
                    ..
                }
                | Self::SpellHit {
                    ability: dotaoss_proto::AbilityId::ENSNARE,
                    ..
                }
                | Self::ItemEffect {
                    blockable: false,
                    ..
                }
                | Self::ConcussiveGrenade { .. }
                | Self::Cookie { .. }
                | Self::Shuriken(_)
        )
    }

    /// Returns the wire [`dotaoss_proto::Inflictor`] for this tracking projectile.
    ///
    /// Exhaustive match (no wildcard) so every current and future tracking
    /// projectile variant is guaranteed to be projected into `WorldView::projectiles`.
    pub const fn inflictor(&self) -> dotaoss_proto::Inflictor {
        use dotaoss_proto::{AbilityId, Inflictor};
        match *self {
            Self::Neutral { ability, .. } => Inflictor::Ability(ability),
            Self::GrapplingClaw { .. } => Inflictor::Ability(AbilityId::GRAPPLING_CLAW),
            Self::StormBolt { .. } => Inflictor::Ability(AbilityId::STORM_BOLT),
            Self::QopDagger { .. } => Inflictor::Ability(AbilityId::SHADOW_STRIKE),
            Self::ScreamBolt { .. } => Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            Self::ParalyzingCask { .. } => Inflictor::Ability(AbilityId::PARALYZING_CASK),
            Self::MaledictSpread { .. } => Inflictor::Ability(AbilityId::MALEDICT),
            Self::DeathWardShot { .. } => Inflictor::Ability(AbilityId::DEATH_WARD),
            Self::ItemEffect { item, .. } => Inflictor::Item(item),
            Self::EchoSlam { .. } => Inflictor::Ability(AbilityId::ECHO_SLAM),
            Self::DeathPulse { .. } => Inflictor::Ability(AbilityId::DEATH_PULSE),
            Self::Assassinate { .. } => Inflictor::Ability(AbilityId::ASSASSINATE),
            Self::ConcussiveGrenade { .. } => Inflictor::Ability(AbilityId::CONCUSSIVE_GRENADE),
            Self::Gush(_) => Inflictor::Ability(AbilityId::GUSH),
            Self::DeadInTheWater { .. } => Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER),
            Self::ViperStrike { .. } => Inflictor::Ability(AbilityId::VIPER_STRIKE),
            Self::RocketBarrage { .. } => Inflictor::Ability(AbilityId::ROCKET_BARRAGE),
            Self::SplinterBlast { .. } => Inflictor::Ability(AbilityId::SPLINTER_BLAST),
            Self::Spiderlings(_) => Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS),
            Self::WarpFlare(_) => Inflictor::Ability(AbilityId::WARP_GRENADE),
            Self::FortunesEnd(_) => Inflictor::Ability(AbilityId::FORTUNES_END),
            Self::SpellHit { ability, .. } => Inflictor::Ability(ability),
            Self::Cookie { .. } => Inflictor::Ability(AbilityId::FIRESNAP_COOKIE),
            Self::Shuriken(_) => Inflictor::Ability(AbilityId::SHURIKEN_TOSS),
            Self::Point { spell, .. } => Inflictor::Ability(match spell {
                PointSpell::Flamebreak { .. } => AbilityId::FLAMEBREAK,
                PointSpell::Silence { .. } => AbilityId::SILENCE,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FortunesEndImpact {
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub root_ticks: u32,
    pub radius: i32,
    pub purge_constantly: bool,
    pub reflected: bool,
    pub source_team: Team,
}
