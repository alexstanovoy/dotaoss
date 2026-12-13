//! Dota 7.42a (build 6997) conformance tests from the Round-6 Workshop bots audit.
use crate::{dota_conformance::workshop_team, support};
use dotaoss_client::IssuedOrder;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, Order, SlotId, Target, Team, Vec2,
};

#[test]
fn combine_locked_stackables_still_merge_charges_while_blocking_recipes_and_wards() {
    // Dota 7.42a (round-6 probes): ActionImmediate_SetItemCombineLock(it, true) marks any inventory
    // item (including Tango, Mango, Observer Ward, and Town Portal Scroll) locked, blocks cross-item
    // combines (Observer + Sentry stay separate), and still merges same-item charges into the locked
    // stack (Tango 3->6, Mango 1->2, Observer 1->2) even when empty inventory slots exist.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().seats[0].gold = 5000;
    let buys: Vec<_> = [ItemId::TANGO, ItemId::MANGO, ItemId::OBSERVER_WARD]
        .into_iter()
        .map(|item| {
            sessions[0]
                .issue(IssuedOrder::hero(Order::Buy { item }))
                .expect("buy")
        })
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&buys, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lock_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            for _, s in ipairs({0, 1, 2}) do
                local it = bot:GetItemInSlot(s)
                assert(it ~= nil, 'missing slot ' .. s)
                bot:ActionImmediate_SetItemCombineLock(it, true)
            end
         end",
    );
    let turn = lock_lua.think(&sessions[0]).expect("lock think");
    support::assert_ran_clean(&turn);
    let issued: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|o| sessions[0].issue(*o).expect("issue lock"))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&issued, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let buys2: Vec<_> = [
        ItemId::TANGO,
        ItemId::MANGO,
        ItemId::OBSERVER_WARD,
        ItemId::SENTRY_WARD,
    ]
    .into_iter()
    .map(|item| {
        sessions[0]
            .issue(IssuedOrder::hero(Order::Buy { item }))
            .expect("buy2")
    })
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&buys2, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut check_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            local t0 = bot:GetItemInSlot(0)
            local m1 = bot:GetItemInSlot(1)
            local o2 = bot:GetItemInSlot(2)
            local s3 = bot:GetItemInSlot(3)
            assert(t0:IsCombineLocked() and t0:GetCurrentCharges() == 6, 'locked tango must merge 3->6, got ' .. t0:GetCurrentCharges())
            assert(m1:IsCombineLocked() and m1:GetCurrentCharges() == 2, 'locked mango must merge 1->2, got ' .. m1:GetCurrentCharges())
            assert(o2:IsCombineLocked() and o2:GetCurrentCharges() == 2, 'locked observer must merge 1->2, got ' .. o2:GetCurrentCharges())
            assert(s3 ~= nil and s3:GetName() == 'item_ward_sentry' and not s3:IsCombineLocked(), 'sentry stays separate from locked observer')
         end",
    );
    support::assert_ran_clean(&check_lua.think(&sessions[0]).expect("check think"));
}

#[test]
fn workshop_sell_item_away_from_shop_does_not_mark_or_auto_sell_on_return() {
    // Dota 7.42a (round-6 probes): calling ActionImmediate_SellItem(boots) away from all shops
    // does not mark the item for sell (IsMarkedForSell() == false) and does not auto-sell it when
    // the hero returns to its fountain.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    local.world_mut().seats[0].gold = 5000;
    let buy = sessions[0]
        .issue(IssuedOrder::hero(Order::Buy {
            item: ItemId::BOOTS,
        }))
        .expect("buy boots");
    let away = sessions[0]
        .issue(IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: support::OPEN_MID,
            },
        }))
        .expect("tp mid");
    support::step_accepted(&mut local, &mut sessions, &[&[buy, away], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut sell_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(bot:DistanceFromFountain() > 2000, 'away from fountain')
            bot:ActionImmediate_SellItem(bot:GetItemInSlot(0))
         end",
    );
    let turn = sell_lua.think(&sessions[0]).expect("sell think");
    support::assert_ran_clean(&turn);
    let issued: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|o| sessions[0].issue(*o).expect("issue sell"))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&issued, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let home_spot =
        dotaoss_core::fountain_pos(local.world().map, Team::Radiant) + Vec2::from_ints(300, 300);
    let home = sessions[0]
        .issue(IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: home_spot },
        }))
        .expect("tp home");
    support::step_accepted(&mut local, &mut sessions, &[&[home], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut check_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(bot:DistanceFromFountain() == 0, 'back at fountain: ' .. bot:DistanceFromFountain())
            local it = bot:GetItemInSlot(0)
            assert(it ~= nil and it:GetName() == 'item_boots', 'boots must remain unsold after returning to fountain')
         end",
    );
    support::assert_ran_clean(&check_lua.think(&sessions[0]).expect("check think"));
}

#[test]
fn linear_projectiles_expose_nonzero_velocity_real_radius_and_handle_lookup() {
    // Dota 7.42a (round-6 probe): GetLinearProjectiles() reports each flight's real velocity vector,
    // real radius (not hardcoded 100), and integer handle accepted by GetLinearProjectileByHandle().
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::MIRANA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 2 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ]
    .into_iter()
    .map(|o| sessions[0].issue(o).expect("setup"))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let arrow_slot = sessions[0]
        .own_hero()
        .expect("mirana")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SACRED_ARROW)
        .expect("arrow slot") as u8;
    let cast = sessions[0]
        .issue(IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(arrow_slot),
            target: Target::Pos(at + Vec2::from_ints(1200, 0)),
        }))
        .expect("cast arrow");
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    for _ in 0..30 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|p| !p.homing)
        {
            break;
        }
    }
    assert!(
        sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|p| !p.homing),
        "Sacred Arrow linear projectile must be airborne"
    );

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::MIRANA,
        "function Think()
            local projs = GetLinearProjectiles()
            assert(#projs >= 1, 'at least one linear projectile')
            local p = projs[1]
            local spd = p.velocity:Length2D()
            assert(spd > 500, 'linear projectile velocity must be nonzero, got ' .. spd)
            assert(p.radius ~= 100 and p.radius > 0, 'linear projectile radius must not be hardcoded 100, got ' .. tostring(p.radius))
            assert(type(p.handle) == 'number', 'linear projectile must expose numeric handle')
            local by_h = GetLinearProjectileByHandle(p.handle)
            assert(by_h ~= nil, 'GetLinearProjectileByHandle must find live projectile')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

// --- R6-9: Dead allied courier distances & off-map/NaN action coordinates ---

#[test]
fn dead_allied_courier_reports_numeric_secret_shop_and_fountain_distances() {
    // Dota 7.42a (round-6 probe): killing a courier at mid (0, 0) or inside the fountain keeps
    // DistanceFromSecretShop() and DistanceFromFountain() reporting the exact numeric distances
    // from its death position (5034 / 9034 at mid; 8529 / 0 in fountain). DotaOSS omits fallen
    // couriers in distances.rs, returning nil for DistanceFromSecretShop() and falling back to
    // world origin for DistanceFromFountain().
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        local seen_alive, alive_sec, alive_fnt = false, nil, nil
        function Think()
            local c = GetCourierForPlayer(GetBot():GetPlayerID())
            assert(c ~= nil, 'courier handle must exist')
            if c:IsAlive() then
                seen_alive = true
                alive_sec = c:DistanceFromSecretShop()
                alive_fnt = c:DistanceFromFountain()
                assert(type(alive_sec) == 'number' and type(alive_fnt) == 'number', 'alive distances')
            else
                assert(seen_alive, 'saw courier alive before death')
                assert(GetCourierState(c) == COURIER_STATE_DEAD, 'dead state')
                local d_sec = c:DistanceFromSecretShop()
                assert(
                    type(d_sec) == 'number' and math.abs(d_sec - alive_sec) <= 200,
                    'dead courier DistanceFromSecretShop=' .. tostring(d_sec) .. ' want~=' .. tostring(alive_sec)
                )
                local d_fnt = c:DistanceFromFountain()
                assert(
                    type(d_fnt) == 'number' and math.abs(d_fnt - alive_fnt) <= 200,
                    'dead courier DistanceFromFountain=' .. tostring(d_fnt) .. ' want~=' .. tostring(alive_fnt)
                )
            end
        end
        "#,
    );
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(
        SlotId(0),
        None,
        dotaoss_proto::Cheat::StartGame,
        &mut Vec::new(),
    );
    let courier = world.seats[0].courier.expect("radiant courier");
    let dire = world.seats[1].unit.expect("dire hero");
    let at = world.transform.get(dire).expect("dire pos").pos + Vec2::from_ints(100, 0);
    world.transform.get_mut(courier).expect("courier pos").pos = at;
    world.forget_walk(courier);
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 2);
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("alive think"));

    let seen = sessions[1]
        .current()
        .expect("dire view")
        .units
        .iter()
        .find(|unit| unit.kind == dotaoss_proto::UnitKind::Courier && unit.owner == Some(SlotId(0)))
        .expect("radiant courier visible to dire")
        .id;
    let attack = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(seen),
    });
    support::step_issued(&mut local, &mut sessions, 1, &[attack]);
    let mut fell = false;
    for _ in 0..300 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if local.world_mut().seats[0].courier_left > 0 {
            fell = true;
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("dead think"));
            break;
        }
    }
    assert!(fell, "radiant courier died");
}

#[test]
fn actions_accept_off_map_and_nan_locations_without_raising() {
    // Dota 7.42a (round-6 probe): Action_MoveToLocation, Action_UseAbilityOnLocation, and
    // ActionQueue_UseAbilityOnLocation accept far off-map vectors (1e6, 1e6, 0) and NaN vectors
    // without throwing a Lua runtime error. DotaOSS raises "Vector position is outside protocol
    // coordinates" via vector::position.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let learn = sessions[0]
        .issue(IssuedOrder::hero(Order::Learn {
            slot: dotaoss_proto::AbilitySlot(0),
        }))
        .expect("learn dragon slave");
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        function Think()
            local bot = GetBot()
            local ab = bot:GetAbilityInSlot(0)
            assert(ab ~= nil and ab:GetLevel() >= 1, 'dragon slave learned')
            for _, point in ipairs({ Vector(1e6, 1e6, 0), Vector(0 / 0, 0 / 0, 0) }) do
                bot:Action_MoveToLocation(point)
                bot:Action_UseAbilityOnLocation(ab, point)
                bot:ActionQueue_UseAbilityOnLocation(ab, point)
            end
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}
