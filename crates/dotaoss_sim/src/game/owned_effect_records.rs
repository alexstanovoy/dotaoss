//! Bounded records for effects that run in their existing kit or world phase.

use dotaoss_core::visibility::project_ground_zones_into;
use dotaoss_proto::{AbilityId, Fixed, GroundZoneView, Team};

use crate::engine::{OwnerBoundedVec, Specimen, StateHash, TeardownPolicy, TeardownReason};
use crate::game::{
    BloodRite, CallDownStrike, DelayedPlasmaField, DepthShroudCloud, Entity, Fnv, GaleZone,
    GroundZone, IceVortexZone, MAX_BLOOD_RITES, MAX_CALL_DOWNS, MAX_DEPTH_SHROUDS,
    MAX_DUAL_BREATH_FIRES, MAX_GALE_ZONES, MAX_GROUND_ZONES, MAX_ICE_VORTICES, MAX_MACROPYRES,
    MAX_MAGNETIC_FIELDS, MAX_NETHERTOXIN_POOLS, MAX_NETHERTOXIN_SHOTS, MAX_PENDING_METEORS,
    MAX_PLASMA_RINGS, MAX_POWERSHOT_ARROWS, MAX_RAIN_ZONES, MAX_SEARING_SWOOPS, MAX_SHRAPNEL_ZONES,
    MacropyreZone, NethertoxinPool, NethertoxinShot, PendingDualBreathFire, PendingMeteor,
    PlasmaFieldRing, PowershotArrow, RainOfDestinyZone, SearingSwoop, ShrapnelZone,
    TrackingProjectile, World,
};

use crate::game::{LvlPainCurse, MAX_TERRORIZES, TerrorizeFlight};

const MAX_LVL_PAIN_CURSES: usize = dotaoss_proto::limits::MAX_SEATS.pow(2);
const MAX_CHAIN_FROST_LINGERS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChainFrostLinger {
    pub projectile: TrackingProjectile,
    pub team: Team,
    pub ready_at: u32,
    pub until: u32,
    pub detached: bool,
    pub carry_parts: u32,
}

/// Rune speeds belong to the Magnetic Field that is currently pulling them.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MagneticRuneMotion {
    pub field: crate::game::MagneticField,
    pub pull_radius: Fixed,
    pub activation_radius: Fixed,
    pub acceleration_per_tick: Fixed,
    pub max_speed: Fixed,
    pub falloff: i32,
    pub speeds: Vec<(Entity, Fixed)>,
}

/// Active Undying Bite lunge before the bite attack and silence land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UndyingBiteLunge {
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub level: u8,
    pub from: dotaoss_proto::Vec2,
    pub to: dotaoss_proto::Vec2,
    pub target_origin: dotaoss_proto::Vec2,
    pub total_ticks: u16,
    pub elapsed: u16,
}

pub const MAX_UNDYING_BITES: usize = 16;

pub trait OwnedRecord<const CAPACITY: usize>: Sized {
    fn pool(records: &mut OwnedEffectRecords) -> &mut OwnedEffectPool<Self, CAPACITY>;
    fn owner_and_team(&self) -> (Entity, Team);
    fn publication(&self) -> OwnedPublication<'_>;
}

pub enum OwnedPublication<'a> {
    Private,
    Zone(&'a GroundZone),
    Swoop(&'a SearingSwoop),
    Nethertoxin(&'a NethertoxinPool),
    BloodRite(&'a BloodRite),
    RainOfDestiny(&'a RainOfDestinyZone),
    Macropyre(&'a MacropyreZone),
    Shrapnel(&'a ShrapnelZone),
    IceVortex(&'a IceVortexZone),
}

#[macro_export]
macro_rules! record_publication {
    (private, $record:expr) => {
        OwnedPublication::Private
    };
    (zone, $record:expr) => {
        OwnedPublication::Zone($record)
    };
    (swoop, $record:expr) => {
        OwnedPublication::Swoop($record)
    };
    (nethertoxin, $record:expr) => {
        OwnedPublication::Nethertoxin($record)
    };
    (blood_rite, $record:expr) => {
        OwnedPublication::BloodRite($record)
    };
    (rain_of_destiny, $record:expr) => {
        OwnedPublication::RainOfDestiny($record)
    };
    (macropyre, $record:expr) => {
        OwnedPublication::Macropyre($record)
    };
    (shrapnel, $record:expr) => {
        OwnedPublication::Shrapnel($record)
    };
    (ice_vortex, $record:expr) => {
        OwnedPublication::IceVortex($record)
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedEffectPool<T, const CAPACITY: usize>(OwnerBoundedVec<T, CAPACITY, CAPACITY>);

impl<T, const CAPACITY: usize> Default for OwnedEffectPool<T, CAPACITY> {
    fn default() -> Self {
        Self(OwnerBoundedVec::default())
    }
}

impl<T: StateHash, const CAPACITY: usize> StateHash for OwnedEffectPool<T, CAPACITY> {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.0.state_hash(fnv);
    }
}

#[cfg(any(test, feature = "testing"))]
impl<T: OwnedRecord<CAPACITY> + Specimen, const CAPACITY: usize> Specimen
    for OwnedEffectPool<T, CAPACITY>
{
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let mut pool = Self::default();
        pool.register(T::high());
        pool
    }
}

impl<T, const CAPACITY: usize> OwnedEffectPool<T, CAPACITY> {
    pub fn is_empty(&self) -> bool {
        self.0.is_idle()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn len(&self) -> usize {
        self.0.iter().len()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        self.0.iter().map(|entry| &entry.data)
    }

    pub fn iter_with_ids(&self) -> impl ExactSizeIterator<Item = (u32, &T)> {
        self.0.iter().map(|entry| (entry.instance_id, &entry.data))
    }

    pub fn iter_mut(&mut self) -> impl ExactSizeIterator<Item = &mut T> {
        self.0.iter_data_mut()
    }

    pub fn retain(&mut self, mut retain: impl FnMut(&T) -> bool) {
        self.retain_mut(|data| retain(data));
    }

    pub fn extract(&mut self, mut remove: impl FnMut(&T) -> bool) -> Vec<T> {
        let mut taken = Vec::new();
        self.0
            .extract_if(|_, data| remove(data), |entry| taken.push(entry.data));
        taken
    }

    pub fn trim_matches(&mut self, limit: usize, mut matches: impl FnMut(&T) -> bool) {
        let mut excess = self
            .iter()
            .filter(|data| matches(data))
            .count()
            .saturating_sub(limit);
        self.retain(|data| {
            if excess == 0 || !matches(data) {
                return true;
            }
            excess -= 1;
            false
        });
    }

    fn retain_mut(&mut self, mut retain: impl FnMut(&mut T) -> bool) {
        self.0.extract_if(|_, data| !retain(data), drop);
    }
}

impl<T: OwnedRecord<CAPACITY>, const CAPACITY: usize> OwnedEffectPool<T, CAPACITY> {
    pub fn register(&mut self, data: T) -> Option<T> {
        self.register_with_id(data, 0)
    }

    pub fn register_with_id(&mut self, data: T, instance_id: u32) -> Option<T> {
        let (owner, team) = data.owner_and_team();
        self.0
            .push_owned_fifo_with_id(
                owner,
                team,
                TeardownPolicy::UNTIL_DESPAWN,
                data,
                instance_id,
            )
            .map(|entry| entry.data)
    }
}

#[macro_export]
macro_rules! owned_record_pools {
    ($($tag:literal, $name:ident: $record:ty, $cap:ident, $($owner:ident).+, $($team:ident).+, $publication:ident;)*) => {
        #[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
        pub struct OwnedEffectRecords {
            $(
                #[state_hash(ext = $tag)]
                pub $name: OwnedEffectPool<$record, $cap>,
            )*
        }

        impl OwnedEffectRecords {
            pub fn is_idle(&self) -> bool {
                true $(&& self.$name.is_empty())*
            }

            pub fn teardown(&mut self, owner: Entity, reason: TeardownReason) {
                $(self.$name.0.teardown_owner(owner, reason, drop);)*
            }

            #[cfg(any(test, feature = "testing"))]
            pub fn assert_pool_fingerprints() {
                let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);
                world.owned_effects.records = Self::high();
                let high = world.hash();
                // Keep the other pools active so the outer runtime tag stays present.
                $(
                    world.owned_effects.records.$name = Specimen::low();
                    assert_ne!(world.hash(), high, "the fingerprint ignores {}", stringify!($name));
                    world.owned_effects.records.$name = Specimen::high();
                )*
            }
        }

        $(impl OwnedRecord<$cap> for $record {
            fn pool(records: &mut OwnedEffectRecords) -> &mut OwnedEffectPool<Self, $cap> {
                &mut records.$name
            }

            fn owner_and_team(&self) -> (Entity, Team) {
                (self.$($owner).+, self.$($team).+)
            }

            fn publication(&self) -> OwnedPublication<'_> {
                record_publication!($publication, self)
            }
        })*
    };
}

owned_record_pools! {
    2, shrouds: DepthShroudCloud, MAX_DEPTH_SHROUDS, owner, team, private;
    3, shrapnel_zones: ShrapnelZone, MAX_SHRAPNEL_ZONES, owner, team, shrapnel;
    4, nethertoxin_shots: NethertoxinShot, MAX_NETHERTOXIN_SHOTS, pool.owner, pool.team, private;
    5, nethertoxin_pools: NethertoxinPool, MAX_NETHERTOXIN_POOLS, owner, team, nethertoxin;
    6, plasma_rings: PlasmaFieldRing, MAX_PLASMA_RINGS, owner, team, private;
    7, delayed_plasma_rings: DelayedPlasmaField, MAX_PLASMA_RINGS, owner, team, private;
    8, call_downs: CallDownStrike, MAX_CALL_DOWNS, owner, team, private;
    9, blood_rites: BloodRite, MAX_BLOOD_RITES, owner, team, blood_rite;
    10, dual_breath_fires: PendingDualBreathFire, MAX_DUAL_BREATH_FIRES, owner, team, private;
    11, macropyres: MacropyreZone, MAX_MACROPYRES, owner, team, macropyre;
    13, pending_meteors: PendingMeteor, MAX_PENDING_METEORS, caster, team, private;
    14, powershot_arrows: PowershotArrow, MAX_POWERSHOT_ARROWS, caster, team, private;
    15, gale_zones: GaleZone, MAX_GALE_ZONES, caster, team, private;
    16, rain_zones: RainOfDestinyZone, MAX_RAIN_ZONES, caster, team, rain_of_destiny;
    17, vortices: IceVortexZone, MAX_ICE_VORTICES, owner, team, ice_vortex;
    18, ground_zones: GroundZone, MAX_GROUND_ZONES, owner, team, zone;
    20, searing_swoops: SearingSwoop, MAX_SEARING_SWOOPS, caster, team, swoop;
    21, terrorizes: TerrorizeFlight, MAX_TERRORIZES, caster, team, private;
    22, lvl_pain_curses: LvlPainCurse, MAX_LVL_PAIN_CURSES, caster, team, private;
    23, chain_frost_lingers: ChainFrostLinger, MAX_CHAIN_FROST_LINGERS, projectile.owner, team, private;
    24, magnetic_runes: MagneticRuneMotion, MAX_MAGNETIC_FIELDS, field.owner, field.team, private;
    25, undying_bites: UndyingBiteLunge, MAX_UNDYING_BITES, owner, team, private;
}

impl OwnedEffectRecords {
    pub fn publish_ground(
        &self,
        world: &World,
        viewer: Option<Team>,
        views: &mut Vec<GroundZoneView>,
    ) {
        let published = self
            .ground_zones
            .iter_with_ids()
            .map(|(id, r)| (id, OwnedRecord::publication(r)))
            .chain(
                self.searing_swoops
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.nethertoxin_pools
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.blood_rites
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.rain_zones
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.macropyres
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.shrapnel_zones
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            )
            .chain(
                self.vortices
                    .iter_with_ids()
                    .map(|(id, r)| (id, OwnedRecord::publication(r))),
            );
        for (zone_id, publication) in published {
            match publication {
                OwnedPublication::Zone(zone) => publish_zone(world, viewer, zone_id, zone, views),
                OwnedPublication::Swoop(swoop) => {
                    for fire in swoop.fires.iter().filter(|fire| fire.until > world.tick) {
                        push_ground(
                            world,
                            viewer,
                            views,
                            GroundZoneView {
                                id: fire.zone_id,
                                inflictor: dotaoss_proto::Inflictor::Ability(swoop.ability),
                                team: swoop.team,
                                at: fire.at,
                                shape: dotaoss_proto::ZoneShape::Circle {
                                    radius: swoop.fire_radius.to_int(),
                                },
                                host: None,
                                remaining: dotaoss_proto::Ticks::new(fire.until - world.tick),
                                formation: dotaoss_proto::Ticks::ZERO,
                            },
                        );
                    }
                }
                OwnedPublication::Nethertoxin(pool) if pool.ticks_left > 0 => push_ground(
                    world,
                    viewer,
                    views,
                    GroundZoneView {
                        id: zone_id,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::NETHERTOXIN),
                        team: pool.team,
                        at: pool.pos,
                        shape: dotaoss_proto::ZoneShape::Circle {
                            radius: pool.radius,
                        },
                        host: None,
                        remaining: dotaoss_proto::Ticks::new(u32::from(pool.ticks_left)),
                        formation: dotaoss_proto::Ticks::ZERO,
                    },
                ),
                OwnedPublication::BloodRite(rite) if rite.remaining_ticks > 0 => push_ground(
                    world,
                    viewer,
                    views,
                    GroundZoneView {
                        id: zone_id,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::BLOOD_RITE),
                        team: rite.team,
                        at: rite.center,
                        shape: dotaoss_proto::ZoneShape::Circle {
                            radius: rite.radius,
                        },
                        host: None,
                        remaining: dotaoss_proto::Ticks::new(rite.remaining_ticks),
                        formation: dotaoss_proto::Ticks::new(rite.remaining_ticks),
                    },
                ),
                OwnedPublication::RainOfDestiny(zone) if zone.remaining_ticks > 0 => push_ground(
                    world,
                    viewer,
                    views,
                    GroundZoneView {
                        id: zone_id,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::RAIN_OF_DESTINY),
                        team: zone.team,
                        at: zone.center,
                        shape: dotaoss_proto::ZoneShape::Circle {
                            radius: zone.radius,
                        },
                        host: None,
                        remaining: dotaoss_proto::Ticks::new(zone.remaining_ticks),
                        formation: dotaoss_proto::Ticks::ZERO,
                    },
                ),
                OwnedPublication::Macropyre(zone) if zone.remaining_ticks > 0 => {
                    publish_macropyre(world, viewer, zone_id, zone, views);
                }
                OwnedPublication::Shrapnel(zone) if zone.expires_at > world.tick => push_ground(
                    world,
                    viewer,
                    views,
                    GroundZoneView {
                        id: zone_id,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::SHRAPNEL),
                        team: zone.team,
                        at: zone.center,
                        shape: dotaoss_proto::ZoneShape::Circle {
                            radius: zone.radius,
                        },
                        host: None,
                        remaining: dotaoss_proto::Ticks::new(zone.expires_at - world.tick),
                        formation: dotaoss_proto::Ticks::new(
                            zone.active_at.saturating_sub(world.tick),
                        ),
                    },
                ),
                OwnedPublication::IceVortex(zone) if zone.remaining_ticks > 0 => push_ground(
                    world,
                    viewer,
                    views,
                    GroundZoneView {
                        id: zone_id,
                        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::ICE_VORTEX),
                        team: zone.team,
                        at: zone.center,
                        shape: dotaoss_proto::ZoneShape::Circle {
                            radius: zone.radius,
                        },
                        host: None,
                        remaining: dotaoss_proto::Ticks::new(zone.remaining_ticks),
                        formation: dotaoss_proto::Ticks::ZERO,
                    },
                ),
                OwnedPublication::Nethertoxin(_)
                | OwnedPublication::BloodRite(_)
                | OwnedPublication::RainOfDestiny(_)
                | OwnedPublication::Macropyre(_)
                | OwnedPublication::Shrapnel(_)
                | OwnedPublication::IceVortex(_)
                | OwnedPublication::Private => {}
            }
        }
        for storm in world
            .disruptor
            .storms
            .iter()
            .filter(|storm| storm.remaining_ticks > 0)
        {
            push_ground(
                world,
                viewer,
                views,
                GroundZoneView {
                    id: storm.zone_id,
                    inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::STATIC_STORM),
                    team: storm.team,
                    at: storm.center,
                    shape: dotaoss_proto::ZoneShape::Circle {
                        radius: storm.radius,
                    },
                    host: None,
                    remaining: dotaoss_proto::Ticks::new(storm.remaining_ticks),
                    formation: dotaoss_proto::Ticks::ZERO,
                },
            );
        }
    }
}

fn publish_macropyre(
    world: &World,
    viewer: Option<Team>,
    zone_id: u32,
    zone: &MacropyreZone,
    views: &mut Vec<GroundZoneView>,
) {
    let half_width = world
        .ability_reach(zone.owner, AbilityId::MACROPYRE, zone.half_width)
        .to_int()
        .max(1);
    push_ground(
        world,
        viewer,
        views,
        GroundZoneView {
            id: zone_id,
            inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::MACROPYRE),
            team: zone.team,
            at: zone.start,
            shape: dotaoss_proto::ZoneShape::Wall {
                end: zone.end,
                half_width,
            },
            host: None,
            remaining: dotaoss_proto::Ticks::new(u32::from(zone.remaining_ticks)),
            formation: dotaoss_proto::Ticks::ZERO,
        },
    );
}

fn publish_zone(
    world: &World,
    viewer: Option<Team>,
    zone_id: u32,
    zone: &GroundZone,
    views: &mut Vec<GroundZoneView>,
) {
    if zone.remaining_ticks == 0
        || matches!(
            zone.impact.map(|impact| impact.payload),
            Some(
                crate::game::GroundImpactPayload::Starfall { .. }
                    | crate::game::GroundImpactPayload::Turret { .. }
                    | crate::game::GroundImpactPayload::Mad(_),
            )
        )
    {
        return;
    }
    let at = zone
        .host
        .and_then(|host| world.pos(host))
        .unwrap_or(zone.center);
    push_ground(
        world,
        viewer,
        views,
        GroundZoneView {
            id: zone_id,
            inflictor: dotaoss_proto::Inflictor::Ability(zone.ability),
            team: zone.team,
            at,
            shape: dotaoss_proto::ZoneShape::Circle {
                radius: zone.radius,
            },
            host: zone.host.map(crate::game::wire_id),
            remaining: dotaoss_proto::Ticks::new(zone.remaining_ticks),
            formation: dotaoss_proto::Ticks::ZERO,
        },
    );
}

fn push_ground(
    world: &World,
    viewer: Option<Team>,
    views: &mut Vec<GroundZoneView>,
    zone: GroundZoneView,
) {
    match viewer {
        None => views.push(zone),
        Some(team) => project_ground_zones_into(
            zone,
            team,
            |at, radius| world.can_see_circle(team, at, radius),
            |host| {
                world
                    .of_wire(host)
                    .is_some_and(|e| world.carried(Some(team), e))
            },
            views,
        ),
    }
}

impl World {
    /// Swoop's flight depends on its grant. The fires already dropped continue independently.
    pub fn end_searing_swoop_flight(&mut self, caster: Entity, ability: AbilityId) {
        let swoops = &mut self.owned_effects.records.searing_swoops;
        let mut landed = false;
        for flight in swoops
            .iter_mut()
            .filter(|flight| flight.caster == caster && flight.ability == ability && flight.flying)
        {
            flight.flying = false;
            landed = true;
        }
        if landed {
            let now = self.tick;
            swoops
                .retain(|flight| flight.flying || flight.fires.iter().any(|fire| fire.until > now));
            if let Some(at) = self.pos(caster).filter(|_| self.alive(caster)) {
                self.land_forced_move(caster, at);
            }
        }
    }

    pub fn register_owned_record<T: OwnedRecord<CAPACITY>, const CAPACITY: usize>(
        &mut self,
        data: T,
    ) {
        let id = self.alloc_zone_id();
        let _ = T::pool(&mut self.owned_effects.records).register_with_id(data, id);
    }

    /// Runs a phase's records in insertion order, retaining only those still active.
    pub fn advance_owned_records<T: OwnedRecord<CAPACITY>, const CAPACITY: usize>(
        &mut self,
        mut advance: impl FnMut(&mut Self, &mut T) -> bool,
    ) {
        let pool = T::pool(&mut self.owned_effects.records);
        if pool.is_empty() {
            return;
        }
        let mut records = std::mem::take(pool);
        records.retain_mut(|record| advance(self, record));
        let pool = T::pool(&mut self.owned_effects.records);
        debug_assert!(
            pool.is_empty(),
            "advancing a pool cannot register records in that pool"
        );
        *pool = records;
    }
}
