use crate::support;

use dotaoss_lua::{GcStress, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, ItemId, Order, SlotId, Target, Team, Vec2};

#[test]
fn ability_and_item_reads_follow_received_mana_cooldowns_charges_and_item_removal() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    for index in 0..2 {
        support::apply_cheats(
            &mut local,
            &mut sessions,
            index,
            &[Cheat::Item {
                item: ItemId::TANGO,
            }],
        );
    }
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let slot = SlotId::new(index as u8).expect("slot");
        let mut view = sessions[index].current().expect("view").clone();
        let own = sessions[index].own_hero().expect("hero").id;
        let key =
            dotaoss_core::ability_def(sessions[index].own_hero().expect("hero").abilities[0].id)
                .expect("definition")
                .key;
        let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
        lua.set_gc_stress(GcStress::Full);
        let source = r#"
            local phase, ability, item = 0, nil, nil
            function Think()
                phase = phase + 1
                if phase == 1 then
                    ability = GetBot():GetAbilityByName('__ABILITY__')
                    item = GetBot():GetItemInSlot(0)
                end
                assert(ability and item)
                for _, name in ipairs({'GetManaCost','GetCooldownTimeRemaining','IsCooldownReady','GetCurrentCharges'}) do
                    assert(type(ability[name]) == 'function')
                    assert(not pcall(ability[name],{}))
                    assert(not pcall(ability[name],setmetatable({}, {__index=ability})))
                end
                assert(ability:GetManaCost() == 37 and ability:GetCurrentCharges() == 0)
                assert(ability:GetCooldownTimeRemaining() == (phase == 1 and 2.5 or (phase == 2 and 1/30 or 0)))
                assert(ability:IsCooldownReady() == (phase >= 3))
                if phase <= 3 then
                    assert(item:GetManaCost() == 19)
                    assert(item:GetCurrentCharges() == (phase == 1 and 7 or 2))
                    assert(item:GetCooldownTimeRemaining() == (phase == 1 and 1.5 or (phase == 2 and 1/30 or 0)))
                    assert(item:IsCooldownReady() == (phase >= 3))
                else
                    assert(GetBot():GetItemInSlot(0) == nil and item:IsNull())
                    for _, name in ipairs({'GetManaCost','GetCooldownTimeRemaining','IsCooldownReady','GetCurrentCharges'}) do
                        local ok, reason = pcall(item[name],item)
                        assert(not ok and string.find(tostring(reason),'ability is no longer known',1,true))
                    end
                end
                GetBot():ActionImmediate_SwapItems(phase,phase)
            end
        "#.replace("__ABILITY__",key);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "ability_state_queries",
            source.as_bytes(),
        )
        .expect("script");
        for phase in 1..=5 {
            view.tick = view
                .tick
                .saturating_add(dotaoss_proto::Ticks::new(if phase == 5 { 481 } else { 1 }));
            let unit = view
                .units
                .iter_mut()
                .find(|unit| unit.id == own)
                .expect("hero");
            unit.abilities[0].level = Some(1);
            unit.abilities[0].set_mana_cost(Some(37));
            unit.abilities[0].set_cooldown_left(dotaoss_proto::Ticks::new(match phase {
                1 => 75,
                2 => 1,
                _ => 0,
            }));
            if phase < 4 {
                let item = unit.items[0].as_mut().expect("tango");
                item.set_mana_cost(19);
                item.set_cooldown_left(dotaoss_proto::Ticks::new(match phase {
                    1 => 45,
                    2 => 1,
                    _ => 0,
                }));
                item.charges = Some(if phase == 1 { 7 } else { 2 });
            } else {
                unit.items[0] = None;
            }
            if phase == 5 {
                let kit = dotaoss_proto::Kit {
                    abilities: unit.abilities.clone(),
                    items: unit.items.clone(),
                    town_portal: unit.town_portal,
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
                player.deaths = 1;
                view.units.retain(|unit| unit.id != own);
                view.aggro.clear();
            }
            support::ingest_tick(&mut sessions[index], view.clone(), Vec::new());
            if phase == 5 {
                assert!(sessions[index].entity(own).is_none());
            }
            let turn = lua.think(&sessions[index]).expect("think");
            support::assert_ran_clean(&turn);
            assert_eq!(turn.bots[0].orders.len(), 1);
            assert_eq!(
                turn.bots[0].orders[0]
                    .unit_order()
                    .cloned()
                    .expect("unit order"),
                Order::Swap {
                    from: dotaoss_proto::ItemSlot::new(phase as u8).expect("slot"),
                    to: dotaoss_proto::ItemSlot::new(phase as u8).expect("slot")
                }
            );
        }
    }
}

#[test]
fn enemy_item_cooldown_and_castability_are_unobserved_even_when_the_item_is_visible() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::ItemSlot;
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::Item {
                item: ItemId::PHASE_BOOTS,
            },
            Cheat::AllVision { on: true },
        ],
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[Cheat::Item {
            item: ItemId::PHASE_BOOTS,
        }],
    );
    let order = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    );
    let streams = local
        .step(&[&[], &[order]])
        .expect("use through the ordinary order path");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    for _ in 0..3 {
        let streams = local.step(&[&[], &[]]).expect("cooldown");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert_eq!(
        sessions[1].own_hero().expect("hero").items[0]
            .as_ref()
            .expect("boots")
            .cooldown_left(),
        // Phase Boots AbilityCooldown 8 s = 240 ticks, three ticks after the use.
        dotaoss_proto::Ticks::new(237)
    );
    assert_eq!(
        sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .find(|unit| unit.team == Team::Dire && unit.hero.is_some())
            .expect("seen enemy")
            .items[0]
            .as_ref()
            .expect("seen boots")
            .cooldown_left(),
        dotaoss_proto::Ticks::ZERO
    );
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let slot = SlotId::new(index as u8).expect("slot");
        let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
        lua.set_gc_stress(GcStress::Full);
        lua.add_script(slot, ScriptKind::Takeover, "unobserved_item_cooldown", br#"
            function Think()
                local own = GetBot():GetItemInSlot(0)
                local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
                assert(own and enemy)
                local item = enemy:GetItemInSlot(0)
                assert(item and item:GetName() == 'item_phase_boots')
                for _, name in ipairs({'GetCooldownTimeRemaining','IsCooldownReady','IsFullyCastable'}) do
                    local ok, reason = pcall(item[name], item)
                    assert(not ok and string.find(tostring(reason), 'cooldown is not observed', 1, true))
                end
                if GetTeam() == TEAM_DIRE then
                    assert(own:GetCooldownTimeRemaining() > 0 and not own:IsCooldownReady() and not own:IsFullyCastable())
                else
                    assert(own:GetCooldownTimeRemaining() == 0 and own:IsCooldownReady() and own:IsFullyCastable())
                end
                GetBot():Action_MoveToLocation(Vector(123,456,0))
            end
        "#).expect("script");
        let turn = lua.think(&sessions[index]).expect("think");
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1);
        assert_eq!(
            turn.bots[0].orders[0]
                .unit_order()
                .cloned()
                .expect("unit order"),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9339, 9672))
            }
        );
    }
}

#[test]
fn charge_queries_follow_the_received_pool_and_restore_timer() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let session = &mut sessions[0];
    let own = session.own_hero().unwrap().id;
    let mut view = session.current().unwrap().clone();
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "ability_charges",
        br#"
        local phase = 0
        function Think()
            phase = phase + 1
            local ability = GetBot():GetAbilityInSlot(0)
            assert(ability:GetCurrentCharges() == (phase == 1 and 2 or 3))
            assert(ability:GetChargeRestoreTimeRemaining() == (phase == 1 and 1.5 or 0))
        end
        "#,
    )
    .unwrap();
    for (charges, left) in [(2, 45), (3, 0)] {
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
        let hero = view.units.iter_mut().find(|unit| unit.id == own).unwrap();
        hero.abilities[0].set_charges(charges);
        hero.abilities[0].set_charge_restore_left(dotaoss_proto::Ticks::new(left));
        support::ingest_tick(session, view.clone(), Vec::new());
        let turn = lua.think(session).unwrap();
        support::assert_ran_clean(&turn);
    }
}

#[test]
fn fire_remnant_projects_live_charges_and_withholds_them_from_enemies() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{AbilityId, AbilitySlot};

    let heroes = [
        (Team::Radiant, HeroId::EMBER_SPIRIT),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ];
    let (mut local, mut sessions) = support::local_for_heroes_with_cheats(&heroes);
    let seat = SlotId::of::<0>();
    let ability = AbilityId::FIRE_REMNANT;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Levels { count: 5 }, Cheat::AllVision { on: true }],
    );
    let hero = sessions[0].own_hero().unwrap();
    let slot = AbilitySlot::new(
        hero.abilities
            .iter()
            .position(|row| row.id == ability)
            .unwrap() as u8,
    )
    .expect("slot");
    let aim = hero.pos + Vec2::from_ints(300, 0);
    let target = Target::Pos(aim);
    support::face_toward(&mut local, &mut sessions, 0, aim);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Learn { slot })],
    );
    assert_eq!(
        sessions[0].own_hero().unwrap().abilities[usize::from(slot.index())].charges(),
        3
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cast { slot, target })],
    );
    support::advance_sessions(&mut local, &mut sessions, 15);

    let own = sessions[0].own_hero().unwrap();
    let spent = own.abilities[usize::from(slot.index())];
    assert_eq!(spent.charges(), 2);
    // AbilityChargeRestoreTime 35 s = 1050 ticks, 15 ticks after the cast.
    assert_eq!(spent.charge_restore_left(), dotaoss_proto::Ticks::new(1035));
    let enemy_view = sessions[1].current().unwrap();
    let seen_id = enemy_view.player(seat).unwrap().unit.unwrap();
    let hidden = enemy_view.unit(seen_id).unwrap().abilities[usize::from(slot.index())];
    assert_eq!(
        (hidden.charges(), hidden.charge_restore_left()),
        (0, dotaoss_proto::Ticks::ZERO)
    );
    check_fire_remnant_lua(&sessions[0], heroes[0], seat, "GetBot()", spent);
    check_fire_remnant_lua(
        &sessions[1],
        heroes[1],
        SlotId::of::<1>(),
        "GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]",
        hidden,
    );
}

fn check_fire_remnant_lua(
    session: &dotaoss_bot_sdk::BotSession,
    (side, hero): (Team, HeroId),
    slot: SlotId,
    caster: &str,
    ability: dotaoss_proto::AbilityView,
) {
    let key = dotaoss_core::ability_def(ability.id).unwrap().key;
    let script = format!(
        r#"
        function Think()
            local caster = {caster}
            assert(caster and caster:CanBeSeen())
            local ability = caster:GetAbilityByName('{key}')
            assert(ability:GetCurrentCharges() == {charges})
            assert(ability:GetChargeRestoreTimeRemaining() == {restore} / 30)
        end"#,
        charges = ability.charges(),
        restore = ability.charge_restore_left().count()
    );
    let mut lua = support::default_team(side, slot, hero);
    lua.add_script(
        slot,
        ScriptKind::Takeover,
        "fire_remnant_charges",
        script.as_bytes(),
    )
    .unwrap();
    let turn = lua.think(session).unwrap();
    support::assert_ran_clean(&turn);
}
