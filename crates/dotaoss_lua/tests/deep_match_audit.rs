#![expect(clippy::unwrap_used, reason = "integration test helpers")]
#![allow(
    clippy::float_arithmetic,
    dead_code,
    reason = "independent verification probes and deep 5v5 match audit"
)]

#[path = "support/mod.rs"]
mod support;

#[cfg(feature = "native")]
use dotaoss_world::LocalMatchKits as _;
#[cfg(feature = "native")]
use std::collections::BTreeMap;
#[cfg(feature = "native")]
use std::path::Path;

use dotaoss_bot_sdk::BotSession;
#[cfg(feature = "native")]
use dotaoss_client_sdk::Lobby;
use dotaoss_client_sdk::{MatchStatic, SessionOptions};
use dotaoss_core::DOTA_ID;
#[cfg(feature = "native")]
use dotaoss_core::{Catalogue, rules_for};
#[cfg(feature = "native")]
use dotaoss_lua::SCRIPT_LIMITS;
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{
    Cheat, CreepTier, DemoUnit, HeroId, ItemId, ItemSlot as ProtoItemSlot, Order, ProjectileModel,
    ServerMsg, SlotId, Target, Team, UnitKind, Vec2,
};
#[cfg(feature = "native")]
use dotaoss_proto::{
    EntityId, EventKind, Fixed, ItemSlot, LobbySlot, Pick, RejectReason, Role, RulePreset,
    StatusFlags, TickMode,
};
#[cfg(feature = "native")]
use dotaoss_world::{Event as GameEvent, MatchConfig, OrderDelay, local::LocalMatch};

const KEYS: Keys = support::DEFAULT_KEYS;

fn sessions_from_opening(opening: Vec<Vec<ServerMsg>>, heroes: &[HeroId]) -> Vec<BotSession> {
    opening
        .into_iter()
        .enumerate()
        .map(|(i, msgs)| {
            let ServerMsg::MatchStart { info } = &msgs[0] else {
                panic!("expected MatchStart as first message for slot {i}");
            };
            let statics = MatchStatic::new(info).expect("statics");
            let mut s = BotSession::seat(
                statics,
                SlotId::new(i as u8).expect("slot"),
                heroes.get(i).copied(),
                SessionOptions::default(),
            )
            .expect("seat");
            for m in msgs.into_iter().skip(1) {
                s.ingest(m, &mut ()).expect("ingest");
            }
            s
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Regression tests for all bugs & live Dota 7.42a divergences fixed from audit
// ---------------------------------------------------------------------------

/// Finding [H3]: `GetLaneFrontLocation(enemy_team, lane, delta)` must always orient `delta`
/// in the calling team's coordinate frame (`-300` pulls toward caller's base, `+300` pushes
/// toward the enemy base), matching live Dota 7.42a (build 6997).
#[test]
fn lane_front_location_enemy_offset_matches_dota_742a() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], DOTA_ID);
    for (slot_idx, session) in sessions.iter().enumerate() {
        let slot = SlotId::new(slot_idx as u8).expect("slot");
        let mut lua = support::default_team(session.team(), slot, HeroId::SHADOW_FIEND);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "check_front_offset",
            br#"
            function Think()
                local ownBase = GetAncient(GetTeam()):GetLocation()
                local enemyTeam = GetOpposingTeam()
                local loc0 = GetLaneFrontLocation(enemyTeam, LANE_MID, 0)
                local locNeg = GetLaneFrontLocation(enemyTeam, LANE_MID, -300)
                local locPos = GetLaneFrontLocation(enemyTeam, LANE_MID, 300)
                local d0 = (loc0 - ownBase):Length2D()
                local dNeg = (locNeg - ownBase):Length2D()
                local dPos = (locPos - ownBase):Length2D()
                -- Live Dota 7.42a: negative delta ALWAYS pulls towards caller's own base
                -- (dNeg < d0 < dPos), even when querying GetOpposingTeam().
                assert(dNeg < d0 and dPos > d0,
                    string.format("expected dNeg < d0 < dPos, got dNeg=%.1f d0=%.1f dPos=%.1f", dNeg, d0, dPos))
            end
            "#,
        )
        .expect("script");
        let turn = lua.think(session).expect("turn");
        support::assert_ran_clean(&turn);
    }
}

/// Finding [M1]: `GetShopLocation(team, SHOP_SECRET)` and `SHOP_SECRET2` must match live Dota 7.42a:
///   SHOP_SECRET  (2) = ( 4886.1, -1207.7) [East / Dire-side secret shop]
///   SHOP_SECRET2 (5) = (-5080.1,  1948.0) [West / Radiant-side secret shop]
#[test]
fn secret_shop_locations_match_dota_742a() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], DOTA_ID);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "check_shops",
        br#"
        function Think()
            local s1 = GetShopLocation(TEAM_RADIANT, SHOP_SECRET)
            local s2 = GetShopLocation(TEAM_RADIANT, SHOP_SECRET2)
            assert(s1.x > 4000 and s1.y < 0,
                string.format("expected SHOP_SECRET at East/Dire (+4886,-1208), got (%.1f,%.1f)", s1.x, s1.y))
            assert(s2.x < -4000 and s2.y > 0,
                string.format("expected SHOP_SECRET2 at West/Radiant (-5080,+1948), got (%.1f,%.1f)", s2.x, s2.y))
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
}

/// Finding [H2]: In Workshop packs, defining `MinionThink` in `bot_generic.lua`:
///   1) must NEVER pass the seat's courier to `MinionThink(hMinionUnit)` (matching live Dota 7.42a),
///   2) must keep native `CourierUsageThink` active so stashed items are still delivered,
///   3) must report `IsMinion() == true` for wards (matching live Dota 7.42a Suite C).
#[test]
fn minion_think_excludes_courier_and_keeps_native_courier_delivery() {
    let heroes = [
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::ZEUS),
        (Team::Dire, HeroId::PUDGE),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::SNIPER),
    ];
    let (mut local, opening) = support::opening_heroes_with_cheats(&heroes, Vec::new(), DOTA_ID);
    let hero_ids: Vec<HeroId> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = sessions_from_opening(opening, &hero_ids);
    // Advance past horn and move Radiant seat 0 away from fountain with an item in stash so
    // native CourierUsageThink should dispatch the courier to deliver it.
    let horn = sessions[0].statics().metadata().rules.pregame_ticks.count();
    let empty: Vec<&[dotaoss_proto::OutgoingOrder]> = vec![&[]; 10];
    while local.tick() < horn + 5 {
        let streams = local.step(&empty).expect("step");
        for (s, msgs) in sessions.iter_mut().zip(streams) {
            for m in msgs {
                s.ingest(m, &mut ()).expect("ingest");
            }
        }
    }
    let mid_pos = support::OPEN_MID;
    // Teleport away from fountain, grant Manta Style (owned illusions) + Observer Ward (owned ward),
    // so MinionThink runs on actual minions (never on the courier!) and we verify ward:IsMinion() == true.
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::Teleport { at: mid_pos },
            Cheat::Item {
                item: ItemId::MANTA,
            },
            Cheat::Item {
                item: ItemId::OBSERVER_WARD,
            },
        ],
    );
    let place_ward = support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ProtoItemSlot::of::<1>(),
            target: Target::Pos(mid_pos + Vec2::from_ints(-120, 0)),
        }),
    );
    let mut orders: Vec<&[dotaoss_proto::OutgoingOrder]> = vec![&[]; 10];
    let ward_slice = [place_ward];
    orders[0] = &ward_slice;
    let streams = local.step(&orders).expect("step ward");
    for (s, msgs) in sessions.iter_mut().zip(streams) {
        for m in msgs {
            s.ingest(m, &mut ()).expect("ingest");
        }
    }
    for _ in 0..20 {
        if sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Ward && u.owner == Some(SlotId::of::<0>()))
        {
            break;
        }
        let streams = local.step(&empty).expect("step wait ward");
        for (s, msgs) in sessions.iter_mut().zip(streams) {
            for m in msgs {
                s.ingest(m, &mut ()).expect("ingest");
            }
        }
    }
    let use_manta = support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Use {
            slot: ProtoItemSlot::of::<0>(),
            target: Target::None,
        }),
    );
    // Buy an iron branch while away from fountain so it lands in stash.
    let buy = crate::support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Buy {
            item: ItemId::IRON_BRANCH,
        }),
    );
    let mut orders: Vec<&[dotaoss_proto::OutgoingOrder]> = vec![&[]; 10];
    let action_slice = [use_manta, buy];
    orders[0] = &action_slice;
    let streams = local.step(&orders).expect("step manta+buy");
    for (s, msgs) in sessions.iter_mut().zip(streams) {
        for m in msgs {
            s.ingest(m, &mut ()).expect("ingest");
        }
    }
    for _ in 0..10 {
        let streams = local.step(&empty).expect("step settle illusions");
        for (s, msgs) in sessions.iter_mut().zip(streams) {
            for m in msgs {
                s.ingest(m, &mut ()).expect("ingest");
            }
        }
    }
    let seats: Vec<BotSeat> = (0..5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function MinionThink(u)
            if u == nil then return end
            assert(not u:IsCourier(), "Workshop MinionThink must never receive a courier")
            assert(u:IsMinion(), "every unit passed to MinionThink (including wards) must report IsMinion() == true")
            u:Action_AttackMove(GetAncient(GetOpposingTeam()):GetLocation())
        end
        "#,
    )
    .expect("bot_generic");
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .expect("team");
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    let courier_id = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(SlotId::of::<0>()))
        .expect("courier")
        .id;
    let courier_orders: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|o| o.unit_selector() == Some(courier_id))
        .collect();
    assert!(
        !courier_orders
            .iter()
            .any(|o| matches!(o.unit_order().cloned(), Some(Order::Attack { .. }))),
        "courier must never receive Attack orders from MinionThink: {courier_orders:?}"
    );
    assert!(
        courier_orders
            .iter()
            .any(|o| matches!(o.unit_order().cloned(), Some(Order::Cast { .. }))),
        "native CourierUsageThink must still cast courier delivery/stash order when MinionThink is defined: {courier_orders:?}"
    );
}

/// Finding [M5 & M8]: Native Workshop lane desires must expose `GetFarmLaneDesire == 0.25`
/// post-horn without `team_desires.lua`, a partial `team_desires.lua` must preserve native
/// baselines for omitted hooks, and `UpdateRoamDesire` must feed `GetRoamDesire`/`GetRoamTarget`.
#[test]
fn partial_team_desires_preserves_baselines_and_supports_farm_and_roam() {
    let heroes = [
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::ZEUS),
        (Team::Dire, HeroId::PUDGE),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::SNIPER),
    ];
    let (mut local, opening) = support::opening_heroes(&heroes, Vec::new(), DOTA_ID);
    let hero_ids: Vec<HeroId> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = sessions_from_opening(opening, &hero_ids);
    let horn = sessions[0].statics().metadata().rules.pregame_ticks.count();
    let empty: Vec<&[dotaoss_proto::OutgoingOrder]> = vec![&[]; 10];
    while local.tick() < horn + 30 {
        let streams = local.step(&empty).expect("step");
        for (s, msgs) in sessions.iter_mut().zip(streams) {
            for m in msgs {
                s.ingest(m, &mut ()).expect("ingest");
            }
        }
    }
    let seats: Vec<BotSeat> = (0..5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    // Part A: no team_desires.lua -> baseline push > 0, baseline farm == 0.25, roam == 0 / nil.
    let mut bank_no_td = ModuleBank::new(Limits::DEFAULT);
    bank_no_td.prepare_workshop();
    bank_no_td
        .insert(
            "bot_generic",
            br#"
            function Think()
                assert(GetPushLaneDesire(LANE_MID) > 0, "baseline push active")
                assert(GetFarmLaneDesire(LANE_TOP) == 0.25 and GetFarmLaneDesire(LANE_MID) == 0.25 and GetFarmLaneDesire(LANE_BOT) == 0.25,
                    "expected baseline farm == 0.25, got " .. tostring(GetFarmLaneDesire(LANE_MID)))
                assert(GetRoamDesire() == 0.0 and GetRoamTarget() == nil)
            end
            "#,
        )
        .unwrap();
    let mut lua_a = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .unwrap();
    lua_a.set_modules(bank_no_td).unwrap();
    lua_a.load_pack().unwrap();
    support::assert_ran_clean(&lua_a.think(&sessions[0]).unwrap());

    // Part B: partial team_desires.lua defining ONLY UpdateDefendLaneDesires + UpdateRoamDesire
    // must keep native baseline_push and baseline_farm intact while publishing defend + roam.
    let mut bank_partial = ModuleBank::new(Limits::DEFAULT);
    bank_partial.prepare_workshop();
    bank_partial
        .insert(
            "team_desires",
            br#"
            function UpdateDefendLaneDesires() return { 0.1, 0.2, 0.3 } end
            function UpdateRoamDesire() return { 0.5, GetTeamMember(1) } end
            "#,
        )
        .unwrap();
    bank_partial
        .insert(
            "bot_generic",
            br#"
            function Think()
                assert(GetDefendLaneDesire(LANE_MID) == 0.2)
                assert(GetPushLaneDesire(LANE_MID) > 0,
                    "baseline_push must survive partial team_desires.lua, got " .. tostring(GetPushLaneDesire(LANE_MID)))
                assert(GetFarmLaneDesire(LANE_MID) == 0.25,
                    "baseline_farm must survive partial team_desires.lua, got " .. tostring(GetFarmLaneDesire(LANE_MID)))
                assert(GetRoamDesire() == 0.5, "UpdateRoamDesire must populate GetRoamDesire")
                assert(GetRoamTarget() == GetTeamMember(1), "UpdateRoamDesire must populate GetRoamTarget")
            end
            "#,
        )
        .unwrap();
    let mut lua_b = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .unwrap();
    lua_b.set_modules(bank_partial).unwrap();
    lua_b.load_pack().unwrap();
    support::assert_ran_clean(&lua_b.think(&sessions[0]).unwrap());
}

/// Finding [M4]: On a stale unit handle, `GetUnitToUnitDistance*` and `GetUnitToLocationDistance*`
/// must return `0` (matching live Dota 7.42a), never the bogus ~9,000u distance to `(0,0,0)`.
#[test]
fn stale_distance_returns_dota_zero() {
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, opening) = support::opening_heroes_with_cheats(&heroes, Vec::new(), DOTA_ID);
    let mut sessions: Vec<BotSession> = opening
        .into_iter()
        .enumerate()
        .map(|(i, msgs)| {
            let ServerMsg::MatchStart { info } = &msgs[0] else {
                panic!("MatchStart");
            };
            let mut s = BotSession::seat(
                MatchStatic::new(info).unwrap(),
                SlotId::new(i as u8).expect("slot"),
                Some(HeroId::SHADOW_FIEND),
                SessionOptions {
                    forget_after_ticks: 0,
                    ..SessionOptions::default()
                },
            )
            .unwrap();
            for m in msgs.into_iter().skip(1) {
                s.ingest(m, &mut ()).expect("ingest");
            }
            s
        })
        .collect();
    let hero_pos = sessions[0].own_hero().unwrap().pos;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::SpawnUnit {
            unit: DemoUnit::LaneCreep {
                kind: dotaoss_proto::LaneCreepKind::MELEE,
                tier: CreepTier::Normal,
            },
            team: Team::Radiant,
            at: hero_pos,
        }],
    );
    let creep = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("spawned creep")
        .id;
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        local saved = nil
        function Think()
            local bot = GetBot()
            if saved == nil then
                local creeps = GetUnitList(UNIT_LIST_ALLIED_CREEPS)
                assert(#creeps > 0)
                saved = creeps[1]
            else
                assert(saved:IsNull())
                assert(GetUnitToUnitDistance(bot, saved) == 0)
                assert(GetUnitToUnitDistanceSqr(bot, saved) == 0)
                assert(GetUnitToLocationDistance(saved, Vector(1000, 0, 0)) == 0)
                assert(GetUnitToLocationDistanceSqr(saved, Vector(1000, 0, 0)) == 0)
            end
        end
        "#,
    )
    .unwrap();
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Destroy {
            target: Target::Unit(creep),
        }],
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
}

/// Finding [M8 & M9]: On Dire, `GetCourier(5..9)` must return `nil` while
/// `GetCourierForPlayer(5..9)` returns the matching Dire courier, `GLYPH_COOLDOWN == 360`,
/// `BOT_MODE_GANK` is absent, and `GetRoamDesire`/`GetRoamTarget` are registered.
#[test]
fn dire_get_courier_and_dota_globals_match_742a() {
    let heroes = [
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::ZEUS),
        (Team::Dire, HeroId::PUDGE),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::SNIPER),
    ];
    let (_local, opening) = support::opening_heroes(&heroes, Vec::new(), DOTA_ID);
    let hero_ids: Vec<HeroId> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = sessions_from_opening(opening, &hero_ids);
    let dire_seats: Vec<BotSeat> = (5..10)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function Think()
            if GetBot():GetPlayerID() ~= 5 then return end
            assert(GetNumCouriers() == 5)
            assert(GetCourier(0) ~= nil and GetCourier(4) ~= nil)
            assert(GetCourier(5) == nil and GetCourier(9) == nil,
                "GetCourier(5..9) must return nil on Dire, matching live Dota 7.42a")
            assert(GetCourierForPlayer(5) == GetCourier(0))
            assert(GetCourierForPlayer(9) == GetCourier(4))
            assert(GetCourierForPlayer(0) == nil, "enemy player courier must not be returned")
            assert(GLYPH_COOLDOWN == 360)
            assert(rawget(_G, "BOT_MODE_GANK") == nil, "fabricated BOT_MODE_GANK must be absent")
            assert(type(GetRoamDesire) == "function" and type(GetRoamTarget) == "function")
        end
        "#,
    )
    .unwrap();
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Dire,
        &dire_seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .unwrap();
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    support::assert_ran_clean(&lua.think(&sessions[5]).unwrap());
    let _ = &mut sessions;
}

/// Finding [H1 — Security/DoS]: `ActionImmediate_PurchaseItem` must plan purchases read-only
/// without cloning `Projection` per call and must price recipe expansion + stock checks so
/// spam stays tightly bounded in calls and CPU time.
#[test]
fn purchase_projection_stays_bounded_under_spam() {
    let heroes = [
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::ZEUS),
        (Team::Dire, HeroId::PUDGE),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::SNIPER),
    ];
    let (_local, opening) = support::opening_heroes(&heroes, Vec::new(), DOTA_ID);
    let hero_ids: Vec<HeroId> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = sessions_from_opening(opening, &hero_ids);
    let seats: Vec<BotSeat> = (0..5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function Think()
            local bot = GetBot()
            bot:ActionImmediate_PurchaseItem("item_branches")
            while true do
                bot:ActionImmediate_PurchaseItem("item_ultimate_scepter")
            end
        end
        "#,
    )
    .unwrap();
    let limits = Limits::DEFAULT
        .with_fuel_per_call(250_000)
        .with_fuel_per_tick(2_000_000);
    let mut lua =
        LuaTeam::new_with_initialization_fuel(Team::Radiant, &seats, limits, 4_000_000, KEYS, true)
            .unwrap();
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    let stats = turn.statistics.as_ref().expect("stats");
    let purchase_calls = stats
        .api
        .iter()
        .find(|e| e.name == "ActionImmediate_PurchaseItem")
        .map_or(0, |e| e.calls);
    eprintln!(
        "[DOS_PROBE_FIXED] purchase_calls={purchase_calls} cpu_ms={:.2} fuel={} (budget 2M)",
        stats.cpu_ns as f64 / 1e6,
        stats.fuel
    );
    assert!(
        purchase_calls <= 4500,
        "priced purchase checks must cap spam calls per tick, got {purchase_calls}"
    );
    let _ = &mut sessions;
}

/// Finding [L1]: `GetActualIncomingDamage` must accept `DAMAGE_TYPE_NONE` (0),
/// `DAMAGE_TYPE_ALL` (7), and `DAMAGE_TYPE_HP_REMOVAL` (8) while still rejecting unknown values.
#[test]
fn get_actual_incoming_damage_supports_all_damage_type_constants() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], DOTA_ID);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "dmg_types",
        br#"
        function Think()
            local b = GetBot()
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_PHYSICAL) > 0)
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_MAGICAL) > 0)
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_PURE) == 100)
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_NONE) == 0)
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_HP_REMOVAL) == 100)
            assert(b:GetActualIncomingDamage(100, DAMAGE_TYPE_ALL) == 100)
            assert(not pcall(b.GetActualIncomingDamage, b, 100, 99))
        end
        "#,
    )
    .unwrap();
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
}

/// Finding [M4]: When a cached enemy hero walks into Fog of War, Workshop mode must immediately
/// report `enemy:IsNull() == true` and `0` for distance queries, and raise "Invalid object passed
/// to X." from every other method, `IsAlive` and `CanBeSeen` included (live Dota 7.42a, Suite FoW3
/// and the round 3 probe that called them on a fogged handle).
#[test]
fn fow_enemy_hero_is_null_invalid_and_zero_distance_matching_dota_742a() {
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, opening) = support::opening_heroes_with_cheats(&heroes, Vec::new(), DOTA_ID);
    let mut sessions =
        sessions_from_opening(opening, &[HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND]);
    let rad_pos = sessions[0].own_hero().unwrap().pos;
    let dire_pos = sessions[1].own_hero().unwrap().pos;
    support::teleport(
        &mut local,
        &mut sessions,
        1,
        rad_pos + Vec2::from_ints(200, 0),
    );
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        local enemy = nil
        function Think()
            local bot = GetBot()
            if enemy == nil then
                local list = GetUnitList(UNIT_LIST_ENEMY_HEROES)
                assert(#list == 1, "expected 1 visible enemy")
                enemy = list[1]
                assert(not enemy:IsNull() and enemy:CanBeSeen() and enemy:IsAlive())
                assert(GetUnitToUnitDistance(bot, enemy) > 100)
            else
                assert(enemy:IsNull(), "FoW enemy must immediately report IsNull() == true")
                for _, method in ipairs({"CanBeSeen", "IsAlive"}) do
                    local ok, err = pcall(enemy[method], enemy)
                    assert(not ok and string.find(tostring(err), "Invalid object passed to " .. method .. ".", 1, true), method .. ": " .. tostring(err))
                end
                assert(GetUnitToUnitDistance(bot, enemy) == 0)
                assert(GetUnitToLocationDistance(enemy, Vector(1000, 0, 0)) == 0)
            end
        end
        "#,
    )
    .unwrap();
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
    support::teleport(&mut local, &mut sessions, 1, dire_pos);
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
}

/// Finding [H4 — Engine/BotSession]: When Chen dominates a ranged neutral creep (Harpy Scout)
/// and it attacks an enemy unit, its `ProjectileModel::Neutral(..)` attack missile on
/// `Team::Radiant` must ingest cleanly in both teams' `BotSession`s without error.
#[test]
fn dominated_ranged_neutral_projectile_ingests_cleanly_in_client_session() {
    let heroes = [
        (Team::Radiant, HeroId::CHEN),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, opening) = support::opening_heroes_with_cheats(&heroes, Vec::new(), DOTA_ID);
    let mut sessions = sessions_from_opening(opening, &[HeroId::CHEN, HeroId::SHADOW_FIEND]);
    // Stage Chen in open mid so Radiant's fountain turret does not kill the Dire melee creep.
    let chen_pos = support::OPEN_MID;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::Teleport { at: chen_pos },
            Cheat::SpawnUnit {
                unit: DemoUnit::Neutral {
                    id: dotaoss_core::NeutralKind::HarpyScout.id(),
                },
                team: Team::Neutral,
                at: chen_pos + Vec2::from_ints(150, 0),
            },
            Cheat::SpawnUnit {
                unit: DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: CreepTier::Normal,
                },
                team: Team::Dire,
                at: chen_pos + Vec2::from_ints(350, 0),
            },
        ],
    );
    let hp_slot = sessions[0]
        .own_hero()
        .unwrap()
        .abilities
        .iter()
        .position(|a| {
            dotaoss_core::ability_def(a.id).is_some_and(|d| d.key == "chen_holy_persuasion")
        })
        .expect("holy persuasion slot") as u8;
    let harpy_id = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepNeutral)
        .expect("harpy view")
        .id;
    let enemy_id = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("enemy creep")
        .id;
    let learn = crate::support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Learn {
            slot: dotaoss_proto::AbilitySlot::new(hp_slot).expect("slot"),
        }),
    );
    let cast = crate::support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Cast {
            slot: dotaoss_proto::AbilitySlot::new(hp_slot).expect("slot"),
            target: Target::Unit(harpy_id),
        }),
    );
    let mut saw_dominated_neutral_missile = false;
    for tick in 0..90 {
        let mut rad_orders = Vec::new();
        if tick == 0 {
            rad_orders.push(learn.clone());
        } else if tick == 1 {
            rad_orders.push(cast.clone());
        } else if tick == 20
            && let Ok(atk) = support::try_issue(
                &mut sessions[0],
                dotaoss_client_sdk::IssuedOrder::Unit {
                    unit: Some(harpy_id),
                    order: Order::Attack {
                        target: dotaoss_proto::AttackTarget::Unit(enemy_id),
                    },
                    queue: dotaoss_proto::QueueMode::Now,
                },
            )
        {
            rad_orders.push(atk);
        }
        let streams = local.step(&[&rad_orders, &[]]).expect("step");
        for (s, msgs) in sessions.iter_mut().zip(streams) {
            for m in msgs {
                s.ingest(m, &mut ())
                    .expect("dominated ranged neutral projectile must ingest cleanly");
            }
        }
        if sessions[0].current().is_some_and(|view| {
            view.projectiles.iter().any(|p| {
                p.team == Team::Radiant
                    && matches!(p.model, Some(ProjectileModel::Neutral(_)))
                    && p.source == Some(harpy_id)
            })
        }) {
            saw_dominated_neutral_missile = true;
        }
    }
    assert!(
        saw_dominated_neutral_missile,
        "expected dominated Harpy Scout to fire a Team::Radiant Neutral missile and ingest cleanly"
    );
}

/// Finding [M3 — Parity]: `CDOTABaseAbility_BotScript:IsToggle()` must exist and accurately
/// distinguish toggle abilities (e.g. Pudge Rot) from non-toggle abilities (e.g. Meat Hook).
#[test]
fn ability_is_toggle_matches_dota_742a() {
    let heroes = [
        (Team::Radiant, HeroId::PUDGE),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (_local, opening) = support::opening_heroes(&heroes, Vec::new(), DOTA_ID);
    let sessions = sessions_from_opening(opening, &[HeroId::PUDGE, HeroId::SHADOW_FIEND]);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::PUDGE);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "check_is_toggle",
        br#"
        function Think()
            local bot = GetBot()
            local hook = bot:GetAbilityByName("pudge_meat_hook")
            local rot = bot:GetAbilityByName("pudge_rot")
            assert(hook ~= nil and rot ~= nil)
            assert(type(rot.IsToggle) == "function")
            assert(rot:IsToggle() == true, "pudge_rot must report IsToggle() == true")
            assert(hook:IsToggle() == false, "pudge_meat_hook must report IsToggle() == false")
        end
        "#,
    )
    .unwrap();
    support::assert_ran_clean(&lua.think(&sessions[0]).unwrap());
}

/// Finding [M2 — MinionThink Overflow]: `MINION_BODIES` is raised to 32 and `driven_units`
/// only passes minions with a bound controller slot to `MinionThink`, preventing
/// `"action requires the active bot"` errors even when a hero owns >32 minions.
#[test]
fn minion_think_handles_many_minions_and_caps_overflow_without_active_bot_error() {
    let heroes = [
        (Team::Radiant, HeroId::BROODMOTHER),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, opening) = support::opening_heroes_with_cheats(&heroes, Vec::new(), DOTA_ID);
    let mut sessions = sessions_from_opening(opening, &[HeroId::BROODMOTHER, HeroId::SHADOW_FIEND]);
    let pos = sessions[0].own_hero().unwrap().pos;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::SpawnUnit {
            unit: DemoUnit::LaneCreep {
                kind: dotaoss_proto::LaneCreepKind::MELEE,
                tier: CreepTier::Normal,
            },
            team: Team::Radiant,
            at: pos + Vec2::from_ints(100, 0),
        }],
    );
    let template = sessions[0]
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("template creep")
        .clone();
    // Present 36 owned minions in view (exceeding even the raised MINION_BODIES = 32 cap).
    support::advance(&mut sessions[0], |view| {
        view.units.retain(|u| u.id != template.id);
        for i in 0..36u32 {
            let mut m = template.clone();
            m.id = dotaoss_proto::EntityId::new(50_000 + i, 1);
            m.pos = pos + Vec2::from_ints(100 + (i as i32) * 15, 0);
            m.owner = Some(SlotId::of::<0>());
            view.units.push(m);
        }
        view.units.sort_by_key(|u| u.id);
    });
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function MinionThink(u)
            if u == nil then return end
            assert(not u:IsCourier())
            u:Action_AttackMove(GetAncient(GetOpposingTeam()):GetLocation())
        end
        "#,
    )
    .unwrap();
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::BROODMOTHER);
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    let minion_attack_orders = turn.bots[0]
        .orders
        .iter()
        .filter(|o| {
            o.unit_selector().is_some()
                && matches!(o.unit_order().cloned(), Some(Order::Attack { .. }))
        })
        .count();
    assert_eq!(
        minion_attack_orders, 32,
        "all 32 bound minion controllers must receive orders cleanly with zero overflow errors"
    );
}

// ---------------------------------------------------------------------------
// Deep 5v5 match forensic auditor helper
// ---------------------------------------------------------------------------

#[cfg(feature = "native")]
fn run_deep_audit(label: &str, rad_dir: &Path, dire_dir: &Path, max_ticks: u32, seed: u64) {
    let limits = SCRIPT_LIMITS
        .with_fuel_per_call(250_000)
        .with_fuel_per_tick(2_000_000);
    let init_fuel = 4_000_000;

    let rad_bank = dotaoss_lua::native::load_modules(rad_dir, None, limits).expect("load rad");
    let dire_bank = dotaoss_lua::native::load_modules(dire_dir, None, limits).expect("load dire");

    // Draft picks using hero_selection.lua if present, else default varied lineup
    let fallback_picks = [
        HeroId::SVEN,
        HeroId::LINA,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::AXE,
        HeroId::ZEUS,
        HeroId::PUDGE,
        HeroId::SHADOW_FIEND,
        HeroId::JUGGERNAUT,
        HeroId::LION,
        HeroId::SNIPER,
    ];
    let mut lobby_slots: Vec<LobbySlot> = (0..10)
        .map(|i| LobbySlot {
            slot: SlotId::new(i as u8).expect("slot"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            name: format!("bot{i}"),
            role: Some(Role::Bot),
            hero: None,
            ready: false,
        })
        .collect();
    let all_heroes: Vec<HeroId> = dotaoss_core::HEROES.iter().map(|h| h.id).collect();

    let draft_side = |team: Team, bank: ModuleBank, slots: &mut [LobbySlot]| -> Vec<HeroId> {
        let base = if team == Team::Radiant { 0 } else { 5 };
        let seats: Vec<BotSeat> = (base..base + 5)
            .map(|i| BotSeat {
                slot: SlotId::new(i as u8).expect("slot"),
                hero: fallback_picks[i],
            })
            .collect();
        let lobby = Lobby {
            slots: slots.to_vec(),
            heroes: all_heroes.clone(),
            same_heroes: false,
            pick: dotaoss_proto::PickPhase::Selecting {
                left: dotaoss_proto::GameSpan::from_millis(75_000),
            },
            ..Lobby::default()
        };
        let mut config = dotaoss_lua::native::NativeConfig::new(
            team,
            seats,
            Keys {
                hash: [17, 19],
                random: seed,
            },
        );
        config.hero_selection = dotaoss_lua::native::HeroSelection::Pack;
        config.selection_lobby = Some((DOTA_ID, RulePreset::Default, lobby));
        config.think_timeout = std::time::Duration::from_secs(10);
        let chosen: Vec<HeroId> = match dotaoss_lua::native::NativeTeam::new(config, bank) {
            Ok(nt) => nt.seats().iter().map(|s| s.hero).collect(),
            Err(_) => (base..base + 5).map(|i| fallback_picks[i]).collect(),
        };
        for (i, &hero) in chosen.iter().enumerate() {
            slots[base + i].hero = Some(hero);
            slots[base + i].ready = true;
        }
        chosen
    };

    let rad_heroes = draft_side(
        Team::Radiant,
        dotaoss_lua::native::load_modules(rad_dir, None, limits).unwrap(),
        &mut lobby_slots,
    );
    let dire_heroes = draft_side(
        Team::Dire,
        dotaoss_lua::native::load_modules(dire_dir, None, limits).unwrap(),
        &mut lobby_slots,
    );

    let picks: Vec<Pick> = (0..10)
        .map(|i| Pick {
            slot: SlotId::new(i as u8).expect("slot"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            hero: if i < 5 {
                rad_heroes[i]
            } else {
                dire_heroes[i - 5]
            },
        })
        .collect();

    let mut master_key = [0u8; 32];
    master_key[..8].copy_from_slice(&seed.to_le_bytes());
    let cfg = MatchConfig {
        match_id: 1,
        master_key,
        stream: 1,
        picks: picks.clone(),
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: true, // Enable neutral items to audit neutral slots too!
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (mut local, opening) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("match");
    let hero_ids: Vec<HeroId> = picks.iter().map(|p| p.hero).collect();
    let mut sessions = sessions_from_opening(opening, &hero_ids);

    let make_team = |team: Team, bank: ModuleBank| -> LuaTeam {
        let base = if team == Team::Radiant { 0 } else { 5 };
        let seats: Vec<BotSeat> = (base..base + 5)
            .map(|i| BotSeat {
                slot: SlotId::new(i as u8).expect("slot"),
                hero: picks[i].hero,
            })
            .collect();
        let mut lua = LuaTeam::new_with_initialization_fuel(
            team,
            &seats,
            limits,
            init_fuel,
            Keys {
                hash: [17, 19],
                random: seed,
            },
            true, // measured!
        )
        .unwrap();
        lua.set_modules(bank).unwrap();
        lua.load_pack().unwrap();
        lua
    };
    let mut teams = [
        make_team(Team::Radiant, rad_bank),
        make_team(Team::Dire, dire_bank),
    ];

    // Forensic counters
    let horn = sessions[0].statics().metadata().rules.pregame_ticks;
    let map = dotaoss_core::map_of(DOTA_ID);

    let mut order_counts = [BTreeMap::<&'static str, u64>::new(), BTreeMap::new()];
    let mut minion_orders_by_kind = [BTreeMap::<String, u64>::new(), BTreeMap::new()];
    let mut rejected = [BTreeMap::<String, u64>::new(), BTreeMap::new()];
    let mut failures = [BTreeMap::<String, u64>::new(), BTreeMap::new()];
    let mut ability_casts = [0u64; 2];
    let mut item_uses = [0u64; 2];
    let mut items_bought = [0u64; 2];
    let mut runes_taken = [0u64; 2];
    let mut buybacks = [0u64; 2];
    let mut glyphs = [0u64; 2];
    let mut teleports = [0u64; 2];
    let mut courier_deaths = [0u64; 2];
    let mut courier_deliveries = [0u64; 2];
    let mut courier_secret_visits = [0u64; 2];
    let mut courier_attack_orders = [0u64; 2];
    let mut tower_dive_deaths = [0u64; 2];
    let mut invuln_attack_orders = [0u64; 2];
    let mut capture_ns_samples = [Vec::<u64>::new(), Vec::new()];
    let mut cpu_ns_samples = [Vec::<u64>::new(), Vec::new()];
    let mut fuel_max = [0u64; 2];
    let mut max_summons_seen = [0usize; 2];

    // Per-seat stuck/oscillation tracking (sampled every 150 ticks = 5s)
    let mut last_pos = [None::<Vec2>; 10];
    let mut stuck_windows = [0u32; 10];
    let mut prev_courier_carrying = [false; 10];
    let mut courier_at_secret_prev = [false; 10];

    let mut step_orders_buf: Vec<Vec<dotaoss_proto::OutgoingOrder>> = vec![Vec::new(); 10];

    for tick in 0..max_ticks {
        if local.victor().is_some() {
            break;
        }

        // Run both teams
        for side in 0..2 {
            let base = side * 5;
            let turn = teams[side].think(&sessions[base]).expect("think");
            if let Some(st) = &turn.statistics {
                capture_ns_samples[side].push(st.capture_ns);
                cpu_ns_samples[side].push(st.cpu_ns);
                fuel_max[side] = fuel_max[side].max(st.fuel);
            }
            for fail in &turn.failures {
                let msg = fail.error.to_string();
                let short: String = msg.chars().take(90).collect();
                *failures[side].entry(short).or_default() += 1;
            }
            {
                let view = sessions[base].current().unwrap();
                for bot in &turn.bots {
                    for issued in &bot.orders {
                        let tag = match issued {
                            dotaoss_client_sdk::IssuedOrder::Unit { order, .. } => match order {
                                Order::Move { .. } => "Move",
                                Order::Attack { .. } => "Attack",
                                Order::Cast { .. } => "Cast",
                                Order::Use { .. } => "Use",
                                Order::Buy { .. } => "Buy",
                                Order::Sell { .. } => "Sell",
                                Order::Learn { .. } => "Learn",
                                Order::LearnTalent { .. } => "LearnTalent",
                                Order::Take { .. } => "Take",
                                Order::Put { .. } => "Put",
                                _ => "Other",
                            },
                            dotaoss_client_sdk::IssuedOrder::Seat(
                                dotaoss_proto::SeatOrder::Buyback,
                            ) => {
                                buybacks[side] += 1;
                                "Buyback"
                            }
                            dotaoss_client_sdk::IssuedOrder::Seat(
                                dotaoss_proto::SeatOrder::Glyph,
                            ) => {
                                glyphs[side] += 1;
                                "Glyph"
                            }
                            dotaoss_client_sdk::IssuedOrder::Seat(_)
                            | dotaoss_client_sdk::IssuedOrder::Cheat { .. } => "Other",
                        };
                        *order_counts[side].entry(tag).or_default() += 1;
                        if let Some(Order::Attack {
                            target: dotaoss_proto::AttackTarget::Unit(tid),
                        }) = issued.unit_order()
                            && let Some(u) = view.units.iter().find(|u| u.id == *tid)
                            && u.statuses.bits & StatusFlags::INVULNERABLE != 0
                        {
                            invuln_attack_orders[side] += 1;
                        }
                        if let Some(uid) = issued.unit_selector()
                            && let Some(u) = view.units.iter().find(|u| u.id == uid)
                        {
                            if u.kind == UnitKind::Courier {
                                if matches!(issued.unit_order(), Some(Order::Attack { .. })) {
                                    courier_attack_orders[side] += 1;
                                }
                            } else {
                                let kname = format!("{:?}", u.kind);
                                *minion_orders_by_kind[side].entry(kname).or_default() += 1;
                            }
                        }
                    }
                }
            }
            for (local_idx, bot) in turn.bots.into_iter().enumerate() {
                let seat = base + local_idx;
                step_orders_buf[seat].clear();
                for issued in bot.orders {
                    // Deduplicate like native::delivery
                    let retained_body = sessions[seat]
                        .own_player()
                        .is_some_and(|p| p.unit.is_some());
                    let bodiless = sessions[seat].own_hero().is_none()
                        && issued.unit_selector().is_none()
                        && issued
                            .unit_order()
                            .is_some_and(|o| dotaoss_core::order_waits_for_hero(o, retained_body));
                    if !bodiless
                        && !sessions[seat].ledger().repeats(issued.clone())
                        && let Ok(out) = support::try_issue(&mut sessions[seat], issued)
                    {
                        step_orders_buf[seat].push(out);
                    }
                }
                let _ = sessions[seat].end_turn();
            }
        }

        // Snapshot unit metadata before step to classify deaths & deliveries
        let courier_ids: Vec<(usize, EntityId, bool, bool)> = (0..10)
            .filter_map(|seat| {
                let side = seat / 5;
                let view = sessions[side * 5].current()?;
                let c = view.units.iter().find(|u| {
                    u.kind == UnitKind::Courier
                        && u.owner == Some(SlotId::new(seat as u8).expect("slot"))
                })?;
                let carrying = c.items.iter().any(Option::is_some);
                let at_sec = map
                    .secret_shops
                    .iter()
                    .any(|s| dotaoss_core::shop_zone_touches(s.corners, c.pos, c.bound));
                Some((seat, c.id, carrying, at_sec))
            })
            .collect();
        for &(seat, _, carrying, at_sec) in &courier_ids {
            let side = seat / 5;
            if prev_courier_carrying[seat] && !carrying {
                // Verify courier is still alive (delivery rather than death)
                if let Some(view) = sessions[side * 5].current()
                    && view.units.iter().any(|u| {
                        u.kind == UnitKind::Courier
                            && u.owner == Some(SlotId::new(seat as u8).expect("slot"))
                            && u.hp > 0
                    })
                {
                    courier_deliveries[side] += 1;
                }
            }
            if at_sec && !courier_at_secret_prev[seat] {
                courier_secret_visits[side] += 1;
            }
            prev_courier_carrying[seat] = carrying;
            courier_at_secret_prev[seat] = at_sec;
        }

        // Periodic stuck check every 600 ticks (20s) post-horn
        if tick > horn.count() + 600 && tick % 600 == 0 {
            for side in 0..2 {
                let view = sessions[side * 5].current().unwrap();
                let summons = view
                    .units
                    .iter()
                    .filter(|u| {
                        u.team == if side == 0 { Team::Radiant } else { Team::Dire }
                            && u.owner.is_some()
                            && u.kind != UnitKind::Courier
                            && (u.kind != UnitKind::Hero
                                || u.effects
                                    .iter()
                                    .any(|e| e.id == dotaoss_proto::EffectId::ILLUSION))
                    })
                    .count();
                max_summons_seen[side] = max_summons_seen[side].max(summons);
                for seat in side * 5..side * 5 + 5 {
                    let hero = view
                        .players
                        .iter()
                        .find(|p| p.slot == SlotId::new(seat as u8).expect("slot"))
                        .and_then(|p| {
                            if !p.respawn_left.is_zero() {
                                return None;
                            }
                            view.units.iter().find(|u| Some(u.id) == p.unit)
                        });
                    if let Some(h) = hero {
                        if h.statuses.bits & StatusFlags::CHANNELLING == 0 {
                            if let Some(prev) = last_pos[seat]
                                && h.pos.within(prev, Fixed::from_int(150))
                            {
                                stuck_windows[seat] += 1;
                            }
                            last_pos[seat] = Some(h.pos);
                        }
                    } else {
                        last_pos[seat] = None;
                    }
                }
            }
        }

        // Mid-match 12.5m post-horn snapshot (directly comparable to live Dota 7.42a 12.5m run)
        if tick == horn.count() + 22_500 {
            let st12 = local.stats();
            let (rk, rd, rlh, rnw): (u32, u32, u32, i64) = (0..5).fold((0, 0, 0, 0), |a, i| {
                let s = &st12.slots[i];
                (
                    a.0 + u32::from(s.kills),
                    a.1 + u32::from(s.deaths),
                    a.2 + u32::from(s.last_hits),
                    a.3 + i64::from(s.current_net_worth),
                )
            });
            let (dk, dd, dlh, dnw): (u32, u32, u32, i64) = (5..10).fold((0, 0, 0, 0), |a, i| {
                let s = &st12.slots[i];
                (
                    a.0 + u32::from(s.kills),
                    a.1 + u32::from(s.deaths),
                    a.2 + u32::from(s.last_hits),
                    a.3 + i64::from(s.current_net_worth),
                )
            });
            eprintln!(
                "  [12.5m SNAPSHOT {label}] R: K/D={rk}/{rd} LH={rlh} NW={rnw} casts={} deliv={} cour_die={} | D: K/D={dk}/{dd} LH={dlh} NW={dnw} casts={} deliv={} cour_die={}",
                ability_casts[0],
                courier_deliveries[0],
                courier_deaths[0],
                ability_casts[1],
                courier_deliveries[1],
                courier_deaths[1],
            );
        }

        // Step world
        let refs: Vec<&[dotaoss_proto::OutgoingOrder]> =
            step_orders_buf.iter().map(Vec::as_slice).collect();
        let step = local.step_with_facts(&refs).expect("step");

        // Inspect authoritative step events
        for ev in &step.events {
            if let GameEvent::ItemUsed {
                caster: Some(c),
                item,
                ..
            } = ev
            {
                for side in 0..2 {
                    if sessions[side * 5].current().unwrap().units.iter().any(|u| {
                        u.id == *c && u.team == if side == 0 { Team::Radiant } else { Team::Dire }
                    }) {
                        item_uses[side] += 1;
                        let iname = dotaoss_core::item_def(*item)
                            .map_or("?", |d| d.key.trim_start_matches("item_"));
                        *order_counts[side].entry(iname).or_default() += 1;
                    }
                }
            }
            if let GameEvent::Fact { kind, .. } = ev {
                match kind {
                    EventKind::AbilityCast {
                        caster, ability, ..
                    } => {
                        for side in 0..2 {
                            if sessions[side * 5].current().unwrap().units.iter().any(|u| {
                                u.id == *caster
                                    && u.kind == UnitKind::Hero
                                    && u.team == if side == 0 { Team::Radiant } else { Team::Dire }
                            }) {
                                ability_casts[side] += 1;
                                let aname =
                                    dotaoss_core::ability_def(*ability).map_or("?", |d| d.key);
                                *order_counts[side].entry(aname).or_default() += 1;
                            }
                        }
                    }
                    EventKind::ItemUsed {
                        caster: Some(c), ..
                    } => {
                        for side in 0..2 {
                            if sessions[side * 5].current().unwrap().units.iter().any(|u| {
                                u.id == *c
                                    && u.team == if side == 0 { Team::Radiant } else { Team::Dire }
                            }) {
                                item_uses[side] += 1;
                            }
                        }
                    }
                    EventKind::ItemBought { slot, .. } => {
                        items_bought[usize::from(slot.index()) / 5] += 1;
                    }
                    EventKind::RuneActivated { unit, .. } => {
                        for side in 0..2 {
                            if sessions[side * 5]
                                .current()
                                .unwrap()
                                .players
                                .iter()
                                .any(|p| {
                                    p.unit == Some(*unit) && usize::from(p.slot.index()) / 5 == side
                                })
                            {
                                runes_taken[side] += 1;
                            }
                        }
                    }
                    EventKind::Teleported { slot, landed: true } => {
                        teleports[usize::from(slot.index()) / 5] += 1;
                    }
                    EventKind::Died { unit, .. } => {
                        for &(seat, cid, _, _) in &courier_ids {
                            if cid == *unit {
                                courier_deaths[seat / 5] += 1;
                            }
                        }
                        // Check tower-dive hero deaths (died near enemy tower with 0 allied creeps)
                        for side in 0..2 {
                            let view = sessions[side * 5].current().unwrap();
                            let own_team = if side == 0 { Team::Radiant } else { Team::Dire };
                            if let Some(h) = view.units.iter().find(|u| {
                                u.id == *unit && u.kind == UnitKind::Hero && u.team == own_team
                            }) {
                                let near_enemy_tower = view.units.iter().find(|t| {
                                    t.kind == UnitKind::Tower
                                        && t.team != own_team
                                        && t.team != Team::Neutral
                                        && t.hp > 0
                                        && h.pos.within(t.pos, Fixed::from_int(850))
                                });
                                if let Some(tower) = near_enemy_tower {
                                    let creeps_near = view.units.iter().any(|c| {
                                        c.team == own_team
                                            && c.hp > 0
                                            && dotaoss_core::kind_def(c.kind).lane_creep
                                            && c.pos.within(tower.pos, Fixed::from_int(850))
                                    });
                                    if !creeps_near {
                                        tower_dive_deaths[side] += 1;
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Ingest streams & count rejected orders
        for (seat, (session, msgs)) in sessions.iter_mut().zip(step.streams).enumerate() {
            let side = seat / 5;
            for msg in msgs {
                if let ServerMsg::OrderRejected { reason, .. } = &msg {
                    *rejected[side].entry(format!("{reason:?}")).or_default() += 1;
                }
                session.ingest(msg, &mut ()).expect("ingest");
            }
        }
    }

    // Print comprehensive forensic summary!
    let stats = local.stats();
    let game_min = local.tick().saturating_sub(horn.count()) as f64 / 1800.0;
    eprintln!("\n======================================================================");
    eprintln!(
        "DEEP AUDIT [{label}] ticks={} ({game_min:.2}m) victor={:?}",
        local.tick(),
        local.victor()
    );
    for side in 0..2 {
        let sname = if side == 0 { "RADIANT" } else { "DIRE" };
        let view = sessions[side * 5].current().unwrap();
        let mut cap = capture_ns_samples[side].clone();
        let mut cpu = cpu_ns_samples[side].clone();
        cap.sort_unstable();
        cpu.sort_unstable();
        let p50 = |v: &[u64]| v.get(v.len() / 2).copied().unwrap_or(0) as f64 / 1e3;
        let p99 = |v: &[u64]| v.get(v.len() * 99 / 100).copied().unwrap_or(0) as f64 / 1e3;
        eprintln!(
            "  {sname}: casts={} item_uses={} bought={} runes={} tp={} glyph={} bb={} cour_deliv={} cour_sec={} cour_die={} cour_atk={} tower_dive_die={} invuln_atk={} max_summons={} fuel_max={} cap_us(p50={:.0},p99={:.0}) cpu_us(p50={:.0},p99={:.0})",
            ability_casts[side],
            item_uses[side],
            items_bought[side],
            runes_taken[side],
            teleports[side],
            glyphs[side],
            buybacks[side],
            courier_deliveries[side],
            courier_secret_visits[side],
            courier_deaths[side],
            courier_attack_orders[side],
            tower_dive_deaths[side],
            invuln_attack_orders[side],
            max_summons_seen[side],
            fuel_max[side],
            p50(&cap),
            p99(&cap),
            p50(&cpu),
            p99(&cpu),
        );
        eprintln!("    orders={:?}", order_counts[side]);
        if !minion_orders_by_kind[side].is_empty() {
            eprintln!("    minion_orders={:?}", minion_orders_by_kind[side]);
        }
        if !rejected[side].is_empty() {
            eprintln!("    REJECTED={:?}", rejected[side]);
        }
        if !failures[side].is_empty() {
            eprintln!("    LUA_FAILURES={:?}", failures[side]);
        }
        for seat in side * 5..side * 5 + 5 {
            let ss = &stats.slots[seat];
            let p = view
                .players
                .iter()
                .find(|p| p.slot == SlotId::new(seat as u8).expect("slot"))
                .unwrap();
            let hname = dotaoss_core::hero_def(p.hero)
                .map_or("?", |d| d.key)
                .trim_start_matches("npc_dota_hero_");
            let u = p.unit.and_then(|id| view.units.iter().find(|u| u.id == id));
            let items: Vec<&str> = u
                .map(|u| u.items.as_slice())
                .or_else(|| p.kit().map(|k| k.items.as_slice()))
                .map(|slice| {
                    slice
                        .iter()
                        .flatten()
                        .filter_map(|it| {
                            dotaoss_core::item_def(it.id).map(|d| d.key.trim_start_matches("item_"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let stash: Vec<&str> = p
                .stash()
                .unwrap_or(&[])
                .iter()
                .flatten()
                .filter_map(|it| {
                    dotaoss_core::item_def(it.id).map(|d| d.key.trim_start_matches("item_"))
                })
                .collect();
            let ab_lvls: u32 = u
                .map(|u| u.abilities.as_slice())
                .or_else(|| p.kit().map(|k| k.abilities.as_slice()))
                .map(|slice| slice.iter().filter_map(|a| a.level).map(u32::from).sum())
                .unwrap_or(0);
            let talents_learned: u32 = view
                .talents
                .iter()
                .find(|t| t.slot == SlotId::new(seat as u8).expect("slot"))
                .map_or(0, |t| t.learned.bits.count_ones());
            let scep = u.is_some_and(|u| u.upgrades.scepter)
                || p.upgrades().is_some_and(|up| up.scepter_blessing);
            let shard = p.upgrades().is_some_and(|u| u.shard);
            let neut = sessions[seat]
                .neutral_item_view(SlotId::new(seat as u8).expect("slot"))
                .and_then(|it| dotaoss_core::item_def(it.id))
                .map_or("-", |d| d.key.trim_start_matches("item_"));
            eprintln!(
                "    p{seat}({hname:15}) L{:2} ab={ab_lvls:2} tal={talents_learned} K/D/A={}/{}/{} LH={} HD={} BD={} NW={} gold={} stuck20s={} scep={} shard={} neut={neut} inv={items:?} stash={stash:?}",
                p.level,
                ss.kills,
                ss.deaths,
                ss.assists,
                ss.last_hits,
                ss.hero_damage,
                ss.structure_damage,
                ss.current_net_worth,
                p.gold().unwrap_or(0),
                stuck_windows[seat],
                scep,
                shard,
            );
        }
    }
    let _ = RejectReason::HeroAlive;
    let _ = ItemSlot::NEUTRAL;
    let _ = MatchStatic::new;
}
