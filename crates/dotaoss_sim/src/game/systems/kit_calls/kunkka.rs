//! Generated `KitCalls` table and forwarders for `kunkka`.

use crate::game::{CastCx, CastResult, Entity, Landed, Modifier, World};

#[derive(Clone, Copy)]
#[allow(
    clippy::type_complexity,
    reason = "generated KitCalls dispatch table mirrors hero method signatures"
)]
pub struct Calls {
    pub cast_ghostship: fn(&mut World, CastCx) -> CastResult,
    pub cast_kunkka_return: fn(&mut World, CastCx) -> CastResult,
    pub cast_tidal_wave: fn(&mut World, CastCx) -> CastResult,
    pub cast_tidebringer: fn(&mut World, CastCx) -> CastResult,
    pub cast_torrent: fn(&mut World, CastCx) -> CastResult,
    pub cast_x_marks_the_spot: fn(&mut World, CastCx) -> CastResult,
    pub on_attack_landed_kunkka: fn(&mut World, &Landed),
    pub on_damage_kunkka: fn(&mut World, &[Landed]),
    pub on_kunkka_rum_absorb_expired: fn(&mut World, Entity, &Modifier),
    pub on_kunkka_x_mark_expired: fn(&mut World, Entity, &Modifier),
    pub teardown_kunkka: fn(&mut World, Entity, bool),
    pub tick_kunkka: fn(&mut World),
}

impl World {
    #[inline]
    pub fn cast_ghostship(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_ghostship)(self, a0)
    }
    #[inline]
    pub fn cast_kunkka_return(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_kunkka_return)(self, a0)
    }
    #[inline]
    pub fn cast_tidal_wave(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_tidal_wave)(self, a0)
    }
    #[inline]
    pub fn cast_tidebringer(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_tidebringer)(self, a0)
    }
    #[inline]
    pub fn cast_torrent(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_torrent)(self, a0)
    }
    #[inline]
    pub fn cast_x_marks_the_spot(&mut self, a0: CastCx) -> CastResult {
        (self.kits.kunkka.cast_x_marks_the_spot)(self, a0)
    }
    #[inline]
    pub fn on_attack_landed_kunkka(&mut self, a0: &Landed) {
        (self.kits.kunkka.on_attack_landed_kunkka)(self, a0)
    }
    #[inline]
    pub fn on_damage_kunkka(&mut self, a0: &[Landed]) {
        (self.kits.kunkka.on_damage_kunkka)(self, a0)
    }
    #[inline]
    pub fn on_kunkka_rum_absorb_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.kunkka.on_kunkka_rum_absorb_expired)(self, a0, a1)
    }
    #[inline]
    pub fn on_kunkka_x_mark_expired(&mut self, a0: Entity, a1: &Modifier) {
        (self.kits.kunkka.on_kunkka_x_mark_expired)(self, a0, a1)
    }
    #[inline]
    pub fn teardown_kunkka(&mut self, a0: Entity, a1: bool) {
        (self.kits.kunkka.teardown_kunkka)(self, a0, a1)
    }
    #[inline]
    pub fn tick_kunkka(&mut self) {
        (self.kits.kunkka.tick_kunkka)(self)
    }
}

#[cfg(any(test, feature = "testing"))]
pub const STUB: Calls = Calls {
    cast_ghostship: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_ghostship` invoked with stub KitCalls")
    },
    cast_kunkka_return: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_kunkka_return` invoked with stub KitCalls")
    },
    cast_tidal_wave: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_tidal_wave` invoked with stub KitCalls")
    },
    cast_tidebringer: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_tidebringer` invoked with stub KitCalls")
    },
    cast_torrent: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_torrent` invoked with stub KitCalls")
    },
    cast_x_marks_the_spot: |_: &mut World, _: CastCx| -> CastResult {
        panic!("kit call `kunkka::cast_x_marks_the_spot` invoked with stub KitCalls")
    },
    on_attack_landed_kunkka: |_: &mut World, _: &Landed| {
        panic!("kit call `kunkka::on_attack_landed_kunkka` invoked with stub KitCalls")
    },
    on_damage_kunkka: |_: &mut World, _: &[Landed]| {
        panic!("kit call `kunkka::on_damage_kunkka` invoked with stub KitCalls")
    },
    on_kunkka_rum_absorb_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `kunkka::on_kunkka_rum_absorb_expired` invoked with stub KitCalls")
    },
    on_kunkka_x_mark_expired: |_: &mut World, _: Entity, _: &Modifier| {
        panic!("kit call `kunkka::on_kunkka_x_mark_expired` invoked with stub KitCalls")
    },
    teardown_kunkka: |_: &mut World, _: Entity, _: bool| {
        panic!("kit call `kunkka::teardown_kunkka` invoked with stub KitCalls")
    },
    tick_kunkka: |_: &mut World| {
        panic!("kit call `kunkka::tick_kunkka` invoked with stub KitCalls")
    },
};
