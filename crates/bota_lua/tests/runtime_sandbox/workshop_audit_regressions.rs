use crate::support;
use bota_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use bota_proto::{HeroId, MapId, Order, RulePreset, SlotId, Target, Team, UnitKind};

const KEYS: Keys = support::DEFAULT_KEYS;

#[test]
fn get_location_along_lane_matches_team_orientation_and_round_trips_for_both_sides() {
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    for (slot, session) in sessions.iter().enumerate() {
        let slot = SlotId(slot as u8);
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
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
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
            .any(|order| matches!(order.order, Order::Move { .. })),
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
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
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
            slot: SlotId(0),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        limits.fuel_per_call,
        KEYS,
        true,
    )
    .expect("team");
    lua.add_script(
        SlotId(0),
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
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");

    // Post-horn snapshot: place Radiant hero next to Dire mid T1 with 2 allied lane creeps tanking.
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = sessions[0].statics().metadata().rules.pregame_ticks + 600;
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
                    == bota_core::map_of(MapId(0))
                        .dire_towers
                        .iter()
                        .find(|&&(lane, tier, _)| lane == bota_core::rules::LANE_MID && tier == 1)
                        .unwrap()
                        .2
        })
        .expect("dire mid t1")
        .clone();
    let hero = view.units.iter_mut().find(|u| u.id == own).expect("hero");
    hero.pos = bota_core::point_along(
        dire_t1.pos,
        bota_core::fountain_pos(bota_core::map_of(MapId(0)), Team::Radiant),
        bota_proto::Fixed::from_int(300),
    );
    hero.hp = hero.max_hp;
    let hero_template = hero.clone();
    for extra in 0..2u32 {
        let mut creep = hero_template.clone();
        creep.id = bota_proto::EntityId {
            idx: 90_000 + extra,
            generation: 1,
        };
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
        push_turn.bots[0].orders.iter().any(|order| order.order
            == Order::Attack {
                target: Target::Unit(dire_t1.id),
            }),
        "native 5v5 workshop push mode must attack enemy structures when creeps tank: {:?}",
        push_turn.bots[0].orders
    );

    // Drop HP below 25% and advance past arbitration interval: must retreat toward Radiant fountain.
    let mut low_view = view;
    low_view.tick += 20;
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
            .any(|order| matches!(order.order, Order::Move { .. })),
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
            slot: SlotId(0),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        limits.fuel_per_call,
        KEYS,
        true,
    )
    .expect("team");
    lua.add_script(
        SlotId(0),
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
            slot: SlotId(slot as u8),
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
                .any(|order| matches!(order.order, Order::Move { .. })),
            "teammate seat {index} must still run and issue orders despite runaway seat 0: {:?}",
            turn.failures
        );
    }
}
