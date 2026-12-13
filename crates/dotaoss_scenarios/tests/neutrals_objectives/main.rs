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

use dotaoss_core::{NeutralAbility, spell_effect};
use dotaoss_proto::{EffectId, HeroId, ItemId, ItemSlot, Order, Target, UnitKind, Vec2};
use dotaoss_testkit::{DurationExt, IntoTarget, Seat, SeatHandle, TestServer, TryOrder, item};

pub fn pt(x: i32, y: i32) -> Vec2 {
    Vec2::from_ints(x, y)
}

pub fn is_lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
    )
}

pub fn spell_fx(ability: NeutralAbility) -> EffectId {
    spell_effect(ability).expect("neutral ability has a projected effect")
}

pub fn sf_neutral_with(
    tier: u8,
    art: &str,
    ench: Option<&str>,
    curio: bool,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let ench_id = ench.map(item);
    let rad = if curio {
        Seat::rad(HeroId::SHADOW_FIEND).neutral_curio(tier, art, ench_id)
    } else {
        Seat::rad(HeroId::SHADOW_FIEND).neutral(tier, art, ench_id)
    };
    TestServer::arena([rad, Seat::dire(HeroId::SHADOW_FIEND).east(dx)])
        .at_game_time(0)
        .seed(7)
        .build()
}

pub fn sf_neutral(tier: u8, art: &str) -> (TestServer, [SeatHandle; 2]) {
    sf_neutral_with(tier, art, None, false, 250)
}

pub fn sf_neutral_at(tier: u8, art: &str, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    sf_neutral_with(tier, art, None, false, dx)
}

pub fn try_use_neutral(s: &mut TestServer, seat: SeatHandle, target: impl IntoTarget) -> TryOrder {
    let resolved = target.resolve_target(s, seat.index());
    s.hero(seat).try_order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: resolved,
    })
}

pub fn craft_other_neutral(
    s: &mut TestServer,
    seat: SeatHandle,
    game_time: u32,
    madstone: u16,
    avoid: &str,
) -> ItemId {
    if (s.clock_secs().max(0) as u32) < game_time {
        s.set_game_time(game_time);
    }
    s.hero(seat).madstone(madstone);
    let avoid_id = item(avoid);
    let (_, arts, _) = s.session(seat).my_neutral_offer().expect("neutral offer");
    let idx = arts
        .iter()
        .position(|&id| id != avoid_id)
        .expect("alternate neutral artifact offered");
    let chosen = arts[idx];
    s.hero(seat).craft_neutral(idx as u8, 0);
    chosen
}

pub fn roshan_pos(s: &TestServer) -> Option<Vec2> {
    s.full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .map(|u| u.pos)
}

pub fn kill_roshan(s: &mut TestServer, killer: SeatHandle) -> Vec2 {
    let pos = roshan_pos(s).expect("Roshan standing");
    s.hero(killer).at(pos + pt(80, 0)).stop();
    let rosh_id = s.roshan_id(killer).expect("Roshan visible inside pit");
    s.hero(killer).destroy(Target::Unit(rosh_id));
    s.wait_until(1.s(), "Roshan dies", |s| roshan_pos(s).is_none());
    pos
}

pub fn respawn_roshan(s: &mut TestServer) -> Vec2 {
    let now = s.clock_secs().max(0) as u32;
    s.set_game_time((now + 700).min(7150));
    s.wait_until(2.s(), "Roshan respawns", |s| roshan_pos(s).is_some());
    roshan_pos(s).expect("respawned Roshan")
}
