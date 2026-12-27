//! Generated `KitCalls` table and forwarders for `death_prophet`.

use crate::engine::Entity;
use crate::game::{CastCx, CastResult, GroundWave, Landed, World};
use dotaoss_proto::{Team, Vec2};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub apply_crypt_swarm_hit: fn(&mut World, Entity, &GroundWave),
    pub cast_crypt_swarm: fn(&mut World, CastCx) -> CastResult,
    pub cast_exorcism: fn(&mut World, CastCx) -> CastResult,
    pub cast_silence: fn(&mut World, CastCx) -> CastResult,
    pub cast_spirit_siphon: fn(&mut World, CastCx) -> CastResult,
    pub land_death_prophet_silence: fn(&mut World, Entity, Team, Vec2, i32, u32),
    pub on_attack_landed_witchcraft: fn(&mut World, &Landed),
    pub on_death_death_prophet: fn(&mut World, Entity),
    pub record_exorcism_damage: fn(&mut World, &[Landed]),
    pub tick_death_prophet: fn(&mut World),
}

impl World {
    #[inline]
    pub fn apply_crypt_swarm_hit(&mut self, a0: Entity, a1: &GroundWave) {
        (self.kits.death_prophet.apply_crypt_swarm_hit)(self, a0, a1)
    }
    #[inline]
    pub fn cast_crypt_swarm(&mut self, a0: CastCx) -> CastResult {
        (self.kits.death_prophet.cast_crypt_swarm)(self, a0)
    }
    #[inline]
    pub fn cast_exorcism(&mut self, a0: CastCx) -> CastResult {
        (self.kits.death_prophet.cast_exorcism)(self, a0)
    }
    #[inline]
    pub fn cast_silence(&mut self, a0: CastCx) -> CastResult {
        (self.kits.death_prophet.cast_silence)(self, a0)
    }
    #[inline]
    pub fn cast_spirit_siphon(&mut self, a0: CastCx) -> CastResult {
        (self.kits.death_prophet.cast_spirit_siphon)(self, a0)
    }
    #[inline]
    pub fn land_death_prophet_silence(&mut self, a0: Entity, a1: Team, a2: Vec2, a3: i32, a4: u32) {
        (self.kits.death_prophet.land_death_prophet_silence)(self, a0, a1, a2, a3, a4)
    }
    #[inline]
    pub fn on_attack_landed_witchcraft(&mut self, a0: &Landed) {
        (self.kits.death_prophet.on_attack_landed_witchcraft)(self, a0)
    }
    #[inline]
    pub fn on_death_death_prophet(&mut self, a0: Entity) {
        (self.kits.death_prophet.on_death_death_prophet)(self, a0)
    }
    #[inline]
    pub fn record_exorcism_damage(&mut self, a0: &[Landed]) {
        (self.kits.death_prophet.record_exorcism_damage)(self, a0)
    }
    #[inline]
    pub fn tick_death_prophet(&mut self) {
        (self.kits.death_prophet.tick_death_prophet)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    apply_crypt_swarm_hit: |_: &mut World, _: Entity, _: &GroundWave| {
        panic!("kit call `death_prophet::apply_crypt_swarm_hit` invoked with stub KitCalls")
    },
    cast_crypt_swarm: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `death_prophet::cast_crypt_swarm` invoked with stub KitCalls")
    },
    cast_exorcism: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `death_prophet::cast_exorcism` invoked with stub KitCalls")
    },
    cast_silence: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `death_prophet::cast_silence` invoked with stub KitCalls")
    },
    cast_spirit_siphon: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `death_prophet::cast_spirit_siphon` invoked with stub KitCalls")
    },
    land_death_prophet_silence: |_: &mut World, _: Entity, _: Team, _: Vec2, _: i32, _: u32| {
        panic!("kit call `death_prophet::land_death_prophet_silence` invoked with stub KitCalls")
    },
    on_attack_landed_witchcraft: |_: &mut World, _: &Landed| {
        panic!("kit call `death_prophet::on_attack_landed_witchcraft` invoked with stub KitCalls")
    },
    on_death_death_prophet: |_: &mut World, _: Entity| {
        panic!("kit call `death_prophet::on_death_death_prophet` invoked with stub KitCalls")
    },
    record_exorcism_damage: |_: &mut World, _: &[Landed]| {
        panic!("kit call `death_prophet::record_exorcism_damage` invoked with stub KitCalls")
    },
    tick_death_prophet: |_: &mut World| {
        panic!("kit call `death_prophet::tick_death_prophet` invoked with stub KitCalls")
    },
};
