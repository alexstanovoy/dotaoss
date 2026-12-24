//! Morphling (`npc_dota_hero_morphling`) Dota 7.42a (`build 7029`) comprehensive E2E suite.

use dotaoss_proto::Fixed;

mod dotaoss_only;
mod legacy_non_vscript;
mod shift_and_morph;
mod stats_innate_talents;
mod waveform_adaptive;

pub(super) fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}
