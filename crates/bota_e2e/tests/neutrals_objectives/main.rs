//! Unified black-box causal E2E suite for Neutrals, Jungle, Roshan, Tormentor, Runes,
//! Lotus Pools, Objectives, World Mechanics, and Wave 1–2 Parity.

mod jungle;
mod lotus;
mod neutral_artifacts;
mod neutral_casts;
mod neutral_items;
mod neutral_passives;
mod objectives;
mod parity_waves;
mod roshan;
mod roshan_loot;
mod runes;
mod tormentor;
mod twin_gates;
mod world_mechanics;

use bota_core::{NeutralAbility, spell_effect};
use bota_proto::{EffectId, Target, UnitKind, Vec2};
use bota_testkit::{SeatHandle, TestServer, ms, secs};

pub fn spell_fx(ability: NeutralAbility) -> EffectId {
    spell_effect(ability).expect("neutral ability has a projected effect")
}

pub fn roshan_pos(s: &TestServer) -> Option<Vec2> {
    s.full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| u.pos)
}

pub fn kill_roshan(s: &mut TestServer, killer: SeatHandle) -> Vec2 {
    let pos = roshan_pos(s).expect("Roshan standing");
    s.hero(killer).at(pos + Vec2::from_ints(80, 0)).stop();
    let rosh_id = s.roshan_id(killer).expect("Roshan visible inside pit");
    s.hero(killer).destroy(Target::Unit(rosh_id));
    s.advance(ms(50));
    pos
}

pub fn respawn_roshan(s: &mut TestServer) -> Vec2 {
    let now = s.clock_secs().max(0) as u32;
    s.set_game_time((now + 700).min(7150));
    s.wait_until(secs(2.0), "Roshan respawns", |s| roshan_pos(s).is_some());
    roshan_pos(s).expect("respawned Roshan")
}
