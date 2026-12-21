//! Known Valve Dota 7.42a Workshop Bot API bugs where `dotaoss_lua` intentionally enforces the
//! clean documented Workshop Bot API contract.
//!
//! Every test below is a normal passing test in `dotaoss_lua` asserting `dotaoss_lua`'s intended
//! behavior, with explicit comments noting where Dota 7.42a's Workshop Bot API is wrong:
//! - `GetHeroLastSeenInfo` returns `{ {location, time_since_seen} }` (Dota 7.42a returns `{}`).
//! - `IsLocationPassable` answers from terrain (Dota 7.42a returns `false` everywhere).
//! - `GetNumCouriers()` keeps one entry per courier after courier respawn (Dota 7.42a duplicates `5 -> 6`).
//! - `COURIER_ACTION_RETURN` works cleanly (Dota 7.42a returns `false` everywhere).

use crate::support;

use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{EntityId, HeroId, MapId, SlotId, Team, UnitKind, UnitView, Vec2};

const KEYS: Keys = support::DEFAULT_KEYS;

fn enemy_observation(body: &UnitView, id: EntityId, position: Vec2) -> UnitView {
    let mut shown = body.clone();
    let previous = shown.id;
    shown.id = id;
    shown.pos = position;
    support::redact_enemy_unit(&mut shown);
    for effect in &mut shown.effects {
        effect.caster = effect
            .caster
            .filter(|caster| *caster == previous)
            .map(|_| id);
    }
    shown
}

/// Known Dota 7.42a Workshop Bot API bug: `GetHeroLastSeenInfo` always returns `{}` in Dota 7.42a.
/// `dotaoss_lua` enforces the documented contract: returns `{ {location, time_since_seen} }`.
#[test]
fn wsb_dota_bug_get_hero_last_seen_info_returns_location_and_age() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let enemy = EntityId::new(777, 1);
    let shown = enemy_observation(
        sessions[1].own_hero().expect("dire hero"),
        enemy,
        Vec2::from_ints(9316, 9416),
    );
    support::advance(&mut sessions[0], |view| {
        view.players[1].unit = Some(enemy);
        view.players[1].seen_at = Some(view.tick);
        view.units.push(shown);
        view.units.sort_unstable_by_key(|unit| unit.id);
    });

    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "wsb_last_seen_info",
        br#"
        local turns = 0
        function Think()
            turns = turns + 1
            local seen = GetHeroLastSeenInfo(5)
            assert(#seen == 1, "GetHeroLastSeenInfo: expected 1 entry, got " .. tostring(#seen))
            assert(seen[1].location == Vector(100, 200, 0))
            if turns == 1 then
                assert(seen[1].time_since_seen == 0)
            else
                assert(math.abs(seen[1].time_since_seen - 90 / 30) < 0.0001)
            end
        end
        "#,
    )
    .expect("script");
    let turn1 = lua.think(&sessions[0]).expect("visible frame");
    support::assert_ran_clean(&turn1);

    let mut view = sessions[0].current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(90));
    view.players[1].unit = None;
    view.units.retain(|unit| unit.id != enemy);
    support::ingest_tick(&mut sessions[0], view, Vec::new());

    let turn2 = lua.think(&sessions[0]).expect("remembered frame");
    support::assert_ran_clean(&turn2);
}

/// Known Dota 7.42a Workshop Bot API bug: `IsLocationPassable` returns `false` everywhere in
/// Dota 7.42a. `dotaoss_lua` answers from terrain (open ground = `true`, off-map/blocker = `false`).
#[test]
fn wsb_dota_bug_is_location_passable_answers_from_terrain() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "wsb_location_passable",
        br#"
        function Think()
            local here = GetBot():GetLocation()
            assert(
                IsLocationPassable(here) == true,
                "IsLocationPassable: bot's own standing ground must be passable"
            )
            assert(
                IsLocationPassable(Vector(20000, 20000, 0)) == false,
                "IsLocationPassable: off-map coordinates must be impassable"
            )
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

/// Known Dota 7.42a Workshop Bot API bug: `GetNumCouriers()` duplicates `5 -> 6` after courier
/// death and respawn in Dota 7.42a. `dotaoss_lua` keeps one entry per courier (`5`).
#[test]
fn wsb_dota_bug_get_num_couriers_stable_across_respawn() {
    let sides = [
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Radiant,
        Team::Dire,
        Team::Dire,
        Team::Dire,
        Team::Dire,
        Team::Dire,
    ];
    let (_, mut sessions) = support::local(&sides);
    let view = sessions[5].current().expect("dire view").clone();
    let dire_couriers: Vec<_> = view
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Courier)
        .cloned()
        .collect();
    assert_eq!(dire_couriers.len(), 5, "setup: 5 Dire couriers");

    let dire_seats: Vec<BotSeat> = (5u8..10)
        .map(|slot| BotSeat {
            slot: SlotId::new(slot).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            br#"
            function Think()
                assert(
                    GetNumCouriers() == 5,
                    "GetNumCouriers: expected 5 couriers, got " .. tostring(GetNumCouriers())
                )
            end
            "#,
        )
        .expect("module");
    let mut lua = LuaTeam::new(Team::Dire, &dire_seats, Limits::DEFAULT, KEYS).expect("team");
    lua.set_modules(modules).expect("set_modules");
    lua.load_pack().expect("load_pack");

    // 1. Living roster: 5 couriers.
    support::assert_ran_clean(&lua.think(&sessions[5]).expect("alive think"));

    // 2. Courier dies (disappears from live units): roster remains 5.
    let dead_id = dire_couriers[0].id;
    let mut dead_view = view.clone();
    dead_view.tick = dead_view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    dead_view.units.retain(|u| u.id != dead_id);
    support::ingest_tick(&mut sessions[5], dead_view, Vec::new());
    support::assert_ran_clean(&lua.think(&sessions[5]).expect("dead think"));

    // 3. Courier respawns with a fresh generation/entity id for the same owner: still 5, never 6!
    let mut respawned = dire_couriers[0].clone();
    let new_id = EntityId::new(respawned.id.index(), respawned.id.generation() + 1);
    respawned.id = new_id;
    for eff in &mut respawned.effects {
        if eff.caster == Some(dead_id) {
            eff.caster = Some(new_id);
        }
    }
    let mut respawn_view = view;
    respawn_view.tick = respawn_view
        .tick
        .saturating_add(dotaoss_proto::Ticks::new(2));
    respawn_view.units.retain(|u| u.id != dead_id);
    respawn_view.units.push(respawned);
    respawn_view.units.sort_unstable_by_key(|u| u.id);
    support::ingest_tick(&mut sessions[5], respawn_view, Vec::new());
    support::assert_ran_clean(&lua.think(&sessions[5]).expect("respawned think"));
}

/// Known Dota 7.42a Workshop Bot API bug: `ActionImmediate_Courier(courier, COURIER_ACTION_RETURN)`
/// returns `false` everywhere in Dota 7.42a. `dotaoss_lua` accepts cleanly and orders the courier home.
#[test]
fn wsb_dota_bug_courier_return_works_cleanly() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "wsb_courier_return",
        br#"
        function Think()
            local courier = GetCourier(0)
            assert(courier ~= nil, "courier must exist")
            local ok = GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_RETURN)
            assert(
                ok == true,
                "COURIER_ACTION_RETURN must succeed, got " .. tostring(ok)
            )
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        !turn.bots[0].orders.is_empty(),
        "COURIER_ACTION_RETURN must emit a courier move-to-fountain order"
    );
}
