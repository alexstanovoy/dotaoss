//! Behaviour of the bot API as Dota 2 7.42a shows it to the same Lua, observed on the game's own dedicated server.
//! Each test names the Dota result it expects; a script that leans on that result plays differently here otherwise.
use crate::support;
use bota_client_core::IssuedOrder;
use bota_core::DOTA_ID;
use bota_lua::{LuaTeam, ModuleBank, SCRIPT_LIMITS, TeamTurn};
use bota_proto::{Cheat, HeroId, Order, SlotId, Target, Team, Vec2};

/// A Workshop pack whose `bot_generic.lua` is `source`, loaded for the hero in `slot`.
pub(crate) fn workshop_team(side: Team, slot: SlotId, hero: HeroId, source: &str) -> LuaTeam {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert("bot_generic", source.as_bytes())
        .expect("bot_generic");
    let mut lua = support::seat_team(side, slot, hero, SCRIPT_LIMITS, support::DEFAULT_KEYS);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    lua
}

/// One `Think` of `source` for the Radiant Shadow Fiend at the opening.
pub(crate) fn think_once(source: &str) -> TeamTurn {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = workshop_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND, source);
    lua.think(&sessions[0]).expect("think")
}

/// Runs `body` inside `Think`, then moves to (1, 2): the move proves the body returned instead of raising.
#[track_caller]
pub(crate) fn assert_body_completes(body: &str) {
    let source = format!(
        "function Think()\n local bot = GetBot()\n {body}\n bot:Action_MoveToLocation(Vector(1, 2, 0))\nend"
    );
    let turn = think_once(&source);
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.iter().any(|order| order.order
            == Order::Move {
                target: Target::Pos(Vec2::from_ints(9217, 9218))
            }),
        "the body must return so the closing move is issued: {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn think_running_a_million_loop_iterations_completes() {
    // Dota ran a 30,000,000-iteration Think to the end in 150 ms and only logged its duration.
    assert_body_completes("local n = 0 for i = 1, 1000000 do n = n + i end");
}

#[test]
fn think_running_the_oracles_thirty_million_loop_iterations_completes() {
    assert_body_completes(
        "local n = 0 for i = 1, 30000000 do n = n + i % 7 end assert(n == 89999997)",
    );
}

#[test]
fn unit_to_location_distance_of_nil_unit_is_zero() {
    assert_body_completes("assert(GetUnitToLocationDistance(nil, Vector(0, 0, 0)) == 0)");
}

#[test]
fn unit_to_unit_distance_to_nil_unit_is_zero() {
    assert_body_completes("assert(GetUnitToUnitDistance(bot, nil) == 0)");
}

#[test]
fn estimated_damage_against_nil_target_is_a_number() {
    assert_body_completes(
        "assert(type(bot:GetEstimatedDamageToTarget(true, nil, 3, DAMAGE_TYPE_ALL)) == 'number')",
    );
}

#[test]
fn level_ability_of_nil_is_ignored() {
    assert_body_completes("bot:ActionImmediate_LevelAbility(nil)");
}

#[test]
fn attack_of_nil_unit_is_ignored() {
    assert_body_completes("bot:Action_AttackUnit(nil, true)");
}

#[test]
fn ability_cast_on_nil_entity_is_ignored() {
    assert_body_completes("bot:Action_UseAbilityOnEntity(bot:GetAbilityInSlot(0), nil)");
}

#[test]
fn nil_ability_cast_on_entity_is_ignored() {
    assert_body_completes("bot:Action_UseAbilityOnEntity(nil, bot)");
}

#[test]
fn vector_keeps_non_finite_components() {
    assert_body_completes(
        "local v = Vector(0/0, 1/0, 0) assert(v.x ~= v.x) assert(v.y == math.huge)",
    );
}

#[test]
fn remap_val_clamped_of_nan_returns_a_number() {
    assert_body_completes("assert(type(RemapValClamped(0/0, 0, 1, 0, 1)) == 'number')");
}

#[test]
fn clamp_of_nan_returns_nan() {
    assert_body_completes("local c = Clamp(0/0, 0, 1) assert(c ~= c)");
}

#[test]
fn lane_front_of_lane_none_is_the_origin() {
    assert_body_completes(
        "local v = GetLaneFrontLocation(GetTeam(), LANE_NONE, 0) assert(v.x == 0 and v.y == 0 and v.z == 0)",
    );
}

#[test]
fn lane_front_amount_of_lane_none_is_zero() {
    assert_body_completes("assert(GetLaneFrontAmount(GetTeam(), LANE_NONE, false) == 0)");
}

#[test]
fn fractional_lane_number_is_truncated() {
    assert_body_completes(
        "local a, b = GetLaneFrontLocation(GetTeam(), 1.5, 0), GetLaneFrontLocation(GetTeam(), LANE_TOP, 0) \
         assert(a.x == b.x and a.y == b.y)",
    );
}

#[test]
fn random_int_with_reversed_bounds_returns_a_number_between_them() {
    // Dota returned 5 for RandomInt(5, 1).
    assert_body_completes("local r = RandomInt(5, 1) assert(r >= 1 and r <= 5)");
}

#[test]
fn chat_accepts_long_and_control_character_text() {
    assert_body_completes(
        "bot:ActionImmediate_Chat(string.rep('a', 600), true) bot:ActionImmediate_Chat('a\\nb\\1', false)",
    );
}

#[test]
fn courier_state_of_nil_is_minus_one() {
    assert_body_completes("assert(GetCourierState(nil) == -1)");
}

#[test]
fn is_courier_available_is_false() {
    // Dota 7.42a answered false on every frame with an idle living courier at the fountain.
    assert_body_completes("assert(IsCourierAvailable() == false)");
}

#[test]
fn is_courier_available_refuses_an_argument() {
    // Dota raised on every frame of a pack that passed the courier.
    assert_body_completes(
        "local ok, err = pcall(IsCourierAvailable, GetCourier(0)) \
         assert(not ok and string.find(tostring(err), 'IsCourierAvailable called with 1 arguments - expected 0', 1, true), tostring(err))",
    );
}

#[test]
fn random_float_is_not_defined() {
    // Dota defines RandomFloat only in the game VM; a bot script calling it raises there.
    assert_body_completes("assert(RandomFloat == nil)");
}

#[test]
fn unit_methods_that_workshop_packs_call_exist() {
    assert_body_completes(
        r#"local missing = {}
        for _, name in ipairs({'GetStunDuration', 'HasBlink', 'GetVelocity', 'GetModifierList',
            'GetRemainingLifespan', 'UsingItemBreaksInvisibility', 'GetBaseDamage', 'GetBaseHealthRegen',
            'GetBaseManaRegen', 'HasSilence', 'IsBlockDisabled', 'TimeSinceDamagedByAnyHero',
            'ActionPush_AttackUnit', 'ActionPush_Delay', 'Action_UseShrine', 'GetNearbyShrines',
            'ActionImmediate_SetItemCombineLock'}) do
            if type(bot[name]) ~= 'function' then missing[#missing + 1] = name end
        end
        assert(#missing == 0, 'missing unit methods: ' .. table.concat(missing, ', '))"#,
    );
}

#[test]
fn global_functions_that_workshop_packs_call_exist() {
    assert_body_completes(
        r#"local missing = {}
        for _, name in ipairs({'GetAllTrees', 'GetTowerAttackTarget', 'GetUnitPotentialValue',
            'InstallDamageCallback', 'InstallCastCallback', 'InstallCourierDeathCallback',
            'InstallRoshanDeathCallback', 'GetLinearProjectileByHandle', 'GetBotAbilityByHandle',
            'GetBotByHandle', 'AddAvoidanceZone', 'RemoveAvoidanceZone', 'GetAvoidanceZones',
            'GeneratePath', 'GetShrineCooldown', 'IsShrineHealing', 'GetOutpost', 'QAngle'}) do
            if type(_G[name]) ~= 'function' then missing[#missing + 1] = name end
        end
        assert(#missing == 0, 'missing global functions: ' .. table.concat(missing, ', '))"#,
    );
}

/// Radiant Lina and Dire Axe `distance` apart in open mid, the game started, and both sessions caught up.
fn duel(
    distance: i32,
) -> (
    bota_server::local::LocalMatch,
    Vec<bota_client_core::ClientSession>,
) {
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    for (seat, at) in [
        support::OPEN_MID,
        support::OPEN_MID + Vec2::from_ints(distance, 0),
    ]
    .into_iter()
    .enumerate()
    {
        teleport(&mut local, seat, at);
    }
    support::advance_sessions(&mut local, &mut sessions, 3);
    (local, sessions)
}

fn teleport(local: &mut bota_server::local::LocalMatch, seat: usize, at: Vec2) {
    let world = local.world_mut();
    let unit = world.seats[seat].unit.expect("hero");
    let slot = SlotId(seat as u8);
    let cheat = Cheat::Teleport { at };
    world
        .check_cheat(slot, Some(unit), &cheat)
        .expect("valid teleport");
    world.cheat(slot, Some(unit), cheat, &mut Vec::new());
}

#[test]
fn linear_projectiles_exclude_attack_missiles_aimed_at_unseen_units() {
    let (mut local, mut sessions) = duel(500);
    let axe = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|unit| unit.hero.is_some() && unit.team == Team::Dire)
        .expect("Axe in the Radiant view")
        .id;
    let attack = sessions[0]
        .issue(IssuedOrder::hero(Order::Attack {
            target: Target::Unit(axe),
        }))
        .expect("attack");
    support::step_accepted(&mut local, &mut sessions, &[&[attack], &[]]);
    let mut in_flight = false;
    for _ in 0..90 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        in_flight = sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|projectile| projectile.target.is_some());
        if in_flight {
            break;
        }
    }
    assert!(in_flight, "Lina's attack must be in flight");
    // Axe drops out of the Radiant view while the missile still homes on him: the view keeps the missile and can no
    // longer name its target, as it does for any attack aimed at a unit the side cannot see.
    support::advance(&mut sessions[0], |view| {
        view.units.retain(|unit| unit.id != axe);
        view.aggro.clear();
        for projectile in &mut view.projectiles {
            if projectile.target == Some(axe) {
                projectile.target = None;
            }
        }
    });
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        "function Think() assert(#GetLinearProjectiles() == 0, 'attack missiles are not linear projectiles') end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

/// The Radiant takes Axe's handle in view, Axe walks out of sight, then comes back; `phases` run in that order.
fn fog_handle_phases(phases: [&str; 3]) -> [TeamTurn; 3] {
    let (mut local, mut sessions) = duel(300);
    let away = support::OPEN_MID + Vec2::from_ints(3000, 3000);
    let source = format!(
        "local phase, enemy = 0, nil\nfunction Think()\n local bot = GetBot()\n phase = phase + 1\n \
         if phase == 1 then enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1] {} \
         elseif phase == 2 then assert(#GetUnitList(UNIT_LIST_ENEMY_HEROES) == 0, 'Axe is out of sight') {} \
         else {} end\nend",
        phases[0], phases[1], phases[2]
    );
    let mut lua = workshop_team(Team::Radiant, SlotId(0), HeroId::LINA, &source);
    let seen = lua.think(&sessions[0]).expect("seen think");
    teleport(&mut local, 1, away);
    support::advance_sessions(&mut local, &mut sessions, 3);
    let gone = lua.think(&sessions[0]).expect("fogged think");
    teleport(&mut local, 1, support::OPEN_MID + Vec2::from_ints(300, 0));
    support::advance_sessions(&mut local, &mut sessions, 3);
    let back = lua.think(&sessions[0]).expect("back think");
    [seen, gone, back]
}

#[test]
fn enemy_handle_turns_null_when_the_enemy_leaves_vision() {
    let turns = fog_handle_phases([
        "assert(not enemy:IsNull())",
        "assert(enemy:IsNull(), 'a fogged enemy handle is null')",
        "",
    ]);
    for turn in &turns[..2] {
        support::assert_ran_clean(turn);
    }
}

#[test]
fn fogged_enemy_handle_methods_raise_invalid_object() {
    let turns = fog_handle_phases([
        "",
        "local ok, err = pcall(enemy.GetHealth, enemy) \
         assert(not ok and string.find(tostring(err), 'Invalid object passed to GetHealth.', 1, true), tostring(err))",
        "",
    ]);
    support::assert_ran_clean(&turns[1]);
}

#[test]
fn distance_to_fogged_enemy_handle_is_zero() {
    let turns = fog_handle_phases(["", "assert(GetUnitToUnitDistance(bot, enemy) == 0)", ""]);
    support::assert_ran_clean(&turns[1]);
}

#[test]
fn enemy_handle_stays_null_after_the_enemy_is_seen_again() {
    let turns = fog_handle_phases([
        "",
        "",
        "assert(#GetUnitList(UNIT_LIST_ENEMY_HEROES) == 1, 'Axe is back in view') \
         assert(enemy:IsNull(), 'the old handle stays null')",
    ]);
    support::assert_ran_clean(&turns[2]);
}

#[test]
fn old_enemy_handle_measures_no_distance_after_the_enemy_is_seen_again() {
    let turns = fog_handle_phases([
        "first_gap = GetUnitToUnitDistance(bot, enemy) assert(first_gap > 0, 'Axe stands apart')",
        "",
        "assert(GetUnitToUnitDistance(bot, enemy) == 0, 'the old handle names nothing') \
         local again = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1] \
         assert(again ~= enemy and not again:IsNull() and again:GetHealth() > 0, 'a new handle names Axe') \
         local gap = GetUnitToUnitDistance(bot, again) \
         assert(gap == first_gap, 'the new handle measures what the first did: ' .. gap .. ' against ' .. first_gap)",
    ]);
    support::assert_ran_clean(&turns[2]);
}

#[test]
fn fogged_enemy_handle_given_to_an_order_issues_nothing() {
    let turns = fog_handle_phases(["", "bot:Action_AttackUnit(enemy)", ""]);
    support::assert_ran_clean(&turns[1]);
    assert!(
        turns[1].bots[0].orders.is_empty(),
        "an invalid handle names nobody to attack: {:?}",
        turns[1].bots[0].orders
    );
}

/// Radiant Shadow Fiend with its courier at `courier_at` and 5000 gold, the hero at the fountain.
fn courier_trip(
    courier_at: Vec2,
) -> (
    bota_server::local::LocalMatch,
    Vec<bota_client_core::ClientSession>,
) {
    courier_trip_with_gold(courier_at, 5000)
}

/// [`courier_trip`] with `gold` more than the opening purse.
fn courier_trip_with_gold(
    courier_at: Vec2,
    gold: i32,
) -> (
    bota_server::local::LocalMatch,
    Vec<bota_client_core::ClientSession>,
) {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    world.cheat(
        SlotId(0),
        None,
        Cheat::Gold { amount: gold },
        &mut Vec::new(),
    );
    let courier = world.seats[0].courier.expect("courier");
    world
        .transform
        .get_mut(courier)
        .expect("courier position")
        .pos = courier_at;
    world.forget_walk(courier);
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 3);
    (local, sessions)
}

fn secret_shop() -> Vec2 {
    bota_core::map_of(DOTA_ID).secret_shops[0].pos
}

/// Sends the courier to the secret shop through the real order path, then reads its state after `ticks`.
fn courier_state_after_secret_shop_order(ticks: u32) -> TeamTurn {
    let (mut local, mut sessions) = courier_trip(secret_shop() + Vec2::from_ints(-1200, 0));
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        local sent = false
        function Think()
            local courier = GetCourierForPlayer(GetBot():GetPlayerID())
            if not sent then
                sent = true
                assert(GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP))
            else
                local state = GetCourierState(courier)
                if courier:DistanceFromSecretShop() > 0 then
                    assert(state == COURIER_STATE_GOING_TO_SECRET_SHOP, 'on the way: ' .. state)
                else
                    assert(state == COURIER_STATE_AT_SECRET_SHOP, 'arrived: ' .. state)
                end
            end
        end
        "#,
    );
    let send = lua.think(&sessions[0]).expect("send think");
    support::assert_ran_clean(&send);
    let orders: Vec<_> = send.bots[0]
        .orders
        .iter()
        .map(|&order| sessions[0].issue(order).expect("issue"))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&orders, &[]]);
    support::advance_sessions(&mut local, &mut sessions, ticks);
    lua.think(&sessions[0]).expect("state think")
}

#[test]
fn courier_bound_for_the_secret_shop_reports_going_to_secret_shop() {
    support::assert_ran_clean(&courier_state_after_secret_shop_order(10));
}

#[test]
fn courier_arrived_at_the_secret_shop_reports_at_secret_shop() {
    support::assert_ran_clean(&courier_state_after_secret_shop_order(400));
}

#[test]
fn hero_purchase_of_secret_item_fails_while_only_the_courier_is_at_the_secret_shop() {
    // Dota answered PURCHASE_ITEM_NOT_AT_SECRET_SHOP to the hero; the same item bought through the courier's handle
    // succeeded and landed in the courier's inventory.
    let (_, sessions) = courier_trip(secret_shop());
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            local result = GetBot():ActionImmediate_PurchaseItem('item_point_booster')
            assert(result == PURCHASE_ITEM_NOT_AT_SECRET_SHOP, 'hero purchase answered ' .. result)
        end
        "#,
    );
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        !turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.order, Order::Buy { .. })),
        "no purchase reaches the server: {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn courier_purchase_of_secret_item_succeeds_while_the_courier_is_at_the_secret_shop() {
    // Dota answered success and put the item into the courier's inventory.
    let (_, sessions) = courier_trip(secret_shop());
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            local courier = GetCourierForPlayer(GetBot():GetPlayerID())
            local result = courier:ActionImmediate_PurchaseItem('item_point_booster')
            assert(result == PURCHASE_ITEM_SUCCESS, 'courier purchase answered ' .. result)
        end
        "#,
    );
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    let courier = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|unit| unit.kind == bota_proto::UnitKind::Courier && unit.team == Team::Radiant)
        .expect("courier")
        .id;
    let buys: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|order| matches!(order.order, Order::Buy { .. }))
        .collect();
    assert_eq!(buys.len(), 1, "one purchase reaches the server: {buys:?}");
    assert_eq!(buys[0].unit, Some(courier), "the courier is the buyer");
}

#[test]
fn hero_purchase_with_a_short_purse_answers_insufficient_gold_before_the_secret_shop() {
    // Dota answered 63 to a hero short of gold while its courier was still on the way to the shop, and 62 once the
    // hero could pay.
    let (_, sessions) = courier_trip_with_gold(secret_shop(), 0);
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            assert(GetBot():GetGold() < GetItemCost('item_point_booster'), 'the purse is short')
            local result = GetBot():ActionImmediate_PurchaseItem('item_point_booster')
            assert(result == PURCHASE_ITEM_INSUFFICIENT_GOLD, 'hero purchase answered ' .. result)
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn hero_purchase_of_base_item_succeeds_while_the_courier_is_away() {
    let (_, sessions) = courier_trip(secret_shop());
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            local result = GetBot():ActionImmediate_PurchaseItem('item_branches')
            assert(result == PURCHASE_ITEM_SUCCESS, 'hero purchase answered ' .. result)
        end
        "#,
    );
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|order| order.unit.is_none() && matches!(order.order, Order::Buy { .. })),
        "the hero's own purchase reaches the server: {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn current_action_type_is_idle_once_a_move_order_is_handed_to_the_hero() {
    // Dota reads BOT_ACTION_TYPE_MOVE_TO only on the frame of the order; from the next frame the hero walks on while
    // the bot reads BOT_ACTION_TYPE_IDLE with no queued actions.
    let (mut local, mut sessions) = duel(1200);
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        local phase = 0
        function Think()
            local bot = GetBot()
            phase = phase + 1
            if phase == 1 then
                bot:Action_MoveToLocation(bot:GetLocation() + Vector(1500, 0, 0))
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_MOVE_TO, 'same frame: ' .. bot:GetCurrentActionType())
                assert(bot:NumQueuedActions() == 1)
            else
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_IDLE, 'walking: ' .. bot:GetCurrentActionType())
                assert(bot:NumQueuedActions() == 0, 'queued: ' .. bot:NumQueuedActions())
            end
        end
        "#,
    );
    let order = lua.think(&sessions[0]).expect("order think");
    support::assert_ran_clean(&order);
    let orders: Vec<_> = order.bots[0]
        .orders
        .iter()
        .map(|&order| sessions[0].issue(order).expect("issue"))
        .collect();
    let start = sessions[0].own_hero().expect("hero").pos;
    support::step_accepted(&mut local, &mut sessions, &[&orders, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);
    assert_ne!(
        sessions[0].own_hero().expect("hero").pos,
        start,
        "the hero is walking"
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("walking think"));
}

#[test]
fn queued_moves_drain_one_per_think_frame_while_the_hero_walks() {
    let (mut local, mut sessions) = duel(1200);
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        local frame = 0
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if frame == 1 then
                local here = bot:GetLocation()
                bot:ActionQueue_MoveToLocation(here + Vector(500, 0, 0))
                bot:ActionQueue_MoveToLocation(here + Vector(1000, 0, 0))
            end
            assert(bot:NumQueuedActions() == 3 - frame)
            assert(bot:GetCurrentActionType() == (frame < 3 and BOT_ACTION_TYPE_MOVE_TO or BOT_ACTION_TYPE_IDLE))
        end
        "#,
    );
    let start = sessions[0].own_hero().expect("hero").pos;
    for distance in [500, 1000] {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        assert_eq!(
            turn.bots[0].orders,
            [IssuedOrder::hero(Order::Move {
                target: Target::Pos(start + Vec2::from_ints(distance, 0)),
            })]
        );
        support::step_issued(&mut local, &mut sessions, 0, &turn.bots[0].orders);
    }
    let turn = lua.think(&sessions[0]).expect("walking think");
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.is_empty());
    assert_ne!(sessions[0].own_hero().expect("hero").pos, start);
}

#[test]
fn courier_never_ordered_reads_idle_at_its_spawn() {
    // Dota 7.42a (runs probe4 and probe5): every sample of an unordered courier at its fountain spawn read 0
    // (COURIER_STATE_IDLE), from the first Think through the horn, until its first errand.
    assert_body_completes(
        "local courier = GetCourierForPlayer(bot:GetPlayerID()) \
         assert(GetCourierState(courier) == COURIER_STATE_IDLE, 'courier state ' .. GetCourierState(courier))",
    );
}

#[test]
fn distance_from_fountain_is_zero_at_the_fountain_spawn() {
    // Dota 7.42a (run probe6): a hero standing at its fountain spawn answered DistanceFromFountain() with 0, before and
    // after a respawn, and 132, 232 and 252 at 1282, 1382 and 1402 from the fountain's centre (bota answers 920 at the
    // spawn: the centre distance). OHA walks a hero that respawned invulnerable out of the fountain only below 500, so
    // here its heroes stay in the fountain for good after their first death (audit run oha-pos).
    assert_body_completes(
        "local d = bot:DistanceFromFountain() \
         assert(d == 0, 'distance from fountain at the spawn ' .. d)",
    );
}

#[test]
fn distance_from_fountain_counts_whole_units_past_the_area_of_the_heros_own_fountain() {
    // Dota 7.42a (run probe6): a hero 1402.09 from the Radiant fountain's centre read 252, 1402 less the area's 1150.
    // The Dire fountain's area is as wide.
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let beyond_the_area = Vec2::from_ints(1216, 698);
    let map = bota_core::map_of(bota_proto::MapId(0));
    let world = local.world_mut();
    for (seat, team, away) in [
        (0, Team::Radiant, beyond_the_area),
        (1, Team::Dire, -beyond_the_area),
    ] {
        let hero = world.seats[seat].unit.expect("hero");
        world.transform.get_mut(hero).expect("position").pos =
            bota_core::fountain_pos(map, team) + away;
        world.forget_walk(hero);
    }
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 1);
    for (seat, team) in [(0, Team::Radiant), (1, Team::Dire)] {
        let mut lua = workshop_team(
            team,
            SlotId(seat as u8),
            HeroId::SHADOW_FIEND,
            "function Think() local d = GetBot():DistanceFromFountain() assert(d == 252, 'distance from fountain ' .. d) end",
        );
        support::assert_ran_clean(&lua.think(&sessions[seat]).expect("think"));
    }
}

#[test]
fn allied_courier_handle_kept_through_the_couriers_death_reads_it_after_the_respawn() {
    // Dota 7.42a (run game-tdx, 55 minutes): TDX takes each bot's courier from GetCourier(i) once and reads its health
    // every frame; Dota never refused it. bota turned the kept handle null for good while the courier lay dead (TDX
    // seed 1: seats 2, 4 and 9 from 15:08 on, 5,290 failures a minute, audit run tdxdbg).
    run_until_the_second_seats_courier_falls_and_stands_again(
        br#"
        local kept = nil
        local function courier_of_seat_one()
            for i = 0, GetNumCouriers() - 1 do
                local courier = GetCourier(i)
                if courier ~= nil and courier:GetPlayerID() == 1 then return courier end
            end
        end
        function Think()
            if GetBot():GetPlayerID() ~= 1 then return end
            if kept == nil then kept = courier_of_seat_one() return end
            local fresh = courier_of_seat_one()
            if fresh == nil or GetCourierState(fresh) == COURIER_STATE_DEAD then return end
            assert(not kept:IsNull(), 'the kept courier handle is null once the courier stands again')
            local ok, health = pcall(function() return kept:GetHealth() end)
            assert(ok, 'the kept courier handle raised: ' .. tostring(health))
        end
        "#,
    );
}

#[test]
fn allied_courier_keeps_its_place_in_the_roster_while_it_lies_dead() {
    // A fallen courier is no unit of the view, yet the team's couriers stay as many and in their places, so that
    // GetCourier(i) names the same courier before, during and after the fall (bota dropped it from the roster once
    // the session forgot it, 16 seconds after the fall, and moved every later courier up one place).
    run_until_the_second_seats_courier_falls_and_stands_again(
        br#"
        local second = nil
        function Think()
            if GetBot():GetPlayerID() ~= 0 then return end
            if second == nil then second = GetCourier(1) return end
            assert(GetNumCouriers() == 2, 'couriers: ' .. GetNumCouriers())
            assert(GetCourier(1) == second, 'the second courier is no longer at index 1')
        end
        "#,
    );
}

/// A Radiant team of two seats whose second seat's courier a Dire hero kills: the match runs, `script` thinking every
/// tick as `bot_generic`, until that courier stands again, and three ticks more.
fn run_until_the_second_seats_courier_falls_and_stands_again(script: &[u8]) {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Radiant, Team::Dire]);
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules.insert("bot_generic", script).expect("bot_generic");
    let mut lua = support::sf_slots_team(Team::Radiant, &[0, 1], SCRIPT_LIMITS);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("handle think"));
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    let courier = world.seats[1].courier.expect("courier");
    let dire = world.seats[2].unit.expect("Dire hero");
    let at = world.transform.get(dire).expect("Dire position").pos + Vec2::from_ints(100, 0);
    world
        .transform
        .get_mut(courier)
        .expect("courier position")
        .pos = at;
    world.forget_walk(courier);
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 2);
    let seen = sessions[2]
        .current()
        .expect("Dire view")
        .units
        .iter()
        .find(|unit| unit.kind == bota_proto::UnitKind::Courier && unit.owner == Some(SlotId(1)))
        .expect("the courier in the Dire view")
        .id;
    let attack = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(seen),
    });
    support::step_issued(&mut local, &mut sessions, 2, &[attack]);
    let mut fell = false;
    let mut stood_again = false;
    for _ in 0..12_000 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        let left = local.world_mut().seats[1].courier_left;
        fell |= left > 0;
        stood_again = fell && left == 0;
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        if stood_again {
            break;
        }
    }
    assert!(stood_again, "the courier fell and stood again");
    support::advance_sessions(&mut local, &mut sessions, 3);
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("respawned think"));
}

#[test]
fn every_unit_and_ability_method_of_dotas_bot_api_exists() {
    // The method tables Dota 7.42a hands a bot script for its hero and for an ability (217 and 50 names, run probe3).
    assert_body_completes(
        r#"local missing = {}
        for _, name in ipairs({
            'ActionImmediate_Buyback', 'ActionImmediate_Chat', 'ActionImmediate_Courier', 'ActionImmediate_DisassembleItem',
            'ActionImmediate_Glyph', 'ActionImmediate_LevelAbility', 'ActionImmediate_Ping', 'ActionImmediate_PurchaseItem',
            'ActionImmediate_SellItem', 'ActionImmediate_SetItemCombineLock', 'ActionImmediate_SwapItems', 'ActionPush_AttackMove',
            'ActionPush_AttackUnit', 'ActionPush_Delay', 'ActionPush_DropItem', 'ActionPush_MoveDirectly', 'ActionPush_MovePath',
            'ActionPush_MoveToLocation', 'ActionPush_MoveToUnit', 'ActionPush_PickUpItem', 'ActionPush_PickUpRune',
            'ActionPush_UseAbility', 'ActionPush_UseAbilityOnEntity', 'ActionPush_UseAbilityOnLocation', 'ActionPush_UseAbilityOnTree',
            'ActionPush_UseShrine', 'ActionQueue_AttackMove', 'ActionQueue_AttackUnit', 'ActionQueue_Delay', 'ActionQueue_DropItem',
            'ActionQueue_MoveDirectly', 'ActionQueue_MovePath', 'ActionQueue_MoveToLocation', 'ActionQueue_MoveToUnit',
            'ActionQueue_PickUpItem', 'ActionQueue_PickUpRune', 'ActionQueue_UseAbility', 'ActionQueue_UseAbilityOnEntity',
            'ActionQueue_UseAbilityOnLocation', 'ActionQueue_UseAbilityOnTree', 'ActionQueue_UseShrine', 'Action_AttackMove',
            'Action_AttackUnit', 'Action_ClearActions', 'Action_Delay', 'Action_DropItem', 'Action_MoveDirectly',
            'Action_MovePath', 'Action_MoveToLocation', 'Action_MoveToUnit', 'Action_PickUpItem', 'Action_PickUpRune',
            'Action_UseAbility', 'Action_UseAbilityOnEntity', 'Action_UseAbilityOnLocation', 'Action_UseAbilityOnTree',
            'Action_UseShrine', 'CanBeSeen', 'DistanceFromFountain', 'DistanceFromSecretShop', 'DistanceFromSideShop',
            'FindAoELocation', 'FindItemSlot', 'GetAbilityByName', 'GetAbilityInSlot', 'GetAbilityPoints', 'GetAbilityTarget',
            'GetAcquisitionRange', 'GetActiveMode', 'GetActiveModeDesire', 'GetActualIncomingDamage', 'GetAnimActivity',
            'GetAnimCycle', 'GetArmor', 'GetAssignedLane', 'GetAttackDamage', 'GetAttackPoint', 'GetAttackProjectileSpeed',
            'GetAttackRange', 'GetAttackSpeed', 'GetAttackTarget', 'GetAttributeValue', 'GetBaseDamage', 'GetBaseDamageVariance',
            'GetBaseHealthRegen', 'GetBaseManaRegen', 'GetBaseMovementSpeed', 'GetBoundingRadius', 'GetBountyGoldMax',
            'GetBountyGoldMin', 'GetBountyXP', 'GetBuybackCooldown', 'GetBuybackCost', 'GetCourierValue', 'GetCurrentActionType',
            'GetCurrentActiveAbility', 'GetCurrentMovementSpeed', 'GetCurrentVisionRange', 'GetDayTimeVisionRange',
            'GetDenies', 'GetDifficulty', 'GetEstimatedDamageToTarget', 'GetEvasion', 'GetExtrapolatedLocation',
            'GetFacing', 'GetGold', 'GetGroundHeight', 'GetHealth', 'GetHealthRegen', 'GetHealthRegenPerStr',
            'GetIncomingTrackingProjectiles', 'GetItemInSlot', 'GetItemSlotType', 'GetLastAttackTime', 'GetLastHits',
            'GetLevel', 'GetLocation', 'GetMagicResist', 'GetMana', 'GetManaRegen', 'GetManaRegenPerInt', 'GetMaxHealth',
            'GetMaxMana', 'GetModifierAuxiliaryUnits', 'GetModifierByName', 'GetModifierList', 'GetModifierName',
            'GetModifierRemainingDuration', 'GetModifierStackCount', 'GetMostRecentPing', 'GetMovementDirectionStability',
            'GetNearbyBarracks', 'GetNearbyCreeps', 'GetNearbyFillers', 'GetNearbyHeroes', 'GetNearbyLaneCreeps',
            'GetNearbyNeutralCreeps', 'GetNearbyShrines', 'GetNearbyTowers', 'GetNearbyTrees', 'GetNetWorth',
            'GetNextItemPurchaseValue', 'GetNightTimeVisionRange', 'GetOffensivePower', 'GetPlayerID', 'GetPrimaryAttribute',
            'GetQueuedActionType', 'GetRawOffensivePower', 'GetRemainingLifespan', 'GetRespawnTime', 'GetSecondsPerAttack',
            'GetSlowDuration', 'GetSpellAmp', 'GetStashValue', 'GetStunDuration', 'GetTalent', 'GetTarget', 'GetTeam',
            'GetUnitName', 'GetVelocity', 'GetXPNeededToLevel', 'HasBlink', 'HasBuyback', 'HasInvisibility', 'HasMinistunOnAttack',
            'HasModifier', 'HasScepter', 'HasSilence', 'IsAlive', 'IsAncientCreep', 'IsAttackImmune', 'IsBlind',
            'IsBlockDisabled', 'IsBot', 'IsBuilding', 'IsCastingAbility', 'IsChanneling', 'IsCourier', 'IsCreep',
            'IsDisarmed', 'IsDominated', 'IsEvadeDisabled', 'IsFacingLocation', 'IsFort', 'IsHero', 'IsHexed',
            'IsIllusion', 'IsInvisible', 'IsInvulnerable', 'IsMagicImmune', 'IsMinion', 'IsMuted', 'IsNightmared',
            'IsNull', 'IsRooted', 'IsSilenced', 'IsSpeciallyDeniable', 'IsSpeciallyUndeniable', 'IsStunned', 'IsTower',
            'IsUnableToMiss', 'IsUsingAbility', 'NumModifiers', 'NumQueuedActions', 'SetNextItemPurchaseValue',
            'SetTarget', 'TimeSinceDamagedByAnyHero', 'TimeSinceDamagedByCreep', 'TimeSinceDamagedByHero', 'TimeSinceDamagedByPlayer',
            'TimeSinceDamagedByTower', 'UsingItemBreaksInvisibility', 'WasRecentlyDamagedByAnyHero', 'WasRecentlyDamagedByCreep',
            'WasRecentlyDamagedByHero', 'WasRecentlyDamagedByPlayer', 'WasRecentlyDamagedByTower'}) do
            if type(bot[name]) ~= 'function' then missing[#missing + 1] = name end
        end
        local ability = bot:GetAbilityInSlot(0)
        for _, name in ipairs({
            'CanAbilityBeUpgraded', 'CanBeDisassembled', 'GetAOERadius', 'GetAbilityDamage', 'GetAutoCastState',
            'GetBehavior', 'GetCastPoint', 'GetCastRange', 'GetCaster', 'GetChannelTime', 'GetChannelledManaCostPerSecond',
            'GetCooldown', 'GetCooldownTimeRemaining', 'GetCurrentCharges', 'GetDamageType', 'GetDuration', 'GetEstimatedDamageToTarget',
            'GetHeroLevelRequiredToUpgrade', 'GetInitialCharges', 'GetLevel', 'GetManaCost', 'GetMaxLevel', 'GetName',
            'GetPowerTreadsStat', 'GetSecondaryCharges', 'GetSpecialValueFloat', 'GetSpecialValueInt', 'GetTargetFlags',
            'GetTargetTeam', 'GetTargetType', 'GetToggleState', 'IsActivated', 'IsChanneling', 'IsCombineLocked',
            'IsCooldownReady', 'IsFullyCastable', 'IsHidden', 'IsInAbilityPhase', 'IsItem', 'IsNull', 'IsOwnersManaEnough',
            'IsPassive', 'IsStealable', 'IsStolen', 'IsTalent', 'IsToggle', 'IsTrained', 'IsUltimate', 'ProcsMagicStick',
            'ToggleAutoCast'}) do
            if type(ability[name]) ~= 'function' then missing[#missing + 1] = name end
        end
        assert(#missing == 0, 'missing methods: ' .. table.concat(missing, ', '))"#,
    );
}

#[test]
fn nearby_allied_heroes_include_the_asking_bot() {
    // Dota 7.42a (run probe5): GetNearbyHeroes(r, false, BOT_MODE_NONE) of a hero with no ally within r listed one hero
    // at distance 0, the asking bot itself; with three allies within 500 it listed four.
    let turn = think_once(
        "function Think() \
           local bot = GetBot() \
           local allies = bot:GetNearbyHeroes(1600, false, BOT_MODE_NONE) \
           assert(#allies == 1, 'allied heroes listed: ' .. #allies) \
           assert(GetUnitToUnitDistance(bot, allies[1]) == 0, 'the listed hero is the bot itself') \
         end",
    );
    support::assert_ran_clean(&turn);
}

#[test]
fn nearby_trees_are_capped_at_sixteen_hundred() {
    // Dota 7.42a (run probe5): GetNearbyTrees answered 44 trees for every radius from 1599 up to 1e9 at the fountain.
    let turn = think_once(
        "function Think() \
           local bot = GetBot() \
           local near, far = #bot:GetNearbyTrees(1600), #bot:GetNearbyTrees(1e9) \
           assert(far == near, 'trees within 1e9: ' .. far .. ', within 1600: ' .. near) \
         end",
    );
    support::assert_ran_clean(&turn);
}

#[test]
fn shadow_fiends_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (run probe5, Shadow Fiend): slots 0-5 the basic abilities, 6 the hidden innate Necromastery, 7-14 the
    // talents in Dota's order, 15 special_bonus_attributes; every one of 7-15 answers IsTalent() true.
    assert_body_completes(
        r#"local expected = {[6] = 'nevermore_necromastery',
            [7] = 'special_bonus_unique_nevermore_7', [8] = 'special_bonus_unique_nevermore_frenzy_max_collection_count',
            [9] = 'special_bonus_unique_nevermore_3', [10] = 'special_bonus_unique_nevermore_frenzy_heal_per_soul',
            [11] = 'special_bonus_unique_nevermore_1', [12] = 'special_bonus_unique_nevermore_6',
            [13] = 'special_bonus_unique_nevermore_frenzy_castspeed', [14] = 'special_bonus_unique_nevermore_raze_procsattacks',
            [15] = 'special_bonus_attributes'}
        for slot = 6, 15 do
            local ability = bot:GetAbilityInSlot(slot)
            local name = ability and ability:GetName() or 'nil'
            assert(name == expected[slot], 'slot ' .. slot .. ' holds ' .. name)
            assert(ability:IsTalent() == (slot >= 7), 'slot ' .. slot .. ' talent flag')
        end
        assert(bot:GetAbilityInSlot(6):IsHidden(), 'the innate is hidden')"#,
    );
}

#[test]
fn last_attack_time_before_any_attack_is_zero() {
    // Dota 7.42a (run probe5): a hero that had not attacked yet answered GetLastAttackTime() with 0.
    assert_body_completes(
        "assert(bot:GetLastAttackTime() == 0, 'last attack time ' .. bot:GetLastAttackTime())",
    );
}

#[test]
fn bot_script_globals_match_dotas_lua_library() {
    // Dota 7.42a (run probe5) hands a bot script Lua 5.1 with string.gfind and math.mod, and without debug or utf8;
    // OHA's error handlers call debug.traceback, which raises there.
    assert_body_completes(
        "assert(debug == nil, 'debug is defined') \
         assert(utf8 == nil, 'utf8 is defined') \
         assert(type(string.gfind) == 'function', 'string.gfind is missing') \
         assert(type(math.mod) == 'function', 'math.mod is missing')",
    );
}

#[test]
fn ability_by_name_of_nil_is_nil() {
    // Dota 7.42a (run probe6): GetAbilityByName(nil), ('') and an unknown name all answered nil without an error.
    // FUR calls it with nil once its skill list runs out (37 errors a minute here, none in Dota's FUR game).
    assert_body_completes(
        "assert(bot:GetAbilityByName(nil) == nil) \
         assert(bot:GetAbilityByName('') == nil) \
         assert(bot:GetAbilityByName('no_such_ability') == nil)",
    );
}

#[test]
fn stock_count_of_an_item_without_stock_is_zero() {
    // Dota 7.42a (run probe6): GetItemStockCount answered 0 for items Dota keeps no stock of (boots, dust, components)
    // and 2 for observer wards at the opening.
    assert_body_completes(
        "assert(GetItemStockCount('item_boots') == 0, 'boots stock ' .. GetItemStockCount('item_boots')) \
         assert(GetItemStockCount('item_ward_observer') == 2, 'ward stock ' .. GetItemStockCount('item_ward_observer'))",
    );
}

#[test]
fn an_enemy_hero_attacking_the_bot_names_it_as_its_attack_target() {
    // Dota 7.42a (round-5 run probe11): while an enemy hero swung at the bot, enemy:GetAttackTarget() answered the bot
    // on every frame from its first swing (packs gate retreats on `enemy:GetAttackTarget() == bot`: TDX, PHA, FUR).
    // bota withholds every enemy hero's attack target from the other side, so the read is always nil.
    let (mut local, mut sessions) = duel(150);
    let lina = sessions[1]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|unit| unit.hero.is_some() && unit.team == Team::Radiant)
        .expect("Lina in the Dire view")
        .id;
    let attack = sessions[1]
        .issue(IssuedOrder::hero(Order::Attack {
            target: Target::Unit(lina),
        }))
        .expect("attack");
    support::step_accepted(&mut local, &mut sessions, &[&[], &[attack]]);
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        "frames, named = 0, 0
        function Think()
            local bot = GetBot()
            frames = frames + 1
            local axe = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            assert(axe ~= nil, 'Axe is in sight')
            if axe:GetAttackTarget() == bot then named = named + 1 end
            if frames == 60 then
                assert(bot:GetHealth() < bot:GetMaxHealth(), 'Axe has hit the bot')
                assert(named > 0, 'Axe never named the bot as its attack target')
            end
        end",
    );
    for _ in 0..60 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
    }
}

#[test]
fn a_building_answers_zero_last_hits_and_denies_and_no_experience_to_level() {
    // Dota 7.42a (round-5 run probe8): an own tier-1 tower, an own creep and a courier answered GetLastHits() 0,
    // GetDenies() 0 and GetXPNeededToLevel() -1; bota answers -1 to all three for every non-hero.
    assert_body_completes(
        "local tower = GetTower(GetTeam(), TOWER_MID_1) \
         assert(tower:GetLastHits() == 0, 'tower last hits ' .. tower:GetLastHits()) \
         assert(tower:GetDenies() == 0, 'tower denies ' .. tower:GetDenies()) \
         assert(tower:GetXPNeededToLevel() == -1, 'tower xp to level ' .. tower:GetXPNeededToLevel())",
    );
}

#[test]
fn a_creep_and_a_courier_of_the_asking_team_answer_zero_last_hits_and_denies_and_no_experience_to_level()
 {
    // Dota 7.42a (round-5 run probe8): the asking team's creep and courier answered 0, 0 and -1, as its tower did.
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let spot = sessions[0].own_hero().expect("hero").pos + Vec2::from_ints(200, 0);
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    world.cheat(
        SlotId(0),
        None,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
        &mut Vec::new(),
    );
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 3);
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            local bot = GetBot()
            local creeps = bot:GetNearbyCreeps(1600, false)
            assert(#creeps > 0, 'no creep of the asking team in view')
            for name, unit in pairs({ creep = creeps[1], courier = GetCourier(0) }) do
                assert(unit:GetLastHits() == 0, name .. ' last hits ' .. unit:GetLastHits())
                assert(unit:GetDenies() == 0, name .. ' denies ' .. unit:GetDenies())
                assert(unit:GetXPNeededToLevel() == -1, name .. ' xp to level ' .. unit:GetXPNeededToLevel())
            end
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn an_area_search_with_nothing_in_reach_names_the_zero_vector() {
    // Dota 7.42a (round-5 runs p6aoe and p6aoe2): FindAoELocation answered count 0 with the target (0, 0, 0)
    // whenever no unit was in reach; bota named the base it was asked about.
    assert_body_completes(
        "local area = bot:FindAoELocation(true, true, bot:GetLocation(), 700, 250, 0, 0) \
         assert(area.count == 0, 'count ' .. area.count) \
         assert(area.targetloc.x == 0 and area.targetloc.y == 0, 'target ' .. area.targetloc.x .. ', ' .. area.targetloc.y)",
    );
}

#[test]
fn a_courier_that_stands_again_after_its_death_reads_at_base() {
    // Dota 7.42a (round-5 runs probe8 to probe11): a courier that fell (after an errand in probe11) stood again 50 s
    // later at its fountain and read COURIER_STATE_MOVING for two frames, then COURIER_STATE_AT_BASE for good.
    run_until_the_second_seats_courier_falls_and_stands_again(
        br#"
        local sent, last = false, nil
        function Think()
            if GetBot():GetPlayerID() ~= 1 then return end
            local courier = GetCourierForPlayer(1)
            if not sent then
                sent = true
                GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP)
                return
            end
            local state = GetCourierState(courier)
            if state ~= COURIER_STATE_DEAD and state ~= COURIER_STATE_MOVING and last == COURIER_STATE_DEAD then
                assert(state == COURIER_STATE_AT_BASE, 'a courier standing again reads ' .. state)
            end
            if state == COURIER_STATE_DEAD then last = state end
        end
        "#,
    );
}

#[test]
fn a_courier_at_the_secret_shop_refuses_a_return_and_stays() {
    // Dota 7.42a (round-5 runs probe11 and probe12): ActionImmediate_Courier(courier, COURIER_ACTION_RETURN) answered
    // false on the way to the secret shop and twice once there; the courier stayed AT_SECRET_SHOP for the next 90 s.
    // bota accepts the order and walks the courier home. The courier starts outside the shop's zone: one placed inside
    // it wanders about the shopkeeper's footprint, which is a different matter.
    let (mut local, mut sessions) = courier_trip(secret_shop() + Vec2::from_ints(-1200, 0));
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        local frames, returned = 0, nil
        function Think()
            frames = frames + 1
            local courier = GetCourierForPlayer(GetBot():GetPlayerID())
            if frames == 1 then
                assert(GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP))
            elseif returned == nil and GetCourierState(courier) == COURIER_STATE_AT_SECRET_SHOP then
                returned = frames
                local accepted = GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_RETURN)
                assert(accepted == false, 'RETURN at the secret shop answered ' .. tostring(accepted))
            elseif returned ~= nil then
                assert(GetCourierState(courier) == COURIER_STATE_AT_SECRET_SHOP, 'the courier left: ' .. GetCourierState(courier))
            end
        end
        "#,
    );
    let mut reached = false;
    for _ in 0..600 {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        let orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|&order| sessions[0].issue(order).expect("issue"))
            .collect();
        support::step_accepted(&mut local, &mut sessions, &[&orders, &[]]);
        reached |= sessions[0].own_courier().is_some_and(|courier| {
            courier
                .pos
                .within(secret_shop(), bota_proto::Fixed::from_int(400))
        });
    }
    assert!(reached, "the courier reached the secret shop");
}

/// One `Think` of `body` for the Dire Shadow Fiend at the opening, finished by a move that proves `body` returned.
#[track_caller]
fn assert_body_completes_for_dire(body: &str) {
    let source = format!(
        "function Think()\n local bot = GetBot()\n {body}\n bot:Action_MoveToLocation(Vector(1, 2, 0))\nend"
    );
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = workshop_team(Team::Dire, SlotId(1), HeroId::SHADOW_FIEND, &source);
    let turn = lua.think(&sessions[1]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.iter().any(|order| order.order
            == Order::Move {
                target: Target::Pos(Vec2::from_ints(9217, 9218))
            }),
        "the body must return so the closing move is issued: {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn a_lane_search_from_a_place_far_off_the_map_finds_no_lane() {
    // Dota 7.42a (round-5 run p6loc): GetAmountAlongLane of (1.7e8, 2.3e8), (-1e9, 5), (1e12, 1e12), an infinite and a
    // NaN place all answered amount 0 at distance 100000, for all three lanes; bota raised "outside protocol coordinates".
    assert_body_completes(
        "for _, lane in ipairs({LANE_TOP, LANE_MID, LANE_BOT}) do \
           for _, at in ipairs({Vector(1.7e8, 2.3e8, 0), Vector(-1e9, 5, 0), Vector(1e12, 1e12, 0), \
                                Vector(math.huge, 0, 0), Vector(0 / 0, 0, 0)}) do \
             local found = GetAmountAlongLane(lane, at) \
             assert(found.amount == 0 and found.distance == 100000, 'lane ' .. lane .. ': ' .. found.amount .. ' ' .. found.distance) \
           end \
         end",
    );
}

#[test]
fn a_lane_search_finds_the_lane_up_to_a_hundred_thousand_units_away_and_none_beyond() {
    // Dota 7.42a (round-5 run p6lane): the mid lane was found from (90000, 8000) at 84738 units with progress 0.99994
    // and from (105000, 8000) at 99729; from (110000, 8000) no lane was found: amount 0, distance 100000.
    assert_body_completes(
        "local found = GetAmountAlongLane(LANE_MID, Vector(90000, 8000, 0)) \
         assert(found.amount > 0.99 and found.distance > 80000 and found.distance < 90000, found.amount .. ' ' .. found.distance) \
         found = GetAmountAlongLane(LANE_MID, Vector(105000, 8000, 0)) \
         assert(found.amount > 0.99 and found.distance > 95000 and found.distance < 100000, found.amount .. ' ' .. found.distance) \
         found = GetAmountAlongLane(LANE_MID, Vector(110000, 8000, 0)) \
         assert(found.amount == 0 and found.distance == 100000, found.amount .. ' ' .. found.distance)",
    );
}

#[test]
fn a_dire_lane_search_far_off_the_map_finds_no_lane_with_progress_zero_not_one() {
    // Dota 7.42a (round-5 run p6lane): a Dire hero asking about (110000, 8000) or (1e6, 8000) got amount 0 at distance
    // 100000, not the 1 that mirrors a Radiant 0; asking about (90000, 8000) it found the lane's far end, amount 0.
    assert_body_completes_for_dire(
        "local found = GetAmountAlongLane(LANE_MID, Vector(90000, 8000, 0)) \
         assert(found.amount < 0.001 and found.distance > 80000 and found.distance < 90000, found.amount .. ' ' .. found.distance) \
         for _, x in ipairs({110000, 1e6}) do \
           found = GetAmountAlongLane(LANE_MID, Vector(x, 8000, 0)) \
           assert(found.amount == 0 and found.distance == 100000, x .. ': ' .. found.amount .. ' ' .. found.distance) \
         end",
    );
}

#[test]
fn no_place_far_off_the_map_is_passable_or_visible() {
    // Dota 7.42a (round-5 run p6loc): IsLocationPassable and IsLocationVisible answered false for (20000, 20000),
    // (30000, 30000), (1.7e8, 2.3e8), (-1e9, 5), (1e12, 1e12), an infinite and a NaN place; bota raised for those the
    // protocol cannot name.
    assert_body_completes(
        "for _, at in ipairs({Vector(20000, 20000, 0), Vector(30000, 30000, 0), Vector(1.7e8, 2.3e8, 0), \
                              Vector(-1e9, 5, 0), Vector(1e12, 1e12, 0), Vector(math.huge, 0, 0), Vector(0 / 0, 0, 0)}) do \
           assert(IsLocationPassable(at) == false, 'passable ' .. at.x) \
           assert(IsLocationVisible(at) == false, 'visible ' .. at.x) \
         end \
         assert(IsRadiusVisible(Vector(1.7e8, 2.3e8, 0), 300) == false, 'radius visible')",
    );
}

#[test]
fn a_distance_to_a_place_far_off_the_map_is_the_plain_float_distance() {
    // Dota 7.42a (round-5 run p6loc): GetUnitToLocationDistance(bot, (1.7e8, 2.3e8)) was 286016096 for a hero near the
    // fountain, its square 8.18e16; an infinite place gave inf and a NaN place gave NaN; bota raised.
    assert_body_completes(
        "local here = bot:GetLocation() \
         for _, at in ipairs({Vector(1.7e8, 2.3e8, 0), Vector(-1e9, 5, 0), Vector(1e12, 1e12, 0)}) do \
           local want = math.sqrt((at.x - here.x) ^ 2 + (at.y - here.y) ^ 2) \
           local got = GetUnitToLocationDistance(bot, at) \
           assert(math.abs(got - want) <= want * 1e-9, 'distance ' .. got .. ' want ' .. want) \
           local squared = GetUnitToLocationDistanceSqr(bot, at) \
           assert(math.abs(squared - want * want) <= want * want * 1e-9, 'squared ' .. squared .. ' want ' .. want * want) \
         end \
         assert(GetUnitToLocationDistance(bot, Vector(math.huge, 0, 0)) == math.huge, 'infinite place') \
         assert(GetUnitToLocationDistanceSqr(bot, Vector(math.huge, 0, 0)) == math.huge, 'infinite place squared') \
         local nothing = GetUnitToLocationDistance(bot, Vector(0 / 0, 0, 0)) \
         assert(nothing ~= nothing, 'a NaN place is no distance')",
    );
}

#[test]
fn facing_a_place_far_off_the_map_is_facing_its_direction() {
    // Dota 7.42a (round-5 run p6loc): IsFacingLocation(far place, 90) agreed with the plain angle to it for finite
    // places, and was false for an infinite and a NaN one; bota raised.
    assert_body_completes(
        "local here = bot:GetLocation() \
         for _, direction in ipairs({Vector(1, 1, 0), Vector(-1, 0.3, 0), Vector(0.2, -1, 0)}) do \
           for _, degrees in ipairs({10, 45, 90, 135, 180}) do \
             local near = bot:IsFacingLocation(here + direction * 5000, degrees) \
             local far = bot:IsFacingLocation(here + direction * 1e9, degrees) \
             assert(near == far, 'facing ' .. degrees .. ' towards ' .. direction.x .. ',' .. direction.y .. ': ' .. tostring(near) .. ' vs ' .. tostring(far)) \
           end \
         end \
         assert(bot:IsFacingLocation(Vector(math.huge, 0, 0), 90) == false, 'infinite place') \
         assert(bot:IsFacingLocation(Vector(0 / 0, 0, 0), 90) == false, 'NaN place')",
    );
}

#[test]
fn the_potential_value_of_a_place_far_off_the_map_is_zero() {
    // Dota 7.42a (round-5 run p6loc): GetUnitPotentialValue answered 0 for every place, far ones included.
    assert_body_completes(
        "for _, at in ipairs({Vector(30000, 30000, 0), Vector(1.7e8, 2.3e8, 0), Vector(math.huge, 0, 0), Vector(0 / 0, 0, 0)}) do \
           assert(GetUnitPotentialValue(bot, at, 500) == 0, 'potential value at ' .. at.x) \
         end",
    );
}

#[test]
fn the_height_level_of_a_place_far_off_the_map_is_that_of_any_place_off_the_map() {
    // Dota 7.42a (round-5 run p6height) answers off the map from a height field the host has no data for (5 east
    // and west of the map, 1 north and south); bota answers one tier for every place off it, and must not raise.
    assert_body_completes(
        "local off_the_map = GetHeightLevel(Vector(20000, 20000, 0)) \
         for _, at in ipairs({Vector(30000, 30000, 0), Vector(1.7e8, 2.3e8, 0), Vector(-1e9, 5, 0), \
                              Vector(math.huge, 0, 0), Vector(0 / 0, 0, 0)}) do \
           assert(GetHeightLevel(at) == off_the_map, 'height level at ' .. at.x) \
         end",
    );
}

/// One `Think` of `body` for a Radiant `hero` (key as Dota names it) at the opening; the body must return.
#[track_caller]
pub(crate) fn assert_body_completes_as(hero: &str, body: &str) {
    let hero = bota_core::hero_by_key(hero).expect("hero key");
    let (_, sessions) =
        support::local_with_modifiers(&[(Team::Radiant, hero), (Team::Dire, hero)], Vec::new());
    let source = format!(
        "function Think()\n local bot = GetBot()\n {body}\n bot:Action_MoveToLocation(Vector(1, 2, 0))\nend"
    );
    let mut lua = workshop_team(Team::Radiant, SlotId(0), hero, &source);
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.iter().any(|order| order.order
            == Order::Move {
                target: Target::Pos(Vec2::from_ints(9217, 9218))
            }),
        "the body must return so the closing move is issued: {:?}",
        turn.bots[0].orders
    );
}

/// Lua asserting `GetAbilityInSlot(slot)` for slots 0-40 against `rows` ("slot name hidden max", one per line); every
/// slot no row names must be empty. A `hidden` of `unchecked` leaves `IsHidden` out of the row.
pub(crate) fn slot_table_body(rows: &str) -> String {
    let mut table = String::new();
    for row in rows.lines().map(str::trim).filter(|row| !row.is_empty()) {
        let [slot, name, hidden, max] = row.split_whitespace().collect::<Vec<_>>()[..] else {
            panic!("row {row}");
        };
        let hidden = if hidden == "unchecked" { "nil" } else { hidden };
        table.push_str(&format!("[{slot}] = {{'{name}', {hidden}, {max}}}, "));
    }
    format!(
        "local expected = {{{table}}}
         for slot = 0, 40 do
            local ability, want = bot:GetAbilityInSlot(slot), expected[slot]
            local name = ability and ability:GetName() or 'nil'
            assert(name == (want and want[1] or 'nil'), 'slot ' .. slot .. ' holds ' .. name .. ', Dota ' .. (want and want[1] or 'nil'))
            if want then
                assert(want[2] == nil or ability:IsHidden() == want[2], 'slot ' .. slot .. ' ' .. name .. ' IsHidden ' .. tostring(ability:IsHidden()))
                assert(ability:GetMaxLevel() == want[3], 'slot ' .. slot .. ' ' .. name .. ' GetMaxLevel ' .. ability:GetMaxLevel())
            end
         end"
    )
}

#[test]
fn snipers_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Sniper): the hero's abilities in its own order with the innate Keen Scope at 4 and
    // the shard's Concussive Grenade at 3 (both hidden), the talents from 6, the Attribute Bonus at 14. Talents answer
    // GetMaxLevel() 4. bota seats every innate at 6 and the talents from 7, so a pack picking talents by slot takes
    // the wrong one.
    assert_body_completes_as(
        "npc_dota_hero_sniper",
        &slot_table_body(
            "0 sniper_shrapnel false 4
             1 sniper_headshot false 4
             2 sniper_take_aim false 4
             3 sniper_concussive_grenade true 1
             4 sniper_keen_scope true 1
             5 sniper_assassinate false 3
             6 special_bonus_unique_sniper_5 false 4
             7 special_bonus_unique_sniper_headshot_damage false 4
             8 special_bonus_unique_sniper_6 false 4
             9 special_bonus_unique_sniper_1 false 4
             10 special_bonus_unique_sniper_4 false 4
             11 special_bonus_unique_sniper_shrapnel_damage false 4
             12 special_bonus_unique_sniper_2 false 4
             13 special_bonus_unique_sniper_3 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn lichs_innate_death_charge_sits_in_slot_four_and_is_not_hidden() {
    // Dota 7.42a (round-5 run probe8, Lich): Death Charge is the hero's fifth ability (slot 4) and answers IsHidden()
    // false; the scepter's Ice Spire at 3 is hidden; talents 6-13, Attribute Bonus 14.
    assert_body_completes_as(
        "npc_dota_hero_lich",
        &slot_table_body(
            "0 lich_frost_nova false 4
             1 lich_frost_shield false 4
             2 lich_sinister_gaze false 4
             3 lich_ice_spire true 1
             4 lich_death_charge false 1
             5 lich_chain_frost false 3
             6 special_bonus_unique_lich_8 false 4
             7 special_bonus_unique_lich_6 false 4
             8 special_bonus_unique_lich_2 false 4
             9 special_bonus_unique_lich_3 false 4
             10 special_bonus_unique_lich_4 false 4
             11 special_bonus_unique_lich_7 false 4
             12 special_bonus_unique_lich_1 false 4
             13 special_bonus_unique_lich_5 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn phantom_assassins_abilities_sit_in_dotas_order() {
    // Dota 7.42a (round-5 run probe8, Phantom Assassin): Blur at 2, the shard's Fan of Knives at 3 (hidden), the innate
    // Immaterial at 4; bota answers Immaterial, Blur, Fan of Knives at 2-4.
    assert_body_completes_as(
        "npc_dota_hero_phantom_assassin",
        &slot_table_body(
            "0 phantom_assassin_stifling_dagger false 4
             1 phantom_assassin_phantom_strike false 4
             2 phantom_assassin_blur false 1
             3 phantom_assassin_fan_of_knives true 1
             4 phantom_assassin_immaterial false 4
             5 phantom_assassin_coup_de_grace false 3
             6 special_bonus_unique_phantom_assassin_4 false 4
             7 special_bonus_unique_phantom_assassin_7 false 4
             8 special_bonus_unique_phantom_assassin_3 false 4
             9 special_bonus_unique_phantom_assassin_5 false 4
             10 special_bonus_unique_phantom_assassin_6 false 4
             11 special_bonus_unique_phantom_assassin_strike_aspd false 4
             12 special_bonus_unique_phantom_assassin_2 false 4
             13 special_bonus_unique_phantom_assassin false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn a_talent_answers_a_max_level_of_four() {
    // Dota 7.42a (round-4 run probe5 and round-5 run probe8, all ten heroes of each): every talent answered
    // GetMaxLevel() 4 and GetLevel() 0 before it was learned; bota answers 1.
    assert_body_completes(
        "for slot = 7, 14 do \
            local talent = bot:GetAbilityInSlot(slot) \
            assert(talent:IsTalent() and talent:GetMaxLevel() == 4, 'slot ' .. slot .. ' max level ' .. talent:GetMaxLevel()) \
         end",
    );
}
