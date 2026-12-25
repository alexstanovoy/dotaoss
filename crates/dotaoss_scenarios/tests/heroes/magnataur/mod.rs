//! Magnus (`npc_dota_hero_magnataur`, Dota 7.42a build 7029) comprehensive oracle-clean E2E tests.

mod dotaoss_only;
mod legacy_non_vscript;
mod shock_empower;
mod skewer_horn_rp;
mod stats_solid_core;

use dotaoss_proto::Fixed;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[allow(clippy::float_arithmetic, clippy::cast_possible_truncation)]
pub(super) fn fxf(v: f32) -> Fixed {
    Fixed::from_raw((v * 65536.0).round() as i32)
}
