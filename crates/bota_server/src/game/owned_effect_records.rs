//! Bounded records for effects that run in their existing kit or world phase.

use bota_proto::{AbilityId as Ab, Team};

use crate::engine::{OwnerBoundedVec, Specimen, StateHash, TeardownPolicy, TeardownReason};
use crate::game::{
    BloodRite, CallDownStrike, DelayedPlasmaField, DepthShroudCloud, Entity, Fnv, GaleZone,
    GroundZone, IceVortexZone, LinearWave, MAX_BLOOD_RITES, MAX_CALL_DOWNS, MAX_DEPTH_SHROUDS,
    MAX_DUAL_BREATH_FIRES, MAX_GALE_ZONES, MAX_GROUND_ZONES, MAX_ICE_VORTICES, MAX_LINEAR_WAVES,
    MAX_MACROPYRES, MAX_NETHERTOXIN_POOLS, MAX_NETHERTOXIN_SHOTS, MAX_PENDING_METEORS,
    MAX_PLASMA_RINGS, MAX_POWERSHOT_ARROWS, MAX_RAIN_ZONES, MAX_SEARING_SWOOPS, MAX_SHRAPNEL_ZONES,
    MAX_SMOKE_CLOUDS, MAX_SPLIT_EARTHS, MacropyreZone, NethertoxinPool, NethertoxinShot,
    PendingDualBreathFire, PendingMeteor, PlasmaFieldRing, PowershotArrow, RainOfDestinyZone,
    SearingSwoop, ShrapnelZone, SmokeCloud, SplitEarthPulse, World,
};

pub(in crate::game) trait OwnedRecord<const CAPACITY: usize>: Sized {
    fn pool(records: &mut OwnedEffectRecords) -> &mut OwnedEffectPool<Self, CAPACITY>;
    fn owner_and_team(&self) -> (Entity, Team);
    fn teardown_policy(&self) -> TeardownPolicy;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::game) struct OwnedEffectPool<T, const CAPACITY: usize>(
    OwnerBoundedVec<T, CAPACITY, CAPACITY>,
);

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

#[cfg(test)]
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

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.iter().len()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        self.0.iter().map(|entry| &entry.data)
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
    fn register(&mut self, data: T) {
        let (owner, team) = data.owner_and_team();
        let _ = self
            .0
            .push_owned_fifo(owner, team, data.teardown_policy(), data);
    }
}

macro_rules! owned_record_pools {
    ($($tag:literal, $name:ident: $record:ty, $cap:ident, $($owner:ident).+, $($team:ident).+, $policy:expr;)*) => {
        #[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
        pub(in crate::game) struct OwnedEffectRecords {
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

            #[cfg(test)]
            pub(super) fn assert_pool_fingerprints() {
                let mut world = World::new();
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

            fn teardown_policy(&self) -> TeardownPolicy {
                ($policy)(self)
            }
        })*
    };
}

owned_record_pools! {
    1, smoke_clouds: SmokeCloud, MAX_SMOKE_CLOUDS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::SMOKE_SCREEN);
    2, shrouds: DepthShroudCloud, MAX_DEPTH_SHROUDS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::DEPTH_SHROUD);
    3, shrapnel_zones: ShrapnelZone, MAX_SHRAPNEL_ZONES, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::SHRAPNEL);
    4, nethertoxin_shots: NethertoxinShot, MAX_NETHERTOXIN_SHOTS, pool.owner, pool.team, |_| TeardownPolicy::until_spell_lost(Ab::NETHERTOXIN);
    5, nethertoxin_pools: NethertoxinPool, MAX_NETHERTOXIN_POOLS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::NETHERTOXIN);
    6, plasma_rings: PlasmaFieldRing, MAX_PLASMA_RINGS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::PLASMA_FIELD);
    7, delayed_plasma_rings: DelayedPlasmaField, MAX_PLASMA_RINGS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::PLASMA_FIELD);
    8, call_downs: CallDownStrike, MAX_CALL_DOWNS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::CALL_DOWN);
    9, blood_rites: BloodRite, MAX_BLOOD_RITES, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::BLOOD_RITE);
    10, dual_breath_fires: PendingDualBreathFire, MAX_DUAL_BREATH_FIRES, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::DUAL_BREATH);
    11, macropyres: MacropyreZone, MAX_MACROPYRES, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::MACROPYRE);
    12, split_earths: SplitEarthPulse, MAX_SPLIT_EARTHS, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::SPLIT_EARTH);
    13, pending_meteors: PendingMeteor, MAX_PENDING_METEORS, caster, team, |_| TeardownPolicy::UNTIL_DESPAWN;
    14, powershot_arrows: PowershotArrow, MAX_POWERSHOT_ARROWS, caster, team, |_| TeardownPolicy::until_spell_lost(Ab::POWERSHOT);
    15, gale_zones: GaleZone, MAX_GALE_ZONES, caster, team, |_| TeardownPolicy::until_spell_lost(Ab::GALE_FORCE);
    16, rain_zones: RainOfDestinyZone, MAX_RAIN_ZONES, caster, team, |_| TeardownPolicy::until_spell_lost(Ab::RAIN_OF_DESTINY);
    17, vortices: IceVortexZone, MAX_ICE_VORTICES, owner, team, |_| TeardownPolicy::until_spell_lost(Ab::ICE_VORTEX);
    18, ground_zones: GroundZone, MAX_GROUND_ZONES, owner, team, |record: &GroundZone| TeardownPolicy::until_spell_lost(record.ability);
    19, linear_waves: LinearWave, MAX_LINEAR_WAVES, owner, team, |record: &LinearWave| TeardownPolicy::until_spell_lost(record.ability);
    20, searing_swoops: SearingSwoop, MAX_SEARING_SWOOPS, caster, team, |record: &SearingSwoop| TeardownPolicy::until_spell_lost(record.ability);
}

impl World {
    pub(in crate::game) fn register_owned_record<
        T: OwnedRecord<CAPACITY>,
        const CAPACITY: usize,
    >(
        &mut self,
        data: T,
    ) {
        T::pool(&mut self.owned_effects.records).register(data);
    }

    /// Runs a phase's records in insertion order, retaining only those still active.
    pub(in crate::game) fn advance_owned_records<
        T: OwnedRecord<CAPACITY>,
        const CAPACITY: usize,
    >(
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
