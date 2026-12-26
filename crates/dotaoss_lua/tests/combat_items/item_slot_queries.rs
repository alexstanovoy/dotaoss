use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{GcStress, LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, ItemId, ItemSlot, Kit, Order, ServerMsg, SlotId, Team};
use dotaoss_world::local::LocalMatch;

fn team(side: Team, slot: SlotId, source: &[u8]) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.set_gc_stress(GcStress::Full);
    lua.add_script(slot, ScriptKind::Takeover, "item_slots", source)
        .expect("script");
    lua
}

fn step(local: &mut LocalMatch, sessions: &mut [BotSession], index: usize, orders: &[Order]) {
    let outgoing: Vec<_> = orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[index], IssuedOrder::hero(*order)))
        .collect();
    let mut commands = [Vec::new(), Vec::new()];
    commands[index] = outgoing;
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&commands[0], &commands[1]]).expect("step"))
    {
        assert!(
            !stream
                .iter()
                .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
            "ordinary orders accepted"
        );
        support::fold(session, stream);
    }
}

fn assert_slot_marker(turn: &dotaoss_lua::TeamTurn, slot: i32) {
    support::assert_ran_clean(turn);
    assert_eq!(
        turn.bots[0].orders,
        vec![IssuedOrder::hero(Order::Swap {
            from: ItemSlot::new(slot as u8).expect("slot"),
            to: ItemSlot::new(slot as u8).expect("slot")
        })]
    );
}

#[test]
fn named_item_slots_follow_real_swaps_sales_and_the_owned_dead_kit() {
    let scroll = dotaoss_core::item_by_key("item_tpscroll").expect("scroll");
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let slot = SlotId::new(index as u8).expect("slot");
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            index,
            &[
                Cheat::Item {
                    item: ItemId::IRON_BRANCH,
                },
                Cheat::Item {
                    item: ItemId::IRON_BRANCH,
                },
                Cheat::Item { item: scroll },
            ],
        );
        let mut lua = team(
            side,
            slot,
            br#"
            local phase=0
            function Think()
                phase=phase+1
                local bot=GetBot()
                local expected=phase==1 and 0 or (phase==2 and 6 or 9)
                assert(bot:FindItemSlot('item_branches')==expected)
                assert(bot:FindItemSlot('item_tpscroll')==15)
                assert(bot:FindItemSlot('item_not_in_catalogue')==-1)
                assert(bot:FindItemSlot('ITEM_BRANCHES')==-1)
                assert(not pcall(bot.FindItemSlot,{},'item_branches'))
                for _,bad in ipairs({false,0,0/0,math.huge,1e300,{}}) do
                    local ok,reason=pcall(bot.FindItemSlot,bot,bad)
                    assert(not ok and string.find(tostring(reason),'item name expected',1,true))
                end
                bot:ActionImmediate_SwapItems(expected,expected)
            end
        "#,
        );
        assert_slot_marker(&lua.think(&sessions[index]).expect("first view"), 0);
        step(
            &mut local,
            &mut sessions,
            index,
            &[
                Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<6>(),
                },
                Order::Swap {
                    from: ItemSlot::of::<1>(),
                    to: ItemSlot::of::<9>(),
                },
            ],
        );
        assert_slot_marker(&lua.think(&sessions[index]).expect("swapped view"), 6);
        step(
            &mut local,
            &mut sessions,
            index,
            &[Order::Sell {
                slot: ItemSlot::of::<6>(),
            }],
        );
        assert_slot_marker(&lua.think(&sessions[index]).expect("sold view"), 9);
        let mut view = sessions[index].current().expect("view").clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(481));
        let body = sessions[index].own_hero().expect("body");
        let own = body.id;
        let kit = Kit {
            abilities: body.abilities.clone(),
            items: body.items.clone(),
            town_portal: body.town_portal,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: 0,
            max_mana: 0,
            recap: None,
        };
        let player = view
            .players
            .iter_mut()
            .find(|player| player.slot == slot)
            .expect("player");
        player.set_kit(Some(kit));
        player.respawn_left = dotaoss_proto::Ticks::new(600);
        view.units.retain(|unit| unit.id != own);
        view.aggro.clear();
        support::ingest_tick(&mut sessions[index], view, Vec::new());
        assert!(sessions[index].entity(own).is_none());
        assert_slot_marker(&lua.think(&sessions[index]).expect("dead kit view"), 9);
    }
}

#[test]
fn item_slot_queries_do_not_discover_a_hidden_enemy_purchase_or_use_an_expired_track() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[Cheat::Item {
            item: ItemId::IRON_BRANCH,
        }],
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::AllVision { on: true }],
    );
    let enemy = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|unit| unit.hero.is_some() && unit.team == Team::Dire)
        .expect("enemy")
        .id;
    let mut lua=team(Team::Radiant,SlotId::of::<0>(),br#"
        local phase,enemy=0,nil
        function Think()
            phase=phase+1
            if phase==1 then enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1] end
            if phase<3 then
                assert(enemy:FindItemSlot('item_branches')==0)
                assert(enemy:FindItemSlot('item_gloves')==-1)
                if phase==2 then assert(not enemy:CanBeSeen()) end
            else
                local ok,reason=pcall(enemy.FindItemSlot,enemy,'item_branches')
                assert(not ok and string.find(tostring(reason),'unit inventory is not observed',1,true))
            end
            GetBot():ActionImmediate_SwapItems(phase,phase)
        end
    "#);
    assert_slot_marker(&lua.think(&sessions[0]).expect("seen"), 1);
    let fog_off = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::AllVision { on: false }),
    );
    let gloves = dotaoss_core::item_by_key("item_gloves").expect("gloves");
    let buy = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Buy { item: gloves }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[fog_off], &[buy]]);
    assert!(
        sessions[1]
            .own_hero()
            .expect("enemy body")
            .items
            .iter()
            .flatten()
            .any(|item| item.id == gloves)
    );
    assert_slot_marker(&lua.think(&sessions[0]).expect("hidden purchase"), 2);
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(481));
    support::ingest_tick(&mut sessions[0], view, Vec::new());
    assert!(sessions[0].entity(enemy).is_none());
    assert_slot_marker(&lua.think(&sessions[0]).expect("expired enemy"), 3);
}

#[test]
fn equipped_neutral_is_found_in_slot_sixteen() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let session = &mut sessions[0];
    let slot = SlotId::of::<0>();
    let artifact = dotaoss_core::item_by_key("item_kobold_cup").unwrap();
    let enchantment = dotaoss_core::item_by_key("item_enhancement_quickened").unwrap();
    let mut view = session.current().unwrap().clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    let player_id = view.player(slot).unwrap().unit.unwrap();
    view.units
        .iter_mut()
        .find(|unit| unit.id == player_id)
        .unwrap()
        .neutral = Some(dotaoss_proto::NeutralEquipmentView {
        artifact,
        enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
            item: enchantment,
            level: 1,
        }),
        cooldown_left: dotaoss_proto::Ticks::ZERO,
        mana_cost: (slot != SlotId::of::<2>()).then_some(0),
        active: false,
    });
    support::ingest_tick(session, view, Vec::new());
    assert_eq!(session.neutral_item_view(slot).unwrap().id, artifact);
    let mut lua = team(
        Team::Radiant,
        slot,
        br#"
        function Think()
            local bot = GetBot()
            assert(bot:FindItemSlot('item_kobold_cup') == 16)
            assert(bot:GetItemInSlot(16):GetName() == 'item_kobold_cup')
        end
    "#,
    );
    let turn = lua.think(session).unwrap();
    support::assert_ran_clean(&turn);
}

#[test]
fn neutral_slot_exposes_received_allied_equipment_and_withholds_the_enemy_item() {
    let sides = [Team::Radiant, Team::Radiant, Team::Dire];
    let (mut local, mut sessions) = support::local_solo_mid_with_cheats(&sides);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::AllVision { on: true }],
    );
    let session = &mut sessions[0];
    let ally = SlotId::of::<1>();
    let enemy = SlotId::of::<2>();
    let mut lua = team(
        Team::Radiant,
        SlotId::of::<0>(),
        br#"
        local phase = 0
        function Think()
            phase = phase + 1
            local bot, ally = GetBot(), nil
            for _, unit in ipairs(GetUnitList(UNIT_LIST_ALLIED_HEROES)) do
                if unit ~= bot then ally = unit end
            end
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            assert(ally and enemy and enemy:CanBeSeen())
            assert(enemy:FindItemSlot('item_kobold_cup') == -1)
            assert(enemy:GetItemInSlot(16) == nil)
            assert(ally:FindItemSlot('item_kobold_cup') == (phase == 1 and -1 or 16))
        end
    "#,
    );
    let artifact = dotaoss_core::item_by_key("item_kobold_cup").unwrap();
    let enchantment = dotaoss_core::item_by_key("item_enhancement_quickened").unwrap();
    for slot in [enemy, ally] {
        let mut view = session.current().unwrap().clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
        let player_id = view.player(slot).unwrap().unit.unwrap();
        view.units
            .iter_mut()
            .find(|unit| unit.id == player_id)
            .unwrap()
            .neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact,
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: enchantment,
                level: 1,
            }),
            cooldown_left: dotaoss_proto::Ticks::ZERO,
            mana_cost: (slot != SlotId::of::<2>()).then_some(0),
            active: false,
        });
        support::ingest_tick(session, view, Vec::new());
        assert_eq!(session.neutral_item_view(slot).unwrap().id, artifact);
        let turn = lua.think(session).unwrap();
        support::assert_ran_clean(&turn);
    }
}
