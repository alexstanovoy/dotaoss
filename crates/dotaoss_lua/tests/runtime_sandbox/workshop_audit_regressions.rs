use crate::support;
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{HeroId, MapId, Order, RulePreset, SlotId, Team, UnitKind};

const KEYS: Keys = support::DEFAULT_KEYS;

#[test]
fn get_location_along_lane_matches_team_orientation_and_round_trips_for_both_sides() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    for (slot, session) in sessions.iter().enumerate() {
        let slot = SlotId::new(slot as u8).expect("slot");
        let mut lua = support::default_team(session.team(), slot, HeroId::SHADOW_FIEND);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "lane_orientation",
            br#"
            function Think()
                local ownBase = GetAncient(GetTeam()):GetLocation()
                local enemyBase = GetAncient(GetOpposingTeam()):GetLocation()
                for _, lane in ipairs({LANE_TOP, LANE_MID, LANE_BOT}) do
                    local nearHome = GetLocationAlongLane(lane, 0.25)
                    local nearEnemy = GetLocationAlongLane(lane, 0.75)
                    assert((nearHome - ownBase):Length2D() < (nearHome - enemyBase):Length2D(),
                        "0.25 along lane must lie closer to own base")
                    assert((nearEnemy - enemyBase):Length2D() < (nearEnemy - ownBase):Length2D(),
                        "0.75 along lane must lie closer to enemy base")
                    local roundTrip = GetAmountAlongLane(lane, nearHome).amount
                    assert(math.abs(roundTrip - 0.25) < 0.02,
                        "GetAmountAlongLane must round-trip GetLocationAlongLane: " .. tostring(roundTrip))
                end
            end
            "#,
        )
        .expect("script");
        let turn = lua.think(session).expect("turn");
        support::assert_ran_clean(&turn);
    }
}

#[test]
fn failing_bot_generic_initializer_does_not_paralyze_mode_scripts() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            b"local missing = require(GetScriptDirectory() .. '/no_such_module')\nfunction MinionThink(u) end",
        )
        .expect("bot_generic");
    modules
        .insert(
            "mode_laning_generic",
            br#"
            function GetDesire() return 0.9 end
            function Think() GetBot():Action_MoveToLocation(Vector(100, 200, 0)) end
            "#,
        )
        .expect("mode_laning_generic");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    assert!(
        !turn.failures.is_empty(),
        "broken bot_generic load failure must still be reported"
    );
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. }))),
        "mode_laning_generic must still execute when minion-only bot_generic fails to initialize"
    );
}

#[test]
fn update_farm_lane_desires_updates_get_farm_lane_desire() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "team_desires",
            b"function UpdateFarmLaneDesires() return { 0.2, 0.5, 0.8 } end",
        )
        .expect("team desires");
    modules
        .insert(
            "bot_generic",
            br#"
            function Think()
                assert(GetFarmLaneDesire(LANE_TOP) == 0.2)
                assert(GetFarmLaneDesire(LANE_MID) == 0.5)
                assert(GetFarmLaneDesire(LANE_BOT) == 0.8)
                assert(GetFarmLaneDesire(LANE_NONE) == 0.0)
            end
            "#,
        )
        .expect("script");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
}

#[test]
fn checking_all_six_rune_spots_uses_precomputed_sight_without_exhausting_call_fuel() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let limits = Limits::DEFAULT
        .with_fuel_per_call(50_000)
        .with_fuel_per_tick(100_000);
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        limits.fuel_per_call,
        KEYS,
        true,
    )
    .expect("team");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "check_runes",
        br#"
        function Think()
            for r = 0, 5 do
                local st = GetRuneStatus(r)
                assert(st == RUNE_STATUS_UNKNOWN or st == RUNE_STATUS_MISSING or st == RUNE_STATUS_AVAILABLE)
            end
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    let fuel = turn.statistics.expect("statistics").fuel;
    assert!(
        fuel < 10_000,
        "checking 6 rune spots should use precomputed visibility, spent {fuel} fuel"
    );
}

#[test]
fn full_map_workshop_defaults_retreat_at_low_hp_and_attack_enemy_structures_when_pushing() {
    let (_, mut sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "team_desires",
            b"function UpdatePushLaneDesires() return { 0.0, 0.85, 0.0 } end",
        )
        .expect("team_desires");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");

    // Post-horn snapshot: place Radiant hero next to Dire mid T1 with 2 allied lane creeps tanking.
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = dotaoss_proto::Tick::new(
        sessions[0].statics().metadata().rules.pregame_ticks.count() + 600,
    );
    view.clock.game = 600;
    assert_eq!(
        sessions[0].statics().metadata().rules.preset,
        RulePreset::Default
    );
    let own = sessions[0].own_hero().expect("hero").id;
    let dire_t1 = view
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && u.pos
                    == dotaoss_core::map_of(MapId(0))
                        .dire_towers
                        .iter()
                        .find(|&&(lane, tier, _)| {
                            lane == dotaoss_core::rules::LANE_MID && tier == 1
                        })
                        .unwrap()
                        .2
        })
        .expect("dire mid t1")
        .clone();
    let hero = view.units.iter_mut().find(|u| u.id == own).expect("hero");
    hero.pos = dotaoss_core::point_along(
        dire_t1.pos,
        dotaoss_core::fountain_pos(dotaoss_core::map_of(MapId(0)), Team::Radiant),
        dotaoss_proto::Fixed::from_int(300),
    );
    hero.hp = hero.max_hp;
    let hero_template = hero.clone();
    for extra in 0..2u32 {
        let mut creep = hero_template.clone();
        creep.id = dotaoss_proto::EntityId::new(90_000 + extra, 1);
        creep.kind = UnitKind::CreepMelee;
        creep.hero = None;
        creep.owner = None;
        creep.pos = dire_t1.pos;
        view.units.push(creep);
    }
    support::ingest_tick(&mut sessions[0], view.clone(), Vec::new());

    let push_turn = lua.think(&sessions[0]).expect("push turn");
    support::assert_ran_clean(&push_turn);
    assert!(
        push_turn.bots[0]
            .orders
            .iter()
            .any(|order| order.unit_order()
                == Some(&Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(dire_t1.id),
                })),
        "native 5v5 workshop push mode must attack enemy structures when creeps tank: {:?}",
        push_turn.bots[0].orders
    );

    // Drop HP below 25% and advance past arbitration interval: must retreat toward Radiant fountain.
    let mut low_view = view;
    low_view.tick = low_view.tick.saturating_add(dotaoss_proto::Ticks::new(20));
    low_view.clock.game += 20;
    let hero = low_view
        .units
        .iter_mut()
        .find(|u| u.id == own)
        .expect("hero");
    hero.hp = (hero.max_hp / 5).max(1);
    support::ingest_tick(&mut sessions[0], low_view, Vec::new());

    let retreat_turn = lua.think(&sessions[0]).expect("retreat turn");
    support::assert_ran_clean(&retreat_turn);
    assert!(
        retreat_turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. }))),
        "native 5v5 workshop retreat mode must move home at low HP: {:?}",
        retreat_turn.bots[0].orders
    );
}

#[test]
fn visibility_bitgrid_makes_location_and_radius_visibility_o1_within_tight_call_budget() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let limits = Limits::DEFAULT
        .with_fuel_per_call(50_000)
        .with_fuel_per_tick(100_000);
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        limits.fuel_per_call,
        KEYS,
        true,
    )
    .expect("team");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "visibility_o1",
        br#"
        function Think()
            local me = GetBot():GetLocation()
            local enemyFountain = GetShopLocation(TEAM_DIRE, SHOP_HOME)
            for i = 1, 20 do
                assert(IsLocationVisible(me))
                assert(not IsLocationVisible(enemyFountain))
            end
            for i = 1, 5 do
                assert(IsRadiusVisible(me, 200))
                assert(not IsRadiusVisible(enemyFountain, 200))
            end
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    let fuel = turn.statistics.expect("statistics").fuel;
    assert!(
        fuel < 15_000,
        "40 IsLocationVisible + 10 IsRadiusVisible calls must stay cheap via bitgrid, spent {fuel}"
    );
}

#[test]
fn per_seat_fuel_fairness_prevents_runaway_seat_zero_from_starving_teammates() {
    let roster = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::AXE),
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::PUDGE),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::LION),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::VIPER),
        (Team::Radiant, HeroId::LUNA),
        (Team::Dire, HeroId::DROW_RANGER),
    ];
    let (_, opening) = support::opening_heroes(&roster, vec![], MapId(0));
    let heroes: Vec<_> = roster.iter().map(|&(_, hero)| hero).collect();
    let sessions = support::sessions(opening, &heroes);
    let seats: Vec<_> = roster
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Radiant)
        .map(|(slot, &(_, hero))| BotSeat {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero,
        })
        .collect();
    let limits = Limits::DEFAULT
        .with_fuel_per_call(250_000)
        .with_fuel_per_tick(800_000);
    let mut lua =
        LuaTeam::new_with_initialization_fuel(Team::Radiant, &seats, limits, 1_000_000, KEYS, true)
            .expect("team");
    // Seat 0 tries to burn 4 x 250k = 1M fuel across four hooks (> 800k team tick cap).
    lua.add_script(
        seats[0].slot,
        ScriptKind::Takeover,
        "hog_think",
        b"function Think() while true do end end",
    )
    .expect("hog think");
    lua.add_script(
        seats[0].slot,
        ScriptKind::AbilityItemUsage,
        "hog_usage",
        b"function AbilityUsageThink() while true do end end function ItemUsageThink() while true do end end",
    )
    .expect("hog usage");
    lua.add_script(
        seats[0].slot,
        ScriptKind::ItemPurchase,
        "hog_buy",
        b"function ItemPurchaseThink() while true do end end",
    )
    .expect("hog buy");
    for seat in &seats[1..] {
        lua.add_script(
            seat.slot,
            ScriptKind::Takeover,
            "ally",
            b"function Think() GetBot():Action_MoveToLocation(Vector(0, 0, 0)) end",
        )
        .expect("ally");
    }
    let turn = lua.think(&sessions[0]).expect("turn");
    assert!(
        turn.bots[0].orders.is_empty(),
        "runaway seat 0 must fail within its seat share"
    );
    for (index, bot) in turn.bots.iter().enumerate().skip(1) {
        assert!(
            bot.orders
                .iter()
                .any(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. }))),
            "teammate seat {index} must still run and issue orders despite runaway seat 0: {:?}",
            turn.failures
        );
    }
}

#[test]
fn workshop_courier_supports_dire_player_ids_legacy_zero_and_stable_dead_slots() {
    let roster = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::AXE),
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::PUDGE),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::LION),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::VIPER),
        (Team::Radiant, HeroId::LUNA),
        (Team::Dire, HeroId::DROW_RANGER),
    ];
    let (_, opening) = support::opening_heroes(&roster, vec![], MapId(0));
    let heroes: Vec<_> = roster.iter().map(|&(_, hero)| hero).collect();
    let mut sessions = support::sessions(opening, &heroes);
    let dire_seats: Vec<_> = roster
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Dire)
        .map(|(slot, &(_, hero))| BotSeat {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero,
        })
        .collect();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            br#"
            function Think()
                local bot = GetBot()
                local pid = bot:GetPlayerID()
                assert(pid >= 5 and pid <= 9, "Dire engine player IDs are 5..9")
                assert(GetNumCouriers() == 5)
                -- Live Dota 7.42a contract: GetCourier(5..9) is nil on Dire; player-ID lookup uses GetCourierForPlayer.
                assert(GetCourier(pid) == nil, "GetCourier(5..9) must return nil on Dire")
                local byPid = GetCourierForPlayer(pid)
                assert(byPid ~= nil and byPid:GetPlayerID() == pid)
                -- Out-of-range / other-team indices still return nil.
                assert(GetCourier(-1) == nil and GetCourier(10) == nil)
                assert(GetCourierForPlayer(0) == nil and GetCourierForPlayer(-1) == nil)
                -- Non-zero teammate courier is still refused.
                local other = GetCourier(pid == 6 and 2 or 1)
                assert(other ~= nil and other:GetPlayerID() ~= pid)
                assert(not bot:ActionImmediate_Courier(other, COURIER_ACTION_TAKE_AND_TRANSFER_ITEMS))
                -- Legacy pre-7.23 pattern: GetCourier(0) routes safely to this seat's own courier.
                local legacy = GetCourier(0)
                assert(legacy ~= nil)
                assert(bot:ActionImmediate_Courier(legacy, COURIER_ACTION_TAKE_AND_TRANSFER_ITEMS))
            end
            "#,
        )
        .expect("bot_generic");
    let mut lua = LuaTeam::new(Team::Dire, &dire_seats, Limits::DEFAULT, KEYS).expect("team");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    // Session index 1 is a Dire client session (SlotId::of::<1>()).
    let turn = lua.think(&sessions[1]).expect("turn");
    support::assert_ran_clean(&turn);
    let view = sessions[1].current().expect("view");
    let expected_couriers: Vec<_> = dire_seats
        .iter()
        .map(|seat| {
            view.units
                .iter()
                .find(|u| {
                    u.kind == UnitKind::Courier
                        && u.team == Team::Dire
                        && u.owner == Some(seat.slot)
                })
                .expect("seat courier")
                .id
        })
        .collect();
    for (index, bot) in turn.bots.iter().enumerate() {
        assert_eq!(
            bot.orders.len(),
            1,
            "Dire seat {index} must emit exactly one courier order"
        );
        assert_eq!(
            bot.orders[0].unit_selector(),
            Some(expected_couriers[index]),
            "legacy GetCourier(0) must drive seat {index}'s own courier, never seat 0's courier"
        );
    }

    // Kill/hide seat 0's courier: GetNumCouriers must stay 5 and GetCourier(1..4) must not shift.
    let mut next_view = view.clone();
    next_view.tick = next_view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    let first_id = expected_couriers[0];
    next_view.units.retain(|u| u.id != first_id);
    support::ingest_tick(&mut sessions[1], next_view, Vec::new());
    let mut modules_dead = ModuleBank::new(Limits::DEFAULT);
    modules_dead.prepare_workshop();
    modules_dead
        .insert(
            "bot_generic",
            br#"
            function Think()
                assert(GetNumCouriers() == 5, "fallen courier stays in stable roster")
                local c0 = GetCourier(0)
                local c1 = GetCourier(1)
                assert(c0 ~= nil and GetCourierState(c0) == COURIER_STATE_DEAD)
                assert(c1 ~= nil and c1:GetPlayerID() == 6)
            end
            "#,
        )
        .expect("dead check");
    let mut lua2 = LuaTeam::new(Team::Dire, &dire_seats, Limits::DEFAULT, KEYS).expect("team");
    lua2.set_modules(modules_dead).expect("modules");
    lua2.load_pack().expect("pack");
    let dead_turn = lua2.think(&sessions[1]).expect("dead turn");
    support::assert_ran_clean(&dead_turn);
}

#[test]
fn workshop_constants_expose_missing_dota2_and_legacy_modes() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bots/bot_nevermore",
            br#"
            function Think()
                assert(GLYPH_COOLDOWN == 360)
                assert(BOT_MODE_COMPANION == 23)
                assert(BOT_MODE_TUTORIAL_BOSS == 24)
                assert(BOT_MODE_MINION == 25)
                assert(BOT_MODE_OUTPOST == 26)
                assert(BOT_MODE_BOT_CHALLENGE_ENDGAME == 27)
                assert(BOT_MODE_WATCHER == 28)
                assert(BOT_MODE_WISDOM_SHRINE == 29)
                assert(BOT_MODE_LOTUS_POOL == 30)
                assert(BOT_MODE_DEWARD == 31)
                assert(DAMAGE_TYPE_NONE == 0)
                assert(DAMAGE_TYPE_HP_REMOVAL == 8)
                assert(DOTA_ABILITY_BEHAVIOR_NOT_LEARNABLE == ABILITY_BEHAVIOR_NOT_LEARNABLE)
                assert(DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL == ABILITY_BEHAVIOR_IGNORE_CHANNEL)
            end
            "#,
        )
        .expect("script");
    let mut lua = LuaTeam::new_measured(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        KEYS,
        true,
    )
    .expect("team");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    let stats = turn.statistics.expect("measured statistics");
    assert!(
        stats.undefined_api_reads.names.is_empty(),
        "unexpected undefined API reads: {:?}",
        stats.undefined_api_reads.names
    );
}

#[test]
fn workshop_stale_item_handles_fall_back_safely_stale_unit_handles_raise_and_forged_handles_error()
{
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let buy = crate::support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Buy {
            item: dotaoss_proto::ItemId::IRON_BRANCH,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[buy], &[]]).expect("step buy"))
    {
        support::fold(session, stream);
    }

    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bots/bot_nevermore",
            br#"
            local phase = 0
            local stale_unit = nil
            local stale_item = nil
            function Think()
                phase = phase + 1
                local bot = GetBot()
                if phase == 1 then
                    stale_item = bot:GetItemInSlot(0)
                    assert(stale_item ~= nil, "expected branch in slot 0")
                    stale_unit = GetTower(TEAM_DIRE, TOWER_MID_1)
                    assert(stale_unit ~= nil, "expected visible enemy tower")
                    return
                end
                -- Stale item/ability handle: actions silently no-op, reads return safe values.
                assert(stale_item:IsNull() == true)
                assert(stale_item:IsTrained() == false)
                assert(stale_item:GetManaCost() == 0)
                assert(stale_item:IsCooldownReady() == false)
                assert(stale_item:GetCurrentCharges() == 0)
                bot:Action_UseAbility(stale_item)
                bot:ActionImmediate_SellItem(stale_item)
                bot:Action_DropItem(stale_item, Vector(0, 0, 0))
                stale_item:ToggleAutoCast()

                -- Stale unit handle: Dota 7.42a calls it null, measures every distance to it as 0 and raises on
                -- every other method.
                assert(stale_unit:IsNull() == true)
                assert(GetUnitToLocationDistance(stale_unit, Vector(0, 0, 0)) == 0)
                assert(GetUnitToLocationDistanceSqr(stale_unit, Vector(0, 0, 0)) == 0)
                assert(GetUnitToUnitDistance(bot, stale_unit) == 0)
                assert(GetUnitToUnitDistanceSqr(bot, stale_unit) == 0)
                local function raises(method, ...)
                    local ok, err = pcall(stale_unit[method], stale_unit, ...)
                    assert(not ok and string.find(tostring(err), "Invalid object passed to " .. method .. ".", 1, true), method .. ": " .. tostring(err))
                end
                raises("GetLocation")
                raises("GetNearbyHeroes", 800, true, BOT_MODE_NONE)
                raises("DistanceFromFountain")
                raises("DistanceFromSideShop")
                raises("FindAoELocation", true, true, Vector(0, 0, 0), 500, 200, 0, 0)
                raises("FindItemSlot", "item_branches")
                raises("GetAbilityPoints")
                raises("GetStashValue")
                raises("GetAttackProjectileSpeed")
                raises("GetBaseDamageVariance")
                raises("GetMana")
                raises("GetPrimaryAttribute")
                raises("HasModifier", "modifier_stunned")
                raises("NumModifiers")
                raises("GetPlayerID")
                raises("GetAssignedLane")
                raises("GetAnimActivity")
                raises("GetIncomingTrackingProjectiles")
                raises("GetNearbyTrees", 400)
                raises("GetCurrentActiveAbility")
                assert(bot:GetEstimatedDamageToTarget(true, stale_unit, 1.0, DAMAGE_TYPE_ALL) == 0)

                -- Forged non-handle arguments must still fail strict type checks.
                assert(not pcall(bot.Action_UseAbility, bot, {}))
                assert(not pcall(bot.ActionImmediate_SellItem, bot, {}))
                assert(not pcall(GetUnitToUnitDistance, bot, {}))
                assert(not pcall(GetUnitToLocationDistance, {}, Vector(0, 0, 0)))
            end
            "#,
        )
        .expect("script");

    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        KEYS,
    )
    .expect("team");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");

    // Phase 1: capture live handles.
    let t1 = lua.think(&sessions[0]).expect("phase 1");
    support::assert_ran_clean(&t1);

    // Invalidate both handles: swap item out of slot 0 and drop the enemy tower from the view.
    let swap = crate::support::issue(
        &mut sessions[0],
        dotaoss_client_sdk::IssuedOrder::hero(Order::Swap {
            from: dotaoss_proto::ItemSlot::of::<0>(),
            to: dotaoss_proto::ItemSlot::of::<1>(),
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[swap], &[]]).expect("step swap"))
    {
        support::fold(session, stream);
    }
    let mut next_view = sessions[0].current().expect("view").clone();
    next_view.tick = next_view
        .tick
        .saturating_add(dotaoss_proto::Ticks::new(481));
    let dire_tower = next_view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .expect("dire tower")
        .id;
    next_view.units.retain(|u| u.id != dire_tower);
    support::ingest_tick(&mut sessions[0], next_view, Vec::new());

    // Phase 2: exercise every stale query/action without callback failure.
    let t2 = lua.think(&sessions[0]).expect("phase 2");
    support::assert_ran_clean(&t2);
    assert!(
        t2.bots[0].orders.is_empty(),
        "stale item actions must silently no-op"
    );
}

#[test]
fn workshop_native_baseline_lane_desires_activate_without_team_desires_and_yield_to_script() {
    let (_, mut sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));

    // 1. Without team_desires.lua: 0.0 pre-horn, >0.0 post-horn.
    let mut modules_baseline = ModuleBank::new(Limits::DEFAULT);
    modules_baseline.prepare_workshop();
    modules_baseline
        .insert(
            "bots/bot_nevermore",
            br#"
            function Think()
                if DotaTime() < 0 then
                    for lane = 1, 3 do
                        assert(GetPushLaneDesire(lane) == 0, "pre-horn push must stay 0")
                        assert(GetDefendLaneDesire(lane) == 0, "pre-horn defend must stay 0")
                        assert(GetFarmLaneDesire(lane) == 0, "pre-horn farm must stay 0")
                    end
                else
                    for lane = 1, 3 do
                        local p = GetPushLaneDesire(lane)
                        assert(p > 0 and p <= 1, "post-horn baseline push must be in (0, 1], got " .. tostring(p))
                        assert(GetFarmLaneDesire(lane) == 0.25, "post-horn baseline farm must be 0.25")
                    end
                end
            end
            "#,
        )
        .expect("script");
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        KEYS,
    )
    .expect("team");
    lua.set_modules(modules_baseline).expect("modules");
    lua.load_pack().expect("pack");

    // Pre-horn check.
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("pre-horn"));

    // Advance past the horn (90s pregame = 2700 ticks).
    let mut post_horn = sessions[0].current().expect("view").clone();
    post_horn.tick =
        dotaoss_proto::Tick::new(sessions[0].statics().metadata().rules.pregame_ticks.count() + 30);
    support::ingest_tick(&mut sessions[0], post_horn, Vec::new());
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("post-horn baseline"));

    // 2. With explicit team_desires.lua: script values completely replace baseline.
    let mut modules_explicit = ModuleBank::new(Limits::DEFAULT);
    modules_explicit.prepare_workshop();
    modules_explicit
        .insert(
            "bots/team_desires",
            br#"
            function UpdatePushLaneDesires() return { 0.125, 0.25, 0.375 } end
            function UpdateDefendLaneDesires() return { 0.5, 0.0, 0.25 } end
            "#,
        )
        .expect("team_desires");
    modules_explicit
        .insert(
            "bots/bot_nevermore",
            br#"
            function Think()
                assert(GetPushLaneDesire(LANE_TOP) == 0.125)
                assert(GetPushLaneDesire(LANE_MID) == 0.25)
                assert(GetPushLaneDesire(LANE_BOT) == 0.375)
                assert(GetDefendLaneDesire(LANE_TOP) == 0.5)
                assert(GetDefendLaneDesire(LANE_MID) == 0.0)
                assert(GetDefendLaneDesire(LANE_BOT) == 0.25)
            end
            "#,
        )
        .expect("bot");
    let mut lua_explicit = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        KEYS,
    )
    .expect("team");
    lua_explicit.set_modules(modules_explicit).expect("modules");
    lua_explicit.load_pack().expect("pack");
    support::assert_ran_clean(&lua_explicit.think(&sessions[0]).expect("explicit desires"));
}

#[cfg(feature = "native")]
#[test]
fn slow_workshop_draft_completes_picks_at_65_seconds_within_75_second_window() {
    let seats: Vec<_> = (0..5)
        .map(|slot| BotSeat {
            slot: SlotId::new(slot).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let lobby_slots = (0..10u8)
        .map(|slot| dotaoss_proto::LobbySlot {
            slot: SlotId::new(slot).expect("slot"),
            team: if slot < 5 { Team::Radiant } else { Team::Dire },
            name: format!("bot-{slot}"),
            role: Some(dotaoss_proto::Role::Bot),
            hero: None,
            ready: false,
        })
        .collect();
    let lobby = dotaoss_client_sdk::Lobby {
        me: None,
        slot: None,
        rejoin: None,
        tick_rate: 30,
        mode: None,
        slots: lobby_slots,
        same_heroes: false,
        heroes: dotaoss_core::HEROES.iter().map(|hero| hero.id).collect(),
        pick: dotaoss_proto::PickPhase::Selecting {
            left: dotaoss_proto::GameSpan::from_millis(75_000),
        },
        catalogue: None,
    };

    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "bots/hero_selection",
            br#"
            local picks = {
                "npc_dota_hero_lina",
                "npc_dota_hero_sven",
                "npc_dota_hero_axe",
                "npc_dota_hero_pudge",
                "npc_dota_hero_lion",
            }
            function Think()
                if GameTime() < 65.0 then return end
                for i, id in ipairs(GetTeamPlayers(GetTeam())) do
                    if GetSelectedHeroName(id) == "" then
                        SelectHero(id, picks[i])
                    end
                end
            end
            "#,
        )
        .expect("hero_selection");

    let mut config = dotaoss_lua::native::NativeConfig::new(Team::Radiant, seats, KEYS);
    config.hero_selection = dotaoss_lua::native::HeroSelection::Pack;
    config.selection_lobby = Some((MapId(0), RulePreset::Default, lobby));
    config.think_timeout = std::time::Duration::from_secs(10);

    let team = dotaoss_lua::native::NativeTeam::new(config, modules).expect("draft completes");
    let chosen: Vec<_> = team.seats().iter().map(|seat| seat.hero).collect();
    assert_eq!(
        chosen,
        vec![
            HeroId::LINA,
            HeroId::SVEN,
            HeroId::AXE,
            HeroId::PUDGE,
            HeroId::LION,
        ],
        "slow Workshop draft picking at 65s must complete without fallback"
    );
}
