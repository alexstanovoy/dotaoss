use super::guard_tests::{Rig, treads_item};
use crate::engine::Value;
use dotaoss_bot_sdk::VelocityEstimate;
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, EffectId, EffectView, EntityId, ItemId, LootView,
    Order, StatusFlags, Target, Team, UnitKind, Vec2,
};

#[test]
fn courier_actions_states_and_availability_cover_workshop_errands() {
    let mut rig = Rig::new(|snapshot, _| {
        snapshot.map = dotaoss_core::map_of(dotaoss_proto::MapId(0));
    });
    let next_frame = |rig: &mut Rig| {
        rig.state.borrow_mut().snapshot.as_mut().unwrap().tick += 1;
    };
    // Dota 7.42a: `IsCourierAvailable()` is false on every frame, and a courier's state follows an errand from the
    // frame after it is ordered.
    rig.run(
        r#"
        local bot = GetBot()
        local courier = GetCourier(0)
        assert(IsCourierAvailable() == false)
        assert(not IsFlyingCourier(courier) and not IsFlyingCourier(nil))
        assert(not bot:ActionImmediate_Courier(nil, COURIER_ACTION_SECRET_SHOP))
        assert(bot:ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP))
        assert(GetCourierState(courier) == COURIER_STATE_IDLE)
    "#,
    )
    .unwrap();
    next_frame(&mut rig);
    rig.run(
        r#"
        local courier = GetCourier(0)
        assert(GetCourierState(courier) == COURIER_STATE_GOING_TO_SECRET_SHOP)
        assert(GetBot():ActionImmediate_Courier(courier, COURIER_ACTION_TAKE_STASH_ITEMS))
    "#,
    )
    .unwrap();
    next_frame(&mut rig);
    rig.run(
        r#"
        local bot = GetBot()
        local courier = GetCourier(0)
        assert(GetCourierState(courier) == COURIER_STATE_DELIVERING_ITEMS)
        assert(bot:ActionImmediate_Courier(courier, COURIER_ACTION_ENEMY_SECRET_SHOP))
        assert(not bot:ActionImmediate_Courier(courier, COURIER_ACTION_SIDE_SHOP))
    "#,
    )
    .unwrap();
    {
        let mut state = rig.state.borrow_mut();
        assert_eq!(state.orders.len(), 3);
        assert!(matches!(
            state.orders[0].unit_order(),
            Some(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(_)
            })
        ));
        assert!(matches!(
            state.orders[1].unit_order(),
            Some(Order::Cast { .. })
        ));
        state.orders.clear();
        state.bots[0].courier_command = None;
        let snapshot = state.snapshot.as_mut().unwrap();
        let shop_pos = snapshot.map.secret_shops[0].pos;
        let courier = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.kind == UnitKind::Courier && u.unit.team == Team::Radiant)
            .unwrap();
        courier.unit.pos = shop_pos;
        courier.unit.level = dotaoss_core::rules::COURIER_FLYING_LEVEL;
        courier.velocity = Some(VelocityEstimate {
            delta: Vec2::from_ints(0, 0),
            elapsed_ticks: 1,
        });
    }
    rig.run(
        r#"
        local courier = GetCourier(0)
        assert(IsFlyingCourier(courier))
        assert(GetCourierState(courier) == COURIER_STATE_IDLE)
    "#,
    )
    .unwrap();
}

#[test]
fn flying_courier_secret_shop_uses_hidden_offset_matching_client_sdk() {
    let mut rig = Rig::new(|snapshot, _| {
        snapshot.map = dotaoss_core::map_of(dotaoss_proto::MapId(0));
    });
    let radiant_shop = {
        let state = rig.state.borrow();
        let map = state.snapshot.as_ref().unwrap().map;
        let anchor = dotaoss_core::fountain_pos(map, Team::Radiant);
        map.secret_shops
            .iter()
            .min_by_key(|s| s.pos.distance_squared(anchor))
            .unwrap()
            .pos
    };
    let dire_shop = {
        let state = rig.state.borrow();
        let map = state.snapshot.as_ref().unwrap().map;
        let anchor = dotaoss_core::fountain_pos(map, Team::Dire);
        map.secret_shops
            .iter()
            .min_by_key(|s| s.pos.distance_squared(anchor))
            .unwrap()
            .pos
    };

    // Ground courier moves to the shop center.
    rig.run("assert(GetBot():ActionImmediate_Courier(GetCourier(0), COURIER_ACTION_SECRET_SHOP))")
        .unwrap();
    let ground_dest = match rig
        .state
        .borrow()
        .orders
        .last()
        .and_then(|o| o.unit_order())
    {
        Some(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p),
        }) => *p,
        other => panic!("expected Move order, got {other:?}"),
    };
    assert_eq!(ground_dest, radiant_shop);

    // Promote courier to flying level and check both allied and enemy secret shops.
    {
        let mut state = rig.state.borrow_mut();
        state.orders.clear();
        let snapshot = state.snapshot.as_mut().unwrap();
        let courier = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.kind == UnitKind::Courier && u.unit.team == Team::Radiant)
            .unwrap();
        courier.unit.level = dotaoss_core::rules::COURIER_FLYING_LEVEL;
    }
    rig.run(
        "local b, c = GetBot(), GetCourier(0) \
         assert(b:ActionImmediate_Courier(c, COURIER_ACTION_SECRET_SHOP)) \
         assert(b:ActionImmediate_Courier(c, COURIER_ACTION_ENEMY_SECRET_SHOP))",
    )
    .unwrap();
    let state = rig.state.borrow();
    let flying_own = match state.orders[0].unit_order() {
        Some(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p),
        }) => *p,
        other => panic!("expected Move order, got {other:?}"),
    };
    let flying_enemy = match state.orders[1].unit_order() {
        Some(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(p),
        }) => *p,
        other => panic!("expected Move order, got {other:?}"),
    };
    let map = state.snapshot.as_ref().unwrap().map;
    let shops = || map.secret_shops.iter().map(|shop| shop.pos);
    assert_eq!(
        flying_own,
        dotaoss_client_sdk::courier::secret_shop_spot(
            shops(),
            dotaoss_core::fountain_pos(map, Team::Radiant),
            Team::Radiant,
            true,
        )
        .unwrap(),
        "flying courier should park at the hidden offset near Radiant secret shop"
    );
    assert_ne!(flying_own, radiant_shop);
    assert_eq!(
        flying_enemy,
        dotaoss_client_sdk::courier::secret_shop_spot(
            shops(),
            dotaoss_core::fountain_pos(map, Team::Dire),
            Team::Dire,
            true,
        )
        .unwrap(),
        "flying courier should park at the hidden offset near Dire secret shop"
    );
    assert_ne!(flying_enemy, dire_shop);
}

#[test]
fn courier_that_an_errand_brought_back_to_its_base_reads_at_base() {
    // Dota's state after a return errand is unverified: the model keeps the earlier answer for a courier that has run
    // an errand and stands at its base.
    let mut rig = Rig::new(|snapshot, _| {
        snapshot.map = dotaoss_core::map_of(dotaoss_proto::MapId(0));
    });
    rig.run("assert(GetBot():ActionImmediate_Courier(GetCourier(0), COURIER_ACTION_RETURN))")
        .unwrap();
    rig.state.borrow_mut().snapshot.as_mut().unwrap().tick += 100;
    rig.run("assert(GetCourierState(GetCourier(0)) == COURIER_STATE_AT_BASE)")
        .unwrap();
}

#[test]
fn workshop_slot_layout_never_exposes_four_ability_ultimate_in_bonus_slots() {
    let mut rig = Rig::new(|snapshot, own| {
        let doom = dotaoss_core::hero_by_key("npc_dota_hero_doom_bringer").unwrap();
        let def = dotaoss_core::hero_def(doom).unwrap();
        snapshot
            .players
            .iter_mut()
            .find(|p| p.unit == Some(own))
            .unwrap()
            .hero = doom;
        let hero = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id == own)
            .unwrap();
        hero.unit.hero = Some(doom);
        hero.unit.abilities = def
            .abilities
            .iter()
            .filter(|&&ab| def.innate != Some(ab) && !dotaoss_core::is_linked_sub_ability(ab))
            .take(4)
            .map(|&id| AbilityView {
                id,
                level: Some(1),
                max_level: 4,
                aim: Aim::Own,
                passive: false,
                on: false,
                own: Some(dotaoss_proto::OwnAbilityView {
                    range: Some(300),
                    enabled: true,
                    ..Default::default()
                }),
            })
            .collect();
    });
    rig.state.borrow_mut().workshop_layout = true;
    rig.run(
        r#"
        local bot = GetBot()
        assert(bot:GetAbilityInSlot(0) ~= nil)
        assert(bot:GetAbilityInSlot(1) ~= nil)
        assert(bot:GetAbilityInSlot(2) ~= nil)
        -- Dota 7.42a (round-5 run probe14): Doom's script keeps two empty abilities in 3 and 4, no ability of his kit
        assert(bot:GetAbilityInSlot(3):GetName() == 'doom_bringer_empty1')
        assert(bot:GetAbilityInSlot(4):GetName() == 'doom_bringer_empty2')
        local ult = bot:GetAbilityInSlot(5)
        assert(ult ~= nil and ult:IsUltimate())
    "#,
    )
    .unwrap();
}

#[test]
fn linked_sub_abilities_resolve_hidden_and_activate_when_swapped_in() {
    let mut rig = Rig::new(|snapshot, own| {
        let phoenix = dotaoss_core::hero_by_key("npc_dota_hero_phoenix").unwrap();
        snapshot
            .players
            .iter_mut()
            .find(|p| p.unit == Some(own))
            .unwrap()
            .hero = phoenix;
        let hero = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id == own)
            .unwrap();
        hero.unit.hero = Some(phoenix);
        hero.unit.abilities[0].id = AbilityId::ICARUS_DIVE;
        hero.unit.abilities[0].level = Some(1);
    });
    rig.run(
        r#"
        bot = GetBot()
        dive = bot:GetAbilityByName('phoenix_icarus_dive')
        stop = bot:GetAbilityByName('phoenix_icarus_dive_stop')
        launch = bot:GetAbilityByName('phoenix_launch_fire_spirit')
        assert(dive ~= nil and stop ~= nil and launch ~= nil)
        assert(stop:IsHidden() and not stop:IsFullyCastable() and stop:IsActivated())
        assert(not dive:IsHidden() and dive:IsActivated())
    "#,
    )
    .unwrap();
    {
        let mut state = rig.state.borrow_mut();
        let own = state.own_id().unwrap();
        let hero = state
            .snapshot
            .as_mut()
            .unwrap()
            .units
            .iter_mut()
            .find(|u| u.unit.id == own)
            .unwrap();
        hero.unit.abilities[0].id = AbilityId::ICARUS_DIVE_STOP;
    }
    rig.run(
        r#"
        assert(not stop:IsHidden() and stop:IsFullyCastable() and stop:IsActivated())
        assert(dive:IsHidden() and not dive:IsFullyCastable())
        bot:Action_UseAbility(stop)
    "#,
    )
    .unwrap();
    let mut state = rig.state.borrow_mut();
    state.flush_actions(0, false);
    assert!(state.orders.iter().any(|o| o.unit_order()
        == Some(&Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::None,
        })));
}

#[test]
fn stage3_combat_reads_and_item_sale_use_the_observed_hero() {
    let mut rig = Rig::new(|snapshot, own| {
        let kaya = dotaoss_core::item_by_key("item_kaya").unwrap();
        let mut item = treads_item(None);
        item.id = kaya;
        let hero = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id == own)
            .unwrap();
        hero.unit.items = vec![Some(item)];
        hero.unit.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::GHOST_FORM,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: dotaoss_proto::Ticks::new(60),
                total: dotaoss_proto::Ticks::new(60),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
        });
        hero.unit.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::RIKI_SMOKE_SCREEN,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: dotaoss_proto::Ticks::new(30),
                total: dotaoss_proto::Ticks::new(30),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
        });
    });
    rig.run(
        r#"
        local bot = GetBot()
        assert(bot:IsAttackImmune() and bot:IsBlind())
        assert(bot:GetSpellAmp() > 0)
        assert(bot:GetOffensivePower() > 0)
        assert(bot:GetMagicResist() > 0)
        assert(bot:GetDayTimeVisionRange() > 0 and bot:GetBaseMovementSpeed() > 0)
        assert(GetHeroAssists(0) == 0)
        bot:ActionImmediate_SellItem(bot:GetItemInSlot(0))
    "#,
    )
    .unwrap();
    let state = rig.state.borrow();
    assert!(
        state
            .orders
            .iter()
            .any(|o| matches!(o.unit_order(), Some(Order::Sell { .. })))
    );
}

#[test]
fn stage3_map_queries_expose_spawners_and_allow_pickup_of_observed_loot() {
    let mut rig = Rig::new(|snapshot, _| {
        snapshot.map = dotaoss_core::map_of(dotaoss_proto::MapId(0));
        snapshot.loot.push(LootView {
            id: EntityId::new(888, 1),
            pos: Vec2::from_ints(9000, 9000),
            item: ItemId::IRON_BRANCH,
            charges: None,
            seen_by: None,
            level: 1,
        });
    });
    rig.run(
        r#"
        local bot = GetBot()
        assert(#GetIncomingTeleports() == 0)
        assert(#GetNeutralSpawners() > 0)
        local dropped = GetDroppedItemList()
        assert(#dropped == 1 and dropped[1].item:GetName() == 'item_branches' and dropped[1].item:IsItem())
        bot:Action_PickUpItem(dropped[1].item)
        bot:ActionQueue_AttackMove(Vector(100, 200, 0))
    "#,
    )
    .unwrap();
    let state = rig.state.borrow();
    assert!(state.orders.iter().any(|o| matches!(
        o.unit_order(),
        Some(Order::Take {
            target: dotaoss_proto::TakeTarget(id)
        }) if id.index() == 888
    )));
}

#[test]
fn stage3_ability_reads_and_autocast_use_the_observed_ability_slots() {
    let mut rig = Rig::new(|snapshot, own| {
        let hero = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id == own)
            .unwrap();
        hero.unit.abilities.push(AbilityView {
            id: AbilityId::POISON_ATTACK,
            level: Some(1),
            max_level: 4,
            aim: Aim::Unit,
            passive: false,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                mana_cost: 20,
                range: Some(600),
                enabled: true,
                ..Default::default()
            }),
        });
    });
    let poison_slot = rig
        .state
        .borrow()
        .snapshot
        .as_ref()
        .unwrap()
        .units
        .iter()
        .find(|u| u.unit.kind == UnitKind::Hero && u.unit.team == Team::Radiant)
        .unwrap()
        .unit
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::POISON_ATTACK)
        .unwrap();
    rig.run(
        r#"
        local bot = GetBot()
        local raze = bot:GetAbilityInSlot(0)
        assert(raze:GetAOERadius() > 0 and raze:GetCooldown() > 0)
        assert(raze:GetHeroLevelRequiredToUpgrade() >= 1)
        local ult = bot:GetAbilityInSlot(5)
        assert(ult:GetHeroLevelRequiredToUpgrade() >= 6)
        raze:ToggleAutoCast()
        local poison = bot:GetAbilityByName('viper_poison_attack')
        assert(poison ~= nil)
        poison:ToggleAutoCast()
        "#,
    )
    .unwrap();
    let state = rig.state.borrow();
    assert!(
        !state.orders.iter().any(|o| matches!(
            o.unit_order(),
            Some(Order::ToggleAuto { slot }) if *slot == AbilitySlot::of::<0>()
        )),
        "non-autocast Shadowraze must not emit ToggleAuto"
    );
    assert!(state.orders.iter().any(|o| matches!(
        o.unit_order(),
        Some(Order::ToggleAuto { slot }) if usize::from(slot.index()) == poison_slot
    )));
}

#[test]
fn dead_own_hero_queries_remain_safe_while_foreign_fog_stays_hidden() {
    let mut rig = Rig::new(|snapshot, own| {
        snapshot
            .players
            .iter_mut()
            .find(|p| p.unit == Some(own))
            .unwrap()
            .respawn_left = 300;
        snapshot.units.retain(|u| u.unit.id != own);
        let _ = StatusFlags::STUNNED;
    });
    assert_eq!(
        rig.run(
            r#"
            local bot = GetBot()
            assert(type(bot:DistanceFromSecretShop()) == 'number')
            assert(type(bot:DistanceFromFountain()) == 'number')
            assert(not bot:HasModifier('modifier_stunned') and not bot:IsIllusion())
            assert(#bot:GetNearbyHeroes(1000, true, BOT_MODE_NONE) == 0)
            return true
        "#
        ),
        Ok(Value::Boolean(true))
    );
}
