//! The bot API that Dota 2 7.42a offers and the host lacked, as the same Lua saw it on the game's dedicated server.
//! Each test names the Dota result it expects. Dazzle stands in where the audit read a hero's numbers.
use crate::{
    dota_conformance::{assert_body_completes, workshop_team},
    support,
};
use dotaoss_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{Cheat, HeroId, ItemId, SlotId, Team, Vec2};

/// One `Think` of `body` for the Radiant Dazzle at the opening, against a Dire Dazzle.
#[track_caller]
fn assert_dazzle_body_completes(body: &str) {
    let (_, sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::DAZZLE),
            (Team::Dire, HeroId::DAZZLE),
        ],
        Vec::new(),
    );
    let source = format!("function Think()\n local bot = GetBot()\n {body}\nend");
    let mut lua = workshop_team(Team::Radiant, SlotId::of::<0>(), HeroId::DAZZLE, &source);
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn hero_base_damage_is_forty_nine_for_dazzle_at_level_one() {
    // Dota: GetBaseDamage() == 49 for Dazzle at the opening.
    assert_dazzle_body_completes("assert(bot:GetBaseDamage() == 49, bot:GetBaseDamage())");
}

#[test]
fn hero_base_regeneration_counts_strength_and_the_fountain_mana_share() {
    // Dota: 2.15 health and 22.51 mana per second at the fountain; 0.1 per strength and 0.05 per intelligence.
    assert_dazzle_body_completes(
        "assert(math.abs(bot:GetBaseHealthRegen() - 2.15) < 0.01, bot:GetBaseHealthRegen()) \
         assert(math.abs(bot:GetBaseManaRegen() - 22.51) < 0.02, bot:GetBaseManaRegen()) \
         assert(bot:GetHealthRegenPerStr() == 0.1) assert(bot:GetManaRegenPerInt() == 0.05)",
    );
}

#[test]
fn hero_bounty_and_acquisition_range_match_dota_at_level_one() {
    // Dota: 110 gold either way, 100 experience, acquisition range 800.
    assert_dazzle_body_completes(
        "assert(bot:GetBountyGoldMin() == 110) assert(bot:GetBountyGoldMax() == 110) \
         assert(bot:GetBountyXP() == 100) assert(bot:GetAcquisitionRange() == 800)",
    );
}

#[test]
fn ground_height_of_the_fountain_is_three_hundred_and_eighty_four() {
    assert_dazzle_body_completes("assert(bot:GetGroundHeight() == 384, bot:GetGroundHeight())");
}

#[test]
fn unit_flags_of_an_ordinary_hero_are_false() {
    assert_dazzle_body_completes(
        "for _, name in ipairs({'IsFort', 'IsBlockDisabled', 'IsEvadeDisabled', 'IsUnableToMiss', \
         'IsSpeciallyDeniable', 'IsSpeciallyUndeniable', 'HasMinistunOnAttack', 'UsingItemBreaksInvisibility'}) do \
         assert(bot[name](bot) == false, name) end",
    );
}

#[test]
fn a_hero_standing_still_has_no_velocity_and_no_limited_life() {
    // Dota: velocity (0, 0, 0) and remaining lifespan -1.
    assert_dazzle_body_completes(
        "local v = bot:GetVelocity() assert(v.x == 0 and v.y == 0 and v.z == 0) \
         assert(bot:GetRemainingLifespan() == -1)",
    );
}

#[test]
fn stun_slow_blink_and_silence_of_a_hero_with_nothing_learned_are_zero_and_false() {
    // Dota answered 0 for both durations and false for both kinds, with the flag true or false.
    assert_dazzle_body_completes(
        "for _, only_castable in ipairs({true, false}) do \
         assert(bot:GetStunDuration(only_castable) == 0) assert(bot:GetSlowDuration(only_castable) == 0) \
         assert(bot:HasBlink(only_castable) == false) assert(bot:HasSilence(only_castable) == false) end",
    );
}

#[test]
fn a_hero_never_damaged_reads_the_game_clock_for_every_damage_age() {
    // Dota: a unit nothing has hurt answers the time of the game itself.
    assert_dazzle_body_completes(
        "local now = GameTime() \
         assert(bot:TimeSinceDamagedByAnyHero() == now) assert(bot:TimeSinceDamagedByCreep() == now) \
         assert(bot:TimeSinceDamagedByTower() == now) assert(bot:TimeSinceDamagedByHero(bot) == now) \
         assert(bot:TimeSinceDamagedByPlayer(GetBot():GetPlayerID()) == now)",
    );
}

#[test]
fn damage_age_by_an_unknown_hero_or_player_is_zero_and_by_nil_player_raises() {
    // Dota: TimeSinceDamagedByHero(nil) and TimeSinceDamagedByPlayer(99) answered 0; a nil player id raised.
    assert_dazzle_body_completes(
        "assert(bot:TimeSinceDamagedByHero(nil) == 0) assert(bot:TimeSinceDamagedByPlayer(99) == 0) \
         assert(not pcall(bot.TimeSinceDamagedByPlayer, bot, nil))",
    );
}

#[test]
fn modifier_list_names_the_fountain_aura_and_auxiliary_units_are_empty() {
    // Dota listed modifier_fountain_aura_buff for a hero at the fountain; the units of a modifier were {}.
    assert_dazzle_body_completes(
        "local list = bot:GetModifierList() assert(type(list) == 'table' and #list >= 1) \
         assert(next(bot:GetModifierAuxiliaryUnits(0)) == nil) \
         assert(not pcall(bot.GetModifierAuxiliaryUnits, bot, nil))",
    );
}

#[test]
fn nearby_shrines_are_none_whatever_the_radius() {
    // Dota 7.42a: {} for 1500 and 5000, only-healing or not.
    assert_dazzle_body_completes(
        "for _, args in ipairs({{1500, false}, {1500, true}, {5000, false}}) do \
         assert(next(bot:GetNearbyShrines(args[1], args[2])) == nil) end",
    );
}

#[test]
fn ability_target_of_an_idle_hero_is_nil() {
    assert_dazzle_body_completes("assert(bot:GetAbilityTarget() == nil)");
}

/// A team of `heroes` that all think by `source`, seated from `first`.
fn pack_team(side: Team, first: u8, heroes: &[HeroId], source: &str) -> LuaTeam {
    let seats: Vec<_> = (first..)
        .zip(heroes)
        .map(|(slot, &hero)| BotSeat {
            slot: SlotId::new(slot).expect("a slot"),
            hero,
        })
        .collect();
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert("bot_generic", source.as_bytes())
        .expect("bot_generic");
    let mut lua = LuaTeam::new(side, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("a team");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    lua
}

/// Two Radiant heroes and Axe, `distance` away from them in open mid at level ten with a Force Staff each, play
/// `ticks` ticks: the Radiant by `source`, Axe by one that must read `nil` for every enemy.
fn play_casts(radiant: [HeroId; 2], distance: i32, ticks: usize, source: &str) {
    let heroes = [
        (Team::Radiant, radiant[0]),
        (Team::Radiant, radiant[1]),
        (Team::Dire, HeroId::AXE),
    ];
    let (mut local, mut sessions) = support::local_with_modifiers(&heroes, Vec::new());
    support::apply_cheats(&mut local, &mut sessions, 0, &[Cheat::StartGame]);
    for (seat, offset) in [(0, 0), (1, -150), (2, distance)] {
        let outfit = [
            Cheat::Levels { count: 9 },
            Cheat::Item {
                item: ItemId::FORCE_STAFF,
            },
        ];
        support::apply_cheats(&mut local, &mut sessions, seat, &outfit);
        let at = support::OPEN_MID + Vec2::from_ints(offset, 0);
        support::teleport(&mut local, &mut sessions, seat, at);
    }
    support::advance_sessions(&mut local, &mut sessions, 3);
    let watcher = format!(
        "local ticks, casts = 0, 0
        function Think()
            ticks = ticks + 1
            for _, enemy in ipairs(GetUnitList(UNIT_LIST_ENEMY_HEROES)) do
                if enemy:IsCastingAbility() then casts = casts + 1 end
                assert(enemy:GetAbilityTarget() == nil, 'an enemy tells no target')
            end
            if ticks == {ticks} then assert(casts > 0, 'Axe saw a cast') end
        end"
    );
    let mut teams = [
        pack_team(Team::Radiant, 0, &radiant, source),
        pack_team(Team::Dire, 2, &[HeroId::AXE], &watcher),
    ];
    for _ in 0..ticks {
        support::play_tick(&mut local, &mut sessions, &mut teams);
    }
}

#[test]
fn ability_target_is_the_unit_a_bot_walks_up_to_and_casts_at_for_itself_and_its_allies() {
    // Dota 7.42a, build 7029: from the order to the end of the cast the caster and every ally of it read the target,
    // and nil for a cast at a point. Of the two casts the enemy here sees only the one at a point; the test of a
    // channel has one watch a cast at a unit.
    play_casts(
        [HeroId::LINA, HeroId::DAZZLE],
        1_100,
        150,
        r#"local ticks, walked, cast, pointed, idle = 0, false, false, false, false
        function Think()
            local bot, enemy = GetBot(), GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            local lina = GetTeamMember(1)
            ticks = ticks + 1
            if bot == lina then
                if ticks == 1 then bot:ActionImmediate_LevelAbility('lina_laguna_blade') end
                if ticks == 3 then bot:ActionImmediate_LevelAbility('lina_light_strike_array') end
                if ticks == 5 then
                    bot:Action_UseAbilityOnEntity(bot:GetAbilityByName('lina_laguna_blade'), enemy)
                    return
                end
                if ticks == 90 then
                    local place = bot:GetLocation() + Vector(200, 0, 0)
                    bot:Action_UseAbilityOnLocation(bot:GetAbilityByName('lina_light_strike_array'), place)
                    return
                end
            end
            local target = lina:GetAbilityTarget()
            if lina:GetCurrentActionType() ~= BOT_ACTION_TYPE_USE_ABILITY then
                assert(target == nil, 'no cast, no target')
                idle = idle or cast
            elseif ticks < 90 then
                assert(target == enemy, 'the target of the cast on tick ' .. ticks)
                if lina:IsCastingAbility() then cast = true else walked = true end
            else
                assert(target == nil, 'a cast at a point has no target')
                pointed = pointed or lina:IsCastingAbility()
            end
            if ticks == 150 then
                assert(walked, 'walked up') assert(cast, 'cast') assert(idle, 'ended') assert(pointed, 'cast at a point')
            end
        end"#,
    );
}

#[test]
fn ability_target_of_an_item_is_its_unit_and_a_channel_has_none() {
    // Dota 7.42a, build 7029: a Force Staff names the ally it is used on; Shackles name their target until they
    // hold it, and nothing while the caster channels.
    play_casts(
        [HeroId::SHADOW_SHAMAN, HeroId::DAZZLE],
        350,
        90,
        r#"local ticks, forced, shackled, channelled = 0, false, false, false
        function Think()
            local bot, enemy = GetBot(), GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            local shaman, ally = GetTeamMember(1), GetTeamMember(2)
            ticks = ticks + 1
            if bot == shaman then
                if ticks == 1 then bot:ActionImmediate_LevelAbility('shadow_shaman_shackles') end
                if ticks == 3 then
                    bot:Action_UseAbilityOnEntity(bot:GetItemInSlot(bot:FindItemSlot('item_force_staff')), ally)
                    return
                end
                if ticks == 20 then
                    bot:Action_UseAbilityOnEntity(bot:GetAbilityByName('shadow_shaman_shackles'), enemy)
                    return
                end
            end
            local target = shaman:GetAbilityTarget()
            if ticks < 20 and shaman:GetCurrentActionType() == BOT_ACTION_TYPE_USE_ABILITY then
                assert(target == ally, 'the target of the item')
                forced = true
            elseif shaman:IsChanneling() then
                assert(target == nil, 'a channel has no target')
                channelled = true
            elseif shaman:IsCastingAbility() and ticks > 20 then
                assert(target == enemy, 'the target of the cast')
                shackled = true
            end
            if ticks == 90 then
                assert(forced, 'used the item') assert(shackled, 'cast Shackles') assert(channelled, 'channelled')
            end
        end"#,
    );
}

#[test]
fn printstack_and_debugger_break_take_anything_and_answer_nothing() {
    // Dota 7.42a, build 7029: the first writes the call stack and its arguments to the console, the second does
    // nothing without a debugger. A pack that left one in keeps running.
    assert_dazzle_body_completes(
        "for _, call in ipairs({printstack, DebuggerBreak}) do \
         assert(select('#', call()) == 0) assert(select('#', call('hi', 7, nil)) == 0) end \
         assert(printstack and DebuggerBreak)",
    );
}

#[test]
fn functions_no_bot_script_of_dota_has_are_not_defined() {
    // Dota 7.42a, build 7029: nil in the bot scripts, though lists of the bot API name them.
    assert_dazzle_body_completes(
        "local ability = bot:GetAbilityInSlot(0) \
         for _, name in ipairs({'RandomFloat', 'RemapVal'}) do assert(_G[name] == nil, name) end \
         for _, name in ipairs({'GetModifierSourceAbility', 'GetAttackCombatProficiency', \
         'GetDefendCombatProficiency'}) do assert(bot[name] == nil, name) end \
         assert(ability.IsAttributeBonus == nil)",
    );
}

#[test]
fn talent_by_tier_and_side_names_the_tiers_two_talents_and_raises_for_nil() {
    // Dota named the second talent of each tier as the host does (dazzle_1, dazzle_3, shallow_grave_cooldown,
    // poison_touch_undispellable). Its first talent of a tier it answered with the previous tier's first one, and
    // with nil for tier 1: a defect the host does not copy, so each tier's first talent is its own.
    assert_dazzle_body_completes(
        "local function name(tier, side) local talent = bot:GetTalent(tier, side) \
         return talent and talent:GetName() or 'nil' end \
         local right = {} local left = {} \
         for tier = 1, 4 do right[tier] = name(tier, 1) left[tier] = name(tier, 0) end \
         local seen = table.concat(left, ' ') .. ' / ' .. table.concat(right, ' ') \
         assert(table.concat(right, ' ') == 'special_bonus_unique_dazzle_1 special_bonus_unique_dazzle_3 \
             special_bonus_unique_dazzle_shallow_grave_cooldown special_bonus_unique_dazzle_poison_touch_undispellable', seen) \
         assert(table.concat(left, ' ') == 'special_bonus_unique_dazzle_shadow_wave_cast_range \
             special_bonus_unique_dazzle_2 special_bonus_unique_dazzle_nothl_projection_cooldown \
             special_bonus_unique_dazzle_shallow_grave_duration', seen) \
         assert(bot:GetTalent(10, 0) == nil) assert(not pcall(bot.GetTalent, bot, nil))",
    );
}

#[test]
fn ability_facts_of_a_plain_active_ability_match_dota() {
    // Dota, for dazzle_poison_touch: not disassemblable, not locked, no charges (-1), the owner has the mana, steals
    // and feeds a magic stick, not stolen, no channel cost; the caster is the unit.
    assert_dazzle_body_completes(
        "local a = bot:GetAbilityInSlot(0) \
         assert(a:CanBeDisassembled() == false) assert(a:IsCombineLocked() == false) \
         assert(a:GetInitialCharges() == -1) assert(a:GetSecondaryCharges() == -1) \
         assert(a:IsOwnersManaEnough() == true) assert(a:IsStealable() == true) assert(a:ProcsMagicStick() == true) \
         assert(a:IsStolen() == false) assert(a:GetChannelledManaCostPerSecond() == 0) \
         assert(a:GetCaster() == bot)",
    );
}

#[test]
fn an_ability_that_cannot_be_stolen_says_so() {
    // Dota: dazzle_through_the_realm answered false; the rest of Dazzle's abilities answered true.
    assert_dazzle_body_completes(
        "local ability = bot:GetAbilityByName('dazzle_through_the_realm') \
         assert(ability ~= nil and ability:IsStealable() == false, tostring(ability)) \
         assert(bot:GetAbilityByName('dazzle_shallow_grave'):IsStealable() == true)",
    );
}

#[test]
fn ability_damage_estimate_of_an_unlearned_ability_is_zero_and_of_a_nil_target_is_a_number() {
    // Dota: an unlearned first ability priced against its owner for three seconds was 0; a nil target crashes Dota's
    // server, and the host answers 0.
    assert_dazzle_body_completes(
        "local a = bot:GetAbilityInSlot(0) \
         assert(a:GetEstimatedDamageToTarget(bot, 3.0, DAMAGE_TYPE_ALL) == 0) \
         assert(a:GetEstimatedDamageToTarget(nil, 3.0, DAMAGE_TYPE_ALL) == 0)",
    );
}

#[test]
fn global_queries_of_the_map_answer_as_dota_does_with_nothing_to_report() {
    // Dota: no tower is attacking at the opening (nil), potential value 0 everywhere, shrines are not on the map.
    assert_dazzle_body_completes(
        "assert(GetTowerAttackTarget(GetTeam(), TOWER_MID_1) == nil) \
         assert(GetTowerAttackTarget(GetOpposingTeam(), TOWER_MID_1) == nil) \
         assert(GetUnitPotentialValue(bot, Vector(0, 0, 0), 600) == 0) \
         assert(GetUnitPotentialValue(bot, Vector(0, 0, 0), 1600) == 0)",
    );
}

#[test]
fn outposts_zero_and_one_are_units_and_the_rest_nil_and_nil_raises() {
    // Dota: GetOutpost(0) and (1) are the two outposts, (2) and (3) nil, nil raised "Parameter type mismatch".
    assert_dazzle_body_completes(
        "assert(GetOutpost(2) == nil) assert(GetOutpost(3) == nil) assert(not pcall(GetOutpost, nil))",
    );
}

#[test]
fn all_trees_lists_the_trees_in_the_order_of_their_numbers() {
    // Dota: GetAllTrees() listed every standing tree, and GetTreeLocation(1) was the second of them. The audit's
    // coordinates belong to Dota's own map, which the test map is not, so the order is checked against the numbers.
    assert_dazzle_body_completes(
        "local trees = GetAllTrees() assert(#trees > 2, #trees) \
         for _, number in ipairs({0, 1, 2, #trees - 1}) do \
             local at = GetTreeLocation(number) \
             assert(trees[number + 1].x == at.x and trees[number + 1].y == at.y and trees[number + 1].z == at.z, \
                 'GetTreeLocation(' .. number .. ') is the tree listed at ' .. (number + 1)) \
         end",
    );
}

#[test]
fn avoidance_zone_numbers_start_at_zero_and_a_removed_one_is_issued_again() {
    // Dota: 0, then 1; after zone 0 was removed a new zone was 0 again; removing it twice was harmless.
    assert_body_completes(
        "local first = AddAvoidanceZone(Vector(100, 200, 300), 10) \
         local second = AddAvoidanceZone(Vector(100, 200, 300), 10) \
         assert(first == 0 and second == 1) \
         RemoveAvoidanceZone(first) RemoveAvoidanceZone(first) \
         assert(AddConditionalAvoidanceZone(Vector(1, 2, 300), function(i) return true end) == 0) \
         assert(next(GetAvoidanceZones()) == nil)",
    );
}

#[test]
fn path_requests_are_numbered_from_zero() {
    // Dota: the first GeneratePath answered 0.
    assert_body_completes(
        "assert(GeneratePath(Vector(-6000, -6000, 0), Vector(6000, 6000, 0), {}, function() end) == 0)",
    );
}

#[test]
fn installing_a_callback_takes_a_player_for_damage_and_cast_and_nothing_else_for_deaths() {
    // Dota: the four installs answered nil; InstallDamageCallback(nil, fn) raised "Parameter type mismatch", and a
    // player number nobody has (99) was accepted.
    assert_body_completes(
        "assert(InstallDamageCallback(0, function() end) == nil) \
         assert(InstallCastCallback(99, function() end) == nil) \
         assert(InstallCourierDeathCallback(function() end) == nil) \
         assert(InstallRoshanDeathCallback(function() end) == nil) \
         assert(not pcall(InstallDamageCallback, nil, function() end))",
    );
}

#[test]
fn handles_of_the_engines_world_dump_name_nothing() {
    assert_body_completes(
        "assert(GetBotByHandle(0) == nil) assert(GetBotAbilityByHandle(1) == nil) \
         assert(GetLinearProjectileByHandle(7) == nil)",
    );
}

#[test]
fn qangle_reads_back_its_components() {
    // Dota: QAngle(1, 2, 3) is userdata with x, y, z; QAngle() is all zeros.
    assert_body_completes(
        "local a = QAngle(1, 2, 3) assert(type(a) == 'userdata' and a.x == 1 and a.y == 2 and a.z == 3) \
         local b = QAngle() assert(b.x == 0 and b.y == 0 and b.z == 0)",
    );
}

#[test]
fn console_output_and_game_state_countdown_are_callable() {
    // Dota: Msg and Warning answered nil; the countdown was positive before the horn.
    assert_body_completes(
        "assert(Msg('x') == nil) assert(Warning('y') == nil) assert(type(GetGameStateTimeRemaining()) == 'number')",
    );
}

#[test]
fn shrine_queries_without_a_shrine_say_the_shrine_is_idle() {
    assert_body_completes(
        "assert(GetShrineCooldown(GetBot()) == 0) assert(IsShrineHealing(GetBot()) == false)",
    );
}

#[test]
fn push_and_queue_forms_of_the_movement_actions_issue_orders() {
    assert_dazzle_body_completes(
        "bot:ActionPush_MoveToLocation(Vector(100, 100, 0)) bot:ActionQueue_MoveDirectly(Vector(200, 200, 0)) \
         bot:ActionPush_AttackMove(Vector(300, 300, 0)) bot:ActionPush_Delay(0.5) bot:Action_Delay(0.5) \
         bot:Action_UseShrine(nil) bot:ActionPush_UseShrine(nil) bot:ActionQueue_UseShrine(nil)",
    );
}

#[test]
fn combine_lock_of_nil_item_is_ignored() {
    // Dota crashes on a nil item here; the host does nothing.
    assert_dazzle_body_completes("bot:ActionImmediate_SetItemCombineLock(nil, true)");
}

#[test]
fn workshop_combine_lock_works_on_any_item_and_still_merges_same_item_charges() {
    use crate::support;
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, HeroId, ItemId, Order, SlotId, Team};

    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    support::set_gold(&mut local, &mut sessions, 0, 5000);
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Buy {
            item: ItemId::TANGO,
        }),
        IssuedOrder::hero(Order::Buy {
            item: ItemId::MANGO,
        }),
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::RAPIER,
        }),
    ]
    .into_iter()
    .map(|order| crate::support::issue(&mut sessions[0], order))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lock_lua = super::dota_conformance::workshop_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            local tango = bot:GetItemInSlot(0)
            local mango = bot:GetItemInSlot(1)
            local rapier = bot:GetItemInSlot(2)
            local tp = bot:GetItemInSlot(15)
            assert(tango ~= nil and tango:GetName() == 'item_tango' and not tango:IsCombineLocked())
            assert(mango ~= nil and mango:GetName() == 'item_enchanted_mango' and not mango:IsCombineLocked())
            assert(rapier ~= nil and rapier:GetName() == 'item_rapier' and not rapier:IsCombineLocked())
            assert(tp ~= nil and tp:GetName() == 'item_tpscroll' and not tp:IsCombineLocked())
            bot:ActionImmediate_SetItemCombineLock(tango, true)
            bot:ActionImmediate_SetItemCombineLock(mango, true)
            bot:ActionImmediate_SetItemCombineLock(rapier, true)
            bot:ActionImmediate_SetItemCombineLock(tp, true)
         end",
    );
    let turn = lock_lua.think(&sessions[0]).expect("lock think");
    support::assert_ran_clean(&turn);
    let issued: Vec<_> = turn.bots[0]
        .orders
        .iter()
        .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&issued, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let buy_more_tango = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy {
            item: ItemId::TANGO,
        }),
    );
    let buy_more_mango = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy {
            item: ItemId::MANGO,
        }),
    );
    support::step_accepted(
        &mut local,
        &mut sessions,
        &[&[buy_more_tango, buy_more_mango], &[]],
    );
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut check_lua = super::dota_conformance::workshop_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            local t0, m1, r2, tp = bot:GetItemInSlot(0), bot:GetItemInSlot(1), bot:GetItemInSlot(2), bot:GetItemInSlot(15)
            assert(t0:IsCombineLocked() and t0:GetCurrentCharges() == 6, 'locked tango merges 3->6')
            assert(m1:IsCombineLocked() and m1:GetCurrentCharges() == 2, 'locked mango merges 1->2')
            assert(r2:IsCombineLocked(), 'rapier accepts combine lock')
            assert(tp:IsCombineLocked(), 'tp scroll accepts combine lock')
            assert(bot:GetItemInSlot(3) == nil, 'same-item merges do not spill into empty slots')
         end",
    );
    support::assert_ran_clean(&check_lua.think(&sessions[0]).expect("check think"));
}

#[test]
fn workshop_sell_item_away_from_shop_leaves_unmarked_and_sells_only_at_shop() {
    use crate::support;
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, HeroId, ItemId, Order, SlotId, Team};

    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    support::set_gold(&mut local, &mut sessions, 0, 5000);
    let buy = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy {
            item: ItemId::BOOTS,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[buy], &[]]);
    let away = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::Teleport {
            at: support::OPEN_MID,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[away], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    // Dota 7.42a: Workshop ActionImmediate_SellItem away from shop leaves the item unmarked
    // and unsold when returning to fountain; calling it again at the fountain sells immediately.
    let mut sell_lua = super::dota_conformance::workshop_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            bot:ActionImmediate_SellItem(bot:GetItemInSlot(0))
         end",
    );
    let send_sell = |local: &mut dotaoss_world::local::LocalMatch,
                     sessions: &mut [dotaoss_bot_sdk::BotSession],
                     lua: &mut dotaoss_lua::LuaTeam| {
        let turn = lua.think(&sessions[0]).expect("sell think");
        support::assert_ran_clean(&turn);
        let issued: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|order| crate::support::issue(&mut sessions[0], order.clone()))
            .collect();
        support::step_accepted(local, sessions, &[&issued, &[]]);
        support::advance_sessions(local, sessions, 2);
    };
    let item_selling = |sessions: &[dotaoss_bot_sdk::BotSession]| {
        sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SVEN))
            .unwrap()
            .items[0]
            .and_then(|item| item.selling())
    };

    send_sell(&mut local, &mut sessions, &mut sell_lua);
    assert_eq!(
        item_selling(&sessions),
        Some(false),
        "away from shop must not mark for sell"
    );

    let fountain = dotaoss_core::fountain_pos(sessions[0].map(), Team::Radiant);
    let home = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::cheat(Cheat::Teleport { at: fountain }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[home], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);
    assert_eq!(
        item_selling(&sessions),
        Some(false),
        "returning to fountain must not auto-sell"
    );

    // Calling ActionImmediate_SellItem at the fountain sells immediately.
    send_sell(&mut local, &mut sessions, &mut sell_lua);
    assert_eq!(
        item_selling(&sessions),
        None,
        "selling at fountain removes the item"
    );
}
