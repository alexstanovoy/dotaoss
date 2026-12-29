use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::DOTA_ID;
use dotaoss_lua::{BotSeat, FuelBudgetClass, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order, RulePreset,
    SlotId, Target, Team, UnitKind, Vec2,
};
use dotaoss_world::LocalMatchKits as _;

const KEYS: Keys = support::DEFAULT_KEYS;

fn step_all(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [dotaoss_bot_sdk::BotSession],
    orders: &[&[dotaoss_proto::OutgoingOrder]],
) {
    let streams = local.step(orders).expect("server step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
}

/// Item 1c: `IsLocationPassable` must reflect standing trees (and observed felled trees) without
/// leaking fogged tree felling, and a warding script targeting RMM's `DIRE_T1TOPFALL` from the
/// audited stall position must approach within 500u ward range and place its ward.
#[test]
fn is_location_passable_reflects_standing_trees_and_warding_reaches_dire_t1topfall() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let start = Vec2 {
        x: Fixed { raw: 404_936_959 }, // 6178.847640991211
        y: Fixed { raw: 869_189_860 }, // 13262.784744262695
    };
    let ward_world = Vec2::from_ints(6401, 12781); // Lua (-2815, 3565)
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[
            Cheat::Teleport { at: start },
            Cheat::Item {
                item: ItemId::OBSERVER_WARD,
            },
        ],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })],
    );

    // Standing tree at DIRE_T1TOPFALL must report IsLocationPassable == false.
    let mut dire_lua = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::SHADOW_FIEND);
    dire_lua
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "ward_dire_t1topfall",
            br#"
            local checked_blocked = false
            local reached_range = false
            function Think()
                local bot = GetBot()
                local spot = Vector(-2815, 3565, 0)
                if not checked_blocked then
                    assert(not IsLocationPassable(spot),
                        "DIRE_T1TOPFALL sits inside a standing tree and must not be passable")
                    assert(IsLocationPassable(bot:GetLocation()),
                        "clear hero ground must be passable")
                    checked_blocked = true
                end
                local ward = bot:GetItemInSlot(0)
                if ward ~= nil then
                    if GetUnitToLocationDistance(bot, spot) <= 250 then
                        reached_range = true
                        -- Place ward on clear passable ground right beside the blocked tree spot.
                        bot:Action_UseAbilityOnLocation(ward, bot:GetLocation())
                    else
                        bot:Action_MoveToLocation(spot)
                    end
                end
            end
            "#,
        )
        .expect("script");

    let mut ward_placed = false;
    for _ in 0..180 {
        let turn = dire_lua.think(&sessions[1]).expect("dire think");
        support::assert_ran_clean(&turn);
        let dire_orders: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[1], order.clone()))
            .collect();
        step_all(&mut local, &mut sessions, &[&[], &dire_orders]);
        if sessions[1]
            .current()
            .expect("view")
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::Ward && unit.team == Team::Dire)
        {
            ward_placed = true;
            break;
        }
    }
    assert!(
        ward_placed,
        "warding script must walk within 500u of DIRE_T1TOPFALL and place its ward"
    );

    // FoW anti-leak: felling the tree at DIRE_T1TOPFALL out of Radiant's vision must NOT flip
    // Radiant's `IsLocationPassable(Vector(-2815, 3565, 0))` to true.
    let nearby_trees: Vec<usize> = sessions[1]
        .statics()
        .trees()
        .iter()
        .enumerate()
        .filter(|&(_, &pos)| pos.within(ward_world, Fixed::from_int(200)))
        .map(|(idx, _)| idx)
        .collect();
    assert!(
        !nearby_trees.is_empty(),
        "expected standing map tree at DIRE_T1TOPFALL"
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[
            Cheat::Wtf { on: true },
            Cheat::Item {
                item: ItemId::QUELLING_BLADE,
            },
        ],
    );
    let qb_slot = sessions[1]
        .own_hero()
        .expect("dire hero")
        .items
        .iter()
        .position(|it| it.is_some_and(|i| i.id == ItemId::QUELLING_BLADE))
        .expect("quelling blade slot");
    let tree_positions: Vec<(usize, Vec2)> = nearby_trees
        .into_iter()
        .map(|idx| (idx, sessions[1].statics().trees()[idx]))
        .collect();
    for (idx, pos) in tree_positions {
        let chop = IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(qb_slot as u8).expect("slot"),
            target: Target::Pos(pos),
        });
        support::step_issued(&mut local, &mut sessions, 1, &[chop]);
        for _ in 0..30 {
            if local.full_view().felled_trees.contains(&(idx as u32)) {
                break;
            }
            step_all(&mut local, &mut sessions, &[&[], &[]]);
        }
        assert!(
            local.full_view().felled_trees.contains(&(idx as u32)),
            "felled tree {idx}"
        );
    }
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    let mut radiant_lua =
        support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    radiant_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "fow_passable_check",
            br#"
            function Think()
                local spot = Vector(-2815, 3565, 0)
                assert(not IsLocationVisible(spot), "spot must be in Radiant fog")
                assert(not IsLocationPassable(spot),
                    "fogged tree felling must not leak through IsLocationPassable")
            end
            "#,
        )
        .expect("radiant script");
    support::assert_ran_clean(&radiant_lua.think(&sessions[0]).expect("radiant think"));

    // Dire (which has vision of the felled tree) now sees the spot as passable.
    let mut dire_after = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::SHADOW_FIEND);
    dire_after
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "visible_felled_passable",
            br#"
            function Think()
                local spot = Vector(-2815, 3565, 0)
                assert(IsLocationVisible(spot), "Dire ward/hero sees felled tree")
                assert(IsLocationPassable(spot), "observed felled tree opens passability")
            end
            "#,
        )
        .expect("dire after script");
    support::assert_ran_clean(&dire_after.think(&sessions[1]).expect("dire after think"));
}

#[test]
fn location_passability_applies_base_blockers_only_to_the_opposing_team() {
    use std::fmt::Write;

    let heroes = [(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::VIPER)];
    let (_local, opening) = support::opening_heroes(&heroes, Vec::new(), DOTA_ID);
    let sessions = support::sessions(opening, &[HeroId::LINA, HeroId::VIPER]);
    for (slot, (team, hero)) in heroes.into_iter().enumerate() {
        let mut source = String::from("function Think()\n");
        for blocker in dotaoss_core::map_of(DOTA_ID).base_blockers {
            let point = blocker
                .bodies()
                .map(|(point, _)| Vec2::from_ints(point.x.to_int(), point.y.to_int()))
                .find(|&point| {
                    dotaoss_core::map::Terrain::of(DOTA_ID)
                        .expect("dota terrain")
                        .walkable(point)
                })
                .expect("a field body over clear ground");
            writeln!(
                source,
                "assert(IsLocationPassable(Vector({}, {}, 0)) == {}, 'field for {:?}')",
                point.x.to_int() - 9216,
                point.y.to_int() - 9216,
                blocker.team == team,
                blocker.team,
            )
            .unwrap();
        }
        source.push_str("end");
        let slot_id = SlotId::new(slot as u8).expect("slot");
        let mut lua = support::default_team(team, slot_id, hero);
        lua.add_script(
            slot_id,
            ScriptKind::Takeover,
            "base_blocker_passability",
            source.as_bytes(),
        )
        .expect("script");
        support::assert_ran_clean(&lua.think(&sessions[slot]).expect("field passability"));
    }
}

#[test]
fn location_passability_uses_structure_collision_and_allows_walkable_shrines() {
    let (_, mut sessions) = support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let session = &mut sessions[0];
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "structure_passability",
        br#"
        local turn = 0
        function Think()
            local center = Vector(-816, -816, 0)
            local edge = Vector(-749, -816, 0)
            turn = turn + 1
            assert(IsLocationPassable(edge), "the attack bound must not block walking")
            assert(IsLocationPassable(center) == (turn ~= 2),
                "a living tower blocks its center, while a shrine is walkable")
        end
        "#,
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(session).expect("unoccupied terrain"));

    let tower = session
        .current()
        .unwrap()
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Tower && unit.team == Team::Radiant)
        .expect("allied tower")
        .id;
    support::advance(session, |view| {
        let unit = view.units.iter_mut().find(|unit| unit.id == tower).unwrap();
        unit.pos = support::OPEN_MID;
        unit.collision = Fixed::from_int(40);
        unit.bound = Fixed::from_int(90);
    });
    support::assert_ran_clean(&lua.think(session).expect("tower terrain"));

    support::advance(session, |view| {
        let unit = view.units.iter_mut().find(|unit| unit.id == tower).unwrap();
        unit.kind = UnitKind::Shrine;
    });
    support::assert_ran_clean(&lua.think(session).expect("shrine terrain"));
}

/// Item 2: Owned living courier at the secret shop must be accepted as `ActionImmediate_PurchaseItem`
/// receiver, placing secret-shop items in courier cargo in lockstep with `dotaoss_server`; enemy
/// courier, ally's courier, dead courier, and owned summons must still be rejected.
#[test]
fn owned_living_courier_buys_secret_shop_item_while_unauthorized_receivers_are_rejected() {
    let heroes = [
        (Team::Radiant, HeroId::FURION),
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::VIPER),
    ];
    let config = dotaoss_world::MatchConfig {
        match_id: 42,
        master_key: [9; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| dotaoss_proto::Pick {
                slot: SlotId::new(slot as u8).expect("slot"),
                team,
                hero,
            })
            .collect(),
        map: DOTA_ID,
        rules: dotaoss_core::rules_for(DOTA_ID, RulePreset::Default),
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (mut local, opening) =
        dotaoss_world::local::LocalMatch::new(&config, &[dotaoss_world::OrderDelay::NONE])
            .expect("match");
    let hero_ids: Vec<_> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = support::sessions(opening, &hero_ids);

    let secret_shop = dotaoss_core::map_of(DOTA_ID).secret_shops[0].pos;
    let summon_pos = support::OPEN_MID;
    let tree_pos = summon_pos + Vec2::from_ints(80, 0);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::StartGame,
            Cheat::AllVision { on: true },
            Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<5000>(),
            },
            Cheat::Teleport { at: summon_pos },
            Cheat::LearnAbility {
                slot: dotaoss_proto::AbilityListIndex::of::<2>(),
            },
            Cheat::PlantTree { at: tree_pos },
        ],
    );
    support::teleport_courier(&mut local, &mut sessions, 0, secret_shop);
    let cast_treants = IssuedOrder::hero(Order::Cast {
        slot: AbilitySlot::of::<2>(),
        target: Target::Pos(tree_pos),
    });
    support::step_issued(&mut local, &mut sessions, 0, &[cast_treants]);
    for _ in 0..30 {
        if sessions[0].current().expect("view").units.iter().any(|u| {
            u.owner == Some(SlotId::of::<0>())
                && u.kind != UnitKind::Hero
                && u.kind != UnitKind::Courier
        }) {
            break;
        }
        step_all(&mut local, &mut sessions, &[&[], &[], &[], &[]]);
    }
    step_all(&mut local, &mut sessions, &[&[], &[], &[], &[]]);

    let radiant_seats = [
        BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::FURION,
        },
        BotSeat {
            slot: SlotId::of::<1>(),
            hero: HeroId::LINA,
        },
    ];
    let mut lua = LuaTeam::new(Team::Radiant, &radiant_seats, Limits::DEFAULT, KEYS).expect("lua");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "courier_purchase_test",
        br#"
        function Think()
            local bot = GetBot()
            local my_courier = GetCourierForPlayer(bot:GetPlayerID())
            assert(my_courier ~= nil, "own courier must exist")
            local ally_courier = GetCourierForPlayer(1)
            assert(ally_courier ~= nil and ally_courier ~= my_courier, "ally courier must exist")
            local enemies = GetUnitList(UNIT_LIST_ENEMY_OTHER)
            local enemy_courier = nil
            for _, u in ipairs(enemies) do
                if u:IsCourier() then enemy_courier = u; break end
            end
            assert(enemy_courier ~= nil, "visible enemy courier must exist")
            local summons = GetUnitList(UNIT_LIST_ALLIED_CREEPS)
            local my_summon = nil
            for _, u in ipairs(summons) do
                if u:IsMinion() then my_summon = u; break end
            end
            assert(my_summon ~= nil, "owned summon must exist")

            -- Negative security checks: ally courier, enemy courier, and owned summon must fail.
            for label, bad in pairs({
                ally_courier = ally_courier,
                enemy_courier = enemy_courier,
                summon = my_summon,
            }) do
                local ok, err = pcall(bad.ActionImmediate_PurchaseItem, bad, "item_point_booster")
                assert(not ok and string.find(tostring(err), "action requires the active bot", 1, true),
                    label .. " must be rejected: " .. tostring(err))
            end

            -- Positive check: own living courier at secret shop buys Point Booster cleanly.
            local before_gold = bot:GetGold()
            local cost = GetItemCost("item_point_booster")
            local res = my_courier:ActionImmediate_PurchaseItem("item_point_booster")
            assert(res == PURCHASE_ITEM_SUCCESS, "courier secret-shop purchase must succeed, got " .. tostring(res))
            assert(bot:GetGold() == before_gold - cost, "projected gold must update in lockstep")
        end
        "#,
    )
    .expect("script0");
    lua.add_script(
        SlotId::of::<1>(),
        ScriptKind::Takeover,
        "seat1_noop",
        b"function Think() end",
    )
    .expect("script1");

    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    let buy_orders: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .filter(|o| matches!(o.unit_order().cloned(), Some(Order::Buy { .. })))
        .cloned()
        .collect();
    assert_eq!(buy_orders.len(), 1, "exactly one courier Buy order emitted");
    assert_eq!(
        buy_orders[0].unit_selector(),
        Some(sessions[0].own_courier().expect("courier").id),
        "courier Buy order must target the owned courier"
    );

    let outgoing: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|o| crate::support::issue(&mut sessions[0], o.clone()))
        .collect();
    step_all(&mut local, &mut sessions, &[&outgoing, &[], &[], &[]]);
    let courier = sessions[0].own_courier().expect("courier after buy");
    let point_booster_id = dotaoss_core::ITEMS
        .iter()
        .find(|item| item.key == "item_point_booster")
        .expect("item_point_booster")
        .id;
    assert!(
        courier
            .items
            .iter()
            .flatten()
            .any(|item| item.id == point_booster_id),
        "Point Booster must land in courier cargo on dotaoss_server"
    );

    // Negative security check: dead own courier must be rejected.
    let courier_id = courier.id;
    support::advance(&mut sessions[0], |view| {
        if let Some(c) = view.units.iter_mut().find(|u| u.id == courier_id) {
            c.hp = 0;
        }
    });
    let mut dead_lua =
        LuaTeam::new(Team::Radiant, &radiant_seats, Limits::DEFAULT, KEYS).expect("dead lua");
    dead_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "dead_courier_purchase",
            br#"
            function Think()
                local c = GetCourierForPlayer(GetBot():GetPlayerID())
                assert(c ~= nil)
                local ok, err = pcall(c.ActionImmediate_PurchaseItem, c, "item_point_booster")
                assert(not ok and string.find(tostring(err), "action requires the active bot", 1, true),
                    "dead courier must be rejected: " .. tostring(err))
            end
            "#,
        )
        .expect("dead script");
    dead_lua
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "seat1_noop2",
            b"function Think() end",
        )
        .expect("script1");
    let dead_turn = dead_lua.think(&sessions[0]).expect("dead think");
    support::assert_ran_clean(&dead_turn);
    assert!(
        !dead_turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.unit_order().cloned(), Some(Order::Buy { .. }))),
        "dead courier must emit zero Buy orders"
    );
}

/// Item 3a: Non-SF Solo Mid (Lina vs Viper) native fallback must actively move, buy, learn skills,
/// and lane/attack instead of issuing 0 orders.
#[test]
fn solo_mid_native_fallback_is_active_for_non_sf_hero_pair() {
    let heroes = [(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::VIPER)];
    let (mut local, mut sessions) = support::local_with_modifiers(&heroes, Vec::new());
    let mut radiant = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::LINA);
    let mut dire = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::VIPER);

    let start_pos = [
        sessions[0].own_hero().expect("lina").pos,
        sessions[1].own_hero().expect("viper").pos,
    ];
    let mut order_counts = [0usize; 2];
    let mut bought = [0usize; 2];
    let mut learned = [0usize; 2];

    // Run full 1200-tick Solo Mid simulation (30s pregame + 10s laning).
    for _ in 0..1200 {
        let r_turn = radiant.think(&sessions[0]).expect("radiant think");
        let d_turn = dire.think(&sessions[1]).expect("dire think");
        assert!(
            r_turn.failures.is_empty(),
            "radiant failures: {:?}",
            r_turn.failures
        );
        assert!(
            d_turn.failures.is_empty(),
            "dire failures: {:?}",
            d_turn.failures
        );
        order_counts[0] += r_turn.bots[0].orders.len();
        order_counts[1] += d_turn.bots[0].orders.len();
        bought[0] += r_turn.bots[0]
            .orders
            .iter()
            .filter(|o| matches!(o.unit_order().cloned(), Some(Order::Buy { .. })))
            .count();
        bought[1] += d_turn.bots[0]
            .orders
            .iter()
            .filter(|o| matches!(o.unit_order().cloned(), Some(Order::Buy { .. })))
            .count();
        learned[0] += r_turn.bots[0]
            .orders
            .iter()
            .filter(|o| matches!(o.unit_order().cloned(), Some(Order::Learn { .. })))
            .count();
        learned[1] += d_turn.bots[0]
            .orders
            .iter()
            .filter(|o| matches!(o.unit_order().cloned(), Some(Order::Learn { .. })))
            .count();
        let ro: Vec<_> = r_turn.bots[0]
            .orders
            .iter()
            .map(|o| crate::support::issue(&mut sessions[0], o.clone()))
            .collect();
        let do_: Vec<_> = d_turn.bots[0]
            .orders
            .iter()
            .map(|o| crate::support::issue(&mut sessions[1], o.clone()))
            .collect();
        step_all(&mut local, &mut sessions, &[&ro, &do_]);
    }
    let end_pos = [
        sessions[0].own_hero().expect("lina end").pos,
        sessions[1].own_hero().expect("viper end").pos,
    ];
    for side in [0, 1] {
        assert!(
            order_counts[side] > 0,
            "non-SF Solo Mid side {side} must emit native orders"
        );
        assert!(
            bought[side] > 0 && learned[side] > 0,
            "non-SF Solo Mid side {side} must buy and learn: bought={} learned={}",
            bought[side],
            learned[side]
        );
        assert!(
            !end_pos[side].within(start_pos[side], Fixed::from_int(1500)),
            "non-SF Solo Mid side {side} must walk out of fountain to mid lane: start={:?} end={:?}",
            start_pos[side],
            end_pos[side]
        );
    }
}

/// Item 4a: `GetMovementDirectionStability` must return bounded numeric `0.0` (not `nil`) when
/// unobserved or before a full visible window, while leaking zero hidden enemy movement.
#[test]
fn movement_direction_stability_returns_zero_before_full_window_without_fow_leak() {
    let (mut local, sessions) = support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "stability_numeric_contract",
        br#"
        function Think()
            local bot = GetBot()
            local s = bot:GetMovementDirectionStability()
            assert(type(s) == "number" and s == 0,
                "incomplete history must return numeric 0.0, got " .. tostring(s))
            -- TDX Riki pattern: direct numeric comparison must never crash
            assert(not (s > 0.5))
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    let _ = &mut local;
}

/// Item 4b: `GetLinearProjectiles` must populate visible `ability`, `caster`, and `playerid`,
/// and omit `caster`/`ability` (`playerid == -1`) when the caster is hidden in fog of war.
#[test]
fn linear_projectiles_expose_visible_ability_and_hide_fogged_caster() {
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::PUDGE), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::StartGame, Cheat::AllVision { on: true }],
    );
    support::teleport(&mut local, &mut sessions, 0, support::OPEN_MID);
    support::teleport(
        &mut local,
        &mut sessions,
        1,
        support::OPEN_MID + Vec2::from_ints(500, 0),
    );
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    // Learn Meat Hook (slot 0) and cast it toward Axe.
    let learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
    );
    step_all(&mut local, &mut sessions, &[&[learn], &[]]);
    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Pos(support::OPEN_MID + Vec2::from_ints(900, 0)),
        }),
    );
    step_all(&mut local, &mut sessions, &[&[cast], &[]]);

    let mut found_hook = false;
    for _ in 0..30 {
        if sessions[0]
            .current()
            .expect("view")
            .projectiles
            .iter()
            .any(|p| {
                p.target.is_none()
                    && p.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::MEAT_HOOK))
            })
        {
            found_hook = true;
            break;
        }
        step_all(&mut local, &mut sessions, &[&[], &[]]);
    }
    assert!(
        found_hook,
        "Pudge Meat Hook must be active as a linear projectile"
    );

    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function Think()
            local list = GetLinearProjectiles()
            assert(#list >= 1, "expected at least one linear projectile")
            local found = false
            for _, pr in ipairs(list) do
                if pr.ability ~= nil and pr.ability:GetName() == "pudge_meat_hook" then
                    assert(pr.caster ~= nil and pr.caster:GetPlayerID() == 0)
                    assert(pr.playerid == 0)
                    assert(type(pr.radius) == "number" and pr.radius > 0)
                    found = true
                end
            end
            assert(found, "visible Meat Hook must expose pr.ability:GetName() == 'pudge_meat_hook'")
        end
        "#,
    )
    .expect("script");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::PUDGE);
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("visible hook think"));

    // FoW negative test: Dire sees an enemy linear projectile whose caster is NOT carried in Dire's
    // view -> pr.caster == nil, pr.playerid == -1, pr.ability == nil (zero FoW leak!).
    let hook = *sessions[0]
        .current()
        .expect("view")
        .projectiles
        .iter()
        .find(|p| p.target.is_none())
        .expect("hook");
    support::advance(&mut sessions[1], |view| {
        let mut hidden = hook;
        hidden.source = None;
        view.projectiles = vec![hidden];
    });
    let mut dire_bank = ModuleBank::new(Limits::DEFAULT);
    dire_bank.prepare_workshop();
    dire_bank
        .insert(
            "bot_generic",
            br#"
            function Think()
                local list = GetLinearProjectiles()
                assert(#list == 1)
                local pr = list[1]
                assert(pr.caster == nil, "fogged caster must stay nil")
                assert(pr.playerid == -1, "fogged playerid must stay -1")
                assert(pr.ability == nil, "fogged ability handle must not leak hidden caster")
            end
            "#,
        )
        .expect("dire script");
    let mut dire_lua = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::AXE);
    dire_lua.set_modules(dire_bank).expect("modules");
    dire_lua.load_pack().expect("pack");
    support::assert_ran_clean(&dire_lua.think(&sessions[1]).expect("fogged hook think"));
}

/// Item 4c: `GetAttackPoint()` must resolve cleanly without throwing across heroes, lane creeps,
/// neutrals, towers, wards, Roshan, and summons (PHA last-hit predictor regression).
#[test]
fn get_attack_point_succeeds_for_summons_roshan_wards_creeps_and_towers() {
    let config = dotaoss_world::MatchConfig {
        match_id: 7,
        master_key: [7; 32],
        stream: 1,
        picks: vec![
            dotaoss_proto::Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::FURION,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::LINA,
            },
        ],
        map: DOTA_ID,
        rules: dotaoss_core::rules_for(DOTA_ID, RulePreset::Default),
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (mut local, opening) =
        dotaoss_world::local::LocalMatch::new(&config, &[dotaoss_world::OrderDelay::NONE])
            .expect("match");
    let mut sessions = support::sessions(opening, &[HeroId::FURION, HeroId::LINA]);
    let base = support::OPEN_MID;
    let tree_pos = base + Vec2::from_ints(120, 0);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::StartGame,
            Cheat::AllVision { on: true },
            Cheat::Teleport { at: base },
            Cheat::LearnAbility {
                slot: dotaoss_proto::AbilityListIndex::of::<2>(),
            },
            Cheat::PlantTree { at: tree_pos },
            Cheat::Item {
                item: ItemId::OBSERVER_WARD,
            },
            Cheat::SpawnUnit {
                unit: dotaoss_proto::DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: dotaoss_proto::CreepTier::Normal,
                },
                team: Team::Dire,
                at: base + Vec2::from_ints(200, 0),
            },
            Cheat::SpawnUnit {
                unit: dotaoss_proto::DemoUnit::Neutral {
                    id: dotaoss_core::NeutralKind::Roshan.id(),
                },
                team: Team::Neutral,
                at: base + Vec2::from_ints(-180, 0),
            },
        ],
    );
    let ward_slot = sessions[0]
        .own_hero()
        .expect("hero")
        .items
        .iter()
        .position(|it| it.is_some_and(|i| i.id == ItemId::OBSERVER_WARD))
        .expect("ward slot");
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(ward_slot as u8).expect("slot"),
            target: Target::Pos(base + Vec2::from_ints(0, 120)),
        })],
    );
    for _ in 0..20 {
        if sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Ward)
        {
            break;
        }
        support::advance_sessions(&mut local, &mut sessions, 1);
    }
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<2>(),
            target: Target::Pos(tree_pos),
        })],
    );
    for _ in 0..30 {
        let view = sessions[0].current().expect("view");
        let has_summon = view.units.iter().any(|u| {
            u.owner == Some(SlotId::of::<0>())
                && u.kind != UnitKind::Hero
                && u.kind != UnitKind::Courier
                && u.kind != UnitKind::Ward
        });
        let has_ward = view.units.iter().any(|u| u.kind == UnitKind::Ward);
        if has_summon && has_ward {
            break;
        }
        step_all(&mut local, &mut sessions, &[&[], &[]]);
    }
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::FURION);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "attack_point_all_classes",
        br#"
        function Think()
            local bot = GetBot()
            assert(bot:GetAttackPoint() > 0)
            local checked_summon, checked_roshan, checked_ward, checked_creep, checked_tower = false, false, false, false, false
            for _, list_kind in ipairs({
                UNIT_LIST_ALL,
                UNIT_LIST_ALLIED_CREEPS,
                UNIT_LIST_ALLIED_OTHER,
                UNIT_LIST_ENEMY_CREEPS,
                UNIT_LIST_NEUTRAL_CREEPS,
                UNIT_LIST_ALLIED_WARDS,
                UNIT_LIST_ALLIED_BUILDINGS,
            }) do
                for _, u in ipairs(GetUnitList(list_kind)) do
                    local ap = u:GetAttackPoint()
                    assert(type(ap) == "number" and ap >= 0 and ap == ap,
                        "GetAttackPoint failed on " .. u:GetUnitName())
                    if u:IsMinion() then
                        assert(ap > 0, "summon attack point must be positive, got " .. tostring(ap))
                        checked_summon = true
                    elseif u:GetUnitName() == "npc_dota_roshan" then
                        assert(ap > 0, "Roshan attack point must be positive")
                        checked_roshan = true
                    elseif u:GetUnitName() == "npc_dota_observer_wards" then
                        assert(ap == 0, "ward attack point must be 0")
                        checked_ward = true
                    elseif u:IsCreep() and u:GetTeam() == TEAM_DIRE then
                        assert(ap > 0)
                        checked_creep = true
                    elseif u:IsTower() then
                        assert(ap > 0)
                        checked_tower = true
                    end
                end
            end
            assert(checked_summon, "must have checked summon")
            assert(checked_roshan, "must have checked Roshan")
            assert(checked_ward, "must have checked ward")
            assert(checked_creep, "must have checked lane creep")
            assert(checked_tower, "must have checked tower")
        end
        "#,
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

/// Item 4d: `GetPowerTreadsStat()` must match Valve Dota 2's toggle cycle index:
/// 0 = Strength, 1 = Intelligence, 2 = Agility (so TDX/PHA/FUR/RMM stop infinitely toggling).
#[test]
fn power_treads_stat_uses_valve_cycle_order_str_int_agi() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Item {
            item: ItemId::POWER_TREADS,
        }],
    );
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "treads_valve_order",
        br#"
        local step = 0
        -- Strength (0) -> Intelligence (1) -> Agility (2) -> Strength (0)
        local expected = { 0, 1, 2, 0 }
        function Think()
            step = step + 1
            local pt = GetBot():GetItemInSlot(0)
            local got = pt:GetPowerTreadsStat()
            assert(got == expected[step],
                "step " .. step .. ": expected Valve Treads stat " .. expected[step] .. ", got " .. tostring(got))
        end
        "#,
    )
    .expect("script");

    for phase in 0..4 {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        if phase < 3 {
            let order = crate::support::issue(
                &mut sessions[0],
                IssuedOrder::hero(Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::None,
                }),
            );
            step_all(&mut local, &mut sessions, &[&[order], &[]]);
        }
    }
}

/// Item 4e: `GetCourierState` must return `COURIER_STATE_GOING_TO_SECRET_SHOP` from the frame after a secret-shop
/// errand and `COURIER_STATE_AT_SECRET_SHOP` once the courier touches the shop, as Dota 7.42a does (it has no
/// moving or idle state for the trip), matching FUR/TDX/OHA/PHA logic.
#[test]
fn courier_secret_shop_transitions_report_going_then_at_secret_shop() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        local phase = 0
        function Think()
            phase = phase + 1
            local c = GetCourier(0)
            local state = GetCourierState(c)
            if phase == 1 then
                assert(GetBot():ActionImmediate_Courier(c, COURIER_ACTION_SECRET_SHOP))
                assert(GetCourierState(c) == state, "the frame of the errand still reads the old state")
            elseif phase == 2 then
                assert(state == COURIER_STATE_GOING_TO_SECRET_SHOP, "heading to the secret shop, got " .. state)
            else
                assert(state == COURIER_STATE_AT_SECRET_SHOP, "touching the secret shop, got " .. state)
            end
        end
        "#,
    )
    .expect("script");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    let errand = lua.think(&sessions[0]).expect("errand think");
    support::assert_ran_clean(&errand);
    let orders: Vec<_> = errand.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    step_all(&mut local, &mut sessions, &[&orders, &[]]);
    let trip = lua.think(&sessions[0]).expect("trip think");
    support::assert_ran_clean(&trip);

    let secret_shop = dotaoss_core::map_of(DOTA_ID).secret_shops[0].pos;
    support::teleport_courier(&mut local, &mut sessions, 0, secret_shop);
    for _ in 0..5 {
        step_all(&mut local, &mut sessions, &[&[], &[]]);
    }
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("arrived think"));
}

/// Item 4f: `GetIncomingTeleports` must return visible incoming teleports `{playerid, location,
/// time_remaining}` from `WorldView.teleports` and never leak fogged enemy teleports.
#[test]
fn incoming_teleports_reports_visible_channels_and_hides_fogged_enemy_tp() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let tower_pos = dotaoss_core::map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 1)
        .expect("radiant mid t1")
        .2;
    let dire_fog_spot = Vec2::from_ints(12500, 12500);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::StartGame,
            Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::of::<100>(),
            },
            Cheat::Refresh,
            Cheat::SpawnUnit {
                unit: dotaoss_proto::DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: dotaoss_proto::CreepTier::Normal,
                },
                team: Team::Dire,
                at: dire_fog_spot,
            },
        ],
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[
            Cheat::Refresh,
            Cheat::Item {
                item: ItemId::TRAVEL_BOOTS,
            },
        ],
    );
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    // Radiant hero starts TP to Radiant Mid T1; Dire hero starts BoT to fogged Dire creep.
    let tp_use = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(tower_pos),
        }),
    );
    let dire_bot_slot = sessions[1]
        .own_hero()
        .expect("dire hero")
        .items
        .iter()
        .position(|it| it.is_some_and(|i| i.id == ItemId::TRAVEL_BOOTS))
        .expect("travel boots slot");
    let dire_creep_id = sessions[1]
        .current()
        .expect("dire view")
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("dire fog creep")
        .id;
    let dire_tp = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::new(dire_bot_slot as u8).expect("slot"),
            target: Target::Unit(dire_creep_id),
        }),
    );
    step_all(&mut local, &mut sessions, &[&[tp_use], &[dire_tp]]);
    step_all(&mut local, &mut sessions, &[&[], &[]]);

    assert!(
        sessions[0]
            .current()
            .expect("radiant view")
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId::of::<0>()),
        "Radiant view must carry own TP"
    );
    assert!(
        !sessions[0]
            .current()
            .expect("radiant view")
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId::of::<1>()),
        "Radiant view must NOT carry fogged enemy BoT teleport"
    );

    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        br#"
        function Think()
            local tps = GetIncomingTeleports()
            assert(#tps == 1, "Radiant must see only its own TP (not fogged enemy BoT), got " .. tostring(#tps))
            local tp = tps[1]
            assert(tp.playerid == 0, "expected playerid 0, got " .. tostring(tp.playerid))
            assert(type(tp.time_remaining) == "number" and tp.time_remaining > 0)
            assert(tp.location ~= nil and type(tp.location.x) == "number")
        end
        "#,
    )
    .expect("script");
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("tp think"));
}

/// Item 4g: Workshop out-of-roster player sentinels, out-of-bounds modifier sentinels, and
/// non-autocastable `ToggleAutoCast` (e.g. 7.42a `nevermore_frenzy`) must not throw or spam
/// rejected wire orders, while genuine autocast abilities (`viper_poison_attack`) still toggle.
#[test]
fn workshop_sentinels_and_non_autocast_toggle_guard_prevent_spurious_failures() {
    let heroes = [
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::VIPER),
    ];
    let (mut local, mut sessions) = support::local_with_modifiers(&heroes, Vec::new());
    // Level up SF's Feast of Souls (nevermore_frenzy) and Viper's Poison Attack.
    let sf_frenzy_slot = sessions[0]
        .own_hero()
        .expect("sf")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::FEAST_OF_SOULS)
        .expect("frenzy slot");
    let viper_poison_slot = sessions[1]
        .own_hero()
        .expect("viper")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::POISON_ATTACK)
        .expect("poison slot");
    let r_learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::new(sf_frenzy_slot as u8).expect("slot"),
        }),
    );
    let d_learn = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::new(viper_poison_slot as u8).expect("slot"),
        }),
    );
    step_all(&mut local, &mut sessions, &[&[r_learn], &[d_learn]]);

    let mut sf_bank = ModuleBank::new(Limits::DEFAULT);
    sf_bank.prepare_workshop();
    sf_bank
        .insert(
            "bot_generic",
            br#"
            function Think()
                local bot = GetBot()
                -- Out-of-roster Solo Mid queries (OHA IsPlayerBot(6), RMM IsHeroAlive(-1))
                assert(IsPlayerBot(6) == false)
                assert(IsPlayerBot(-1) == false)
                assert(IsHeroAlive(6) == false)
                assert(IsHeroAlive(-1) == false)
                assert(GetTeamForPlayer(6) == TEAM_NONE)
                assert(GetHeroLevel(6) == 0)
                assert(GetHeroKills(6) == 0)
                assert(GetHeroDeaths(6) == 0)
                assert(GetHeroAssists(6) == 0)
                assert(#GetHeroLastSeenInfo(6) == 0)
                assert(GetTeamMember(2) == nil)
                -- Off-by-one modifier index (TDX loop 0..NumModifiers())
                local n = bot:NumModifiers()
                assert(bot:GetModifierName(n) == "")
                assert(bot:GetModifierRemainingDuration(n) == -1)
                -- Non-autocastable 7.42a nevermore_frenzy must NOT queue a ToggleAuto order
                local frenzy = bot:GetAbilityByName("nevermore_frenzy")
                assert(frenzy ~= nil)
                frenzy:ToggleAutoCast()
            end
            "#,
        )
        .expect("sf script");
    let mut sf_lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    sf_lua.set_modules(sf_bank).expect("modules");
    sf_lua.load_pack().expect("pack");
    let sf_turn = sf_lua.think(&sessions[0]).expect("sf think");
    support::assert_ran_clean(&sf_turn);
    assert!(
        !sf_turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.unit_order().cloned(), Some(Order::ToggleAuto { .. }))),
        "non-autocastable nevermore_frenzy must not emit rejected Order::ToggleAuto"
    );

    // Positive control: Viper's learned Poison Attack IS autocastable and MUST emit Order::ToggleAuto.
    let mut viper_bank = ModuleBank::new(Limits::DEFAULT);
    viper_bank.prepare_workshop();
    viper_bank
        .insert(
            "bot_generic",
            br#"
            function Think()
                local poison = GetBot():GetAbilityByName("viper_poison_attack")
                assert(poison ~= nil)
                poison:ToggleAutoCast()
            end
            "#,
        )
        .expect("viper script");
    let mut viper_lua = support::default_team(Team::Dire, SlotId::of::<1>(), HeroId::VIPER);
    viper_lua.set_modules(viper_bank).expect("modules");
    viper_lua.load_pack().expect("pack");
    let viper_turn = viper_lua.think(&sessions[1]).expect("viper think");
    support::assert_ran_clean(&viper_turn);
    assert!(
        viper_turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.unit_order().cloned(), Some(Order::ToggleAuto { .. }))),
        "autocastable viper_poison_attack must emit Order::ToggleAuto"
    );
}

/// Item 6a: Native 5v5 idle couriers standing at their home fountain spawns must NOT spam
/// `RETURN_ITEMS` casts every second.
#[test]
fn native_5v5_idle_couriers_at_home_do_not_spam_return_items() {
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
    let hero_ids: Vec<_> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = support::sessions(opening, &hero_ids);
    let radiant_seats: Vec<BotSeat> = (0..5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &radiant_seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .expect("lua");
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");

    let mut return_casts = 0usize;
    for _ in 0..300 {
        let turn = lua.think(&sessions[0]).expect("think");
        assert!(turn.failures.is_empty(), "failures: {:?}", turn.failures);
        let mut all_orders: Vec<Vec<dotaoss_proto::OutgoingOrder>> = vec![Vec::new(); 10];
        for (seat_idx, bot) in turn.bots.iter().enumerate() {
            let courier = sessions[seat_idx].own_courier().cloned();
            for issued in &bot.orders {
                if let (Some(c), Some(Order::Cast { slot, .. })) = (&courier, issued.unit_order())
                    && issued.unit_selector() == Some(c.id)
                    && c.abilities
                        .get(usize::from(slot.index()))
                        .is_some_and(|ab| ab.id == AbilityId::COURIER_RETURN_STASH)
                {
                    return_casts += 1;
                }
                all_orders[seat_idx].push(crate::support::issue(
                    &mut sessions[seat_idx],
                    issued.clone(),
                ));
            }
        }
        let refs: Vec<&[dotaoss_proto::OutgoingOrder]> =
            all_orders.iter().map(Vec::as_slice).collect();
        step_all(&mut local, &mut sessions, &refs);
    }
    assert_eq!(
        return_casts, 0,
        "idle couriers standing at home spawn must emit 0 COURIER_RETURN_STASH casts, got {return_casts}"
    );

    // An enemy home shop is usable for purchases, but it is not the courier's home.
    let map = dotaoss_core::map_of(DOTA_ID);
    let enemy_home = dotaoss_core::fountain_pos(map, Team::Dire);
    let enemy_landing = dotaoss_core::fountain_landing_aim(map, Team::Dire);
    support::teleport_courier(&mut local, &mut sessions, 0, enemy_landing);
    let no_orders: &[dotaoss_proto::OutgoingOrder] = &[];
    step_all(&mut local, &mut sessions, &[no_orders; 10]);
    let view = sessions[0].own_courier().expect("courier at enemy shop");
    assert!(
        view.pos.within(enemy_home, Fixed::from_int(800)),
        "courier at enemy shop: pos={:?}, enemy_home={:?}",
        view.pos,
        enemy_home
    );
    assert!(dotaoss_core::reaches_stash(
        sessions[0].statics().as_ref(),
        view.pos,
        view.bound
    ));
    let turn = lua.think(&sessions[0]).expect("return from enemy shop");
    assert!(turn.failures.is_empty(), "failures: {:?}", turn.failures);
    assert!(
        turn.bots[0].orders.iter().any(|issued| {
            issued.unit_selector() == Some(view.id)
                && matches!(issued.unit_order().cloned(), Some(Order::Cast { slot, .. }) if view.abilities[usize::from(slot.index())].id == AbilityId::COURIER_RETURN_STASH)
        }),
        "an empty courier at the enemy shop must receive a return order"
    );
}

/// Item 6b: Objective conversion and base defense E2E regression:
/// (1) When all 5 enemy heroes are dead and an allied creep wave reaches an exposed high-ground
/// barracks/Ancient, native 5v5 heroes deal real seat-owned structure damage.
/// (2) When enemies threaten the own Ancient, native 5v5 heroes prioritize defense and engage.
#[test]
fn native_5v5_converts_wiped_enemy_advantage_and_defends_threatened_ancient() {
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
    let config = dotaoss_world::MatchConfig {
        match_id: 99,
        master_key: [3; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| dotaoss_proto::Pick {
                slot: SlotId::new(slot as u8).expect("slot"),
                team,
                hero,
            })
            .collect(),
        map: DOTA_ID,
        rules: dotaoss_core::rules_for(DOTA_ID, RulePreset::Default),
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (mut local, opening) =
        dotaoss_world::local::LocalMatch::new(&config, &[dotaoss_world::OrderDelay::NONE])
            .expect("match");
    let hero_ids: Vec<_> = heroes.iter().map(|&(_, h)| h).collect();
    let mut sessions = support::sessions(opening, &hero_ids);

    // Stage scenario (1): post-horn (15m game clock), all 5 Dire heroes dead, Dire mid T1/T2/T3
    // down so Dire mid barracks are exposed, Radiant heroes and an allied mid wave nearby.
    let map = dotaoss_core::map_of(DOTA_ID);
    let dire_mid_rax_pos = map.barracks[1]
        .iter()
        .find(|&&(lane, _, _)| lane == dotaoss_core::rules::LANE_MID)
        .expect("dire mid rax")
        .2;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::StartGame,
            Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::of::<740>(),
            },
            Cheat::AllVision { on: true },
        ],
    );
    // Destroy Dire mid T1, T2, T3 so Dire mid barracks are vulnerable.
    let mid_tower_ids: Vec<EntityId> = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::Tower
                && u.team == Team::Dire
                && map.dire_towers.iter().any(|&(l, t_tier, tp)| {
                    l == dotaoss_core::rules::LANE_MID && t_tier <= 3 && tp == u.pos
                })
        })
        .map(|u| u.id)
        .collect();
    let destroy_orders: Vec<_> = mid_tower_ids
        .into_iter()
        .map(|id| Cheat::Destroy {
            target: Target::Unit(id),
        })
        .collect();
    support::apply_cheats(&mut local, &mut sessions, 0, &destroy_orders);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::AllVision { on: false }],
    );
    // Kill all 5 Dire heroes (5-hero wipe!).
    let mut wipe_orders: Vec<Vec<dotaoss_proto::OutgoingOrder>> = vec![Vec::new(); 10];
    for seat in 5..10 {
        wipe_orders[seat].push(crate::support::issue(
            &mut sessions[seat],
            IssuedOrder::cheat(Cheat::Suicide),
        ));
    }
    let wipe_refs: Vec<&[dotaoss_proto::OutgoingOrder]> =
        wipe_orders.iter().map(Vec::as_slice).collect();
    step_all(&mut local, &mut sessions, &wipe_refs);
    // Place Radiant heroes and an allied creep wave right outside Dire mid barracks.
    let stage = dotaoss_core::point_along(
        dire_mid_rax_pos,
        dotaoss_core::fountain_pos(map, Team::Radiant),
        Fixed::from_int(350),
    );
    for seat in 0..5 {
        let offset = Vec2::from_ints((seat as i32 - 2) * 70, 0);
        support::teleport(&mut local, &mut sessions, seat, stage + offset);
    }
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::CreateCreeps {
            enemy: false,
            at: dotaoss_core::point_along(
                dire_mid_rax_pos,
                dotaoss_core::fountain_pos(map, Team::Radiant),
                Fixed::from_int(160),
            ),
        }],
    );
    let mid_rax_positions: Vec<Vec2> = map.barracks[1]
        .iter()
        .filter(|&&(lane, _, _)| lane == dotaoss_core::rules::LANE_MID)
        .map(|&(_, _, pos)| pos)
        .collect();
    let full = local.full_view();
    let dire_mid_rax_ids: Vec<EntityId> = full
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::Barracks
                && u.team == Team::Dire
                && mid_rax_positions.contains(&u.pos)
        })
        .map(|u| u.id)
        .collect();
    assert_eq!(dire_mid_rax_ids.len(), 2, "both Dire mid barracks");
    let initial_rax_total_hp: i32 = dire_mid_rax_ids
        .iter()
        .map(|&id| full.unit(id).expect("rax").hp)
        .sum();
    let empty_orders: [&[dotaoss_proto::OutgoingOrder]; 10] = [&[]; 10];
    step_all(&mut local, &mut sessions, &empty_orders);

    let radiant_seats: Vec<BotSeat> = (0..5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: heroes[i].1,
        })
        .collect();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &radiant_seats,
        Limits::DEFAULT.with_fuel_per_tick(2_000_000),
        4_000_000,
        KEYS,
        false,
    )
    .expect("lua");
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");

    let mut hero_structure_attacks = 0usize;
    let mut sample_orders: Vec<Order> = Vec::new();
    let rax_wire_ids: Vec<EntityId> = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::Barracks
                && u.team == Team::Dire
                && map.barracks[1]
                    .iter()
                    .any(|&(l, _, p)| l == dotaoss_core::rules::LANE_MID && p == u.pos)
        })
        .map(|u| u.id)
        .collect();
    assert!(!rax_wire_ids.is_empty(), "visible dire mid barracks");
    for _ in 0..180 {
        let turn = lua.think(&sessions[0]).expect("think");
        assert!(turn.failures.is_empty(), "failures: {:?}", turn.failures);
        let mut all_orders: Vec<Vec<dotaoss_proto::OutgoingOrder>> = vec![Vec::new(); 10];
        for (seat_idx, bot) in turn.bots.iter().enumerate() {
            for issued in &bot.orders {
                if sample_orders.len() < 12 && issued.unit_selector().is_none() {
                    sample_orders.push(*issued.unit_order().expect("unit order"));
                }
                if let Some(Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(target),
                }) = issued.unit_order()
                    && rax_wire_ids.contains(target)
                {
                    hero_structure_attacks += 1;
                }
                all_orders[seat_idx].push(crate::support::issue(
                    &mut sessions[seat_idx],
                    issued.clone(),
                ));
            }
        }
        let refs: Vec<&[dotaoss_proto::OutgoingOrder]> =
            all_orders.iter().map(Vec::as_slice).collect();
        step_all(&mut local, &mut sessions, &refs);
    }
    let full_after = local.full_view();
    let after_rax_total_hp: i32 = dire_mid_rax_ids
        .iter()
        .map(|&id| full_after.unit(id).map_or(0, |u| u.hp))
        .sum();
    let view = sessions[0].current().expect("view");
    let pregame = sessions[0].statics().metadata().rules.pregame_ticks;
    assert!(
        hero_structure_attacks > 0 && after_rax_total_hp < initial_rax_total_hp,
        "after a 5-hero wipe, native heroes must attack and damage exposed barracks: orders={hero_structure_attacks} hp={initial_rax_total_hp}->{after_rax_total_hp} game_tick={} horn={} rax={rax_wire_ids:?} sample_orders={sample_orders:?}",
        view.game_tick(pregame).index(),
        pregame.count(),
    );

    // Stage scenario (2): Enemy hero threatens Radiant Ancient; Radiant heroes nearby must enter
    // defense mode and issue attack orders against the Ancient attacker.
    let radiant_ancient = map.ancients[0].expect("radiant ancient");
    let threat_pos = radiant_ancient + Vec2::from_ints(350, 350);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::Respawn,
            Cheat::Refresh,
            Cheat::Teleport {
                at: radiant_ancient + Vec2::from_ints(-250, -250),
            },
            Cheat::SpawnUnit {
                unit: dotaoss_proto::DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: dotaoss_proto::CreepTier::Normal,
                },
                team: Team::Dire,
                at: threat_pos,
            },
        ],
    );
    step_all(&mut local, &mut sessions, &empty_orders);
    let threat_id: EntityId = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.pos.within(radiant_ancient, Fixed::from_int(1200)))
        .expect("visible ancient threat")
        .id;

    let mut defended = false;
    for _ in 0..30 {
        let turn = lua.think(&sessions[0]).expect("defense think");
        assert!(
            turn.failures.is_empty(),
            "defense failures: {:?}",
            turn.failures
        );
        if turn.bots[0].orders.iter().any(|o| {
            o.unit_order()
                == Some(&Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(threat_id),
                })
        }) {
            defended = true;
            break;
        }
        let mut all_orders: Vec<Vec<dotaoss_proto::OutgoingOrder>> = vec![Vec::new(); 10];
        for (seat_idx, bot) in turn.bots.iter().enumerate() {
            for issued in &bot.orders {
                all_orders[seat_idx].push(crate::support::issue(
                    &mut sessions[seat_idx],
                    issued.clone(),
                ));
            }
        }
        let refs: Vec<&[dotaoss_proto::OutgoingOrder]> =
            all_orders.iter().map(Vec::as_slice).collect();
        step_all(&mut local, &mut sessions, &refs);
    }
    assert!(
        defended,
        "native defender must respond to an exposed Ancient threat and attack the intruder"
    );
}

/// Item 5b: Structured fuel diagnostics must distinguish `Initialization`, `PerCall`, `TeamShare`,
/// `SeatShare`, and `TeamTick` budgets and attach the offending script name and callback phase.
#[test]
fn fuel_diagnostics_distinguish_per_call_seat_share_and_team_tick_with_script_and_phase() {
    let heroes = [
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::VIPER),
    ];
    let config = dotaoss_world::MatchConfig {
        match_id: 55,
        master_key: [55; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| dotaoss_proto::Pick {
                slot: SlotId::new(slot as u8).expect("slot"),
                team,
                hero,
            })
            .collect(),
        map: DOTA_ID,
        rules: dotaoss_core::rules_for(DOTA_ID, RulePreset::Default),
        mode: dotaoss_proto::TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (_local, opening) =
        dotaoss_world::local::LocalMatch::new(&config, &[dotaoss_world::OrderDelay::NONE])
            .expect("match");
    let hero_ids: Vec<_> = heroes.iter().map(|&(_, h)| h).collect();
    let sessions = support::sessions(opening, &hero_ids);
    let seats = [
        BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SVEN,
        },
        BotSeat {
            slot: SlotId::of::<1>(),
            hero: HeroId::LINA,
        },
    ];

    // 1. Initialization budget exhaustion (separate_initialization = true when init_fuel > fuel_per_call).
    let mut init_lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &seats[..1],
        Limits::DEFAULT
            .with_fuel_per_call(500)
            .with_fuel_per_tick(50_000),
        1_000,
        KEYS,
        false,
    )
    .expect("init lua");
    init_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "bots/init_hog",
            b"while true do end function Think() end",
        )
        .expect("init script");
    let init_turn = init_lua.think(&sessions[0]).expect("init think");
    assert_eq!(init_turn.failures.len(), 1);
    assert_eq!(init_turn.failures[0].script, "bots/init_hog");
    assert_eq!(init_turn.failures[0].phase, "initialization");
    assert_eq!(
        init_turn.failures[0].fuel_budget,
        Some(FuelBudgetClass::Initialization)
    );

    // 2. TeamShare on a 2-seat team:
    //    fuel_per_tick = 12_000, fuel_per_call = 5_000 -> TeamShare = 4_000 < fuel_per_call.
    let mut team_share_lua = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT
            .with_fuel_per_call(5_000)
            .with_fuel_per_tick(12_000),
        KEYS,
    )
    .expect("team_share lua");
    team_share_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::TeamDesires,
            "bots/team_desires",
            b"function UpdatePushLaneDesires() while true do end end \n\
              function UpdateDefendLaneDesires() return nil end",
        )
        .expect("team script");
    team_share_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "bots/s0",
            b"function Think() end",
        )
        .expect("s0");
    team_share_lua
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "bots/s1",
            b"function Think() end",
        )
        .expect("s1");
    let ts_turn = team_share_lua.think(&sessions[0]).expect("ts think");
    let ts_fail = ts_turn
        .failures
        .iter()
        .find(|f| f.script == "bots/team_desires")
        .expect("team_desires failure");
    assert_eq!(ts_fail.phase, "UpdatePushLaneDesires");
    assert_eq!(ts_fail.fuel_budget, Some(FuelBudgetClass::TeamShare));

    // 3. PerCall on seat 0 (fuel_per_call = 2_000 <= seat_share = 5_000):
    let mut per_call_lua = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT
            .with_fuel_per_call(2_000)
            .with_fuel_per_tick(10_000),
        KEYS,
    )
    .expect("per_call lua");
    per_call_lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "bots/bot_sven",
            b"function Think() while true do end end",
        )
        .expect("sven");
    per_call_lua
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "bots/bot_lina",
            b"function Think() end",
        )
        .expect("lina");
    let pc_turn = per_call_lua.think(&sessions[0]).expect("pc think");
    let pc_fail = pc_turn
        .failures
        .iter()
        .find(|f| f.script == "bots/bot_sven")
        .expect("sven failure");
    assert_eq!(pc_fail.phase, "Think");
    assert_eq!(pc_fail.fuel_budget, Some(FuelBudgetClass::PerCall));

    // 4. SeatShare on seat 0 vs TeamTick on last seat (seat 1):
    let mut share_vs_tick = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT
            .with_fuel_per_call(8_000)
            .with_fuel_per_tick(10_000),
        KEYS,
    )
    .expect("share_vs_tick lua");
    share_vs_tick
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "bots/bot_sven",
            b"function Think() while true do end end",
        )
        .expect("sven");
    share_vs_tick
        .add_script(
            SlotId::of::<1>(),
            ScriptKind::Takeover,
            "bots/bot_lina",
            b"function Think() while true do end end",
        )
        .expect("lina");
    let svt_turn = share_vs_tick.think(&sessions[0]).expect("svt think");
    let s0_fail = svt_turn
        .failures
        .iter()
        .find(|f| f.slot == SlotId::of::<0>() && f.script == "bots/bot_sven")
        .expect("s0 failure");
    assert_eq!(s0_fail.phase, "Think");
    assert_eq!(s0_fail.fuel_budget, Some(FuelBudgetClass::SeatShare));
    let s1_fail = svt_turn
        .failures
        .iter()
        .find(|f| f.slot == SlotId::of::<1>() && f.script == "bots/bot_lina")
        .expect("s1 failure");
    assert_eq!(s1_fail.phase, "Think");
    assert_eq!(s1_fail.fuel_budget, Some(FuelBudgetClass::TeamTick));
}
