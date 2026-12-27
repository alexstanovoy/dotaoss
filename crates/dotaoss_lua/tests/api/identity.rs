use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{BotSeat, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, ItemSlot, Kit, Order, SlotId, Team};

#[test]
fn cached_ability_and_item_handles_read_the_owned_kit_after_death_and_track_expiry() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let item = dotaoss_core::item_by_key("item_branches").expect("item");
    let orders: Vec<_> = [
        Order::Buy { item },
        Order::Learn {
            slot: dotaoss_proto::AbilitySlot::of::<0>(),
        },
    ]
    .into_iter()
    .map(|order| crate::support::issue(&mut sessions[0], IssuedOrder::hero(order)))
    .collect();
    let streams = local.step(&[&orders, &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let mut lua = team(&[0]);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "dead_kit",
        br#"
        local ability,item,innate
        function Think()
            local b=GetBot()
            if ability==nil then
                ability=b:GetAbilityByName('nevermore_shadowraze1')
                innate=b:GetAbilityByName('nevermore_necromastery')
                item=b:GetItemInSlot(0)
                assert(ability~=nil and item~=nil and innate~=nil)
            else
                assert(not b:IsAlive() and b:GetLevel()==7)
                assert(ability==b:GetAbilityByName('nevermore_shadowraze1'))
                assert(item==b:GetItemInSlot(0))
                assert(innate==b:GetAbilityByName('nevermore_necromastery'))
                assert(not ability:IsNull() and ability:GetLevel()==1)
                assert(not item:IsNull() and item:GetName()=='item_branches')
                assert(not innate:IsNull() and innate:GetLevel()==1)
                assert(not ability:IsFullyCastable() and not ability:CanAbilityBeUpgraded())
                assert(b:GetUnitName()=='npc_dota_hero_nevermore')
            end
        end
    "#,
    )
    .expect("script");
    assert!(lua.think(&sessions[0]).expect("first").failures.is_empty());
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(
        dotaoss_client_sdk::SessionOptions::default().forget_after_ticks + 1,
    ));
    let hero = sessions[0].own_hero().expect("hero").clone();
    view.units.retain(|unit| unit.id != hero.id);
    let player = view
        .players
        .iter_mut()
        .find(|player| player.slot == SlotId::of::<0>())
        .expect("player");
    player.respawn_left = dotaoss_proto::Ticks::new(600);
    player.level = 7;
    player.set_kit(Some(Kit {
        abilities: hero.abilities,
        items: hero.items,
        town_portal: hero.town_portal,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    }));
    support::ingest_tick(&mut sessions[0], view, Vec::new());
    let turn = lua.think(&sessions[0]).expect("dead think");
    support::assert_ran_clean(&turn);
}
fn team(slots: &[u8]) -> LuaTeam {
    LuaTeam::new(
        Team::Radiant,
        &slots
            .iter()
            .map(|&slot| BotSeat {
                slot: SlotId::new(slot).expect("slot"),
                hero: HeroId::SHADOW_FIEND,
            })
            .collect::<Vec<_>>(),
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    )
    .expect("team")
}
#[test]
fn a_cached_item_cannot_activate_a_replacement_in_its_old_slot() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for name in ["item_clarity", "item_branches"] {
        let item = dotaoss_core::item_by_key(name).expect("item");
        let order = crate::support::issue(&mut sessions[0], IssuedOrder::hero(Order::Buy { item }));
        let streams = local.step(&[&[order], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    let mut lua = team(&[0]);
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "stale_item", b"local item function Think() if item == nil then item=GetBot():GetItemInSlot(0) assert(item~=nil) else GetBot():Action_UseAbility(item) end end").expect("script");
    assert!(lua.think(&sessions[0]).expect("cache").failures.is_empty());
    let swap = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<1>(),
        }),
    );
    let streams = local.step(&[&[swap], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let turn = lua.think(&sessions[0]).expect("think");
    assert!(turn.bots[0].orders.is_empty());
    assert!(
        turn.failures[0]
            .error
            .to_string()
            .contains("stale ability handle")
    );
}
#[test]
fn bot_state_getters_read_the_receiver_instead_of_the_executing_seat() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let mut lua = team(&[0, 2]);
    for (slot, mode, value, desire) in [(0, 1, 17, "0.25"), (2, 2, 29, "0.75")] {
        let source = format!(
            r#"local calls=0 function GetDesire() return {desire} end
        function OnStart() local b=GetBot() b:SetTarget(b) b:SetNextItemPurchaseValue({value}) end
        function Think() calls=calls+1 if calls>1 then local a,b=GetTeamMember(1),GetTeamMember(2)
        assert(a:GetTarget()==a and b:GetTarget()==b)
        assert(a:GetNextItemPurchaseValue()==17 and b:GetNextItemPurchaseValue()==29)
        assert(a:GetActiveMode()==1 and b:GetActiveMode()==2)
        assert(a:GetActiveModeDesire()==0.25 and b:GetActiveModeDesire()==0.75) end end"#
        );
        lua.add_script(
            SlotId::new(slot).expect("slot"),
            ScriptKind::Mode(mode),
            "receiver",
            source.as_bytes(),
        )
        .expect("script");
    }
    assert!(lua.think(&sessions[0]).expect("first").failures.is_empty());
    let streams = local.step(&[&[], &[], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let turn = lua.think(&sessions[0]).expect("second");
    support::assert_ran_clean(&turn);
}
#[test]
fn respawn_time_converts_six_hundred_protocol_ticks_to_twenty_seconds() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    support::advance(&mut sessions[0], |view| {
        let hero = view
            .units
            .iter()
            .find(|unit| unit.owner == Some(SlotId::of::<0>()) && unit.hero.is_some())
            .expect("hero")
            .clone();
        view.units.retain(|unit| unit.id != hero.id);
        let player = view
            .players
            .iter_mut()
            .find(|player| player.slot == SlotId::of::<0>())
            .expect("player");
        player.respawn_left = dotaoss_proto::Ticks::new(600);
        player.set_kit(Some(Kit {
            abilities: hero.abilities,
            items: hero.items,
            town_portal: hero.town_portal,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: 0,
            max_mana: 0,
            recap: None,
        }));
    });
    let mut lua = team(&[0]);
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"respawn",b"function Think() assert(not GetBot():IsAlive()) assert(GetBot():GetRespawnTime()==20) end").expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn bot_state_survives_the_dead_heros_unit_track_expiring() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(&[0]);
    lua.add_script(SlotId::of::<0>(),ScriptKind::Takeover,"remember",b"local saved function Think() local b=GetBot() if saved==nil then saved=b b:SetTarget(b) b:SetNextItemPurchaseValue(17) else assert(b==saved) assert(b:GetTarget()==b) assert(b:GetNextItemPurchaseValue()==17) assert(not b:IsNull()) end end").expect("script");
    assert!(lua.think(&sessions[0]).expect("first").failures.is_empty());
    let mut view = sessions[0].current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(
        dotaoss_client_sdk::SessionOptions::default().forget_after_ticks + 1,
    ));
    let hero = view
        .units
        .iter()
        .find(|unit| unit.owner == Some(SlotId::of::<0>()) && unit.hero.is_some())
        .expect("hero")
        .clone();
    view.units.retain(|unit| unit.id != hero.id);
    let player = view
        .players
        .iter_mut()
        .find(|player| player.slot == SlotId::of::<0>())
        .expect("player");
    player.respawn_left = dotaoss_proto::Ticks::new(600);
    player.set_kit(Some(Kit {
        abilities: hero.abilities,
        items: hero.items,
        town_portal: hero.town_portal,
        sellable_slots: 0,
        reincarnating: false,
        neutral: None,
        max_hp: 0,
        max_mana: 0,
        recap: None,
    }));
    support::ingest_tick(&mut sessions[0], view, Vec::new());
    assert!(
        !sessions[0]
            .entities()
            .iter()
            .any(|track| track.id == hero.id),
        "fixture expired the unit track"
    );
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}
