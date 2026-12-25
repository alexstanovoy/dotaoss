//! Comprehensive, live-Dota-7.42a-verified causal E2E tests for Zeus (`npc_dota_hero_zuus`).

mod arc_lightning;
mod dotaoss_only;
mod heavenly_jump;
mod legacy_non_vscript;
mod lightning_bolt;
mod lightning_hands;
mod nimbus;
mod stats_and_static_field;
mod thundergods_wrath;

use dotaoss_scenarios::helpers::prelude::*;

pub(super) fn me() -> Seat {
    Seat::rad(Hero::ZEUS)
}

/// Level-1 Pudge (`25` STR -> `700` HP, `16` INT -> `27%` MR) or leveled passive target.
pub(super) fn target_pudge(dx: i32) -> Seat {
    pudge_at(dx).passive()
}

/// Level-1 Sven (`24` STR -> `680` HP, `18` AGI -> `3` armor, `16` INT -> `27%` MR, `325` MS).
pub(super) fn target_sven(dx: i32) -> Seat {
    sven_at(dx).passive()
}

/// Level-1 Axe (`25` STR -> `700` HP, `18` AGI -> `3` armor, `18` INT -> `27.25%` MR, `315` MS).
pub(super) fn target_axe(dx: i32) -> Seat {
    axe_at(dx).passive()
}
